use crate::error::{AppError, AppResult};
use crate::time_calc::ymd;
use crate::time_calc::CalendarNumbers;
use crate::time_calc::Days;
use crate::time_calc::ExactMinutes;
use jiff::civil::Date;

/// Enforce the backdating window for auto-approve (sick-like) categories.
/// Other categories already have their start date bounded by the user's Zerf
/// start_date and pass through approval; this guard exists specifically to
/// prevent fraudulent retroactive sick leave from skipping review.
pub fn validate_backdating_window(
    category: &crate::repository::AbsenceCategory,
    start_date: Date,
    today: Date,
) -> AppResult<()> {
    if !category.auto_approve_past {
        return Ok(());
    }
    let earliest = today - Days::new(30);
    if start_date < earliest {
        return Err(AppError::BadRequest(
            "Auto-approved absences cannot be backdated more than 30 days.".into(),
        ));
    }
    Ok(())
}

/// Enforce an end-date bound for absences that will be auto-approved on
/// creation (auto_approve_past category, start_date <= today).  Without this
/// guard an employee can self-approve an absence stretching months into the
/// future in a single request, bypassing any approver review for the future
/// portion.  60 days gives enough room for documented extended sick leave
/// while requiring a re-submission (and implicit approver notification) for
/// anything longer.
///
/// The check is intentionally limited to the case where the absence would be
/// immediately auto-approved (start_date <= today).  A future-start absence
/// via an auto_approve_past category still goes through the requested →
/// approved workflow because `initial_status` is "requested" when start > today.
pub fn validate_auto_approve_end_date(
    category: &crate::repository::AbsenceCategory,
    start_date: Date,
    end_date: Date,
    today: Date,
) -> AppResult<()> {
    if !category.auto_approve_past || start_date > today {
        return Ok(());
    }
    let latest_end = today + Days::new(60);
    if end_date > latest_end {
        return Err(AppError::BadRequest(
            "This absence type can be requested at most 60 days ahead.".into(),
        ));
    }
    Ok(())
}

/// Check whether the date range contains at least one day this contract works
/// and that is not a public holiday.
///
/// With the weekdays recorded this is a sharper question than it used to be. A
/// contract that works Tuesday to Friday has nothing to take off on a Monday,
/// so a request covering only that Monday asks for leave from a day that was
/// never going to be worked.
///
/// An irregular contract needs no special case here. It has no weekday pool,
/// and [`crate::time_calc::WorkSchedule::covers`] answers true for each of its
/// five weekdays, so a range holding a weekday that is not a holiday passes.
/// A weekend-only range does not: nobody's leave account pays for a weekend.
pub fn has_effective_workday(
    schedule: &crate::services::work_schedules::ContractSchedule,
    start_date: Date,
    end_date: Date,
    holidays: &std::collections::HashSet<Date>,
) -> bool {
    let mut day = std::cmp::max(start_date, schedule.start_date);
    while day <= end_date {
        if schedule.history.on(day).covers(day) && !holidays.contains(&day) {
            return true;
        }
        day += Days::new(1);
    }
    false
}

/// Validate that the absence range includes at least one day the contract
/// works and that is not a public holiday.
pub async fn validate_absence_has_workday(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    start_date: Date,
    end_date: Date,
) -> AppResult<()> {
    let holidays = crate::repository::HolidayDb::new(pool.clone())
        .get_dates_in_range(start_date, end_date)
        .await?;
    let schedule = crate::services::work_schedules::contract_schedule(pool, user_id).await?;
    if !has_effective_workday(&schedule, start_date, end_date, &holidays) {
        return Err(AppError::BadRequest(
            "Absence must include at least one workday.".into(),
        ));
    }
    Ok(())
}

/// Clamp an arbitrary date range to an inclusive year window.
/// Returns `None` when there is no overlap.
pub fn clamp_range_to_window(
    start_date: Date,
    end_date: Date,
    window_start: Date,
    window_end: Date,
) -> Option<(Date, Date)> {
    let clamped_start = std::cmp::max(start_date, window_start);
    let clamped_end = std::cmp::min(end_date, window_end);
    (clamped_start <= clamped_end).then_some((clamped_start, clamped_end))
}

/// Sum leave days for a list of date ranges after clamping each range to the
/// provided inclusive window.
///
/// Ranges are treated as a union, not summed independently, so a calendar week
/// touched by two separate bookings is charged once for each of its working
/// days and never twice (the double-count bug where Monday-Tuesday plus
/// Wednesday-Friday counted as five days on a four-day contract).
pub async fn workdays_for_ranges_in_window(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    ranges: &[(Date, Date)],
    window_start: Date,
    window_end: Date,
) -> AppResult<f64> {
    if ranges.is_empty() {
        return Ok(0.0);
    }
    // Collect clamped ranges.
    let mut clamped: Vec<(Date, Date)> = Vec::new();
    for (start_date, end_date) in ranges {
        if let Some((cs, ce)) =
            clamp_range_to_window(*start_date, *end_date, window_start, window_end)
        {
            clamped.push((cs, ce));
        }
    }
    if clamped.is_empty() {
        return Ok(0.0);
    }
    // Single DB round-trip for holidays and workdays config.
    let absence_db = crate::repository::AbsenceDb::new(pool.clone());
    let holidays = absence_db.holidays_set(window_start, window_end).await?;
    let schedule = crate::services::work_schedules::contract_schedule(pool, user_id).await?;
    Ok(workdays_for_ranges_in_window_with_calendar(
        &clamped,
        window_start,
        window_end,
        &holidays,
        &schedule,
    ))
}

/// [`crate::time_calc::scheduled_leave_days`] for one user, loading their
/// holidays and working-day timeline. The counterpart of
/// [`workdays_for_ranges_in_window`] for callers that need the individual days
/// rather than just their number.
pub async fn counted_workdays_for_user(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    ranges: &[(Date, Date)],
    window_start: Date,
    window_end: Date,
) -> AppResult<Vec<Date>> {
    if ranges.is_empty() || window_end < window_start {
        return Ok(Vec::new());
    }
    let absence_db = crate::repository::AbsenceDb::new(pool.clone());
    let holidays = absence_db.holidays_set(window_start, window_end).await?;
    let schedule = crate::services::work_schedules::contract_schedule(pool, user_id).await?;
    Ok(crate::time_calc::scheduled_leave_days(
        &schedule.history,
        ranges,
        schedule.start_date,
        window_start,
        window_end,
        &holidays,
    ))
}

/// Leave days of `ranges` inside `[year_from, year_to]`, split into the part on
/// or before the carryover expiry date and the part after it.
///
/// The split happens *after* counting, never before. Counting the two windows
/// separately would apply the weekly cap to each of them, so a single calendar
/// week straddling the expiry date could be billed for more days than a week
/// can ever cost (see [`crate::time_calc::counted_workdays`]).
pub async fn usage_split_at_expiry(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    ranges: &[(Date, Date)],
    year_from: Date,
    year_to: Date,
    expiry: Date,
) -> AppResult<(f64, f64)> {
    let days = counted_workdays_for_user(pool, user_id, ranges, year_from, year_to).await?;
    let pre_window_end = std::cmp::min(expiry, year_to);
    let before_or_on_expiry = days.iter().filter(|day| **day <= pre_window_end).count() as f64;
    Ok((before_or_on_expiry, days.len() as f64 - before_or_on_expiry))
}

/// Count leave days for already-loaded absence ranges with a caller-provided
/// calendar and timeline.
///
/// Team reports use this after loading every account range, the month's
/// holidays and each person's schedule in bulk, avoiding a database round trip
/// for every user/account cell. Counting is by union, so a week touched twice
/// is charged once.
pub fn workdays_for_ranges_in_window_with_calendar(
    ranges: &[(Date, Date)],
    window_start: Date,
    window_end: Date,
    holidays: &std::collections::HashSet<Date>,
    schedule: &crate::services::work_schedules::ContractSchedule,
) -> f64 {
    crate::time_calc::scheduled_leave_days(
        &schedule.history,
        ranges,
        schedule.start_date,
        window_start,
        window_end,
        holidays,
    )
    .len() as f64
}

/// The date that anchors annual-leave proration and carryover-source-year
/// iteration: the configured `hire_date` when present, otherwise `start_date`.
///
/// `start_date` doubles as the boundary for time entries/absences and the
/// flextime starting-balance anchor, so it cannot always serve as the
/// employment-start reference too — e.g. when Zerf is introduced to an
/// existing team, an employee's Zerf `start_date` (this year) would otherwise
/// wrongly pro-rate their full-year entitlement. `hire_date` lets admins record
/// the real employment start separately; `None` preserves prior behavior.
pub fn leave_entitlement_anchor(user: &crate::middleware::auth::User) -> Date {
    user.hire_date.unwrap_or(user.start_date)
}

/// Pro-rate annual leave entitlement for a user who started mid-year.
///
/// Counts in twelfths — the month of entry counts as a whole month — which is
/// how German leave law (BUrlG §5) apportions a partial year. A day-granular
/// variant was tried and reverted: it silently changed every mid-year joiner's
/// entitlement and does not match the twelfths rule employees are used to.
pub fn pro_rate_entitlement(user_start_date: Date, year: i32, entitled: i64) -> i64 {
    let year_start = ymd(year, 1, 1).unwrap();
    let year_end = ymd(year, 12, 31).unwrap();
    if user_start_date > year_end {
        0
    } else if user_start_date > year_start {
        let months_remaining = f64::from(13 - user_start_date.month());
        ((entitled as f64) * months_remaining / 12.0).ceil() as i64
    } else {
        entitled
    }
}

/// Parse the carryover expiry date setting (MM-DD) into a Date for the given year.
pub fn parse_expiry_date(setting: &str, year: i32) -> Option<Date> {
    let (month_str, day_str) = setting.split_once('-')?;
    let month: u32 = month_str.parse().ok()?;
    let configured_day: u32 = day_str.parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }

    let next_month_start = if month == 12 {
        ymd(year + 1, 1, 1)?
    } else {
        ymd(year, month + 1, 1)?
    };
    let max_day = u32::try_from((next_month_start - Days::new(1)).day()).ok()?;
    let effective_day = configured_day.min(max_day);
    ymd(year, month, effective_day)
}

/// Return the account configuration guaranteed by the database invariant.
/// Keeping this conversion at the service boundary gives callers a clear error
/// instead of silently calculating a balance from malformed direct-SQL data.
fn leave_account_configuration(
    category: &crate::repository::AbsenceCategory,
) -> AppResult<(i64, &str, i32)> {
    if !category.has_leave_account() {
        return Err(AppError::Internal(
            "Leave-account calculation requires a leave-account category.".into(),
        ));
    }
    let default_days = category.leave_account_default_days.ok_or_else(|| {
        AppError::Internal("Leave-account category has no default entitlement.".into())
    })?;
    let expiry = category
        .leave_account_carryover_expiry
        .as_deref()
        .ok_or_else(|| {
            AppError::Internal("Leave-account category has no carryover expiry.".into())
        })?;
    let start_year = category
        .leave_account_start_year
        .ok_or_else(|| AppError::Internal("Leave-account category has no start year.".into()))?;
    Ok((default_days, expiry, start_year))
}

/// A user has no entitlement and no carryover before both the user and the
/// account exist. The account start year deliberately does not affect the
/// within-year proration anchor.
pub fn effective_leave_account_start_year(
    user: &crate::middleware::auth::User,
    category: &crate::repository::AbsenceCategory,
) -> AppResult<i32> {
    let (_, _, account_start_year) = leave_account_configuration(category)?;
    Ok(user.start_date.year_number().max(account_start_year))
}

/// True when a leave-account tile should remain visible for this user.
/// Access grants visibility unconditionally. When access has been revoked,
/// the tile still stays visible if there is an active (not
/// cancelled/rejected) absence charged to the account that is ongoing or in
/// the future — so nobody loses sight of what is still consuming that
/// balance. Once every active booking on a revoked account is fully in the
/// past (or there never was one), the tile is hidden. This narrows the
/// original "revoked accounts stay visible" rule (see `PLAN.md`'s
/// leave-account access addendum) for this specific case.
pub async fn leave_account_tile_is_visible(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    category_id: i64,
    today: Date,
) -> AppResult<bool> {
    use crate::repository::{AbsenceCategoryDb, AbsenceDb};
    if AbsenceCategoryDb::new(pool.clone())
        .is_enabled_for_user(category_id, user_id)
        .await?
    {
        return Ok(true);
    }
    AbsenceDb::new(pool.clone())
        .has_active_or_future_leave_account_usage(user_id, category_id, today)
        .await
}

/// Resolve a user's per-category base entitlement with a possible yearly
/// override. Values are stored by immutable category id, never by name/slug.
pub async fn effective_leave_account_days(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    category_id: i64,
    year: i32,
) -> AppResult<i64> {
    crate::repository::UserDb::new(pool.clone())
        .effective_leave_account_days(user_id, category_id, year)
        .await
}

pub async fn carryover_days_into_year(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    category: &crate::repository::AbsenceCategory,
    year: i32,
) -> AppResult<i64> {
    // Carryover can only be derived from years Zerf actually recorded usage
    // for, i.e. from `start_date` onward — NOT from `leave_entitlement_anchor`.
    // `hire_date` may anchor entitlement many years before `start_date`; looping
    // from there would "carry over" full entitlements for years with zero
    // recorded usage (Zerf has no data before `start_date`), wildly inflating
    // the result. The entitlement *within* each iterated year still must respect
    // `hire_date` (via `pro_rate_entitlement(anchor, ...)` below) — that is what
    // correctly gives a long-tenured new Zerf user their full (non-prorated)
    // entitlement for their start-date year.
    let (_, expiry_setting, _) = leave_account_configuration(category)?;
    let first_year = effective_leave_account_start_year(user, category)?;
    if year <= first_year {
        return Ok(0);
    }

    let today = crate::services::settings::app_today(pool).await;
    let anchor = leave_entitlement_anchor(user);
    let absence_db = crate::repository::AbsenceDb::new(pool.clone());
    let mut incoming_carryover = 0;

    for source_year in first_year..year {
        let entitled =
            effective_leave_account_days(pool, user.id, category.id, source_year).await?;
        let effective_entitlement = pro_rate_entitlement(anchor, source_year, entitled);
        let year_from = ymd(source_year, 1, 1).unwrap();
        let year_to = ymd(source_year, 12, 31).unwrap();
        let expiry_date = parse_expiry_date(expiry_setting, source_year);

        // Phantom-carryover guard: if this source year has not yet started (it
        // is entirely in the future), no vacation rows exist yet so base_usage
        // would be 0 and we would carry over a full phantom entitlement for a
        // year that hasn't happened. Skip such years entirely by treating them
        // as if the employee used their full entitlement — i.e. no net carryover
        // flows out of a year that hasn't started.
        //
        // Years that HAVE started (current year or past years) are handled
        // normally: all recorded absences (including future-dated rows inside
        // the year) are counted, because they already exist in the database.
        if source_year > today.year_number() {
            // No carry-through from an unstarted year.
            incoming_carryover = 0;
            continue;
        }

        // Pessimistic sourcing: count requested and cancellation_pending absences
        // as consumed in the source year, not just approved ones. This closes the
        // cross-year double-grant path:
        //
        //   A requested December absence reserves December's budget via
        //   vacation_ranges_in_year_tx (which includes requested/pending) while
        //   simultaneously appearing as unused when computing next-year carryover
        //   (which previously counted only "approved"). Both sides would be
        //   approved, exceeding the entitlement by the pending amount.
        //
        // With pessimistic sourcing, a pending request that reserves this year's
        //  budget also reduces the carryover it grants, so the sum of approved
        // days across both years cannot exceed the real entitlement.
        let statuses = &["approved", "requested", "cancellation_pending"];

        // Carryover source is scoped to the account booked on the absence,
        // not to the displayed absence category or its current cost type.
        let source_ranges = absence_db
            .leave_account_absence_ranges_in_year(
                user.id,
                category.id,
                year_from,
                year_to,
                statuses,
            )
            .await?;
        let base_usage = if let Some(expiry) = expiry_date {
            let (pre_usage, post_usage) =
                usage_split_at_expiry(pool, user.id, &source_ranges, year_from, year_to, expiry)
                    .await?;
            entitlement_days_used(incoming_carryover, pre_usage, post_usage)
        } else {
            let total_usage =
                workdays_for_ranges_in_window(pool, user.id, &source_ranges, year_from, year_to)
                    .await?;
            (total_usage - incoming_carryover as f64).max(0.0)
        };

        incoming_carryover = std::cmp::max(0, effective_entitlement - base_usage.round() as i64);
    }

    Ok(incoming_carryover)
}

/// Build a year-level entitlement context for one leave account.
pub async fn leave_account_year_context(
    pool: &crate::db::DatabasePool,
    user: &crate::middleware::auth::User,
    category: &crate::repository::AbsenceCategory,
    year: i32,
    today: Date,
) -> AppResult<(i64, i64, bool)> {
    let (_, expiry_setting, _) = leave_account_configuration(category)?;
    if year < effective_leave_account_start_year(user, category)? {
        return Ok((0, 0, false));
    }
    let entitled = effective_leave_account_days(pool, user.id, category.id, year).await?;
    let effective_entitlement =
        pro_rate_entitlement(leave_entitlement_anchor(user), year, entitled);
    let carryover_days = carryover_days_into_year(pool, user, category, year).await?;

    let expiry_date = parse_expiry_date(expiry_setting, year).ok_or_else(|| {
        AppError::Internal("Leave-account category has an invalid carryover expiry.".into())
    })?;
    let carryover_expired = today > expiry_date;
    Ok((effective_entitlement, carryover_days, carryover_expired))
}

pub const LEAVE_ACCOUNT_DAY_EPSILON: f64 = 0.000_001;

pub fn exceeds_leave_account_budget(required_days: f64, budget_days: f64) -> bool {
    required_days - budget_days > LEAVE_ACCOUNT_DAY_EPSILON
}

/// Days of a year's own entitlement its bookings use up.
///
/// Days up to and including the expiry date use the carryover first and only
/// what is left of them touches the entitlement; every later day has to come
/// out of the entitlement. This also holds once the carryover has lapsed: days
/// taken while it was valid stay covered by it. The year is overdrawn when the
/// result is larger than the entitlement.
pub fn entitlement_days_used(
    carryover_days: i64,
    used_before_expiry: f64,
    used_after_expiry: f64,
) -> f64 {
    (used_before_expiry - carryover_days as f64).max(0.0) + used_after_expiry
}

/// Carryover days that can still be spent.
///
/// Carryover only pays for days up to and including the expiry date, so it is
/// worth no more than the working days that lie before it. An account whose
/// carryover expires on 1 January has none, because that day is a holiday:
/// adding the carryover to the available days all the same promised leave that
/// every request for it was then refused.
pub fn spendable_carryover_days(
    carryover_days: i64,
    working_days_before_expiry: f64,
    used_before_expiry: f64,
) -> f64 {
    ((carryover_days as f64).min(working_days_before_expiry) - used_before_expiry).max(0.0)
}

/// Calculate the source-year amount that can flow to the following year. The
/// caller supplies account-scoped ranges so the same rules work for persisted
/// balances and for a transaction that includes a proposed request.
async fn carryover_from_source_ranges(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    source_year: i32,
    effective_entitlement: i64,
    incoming_carryover: i64,
    expiry_setting: &str,
    ranges: &[(Date, Date)],
) -> AppResult<i64> {
    let year_from = ymd(source_year, 1, 1).expect("valid source year has a first day");
    let year_to = ymd(source_year, 12, 31).expect("valid source year has a last day");
    let expiry = parse_expiry_date(expiry_setting, source_year).ok_or_else(|| {
        AppError::Internal("Leave-account category has an invalid carryover expiry.".into())
    })?;
    let (pre_usage, post_usage) =
        usage_split_at_expiry(pool, user_id, ranges, year_from, year_to, expiry).await?;
    let base_usage = entitlement_days_used(incoming_carryover, pre_usage, post_usage);
    Ok((effective_entitlement - base_usage.round() as i64).max(0))
}

/// Compute carryover for a pending mutation. It uses the transaction-visible
/// account ranges and includes the proposed range exactly once, so a request
/// crossing New Year's Day cannot mint carryover from its own source-year days.
/// Without a proposed range it answers what the year receives if the mutation
/// does not happen.
async fn carryover_days_into_year_tx(
    pool: &crate::db::DatabasePool,
    tx: &mut crate::db::PgConnection,
    user: &crate::middleware::auth::User,
    category: &crate::repository::AbsenceCategory,
    year: i32,
    proposed: Option<(Date, Date)>,
    exclude_id: Option<i64>,
) -> AppResult<i64> {
    let (_, expiry_setting, _) = leave_account_configuration(category)?;
    let first_year = effective_leave_account_start_year(user, category)?;
    if year <= first_year {
        return Ok(0);
    }

    let today = crate::services::settings::app_today(pool).await;
    let mut incoming_carryover = 0;
    for source_year in first_year..year {
        if source_year > today.year_number() {
            incoming_carryover = 0;
            continue;
        }
        let year_from = ymd(source_year, 1, 1).expect("valid source year has a first day");
        let year_to = ymd(source_year, 12, 31).expect("valid source year has a last day");
        let entitled =
            effective_leave_account_days(pool, user.id, category.id, source_year).await?;
        let effective_entitlement =
            pro_rate_entitlement(leave_entitlement_anchor(user), source_year, entitled);
        let mut ranges = crate::repository::AbsenceDb::leave_account_ranges_in_year_tx(
            tx,
            user.id,
            category.id,
            year_from,
            year_to,
            exclude_id,
        )
        .await?;
        if let Some(range) =
            proposed.and_then(|(start, end)| clamp_range_to_window(start, end, year_from, year_to))
        {
            ranges.push(range);
        }
        incoming_carryover = carryover_from_source_ranges(
            pool,
            user.id,
            source_year,
            effective_entitlement,
            incoming_carryover,
            expiry_setting,
            &ranges,
        )
        .await?;
    }
    Ok(incoming_carryover)
}

/// Minutes a flextime-cost absence over `[from, to]` has still to take off the
/// balance, i.e. the target of every day the balance does not carry yet.
///
/// The balance only counts days of approved weeks (`ApprovedWeeks`). A day in
/// any other week — one still being worked, one waiting for approval, one
/// rejected, wherever it lies relative to the last approved week — is not in it
/// yet and will be the moment its week is approved, with the target kept and no
/// hours booked. Those are the days priced here. Days of an approved week are
/// left out because the balance already holds them.
///
/// The cost is returned in minutes rather than days, because what one day
/// costs is a question about that day. A contract whose working days change
/// partway through the range prices each half by the pattern in force on it,
/// and a flat "days times one rate" cannot express that.
///
/// Days are counted by the contract's own working days: a Tuesday-to-Friday
/// contract is away on Tuesday, Wednesday, Thursday and Friday, and its Monday
/// costs nothing because it was never worked. A contract with no recorded
/// pattern still sees the whole pool, so it keeps costing exactly what it
/// costs today.
///
/// The cost is unrounded, like the balance it is taken from.
async fn flextime_cost_minutes(
    pool: &crate::db::DatabasePool,
    schedule: &crate::services::work_schedules::ContractSchedule,
    approved: &crate::services::reports::ApprovedWeeks,
    from: Date,
    to: Date,
) -> AppResult<ExactMinutes> {
    if to < from {
        return Ok(ExactMinutes::ZERO);
    }
    let holidays = crate::repository::HolidayDb::new(pool.clone())
        .get_dates_in_range(from, to)
        .await?;
    let mut minutes = ExactMinutes::ZERO;
    let mut day = std::cmp::max(from, schedule.start_date);
    while day <= to {
        let day_schedule = schedule.history.on(day);
        if !approved.counts(day) && day_schedule.covers(day) && !holidays.contains(&day) {
            // The hours in force on this very day, not today's.
            minutes += day_schedule.day_minutes_on(day, schedule.weekly_hours.on(day));
        }
        day += Days::new(1);
    }
    Ok(minutes)
}

/// Validate that a flextime-cost absence (cost_type='flextime') does not
/// push the user's flextime balance below the configured floor.
///
/// The check accounts for:
/// 1. The current balance through the end of the last fully approved week
///    (from `build_flextime_for_user`).
/// 2. The cost of OTHER pending/approved/cancellation_pending flextime-cost
///    absences on every day the balance does not carry yet — days of weeks
///    that are not approved, before the cutoff as well as after it. These are
///    committed deductions that are not yet reflected in the balance. Without
///    this, multiple requests that each individually fit could be approved
///    together and breach the floor.
/// 3. The cost of the proposed range itself, on the same days.
///
/// `exclude_id` excludes the absence being edited/approved from (2) so it is
/// not double-counted with (3).
///
/// Known limitation: the guard covers absence cost only. Approving a timesheet
/// week is never floor-checked, so a week whose booked hours fall short of the
/// target still lowers the balance — possibly below the floor — the moment it
/// is approved and the cutoff moves past it. That is independent of any
/// absence and predates the cutoff rule. Fixing it needs a prospective-cutoff
/// simulation at approval time and is out of scope here.
pub async fn validate_flextime_balance(
    pool: &crate::db::DatabasePool,
    tx: &mut crate::db::PgConnection,
    user: &crate::middleware::auth::User,
    start_date: Date,
    end_date: Date,
    exclude_id: Option<i64>,
) -> AppResult<()> {
    use crate::repository::AbsenceDb;
    // A contract with no work target has no flextime account to spend from, and
    // one with no weekday pool at all has no target to spend.
    if !crate::roles::has_work_target(&user.role, user.tracks_time)
        || crate::time_calc::potential_workdays_per_week(user.workdays_per_week) == 0
    {
        return Ok(());
    }
    let schedule = crate::services::work_schedules::contract_schedule(pool, user.id).await?;

    let floor_min: i64 =
        crate::services::settings::load_setting(pool, "flextime_min_balance_min", "0")
            .await?
            .parse::<i64>()
            .unwrap_or(0);

    // (1) Current flextime balance = cumulative balance through the cutoff date
    // (end of last fully approved week).
    let approved = crate::services::reports::approved_weeks(
        pool,
        user.id,
        user.start_date,
        user.workdays_per_week,
    )
    .await?;
    let cutoff_date = approved.cutoff_date;
    let balance_through_cutoff = if cutoff_date < user.start_date {
        // Cutoff is before the start date: no approved history exists yet.
        ExactMinutes::ZERO
    } else {
        let (flextime_days, _) =
            crate::services::reports::build_flextime_for_user(pool, user, cutoff_date, cutoff_date)
                .await?;
        flextime_days
            .first()
            .map(|day| day.exact_balance)
            .unwrap_or_default()
    };

    let unaccounted_from = cutoff_date + Days::new(1);

    // Admin bookings are not gated on week approval, so one dated after the
    // cutoff is already binding even though the ledger above stops there.
    // Counting it here keeps a post-cutoff debit from being spent twice.
    // Deliberately unbounded at the far end: a carry-in balance booked for a
    // contract that starts in the future is just as committed as one from
    // last week, and dropping it would understate what the person may spend.
    let post_cutoff_adjustments_min = crate::repository::FlextimeAdjustmentDb::new(pool.clone())
        .sum_from(user.id, user.start_date, unaccounted_from)
        .await?;
    let current_balance =
        balance_through_cutoff + ExactMinutes::from_minutes(post_cutoff_adjustments_min);

    // (2) Committed-but-not-yet-accounted flextime usage from OTHER absences.
    //
    // cost_type='flextime' absences cost the day's target because the day keeps
    // it while the user logs zero hours. Only days of approved weeks are in the
    // balance above; every other day, before the cutoff or after it, is still
    // to be charged (see `flextime_cost_minutes`). Looking only past the cutoff
    // missed an absence in an earlier week that is still open: it was in no
    // balance and in no commitment, so a request could pass that pushed the
    // balance below the floor the moment that week was approved.
    //
    // Including `requested` and `cancellation_pending` is conservative: a
    // pending request will probably be approved; a cancellation request might
    // not be honoured. Both can reduce the balance, so we treat them as
    // committed for safety. The `exclude_id` skips the absence we're
    // validating right now (it would otherwise count itself in step 2 AND in
    // step 3 below).
    let committed_ranges =
        AbsenceDb::flextime_cost_ranges_after_tx(tx, user.id, user.start_date, exclude_id).await?;
    let mut committed_cost = ExactMinutes::ZERO;
    for (range_start, range_end) in &committed_ranges {
        committed_cost +=
            flextime_cost_minutes(pool, &schedule, &approved, *range_start, *range_end).await?;
    }

    // (3) The proposed range itself, priced the same way. Days of an approved
    // week were already counted in current_balance with the target preserved
    // (because cost_type='flextime' never removes the target), so approving or
    // creating the absence does not add new cost for those days.
    let proposed_cost =
        flextime_cost_minutes(pool, &schedule, &approved, start_date, end_date).await?;

    // Judged in whole minutes, the way the account will show the balance
    // afterwards. Nobody can work off a fraction of a minute, so a balance that
    // reads as the floor has reached it.
    let remaining_balance = current_balance - committed_cost - proposed_cost;
    if remaining_balance.rounded() < floor_min {
        return Err(AppError::BadRequest(
            "Not enough flextime balance for this absence.".into(),
        ));
    }
    Ok(())
}

/// Validate the account recorded for a new, edited, or approved absence.
/// The account id is passed from the category at creation and from the stored
/// booking at approval, so historical migrations cannot be rebilled when a
/// displayed category later changes.
///
/// `exclude_id` is the absence being edited or approved, so its stored days are
/// not counted beside the proposed ones.
pub async fn validate_leave_account_balance(
    pool: &crate::db::DatabasePool,
    tx: &mut crate::db::PgConnection,
    user: &crate::middleware::auth::User,
    category: &crate::repository::AbsenceCategory,
    start_date: Date,
    end_date: Date,
    exclude_id: Option<i64>,
) -> AppResult<()> {
    let first_year = effective_leave_account_start_year(user, category)?;
    let proposed = (start_date, end_date);
    for year in start_date.year_number()..=end_date.year_number() {
        if year < first_year {
            return Err(AppError::BadRequest(
                "This leave account has not started for the selected year.".into(),
            ));
        }
        let carryover_days =
            carryover_days_into_year_tx(pool, tx, user, category, year, Some(proposed), exclude_id)
                .await?;
        let account_year = load_account_year_tx(pool, tx, user, category, year, exclude_id).await?;
        // The year is counted once with the proposal in it. Counting the
        // proposal on its own and adding it up would charge a week that is
        // already partly booked its weekly quota a second time and reject
        // requests that in fact fit.
        let mut ranges = account_year.ranges.clone();
        ranges.push(proposed);
        let days_used = account_year
            .entitlement_days_used(pool, user.id, &ranges, carryover_days)
            .await?;
        if exceeds_leave_account_budget(days_used, account_year.entitlement as f64) {
            return Err(AppError::BadRequest(
                "Not enough remaining leave-account days.".into(),
            ));
        }
    }
    validate_carryover_spent_in_later_years(pool, tx, user, category, proposed, exclude_id).await
}

/// Refuse a booking whose days are already spent as carryover in a later year.
///
/// Leftover days of this year can be booked for next year long before this
/// year is over. Checking only the years a request itself touches let the same
/// days be booked a second time in this year: the request fitted this year, and
/// nobody looked at next year, whose carryover it had just taken away.
///
/// A later year that is overdrawn for another reason, such as an entitlement an
/// admin has lowered since, does not block a request that changes nothing about
/// it: only a request that makes the shortfall larger is refused.
async fn validate_carryover_spent_in_later_years(
    pool: &crate::db::DatabasePool,
    tx: &mut crate::db::PgConnection,
    user: &crate::middleware::auth::User,
    category: &crate::repository::AbsenceCategory,
    proposed: (Date, Date),
    exclude_id: Option<i64>,
) -> AppResult<()> {
    let today = crate::services::settings::app_today(pool).await;
    // A year that has not started passes nothing on (see
    // `carryover_days_into_year`), so next year is the last one to look at.
    let last_year_receiving_carryover = today.year_number() + 1;
    for year in proposed.1.year_number() + 1..=last_year_receiving_carryover {
        let account_year = load_account_year_tx(pool, tx, user, category, year, exclude_id).await?;
        if account_year.ranges.is_empty() {
            continue;
        }
        let carryover_without =
            carryover_days_into_year_tx(pool, tx, user, category, year, None, exclude_id).await?;
        let carryover_with =
            carryover_days_into_year_tx(pool, tx, user, category, year, Some(proposed), exclude_id)
                .await?;
        if carryover_with >= carryover_without {
            continue;
        }
        let used_without = account_year
            .entitlement_days_used(pool, user.id, &account_year.ranges, carryover_without)
            .await?;
        let used_with = account_year
            .entitlement_days_used(pool, user.id, &account_year.ranges, carryover_with)
            .await?;
        let entitlement = account_year.entitlement as f64;
        if exceeds_leave_account_budget(used_with, used_without.max(entitlement)) {
            return Err(AppError::BadRequest(
                "These days are already needed for absences booked in the following year.".into(),
            ));
        }
    }
    Ok(())
}

/// One year of a person's leave account as a pending mutation sees it.
struct LeaveAccountYear {
    year_from: Date,
    year_to: Date,
    /// Last day the carryover into this year can be used.
    carryover_expiry: Date,
    /// Entitlement after proration, without carryover.
    entitlement: i64,
    /// Every booking that reserves days in this year, except the absence being
    /// edited or approved.
    ranges: Vec<(Date, Date)>,
}

impl LeaveAccountYear {
    /// [`entitlement_days_used`] for `ranges` counted in this year.
    async fn entitlement_days_used(
        &self,
        pool: &crate::db::DatabasePool,
        user_id: i64,
        ranges: &[(Date, Date)],
        carryover_days: i64,
    ) -> AppResult<f64> {
        let (used_before_expiry, used_after_expiry) = usage_split_at_expiry(
            pool,
            user_id,
            ranges,
            self.year_from,
            self.year_to,
            self.carryover_expiry,
        )
        .await?;
        Ok(entitlement_days_used(
            carryover_days,
            used_before_expiry,
            used_after_expiry,
        ))
    }
}

async fn load_account_year_tx(
    pool: &crate::db::DatabasePool,
    tx: &mut crate::db::PgConnection,
    user: &crate::middleware::auth::User,
    category: &crate::repository::AbsenceCategory,
    year: i32,
    exclude_id: Option<i64>,
) -> AppResult<LeaveAccountYear> {
    let (_, expiry_setting, _) = leave_account_configuration(category)?;
    let carryover_expiry = parse_expiry_date(expiry_setting, year).ok_or_else(|| {
        AppError::Internal("Leave-account category has an invalid carryover expiry.".into())
    })?;
    let year_from = ymd(year, 1, 1).expect("valid selected year has a first day");
    let year_to = ymd(year, 12, 31).expect("valid selected year has a last day");
    let entitled = effective_leave_account_days(pool, user.id, category.id, year).await?;
    let ranges = crate::repository::AbsenceDb::leave_account_ranges_in_year_tx(
        tx,
        user.id,
        category.id,
        year_from,
        year_to,
        exclude_id,
    )
    .await?;
    Ok(LeaveAccountYear {
        year_from,
        year_to,
        carryover_expiry,
        entitlement: pro_rate_entitlement(leave_entitlement_anchor(user), year, entitled),
        ranges,
    })
}

/// Total workdays across all categories whose `auto_approve_past` flag is set
/// (sick-like). Used by the team report's "sick days" column.
pub async fn auto_approve_workdays(
    pool: &crate::db::DatabasePool,
    user_id: i64,
    from: Date,
    to: Date,
) -> AppResult<f64> {
    crate::repository::AbsenceDb::new(pool.clone())
        .auto_approve_workdays_total(user_id, from, to)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Timestamp;
    use std::collections::HashSet;

    // ──────────────────────────────────────────────────────────────────────
    // validate_sick_start_date
    // ──────────────────────────────────────────────────────────────────────

    fn sample_category(slug: &str, auto_approve_past: bool) -> crate::repository::AbsenceCategory {
        crate::repository::AbsenceCategory {
            id: 1,
            slug: slug.to_string(),
            name: slug.to_string(),
            color: "#000000".to_string(),
            sort_order: 0,
            active: true,
            cost_type: "none".to_string(),
            auto_approve_past,
            unpaid: false,
            medical_certificate_relevant: false,
            leave_account_default_days: None,
            leave_account_carryover_expiry: None,
            leave_account_start_year: None,
        }
    }

    /// Categories without auto_approve_past skip the 30-day window entirely.
    #[test]
    fn validate_backdating_window_skips_review_categories() {
        let today = ymd(2026, 5, 22).unwrap();
        let category = sample_category("vacation", false);
        let old_start = ymd(2020, 1, 1).unwrap();
        assert!(validate_backdating_window(&category, old_start, today).is_ok());
    }

    /// An auto-approve category accepts today and the 30-day boundary.
    #[test]
    fn validate_backdating_window_accepts_recent_auto_approve_start() {
        let today = ymd(2026, 5, 22).unwrap();
        let category = sample_category("sick", true);
        let boundary = today - Days::new(30);
        assert!(validate_backdating_window(&category, boundary, today).is_ok());
        assert!(validate_backdating_window(&category, today, today).is_ok());
    }

    /// An auto-approve category rejects start dates older than 30 days.
    #[test]
    fn validate_backdating_window_rejects_old_auto_approve_start() {
        let today = ymd(2026, 5, 22).unwrap();
        let category = sample_category("sick", true);
        let too_old = today - Days::new(31);
        let err = validate_backdating_window(&category, too_old, today).unwrap_err();
        assert!(matches!(err, crate::error::AppError::BadRequest(_)));
    }

    // ──────────────────────────────────────────────────────────────────────
    // has_effective_workday
    // ──────────────────────────────────────────────────────────────────────

    /// Build a contract for these tests: `weekdays` empty means no recorded
    /// pattern, so the old day count answers instead.
    fn contract(
        weekdays: &[u8],
        workdays_per_week: i16,
    ) -> crate::services::work_schedules::ContractSchedule {
        use crate::time_calc::{WorkSchedule, WorkScheduleHistory};
        let long_ago = ymd(2000, 1, 1).unwrap();
        let fallback = WorkSchedule::without_fixed_days(workdays_per_week);
        let history = match WorkSchedule::fixed(weekdays) {
            Some(fixed) => WorkScheduleHistory::new(vec![(long_ago, fixed)], fallback),
            None => WorkScheduleHistory::without_history(fallback),
        };
        crate::services::work_schedules::ContractSchedule {
            history,
            weekly_hours: crate::time_calc::WeeklyHoursHistory::constant(40.0),
            start_date: long_ago,
        }
    }

    /// A range that contains at least one Mon–Fri day and no holidays must
    /// return true.
    #[test]
    fn has_effective_workday_returns_true_when_workday_present() {
        // 2026-05-18 is a Monday.
        let monday = ymd(2026, 5, 18).unwrap();
        let friday = ymd(2026, 5, 22).unwrap();
        assert!(has_effective_workday(
            &contract(&[], 5),
            monday,
            friday,
            &HashSet::new()
        ));
    }

    /// A range that only covers Saturday and Sunday must return false for a
    /// standard 5-day contract.
    #[test]
    fn has_effective_workday_returns_false_for_weekend_only_range() {
        // 2026-05-23 Saturday, 2026-05-24 Sunday.
        let sat = ymd(2026, 5, 23).unwrap();
        let sun = ymd(2026, 5, 24).unwrap();
        assert!(!has_effective_workday(
            &contract(&[], 5),
            sat,
            sun,
            &HashSet::new()
        ));
    }

    /// A holiday falling on the only workday must result in false.
    #[test]
    fn has_effective_workday_returns_false_when_sole_workday_is_holiday() {
        // 2026-05-18 Monday — add it as a holiday.
        let monday = ymd(2026, 5, 18).unwrap();
        let mut holidays = HashSet::new();
        holidays.insert(monday);
        // Range is exactly one Monday — blocked by holiday.
        assert!(!has_effective_workday(
            &contract(&[], 5),
            monday,
            monday,
            &holidays
        ));
    }

    /// A contract with no recorded pattern is not pinned to particular
    /// weekdays: any Monday-to-Friday day can be one of its working days, so a
    /// four-day contract still accepts a Friday.
    #[test]
    fn has_effective_workday_accepts_any_weekday_without_a_pattern() {
        // 2026-05-22 is a Friday, 2026-05-21 a Thursday.
        let friday = ymd(2026, 5, 22).unwrap();
        let thursday = ymd(2026, 5, 21).unwrap();
        assert!(has_effective_workday(
            &contract(&[], 4),
            friday,
            friday,
            &HashSet::new()
        ));
        assert!(has_effective_workday(
            &contract(&[], 4),
            thursday,
            thursday,
            &HashSet::new()
        ));
    }

    /// A recorded pattern *is* pinned, which is the whole point of it. Somebody
    /// who works Tuesday to Friday has nothing to take off on a Monday, so a
    /// request covering only that Monday asks for leave from a day that was
    /// never going to be worked. The same request on their Tuesday is fine.
    #[test]
    fn has_effective_workday_rejects_a_day_the_pattern_does_not_work() {
        // 2026-05-18 is a Monday, 2026-05-19 the Tuesday after it.
        let monday = ymd(2026, 5, 18).unwrap();
        let tuesday = ymd(2026, 5, 19).unwrap();
        let tue_to_fri = contract(&[2u8, 3, 4, 5], 4);
        assert!(!has_effective_workday(
            &tue_to_fri,
            monday,
            monday,
            &HashSet::new()
        ));
        assert!(has_effective_workday(
            &tue_to_fri,
            tuesday,
            tuesday,
            &HashSet::new()
        ));
    }

    // ──────────────────────────────────────────────────────────────────────
    // clamp_range_to_window
    // ──────────────────────────────────────────────────────────────────────

    /// A range fully inside the window must pass through unchanged.
    #[test]
    fn clamp_range_to_window_returns_unchanged_when_inside_window() {
        let start = ymd(2026, 3, 10).unwrap();
        let end = ymd(2026, 3, 20).unwrap();
        let ws = ymd(2026, 1, 1).unwrap();
        let we = ymd(2026, 12, 31).unwrap();
        assert_eq!(
            clamp_range_to_window(start, end, ws, we),
            Some((start, end))
        );
    }

    /// A range that starts before the window and ends inside it must be
    /// clamped to the window start.
    #[test]
    fn clamp_range_to_window_clamps_left_overhang() {
        let start = ymd(2025, 12, 20).unwrap();
        let end = ymd(2026, 1, 10).unwrap();
        let ws = ymd(2026, 1, 1).unwrap();
        let we = ymd(2026, 12, 31).unwrap();
        let result = clamp_range_to_window(start, end, ws, we).unwrap();
        assert_eq!(result.0, ws);
        assert_eq!(result.1, end);
    }

    /// A range that starts inside the window and ends beyond it must be
    /// clamped to the window end.
    #[test]
    fn clamp_range_to_window_clamps_right_overhang() {
        let start = ymd(2026, 12, 20).unwrap();
        let end = ymd(2027, 1, 5).unwrap();
        let ws = ymd(2026, 1, 1).unwrap();
        let we = ymd(2026, 12, 31).unwrap();
        let result = clamp_range_to_window(start, end, ws, we).unwrap();
        assert_eq!(result.0, start);
        assert_eq!(result.1, we);
    }

    /// A range entirely outside (before) the window must return None.
    #[test]
    fn clamp_range_to_window_returns_none_when_no_overlap() {
        let start = ymd(2025, 1, 1).unwrap();
        let end = ymd(2025, 12, 31).unwrap();
        let ws = ymd(2026, 1, 1).unwrap();
        let we = ymd(2026, 12, 31).unwrap();
        assert!(clamp_range_to_window(start, end, ws, we).is_none());
    }

    // ──────────────────────────────────────────────────────────────────────
    // pro_rate_entitlement
    // ──────────────────────────────────────────────────────────────────────

    /// A user who started before the year receives the full entitlement.
    #[test]
    fn pro_rate_entitlement_returns_full_when_started_before_year() {
        let start = ymd(2025, 6, 1).unwrap();
        assert_eq!(pro_rate_entitlement(start, 2026, 30), 30);
    }

    /// A user whose start date is after the end of the year gets 0.
    #[test]
    fn pro_rate_entitlement_returns_zero_when_not_yet_started() {
        let start = ymd(2027, 1, 1).unwrap();
        assert_eq!(pro_rate_entitlement(start, 2026, 30), 0);
    }

    /// A user who started on Jan 1 of the target year gets the full entitlement.
    #[test]
    fn pro_rate_entitlement_full_when_start_is_jan_first() {
        let start = ymd(2026, 1, 1).unwrap();
        assert_eq!(pro_rate_entitlement(start, 2026, 30), 30);
    }

    /// Twelfths: a July 1 start leaves 6 of 12 months => ceil(30 * 6 / 12) = 15.
    #[test]
    fn pro_rate_entitlement_mid_year_rounds_up() {
        let start = ymd(2026, 7, 1).unwrap();
        assert_eq!(pro_rate_entitlement(start, 2026, 30), 15);
    }

    /// The month of entry counts in full, so a December start still yields
    /// one twelfth => ceil(30 * 1 / 12) = 3.
    #[test]
    fn pro_rate_entitlement_december_start_rounds_up_to_minimum() {
        let start = ymd(2026, 12, 1).unwrap();
        assert_eq!(pro_rate_entitlement(start, 2026, 30), 3);
    }

    // ──────────────────────────────────────────────────────────────────────
    // leave_entitlement_anchor
    // ──────────────────────────────────────────────────────────────────────

    /// Build a minimal auth user with the given `start_date`/`hire_date`
    /// combination — the only two fields these tests vary.
    fn user_with_dates(start_date: Date, hire_date: Option<Date>) -> crate::middleware::auth::User {
        crate::middleware::auth::User {
            id: 1,
            email: "user@example.com".to_string(),
            password_hash: "hash".to_string(),
            first_name: "Alice".to_string(),
            last_name: "Smith".to_string(),
            role: "employee".to_string(),
            weekly_hours: 40.0,
            workdays_per_week: 5,
            start_date,
            hire_date,
            active: true,
            must_change_password: false,
            created_at: Timestamp::now(),
            allow_reopen_without_approval: false,
            allow_submission_without_approval: false,
            dark_mode: false,
            tracks_time: true,
            archived_at: None,
            receives_error_notifications: false,
        }
    }

    /// When `hire_date` is unset, the anchor falls back to `start_date` —
    /// preserving pre-existing proration behavior for the normal case where
    /// employment and Zerf usage begin on the same day.
    #[test]
    fn leave_entitlement_anchor_falls_back_to_start_date_when_hire_date_unset() {
        let start_date = ymd(2026, 7, 1).unwrap();
        let user = user_with_dates(start_date, None);
        assert_eq!(leave_entitlement_anchor(&user), start_date);
    }

    /// When `hire_date` is set, it takes precedence over `start_date` — this is
    /// the mid-tenure-onboarding case: the employee's Zerf `start_date` is this
    /// year, but their real employment began earlier, so the full (non-prorated)
    /// entitlement should apply.
    #[test]
    fn leave_entitlement_anchor_prefers_hire_date_when_set() {
        let start_date = ymd(2026, 7, 1).unwrap();
        let hire_date = ymd(2020, 1, 1).unwrap();
        let user = user_with_dates(start_date, Some(hire_date));
        assert_eq!(leave_entitlement_anchor(&user), hire_date);
        // And the resulting entitlement is the full amount, not pro-rated:
        assert_eq!(
            pro_rate_entitlement(leave_entitlement_anchor(&user), 2026, 30),
            30
        );
    }

    // ──────────────────────────────────────────────────────────────────────
    // parse_expiry_date
    // ──────────────────────────────────────────────────────────────────────

    /// A standard "03-31" setting must parse to March 31.
    #[test]
    fn parse_expiry_date_standard_setting() {
        let result = parse_expiry_date("03-31", 2026).unwrap();
        assert_eq!(result, ymd(2026, 3, 31).unwrap());
    }

    /// "02-30" must be clamped to Feb 28 (or 29 in a leap year) because
    /// February never has 30 days.
    #[test]
    fn parse_expiry_date_clamps_to_month_end() {
        let normal = parse_expiry_date("02-30", 2026).unwrap();
        assert_eq!(normal, ymd(2026, 2, 28).unwrap());

        let leap = parse_expiry_date("02-30", 2024).unwrap();
        assert_eq!(leap, ymd(2024, 2, 29).unwrap());
    }

    /// "12-31" must parse correctly (December 31).
    #[test]
    fn parse_expiry_date_december() {
        let result = parse_expiry_date("12-31", 2026).unwrap();
        assert_eq!(result, ymd(2026, 12, 31).unwrap());
    }

    /// Invalid formats must return None.
    #[test]
    fn parse_expiry_date_returns_none_for_invalid_input() {
        assert!(parse_expiry_date("", 2026).is_none());
        assert!(parse_expiry_date("13-01", 2026).is_none()); // month 13 invalid
        assert!(parse_expiry_date("03/31", 2026).is_none()); // wrong separator
        assert!(parse_expiry_date("abc-def", 2026).is_none());
    }

    // ──────────────────────────────────────────────────────────────────────
    // entitlement_days_used / spendable_carryover_days
    // ──────────────────────────────────────────────────────────────────────

    /// Carryover pays for the days up to the expiry; only the rest of them and
    /// every later day come out of the entitlement.
    #[test]
    fn entitlement_days_used_spends_carryover_only_before_the_expiry() {
        assert_eq!(entitlement_days_used(5, 3.0, 4.0), 4.0);
        assert_eq!(entitlement_days_used(5, 8.0, 4.0), 7.0);
        assert_eq!(entitlement_days_used(0, 8.0, 4.0), 12.0);
    }

    /// Carryover not yet booked stays spendable while enough working days are
    /// left before it expires.
    #[test]
    fn spendable_carryover_is_what_the_bookings_left_over() {
        assert_eq!(spendable_carryover_days(5, 60.0, 0.0), 5.0);
        assert_eq!(spendable_carryover_days(5, 60.0, 2.0), 3.0);
        assert_eq!(spendable_carryover_days(5, 60.0, 9.0), 0.0);
    }

    /// Carryover cannot buy more days than there are before it expires. An
    /// expiry on 1 January leaves none at all.
    #[test]
    fn spendable_carryover_is_limited_by_the_working_days_before_the_expiry() {
        assert_eq!(spendable_carryover_days(3, 0.0, 0.0), 0.0);
        assert_eq!(spendable_carryover_days(10, 4.0, 1.0), 3.0);
    }

    // ──────────────────────────────────────────────────────────────────────
    // exceeds_leave_account_budget
    // ──────────────────────────────────────────────────────────────────────

    /// Using more days than the budget must return true.
    #[test]
    fn exceeds_leave_account_budget_returns_true_when_over_budget() {
        assert!(exceeds_leave_account_budget(10.0, 9.0));
        // Just one epsilon over the limit.
        assert!(exceeds_leave_account_budget(
            10.0 + LEAVE_ACCOUNT_DAY_EPSILON * 2.0,
            10.0
        ));
    }

    /// Using exactly the budget or less must return false.
    #[test]
    fn exceeds_leave_account_budget_returns_false_within_budget() {
        assert!(!exceeds_leave_account_budget(10.0, 10.0));
        assert!(!exceeds_leave_account_budget(9.0, 10.0));
        // Sub-epsilon surplus must be treated as within budget (floating-point guard).
        assert!(!exceeds_leave_account_budget(
            10.0 + LEAVE_ACCOUNT_DAY_EPSILON / 2.0,
            10.0
        ));
    }
}
