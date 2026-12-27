use crate::error::{AppError, AppResult};
use crate::i18n;
use crate::middleware::auth::User;
use crate::roles::is_assistant_role;
use crate::time_calc;
use crate::time_calc::ymd;
use crate::time_calc::CalendarNumbers;
use crate::time_calc::Days;
use crate::time_calc::ExactMinutes;
use crate::AppState;
use jiff::civil::Date;
use jiff::civil::Time;
use serde::Serialize;
use std::collections::HashMap;

/// True when an absence of this kind removes the day's work target (i.e. the
/// day "costs nothing" toward the flextime balance because the user was off).
/// The lookup is performed against the absence_categories table, with a small
/// cache built once per report build to avoid round-tripping for every day.
pub fn absence_removes_target(category_lookup: &AbsenceCategoryFlags, kind: &str) -> bool {
    category_lookup
        .by_slug
        .get(kind)
        .map(|flags| !flags.is_flextime_cost)
        // Unknown slug (rare: category was deleted under live data) → default
        // to "removes target" so we err on the side of giving the user the day
        // off rather than penalising flextime for missing metadata.
        .unwrap_or(true)
}

/// Per-category behavior fields indexed by slug. Currently only the
/// flextime-cost flag is needed by the reports pipeline — the vacation-cost
/// case is handled SQL-side by `vacation_workdays_total_filtered`.
pub struct AbsenceCategoryFlags {
    pub by_slug: std::collections::HashMap<String, CategoryFlagSet>,
}

pub struct CategoryFlagSet {
    /// True when the category's cost_type is `'flextime'` (i.e. an approved
    /// absence keeps the day's work target rather than removing it).
    pub is_flextime_cost: bool,
}

impl AbsenceCategoryFlags {
    pub async fn load(pool: &crate::db::DatabasePool) -> AppResult<Self> {
        let categories = crate::repository::AbsenceCategoryDb::new(pool.clone())
            .behavior_map()
            .await?;
        let mut by_slug = std::collections::HashMap::with_capacity(categories.len());
        for category in categories {
            let is_flextime_cost = category.is_flextime_cost();
            by_slug.insert(category.slug, CategoryFlagSet { is_flextime_cost });
        }
        Ok(Self { by_slug })
    }
}

/// Verify that `requester` is allowed to read data for `target_uid`.
/// Admins may access any user. Non-admin leads may only access their direct
/// reports (users whose `approver_id` matches the lead's id). Every user may
/// always access their own data.
///
/// Additionally, targets must be active users with time tracking enabled.
/// Pure-admin accounts (tracks_time=false) and inactive users have no
/// reportable personal dataset. Pure-admin requesters may still access active
/// time-tracking users' reports as admins.
pub async fn assert_can_access_user(
    app_state: &AppState,
    requester: &User,
    target_uid: i64,
) -> AppResult<()> {
    crate::services::users::assert_can_access_user(app_state, requester, target_uid).await?;
    let target_user = app_state
        .db
        .users
        .find_by_id(target_uid)
        .await?
        .ok_or(AppError::NotFound)?;

    // Reports describe a user's own tracked working time. Pure-admin accounts
    // and inactive users do not have an active reportable dataset, even when the
    // requester is an admin who can otherwise read the account.
    if !target_user.active || !target_user.tracks_time {
        return Err(AppError::Forbidden);
    }

    Ok(())
}

/// Active team members that have a reportable personal time dataset.
///
/// Users with time tracking disabled, such as technical admin accounts, are
/// intentionally omitted from team reports and combined timesheet PDFs.
pub async fn active_reportable_team_members(
    app_state: &AppState,
    requester: &User,
) -> AppResult<Vec<User>> {
    Ok(app_state
        .db
        .reports
        .active_team_members(requester.id, requester.is_admin())
        .await?
        .into_iter()
        .filter(|team_member| team_member.tracks_time)
        .map(crate::services::users::repo_user_to_auth_user)
        .collect())
}

pub fn month_bounds(month_str: &str) -> AppResult<(Date, Date)> {
    let (year_str, month_str) = month_str
        .split_once('-')
        .ok_or_else(|| AppError::BadRequest("month=YYYY-MM".into()))?;
    let year: i32 = year_str
        .parse()
        .map_err(|_| AppError::BadRequest("year".into()))?;
    let month_num: u32 = month_str
        .parse()
        .map_err(|_| AppError::BadRequest("month".into()))?;
    let from = ymd(year, month_num, 1).ok_or_else(|| AppError::BadRequest("date".into()))?;
    let last_day = crate::time_calc::last_day_of_month(year, month_num);
    let to = ymd(year, month_num, last_day).ok_or_else(|| AppError::BadRequest("date".into()))?;
    Ok((from, to))
}

#[derive(Serialize)]
pub struct DayDetail {
    pub date: Date,
    pub weekday: String,
    pub entries: Vec<EntryDetail>,
    pub actual_min: i64,
    /// What this day asks for, counted only up to today: a day still ahead asks
    /// for nothing yet. This is what a running week total is built from.
    ///
    /// Whole minutes that add up to the period's exact target, so one day may
    /// carry a minute more than the next: 11.7 hours over five days are 140.4
    /// minutes a day, sent as 140, 141, 140, 141, 140. The fractions a
    /// contract's days leave over would otherwise be missing from every total.
    pub target_min: i64,
    /// What this day asks for regardless of whether it has arrived, so that a
    /// day card can say "Thursday is a seven-hour day" while it is still
    /// Monday. It is zero on anything the contract does not ask work of: a
    /// weekday it does not work, a public holiday, a day covered by an absence
    /// that removes the target, and any day before the contract began.
    ///
    /// Rounded for this day alone, so the same contract asks the same of every
    /// day card. Not meant to be added up; `target_min` is.
    pub full_target_min: i64,
    /// Absence category slug (`vacation`, `sick`, or an admin-created slug).
    /// The frontend resolves this against the `absenceCategories` store to
    /// look up the display name and color.
    pub absence: Option<String>,
    /// Absence category stored display name. Required by the backend PDF
    /// renderer (which has no access to the frontend store) so that custom
    /// admin categories print with their real name rather than the raw slug.
    pub absence_name: Option<String>,
    pub holiday: Option<String>,
}

#[derive(Serialize)]
pub struct EntryDetail {
    pub start_time: String,
    pub end_time: String,
    pub category: String,
    pub color: String,
    pub minutes: i64,
    pub counts_as_work: bool,
    pub status: String,
    pub comment: Option<String>,
}

/// The weekly hours a contract had from `from` on, inside a report's period.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct WeeklyHoursSpan {
    pub from: Date,
    /// `None` while the contract had no work target (an assistant's time).
    pub weekly_hours: Option<f64>,
}

#[derive(Serialize)]
pub struct MonthReport {
    pub user_id: i64,
    pub month: String,
    pub days: Vec<DayDetail>,
    pub target_min: i64,
    /// `target_min` before rounding, for balances that add several reports up
    /// (see [`MonthReport::exact_diff`]).
    #[serde(skip)]
    pub exact_target: ExactMinutes,
    pub actual_min: i64,
    pub diff_min: i64,
    /// Everything booked on work-crediting categories that was not rejected —
    /// drafts included — after the automatic break, up to today. The "Logged"
    /// tile on the Reports page, counted the way the time-tracking page counts
    /// its own "Logged" tile, so the two never disagree about the same days.
    pub logged_min: i64,
    /// Full-month target without the "capped at today" restriction.
    pub full_month_target_min: i64,
    /// The weekly hours in force during the period, one span per change (see
    /// [`time_calc::WeeklyHoursHistory::spans`]). Starts at the contract start
    /// when the period begins earlier; empty when the period ends before it.
    pub weekly_hours: Vec<WeeklyHoursSpan>,
    pub category_totals: HashMap<String, i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weeks_all_submitted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weeks_all_approved: Option<bool>,
    /// Weeks of the reported period the user has handed in, and how many weeks
    /// the period covers at all — the "x of y" on the Submissions tile. `None`
    /// for people without a submission obligation and on the PDF/CSV paths,
    /// which do not show the tile. See [`weeks_submission_counts`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weeks_submitted: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weeks_total: Option<i64>,
    /// Status of the calendar week containing `today`, but only when `today`
    /// falls inside this month. One of `draft | partial | submitted | approved
    /// | rejected`, mirroring the frontend `weekStatus` helper exactly. `None`
    /// when the report does not cover today (past months) or for assistants.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_week_status: Option<String>,
}

impl MonthReport {
    /// Worked minus target without rounding. A balance running over many
    /// reports adds these up and rounds only its own result; adding the
    /// rounded `diff_min` values would collect up to half a minute per report.
    fn exact_diff(&self) -> ExactMinutes {
        ExactMinutes::from_minutes(self.actual_min) - self.exact_target
    }
}

fn weekday_en(d: Date) -> &'static str {
    [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ][d.weekday().to_monday_zero_offset() as usize]
}

/// Loads the auto-break configuration from the database.
/// Returns `Some(rules)` when the feature is enabled and at least tier-1 is valid,
/// or `None` when the feature is off. Thresholds are strictly increasing, which
/// is what makes "the highest applicable tier wins" a single, unambiguous
/// answer — the same invariant the frontend's `buildBreakRules` enforces.
pub(crate) async fn load_auto_break_config(
    pool: &crate::db::DatabasePool,
) -> AppResult<Option<Vec<(i64, i64)>>> {
    use crate::services::settings::{
        AUTO_BREAK_DEDUCTION_MINUTES_2_KEY, AUTO_BREAK_DEDUCTION_MINUTES_KEY,
        AUTO_BREAK_ENABLED_KEY, AUTO_BREAK_THRESHOLD_HOURS_2_KEY, AUTO_BREAK_THRESHOLD_HOURS_KEY,
    };
    let enabled = crate::services::settings::load_setting(pool, AUTO_BREAK_ENABLED_KEY, "false")
        .await?
        == "true";
    if !enabled {
        return Ok(None);
    }
    let threshold1_str =
        crate::services::settings::load_setting(pool, AUTO_BREAK_THRESHOLD_HOURS_KEY, "").await?;
    let deduction1_str =
        crate::services::settings::load_setting(pool, AUTO_BREAK_DEDUCTION_MINUTES_KEY, "").await?;
    // Optional tier-2: only considered when both of its fields are valid.
    let threshold2_str =
        crate::services::settings::load_setting(pool, AUTO_BREAK_THRESHOLD_HOURS_2_KEY, "").await?;
    let deduction2_str =
        crate::services::settings::load_setting(pool, AUTO_BREAK_DEDUCTION_MINUTES_2_KEY, "")
            .await?;
    let tier2 = match (
        threshold2_str.parse::<f64>().ok().filter(|&t| t > 0.0),
        deduction2_str.parse::<i64>().ok().filter(|&d| d > 0),
    ) {
        (Some(t2), Some(d2)) => Some((t2, d2)),
        _ => None,
    };
    Ok(build_break_rules(
        threshold1_str.parse::<f64>().ok().filter(|&t| t > 0.0),
        deduction1_str.parse::<i64>().ok().filter(|&d| d > 0),
        tier2,
    ))
}

/// Assemble the break tiers from raw settings values.
///
/// No tier-1 means no feature: a second tier on its own says nothing about
/// when a break becomes due. The second tier is kept only when it is a
/// genuinely higher one. Two tiers landing on the same whole minute are not a
/// two-tier rule at all, and keeping both would make the credited hours depend
/// on which of them the selection happened to pick — while the time-tracking
/// page, which drops the duplicate (see `buildBreakRules` in
/// `frontend/src/lib/domain/time.js`), showed the other one's deduction. The
/// settings endpoint already refuses to store a second threshold that is not
/// greater; this also covers a value written straight into the database and
/// one that collapses onto the first once rounded to minutes.
fn build_break_rules(
    threshold1_hours: Option<f64>,
    deduction1_minutes: Option<i64>,
    tier2: Option<(f64, i64)>,
) -> Option<Vec<(i64, i64)>> {
    let (threshold1_hours, deduction1_minutes) = (threshold1_hours?, deduction1_minutes?);
    let mut rules = vec![(
        exclusive_threshold_minutes(threshold1_hours),
        deduction1_minutes,
    )];
    if let Some((threshold2_hours, deduction2_minutes)) = tier2 {
        let threshold2 = exclusive_threshold_minutes(threshold2_hours);
        if rules.iter().all(|(threshold, _)| threshold2 > *threshold) {
            rules.push((threshold2, deduction2_minutes));
        }
    }
    Some(rules)
}

/// A break threshold in whole minutes, exclusive: work must *exceed* it for
/// the tier to apply. Flooring here is what makes two tiers comparable — the
/// settings endpoint, this module and the frontend all decide "is this a
/// higher tier?" on the same number.
pub fn exclusive_threshold_minutes(threshold_hours: f64) -> i64 {
    const FLOAT_ROUNDING_EPSILON: f64 = 1e-9;
    (threshold_hours * 60.0 + FLOAT_ROUNDING_EPSILON).floor() as i64
}

pub async fn build_range_with_user(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    from: Date,
    to: Date,
    label: &str,
) -> AppResult<MonthReport> {
    build_range_with_user_core(pool, user, from, to, label, None).await
}

/// Same as [`build_range_with_user`], but for every day whose ISO week is not
/// in `approved_weeks`, the day is treated exactly like a future day: its
/// target and actual are zeroed and its entries are excluded from every
/// total. Used by the flextime/overtime balance pipelines, where a week still
/// waiting for approval — wherever it falls in the user's history — must
/// never look like a deficit (see [`ApprovedWeeks`]).
async fn build_range_for_balance(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    from: Date,
    to: Date,
    label: &str,
    approved_weeks: &ApprovedWeeks,
) -> AppResult<MonthReport> {
    build_range_with_user_core(pool, user, from, to, label, Some(approved_weeks)).await
}

/// Shared implementation behind [`build_range_with_user`] and
/// [`build_range_for_balance`]. `approved_weeks` is `None` for the plain
/// monthly report (every day counts) and `Some` for the balance pipelines
/// (only days in an approved week count).
async fn build_range_with_user_core(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    from: Date,
    to: Date,
    label: &str,
    approved_weeks: Option<&ApprovedWeeks>,
) -> AppResult<MonthReport> {
    let user_id = user.id;
    // Which weekdays this contract places work on. The timeline is asked per
    // day inside the loop below, never once for the whole range: a range is
    // usually a month or a year, and the pattern may well change inside it.
    let schedule_history = crate::services::work_schedules::history_for(
        pool,
        user_id,
        &user.role,
        user.tracks_time,
        user.workdays_per_week,
    )
    .await?;
    // A contract with no work target carries no minutes on any day. Role is the
    // canonical source for that, never the stored hours: legacy and imported
    // data contain non-zero weekly hours on assistants.
    let weekly_hours_history = crate::services::work_schedules::weekly_hours_for(
        pool,
        user_id,
        &user.role,
        user.tracks_time,
        user.weekly_hours,
    )
    .await?;
    let today = crate::services::settings::app_today(pool).await;

    // Load auto-break config once for this report; None means feature is off.
    let auto_break_cfg = load_auto_break_config(pool).await?;

    let reports_db = crate::repository::ReportDb::new(pool.clone());

    #[allow(clippy::type_complexity)]
    let time_entry_rows: Vec<(
        Date,
        String,
        String,
        String,
        String,
        i64,
        bool,
        String,
        Option<String>,
    )> = reports_db.time_entry_rows(user_id, from, to).await?;
    // Pre-group by date so per-day lookups are O(1) instead of scanning all rows.
    let entries_by_date = group_entries_by_date(time_entry_rows);

    let approved_absence_rows: Vec<(i64, Date, Date, String, String)> =
        reports_db.approved_absence_rows(user_id, from, to).await?;

    // Per-build category flag lookup — used once per day to decide whether an
    // approved absence removes that day's work target (vacation, sick, ...) or
    // keeps it (flextime reduction).
    let category_flags = AbsenceCategoryFlags::load(pool).await?;

    let language = i18n::load_ui_language(pool).await.unwrap_or_default();

    let holiday_raw = reports_db.holiday_rows(from, to).await?;
    let holiday_map: HashMap<Date, String> = holiday_raw
        .into_iter()
        .map(|(holiday_date, name, local_name)| {
            (
                holiday_date,
                i18n::holiday_display_name(&language, name, local_name),
            )
        })
        .collect();

    let mut days: Vec<DayDetail> = vec![];
    let mut target_total = ExactMinutes::ZERO;
    let mut actual_total = 0i64;
    let mut logged_total = 0i64;
    let mut full_month_target_total = ExactMinutes::ZERO;
    let mut category_minutes_by_name: HashMap<String, i64> = HashMap::new();
    let mut current_date = from;
    while current_date <= to {
        let holiday = holiday_map.get(&current_date).cloned();
        // When several absences cover the same day (only reachable through a
        // race or a manual database edit), the one that removes the day's work
        // target wins. `build_flextime_for_user` resolves overlaps the same
        // way; picking whichever row came back first made the month report and
        // the flextime ledger disagree about whether the day carried a target.
        // `min_by_key` keeps the first row among equals, so the non-overlapping
        // case is unchanged.
        let active_absence = approved_absence_rows
            .iter()
            .filter(|(_, abs_start, abs_end, _, _)| {
                current_date >= *abs_start && current_date <= *abs_end
            })
            .min_by_key(|(_, _, _, kind, _)| {
                u8::from(!absence_removes_target(&category_flags, kind))
            });
        let absence = active_absence.map(|(_, _, _, kind, _)| kind.clone());
        let absence_name = active_absence.map(|(_, _, _, _, name)| name.clone());
        let before_start = current_date < user.start_date;
        let after_today = current_date > today;
        // Only set for the balance pipelines: a day whose week is not fully
        // approved contributes nothing, exactly like a future day. Nor does a
        // day from a period in which the contract had no work target (an
        // assistant promoted later): there was no flextime account for its
        // hours to count towards, they were paid as they were.
        let left_out_of_balance = approved_weeks
            .map(|weeks| {
                !weeks.counts(current_date) || !weekly_hours_history.has_target_on(current_date)
            })
            .unwrap_or(false);

        // A day has a work target when it is a weekday within the user's contract,
        // not covered by a holiday or absence, and not in the future.
        let absence_blocks_target = absence
            .as_deref()
            .map(|kind| absence_removes_target(&category_flags, kind))
            .unwrap_or(false);
        // What this day asks for, decided by the one rule every target in the
        // app is built from. A holiday and a target-removing absence are this
        // caller's own reasons for the day to ask nothing.
        let full_target = crate::time_calc::scheduled_day_minutes(
            &schedule_history,
            current_date,
            user.start_date,
            holiday.is_some() || absence_blocks_target,
            // The hours in force on this day: a contract change must not
            // re-judge the weeks worked before it.
            weekly_hours_history.on(current_date),
        );
        // `target` is the same figure capped at today: a day still ahead, or one
        // in a week the balance pipelines have not approved, asks nothing yet.
        let target = if after_today || left_out_of_balance {
            ExactMinutes::ZERO
        } else {
            full_target
        };

        let mut entries: Vec<EntryDetail> = vec![];
        let mut actual = 0i64;
        let mut logged = 0i64;
        // Times of the approved and of all non-rejected crediting entries, for
        // the block-aware break deduction of each total.
        let mut approved_times: Vec<(Time, Time)> = vec![];
        let mut logged_times: Vec<(Time, Time)> = vec![];
        // Skip entry processing entirely for inactive/future/unapproved-week days.
        if !before_start && !after_today && !left_out_of_balance {
            for (
                start_time,
                end_time,
                category_name,
                category_color,
                _cat_id,
                counts_as_work,
                status,
                comment,
            ) in entries_by_date.get(&current_date).into_iter().flatten()
            {
                if status == "rejected" {
                    continue;
                }
                // Defensive: surface a 500 on malformed time strings rather than panicking.
                // The DB schema does not constrain the text format.
                let t_start = parse_report_time(start_time)?;
                let t_end = parse_report_time(end_time)?;
                let entry_minutes = t_end.duration_since(t_start).as_mins();
                // Actual work uses approved, crediting entries only.
                if *counts_as_work && status == "approved" {
                    actual += entry_minutes;
                    approved_times.push((t_start, t_end));
                }
                // Logged time is every crediting booking, drafts included:
                // rejected rows were skipped above. It used to leave drafts
                // out, so the Reports page read zero for a week the time page
                // showed as fully booked, under the very same "Logged" label.
                if *counts_as_work {
                    logged += entry_minutes;
                    logged_times.push((t_start, t_end));
                }
                // Category totals include every non-rejected entry regardless of
                // whether the category is crediting (user-guide: "Category
                // breakdowns show booked non-rejected time entries in scope").
                // Rejected entries were already skipped by the `continue` above.
                *category_minutes_by_name
                    .entry(category_name.clone())
                    .or_insert(0) += entry_minutes;
                entries.push(EntryDetail {
                    start_time: start_time.clone(),
                    end_time: end_time.clone(),
                    category: category_name.clone(),
                    color: category_color.clone(),
                    minutes: entry_minutes,
                    counts_as_work: *counts_as_work,
                    status: status.clone(),
                    comment: comment.clone(),
                });
            }
        }

        // Apply automatic break deduction: merge adjacent crediting entries into
        // continuous blocks and apply the highest applicable tier's deduction.
        let break_deduction = auto_break_cfg
            .as_deref()
            .map(|rules| time_calc::compute_day_auto_break(&approved_times, rules))
            .unwrap_or(0);
        let logged_break_deduction = auto_break_cfg
            .as_deref()
            .map(|rules| time_calc::compute_day_auto_break(&logged_times, rules))
            .unwrap_or(0);
        actual = (actual - break_deduction).max(0);
        logged = (logged - logged_break_deduction).max(0);

        // The day's share of the rounded total, not the rounded day: the days
        // then add up to the total the report states.
        let target_total_before = target_total.rounded();
        target_total += target;
        let day_target_min = target_total.rounded() - target_total_before;
        actual_total += actual;
        logged_total += logged;
        full_month_target_total += full_target;
        days.push(DayDetail {
            date: current_date,
            weekday: weekday_en(current_date).to_string(),
            entries,
            actual_min: actual,
            target_min: day_target_min,
            full_target_min: full_target.rounded(),
            absence,
            absence_name,
            holiday,
        });
        current_date += Days::new(1);
    }
    let weekly_hours = weekly_hours_history
        .spans(from.max(user.start_date), to)
        .into_iter()
        .map(|(span_from, weekly_hours)| WeeklyHoursSpan {
            from: span_from,
            weekly_hours,
        })
        .collect();
    Ok(MonthReport {
        user_id,
        month: label.into(),
        days,
        target_min: target_total.rounded(),
        exact_target: target_total,
        actual_min: actual_total,
        diff_min: actual_total - target_total.rounded(),
        logged_min: logged_total,
        full_month_target_min: full_month_target_total.rounded(),
        weekly_hours,
        category_totals: category_minutes_by_name,
        weeks_all_submitted: None,
        weeks_all_approved: None,
        weeks_submitted: None,
        weeks_total: None,
        current_week_status: None,
    })
}

/// The latest date a flextime adjustment may already have taken effect on.
///
/// Adjustments are authoritative the moment their effective date arrives, but
/// not before: a booking dated in the future must not already move a balance
/// rendered "as of" today. This bounds every adjustment query behind every
/// balance view, so they all answer the question the same way.
///
/// It is `today.max(start_date)`, not plain `today`: for a user whose contract
/// starts in the future, an opening balance is routinely booked on that future
/// start date ahead of time (`services::users::create` does exactly this), and
/// it must show up the moment a view reaches that date — plain `today` would
/// hide it until the person's actual first day, weeks after it was already
/// booked, and would show a balance of zero next to a ledger that already has
/// the carry-in on it. It is deliberately `start_date`, not the flextime
/// cutoff (which sits one day *before* start_date in this same situation,
/// having no approved week to point to yet): capping at the cutoff would
/// exclude the start date's own opening balance, the one thing this exists to
/// show. `validate_flextime_balance`'s separate `sum_from(cutoff + 1)` covers
/// everything after the cutoff up to (and beyond) today, so nothing here needs
/// its own upper-unbounded case.
pub async fn flextime_effective_through(
    pool: &crate::db::DatabasePool,
    user_start_date: Date,
) -> Date {
    crate::services::settings::app_today(pool)
        .await
        .max(user_start_date)
}

/// Build the per-day flextime ledger for an already-resolved user across
/// `from..=to`. Returns both the ledger days and the cutoff date (end of the
/// last fully approved week, or start_date-1 if none exists).
///
/// This is the data behind the `/reports/flextime` endpoint, factored out so
/// the timesheet PDF can reuse the exact same seeding and accumulation logic
/// for potentially many users within a single request without going through
/// the HTTP layer.
pub async fn build_flextime_for_user(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    from: Date,
    to: Date,
) -> AppResult<(Vec<FlextimeDay>, Date)> {
    // A flextime balance measures worked time against a work target, so a
    // contract that has none has no balance to show.
    if !crate::roles::has_work_target(&user.role, user.tracks_time) {
        return Ok((vec![], user.start_date - Days::new(1)));
    }
    let target_user_id = user.id;
    // Asked per day below, for the same reason as in the range report: this
    // walks a span that may contain a change of working days.
    let schedule_history = crate::services::work_schedules::history_for(
        pool,
        target_user_id,
        &user.role,
        user.tracks_time,
        user.workdays_per_week,
    )
    .await?;
    let weekly_hours_history = crate::services::work_schedules::weekly_hours_for(
        pool,
        target_user_id,
        &user.role,
        user.tracks_time,
        user.weekly_hours,
    )
    .await?;

    let reports_db = crate::repository::ReportDb::new(pool.clone());

    // Every week whose entries are all approved (end of last such week is the
    // cutoff). A day only ever contributes to the balance when its own week
    // is in this set — see `ApprovedWeeks`.
    let approved = approved_weeks(
        pool,
        target_user_id,
        user.start_date,
        user.workdays_per_week,
    )
    .await?;

    let effective_through = flextime_effective_through(pool, user.start_date).await;

    let adjustments_db = crate::repository::FlextimeAdjustmentDb::new(pool.clone());

    // Balance carried into `from`. Nothing exists before the contract start,
    // and an adjustment dated on `from` itself belongs to the per-day loop
    // below, not to the seed.
    //
    // Kept unrounded over the whole contract and rounded once per printed day,
    // so no fraction of a daily target is ever lost along the way.
    let mut balance = ExactMinutes::ZERO;
    if from > user.start_date {
        // Cap the *work* seed at the cutoff date so contributions beyond it
        // cannot leak into the seeded cumulative. Adjustments are deliberately
        // not capped at the cutoff (only at today, above): an admin booking is
        // an authoritative fact about the account, not something waiting for a
        // week to be approved.
        let work_seed_end = (from - Days::new(1)).min(approved.cutoff_date);
        let month_start = ymd(work_seed_end.year(), work_seed_end.month(), 1)
            .ok_or_else(|| AppError::BadRequest("date".into()))?;

        let balance_before_month = if month_start <= user.start_date {
            ExactMinutes::ZERO
        } else {
            let previous_month_end = month_start - Days::new(1);
            cumulative_at_month_end(
                pool,
                user,
                previous_month_end.year_number(),
                previous_month_end.month_number(),
                &approved,
            )
            .await?
        };

        let seed_from = std::cmp::max(month_start, user.start_date);
        if seed_from <= work_seed_end {
            let month_seed_report =
                build_range_for_balance(pool, user, seed_from, work_seed_end, "seed", &approved)
                    .await?;
            balance = balance_before_month + month_seed_report.exact_diff();
        } else {
            balance = balance_before_month;
        }
        // `balance_before_month` already covers adjustments up to the end of
        // the previous month, so only the partial month up to (but excluding)
        // `from` is still missing. Capped at `effective_through`: a booking
        // dated later in that gap has not taken effect yet.
        let adjustments_in_partial_month = adjustments_db
            .sum_in_range(
                target_user_id,
                user.start_date,
                seed_from,
                (from - Days::new(1)).min(effective_through),
            )
            .await?;
        balance += ExactMinutes::from_minutes(adjustments_in_partial_month);
    }

    // Adjustments landing inside the rendered range, keyed by the day they take
    // effect on. Ones dated before the contract start are reported on the start
    // date itself, which is where the ledger begins. Capped at
    // `effective_through` so a future-dated booking does not already count in
    // a range that reaches past it (this endpoint's `to` is caller-supplied
    // and not itself clamped) — every other balance view caps the same way.
    let adjustment_by_day: HashMap<Date, i64> = adjustments_db
        .totals_by_date(
            target_user_id,
            user.start_date,
            from,
            to.min(effective_through),
        )
        .await?
        .into_iter()
        .collect();

    let auto_break_cfg = load_auto_break_config(pool).await?;

    let time_entries_raw = reports_db
        .flextime_entries(target_user_id, from, to)
        .await?;

    // Accumulate per-day minutes and entry times (for block-aware break deduction).
    let mut approved_by_day: HashMap<Date, (i64, Vec<(Time, Time)>)> = HashMap::new();
    for (entry_date, start_time, end_time, status, counts_as_work) in time_entries_raw {
        if !counts_as_work || status != "approved" {
            continue;
        }
        let t_start = parse_report_time(&start_time)?;
        let t_end = parse_report_time(&end_time)?;
        let minutes = t_end.duration_since(t_start).as_mins();
        let entry = approved_by_day.entry(entry_date).or_insert((0, vec![]));
        entry.0 += minutes;
        entry.1.push((t_start, t_end));
    }

    // Apply automatic break deduction per day.
    let approved_crediting_minutes_by_day: HashMap<Date, i64> = approved_by_day
        .into_iter()
        .map(|(date, (raw_minutes, times))| {
            let deduction = auto_break_cfg
                .as_deref()
                .map(|rules| time_calc::compute_day_auto_break(&times, rules))
                .unwrap_or(0);
            (date, (raw_minutes - deduction).max(0))
        })
        .collect();

    let approved_absences = reports_db
        .approved_absence_rows(target_user_id, from, to)
        .await?;

    // Category flag lookup so each day can decide whether an approved absence
    // removes that day's work target.
    let category_flags = AbsenceCategoryFlags::load(pool).await?;

    // Expand absence ranges into a per-day map so each day can look up its kind in O(1).
    // If two absences overlap (possible via race/manual DB), prioritize the one that removes target.
    let mut absence_by_day: HashMap<Date, String> = HashMap::new();
    for (_absence_id, absence_start, absence_end, absence_kind, _absence_name) in approved_absences
    {
        let mut day = absence_start.max(from);
        while day <= absence_end.min(to) {
            let existing = absence_by_day.get(&day);
            let should_replace = match existing {
                None => true,
                Some(existing_kind) => {
                    let new_removes = absence_removes_target(&category_flags, &absence_kind);
                    let old_removes = absence_removes_target(&category_flags, existing_kind);
                    new_removes && !old_removes
                }
            };
            if should_replace {
                absence_by_day.insert(day, absence_kind.clone());
            }
            day += Days::new(1);
        }
    }

    let language = i18n::load_ui_language(pool).await.unwrap_or_default();

    let holiday_map: HashMap<Date, String> = reports_db
        .holiday_rows(from, to)
        .await?
        .into_iter()
        .map(|(date, name, local_name)| {
            (
                date,
                i18n::holiday_display_name(&language, name, local_name),
            )
        })
        .collect();

    let mut flextime_days = vec![];
    let mut current_date = from;
    while current_date <= to {
        let holiday = holiday_map.get(&current_date).cloned();
        let absence = absence_by_day.get(&current_date).cloned();
        let before_start = current_date < user.start_date;
        // The flextime balance only counts a day whose own week is fully
        // approved (see `ApprovedWeeks`) — not just "on or before the cutoff
        // date": a rejected or still-open week contributes nothing even when
        // an entirely different, later week has already been approved. A day
        // from a period without a work target counts for nothing either, as in
        // the balance pipelines of the range report.
        let left_out_of_balance =
            !approved.counts(current_date) || !weekly_hours_history.has_target_on(current_date);
        let absence_blocks_target = absence
            .as_deref()
            .map(|kind| absence_removes_target(&category_flags, kind))
            .unwrap_or(false);
        // The same rule as the range report, with one reason of its own: a day
        // whose week is not fully approved contributes nothing to a balance.
        let target = crate::time_calc::scheduled_day_minutes(
            &schedule_history,
            current_date,
            user.start_date,
            holiday.is_some() || absence_blocks_target || left_out_of_balance,
            weekly_hours_history.on(current_date),
        );
        let actual = if before_start || left_out_of_balance {
            0
        } else {
            approved_crediting_minutes_by_day
                .get(&current_date)
                .copied()
                .unwrap_or(0)
        };
        // Admin bookings apply on their effective date regardless of the
        // cutoff, and are folded into `diff_min` so that "yesterday's balance
        // plus today's diff" stays the definition of the running total — the
        // opening/closing balances in the PDF and CSV are derived that way.
        let adjustment = adjustment_by_day.get(&current_date).copied().unwrap_or(0);
        // The day's whole minutes are read off the rounded balance instead of
        // being rounded on their own. Rounding each day would leave the days
        // adding up to something else than the balance beside them.
        let balance_before_min = balance.rounded();
        balance += ExactMinutes::from_minutes(actual + adjustment) - target;
        let cumulative_min = balance.rounded();
        let day_diff_min = cumulative_min - balance_before_min;
        flextime_days.push(FlextimeDay {
            date: current_date,
            actual_min: actual,
            target_min: actual + adjustment - day_diff_min,
            adjustment_min: adjustment,
            diff_min: day_diff_min,
            cumulative_min,
            exact_balance: balance,
            absence,
            holiday,
        });
        current_date += Days::new(1);
    }
    Ok((flextime_days, approved.cutoff_date))
}

pub async fn build_range(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    from: Date,
    to: Date,
    label: &str,
) -> AppResult<MonthReport> {
    let repo_user = crate::repository::UserDb::new(pool.clone())
        .find_by_id(user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let user = crate::services::users::repo_user_to_auth_user(repo_user);
    build_range_with_user(pool, &user, from, to, label).await
}

/// Range report for the Reports page: [`build_range`] plus the Submissions
/// tile's week counts. The CSV and PDF paths keep using the plain
/// [`build_range`] — they do not show the tile and would pay for the extra
/// week scan on every rendered person.
pub async fn build_range_for_page(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    from: Date,
    to: Date,
    label: &str,
) -> AppResult<MonthReport> {
    let repo_user = crate::repository::UserDb::new(pool.clone())
        .find_by_id(user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let user = crate::services::users::repo_user_to_auth_user(repo_user);
    let mut report = build_range_with_user(pool, &user, from, to, label).await?;
    // A freely chosen range is a window somebody is looking through, not an
    // accounting period, so its boundary weeks are judged whole: a week that
    // reaches past the edge counts as handed in when it was handed in.
    attach_week_submission_counts(pool, &user, from, to, &mut report, None).await?;
    Ok(report)
}

/// Every week that overlaps the month and has already started.
///
/// The week currently being worked is one of them as soon as any of its days
/// belong to the month. Whether it is already *due* is a separate question that
/// the "is somebody behind?" checks answer with [`due_through`]: from its
/// Friday. Weeks that have not started at all are never judged: nobody can owe
/// a week that has not happened.
///
/// Which *days* of those weeks a check may look at is a separate question, and
/// the answer is always "the ones inside the period" — see [`JudgedDays`].
pub fn weeks_in_month_to_judge(month_start: Date, month_end: Date, today: Date) -> Vec<Date> {
    let first_monday = crate::time_calc::week_monday(month_start);
    let last_monday = crate::time_calc::week_monday(month_end);
    let mut mondays = Vec::new();
    let mut current = first_monday;
    while current <= last_monday {
        if current <= today {
            mondays.push(current);
        }
        current += Days::new(7);
    }
    mondays
}

/// Last day of a period that time evaluation is allowed to judge.
///
/// Time is judged in whole weeks, so the cut runs along a week boundary: a
/// period that is still running is judged up to the Sunday of the week being
/// worked — that week counts, but nothing beyond it, because a week that has
/// not started cannot be missing. A period that is already over is judged in
/// full; everything in it was due long ago.
pub fn judged_period_end(to: Date, today: Date) -> Date {
    if to < today {
        return to;
    }
    let running_week_sunday = crate::time_calc::week_monday(today) + Days::new(6);
    to.min(running_week_sunday)
}

/// Last day of `[.., to]` whose week can be asked for yet.
///
/// A week is due from its Friday: by then the working week is effectively over
/// and can be handed in. Before that, nobody is behind with it — they are still
/// working it. This is the one answer to "is somebody behind?" for every view
/// that gives that verdict: the Submissions card, the employee's own
/// Submissions tile (the month report's `weeks_all_submitted` pair), the team
/// report's column and the "x of y weeks" count. They used to disagree: the
/// card left the running week out while the others counted it from Monday, so
/// the same person read "up to date" on one screen and "weeks missing" on the
/// next, and almost everybody was behind on any day before Friday. The
/// month-end reminder already worked this way for the week straddling a
/// month's end (`unsubmitted_weeks_in_month`); now everything does.
///
/// A finished month is therefore judged in full — except, until its Friday, the
/// week that reaches into the new month.
pub fn due_through(to: Date, today: Date) -> Date {
    let running_monday = crate::time_calc::week_monday(today);
    let last_due_sunday = if today >= running_monday + Days::new(4) {
        running_monday + Days::new(6)
    } else {
        running_monday - Days::new(1)
    };
    to.min(last_due_sunday)
}

/// Adds every day of `[from, to]` on which the contract asked for no hours to
/// the days a completeness check excuses.
///
/// Such a day belongs to a stretch the person spent as an assistant, without
/// time tracking, or on a contract of zero weekly hours. Nobody asked them for
/// that week then (`roles::has_submission_obligation`), so nobody may ask for
/// it afterwards: once they became an employee, time tracking was switched back
/// on, or the hours were raised above zero, every week they had booked nothing
/// in turned into "weeks missing". The reminders chased those weeks, although
/// there was nothing to hand in.
pub(crate) fn excuse_days_without_target(
    excused_days: &mut std::collections::HashSet<Date>,
    weekly_hours: &crate::time_calc::WeeklyHoursHistory,
    from: Date,
    to: Date,
) {
    let mut day = from;
    while day <= to {
        // Reads as zero for a day without a work target, too.
        if weekly_hours.on(day) <= 0.0 {
            excused_days.insert(day);
        }
        day += Days::new(1);
    }
}

/// Fetches holidays, absent days, submitted dates, and incomplete dates for the
/// range covered by `complete_week_mondays`. Assumes the slice is non-empty.
///
/// `include_requested_absences` controls whether `requested` (pending) absences
/// are included in the absent-day set:
///  - `true` for the user-facing completeness nag and submission reminders: an
///    employee cannot log entries on days covered by a pending absence, so those
///    days must be excused to avoid an unsatisfiable requirement.
///  - `false` for the PDF-export gate: a pending absence means the month is not
///    yet settled; exporting it would produce a PDF where pending days show as
///    0-hour rows with a full daily target (unexplained deficit), because the
///    content side (`approved_absence_rows`) only shows finalized absences.
pub async fn load_week_check_data(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    complete_week_mondays: &[Date],
    include_requested_absences: bool,
) -> AppResult<(
    std::collections::HashSet<Date>,
    std::collections::HashSet<Date>,
    std::collections::HashSet<Date>,
    std::collections::HashSet<Date>,
    crate::time_calc::WorkScheduleHistory,
)> {
    let check_from = complete_week_mondays[0];
    let check_to = *complete_week_mondays.last().unwrap() + Days::new(6);
    let reports_db = crate::repository::ReportDb::new(pool.clone());
    let holiday_set = reports_db.holiday_set(check_from, check_to).await?;
    let absence_rows = if include_requested_absences {
        reports_db
            .absence_ranges_in_period(user_id, check_from, check_to)
            .await?
    } else {
        reports_db
            .finalized_absence_ranges_in_period(user_id, check_from, check_to)
            .await?
    };
    let category_flags = AbsenceCategoryFlags::load(pool).await?;
    let mut absent_days =
        expand_absence_date_set(&absence_rows, check_from, check_to, &category_flags);
    let submitted_dates = reports_db
        .submitted_dates_in_range(user_id, check_from, check_to)
        .await?;
    let incomplete_dates = reports_db
        .incomplete_dates_in_range(user_id, check_from, check_to)
        .await?;
    // Which weekdays this contract works, so a week is judged by its own
    // working days rather than by the whole Monday-to-Friday pool. Somebody on
    // Tuesday to Friday must not be asked to account for a Monday.
    let schedule = crate::services::work_schedules::contract_schedule(pool, user_id).await?;
    excuse_days_without_target(
        &mut absent_days,
        &schedule.weekly_hours,
        check_from,
        check_to,
    );
    Ok((
        holiday_set,
        absent_days,
        submitted_dates,
        incomplete_dates,
        schedule.history,
    ))
}

async fn load_export_week_check_data(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    complete_week_mondays: &[Date],
    month_start: Date,
    month_end: Date,
) -> AppResult<(
    std::collections::HashSet<Date>,
    std::collections::HashSet<Date>,
    std::collections::HashSet<Date>,
    std::collections::HashSet<Date>,
    crate::time_calc::WorkScheduleHistory,
)> {
    let check_from = complete_week_mondays[0];
    let check_to = *complete_week_mondays.last().unwrap() + Days::new(6);
    let reports_db = crate::repository::ReportDb::new(pool.clone());
    let holiday_set = reports_db.holiday_set(check_from, check_to).await?;
    let mut absence_rows = reports_db
        .finalized_absence_ranges_in_period(user_id, check_from, check_to)
        .await?;
    let outside_month_absences = reports_db
        .absence_ranges_in_period(user_id, check_from, check_to)
        .await?
        .into_iter()
        .filter(|(start_date, end_date, _)| *start_date < month_start || *end_date > month_end);
    absence_rows.extend(outside_month_absences);
    let category_flags = AbsenceCategoryFlags::load(pool).await?;
    let mut absent_days =
        expand_absence_date_set(&absence_rows, check_from, check_to, &category_flags);
    let submitted_dates = reports_db
        .submitted_dates_in_range(user_id, check_from, check_to)
        .await?;
    let incomplete_dates = reports_db
        .incomplete_dates_in_range(user_id, check_from, check_to)
        .await?;
    // Which weekdays this contract works, so a week is judged by its own
    // working days rather than by the whole Monday-to-Friday pool. Somebody on
    // Tuesday to Friday must not be asked to account for a Monday.
    let schedule = crate::services::work_schedules::contract_schedule(pool, user_id).await?;
    excuse_days_without_target(
        &mut absent_days,
        &schedule.weekly_hours,
        check_from,
        check_to,
    );
    Ok((
        holiday_set,
        absent_days,
        submitted_dates,
        incomplete_dates,
        schedule.history,
    ))
}

/// The slice of a week a completeness check is allowed to look at.
///
/// `None` judges the whole week — what the employee-facing views want, because
/// an employee hands in a week as one piece. A period clamps every day-level
/// question to the days inside it, which is the answer a month-scoped export
/// needs: the week carrying a month's last day reaches into the next month, and
/// those days belong to the next month's report, not this one. Without the
/// clamp, a draft booked on the 1st would hold the previous month's payroll
/// report hostage, and handing in the month's last day would be impossible
/// without also finishing a week that has not happened yet.
///
/// One thing outside the period does count: a day handed in *after* it settles
/// the days of the same week inside it (see [`week_is_accounted_for`]).
pub type JudgedDays = Option<(Date, Date)>;

fn day_is_judged(day: Date, judged: JudgedDays) -> bool {
    match judged {
        Some((from, to)) => day >= from && day <= to,
        None => true,
    }
}

/// Check whether a single week (given by its Monday) is accounted for.
///
/// Zerf judges recorded time in whole weeks, never in single days. Employees
/// hand in a week as one unit, so a single day carrying the required status
/// (submitted/approved) is proof that the whole week was handed in — no matter
/// how many days the person actually worked in it, and no matter how many
/// workdays per week their contract has. Counting days here would punish
/// everyone whose real working pattern is shorter than their contract's day
/// quota: a part-timer who does their whole week in two long days had every
/// week rejected as "incomplete" even though nothing was missing.
///
/// That proof reaches back over a month's end, but not forward. A week whose
/// days in the new month are handed in has been handed in, so a last day of the
/// old month without a booking is a day nobody worked, exactly as it would be in
/// the middle of a month. Looking at the old month's days alone left such a
/// month "weeks missing" for good: there was nothing left to submit in it, and
/// its timesheet was never archived. The other direction proves nothing, because
/// people are asked to hand in the last days of a month before the week is over:
/// the new month's days may simply not be booked yet.
///
/// A week without any such day is only accounted for when there was nothing to
/// hand in at all: every potential workday is a public holiday, covered by an
/// absence, or lies before the user's start date.
///
/// `workdays_per_week` therefore no longer acts as a quota. It only says which
/// days of the week can be workdays at all (Mon-Fri for regular contracts,
/// the full week for irregular ones), which the "nothing was due" branch needs.
///
/// Used by both `check_weeks_all_submitted` (checks for submitted/approved) and
/// the flextime balance cutoff (checks for fully approved entries).
fn week_is_accounted_for(
    week_monday: Date,
    holiday_set: &std::collections::HashSet<Date>,
    absent_days: &std::collections::HashSet<Date>,
    status_check_dates: &std::collections::HashSet<Date>,
    user_start_date: Date,
    history: &crate::time_calc::WorkScheduleHistory,
    judged: JudgedDays,
) -> bool {
    // One day with the required status carries the entire week, also when it lies
    // after the judged period (see above). A row from before the start date is
    // hidden everywhere and hands nothing in.
    let proof_from = judged.map_or(user_start_date, |(from, _)| from.max(user_start_date));
    if (0..7i64)
        .map(|d| week_monday + Days::new(d))
        .any(|day| day >= proof_from && status_check_dates.contains(&day))
    {
        return true;
    }

    // Nothing was handed in — that is only fine if nothing was due. An empty
    // iterator passes, which is the right answer for a week whose judged part
    // holds no days at all.
    (0..7i64)
        .map(|d| week_monday + Days::new(d))
        .filter(|day| day_is_judged(*day, judged))
        .all(|day| {
            !history.on(day).covers(day)
                || day < user_start_date
                || holiday_set.contains(&day)
                || absent_days.contains(&day)
        })
}

/// The set of weeks (identified by their Monday) that are "fully approved" —
/// see [`approved_weeks`] for the definition — plus the cutoff date derived
/// from them.
///
/// The flextime balance counts a day only when its own week is in this set.
/// This is deliberately *not* "every day up to a single cutoff date": a week
/// that is rejected or still awaiting approval contributes nothing, whether
/// it falls before or after some other, later week that did get approved.
/// Without this, a rejected week sitting behind a later approved one would
/// look like a real deficit purely because the scan that finds the cutoff
/// date jumps straight to the most recent approved week and stops there.
pub struct ApprovedWeeks {
    mondays: std::collections::HashSet<Date>,
    /// Sunday of the most recent approved week, or `user_start_date - 1` when
    /// none exists yet. This is the same value historically returned by
    /// `flex_balance_cutoff_date` — every "As of &lt;date&gt;" display keeps
    /// using it unchanged.
    pub cutoff_date: Date,
}

impl ApprovedWeeks {
    /// True when `date`'s ISO week is fully approved and therefore counts
    /// toward the flextime balance.
    pub fn counts(&self, date: Date) -> bool {
        self.mondays.contains(&crate::time_calc::week_monday(date))
    }
}

/// Determine every fully approved week in the user's history, and the cutoff
/// date derived from them (the Sunday of the most recent one).
///
/// A week is fully approved when:
/// 1. Every required workday has either an approved entry, is a holiday, covered
///    by an approved absence, or is before the user's start date.
/// 2. NO day in the week has any unapproved entry (draft, submitted, rejected).
/// 3. NO working day in the week is covered by an absence request still
///    waiting for a decision (see [`days_awaiting_absence_decision`]).
///
/// Unlike a plain "everything up to this date counts" cutoff, each week is
/// judged independently: a rejected or still-open week never gets folded into
/// the balance just because a later week was approved.
///
/// If no week is ever fully approved (e.g. a new employee, first week still
/// being worked), `cutoff_date` is `user_start_date - 1` (nothing counts yet).
pub async fn approved_weeks(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    user_start_date: Date,
    workdays_per_week: i16,
) -> AppResult<ApprovedWeeks> {
    let no_history = ApprovedWeeks {
        mondays: std::collections::HashSet::new(),
        cutoff_date: user_start_date - Days::new(1),
    };

    // No potential workday pool at all means there is no target to measure
    // against and so no balance to accumulate. (This is not the assistant
    // check it used to claim to be: assistants are stored with
    // `workdays_per_week = 7`, so that test never matched one. Their callers
    // return early on the role, which is the canonical switch.)
    if crate::time_calc::potential_workdays_per_week(workdays_per_week) == 0 {
        return Ok(no_history);
    }

    let schedule = crate::services::work_schedules::contract_schedule(pool, user_id).await?;
    let schedule_history = schedule.history;
    let today = crate::services::settings::app_today(pool).await;
    // Only weeks that are over are judged: the week being worked can still
    // gain entries, so "every required day is approved" would be a verdict on
    // an unfinished week. The week containing today therefore never qualifies,
    // which is simply the Monday before its own.
    let last_elapsed_week_monday = crate::time_calc::week_monday(today) - Days::new(7);
    // The first week is the one the contract starts in, on whichever weekday
    // that is. Comparing with the start date itself instead of its Monday kept
    // the first week of everybody who starts midweek out of the balance until
    // the week after it was over as well.
    let history_from = crate::time_calc::week_monday(user_start_date);

    if last_elapsed_week_monday < history_from {
        return Ok(no_history);
    }

    // Load all data for the entire history once.
    let reports_db = crate::repository::ReportDb::new(pool.clone());
    let history_to = last_elapsed_week_monday + Days::new(6);

    let holiday_set = reports_db.holiday_set(history_from, history_to).await?;
    let absence_rows = reports_db
        .finalized_absence_ranges_in_period(user_id, history_from, history_to)
        .await?;
    let category_flags = AbsenceCategoryFlags::load(pool).await?;
    let mut absent_days =
        expand_absence_date_set(&absence_rows, history_from, history_to, &category_flags);
    excuse_days_without_target(
        &mut absent_days,
        &schedule.weekly_hours,
        history_from,
        history_to,
    );
    let approved_dates = reports_db
        .approved_dates_in_range(user_id, history_from, history_to)
        .await?;
    let unapproved_dates = reports_db
        .unapproved_entry_dates_in_range(user_id, history_from, history_to)
        .await?;
    let undecided_absence_rows = reports_db
        .undecided_absence_ranges_in_period(user_id, history_from, history_to)
        .await?;
    let undecided_absence_days = days_awaiting_absence_decision(
        &undecided_absence_rows,
        &category_flags,
        history_from,
        history_to,
    );

    // Walk every elapsed week from the user's first week through the most
    // recent one, deciding approval independently for each. (`history_from`
    // may land a few days before `user_start_date` when the start date isn't
    // a Monday; `week_is_accounted_for` already treats days before the start
    // date as trivially covered, so that partial first week is judged
    // correctly too.)
    let mut mondays = std::collections::HashSet::new();
    let mut cutoff_date = user_start_date - Days::new(1);
    let mut current_monday = history_from;
    while current_monday <= last_elapsed_week_monday {
        // Rows before the start date are hidden everywhere, so nobody could
        // ever settle one: a forgotten draft there must not keep the first
        // week out of the balance for good.
        let week_has_unapproved = (0..7i64).any(|d| {
            let day = current_monday + Days::new(d);
            day >= user_start_date && unapproved_dates.contains(&day)
        });
        // An absence request nobody has decided yet leaves its week open, just
        // like a submitted entry does. Approving a vacation request takes the
        // day's target away, approving a cancellation brings it back, so the
        // week's figure is not known before the decision. Counting the week
        // anyway charged the requested day's full target against zero hours:
        // the balance showed a deficit that vanished the moment the request
        // was approved. A request on a day without a target (a day the
        // contract does not work, a public holiday, a day before the start
        // date) changes nothing, so it holds nothing back.
        let week_awaits_absence_decision = (0..7i64).any(|d| {
            let day = current_monday + Days::new(d);
            undecided_absence_days.contains(&day)
                && day >= user_start_date
                && schedule_history.on(day).covers(day)
                && !holiday_set.contains(&day)
        });
        if !week_has_unapproved
            && !week_awaits_absence_decision
            && week_is_accounted_for(
                current_monday,
                &holiday_set,
                &absent_days,
                &approved_dates,
                user_start_date,
                &schedule_history,
                None,
            )
        {
            mondays.insert(current_monday);
            let week_sunday = current_monday + Days::new(6);
            if week_sunday > cutoff_date {
                cutoff_date = week_sunday;
            }
        }
        current_monday += Days::new(7);
    }

    Ok(ApprovedWeeks {
        mondays,
        cutoff_date,
    })
}

/// Determine the cutoff date for flextime balance calculation: the Sunday of
/// the last fully approved week, or `user_start_date - 1` when none exists.
/// Thin wrapper around [`approved_weeks`] for callers that only need the
/// single date, not the full per-week detail.
pub async fn flex_balance_cutoff_date(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    user_start_date: Date,
    workdays_per_week: i16,
) -> AppResult<Date> {
    Ok(
        approved_weeks(pool, user_id, user_start_date, workdays_per_week)
            .await?
            .cutoff_date,
    )
}

/// Returns true when every week in `complete_week_mondays` is considered submitted.
#[allow(clippy::too_many_arguments)]
pub fn check_weeks_all_submitted(
    complete_week_mondays: &[Date],
    holiday_set: &std::collections::HashSet<Date>,
    absent_days: &std::collections::HashSet<Date>,
    submitted_dates: &std::collections::HashSet<Date>,
    incomplete_dates: &std::collections::HashSet<Date>,
    user_start_date: Date,
    history: &crate::time_calc::WorkScheduleHistory,
    judged: JudgedDays,
) -> bool {
    for &week_monday in complete_week_mondays {
        let has_incomplete = (0..7i64).any(|d| {
            let day = week_monday + Days::new(d);
            if day < user_start_date || !day_is_judged(day, judged) {
                return false;
            }
            incomplete_dates.contains(&day)
        });
        if has_incomplete {
            return false;
        }

        if !week_is_accounted_for(
            week_monday,
            holiday_set,
            absent_days,
            submitted_dates,
            user_start_date,
            history,
            judged,
        ) {
            return false;
        }
    }
    true
}

/// Returns `(all_submitted, all_approved)` for fully elapsed weeks in the month.
pub async fn submission_status_for_month(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    month_start: Date,
    month_end: Date,
    user_start_date: Date,
    submission_exempt: bool,
) -> AppResult<(bool, bool)> {
    let today = crate::services::settings::app_today(pool).await;
    // Only weeks that are due — from their Friday on, see [`due_through`] —
    // so the employee is not told weeks are missing while they are still
    // working the current one, and the dashboard, the team report and the
    // Submissions card all give the same verdict about the same month.
    let due_end = due_through(month_end, today);
    let reports_db = crate::repository::ReportDb::new(pool.clone());
    // Rows before the start date are hidden everywhere, so an entry still
    // waiting there is one nobody can decide.
    let visible_from = month_start.max(user_start_date);
    // Assistants and zero-weekly-hours users owe no weeks (see
    // `roles::has_submission_obligation`), but whatever they did book still
    // has to be handed in and decided.
    if submission_exempt {
        let handed_in = bookings_handed_in(&reports_db, user_id, visible_from, due_end).await?;
        let awaiting_approval = reports_db
            .has_pending_submitted_entries_in_range(user_id, visible_from, month_end)
            .await?;
        return Ok((handed_in, handed_in && !awaiting_approval));
    }
    let due_week_mondays = if due_end >= month_start {
        weeks_in_month_to_judge(month_start, due_end, today)
    } else {
        Vec::new()
    };
    if !due_week_mondays.is_empty() {
        // Include requested absences: the employee cannot log entries on pending
        // absence days, so those days must be excused to prevent an unsatisfiable
        // completeness requirement in the user-facing Submissions tile.
        let (holiday_set, absent_days, submitted_dates, incomplete_dates, schedule_history) =
            load_week_check_data(pool, user_id, &due_week_mondays, true).await?;
        // A month is a closed period, so only its own days are judged — the same
        // clamp `all_weeks_submitted_for_month` uses, so the dashboard and the team
        // report can never disagree about the same month. Without it a draft booked
        // on the 1st of the next month, or on the last days of the previous one,
        // left this month permanently "not submitted".
        if !check_weeks_all_submitted(
            &due_week_mondays,
            &holiday_set,
            &absent_days,
            &submitted_dates,
            &incomplete_dates,
            user_start_date,
            &schedule_history,
            Some((month_start, due_end)),
        ) {
            return Ok((false, false));
        }
    }
    // Likewise bounded to the month: an entry waiting for approval in a
    // neighbouring month says nothing about whether this month is approved.
    let has_pending = reports_db
        .has_pending_submitted_entries_in_range(user_id, visible_from, month_end)
        .await?;
    Ok((true, !has_pending))
}

/// Mirrors the frontend `weekStatus` helper (frontend/src/lib/domain/time.js)
/// exactly so the Dashboard/Reports tiles can't disagree with the Zeiterfassung
/// view. Returns one of: `draft | partial | submitted | approved | rejected`.
pub fn compute_current_week_status(
    has_draft: bool,
    has_submitted: bool,
    has_approved: bool,
    has_rejected: bool,
) -> &'static str {
    let any_non_draft = has_submitted || has_approved || has_rejected;
    if !has_draft && !any_non_draft {
        return "draft"; // no entries at all
    }
    if has_draft {
        return if any_non_draft { "partial" } else { "draft" };
    }
    if has_approved && !has_submitted && !has_rejected {
        return "approved";
    }
    if has_submitted {
        return "submitted";
    }
    if has_rejected && !has_approved && !has_submitted {
        return "rejected";
    }
    "partial"
}

/// Returns the current week's status as a string only when `today` falls inside
/// the report's month range. `None` for past/future months and for users without
/// a submission obligation (assistants and zero-weekly-hours non-assistants).
/// Mirrors `submission_exempt` from `submission_status_for_month` so the
/// dashboard's "current week open" warning is suppressed for the same users the
/// reminder system already exempts.
///
/// `None` as well for a week without a booking in which nothing is due, because
/// public holidays and absences cover every working day. Such a week has nothing
/// to submit; calling it a draft told somebody on sick leave or on holiday that
/// they still had a week to hand in.
pub async fn current_week_status(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    month_start: Date,
    month_end: Date,
    user_start_date: Date,
    submission_exempt: bool,
) -> AppResult<Option<String>> {
    if submission_exempt {
        return Ok(None);
    }
    let today = crate::services::settings::app_today(pool).await;
    if today < month_start || today > month_end {
        return Ok(None);
    }
    let week_monday = crate::time_calc::week_monday(today);
    let week_sunday = week_monday + Days::new(6);
    let reports_db = crate::repository::ReportDb::new(pool.clone());
    // From the start date on, like the time page this mirrors: earlier rows are
    // hidden there.
    let (has_draft, has_submitted, has_approved, has_rejected) = reports_db
        .week_status_flags(user_id, week_monday.max(user_start_date), week_sunday)
        .await?;
    let nothing_booked = !(has_draft || has_submitted || has_approved || has_rejected);
    if nothing_booked {
        // Requested absences are excused too, as everywhere the employee's own
        // completeness is shown: they cannot book on a day a request covers.
        let (holiday_set, absent_days, submitted_dates, incomplete_dates, schedule_history) =
            load_week_check_data(pool, user_id, &[week_monday], true).await?;
        let something_is_due = week_asks_for_submission(
            week_monday,
            &holiday_set,
            &absent_days,
            &submitted_dates,
            &incomplete_dates,
            user_start_date,
            &schedule_history,
            None,
        );
        if !something_is_due {
            return Ok(None);
        }
    }
    Ok(Some(
        compute_current_week_status(has_draft, has_submitted, has_approved, has_rejected)
            .to_string(),
    ))
}

pub async fn build_month(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    month: &str,
) -> AppResult<MonthReport> {
    let (from, to) = month_bounds(month)?;
    let repo_user = crate::repository::UserDb::new(pool.clone())
        .find_by_id(user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let user = crate::services::users::repo_user_to_auth_user(repo_user);
    let submission_exempt = !crate::roles::has_submission_obligation(&user.role, user.weekly_hours);
    let mut report = build_range_with_user(pool, &user, from, to, month).await?;
    let (all_submitted, all_approved) =
        submission_status_for_month(pool, user_id, from, to, user.start_date, submission_exempt)
            .await?;
    report.weeks_all_submitted = Some(all_submitted);
    report.weeks_all_approved = Some(all_approved);
    // A month is a closed period: its boundary weeks are judged on the days
    // that belong to it, so what is still being booked in the next month never
    // makes this one look unfinished.
    attach_week_submission_counts(pool, &user, from, to, &mut report, Some((from, to))).await?;
    // Pass the same submission_exempt flag used for month-level checks, so
    // zero-weekly-hours users are exempted from the current-week status nag
    // just as they are exempt from submission reminders and month-level checks.
    report.current_week_status =
        current_week_status(pool, user_id, from, to, user.start_date, submission_exempt).await?;
    Ok(report)
}

pub async fn build_month_without_submission_status(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    month: &str,
) -> AppResult<MonthReport> {
    let (from, to) = month_bounds(month)?;
    build_range(pool, user_id, from, to, month).await
}

pub fn validate_range(from: Date, to: Date) -> AppResult<()> {
    if from > to {
        return Err(AppError::BadRequest("from must not be after to.".into()));
    }
    // Inclusive range length = diff + 1. Max inclusive 366 days => diff <= 365.
    if (to - from).get_days() > 365 {
        return Err(AppError::BadRequest(
            "Date range must not exceed 366 days.".into(),
        ));
    }
    Ok(())
}

/// One account's approved absence usage for a member in the selected month.
#[derive(Serialize, Clone)]
pub struct LeaveAccountUsage {
    pub category_id: i64,
    pub taken_days: f64,
    pub planned_days: f64,
}

/// Metadata for one dynamically generated leave-account column.
#[derive(Serialize, Clone)]
pub struct LeaveAccountCategory {
    pub category_id: i64,
    pub name: String,
    pub color: String,
}

/// One row in the team report - one record per active team member.
#[derive(Serialize)]
pub struct TeamRow {
    pub user_id: i64,
    pub name: String,
    /// Target minutes for the report month (excluding weekends, holidays,
    /// absences and future days). For everyone with a flextime account only the
    /// days of fully approved weeks count, exactly as in their balance; for an
    /// assistant every day up to today does.
    pub target_min: i64,
    /// Actual minutes: approved time entries on the days `target_min` covers.
    pub actual_min: i64,
    /// Diff = actual - target for the report month, over the same days the
    /// flextime balance counts. Deliberately excludes admin bookings so the
    /// target/actual/diff triple stays consistent. None for assistants.
    pub diff_min: Option<i64>,
    /// Signed minutes booked by an admin with an effective date in the report
    /// month. Clients that present "how the balance moved this month" add this
    /// to `diff_min`; otherwise the movement would not match
    /// `flextime_balance_min`. None for assistants.
    pub adjustment_min: Option<i64>,
    /// Usage is keyed by account category id so duplicate names cannot merge
    /// unrelated account values in clients.
    pub leave_account_usage: Vec<LeaveAccountUsage>,
    /// Sick working-days in the report month.
    pub sick_days: f64,
    /// Cumulative flextime balance at the end of the report month, capped at
    /// the flextime cutoff (end of the last fully approved week). None for
    /// assistants.
    pub flextime_balance_min: Option<i64>,
    /// The date `flextime_balance_min` is stated as of: the earlier of the
    /// report month's end and the user's flextime cutoff. None for assistants.
    pub flextime_balance_as_of: Option<Date>,
    /// True when everything due in the month is handed in: every week due so
    /// far (from its Friday, see [`due_through`]) for people with a submission
    /// duty, every booking on a due day for those without one. The same
    /// verdict as the dashboard's Team submissions card.
    pub weeks_all_submitted: bool,
}

/// Explicitly structured team-report response. The client receives category
/// metadata once and binds every cell through `category_id`.
#[derive(Serialize)]
pub struct TeamReport {
    pub leave_account_categories: Vec<LeaveAccountCategory>,
    pub rows: Vec<TeamRow>,
}

/// What every row of one team report shares, loaded once before the rows are
/// built concurrently.
struct TeamReportContext {
    month: String,
    month_start: Date,
    month_end: Date,
    today: Date,
    leave_account_definitions: Vec<crate::repository::LeaveAccountDefinition>,
    /// Account-booked absence ranges per `(user, account)`.
    account_ranges_by_user: HashMap<(i64, i64), Vec<(Date, Date)>>,
}

/// The team report for `month`: one row per active, time-tracking member the
/// requester may see (admins everybody, team leads themselves and the people
/// they approve).
///
/// Only people whose contract had begun by the month's end are listed. A
/// month before somebody's start holds nothing of theirs — no hours, no
/// balance, no week to hand in — and listing them anyway filled every column
/// with a value that read like a verdict ("+0:00", "all weeks submitted"). The
/// dashboard's Team submissions card leaves them out for the same reason.
pub async fn build_team_report(
    app_state: &AppState,
    requester: &User,
    month: &str,
) -> AppResult<TeamReport> {
    let (month_start, month_end) = month_bounds(month)?;
    let team_members: Vec<User> = active_reportable_team_members(app_state, requester)
        .await?
        .into_iter()
        .filter(|member| member.start_date <= month_end)
        .collect();
    let today = crate::services::settings::app_today(&app_state.pool).await;

    // Load account columns and every account-booked absence range in two
    // bounded queries before fan-out. This avoids a user × account query
    // pattern as categories are added over time.
    let leave_account_definitions: Vec<_> = app_state
        .db
        .users
        .list_leave_account_definitions()
        .await?
        .into_iter()
        .filter(|definition| definition.start_year <= month_start.year_number())
        .collect();
    let account_ids: Vec<_> = leave_account_definitions
        .iter()
        .map(|definition| definition.category_id)
        .collect();
    let team_member_ids: Vec<_> = team_members.iter().map(|member| member.id).collect();
    let account_ranges = if team_member_ids.is_empty() || account_ids.is_empty() {
        Vec::new()
    } else {
        app_state
            .db
            .absences
            .leave_account_absence_ranges_for_users(
                &team_member_ids,
                &account_ids,
                month_start,
                month_end,
            )
            .await?
    };
    let mut account_ranges_by_user: HashMap<(i64, i64), Vec<(Date, Date)>> = HashMap::new();
    for range in account_ranges {
        account_ranges_by_user
            .entry((range.user_id, range.leave_account_category_id))
            .or_default()
            .push((range.start_date, range.end_date));
    }
    // Sent once at the top level rather than repeated per row — the client
    // binds every row's `leave_account_usage` entries back to a column via
    // `category_id`.
    let leave_account_categories: Vec<LeaveAccountCategory> = leave_account_definitions
        .iter()
        .map(|definition| LeaveAccountCategory {
            category_id: definition.category_id,
            name: definition.category_name.clone(),
            color: definition.color.clone(),
        })
        .collect();
    let context = std::sync::Arc::new(TeamReportContext {
        month: month.to_string(),
        month_start,
        month_end,
        today,
        leave_account_definitions,
        account_ranges_by_user,
    });

    // One Tokio task per team member so all per-user DB round-trips run
    // concurrently. A semaphore caps simultaneous DB-holding tasks at 8 so a
    // large team cannot exhaust the connection pool even under concurrency.
    let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(8));
    let handles: Vec<_> = team_members
        .into_iter()
        .map(|team_member| {
            let pool = app_state.pool.clone();
            let semaphore = semaphore.clone();
            let context = context.clone();
            tokio::spawn(async move {
                let _permit = semaphore.acquire().await.expect("semaphore closed");
                team_row(&pool, &team_member, &context).await
            })
        })
        .collect();

    // Await handles in spawn order (preserves team_members ordering). On
    // error, abort any not-yet-awaited handles so they release their DB
    // connections instead of running detached until the pool times out.
    let mut result: AppResult<Vec<TeamRow>> = Ok(Vec::with_capacity(handles.len()));
    for (index, handle) in handles.into_iter().enumerate() {
        if result.is_err() {
            handle.abort();
            continue;
        }
        match handle.await {
            Ok(Ok(row)) => result.as_mut().unwrap().push(row),
            Ok(Err(error)) => result = Err(error),
            Err(_) => {
                result = Err(AppError::Internal(format!(
                    "team report task {index} panicked"
                )))
            }
        }
    }

    Ok(TeamReport {
        leave_account_categories,
        rows: result?,
    })
}

/// One person's row of the team report.
async fn team_row(
    pool: &crate::db::DatabasePool,
    team_member: &User,
    context: &TeamReportContext,
) -> AppResult<TeamRow> {
    let team_member_is_assistant = is_assistant_role(&team_member.role);
    // Who owes weeks at all. Unlike `team_member_is_assistant`, which stays
    // role-only for the flextime fields below, this also covers contracts
    // without weekly hours (see `roles::has_submission_obligation`).
    let team_member_submission_exempt =
        !crate::roles::has_submission_obligation(&team_member.role, team_member.weekly_hours);
    let absence_count_start = context.month_start.max(team_member.start_date);
    // Taken includes today; everything the month still holds after it is planned.
    let taken_end = context.today.min(context.month_end);

    let mut leave_account_usage = Vec::with_capacity(context.leave_account_definitions.len());
    for definition in &context.leave_account_definitions {
        let ranges = context
            .account_ranges_by_user
            .get(&(team_member.id, definition.category_id))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        // Count the whole month once and then split the counted days at
        // today. Counting "up to today" and "from tomorrow" as two windows
        // applies the weekly cap to each of them, so a week off that happens
        // to straddle today was billed twice.
        let counted_days = crate::services::absence_balance::counted_workdays_for_user(
            pool,
            team_member.id,
            ranges,
            absence_count_start,
            context.month_end,
        )
        .await?;
        let taken_days = counted_days.iter().filter(|day| **day <= taken_end).count() as f64;
        let planned_days = counted_days.len() as f64 - taken_days;
        leave_account_usage.push(LeaveAccountUsage {
            category_id: definition.category_id,
            taken_days,
            planned_days,
        });
    }

    let sick_days = if absence_count_start <= taken_end {
        crate::services::absence_balance::auto_approve_workdays(
            pool,
            team_member.id,
            absence_count_start,
            taken_end,
        )
        .await?
    } else {
        0.0
    };

    let weeks_all_submitted = all_weeks_submitted_for_month_as_of(
        pool,
        team_member.id,
        context.month_start,
        context.month_end,
        team_member.start_date,
        team_member_submission_exempt,
        context.today,
    )
    .await?;

    if team_member_is_assistant {
        // No flextime account: the month's plain figures, every day up to
        // today, and nothing that belongs to a balance.
        let month_report =
            build_month_without_submission_status(pool, team_member.id, &context.month).await?;
        return Ok(TeamRow {
            user_id: team_member.id,
            name: format!("{} {}", team_member.first_name, team_member.last_name),
            target_min: month_report.target_min,
            actual_min: month_report.actual_min,
            diff_min: None,
            adjustment_min: None,
            leave_account_usage,
            sick_days,
            flextime_balance_min: None,
            flextime_balance_as_of: None,
            weeks_all_submitted,
        });
    }

    // The overtime rows of the month's year, so the balance reflects the end
    // of the selected month, not today. The rows stop contributing after the
    // flextime cutoff (end of the last fully approved week), so the month's
    // row holds the balance as of the earlier of its end and the cutoff.
    let approved = approved_weeks(
        pool,
        team_member.id,
        team_member.start_date,
        team_member.workdays_per_week,
    )
    .await?;
    let cutoff_date = approved.cutoff_date;
    let overtime_rows = build_overtime_rows_with_cutoff(
        pool,
        team_member,
        context.month_start.year_number(),
        &approved,
    )
    .await?;
    let month_row = overtime_rows.iter().find(|row| row.month == context.month);
    // A booking dated later than today has not moved the balance yet.
    let adjustments_through = context
        .month_end
        .min(flextime_effective_through(pool, team_member.start_date).await);
    let flextime_balance_min = match month_row {
        Some(row) => row.cumulative_min,
        // No row for the month: it is still ahead of today. Its own days add
        // nothing yet, but everything worked so far still counts, so the
        // balance is the one standing at its end. Taking the admin bookings
        // alone dropped every hour worked, next to the same "as of" date the
        // current month showed with the full balance.
        None => cumulative_at_month_end(
            pool,
            team_member,
            context.month_start.year_number(),
            context.month_start.month_number(),
            &approved,
        )
        .await?
        .rounded(),
    };
    // (target, actual, diff) of the month as the balance counts it: only
    // fully approved weeks, on the target side as well as on the hours side.
    // Read off the very row the balance is, so the Monthly diff column and the
    // balance beside it never disagree about which weeks are in. Comparing
    // every day's target up to today with the approved hours alone showed
    // each week still waiting for approval as a full week of missing time.
    let (target_min, actual_min, diff_min) = month_row
        .map(|row| (row.target_min, row.actual_min, row.diff_min))
        .unwrap_or((0, 0, 0));
    // Capped at today like the balance itself: a booking dated later this
    // month has not moved it yet, so counting it here would make the monthly
    // diff disagree with the balance beside it.
    let adjustment_min = flextime_adjustments_in_range(
        pool,
        team_member.id,
        team_member.start_date,
        context.month_start,
        adjustments_through,
    )
    .await?;

    Ok(TeamRow {
        user_id: team_member.id,
        name: format!("{} {}", team_member.first_name, team_member.last_name),
        target_min,
        actual_min,
        diff_min: Some(diff_min),
        adjustment_min: Some(adjustment_min),
        leave_account_usage,
        sick_days,
        flextime_balance_min: Some(flextime_balance_min),
        flextime_balance_as_of: Some(context.month_end.min(cutoff_date)),
        weeks_all_submitted,
    })
}

/// Minutes per category for one person, or — with `user_id` omitted — for
/// everybody in the requester's team scope (leads only).
///
/// Every booking that was not rejected counts, whatever its status and whether
/// or not its category counts as work: a breakdown shows what the time was
/// spent on, not what it was credited as. Only days up to today count.
pub async fn category_totals(
    app_state: &AppState,
    requester: &User,
    user_id: Option<i64>,
    from: Date,
    to: Date,
) -> AppResult<Vec<CategoryTotal>> {
    validate_range(from, to)?;
    let effective_to = to.min(crate::services::settings::app_today(&app_state.pool).await);
    if from > effective_to {
        return Ok(Vec::new());
    }
    // Non-leads must name a user: the team aggregate is a lead's view.
    let target_user_id = match user_id {
        Some(user_id) => {
            assert_can_access_user(app_state, requester, user_id).await?;
            Some(user_id)
        }
        None if requester.is_lead() => None,
        None => return Err(AppError::Forbidden),
    };
    let rows = app_state
        .db
        .reports
        .category_rows_for_scope(
            requester.id,
            requester.is_admin(),
            target_user_id,
            from,
            effective_to,
        )
        .await?;
    let mut minutes_by_category: HashMap<(String, String), i64> = HashMap::new();
    for (category, color, start_time, end_time) in rows {
        *minutes_by_category.entry((category, color)).or_insert(0) +=
            entry_minutes(&start_time, &end_time)?;
    }
    Ok(sorted_category_totals(minutes_by_category))
}

/// The team tab's category matrix: one row per member of the requester's team
/// scope whose contract had begun by the end of the period — the people the
/// team report beside it lists — counted like [`category_totals`].
pub async fn team_category_report(
    app_state: &AppState,
    requester: &User,
    from: Date,
    to: Date,
) -> AppResult<Vec<UserCategoryRow>> {
    validate_range(from, to)?;
    let effective_to = to.min(crate::services::settings::app_today(&app_state.pool).await);
    if from > effective_to {
        return Ok(Vec::new());
    }
    let members = app_state
        .db
        .reports
        .team_category_members(requester.id, requester.is_admin(), to)
        .await?;
    let rows = app_state
        .db
        .reports
        .team_category_entry_rows(requester.id, requester.is_admin(), from, effective_to)
        .await?;
    let mut minutes_by_user: HashMap<i64, HashMap<(String, String), i64>> = HashMap::new();
    for (user_id, category, color, start_time, end_time) in rows {
        *minutes_by_user
            .entry(user_id)
            .or_default()
            .entry((category, color))
            .or_insert(0) += entry_minutes(&start_time, &end_time)?;
    }
    Ok(members
        .into_iter()
        .map(|(user_id, first_name, last_name)| UserCategoryRow {
            user_id,
            name: format!("{first_name} {last_name}"),
            categories: sorted_category_totals(
                minutes_by_user.remove(&user_id).unwrap_or_default(),
            ),
        })
        .collect())
}

/// Raw minutes of one booking, as stored.
fn entry_minutes(start_time: &str, end_time: &str) -> AppResult<i64> {
    Ok(parse_report_time(end_time)?
        .duration_since(parse_report_time(start_time)?)
        .as_mins())
}

fn sorted_category_totals(
    minutes_by_category: HashMap<(String, String), i64>,
) -> Vec<CategoryTotal> {
    let mut totals: Vec<CategoryTotal> = minutes_by_category
        .into_iter()
        .map(|((category, color), minutes)| CategoryTotal {
            category,
            color,
            minutes,
        })
        .collect();
    sort_categories_desc(&mut totals);
    totals
}

#[derive(Serialize)]
pub struct CategoryTotal {
    pub category: String,
    pub color: String,
    pub minutes: i64,
}

pub fn parse_report_time(raw: &str) -> AppResult<Time> {
    time_calc::parse_stored_time(raw)
}

// Type alias for the 8-field tuple stored per time entry after stripping the date.
type RawEntryRow = (
    Date,
    String,
    String,
    String,
    String,
    i64,
    bool,
    String,
    Option<String>,
);

type RawEntryTuple = (
    String,
    String,
    String,
    String,
    i64,
    bool,
    String,
    Option<String>,
);

/// Pre-groups raw time entry rows (as fetched from the DB) by date.
/// Allows O(1) per-day lookup instead of scanning the full list for each day.
pub fn group_entries_by_date(rows: Vec<RawEntryRow>) -> HashMap<Date, Vec<RawEntryTuple>> {
    let mut map: HashMap<Date, Vec<RawEntryTuple>> = HashMap::new();
    for (date, start, end, category, color, cat_id, counts_as_work, status, comment) in rows {
        map.entry(date).or_default().push((
            start,
            end,
            category,
            color,
            cat_id,
            counts_as_work,
            status,
            comment,
        ));
    }
    map
}

/// Expands a list of (start, end, slug) date ranges into a flat set of individual
/// dates clamped to `[from, to]`.
///
/// All absence statuses that block time-entry creation (requested, approved,
/// cancellation_pending) are included — including flextime-cost (flextime-reduction)
/// absences. Although a flextime-reduction day keeps its work target in the overtime
/// ledger, the user cannot log entries on it (`validate_entry` rejects any entry
/// on a day covered by a non-auto-approve absence). Excluding flextime-cost days
/// would make those weeks permanently unsubmittable: the completeness check would
/// demand entries that the entry validator forbids. The `absence_removes_target`
/// function (used in reporting) is separate and still correctly reports that
/// flextime-cost days keep their target.
///
/// `category_flags` is retained as a parameter to avoid a breaking signature change
/// and to allow future per-category overrides; it is currently unused.
pub fn expand_absence_date_set(
    ranges: &[(Date, Date, String)],
    from: Date,
    to: Date,
    _category_flags: &AbsenceCategoryFlags,
) -> std::collections::HashSet<Date> {
    let mut set = std::collections::HashSet::new();
    for (range_start, range_end, _kind) in ranges {
        let mut day = (*range_start).max(from);
        while day <= (*range_end).min(to) {
            set.insert(day);
            day += Days::new(1);
        }
    }
    set
}

/// The days in `[from, to]` covered by an absence request still waiting for a
/// decision, as far as that decision changes their target.
///
/// A flextime-cost category keeps the day's target whether the request is
/// approved or not: the day off is paid for out of the balance either way. Its
/// request therefore changes nothing the balance shows and is left out.
/// Holding its week back would also hide the hours worked on the other days of
/// that week, which are exactly what the request is meant to be paid from: the
/// floor check run when the request is approved would no longer see them and
/// could refuse a day off the person has in fact earned.
fn days_awaiting_absence_decision(
    undecided_ranges: &[(Date, Date, String)],
    category_flags: &AbsenceCategoryFlags,
    from: Date,
    to: Date,
) -> std::collections::HashSet<Date> {
    let target_changing_ranges: Vec<(Date, Date, String)> = undecided_ranges
        .iter()
        .filter(|(_, _, kind)| absence_removes_target(category_flags, kind))
        .cloned()
        .collect();
    expand_absence_date_set(&target_changing_ranges, from, to, category_flags)
}

/// Sorts category totals descending by minutes, then ascending by name.
pub fn sort_categories_desc(cats: &mut [CategoryTotal]) {
    cats.sort_by(|a, b| {
        b.minutes
            .cmp(&a.minutes)
            .then_with(|| a.category.cmp(&b.category))
    });
}

/// One month of the overtime overview.
///
/// All figures are whole minutes read off the rounded balance, so each row's
/// `diff_min` and `adjustment_min` lead exactly from the previous balance to
/// this one.
#[derive(Serialize)]
pub struct MonthRow {
    pub month: String,
    pub target_min: i64,
    pub actual_min: i64,
    /// Worked minus target for the month. Deliberately excludes admin
    /// bookings so the triple target/actual/diff stays internally consistent.
    pub diff_min: i64,
    /// Signed minutes booked by an admin with an effective date in this month.
    pub adjustment_min: i64,
    /// Running balance at the end of this month: every earlier month's
    /// `diff_min` and `adjustment_min`, plus this month's.
    pub cumulative_min: i64,
    /// `cumulative_min` before rounding, for whoever keeps counting from it.
    #[serde(skip)]
    pub exact_balance: ExactMinutes,
}

/// Monthly overtime rows for one calendar year, plus the flextime cutoff date
/// they were built with (see [`flex_balance_cutoff_date`]). Callers show that
/// date next to the balance so the number is never read as "as of today".
pub async fn build_overtime_rows_for_year(
    pool: &crate::db::DatabasePool,
    target_user_id: i64,
    year: i32,
) -> AppResult<(Vec<MonthRow>, Date)> {
    let repo_user = crate::repository::UserDb::new(pool.clone())
        .find_by_id(target_user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    // Assistant role is the canonical source for "no flextime account" behavior.
    // They get no rows and no meaningful cutoff, so skip the cutoff scan too.
    if is_assistant_role(&repo_user.role) {
        return Ok((vec![], repo_user.start_date - Days::new(1)));
    }
    let user = crate::services::users::repo_user_to_auth_user(repo_user);
    let approved = approved_weeks(
        pool,
        target_user_id,
        user.start_date,
        user.workdays_per_week,
    )
    .await?;
    let rows = build_overtime_rows_with_cutoff(pool, &user, year, &approved).await?;
    Ok((rows, approved.cutoff_date))
}

/// Builds a single month's balance contribution. Every day counts only when
/// its own week is in `approved` (see `ApprovedWeeks`); the month is also
/// capped at the cutoff date purely to bound the query range — no week after
/// the cutoff can ever be approved, since the cutoff *is* the Sunday of the
/// most recent approved week.
async fn month_contribution_up_to_cutoff(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    month_label: &str,
    approved: &ApprovedWeeks,
) -> AppResult<MonthReport> {
    let (month_start, month_end) = month_bounds(month_label)?;
    let capped_end = month_end.min(approved.cutoff_date);
    if capped_end < month_start {
        // The whole month lies after the cutoff: no balance contribution yet.
        return Ok(MonthReport {
            user_id: user.id,
            month: month_label.to_string(),
            days: vec![],
            target_min: 0,
            exact_target: ExactMinutes::ZERO,
            actual_min: 0,
            diff_min: 0,
            logged_min: 0,
            full_month_target_min: 0,
            weekly_hours: Vec::new(),
            category_totals: HashMap::new(),
            weeks_all_submitted: None,
            weeks_all_approved: None,
            weeks_submitted: None,
            weeks_total: None,
            current_week_status: None,
        });
    }
    build_range_for_balance(pool, user, month_start, capped_end, month_label, approved).await
}

/// Same as [`build_overtime_rows_for_year`] but with an already-resolved
/// [`ApprovedWeeks`], so callers that computed it once (the flextime ledger,
/// the absence-balance guard) do not pay for the underlying week scan again.
async fn build_overtime_rows_with_cutoff(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    year: i32,
    approved: &ApprovedWeeks,
) -> AppResult<Vec<MonthRow>> {
    let target_user_id = user.id;
    let user_start_date = user.start_date;
    let today = crate::services::settings::app_today(pool).await;
    let current_year = today.year_number();
    // Cap the loop so future months (with zero actuals but full targets) do not
    // produce large artificial deficits in the cumulative balance. Months
    // between the cutoff and today are still listed (with a zero contribution)
    // so the client can keep addressing rows by month.
    let max_month: u32 = if year < current_year {
        12
    } else if year == current_year {
        today.month_number()
    } else {
        // Future year - nothing has been worked yet.
        return Ok(vec![]);
    };

    // Admin bookings, bucketed by the month they take effect in. Fetched once
    // for the user's whole history because the loops below walk every month
    // since their start date anyway. Adjustments dated before the start date
    // are reported in the start month, so the loops can never skip one.
    let adjustment_by_month: HashMap<String, i64> =
        crate::repository::FlextimeAdjustmentDb::new(pool.clone())
            .totals_by_month(
                target_user_id,
                user_start_date,
                flextime_effective_through(pool, user_start_date).await,
            )
            .await?
            .into_iter()
            .collect();

    let first_month_in_year = if user_start_date.year_number() == year {
        user_start_date.month_number()
    } else if user_start_date.year_number() > year {
        // User hasn't started yet in this year: nothing to show.
        return Ok(vec![]);
    } else {
        1
    };

    let mut month_rows = vec![];
    // Accumulate all prior-year months to seed the running overtime balance.
    // It starts at zero: a carry-in balance is now an ordinary adjustment
    // dated on the start date, so the start month's bucket already holds it.
    // It is kept unrounded, like the ledger's, and rounded once per row.
    let mut balance = ExactMinutes::ZERO;
    for prior_year in user_start_date.year_number()..year {
        let prior_year_first_month = if prior_year == user_start_date.year_number() {
            user_start_date.month_number()
        } else {
            1
        };
        for prior_month in prior_year_first_month..=12 {
            let month_label = format!("{:04}-{:02}", prior_year, prior_month);
            let month_report =
                month_contribution_up_to_cutoff(pool, user, &month_label, approved).await?;
            let adjustment_min = adjustment_by_month.get(&month_label).copied().unwrap_or(0);
            balance += month_report.exact_diff() + ExactMinutes::from_minutes(adjustment_min);
        }
    }

    for month_num in first_month_in_year..=max_month {
        let month_label = format!("{:04}-{:02}", year, month_num);
        let month_report =
            month_contribution_up_to_cutoff(pool, user, &month_label, approved).await?;
        let adjustment_min = adjustment_by_month.get(&month_label).copied().unwrap_or(0);
        let balance_before_min = balance.rounded();
        balance += month_report.exact_diff() + ExactMinutes::from_minutes(adjustment_min);
        let cumulative_min = balance.rounded();
        let diff_min = cumulative_min - balance_before_min - adjustment_min;
        month_rows.push(MonthRow {
            month: month_label,
            target_min: month_report.actual_min - diff_min,
            actual_min: month_report.actual_min,
            diff_min,
            adjustment_min,
            cumulative_min,
            exact_balance: balance,
        });
    }

    Ok(month_rows)
}

/// Cumulative flextime balance at the end of `year-month`. Worked time only
/// counts through `approved.cutoff_date` (the end of the last fully approved
/// week), and only for days whose own week is approved; admin bookings count
/// on their effective date. Callers pass `approved` in because they have
/// already resolved it for the same user.
///
/// The balance is unrounded, because the ledger keeps counting from it.
pub async fn cumulative_at_month_end(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    year: i32,
    month: u32,
    approved: &ApprovedWeeks,
) -> AppResult<ExactMinutes> {
    let target_user_id = user.id;
    let user_start_date = user.start_date;
    let month_end = month_end_date(year, month)?;
    let adjustments_db = crate::repository::FlextimeAdjustmentDb::new(pool.clone());
    // The balance is always "worked contributions so far + admin bookings so
    // far". Every early return below is a case where the worked part is
    // provably zero, leaving just the bookings.
    //
    // Capped at the month end as well as at the date bookings can have taken
    // effect by: for the current month the month end is still ahead, and a
    // booking dated later in it has not moved the balance yet. The second
    // bound is `flextime_effective_through`, the same one the ledger itself
    // uses, so a carry-in booked on a start date still to come is not counted
    // here as zero while the ledger already shows it.
    let adjustments_cutoff = month_end.min(flextime_effective_through(pool, user_start_date).await);
    let adjustments_through_month_end = ExactMinutes::from_minutes(
        adjustments_db
            .sum_through(target_user_id, user_start_date, adjustments_cutoff)
            .await?,
    );

    if year < user_start_date.year_number()
        || (year == user_start_date.year_number() && month < user_start_date.month_number())
    {
        return Ok(adjustments_through_month_end);
    }
    // Nothing has been approved yet, so no worked time counts.
    if approved.cutoff_date < user_start_date {
        return Ok(adjustments_through_month_end);
    }

    let cutoff_year = approved.cutoff_date.year_number();
    // Beyond the cutoff year there is nothing left to accumulate, so the last
    // row of the cutoff's own year already holds the final worked balance.
    let rows = build_overtime_rows_with_cutoff(pool, user, year.min(cutoff_year), approved).await?;
    let Some(last_row) = rows.last() else {
        return Ok(adjustments_through_month_end);
    };

    if year > cutoff_year || (year == cutoff_year && month > approved.cutoff_date.month_number()) {
        // The requested month lies past the last row. Worked time cannot grow
        // any further, so take that row's balance and swap its bookings for
        // the ones in effect at the requested month end.
        // Capped the same way the row itself was built, otherwise this
        // subtraction would remove bookings the row never counted.
        let last_row_end = month_bounds(&last_row.month)?
            .1
            .min(flextime_effective_through(pool, user_start_date).await);
        let adjustments_through_last_row = ExactMinutes::from_minutes(
            adjustments_db
                .sum_through(target_user_id, user_start_date, last_row_end)
                .await?,
        );
        return Ok(
            last_row.exact_balance - adjustments_through_last_row + adjustments_through_month_end
        );
    }

    let key = format!("{:04}-{:02}", year, month);
    if let Some(row) = rows.iter().find(|row| row.month == key) {
        return Ok(row.exact_balance);
    }

    // Defensive: the only way to miss the row is a month before the user's
    // first listed month of that year, where no worked time exists yet.
    Ok(adjustments_through_month_end)
}

/// Signed flextime-adjustment minutes taking effect within `[from, to]`.
pub async fn flextime_adjustments_in_range(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    ledger_start: Date,
    from: Date,
    to: Date,
) -> AppResult<i64> {
    crate::repository::FlextimeAdjustmentDb::new(pool.clone())
        .sum_in_range(user_id, ledger_start, from, to)
        .await
}

/// Last calendar day of `year-month`.
fn month_end_date(year: i32, month: u32) -> AppResult<Date> {
    ymd(
        year,
        month,
        crate::time_calc::last_day_of_month(year, month),
    )
    .ok_or_else(|| AppError::BadRequest("date".into()))
}

/// Checks whether the working weeks overlapping the given month have been
/// submitted for the user.
///
/// Every week overlapping the month counts once it is due — from its Friday,
/// see [`due_through`]. The week straddling the month's end belongs to this
/// month as soon as any of its days do, and those days are what the month is
/// missing. Only the month's own days are judged, so what is still being
/// booked in the next month never reflects on this one.
pub async fn all_weeks_submitted_for_month(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    month_start: Date,
    month_end: Date,
    user_start_date: Date,
    submission_exempt: bool,
) -> AppResult<bool> {
    let today = crate::services::settings::app_today(pool).await;
    all_weeks_submitted_for_month_as_of(
        pool,
        user_id,
        month_start,
        month_end,
        user_start_date,
        submission_exempt,
        today,
    )
    .await
}

/// [`all_weeks_submitted_for_month`] for a caller that already knows today's
/// date — one that judges many people in a row and should not read it again
/// for each of them.
pub async fn all_weeks_submitted_for_month_as_of(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    month_start: Date,
    month_end: Date,
    user_start_date: Date,
    submission_exempt: bool,
    today: Date,
) -> AppResult<bool> {
    // Only weeks that are due, from their Friday on — see [`due_through`].
    let due_end = due_through(month_end, today);
    if due_end < month_start {
        return Ok(true);
    }
    // Assistants and zero-weekly-hours users owe no weeks (see
    // `roles::has_submission_obligation`), so a week they booked nothing in
    // is no gap. What they did book still has to be handed in.
    if submission_exempt {
        let reports_db = crate::repository::ReportDb::new(pool.clone());
        return bookings_handed_in(
            &reports_db,
            user_id,
            month_start.max(user_start_date),
            due_end,
        )
        .await;
    }
    let complete_week_mondays = weeks_in_month_to_judge(month_start, due_end, today);
    if complete_week_mondays.is_empty() {
        return Ok(true);
    }
    let (holiday_set, absent_days, submitted_dates, incomplete_dates, schedule_history) =
        load_week_check_data(pool, user_id, &complete_week_mondays, true).await?;
    Ok(check_weeks_all_submitted(
        &complete_week_mondays,
        &holiday_set,
        &absent_days,
        &submitted_dates,
        &incomplete_dates,
        user_start_date,
        &schedule_history,
        Some((month_start, due_end)),
    ))
}

/// Whether everything somebody without a submission duty booked on the due
/// days `[from, due_end]` is handed in: no draft and no rejection nobody
/// corrected. It is the verdict the dashboard's Team submissions card gives
/// those people, so the card, the team report and the month report agree.
/// Calling them handed in regardless left an assistant green in the reports
/// while the card already showed the draft that held up the payroll report.
async fn bookings_handed_in(
    reports_db: &crate::repository::ReportDb,
    user_id: i64,
    from: Date,
    due_end: Date,
) -> AppResult<bool> {
    if due_end < from {
        return Ok(true);
    }
    Ok(!reports_db
        .has_unsubmitted_time_entries_in_range(user_id, from, due_end)
        .await?)
}

/// How many weeks of `[from, to]` the user has handed in, and how many weeks
/// of the period asked them to hand something in at all.
///
/// Weeks are counted whole. A period that starts on a Wednesday still stands or
/// falls with that entire calendar week (`judged` says whether the days it is
/// judged *on* are narrowed to the period — see [`JudgedDays`]) — the employee submits weeks, not days,
/// so half a week is not a thing that can be handed in. A week is counted once
/// it is due, from its Friday (see [`due_through`]): weeks that have not started
/// cannot be missing, and neither can the one still being worked before its
/// Friday. Handing it in early is still possible; it simply joins the count on
/// Friday as already handed in.
///
/// A week whose judged days asked nothing of the person is not counted at all
/// (see [`week_asks_for_submission`]).
#[allow(clippy::too_many_arguments)]
pub async fn weeks_submission_counts(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    from: Date,
    to: Date,
    user_start_date: Date,
    judged: JudgedDays,
) -> AppResult<(i64, i64)> {
    let today = crate::services::settings::app_today(pool).await;
    // Weeks that ended before the user was employed are nobody's business —
    // counting them would inflate both numbers with weeks that never existed
    // for this person. A week joins the count once it is due, from its Friday
    // (see [`due_through`]): before that it is still being worked, and counting
    // it as missing turned the tile amber every Monday.
    let week_mondays: Vec<Date> = weeks_in_month_to_judge(from, to, today)
        .into_iter()
        .filter(|monday| *monday + Days::new(6) >= user_start_date)
        .filter(|monday| today >= *monday + Days::new(4))
        .collect();
    if week_mondays.is_empty() {
        return Ok((0, 0));
    }
    // Requested absences are excused here, like everywhere the employee's own
    // completeness is shown: they cannot book on a day a pending request covers.
    let (holiday_set, absent_days, submitted_dates, incomplete_dates, schedule_history) =
        load_week_check_data(pool, user_id, &week_mondays, true).await?;
    let counted_mondays: Vec<Date> = week_mondays
        .into_iter()
        .filter(|monday| {
            week_asks_for_submission(
                *monday,
                &holiday_set,
                &absent_days,
                &submitted_dates,
                &incomplete_dates,
                user_start_date,
                &schedule_history,
                judged,
            )
        })
        .collect();
    let submitted = counted_mondays
        .iter()
        .filter(|monday| {
            check_weeks_all_submitted(
                std::slice::from_ref(monday),
                &holiday_set,
                &absent_days,
                &submitted_dates,
                &incomplete_dates,
                user_start_date,
                &schedule_history,
                judged,
            )
        })
        .count();
    Ok((submitted as i64, counted_mondays.len() as i64))
}

/// Whether the judged days of a week asked the person to hand anything in: a
/// working day of their contract, on or after their start date, that no public
/// holiday or absence excuses — or a booking of any status, because a booking
/// has to be handed in whatever day it lies on.
///
/// A week that asked nothing cannot be missing, and it cannot be handed in
/// either, so the Submissions tile leaves it out of both numbers. Counting it
/// read as a week handed in: a month that begins on a Saturday counted the week
/// before it, whose judged part is two weekend days, and a part-timer who had
/// handed in nothing at all read "1 of 6 weeks". A week the person was away
/// for, or one whose only working day in the month is a public holiday, is the
/// same case. Bookings keep a week in the count so the tile never reads "all handed
/// in" while a draft on a day off still waits; the month report's own verdict
/// (`check_weeks_all_submitted`) already counts that draft as missing.
#[allow(clippy::too_many_arguments)]
fn week_asks_for_submission(
    week_monday: Date,
    holiday_set: &std::collections::HashSet<Date>,
    absent_days: &std::collections::HashSet<Date>,
    submitted_dates: &std::collections::HashSet<Date>,
    incomplete_dates: &std::collections::HashSet<Date>,
    user_start_date: Date,
    history: &crate::time_calc::WorkScheduleHistory,
    judged: JudgedDays,
) -> bool {
    (0..7i64)
        .map(|d| week_monday + Days::new(d))
        .filter(|day| *day >= user_start_date && day_is_judged(*day, judged))
        .any(|day| {
            submitted_dates.contains(&day)
                || incomplete_dates.contains(&day)
                || (history.on(day).covers(day)
                    && !holiday_set.contains(&day)
                    && !absent_days.contains(&day))
        })
}

/// The weeks of a month a user has not handed in, judged only on the days that
/// belong to that month.
///
/// The week carrying the month's last day reaches into the next one. Asking for
/// it on the 1st would mean asking somebody to hand in a week they are still
/// working, so it only appears from its Friday, by which point the working week
/// is effectively over and can be submitted. The days of it that belong to the
/// reported month are exactly what that month is still missing, which is why
/// the check is clamped to them: drafts booked in the new month must not make
/// the old month look unfinished.
pub async fn unsubmitted_weeks_in_month(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    month_start: Date,
    month_end: Date,
    user_start_date: Date,
    today: Date,
) -> AppResult<Vec<Date>> {
    let mut week_mondays = weeks_in_month_to_judge(month_start, month_end, today);
    week_mondays.retain(|monday| {
        let reaches_into_the_next_month = *monday + Days::new(6) > month_end;
        !reaches_into_the_next_month || today >= *monday + Days::new(4)
    });
    if week_mondays.is_empty() {
        return Ok(Vec::new());
    }
    let (holiday_set, absent_days, submitted_dates, incomplete_dates, schedule_history) =
        load_week_check_data(pool, user_id, &week_mondays, true).await?;
    Ok(week_mondays
        .into_iter()
        .filter(|monday| {
            !check_weeks_all_submitted(
                std::slice::from_ref(monday),
                &holiday_set,
                &absent_days,
                &submitted_dates,
                &incomplete_dates,
                user_start_date,
                &schedule_history,
                Some((month_start, month_end)),
            )
        })
        .collect())
}

/// Fills the report's Submissions tile counts, unless the user has no
/// submission obligation (assistants, zero-hour users) — the tile is hidden
/// for them, and every week would count as handed in anyway.
async fn attach_week_submission_counts(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    from: Date,
    to: Date,
    report: &mut MonthReport,
    judged: JudgedDays,
) -> AppResult<()> {
    if !crate::roles::has_submission_obligation(&user.role, user.weekly_hours) {
        return Ok(());
    }
    let (submitted, total) =
        weeks_submission_counts(pool, user.id, from, to, user.start_date, judged).await?;
    report.weeks_submitted = Some(submitted);
    report.weeks_total = Some(total);
    Ok(())
}

/// Checks whether a month is settled enough for the immutable timesheet PDF archive.
/// Pending absence requests hold this gate because PDF content only includes
/// finalized absences.
///
pub async fn all_weeks_ready_for_timesheet_export(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    month_start: Date,
    month_end: Date,
    user_start_date: Date,
    submission_exempt: bool,
) -> AppResult<bool> {
    let today = crate::services::settings::app_today(pool).await;
    let complete_week_mondays = weeks_in_month_to_judge(month_start, month_end, today);
    if complete_week_mondays.is_empty() {
        return Ok(true);
    }
    if submission_exempt {
        return Ok(true);
    }

    // Same window the weeks above cover: an undecided request for a week that
    // has not started yet cannot make the month unsettled (see
    // [`judged_period_end`]).
    let reports_db = crate::repository::ReportDb::new(pool.clone());
    if reports_db
        .has_requested_absences_in_period(user_id, month_start, judged_period_end(month_end, today))
        .await?
    {
        return Ok(false);
    }

    let (holiday_set, absent_days, submitted_dates, incomplete_dates, schedule_history) =
        load_export_week_check_data(
            pool,
            user_id,
            &complete_week_mondays,
            month_start,
            month_end,
        )
        .await?;
    Ok(check_weeks_all_submitted(
        &complete_week_mondays,
        &holiday_set,
        &absent_days,
        &submitted_dates,
        &incomplete_dates,
        user_start_date,
        &schedule_history,
        // Only this month's own days: the week carrying the month's last day
        // reaches into the next one, and a draft booked there belongs to the
        // next month's document, not this one's.
        Some((month_start, month_end)),
    ))
}

/// Why a user's month is (not) settled enough to be exported.
///
/// Shared by every scheduled monthly export — the per-employee timesheet PDF
/// upload and the payroll report email — so both judge "this month is final"
/// by exactly the same rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonthExportReadiness {
    /// Everything in the period is decided; the month can be exported.
    Ready,
    /// Stored time entries or absences fall before the user's current start
    /// date, so the renderer would silently hide them from the export. A
    /// start-date correction moved backwards without fixing the underlying
    /// data, or the data was never fixed after an earlier correction.
    PreStartContent,
    /// An archived / tracking-disabled account still has draft, submitted, or
    /// unresolved rejected entries that nobody can settle from the app.
    UnresolvedTimeEntries,
    /// An undecided absence request overlaps the period.
    PendingAbsenceRequests,
    /// At least one fully elapsed week of the period is not submitted.
    WeeksNotSubmitted,
    /// The month's weeks are submitted, but at least one entry is still
    /// draft, submitted, or unresolved-rejected — i.e. not yet approved.
    /// Only checked when the caller requires full approval (see
    /// `month_export_readiness`'s `require_full_approval` parameter).
    UnapprovedTimeEntries,
}

impl MonthExportReadiness {
    pub fn is_ready(self) -> bool {
        matches!(self, MonthExportReadiness::Ready)
    }
}

/// Which unfinished time entries hold an export back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnapprovedEntries {
    /// None of them. The document does not print this person's hours, so no
    /// state of theirs can change it.
    NotRequired,
    /// Anything unsettled: a draft, a row waiting for a decision, a rejection
    /// nobody corrected. Every one of them is a booking that *exists*, which is
    /// proof that the person worked in that week — and until it is approved,
    /// those hours are missing from a document that counts only approved
    /// minutes.
    ///
    /// This is deliberately about entries, never about weeks. A week with no
    /// booking at all says nothing: an assistant has no target schedule and
    /// works irregularly, so an empty week is far more likely to be a week they
    /// did not work than one they forgot. Holding a report for that would mean
    /// waiting for something that may never come.
    AnyUnsettled,
}

/// Which undecided absence requests hold an export back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingAbsences {
    /// Any of them. The timesheet PDF prints every absence the month holds, so
    /// a decision still to come would change the document whatever it is.
    Any,
    /// Only the ones the payroll report would print: a payroll-relevant
    /// category, and never an assistant's. Assistants are paid by the hour —
    /// continued pay does not apply to them, their absences are not in the
    /// document, and holding the report for an undecided holiday request that
    /// would never have appeared in it delays a document that cannot change.
    PayrollRelevant,
}

/// Evaluate the shared month-finality gate for one user.
///
/// Historical-only accounts (archived, or time tracking switched off) cannot
/// submit anything any more, so missing workdays are a legitimate historical
/// shape for them — only undecided time-entry rows block their export. Everyone
/// else must have all elapsed weeks submitted and no pending absence request in
/// the period, because both would change the exported content afterwards.
///
/// Weeks are judged as a whole, never single days. For a month that is already
/// over that means every week of it; for the month currently running the week
/// being worked is judged too and counts as not handed in until it is
/// submitted, while weeks that have not started yet are ignored (see
/// [`judged_period_end`] and [`weeks_in_month_to_judge`]).
///
/// `require_week_submission` decides whether an unaccounted-for week blocks the
/// export. The timesheet PDF archive needs it: that document is one person's
/// month, and a week nobody handed in leaves a hole in it. The payroll report
/// must not use it, and that is not a shortcut but the only defensible reading.
/// An assistant works irregularly and has no target schedule, so a week they
/// did not hand in is no evidence that anything is missing — they may simply
/// not have worked. And a salaried employee's hours are not printed in the
/// report at all, so their weeks cannot change it either. What can be *proven*
/// missing still blocks: an existing booking that is not approved yet, an
/// undecided absence request, or data hidden before a start date — there,
/// waiting demonstrably changes the document.
///
/// `unapproved` says which unfinished time entries block — see
/// [`UnapprovedEntries`]. Both documents count only approved, crediting
/// minutes, so an entry that is still waiting for a decision would make them
/// report too few hours; they differ in whether a draft counts too.
pub async fn month_export_readiness(
    pool: &crate::db::DatabasePool,
    user: &crate::repository::User,
    from: Date,
    to: Date,
    unapproved: UnapprovedEntries,
    require_week_submission: bool,
    pending_absences: PendingAbsences,
) -> AppResult<MonthExportReadiness> {
    let reports_db = crate::repository::ReportDb::new(pool.clone());

    // Universal: the renderer hides everything before the user's current
    // start date, so stored rows there would silently vanish from the export.
    if reports_db
        .has_report_content_before_start_date(user.id, from, to, user.start_date)
        .await?
    {
        return Ok(MonthExportReadiness::PreStartContent);
    }

    // Everything below asks "is this settled yet?", so it may only look at
    // days that were actually due — see [`judged_period_end`]. For a finished
    // month that is the whole month; for the month currently running it stops
    // at the end of the week being worked.
    let today = crate::services::settings::app_today(pool).await;
    let judged_to = judged_period_end(to, today);
    if judged_to < from {
        // The period has not started at all: nothing in it can be missing yet.
        return Ok(MonthExportReadiness::Ready);
    }

    let is_historical_only = user.archived_at.is_some() || !user.active || !user.tracks_time;
    if is_historical_only {
        // Nobody can settle their entries any more, but an unsettled booking
        // still holds back a document that prints their hours. One that does
        // not print them has nothing to wait for.
        if matches!(unapproved, UnapprovedEntries::AnyUnsettled)
            && reports_db
                .has_unresolved_time_entries_in_range(user.id, from, judged_to)
                .await?
        {
            return Ok(MonthExportReadiness::UnresolvedTimeEntries);
        }
        return Ok(MonthExportReadiness::Ready);
    }

    // Pending absences block export regardless of submission obligation: an
    // undecided request means the month is not settled, even for
    // assistants/zero-hour users. Which requests count depends on what the
    // document prints — see [`PendingAbsences`].
    let undecided_absence = match pending_absences {
        PendingAbsences::Any => {
            reports_db
                .has_requested_absences_in_period(user.id, from, judged_to)
                .await?
        }
        PendingAbsences::PayrollRelevant => {
            !crate::roles::is_assistant_role(&user.role)
                && reports_db
                    .has_requested_payroll_absences_in_period(user.id, from, judged_to)
                    .await?
        }
    };
    if undecided_absence {
        return Ok(MonthExportReadiness::PendingAbsenceRequests);
    }

    if require_week_submission {
        let submission_exempt =
            !crate::roles::has_submission_obligation(&user.role, user.weekly_hours);
        let submitted = all_weeks_ready_for_timesheet_export(
            pool,
            user.id,
            from,
            to,
            user.start_date,
            submission_exempt,
        )
        .await?;
        if !submitted {
            return Ok(MonthExportReadiness::WeeksNotSubmitted);
        }
    }

    let unfinished = match unapproved {
        UnapprovedEntries::NotRequired => false,
        UnapprovedEntries::AnyUnsettled => {
            reports_db
                .has_unresolved_time_entries_in_range(user.id, from, judged_to)
                .await?
        }
    };
    if unfinished {
        return Ok(MonthExportReadiness::UnapprovedTimeEntries);
    }

    Ok(MonthExportReadiness::Ready)
}

#[derive(Serialize)]
pub struct UserCategoryRow {
    pub user_id: i64,
    pub name: String,
    pub categories: Vec<CategoryTotal>,
}

#[derive(Serialize)]
pub struct FlextimeDay {
    pub date: Date,
    pub actual_min: i64,
    pub target_min: i64,
    /// Signed minutes booked by an admin on this day (see
    /// `services::flextime_adjustments`). Already contained in `diff_min`;
    /// reported separately so the UI can explain a jump in the balance that
    /// no worked hours account for.
    pub adjustment_min: i64,
    /// How much the balance moved on this day: `actual - target + adjustment`.
    pub diff_min: i64,
    pub cumulative_min: i64,
    /// `cumulative_min` before rounding, for checks against the balance.
    #[serde(skip)]
    pub exact_balance: ExactMinutes,
    pub absence: Option<String>,
    pub holiday: Option<String>,
}

/// Build a single [`TimesheetSection`] (range report + flextime ledger) for one user.
/// Used by both the on-demand PDF handler and the scheduled monthly export.
pub async fn build_timesheet_section(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    from: Date,
    to: Date,
    label: &str,
) -> AppResult<crate::report_pdf::TimesheetSection> {
    let report = build_range_with_user(pool, user, from, to, label).await?;
    let (flextime_data, flextime_balance_as_of) =
        build_flextime_for_user(pool, user, from, to).await?;
    Ok(crate::report_pdf::TimesheetSection {
        user_name: format!("{} {}", user.first_name, user.last_name),
        report,
        flextime_data,
        flextime_balance_as_of: if crate::roles::is_assistant_role(&user.role) {
            None
        } else {
            Some(flextime_balance_as_of)
        },
    })
}

/// Build the ordered timesheet sections for a lead/admin's combined "All
/// employees" PDF export: every active member the requester can see (pure-admin
/// users are excluded — they have no own tracking dataset), grouped by role
/// (team lead, employee, assistant, admin) and alphabetical within each role.
///
/// Member selection and ordering are business rules, so they live here in the
/// service layer rather than in the HTTP handler.
pub async fn build_team_timesheet_sections(
    app_state: &crate::AppState,
    requester: &User,
    from: Date,
    to: Date,
    label: &str,
) -> AppResult<Vec<crate::report_pdf::TimesheetSection>> {
    let mut team_members = active_reportable_team_members(app_state, requester).await?;
    // Somebody whose contract starts after the period has nothing in it, so
    // they get no section: the team table on the Reports page leaves them out
    // the same way, instead of printing a page of empty days.
    team_members.retain(|team_member| team_member.start_date <= to);
    // Group sections by role (team lead, employee, assistant, admin), same as
    // every user roster in the frontend — stable sort preserves the
    // repository's last_name/first_name/id order within each role.
    team_members.sort_by_key(|team_member| crate::roles::role_sort_rank(&team_member.role));

    // Fetch each member's data sequentially and merge into one combined PDF —
    // keeps backend load comparable to the per-employee export flow and avoids
    // opening many concurrent report queries at once.
    let mut sections = Vec::with_capacity(team_members.len());
    for team_member in &team_members {
        sections
            .push(build_timesheet_section(&app_state.pool, team_member, from, to, label).await?);
    }
    Ok(sections)
}

/// Re-queue the monthly timesheet export for `(user_id, date)` pairs whenever
/// the report upload feature is enabled. Idempotent via `ON CONFLICT DO
/// NOTHING`: if the entry is still pending from a previous queue population it
/// is left untouched.
///
/// Called after any mutation that can change the content of a past month
/// (approval, rejection, admin time-entry edit, reopen approval, absence status
/// changes). The caller passes every `(user_id, date)` pair that was affected;
/// this function groups them into `YYYY-MM` periods and inserts one queue entry
/// per distinct (user_id, period).
///
/// No-op when the upload feature is disabled so the queue does not accumulate
/// stale entries on installations that never use Nextcloud upload.
pub async fn requeue_export_for_dates(
    pool: &crate::db::DatabasePool,
    user_date_pairs: &[(i64, Date)],
) {
    requeue_export_for_dates_with_start_date_review(pool, user_date_pairs, false).await;
}

async fn requeue_export_for_dates_with_start_date_review(
    pool: &crate::db::DatabasePool,
    user_date_pairs: &[(i64, Date)],
    requires_start_date_review: bool,
) {
    if user_date_pairs.is_empty() {
        return;
    }
    // Check whether upload is enabled at all; bail out early to avoid the cost
    // of grouping when the feature is off.
    let enabled = crate::services::settings::load_setting(
        pool,
        crate::services::settings::REPORT_UPLOAD_ENABLED_KEY,
        "false",
    )
    .await
    .map(|v| v == "true")
    .unwrap_or(false);
    if !enabled {
        return;
    }

    let today = crate::services::settings::app_today(pool).await;

    // Group into distinct (user_id, YYYY-MM) pairs, excluding the current and
    // future months (those have not been archived yet so nothing to re-queue).
    let mut pairs: std::collections::HashMap<i64, std::collections::HashSet<(i32, u32)>> =
        std::collections::HashMap::new();
    for &(user_id, date) in user_date_pairs {
        // Only past months can have been exported already.
        let period_month_end = ymd(date.year(), date.month(), {
            crate::time_calc::last_day_of_month(date.year_number(), date.month_number())
        });
        if period_month_end.map(|end| end < today).unwrap_or(false) {
            pairs
                .entry(user_id)
                .or_default()
                .insert((date.year_number(), date.month_number()));
        }
    }

    let user_db = crate::repository::UserDb::new(pool.clone());
    let export_queue_db = crate::repository::TimesheetExportQueueDb::new(pool.clone());
    for (user_id, periods) in pairs {
        match user_db.find_by_id(user_id).await {
            Ok(Some(_user)) => {}
            Ok(None) => continue,
            Err(e) => {
                tracing::error!(
                    target: "zerf::reports",
                    "requeue_export_for_dates: failed to load user {user_id}: {e}"
                );
                continue;
            }
        }
        for (year, month) in periods {
            let period = format!("{year:04}-{month:02}");
            let result = if requires_start_date_review {
                export_queue_db
                    .populate_requiring_start_date_review(&period, &[user_id])
                    .await
            } else {
                export_queue_db.populate(&period, &[user_id]).await
            };
            if let Err(e) = result {
                // The corrected month would never reach the archive: an error.
                tracing::error!(
                    target: "zerf::reports",
                    "requeue_export_for_dates: failed to re-queue user {} period {}: {e}",
                    user_id,
                    period
                );
            }
        }
    }
}

/// Re-queue past months whose generated PDF can change after a user's start
/// date changes. Moving the date forward marks those rows for review so the
/// uploader cannot overwrite an archived PDF with a partial-month rendering.
pub async fn requeue_export_for_start_date_change(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    previous_start_date: Date,
    new_start_date: Date,
) {
    if previous_start_date == new_start_date {
        return;
    }

    let (range_start, range_end, requires_start_date_review) =
        if new_start_date > previous_start_date {
            (previous_start_date, new_start_date - Days::new(1), true)
        } else {
            (new_start_date, previous_start_date - Days::new(1), false)
        };

    requeue_export_for_date_range_with_start_date_review(
        pool,
        user_id,
        range_start,
        range_end,
        requires_start_date_review,
    )
    .await;
}

/// Re-queue every past-month timesheet touched by a date range. Named for its
/// original caller (absence periods); `services::flextime_adjustments` reuses
/// it unchanged to re-queue from a booking's effective date through today,
/// since a flextime adjustment changes archived closing balances the same way
/// an absence changes archived hours.
pub async fn requeue_export_for_absence_period(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    start_date: Date,
    end_date: Date,
) {
    if start_date > end_date {
        return;
    }
    requeue_export_for_date_range_with_start_date_review(
        pool, user_id, start_date, end_date, false,
    )
    .await;
}

async fn requeue_export_for_date_range_with_start_date_review(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    start_date: Date,
    end_date: Date,
    requires_start_date_review: bool,
) {
    if start_date > end_date {
        return;
    }
    let mut pairs = Vec::new();
    let mut day = start_date;
    while day <= end_date {
        pairs.push((user_id, day));
        day += Days::new(1);
    }
    requeue_export_for_dates_with_start_date_review(pool, &pairs, requires_start_date_review).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time_calc::hms;
    use std::collections::HashSet;

    #[test]
    fn days_without_hours_are_excused_from_the_week_checks() {
        let day = |day_of_month: i8| jiff::civil::date(2026, 6, day_of_month);
        // No work target until the 3rd, zero hours until the 6th, then 20.
        let weekly_hours = crate::time_calc::WeeklyHoursHistory::new(
            vec![(day(1), None), (day(4), Some(0.0)), (day(7), Some(20.0))],
            20.0,
        );
        let mut excused_days = HashSet::from([day(9)]);

        excuse_days_without_target(&mut excused_days, &weekly_hours, day(2), day(9));

        assert_eq!(
            excused_days,
            HashSet::from([day(2), day(3), day(4), day(5), day(6), day(9)]),
            "neither stretch asked for a week; the 9th was excused already"
        );
    }

    #[test]
    fn absence_removes_target_keeps_flextime_reduction_as_exception() {
        let mut by_slug = std::collections::HashMap::new();
        by_slug.insert(
            "vacation".to_string(),
            CategoryFlagSet {
                is_flextime_cost: false,
            },
        );
        by_slug.insert(
            "sick".to_string(),
            CategoryFlagSet {
                is_flextime_cost: false,
            },
        );
        by_slug.insert(
            "flextime_reduction".to_string(),
            CategoryFlagSet {
                is_flextime_cost: true,
            },
        );
        let flags = AbsenceCategoryFlags { by_slug };
        assert!(absence_removes_target(&flags, "vacation"));
        assert!(absence_removes_target(&flags, "sick"));
        assert!(!absence_removes_target(&flags, "flextime_reduction"));
        // Unknown slug — defensive fallback returns "removes target" so users
        // don't lose flextime to a missing-metadata bug.
        assert!(absence_removes_target(&flags, "mystery"));
    }

    #[test]
    fn month_bounds_parses_and_validates_inputs() {
        let (from, to) = month_bounds("2026-02").unwrap();
        assert_eq!(from, ymd(2026, 2, 1).unwrap());
        assert_eq!(to, ymd(2026, 2, 28).unwrap());

        let (dec_from, dec_to) = month_bounds("2024-12").unwrap();
        assert_eq!(dec_from, ymd(2024, 12, 1).unwrap());
        assert_eq!(dec_to, ymd(2024, 12, 31).unwrap());

        assert!(month_bounds("2026/02").is_err());
        assert!(month_bounds("x-02").is_err());
        assert!(month_bounds("2026-99").is_err());
    }

    #[test]
    fn weekday_en_follows_iso_week_rules() {
        let monday = ymd(2026, 5, 4).unwrap();
        let friday = ymd(2026, 5, 8).unwrap();

        assert_eq!(weekday_en(monday), "Monday");
        assert_eq!(weekday_en(friday), "Friday");
    }

    #[test]
    fn current_week_status_empty_week_is_draft() {
        assert_eq!(
            compute_current_week_status(false, false, false, false),
            "draft"
        );
    }

    #[test]
    fn current_week_status_only_drafts_is_draft() {
        assert_eq!(
            compute_current_week_status(true, false, false, false),
            "draft"
        );
    }

    #[test]
    fn current_week_status_draft_plus_submitted_is_partial() {
        assert_eq!(
            compute_current_week_status(true, true, false, false),
            "partial"
        );
    }

    #[test]
    fn current_week_status_only_approved_is_approved() {
        assert_eq!(
            compute_current_week_status(false, false, true, false),
            "approved"
        );
    }

    #[test]
    fn current_week_status_any_submitted_dominates_approved() {
        assert_eq!(
            compute_current_week_status(false, true, true, false),
            "submitted"
        );
    }

    #[test]
    fn current_week_status_only_rejected_is_rejected() {
        assert_eq!(
            compute_current_week_status(false, false, false, true),
            "rejected"
        );
    }

    #[test]
    fn current_week_status_rejected_plus_approved_is_partial() {
        assert_eq!(
            compute_current_week_status(false, false, true, true),
            "partial"
        );
    }

    #[test]
    fn a_week_is_due_from_its_friday() {
        let date = |month: u32, day: u32| ymd(2026, month, day).unwrap();
        // Thursday 15 October: the week of the 12th is still being worked.
        assert_eq!(due_through(date(10, 31), date(10, 15)), date(10, 11));
        // From its Friday the week is effectively over and can be asked for.
        assert_eq!(due_through(date(10, 31), date(10, 16)), date(10, 18));
        // Monday: the week that just ended stays due, the new one is not yet.
        assert_eq!(due_through(date(10, 31), date(10, 19)), date(10, 18));
        // The month's last day: the week holding it is past its Friday.
        assert_eq!(due_through(date(10, 31), date(10, 31)), date(10, 31));
    }

    #[test]
    fn a_finished_month_waits_for_the_friday_of_its_straddling_week() {
        let date = |month: u32, day: u32| ymd(2026, month, day).unwrap();
        // Thursday 1 October: September is over, but its last week (from
        // Monday 28 September) is still being worked — its days are not due.
        assert_eq!(due_through(date(9, 30), date(10, 1)), date(9, 27));
        // From Friday 2 October the whole month is due.
        assert_eq!(due_through(date(9, 30), date(10, 2)), date(9, 30));
        assert_eq!(due_through(date(9, 30), date(10, 20)), date(9, 30));
    }

    #[test]
    fn nothing_is_due_before_the_first_friday_of_a_running_month() {
        let date = |month: u32, day: u32| ymd(2026, month, day).unwrap();
        // Thursday 1 October: no week of October has reached its Friday.
        assert!(due_through(date(10, 31), date(10, 1)) < date(10, 1));
    }

    #[test]
    fn weeks_in_month_to_judge_reaches_the_week_being_worked() {
        let month_start = ymd(2026, 5, 1).unwrap();
        let month_end = ymd(2026, 5, 31).unwrap();
        let today = ymd(2026, 5, 20).unwrap();

        let mondays = weeks_in_month_to_judge(month_start, month_end, today);
        assert_eq!(
            mondays,
            vec![
                ymd(2026, 4, 27).unwrap(),
                ymd(2026, 5, 4).unwrap(),
                ymd(2026, 5, 11).unwrap(),
                // Started on the 18th and still being worked — judged too.
                ymd(2026, 5, 18).unwrap(),
            ]
        );
    }

    /// A contract with no recorded pattern, judged by its day count alone —
    /// the fallback every one of these tests used before working weekdays
    /// existed, and still the answer for anybody who has none.
    fn day_count(workdays_per_week: i16) -> crate::time_calc::WorkScheduleHistory {
        crate::time_calc::WorkScheduleHistory::without_history(
            crate::time_calc::WorkSchedule::without_fixed_days(workdays_per_week),
        )
    }

    /// A contract that works exactly these weekdays, from long before any date
    /// these tests use.
    fn works(weekdays: &[u8]) -> crate::time_calc::WorkScheduleHistory {
        crate::time_calc::WorkScheduleHistory::new(
            vec![(
                ymd(2000, 1, 1).unwrap(),
                crate::time_calc::WorkSchedule::fixed(weekdays).expect("a valid pattern"),
            )],
            crate::time_calc::WorkSchedule::without_fixed_days(5),
        )
    }

    /// A week with nothing booked is only fine if nothing was due, and what was
    /// due is decided by the contract's own working days.
    ///
    /// Somebody on Tuesday to Friday who takes their whole week off books an
    /// absence for those four days. Their Monday is left bare, because there
    /// was never anything on it. Judged against the whole Monday-to-Friday
    /// pool, that bare Monday made the week look unfinished and the employee
    /// was chased for it.
    #[test]
    fn a_week_is_judged_by_the_days_the_contract_actually_works() {
        let monday = ymd(2026, 5, 4).unwrap();
        let long_ago = ymd(2020, 1, 1).unwrap();
        // Tuesday to Friday covered by an absence; Monday untouched.
        let away: HashSet<Date> = (1..5).map(|offset| monday + Days::new(offset)).collect();

        assert!(
            week_is_accounted_for(
                monday,
                &HashSet::new(),
                &away,
                &HashSet::new(),
                long_ago,
                &works(&[2, 3, 4, 5]),
                None,
            ),
            "every day this contract works is accounted for"
        );
        // The same week, judged by a contract that does work Mondays, is not.
        assert!(
            !week_is_accounted_for(
                monday,
                &HashSet::new(),
                &away,
                &HashSet::new(),
                long_ago,
                &works(&[1, 2, 3, 4, 5]),
                None,
            ),
            "a contract that works Mondays still has that Monday open"
        );
    }

    /// The flextime cutoff scan reuses `week_is_accounted_for` with the set of
    /// *approved* days. A week is judged as a whole: one approved day carries
    /// it, whatever the rest of the week looks like.
    #[test]
    fn week_is_accounted_for_accepts_a_week_with_a_single_status_day() {
        let monday = ymd(2026, 5, 4).unwrap();
        let long_ago = ymd(2020, 1, 1).unwrap();
        let full_week: HashSet<Date> = (0..5).map(|offset| monday + Days::new(offset)).collect();

        assert!(week_is_accounted_for(
            monday,
            &HashSet::new(),
            &HashSet::new(),
            &full_week,
            long_ago,
            &day_count(5),
            None,
        ));

        // Only Monday approved — the week still counts, because the employee
        // handed the week in and simply did not work the other days.
        let monday_only: HashSet<Date> = [monday].into_iter().collect();
        assert!(week_is_accounted_for(
            monday,
            &HashSet::new(),
            &HashSet::new(),
            &monday_only,
            long_ago,
            &day_count(5),
            None,
        ));
    }

    /// A week with nothing handed in is only accounted for when nothing was
    /// due: every potential workday excused by a holiday or an absence.
    #[test]
    fn week_is_accounted_for_requires_something_when_days_were_due() {
        let monday = ymd(2026, 5, 4).unwrap();
        let long_ago = ymd(2020, 1, 1).unwrap();

        assert!(!week_is_accounted_for(
            monday,
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            long_ago,
            &day_count(5),
            None,
        ));

        // Mon-Fri excused by holidays: nothing was due, so the week is fine.
        let workweek: HashSet<Date> = (0..5).map(|offset| monday + Days::new(offset)).collect();
        assert!(week_is_accounted_for(
            monday,
            &workweek,
            &HashSet::new(),
            &HashSet::new(),
            long_ago,
            &day_count(5),
            None,
        ));
        // ... the same via an absence.
        assert!(week_is_accounted_for(
            monday,
            &HashSet::new(),
            &workweek,
            &HashSet::new(),
            long_ago,
            &day_count(5),
            None,
        ));
        // One unexcused workday left over is enough to fail again.
        let mut without_friday = workweek.clone();
        without_friday.remove(&(monday + Days::new(4)));
        assert!(!week_is_accounted_for(
            monday,
            &HashSet::new(),
            &without_friday,
            &HashSet::new(),
            long_ago,
            &day_count(5),
            None,
        ));
    }

    /// A week that lies entirely before the user's first day counts as covered,
    /// so the cutoff scan does not stall on pre-employment weeks.
    #[test]
    fn week_is_accounted_for_excuses_weeks_before_the_user_started() {
        let monday = ymd(2026, 5, 4).unwrap();
        assert!(week_is_accounted_for(
            monday,
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            ymd(2026, 6, 1).unwrap(),
            &day_count(5),
            None,
        ));
    }

    /// A row from before the start date is hidden everywhere, so it cannot
    /// prove that the first week was handed in.
    #[test]
    fn week_is_accounted_for_ignores_status_days_before_the_start_date() {
        let monday = ymd(2026, 5, 4).unwrap();
        let wednesday = monday + Days::new(2);
        let handed_in_on = |day: Date| {
            week_is_accounted_for(
                monday,
                &HashSet::new(),
                &HashSet::new(),
                &[day].into(),
                wednesday,
                &day_count(5),
                None,
            )
        };

        assert!(!handed_in_on(monday), "hidden, before the start date");
        assert!(handed_in_on(wednesday), "the first day of the contract");
    }

    /// The contract's day count must not change the verdict: the same two
    /// handed-in days are enough for a 3-day and for a 5-day contract.
    #[test]
    fn week_is_accounted_for_ignores_the_contracted_day_count() {
        let monday = ymd(2026, 5, 4).unwrap();
        let long_ago = ymd(2020, 1, 1).unwrap();
        let two_days: HashSet<Date> = (0..2).map(|offset| monday + Days::new(offset)).collect();

        for workdays_per_week in [3, 5] {
            assert!(week_is_accounted_for(
                monday,
                &HashSet::new(),
                &HashSet::new(),
                &two_days,
                long_ago,
                &day_count(workdays_per_week),
                None,
            ));
        }
    }

    /// The week across a month's end. November 2026 ends on a Monday, so its last
    /// day shares a week with 1 to 6 December.
    ///
    /// Somebody who did not work that Monday and hands in the days of December
    /// has handed the week in; November used to stay "weeks missing" for good.
    /// The other way round nothing is proven: the Monday is handed in early, as
    /// the month-end reminder asks, and December's days may still be missing.
    #[test]
    fn a_week_handed_in_after_the_month_end_settles_the_old_month_only() {
        let monday = ymd(2026, 11, 30).unwrap();
        let november = Some((ymd(2026, 11, 1).unwrap(), monday));
        let december = Some((ymd(2026, 12, 1).unwrap(), ymd(2026, 12, 31).unwrap()));
        let long_ago = ymd(2020, 1, 1).unwrap();
        let nothing = HashSet::new();
        let handed_in = |submitted: &HashSet<Date>,
                         incomplete: &HashSet<Date>,
                         start_date: Date,
                         judged: JudgedDays| {
            check_weeks_all_submitted(
                &[monday],
                &nothing,
                &nothing,
                submitted,
                incomplete,
                start_date,
                &day_count(5),
                judged,
            )
        };

        let tuesday_to_friday: HashSet<Date> = (1..5).map(|d| monday + Days::new(d)).collect();
        assert!(handed_in(&tuesday_to_friday, &nothing, long_ago, november));
        assert!(handed_in(&tuesday_to_friday, &nothing, long_ago, december));

        let monday_only: HashSet<Date> = [monday].into();
        assert!(handed_in(&monday_only, &nothing, long_ago, november));
        assert!(!handed_in(&monday_only, &nothing, long_ago, december));

        // Nothing handed in anywhere, or only drafts in December: still missing.
        assert!(!handed_in(&nothing, &nothing, long_ago, november));
        assert!(!handed_in(&nothing, &tuesday_to_friday, long_ago, november));
        // A draft on November's own day has to be handed in, whatever December says.
        assert!(!handed_in(
            &tuesday_to_friday,
            &monday_only,
            long_ago,
            november
        ));
        // A row from before the start date hands nothing in.
        assert!(!handed_in(
            &[monday + Days::new(1)].into(),
            &nothing,
            monday + Days::new(2),
            december
        ));
    }

    /// A week only joins the Submissions count when its judged days asked
    /// something of the person. August 2026 begins on a Saturday, so the week
    /// of 27 July reaches into it with two weekend days only.
    #[test]
    fn week_asks_for_submission_only_when_something_was_due_or_booked() {
        let monday = ymd(2026, 7, 27).unwrap();
        let first_of_august = ymd(2026, 8, 1).unwrap();
        let august = Some((first_of_august, ymd(2026, 8, 31).unwrap()));
        let long_ago = ymd(2020, 1, 1).unwrap();
        let nothing = HashSet::new();
        let saturday: HashSet<Date> = [first_of_august].into();
        let whole_working_week: HashSet<Date> =
            (0..5).map(|offset| monday + Days::new(offset)).collect();
        let asks = |holidays: &HashSet<Date>,
                    absent: &HashSet<Date>,
                    submitted: &HashSet<Date>,
                    incomplete: &HashSet<Date>,
                    history: &crate::time_calc::WorkScheduleHistory,
                    judged: JudgedDays| {
            week_asks_for_submission(
                monday, holidays, absent, submitted, incomplete, long_ago, history, judged,
            )
        };

        // August's part of the week is a weekend: nothing was due in it.
        assert!(!asks(
            &nothing,
            &nothing,
            &nothing,
            &nothing,
            &day_count(5),
            august
        ));
        // Judged whole, as a freely chosen range does, it has five working days.
        assert!(asks(
            &nothing,
            &nothing,
            &nothing,
            &nothing,
            &day_count(5),
            None
        ));
        // A booking on the Saturday has to be handed in, so the week counts.
        assert!(asks(
            &nothing,
            &nothing,
            &nothing,
            &saturday,
            &day_count(5),
            august
        ));
        assert!(asks(
            &nothing,
            &nothing,
            &saturday,
            &nothing,
            &day_count(5),
            august
        ));
        // Working days that a public holiday or an absence excuses ask nothing.
        assert!(!asks(
            &whole_working_week,
            &nothing,
            &nothing,
            &nothing,
            &day_count(5),
            None
        ));
        assert!(!asks(
            &nothing,
            &whole_working_week,
            &nothing,
            &nothing,
            &day_count(5),
            None
        ));
        // Somebody working Monday and Tuesday only, away on both, owes nothing
        // for the rest of the week either.
        let monday_and_tuesday: HashSet<Date> = [monday, monday + Days::new(1)].into();
        assert!(!asks(
            &nothing,
            &monday_and_tuesday,
            &nothing,
            &nothing,
            &works(&[1, 2]),
            None
        ));
        // Days before the start date never count.
        assert!(!week_asks_for_submission(
            monday,
            &nothing,
            &nothing,
            &nothing,
            &nothing,
            ymd(2026, 8, 3).unwrap(),
            &day_count(5),
            None,
        ));
    }

    /// A request for a day off paid from flextime keeps the day's target
    /// whatever is decided, so only the other requests hold a week back.
    #[test]
    fn days_awaiting_absence_decision_leave_out_days_off_paid_from_flextime() {
        let flags = AbsenceCategoryFlags {
            by_slug: [
                (
                    "vacation".to_string(),
                    CategoryFlagSet {
                        is_flextime_cost: false,
                    },
                ),
                (
                    "flextime_reduction".to_string(),
                    CategoryFlagSet {
                        is_flextime_cost: true,
                    },
                ),
            ]
            .into_iter()
            .collect(),
        };
        let monday = ymd(2026, 5, 4).unwrap();
        let friday = monday + Days::new(4);
        let requests = vec![
            (monday, monday + Days::new(1), "vacation".to_string()),
            (friday, friday, "flextime_reduction".to_string()),
        ];

        let days = days_awaiting_absence_decision(&requests, &flags, monday, monday + Days::new(6));

        assert_eq!(days, HashSet::from([monday, monday + Days::new(1)]));
    }

    #[test]
    fn check_weeks_all_submitted_handles_submitted_and_excused_weeks() {
        let monday = ymd(2026, 5, 4).unwrap();
        let complete_week_mondays = vec![monday];
        let mut submitted_dates = HashSet::new();
        for offset in 0..5 {
            submitted_dates.insert(monday + Days::new(offset));
        }

        assert!(check_weeks_all_submitted(
            &complete_week_mondays,
            &HashSet::new(),
            &HashSet::new(),
            &submitted_dates,
            &HashSet::new(),
            ymd(2020, 1, 1).unwrap(),
            &day_count(5),
            None,
        ));

        // Only Monday booked: the employee handed the week in as a unit, so it
        // counts as submitted — days are never counted against a quota.
        submitted_dates.retain(|day| *day == monday);
        assert!(check_weeks_all_submitted(
            &complete_week_mondays,
            &HashSet::new(),
            &HashSet::new(),
            &submitted_dates,
            &HashSet::new(),
            ymd(2020, 1, 1).unwrap(),
            &day_count(5),
            None,
        ));

        let holiday_set: HashSet<Date> = (0..5).map(|d| monday + Days::new(d)).collect();
        assert!(check_weeks_all_submitted(
            &complete_week_mondays,
            &holiday_set,
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            ymd(2020, 1, 1).unwrap(),
            &day_count(5),
            None,
        ));

        let mut incomplete = HashSet::new();
        incomplete.insert(monday + Days::new(2));
        assert!(!check_weeks_all_submitted(
            &complete_week_mondays,
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &incomplete,
            ymd(2020, 1, 1).unwrap(),
            &day_count(5),
            None,
        ));
    }

    #[test]
    fn validate_range_checks_order_and_max_window() {
        let from = ymd(2026, 1, 1).unwrap();
        let ok_to = ymd(2026, 12, 31).unwrap();
        assert!(validate_range(from, ok_to).is_ok());

        assert!(validate_range(ok_to, from).is_err());
        let too_far = ymd(2027, 1, 5).unwrap();
        assert!(validate_range(from, too_far).is_err());
    }

    #[test]
    fn parse_and_group_helpers_handle_rows_and_time_parsing() {
        assert_eq!(
            parse_report_time("08:30:00").unwrap(),
            hms(8, 30, 0).unwrap()
        );
        assert!(parse_report_time("bad-time").is_err());

        let day = ymd(2026, 5, 5).unwrap();
        let grouped = group_entries_by_date(vec![
            (
                day,
                "08:00".to_string(),
                "12:00".to_string(),
                "Project".to_string(),
                "#111".to_string(),
                1,
                true,
                "approved".to_string(),
                None,
            ),
            (
                day,
                "13:00".to_string(),
                "17:00".to_string(),
                "Meeting".to_string(),
                "#222".to_string(),
                2,
                false,
                "submitted".to_string(),
                Some("note".to_string()),
            ),
        ]);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped.get(&day).unwrap().len(), 2);
    }

    #[test]
    fn expand_absence_date_set_clamps_to_requested_window() {
        let from = ymd(2026, 5, 10).unwrap();
        let to = ymd(2026, 5, 12).unwrap();
        let ranges = vec![(
            ymd(2026, 5, 8).unwrap(),
            ymd(2026, 5, 11).unwrap(),
            "vacation".to_string(),
        )];
        let flags = AbsenceCategoryFlags {
            by_slug: Default::default(),
        };
        let set = expand_absence_date_set(&ranges, from, to, &flags);
        assert_eq!(set.len(), 2);
        assert!(set.contains(&ymd(2026, 5, 10).unwrap()));
        assert!(set.contains(&ymd(2026, 5, 11).unwrap()));
    }

    /// `expand_absence_date_set` includes flextime-cost (flextime-reduction) ranges.
    /// Flextime-cost absence days must excuse the daily submission requirement because
    /// `validate_entry` blocks time entries on any day covered by a non-auto-approve
    /// absence (including flextime-cost). Excluding them would make the week
    /// permanently unsubmittable.
    #[test]
    fn expand_absence_date_set_includes_flextime_cost_ranges() {
        let from = ymd(2026, 5, 1).unwrap();
        let to = ymd(2026, 5, 31).unwrap();
        let ranges = vec![
            (
                ymd(2026, 5, 5).unwrap(),
                ymd(2026, 5, 5).unwrap(),
                "flextime_reduction".to_string(),
            ),
            (
                ymd(2026, 5, 6).unwrap(),
                ymd(2026, 5, 6).unwrap(),
                "vacation".to_string(),
            ),
        ];
        let mut by_slug = std::collections::HashMap::new();
        by_slug.insert(
            "flextime_reduction".to_string(),
            CategoryFlagSet {
                is_flextime_cost: true,
            },
        );
        by_slug.insert(
            "vacation".to_string(),
            CategoryFlagSet {
                is_flextime_cost: false,
            },
        );
        let flags = AbsenceCategoryFlags { by_slug };
        let set = expand_absence_date_set(&ranges, from, to, &flags);
        // Both the flextime_reduction day and the vacation day are included.
        assert_eq!(set.len(), 2);
        assert!(set.contains(&ymd(2026, 5, 5).unwrap()));
        assert!(set.contains(&ymd(2026, 5, 6).unwrap()));
    }

    #[test]
    fn sort_categories_desc_orders_by_minutes_then_name() {
        let mut categories = vec![
            CategoryTotal {
                category: "B".to_string(),
                color: "#2".to_string(),
                minutes: 120,
            },
            CategoryTotal {
                category: "A".to_string(),
                color: "#1".to_string(),
                minutes: 120,
            },
            CategoryTotal {
                category: "C".to_string(),
                color: "#3".to_string(),
                minutes: 30,
            },
        ];
        sort_categories_desc(&mut categories);
        assert_eq!(categories[0].category, "A");
        assert_eq!(categories[1].category, "B");
        assert_eq!(categories[2].category, "C");
    }

    /// The week being worked is judged; a week that has not started is not.
    #[test]
    fn weeks_in_month_to_judge_covers_started_weeks_only() {
        let month_start = ymd(2026, 8, 1).unwrap();
        let month_end = ymd(2026, 8, 31).unwrap();
        // Saturday of the week starting Aug 24; Aug 31 starts a week that has
        // not begun yet.
        let today = ymd(2026, 8, 29).unwrap();

        let judged = weeks_in_month_to_judge(month_start, month_end, today);
        assert_eq!(
            judged.last(),
            Some(&ymd(2026, 8, 24).unwrap()),
            "the week being worked has to be judged too"
        );
        assert!(
            !judged.contains(&ymd(2026, 8, 31).unwrap()),
            "but not one that has not started: {judged:?}"
        );
    }

    /// The judged window ends with the week being worked while the period is
    /// still running, and covers a finished period completely.
    #[test]
    fn judged_period_end_stops_after_the_running_week() {
        let month_end = ymd(2026, 8, 31).unwrap();
        let today = ymd(2026, 8, 29).unwrap();
        assert_eq!(
            judged_period_end(month_end, today),
            ymd(2026, 8, 30).unwrap()
        );

        let july_end = ymd(2026, 7, 31).unwrap();
        assert_eq!(judged_period_end(july_end, today), july_end);
    }

    /// The list is empty when not one of the month's weeks has started.
    #[test]
    fn weeks_in_month_to_judge_is_empty_before_the_month_begins() {
        let month_start = ymd(2026, 5, 1).unwrap();
        let month_end = ymd(2026, 5, 31).unwrap();
        // Looking at May from April: not one of its weeks has started.
        let today = ymd(2026, 4, 20).unwrap();

        let mondays = weeks_in_month_to_judge(month_start, month_end, today);
        assert!(mondays.is_empty(), "expected no weeks, got {mondays:?}");
    }

    /// `check_weeks_all_submitted` considers a week fully excused when every
    /// contract workday is before the user's start date.
    #[test]
    fn check_weeks_all_submitted_excuses_week_before_user_start() {
        let monday = ymd(2026, 5, 4).unwrap();
        let complete_weeks = vec![monday];
        // User starts on the Monday of the NEXT week.
        let user_start = ymd(2026, 5, 11).unwrap();
        // No submitted entries, no holidays, no absences, but all workdays are
        // before user_start — the week must be considered excused.
        assert!(check_weeks_all_submitted(
            &complete_weeks,
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            user_start,
            &day_count(5),
            None,
        ));
    }

    /// `check_weeks_all_submitted` returns false when a week has no submitted
    /// days and at least one workday is not excused.
    #[test]
    fn check_weeks_all_submitted_returns_false_for_unsubmitted_unexcused_week() {
        let monday = ymd(2026, 5, 4).unwrap();
        let complete_weeks = vec![monday];
        let user_start = ymd(2020, 1, 1).unwrap();
        assert!(!check_weeks_all_submitted(
            &complete_weeks,
            &HashSet::new(), // no holidays
            &HashSet::new(), // no absences
            &HashSet::new(), // no submitted dates
            &HashSet::new(), // no incomplete dates
            user_start,
            &day_count(5),
            None,
        ));
    }

    #[test]
    fn exclusive_threshold_minutes_preserves_fractional_break_boundaries() {
        assert_eq!(exclusive_threshold_minutes(6.0), 360);
        assert_eq!(exclusive_threshold_minutes(6.01), 360);
        assert_eq!(exclusive_threshold_minutes(6.1), 366);
    }

    /// `validate_range` accepts a single-day range (from == to).
    #[test]
    fn validate_range_accepts_single_day_range() {
        let d = ymd(2026, 5, 1).unwrap();
        assert!(validate_range(d, d).is_ok());
    }

    /// `validate_range` accepts exactly 366 days inclusive (365 diff) – the maximum allowed.
    #[test]
    fn validate_range_accepts_exactly_366_days() {
        let from = ymd(2026, 1, 1).unwrap();
        let to = ymd(2027, 1, 1).unwrap(); // 365 diff = 366 inclusive
        assert_eq!((to - from).get_days(), 365);
        assert!(validate_range(from, to).is_ok());
    }

    /// `month_bounds` handles December correctly (wraps year to January next year).
    #[test]
    fn month_bounds_december_wraps_to_january_next_year() {
        let (from, to) = month_bounds("2026-12").unwrap();
        assert_eq!(from, ymd(2026, 12, 1).unwrap());
        assert_eq!(to, ymd(2026, 12, 31).unwrap());
    }

    /// `expand_absence_date_set` returns an empty set for empty input.
    #[test]
    fn expand_absence_date_set_returns_empty_for_no_ranges() {
        let from = ymd(2026, 5, 1).unwrap();
        let to = ymd(2026, 5, 31).unwrap();
        let flags = AbsenceCategoryFlags {
            by_slug: Default::default(),
        };
        let set = expand_absence_date_set(&[], from, to, &flags);
        assert!(set.is_empty());
    }

    /// `sort_categories_desc` is stable: equal-minute categories are sorted by
    /// name ascending, preserving a consistent ordering across runs.
    #[test]
    fn sort_categories_desc_with_all_equal_minutes_sorts_by_name() {
        let mut cats = vec![
            CategoryTotal {
                category: "Zebra".to_string(),
                color: "#3".to_string(),
                minutes: 60,
            },
            CategoryTotal {
                category: "Alpha".to_string(),
                color: "#1".to_string(),
                minutes: 60,
            },
            CategoryTotal {
                category: "Mango".to_string(),
                color: "#2".to_string(),
                minutes: 60,
            },
        ];
        sort_categories_desc(&mut cats);
        assert_eq!(cats[0].category, "Alpha");
        assert_eq!(cats[1].category, "Mango");
        assert_eq!(cats[2].category, "Zebra");
    }

    /// Bug B10: `validate_range` is the shared helper used by the flextime
    /// endpoint (replacing the previously inlined duplicate). Verify it rejects
    /// an inverted range and a range that exceeds 366 days — the same edge
    /// cases the inline code guarded against.
    #[test]
    fn validate_range_rejects_inverted_and_too_long_ranges() {
        let from = ymd(2026, 5, 1).unwrap();
        let to = ymd(2026, 4, 1).unwrap(); // inverted
        assert!(validate_range(from, to).is_err());

        let long_to = ymd(2027, 5, 3).unwrap(); // > 366 days
        assert!((long_to - from).get_days() > 366);
        assert!(validate_range(from, long_to).is_err());
    }

    /// `validate_range` accepts a range that is exactly at the 366-day inclusive boundary (365 diff).
    #[test]
    fn validate_range_accepts_366_day_flextime_window() {
        let from = ymd(2025, 5, 1).unwrap();
        let to = ymd(2026, 5, 1).unwrap(); // 365 diff = 366 inclusive
        assert_eq!((to - from).get_days(), 365);
        assert!(validate_range(from, to).is_ok());
    }

    // ──────────────────────────────────────────────────────────────────────
    // build_break_rules
    // ──────────────────────────────────────────────────────────────────────

    /// Without a first tier there is no rule at all, whatever the second says.
    #[test]
    fn build_break_rules_requires_the_first_tier() {
        assert!(build_break_rules(None, Some(30), Some((9.0, 45))).is_none());
        assert!(build_break_rules(Some(6.0), None, Some((9.0, 45))).is_none());
    }

    /// Hours become exclusive minute thresholds; a valid higher tier is kept.
    #[test]
    fn build_break_rules_keeps_a_genuinely_higher_second_tier() {
        assert_eq!(
            build_break_rules(Some(6.0), Some(30), Some((9.0, 45))),
            Some(vec![(360, 30), (540, 45)])
        );
    }

    /// A second tier that is not higher is dropped rather than silently
    /// overriding the first. Keeping it made the credited hours disagree with
    /// the deduction the time-tracking page shows, which drops it too.
    #[test]
    fn build_break_rules_drops_a_second_tier_that_is_not_higher() {
        assert_eq!(
            build_break_rules(Some(6.0), Some(30), Some((6.0, 60))),
            Some(vec![(360, 30)])
        );
        assert_eq!(
            build_break_rules(Some(9.0), Some(45), Some((6.0, 30))),
            Some(vec![(540, 45)])
        );
        // Collapses onto the first once rounded to whole minutes.
        assert_eq!(
            build_break_rules(Some(6.0), Some(30), Some((6.008, 60))),
            Some(vec![(360, 30)])
        );
    }

    /// A missing second tier simply leaves the single-tier rule.
    #[test]
    fn build_break_rules_without_a_second_tier_yields_one_rule() {
        assert_eq!(
            build_break_rules(Some(6.5), Some(30), None),
            Some(vec![(390, 30)])
        );
    }
}
