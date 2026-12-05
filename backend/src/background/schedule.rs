//! Shared scheduling primitives for the monthly, period-based background jobs
//! (Nextcloud timesheet upload and payroll report email).
//!
//! Both jobs follow the identical pattern:
//!   1. run once per day shortly after midnight in the app timezone,
//!   2. once the configured day of month is reached, queue every month that is
//!      still missing up to and including the previous month,
//!   3. process queued periods, deferring the just-finished previous month
//!      until the configured day of month is actually reached.
//!
//! The period math and the loop scaffolding live here so neither job carries
//! its own copy.

use crate::error::{AppError, AppResult};
use crate::services::settings;
use crate::time_calc::{hms, ymd};
use crate::AppState;
use jiff::civil::Date;
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{SignedDuration, Span, Timestamp, ZonedDateTime};
use std::future::Future;

/// Invalid/out-of-range dates retry through the same bounded sleep as normal
/// deadlines, never through an immediate retry loop.
const FALLBACK_WAIT: std::time::Duration = std::time::Duration::from_secs(3600);

/// All wall-clock deadlines are rechecked after a bounded monotonic sleep.
/// A past, equal or invalid deadline must never turn into a busy loop.
pub fn scheduler_sleep_duration(wait: std::time::Duration) -> std::time::Duration {
    wait.clamp(
        std::time::Duration::from_secs(1),
        std::time::Duration::from_secs(60),
    )
}

/// Run an overlapping local time only at its first occurrence. For a missing
/// time, use the first valid minute afterwards (including a skipped date).
/// The search is bounded even for unusual historical timezone transitions.
pub fn resolve_local_time(
    date: Date,
    hour: u32,
    minute: u32,
    second: u32,
    timezone: &TimeZone,
) -> Option<ZonedDateTime> {
    let start = date.to_datetime(hms(hour, minute, second)?);
    for minutes in 0..=48 * 60 {
        let candidate = start.checked_add(SignedDuration::from_mins(minutes)).ok()?;
        let target = timezone.to_ambiguous_zoned_datetime(candidate);
        // A time the clocks skip has no instant, so the search moves on to
        // the next minute. jiff would otherwise shift it by the gap's length,
        // which is not the first valid minute.
        if !matches!(target.offset(), AmbiguousOffset::Gap { .. }) {
            return target.earlier().ok();
        }
    }
    None
}

pub fn next_monday_at(now: &ZonedDateTime, hour: u32) -> Option<ZonedDateTime> {
    let days = (7 - now.weekday().to_monday_zero_offset()) % 7;
    let date = now.date().checked_add(Span::new().days(days)).ok()?;
    let target = resolve_local_time(date, hour, 0, 0, now.time_zone())?;
    if target > *now {
        Some(target)
    } else {
        resolve_local_time(
            date.checked_add(Span::new().days(7)).ok()?,
            hour,
            0,
            0,
            now.time_zone(),
        )
        .filter(|target| target > now)
    }
}

#[derive(Clone, Copy)]
pub enum CalendarSchedule {
    DailyAfterMidnight,
    MondayNoon,
}

impl CalendarSchedule {
    fn next(self, now: &ZonedDateTime) -> Option<ZonedDateTime> {
        match self {
            Self::MondayNoon => next_monday_at(now, 12),
            Self::DailyAfterMidnight => {
                let date = now.date();
                let today = resolve_local_time(date, 0, 0, 30, now.time_zone())?;
                if today > *now {
                    Some(today)
                } else {
                    resolve_local_time(date.tomorrow().ok()?, 0, 0, 30, now.time_zone())
                        .filter(|target| target > now)
                }
            }
        }
    }
}

/// Re-read timezone settings and UTC time every minute, including after clock
/// jumps. Repeated local dates are suppressed by the caller's high-water mark.
pub async fn wait_for_calendar_run(
    pool: &crate::db::DatabasePool,
    schedule: CalendarSchedule,
    last_run: Option<Date>,
) -> Date {
    let mut timer = CalendarTimer {
        schedule,
        planned: None,
        last_run,
    };
    loop {
        let timezone = settings::load_app_timezone(pool).await;
        let now = Timestamp::now().to_zoned_datetime(timezone);
        if let Some(date) = timer.poll(&now) {
            return date;
        }
        let wait = timer
            .planned
            .as_ref()
            .and_then(|(_, target)| std::time::Duration::try_from(target.duration_since(&now)).ok())
            .unwrap_or(FALLBACK_WAIT);
        tokio::time::sleep(scheduler_sleep_duration(wait)).await;
    }
}

struct CalendarTimer {
    schedule: CalendarSchedule,
    planned: Option<(TimeZone, ZonedDateTime)>,
    last_run: Option<Date>,
}

impl CalendarTimer {
    fn poll(&mut self, now: &ZonedDateTime) -> Option<Date> {
        let timezone = now.time_zone();
        if self.planned.as_ref().is_none_or(|(tz, _)| tz != timezone) {
            self.planned = self
                .schedule
                .next(now)
                .map(|target| (timezone.clone(), target));
        }
        if let Some((_, target)) = self.planned.clone() {
            if target <= *now {
                self.planned = self
                    .schedule
                    .next(now)
                    .map(|target| (timezone.clone(), target));
                if self.last_run.is_none_or(|date| target.date() > date) {
                    // After a forward jump the task processes today's state,
                    // not every missed day. Remember today to avoid replaying
                    // it if the clock subsequently moves backwards.
                    self.last_run = Some(now.date());
                    return self.last_run;
                }
            }
        }
        None
    }
}

/// Run `task` once per day, 30 seconds after local midnight in the app
/// timezone. Errors are logged with `label` as the prefix and never abort the
/// loop.
pub async fn run_daily_after_midnight<F, Fut>(state: AppState, label: &'static str, task: F)
where
    F: Fn(AppState) -> Fut,
    Fut: Future<Output = AppResult<()>>,
{
    let mut last_run = None;
    loop {
        last_run = Some(
            wait_for_calendar_run(&state.pool, CalendarSchedule::DailyAfterMidnight, last_run)
                .await,
        );

        if let Err(e) = task(state.clone()).await {
            tracing::error!("{label}: {e:?}");
        }
    }
}

/// The `YYYY-MM` period immediately before `today`'s month.
pub fn previous_period(today: Date) -> String {
    let (year, month) = if today.month() == 1 {
        (today.year() - 1, 12)
    } else {
        (today.year(), today.month() - 1)
    };
    format!("{year:04}-{month:02}")
}

/// The `YYYY-MM` period of `today`'s own, still in-progress month.
///
/// Only used for the payroll dashboard tile's transient "show this month"
/// peek — the scheduled jobs always run against [`previous_period`], since a
/// month in progress is by definition never final.
pub fn current_period(today: Date) -> String {
    format!("{:04}-{:02}", today.year(), today.month())
}

/// The `YYYY-MM` period immediately before `period`.
pub fn period_before(period: &str) -> AppResult<String> {
    let (year, month) = parse_year_month(period)?;
    let (previous_year, previous_month) = if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    Ok(format!("{previous_year:04}-{previous_month:02}"))
}

/// True when `left` denotes a later month than `right`. Unparsable input is
/// reported as "not after" so a corrupt value can never defer processing
/// forever.
pub fn period_is_after(left: &str, right: &str) -> bool {
    match (parse_year_month(left), parse_year_month(right)) {
        (Ok(left), Ok(right)) => left > right,
        _ => false,
    }
}

/// Split a `YYYY-MM` period string into its numeric year and month.
pub fn parse_year_month(period: &str) -> AppResult<(i32, u32)> {
    let (year_part, month_part) = period
        .split_once('-')
        .ok_or_else(|| AppError::Internal(format!("invalid period string: {period}")))?;
    let year: i32 = year_part
        .parse()
        .map_err(|_| AppError::Internal(format!("invalid year in period: {period}")))?;
    let month: u32 = month_part
        .parse()
        .map_err(|_| AppError::Internal(format!("invalid month in period: {period}")))?;
    if !(1..=12).contains(&month) {
        return Err(AppError::Internal(format!(
            "invalid month in period: {period}"
        )));
    }
    // Guard against i32 underflow in period_before.
    if year == i32::MIN {
        return Err(AppError::Internal(format!(
            "year underflow in period: {period}"
        )));
    }
    Ok((year, month))
}

/// First and last calendar day of a `YYYY-MM` period.
pub fn period_bounds(period: &str) -> AppResult<(Date, Date)> {
    let (year, month) = parse_year_month(period)?;
    let from = ymd(year, month, 1)
        .ok_or_else(|| AppError::Internal(format!("invalid period {period}")))?;
    let last_day = crate::time_calc::last_day_of_month(year, month);
    let to = ymd(year, month, last_day)
        .ok_or_else(|| AppError::Internal(format!("invalid period end {period}")))?;
    Ok((from, to))
}

/// Returns the list of `YYYY-MM` periods that need to be queued, starting from
/// the month after `last_queued` through `target` (inclusive).
///
/// Behaviour by case:
///
/// - Empty `last_queued` or a parse failure: returns `[target]` (first-ever run).
/// - `last_queued >= target` (valid YYYY-MM): returns `[]` (already up to date
///   or the stored value is unexpectedly in the future).
/// - Otherwise: every month from `last_queued + 1` through `target`.
pub fn periods_to_backfill(last_queued: &str, target: &str) -> Vec<String> {
    if last_queued.is_empty() {
        return vec![target.to_string()];
    }
    match parse_year_month(last_queued) {
        Err(_) => vec![target.to_string()], // Corrupt setting; just do the current period.
        Ok((mut year, mut month)) => {
            let (target_year, target_month) = match parse_year_month(target) {
                Ok(parsed) => parsed,
                Err(_) => return vec![],
            };
            // Future/corrupt stored value – treat as if we need to re-queue target.
            if (year, month) > (target_year, target_month) {
                // Log warning via tracing? Can't easily here, but recover by queuing target.
                return vec![target.to_string()];
            }
            if (year, month) == (target_year, target_month) {
                return vec![];
            }
            let mut periods = Vec::new();
            loop {
                // Advance one month.
                if month == 12 {
                    year += 1;
                    month = 1;
                } else {
                    month += 1;
                }
                periods.push(format!("{year:04}-{month:02}"));
                if (year, month) == (target_year, target_month) {
                    break;
                }
                // Safety: stop if we somehow overshoot.
                if (year, month) > (target_year, target_month) {
                    // Pop the overshot period we just pushed.
                    periods.pop();
                    break;
                }
            }
            periods
        }
    }
}

/// Queue every period from the one after the last recorded period through
/// `previous_period(today)`, then persist the furthest period reached in
/// `last_period_key`.
///
/// `queue_period` performs the job-specific enqueueing for one period. If the
/// feature was disabled for several months and is re-enabled, or the server
/// missed a month boundary, every intervening period is backfilled so no month
/// is silently skipped.
pub async fn queue_periods_through_previous_month<F, Fut>(
    state: &AppState,
    last_period_key: &str,
    today: Date,
    queue_period: F,
) -> AppResult<()>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = AppResult<()>>,
{
    let target = previous_period(today);
    let last_queued = settings::load_setting(&state.pool, last_period_key, "").await?;

    let periods = periods_to_backfill(&last_queued, &target);
    if periods.is_empty() {
        return Ok(());
    }

    for period in periods {
        queue_period(period).await?;
    }

    // Record the furthest period reached so future runs know where to start from.
    state
        .db
        .settings
        .save_setting(last_period_key, &target)
        .await?;

    Ok(())
}

/// Newest period that may be processed on a scheduled run.
///
/// Before the configured day of month is reached, the just-finished previous
/// month is still deferred while older, caught-up months are processed;
/// `None` means "no restriction" (the day of month has been reached).
pub fn process_through_period(today: Date, day_of_month: u8) -> AppResult<Option<String>> {
    // Clamp day_of_month to 1..=28 as documented; 0 never defers, >31 would defer whole month.
    let clamped_day = day_of_month.clamp(1, 28);
    if i64::from(today.day()) >= i64::from(clamped_day) {
        return Ok(None);
    }
    Ok(Some(period_before(&previous_period(today))?))
}

/// True when `period` must wait because it is newer than the newest period the
/// current run may process.
pub fn period_is_deferred(period: &str, process_through: Option<&str>) -> bool {
    match process_through {
        Some(max_period) => period_is_after(period, max_period),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::Weekday;
    use jiff::tz::AmbiguousZonedDateTime;

    fn berlin() -> TimeZone {
        crate::time_calc::berlin()
    }

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    /// The wall-clock time `year-month-day hour:minute:second` in `tz`,
    /// before a gap or an overlap is resolved.
    fn wall_clock(
        tz: &TimeZone,
        (year, month, day): (i32, u32, u32),
        (hour, minute, second): (u32, u32, u32),
    ) -> AmbiguousZonedDateTime {
        tz.to_ambiguous_zoned_datetime(
            date(year, month, day).to_datetime(hms(hour, minute, second).unwrap()),
        )
    }

    /// A wall-clock time that occurs exactly once in `tz`.
    fn local(tz: &TimeZone, day: (i32, u32, u32), time: (u32, u32, u32)) -> ZonedDateTime {
        wall_clock(tz, day, time).unambiguous().unwrap()
    }

    fn utc(year: i32, month: u32, day: u32) -> Timestamp {
        local(&TimeZone::UTC, (year, month, day), (0, 0, 0)).timestamp()
    }

    #[test]
    fn berlin_gap_is_shifted_forward_and_overlap_uses_first_occurrence() {
        let gap = date(2026, 3, 29);
        assert!(matches!(
            wall_clock(&berlin(), (2026, 3, 29), (2, 30, 0)).offset(),
            AmbiguousOffset::Gap { .. }
        ));
        let resolved = resolve_local_time(gap, 2, 30, 0, &berlin()).unwrap();
        assert_eq!((resolved.hour(), resolved.minute()), (3, 0));
        let overlap = wall_clock(&berlin(), (2026, 10, 25), (2, 30, 0));
        assert_ne!(
            overlap.clone().earlier().unwrap(),
            overlap.clone().later().unwrap()
        );
        assert_eq!(
            resolve_local_time(date(2026, 10, 25), 2, 30, 0, &berlin()),
            Some(overlap.earlier().unwrap())
        );
    }

    #[test]
    fn resolver_handles_a_whole_skipped_date_and_invalid_input() {
        let target =
            resolve_local_time(date(2011, 12, 30), 0, 0, 0, &zone("Pacific/Apia")).unwrap();
        assert_eq!(target.date(), date(2011, 12, 31));
        assert!(resolve_local_time(date(2026, 1, 1), 24, 0, 0, &berlin()).is_none());
        // Past the last instant jiff can represent there is no deadline,
        // rather than a panic.
        assert!(resolve_local_time(Date::MAX, 23, 59, 59, &berlin()).is_none());
    }

    #[test]
    fn daily_schedule_has_23_and_25_hour_days() {
        for (month, day, expected_hours) in [(3, 29, 23), (10, 25, 25)] {
            let now = local(&berlin(), (2026, month, day), (0, 0, 30));
            let target = CalendarSchedule::DailyAfterMidnight.next(&now).unwrap();
            assert_eq!(target.duration_since(&now).as_hours(), expected_hours);
            assert_eq!(target.date(), now.date().tomorrow().unwrap());
        }
    }

    #[test]
    fn weekly_schedules_follow_local_time_across_short_and_long_weeks() {
        for (month, day, expected_hours) in [(3, 23, 167), (10, 19, 169)] {
            for hour in [7, 12] {
                let now = local(&berlin(), (2026, month, day), (hour, 0, 0));
                let target = next_monday_at(&now, hour).unwrap();
                assert_eq!(target.duration_since(&now).as_hours(), expected_hours);
                assert_eq!(i64::from(target.hour()), i64::from(hour));
                assert_eq!(target.weekday(), Weekday::Monday);
            }
        }
    }

    #[test]
    fn all_calendar_deadlines_advance_through_both_berlin_transitions() {
        for (month, day) in [(3, 28), (10, 24)] {
            let start = utc(2026, month, day);
            for minute in 0..3 * 24 * 60 {
                let now = (start + SignedDuration::from_mins(minute)).to_zoned_datetime(berlin());
                for target in [
                    CalendarSchedule::DailyAfterMidnight.next(&now).unwrap(),
                    next_monday_at(&now, 7).unwrap(),
                    next_monday_at(&now, 12).unwrap(),
                ] {
                    assert!(target > now);
                }
                for day in 1..=28 {
                    assert!(
                        !crate::background::submission_reminders::duration_until_next_deadline(
                            &now, day
                        )
                        .is_zero()
                    );
                }
            }
        }
    }

    fn timer(schedule: CalendarSchedule) -> CalendarTimer {
        CalendarTimer {
            schedule,
            planned: None,
            last_run: None,
        }
    }

    #[test]
    fn daily_timer_does_not_repeat_a_midnight_when_the_clock_moves_backwards() {
        // Cuba changed its clocks at midnight, so the daily job itself lands
        // in the repeated hour (Berlin's overlap is later in the night). A
        // past change keeps the test independent of the installed time zone
        // data: later releases may drop changes that are still to come.
        let tz = zone("America/Havana");
        let mut timer = timer(CalendarSchedule::DailyAfterMidnight);
        let before = local(&tz, (2024, 11, 2), (23, 59, 0));
        assert_eq!(timer.poll(&before), None);
        let overlap = wall_clock(&tz, (2024, 11, 3), (0, 0, 30));
        let first = overlap.clone().earlier().unwrap();
        let second = overlap.later().unwrap();
        assert_ne!(first, second);
        assert_eq!(timer.poll(&first), Some(date(2024, 11, 3)));
        // The service constructs a new waiter after every completed task.
        // Its retained date must also protect against a backwards wall clock.
        let mut timer = CalendarTimer {
            schedule: CalendarSchedule::DailyAfterMidnight,
            planned: None,
            last_run: timer.last_run,
        };
        assert_eq!(timer.poll(&before), None);
        assert_eq!(timer.poll(&first), None);
        assert_eq!(timer.poll(&second), None);
        assert_eq!(
            timer.poll(&local(&tz, (2024, 11, 4), (0, 0, 30))),
            Some(date(2024, 11, 4))
        );
    }

    #[test]
    fn pending_daily_and_weekly_jobs_replan_when_timezone_changes() {
        for schedule in [
            CalendarSchedule::DailyAfterMidnight,
            CalendarSchedule::MondayNoon,
        ] {
            let mut timer = timer(schedule);
            let now = utc(2026, 5, 3) + SignedDuration::from_hours(20);
            assert_eq!(timer.poll(&now.to_zoned_datetime(berlin())), None);
            let old_target = timer.planned.clone().unwrap().1;
            let new_now = now.to_zoned_datetime(zone("America/New_York"));
            assert_eq!(timer.poll(&new_now), None);
            let new_target = timer.planned.clone().unwrap().1;
            assert_ne!(old_target.timestamp(), new_target.timestamp());
            assert_eq!(timer.poll(&new_target), Some(new_target.date()));
        }
    }

    #[test]
    fn a_forward_clock_jump_runs_once_without_replaying_missed_days() {
        let mut timer = timer(CalendarSchedule::DailyAfterMidnight);
        assert_eq!(
            timer.poll(&local(&berlin(), (2026, 3, 28), (23, 0, 0))),
            None
        );
        let later = local(&berlin(), (2026, 4, 2), (12, 0, 0));
        assert!(timer.poll(&later).is_some());
        assert_eq!(timer.poll(&later), None);
        assert!(timer.planned.unwrap().1 > later);
    }

    #[test]
    fn sleeps_are_positive_bounded_and_preserve_nearby_deadlines() {
        use std::time::Duration;
        assert_eq!(
            scheduler_sleep_duration(Duration::ZERO),
            Duration::from_secs(1)
        );
        assert_eq!(
            scheduler_sleep_duration(Duration::from_secs(30)),
            Duration::from_secs(30)
        );
        assert_eq!(
            scheduler_sleep_duration(Duration::MAX),
            Duration::from_secs(60)
        );
    }

    fn date(year: i32, month: u32, day: u32) -> Date {
        ymd(year, month, day).unwrap()
    }

    #[test]
    fn previous_period_returns_previous_month() {
        assert_eq!(previous_period(date(2026, 6, 10)), "2026-05");
    }

    #[test]
    fn previous_period_wraps_january_to_december() {
        assert_eq!(previous_period(date(2026, 1, 5)), "2025-12");
    }

    #[test]
    fn current_period_returns_todays_month() {
        assert_eq!(current_period(date(2026, 6, 10)), "2026-06");
        assert_eq!(current_period(date(2026, 1, 5)), "2026-01");
    }

    #[test]
    fn period_before_returns_previous_month() {
        assert_eq!(period_before("2026-06").unwrap(), "2026-05");
    }

    #[test]
    fn period_before_wraps_january_to_december() {
        assert_eq!(period_before("2026-01").unwrap(), "2025-12");
    }

    #[test]
    fn period_is_after_compares_by_year_and_month() {
        assert!(period_is_after("2026-06", "2026-05"));
        assert!(period_is_after("2026-01", "2025-12"));
        assert!(!period_is_after("2026-05", "2026-05"));
        assert!(!period_is_after("2026-04", "2026-05"));
    }

    #[test]
    fn parse_year_month_extracts_year_and_month() {
        assert_eq!(parse_year_month("2026-05").unwrap(), (2026, 5));
    }

    #[test]
    fn parse_year_month_rejects_invalid() {
        assert!(parse_year_month("bad").is_err());
        assert!(parse_year_month("2026-xx").is_err());
    }

    #[test]
    fn period_bounds_spans_the_whole_month() {
        assert_eq!(
            period_bounds("2026-02").unwrap(),
            (date(2026, 2, 1), date(2026, 2, 28))
        );
        // Leap year: February has 29 days.
        assert_eq!(
            period_bounds("2024-02").unwrap(),
            (date(2024, 2, 1), date(2024, 2, 29))
        );
    }

    #[test]
    fn periods_to_backfill_empty_last_queued_returns_only_target() {
        assert_eq!(periods_to_backfill("", "2026-05"), vec!["2026-05"]);
    }

    #[test]
    fn periods_to_backfill_same_period_returns_empty() {
        assert_eq!(
            periods_to_backfill("2026-05", "2026-05"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn periods_to_backfill_future_last_queued_returns_empty() {
        // Corrupt/future stored value – previously returned empty causing permanent stall; now recovers by queuing target.
        assert_eq!(
            periods_to_backfill("2026-07", "2026-05"),
            vec!["2026-05".to_string()]
        );
    }

    #[test]
    fn periods_to_backfill_one_gap_returns_single_month() {
        assert_eq!(periods_to_backfill("2026-04", "2026-05"), vec!["2026-05"]);
    }

    #[test]
    fn periods_to_backfill_multi_month_gap_returns_all_months() {
        assert_eq!(
            periods_to_backfill("2026-03", "2026-06"),
            vec!["2026-04", "2026-05", "2026-06"]
        );
    }

    #[test]
    fn periods_to_backfill_crosses_year_boundary() {
        assert_eq!(
            periods_to_backfill("2025-11", "2026-02"),
            vec!["2025-12", "2026-01", "2026-02"]
        );
    }

    #[test]
    fn periods_to_backfill_corrupt_last_queued_returns_only_target() {
        assert_eq!(periods_to_backfill("bad-data", "2026-05"), vec!["2026-05"]);
    }

    #[test]
    fn process_through_period_defers_previous_month_before_the_configured_day() {
        // Day 3 with a configured day of 5: only months up to April may run.
        assert_eq!(
            process_through_period(date(2026, 6, 3), 5).unwrap(),
            Some("2026-04".to_string())
        );
        // On/after the configured day there is no restriction.
        assert_eq!(process_through_period(date(2026, 6, 5), 5).unwrap(), None);
        assert_eq!(process_through_period(date(2026, 6, 20), 5).unwrap(), None);
    }

    #[test]
    fn period_is_deferred_only_applies_above_the_processing_ceiling() {
        assert!(period_is_deferred("2026-05", Some("2026-04")));
        assert!(!period_is_deferred("2026-04", Some("2026-04")));
        assert!(!period_is_deferred("2026-03", Some("2026-04")));
        assert!(!period_is_deferred("2026-05", None));
    }
}
