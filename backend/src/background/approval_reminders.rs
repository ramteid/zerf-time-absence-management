//! Background task: every Monday at 07:00 local time, notify approvers who have
//! any pending approval requests (submitted weeks, absences, reopen requests).

use crate::services::settings::{
    app_today, load_setting, APPROVAL_REMINDERS_ENABLED_KEY, DEFAULT_TIMEZONE, TIMEZONE_KEY,
};
use crate::time_calc::timezone_or_berlin;
use crate::time_calc::CalendarNumbers;
use jiff::{Timestamp, ZonedDateTime};
use std::time::Duration as StdDuration;

/// Returns the duration to wait until the next Monday at 07:00 in the
/// configured application timezone.
/// If today is Monday and it is not yet 07:00, targets today.
pub fn duration_until_next_monday_7am(now: &ZonedDateTime) -> StdDuration {
    super::schedule::next_monday_at(now, 7)
        .and_then(|target| StdDuration::try_from(target.duration_since(now)).ok())
        .filter(|wait| !wait.is_zero())
        .unwrap_or(StdDuration::from_secs(60))
}

pub fn scheduler_sleep_duration(deadline_wait: StdDuration) -> StdDuration {
    super::schedule::scheduler_sleep_duration(deadline_wait)
}

fn approval_reminder_is_due_now(now: &ZonedDateTime) -> bool {
    now.weekday().to_monday_zero_offset() == 0 && now.hour() >= 7
}

/// Run one check pass: notify every approver who has pending items.
pub async fn run_check(state: &crate::AppState) {
    let pool = &state.pool;

    let reminders_enabled = load_setting(pool, APPROVAL_REMINDERS_ENABLED_KEY, "true")
        .await
        .unwrap_or_else(|_| "true".to_string());
    if reminders_enabled == "false" {
        tracing::debug!(target:"zerf::approval_reminders", "Reminders are disabled, skipping check");
        return;
    }

    let language = match crate::i18n::load_ui_language(pool).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(target:"zerf::approval_reminders", "load language failed: {e}");
            crate::i18n::Language::default()
        }
    };

    let today_local = app_today(pool).await;

    let items = match state.db.users.pending_items_for_reminders().await {
        Ok(items) => items,
        Err(e) => {
            tracing::error!(target:"zerf::approval_reminders", "pending items query failed: {e}");
            return;
        }
    };
    if items.is_empty() {
        tracing::debug!(target:"zerf::approval_reminders", "No pending approvals found, skipping");
        return;
    }

    // The rows come ordered by approver, so each approver's items are one run.
    for approver_items in items.chunk_by(|a, b| a.approver_id == b.approver_id) {
        let approver_id = approver_items[0].approver_id;
        let params = [("items", pending_items_text(&language, approver_items))];
        let text = crate::i18n::notification_event_text(&language, "approval_reminder", &params);
        let email_body =
            crate::i18n::notification_email_body(&language, "approval_reminder", &params);

        // Idempotent per approver per local day. The uniqueness index is
        // (user_id, kind, dedupe_key), so the recipient is already part of the
        // key — and the item list must stay out of it, or every approval during
        // the day would mint a new key and re-send the reminder.
        let dedupe_key = format!("approval_reminder:{}", today_local);
        crate::services::notifications::deliver(
            state,
            &crate::services::notifications::Outgoing::new(
                approver_id,
                &language,
                "approval_reminder",
                &text.title,
                &text.body,
            )
            .email_body(&email_body)
            .dedupe_key(&dedupe_key),
        )
        .await;
    }
}

/// The open items of one approver, grouped by person: the name on its own
/// line, then one line per item saying what it is and when. Comments stay out.
fn pending_items_text(
    language: &crate::i18n::Language,
    items: &[crate::repository::users::PendingApprovalItemRow],
) -> String {
    use crate::i18n::{absence_kind_label, format_date, format_week_label, translate};
    let mut blocks = Vec::new();
    for person in items.chunk_by(|a, b| a.user_id == b.user_id) {
        let mut lines = vec![format!("{} {}", person[0].first_name, person[0].last_name)];
        for item in person {
            let period = if item.start_date == item.end_date {
                format_date(language, item.start_date)
            } else {
                translate(
                    language,
                    "approval_item_period",
                    &[
                        ("start_date", format_date(language, item.start_date)),
                        ("end_date", format_date(language, item.end_date)),
                    ],
                )
            };
            let kind = || {
                absence_kind_label(
                    language,
                    item.kind_slug.as_deref().unwrap_or_default(),
                    item.kind_name.as_deref().unwrap_or_default(),
                )
            };
            let week = || format_week_label(language, item.start_date);
            let line = match item.item.as_str() {
                "week" => translate(language, "approval_item_week", &[("week", week())]),
                "reopen" => translate(language, "approval_item_reopen", &[("week", week())]),
                "cancellation" => translate(
                    language,
                    "approval_item_cancellation",
                    &[("kind", kind()), ("period", period)],
                ),
                _ => translate(
                    language,
                    "approval_item_absence",
                    &[("kind", kind()), ("period", period)],
                ),
            };
            lines.push(format!("- {line}"));
        }
        blocks.push(lines.join("\n"));
    }
    blocks.join("\n\n")
}

/// Days between the month-boundary reminders: the 1st, the 4th, the 7th and so
/// on — the same rhythm the submission side uses.
const REMINDER_INTERVAL_DAYS: i8 = 3;

/// True on every third day from the 1st, from 08:00 local time.
///
/// It repeats for the same reason the submission side does: an undecided day
/// of the finished month holds the payroll report back, and a reminder that
/// fires once would leave the report blocked by something nobody is being
/// asked about any more.
fn month_end_reminder_is_due_now(now: &ZonedDateTime) -> bool {
    now.hour() >= 8 && (now.date().day() - 1) % REMINDER_INTERVAL_DAYS == 0
}

/// Ask approvers for the finished month specifically.
///
/// The weekly reminder above is not enough for a month boundary: it fires on
/// Mondays, and the days that decide whether the monthly exports can go out are
/// handed in on the 1st — which can be a Tuesday, leaving the decision sitting
/// until after the payroll report was due. This pass names the month, and
/// repeats every third day for as long as something in it is still undecided.
pub async fn run_month_end_check(state: &crate::AppState) {
    let pool = &state.pool;

    let reminders_enabled = load_setting(pool, APPROVAL_REMINDERS_ENABLED_KEY, "true")
        .await
        .unwrap_or_else(|_| "true".to_string());
    if reminders_enabled == "false" {
        return;
    }

    let language = crate::i18n::load_ui_language(pool)
        .await
        .unwrap_or_default();
    let today = app_today(pool).await;
    let period = crate::background::schedule::previous_period(today);
    let Ok((from, to)) = crate::background::schedule::period_bounds(&period) else {
        return;
    };
    let month_label = crate::i18n::format_month(&language, from.year_number(), from.month_number());

    let waiting_user_ids = match state
        .db
        .reports
        .user_ids_with_submitted_time_entries_in_range(from, to)
        .await
    {
        Ok(ids) => ids,
        Err(e) => {
            tracing::error!(target:"zerf::approval_reminders", "month-end query failed: {e}");
            return;
        }
    };

    // An undecided absence request holds the payroll report back exactly like
    // an undecided week does, and the same person can settle both, so this pass
    // asks about both together.
    let mut waiting: std::collections::HashSet<i64> = waiting_user_ids.into_iter().collect();
    match state
        .db
        .reports
        .user_ids_with_requested_absences_in_range(from, to)
        .await
    {
        Ok(ids) => waiting.extend(ids),
        Err(e) => {
            tracing::error!(target:"zerf::approval_reminders", "month-end absence query failed: {e}");
            return;
        }
    }

    // One reminder per approver, carrying how many of their people are waiting.
    let mut waiting_per_approver: std::collections::HashMap<i64, usize> =
        std::collections::HashMap::new();
    for user_id in waiting {
        for approver_id in crate::services::auth::user_approver_ids(pool, user_id).await {
            *waiting_per_approver.entry(approver_id).or_default() += 1;
        }
    }

    for (approver_id, waiting) in waiting_per_approver {
        let count = waiting.to_string();
        let params = [("month", month_label.clone()), ("count", count)];
        let text =
            crate::i18n::notification_event_text(&language, "month_end_approval_reminder", &params);
        let email_body =
            crate::i18n::notification_email_body(&language, "month_end_approval_reminder", &params);
        // Per day per approver: the pass repeats every third day while
        // decisions are outstanding, and the count must stay out of the key, or
        // approving one person would re-send the reminder for the rest.
        let dedupe_key = format!("month_end_approval_reminder:{today}");
        crate::services::notifications::deliver(
            state,
            &crate::services::notifications::Outgoing::new(
                approver_id,
                &language,
                "month_end_approval_reminder",
                &text.title,
                &text.body,
            )
            .email_body(&email_body)
            .dedupe_key(&dedupe_key),
        )
        .await;
    }
}

/// Background loop: sleep until the next Monday at 07:00 local time, then run check.
/// Fixed due-first so restart after 07:00 on Monday still fires.
pub async fn run_loop(state: crate::AppState) {
    loop {
        let timezone = load_setting(&state.pool, TIMEZONE_KEY, DEFAULT_TIMEZONE)
            .await
            .unwrap_or_else(|_| DEFAULT_TIMEZONE.to_string());
        let tz = timezone_or_berlin(&timezone);
        let now_local = Timestamp::now().to_zoned_datetime(tz.clone());
        if approval_reminder_is_due_now(&now_local) {
            tracing::info!(target:"zerf::approval_reminders", "Running approval reminder check");
            run_check(&state).await;
        }
        // The month-end pass rides the same minute-based wake-up (the sleep below is
        // capped at one minute), so it fires on its own day regardless of which
        // weekday that is. Repeats within the day are collapsed by the
        // per-period dedupe key.
        if month_end_reminder_is_due_now(&now_local) {
            tracing::info!(target:"zerf::approval_reminders", "Running month-end approval reminder check");
            run_month_end_check(&state).await;
        }
        let wait = duration_until_next_monday_7am(&Timestamp::now().to_zoned_datetime(tz));
        let sleep_for = scheduler_sleep_duration(wait);
        tracing::info!(
            target:"zerf::approval_reminders",
            "Next approval reminder check scheduled in {:?}",
            wait
        );
        tokio::time::sleep(sleep_for).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time_calc::berlin_at;

    #[test]
    fn reminder_lists_items_grouped_by_person_without_comments() {
        use crate::repository::users::PendingApprovalItemRow;
        let row =
            |user_id: i64, first: &str, item: &str, start: (i16, i8, i8), end: (i16, i8, i8)| {
                PendingApprovalItemRow {
                    approver_id: 1,
                    user_id,
                    first_name: first.into(),
                    last_name: "Muster".into(),
                    item: item.into(),
                    kind_slug: Some("vacation".into()),
                    kind_name: Some("Vacation".into()),
                    start_date: jiff::civil::date(start.0, start.1, start.2),
                    end_date: jiff::civil::date(end.0, end.1, end.2),
                }
            };
        let items = [
            row(2, "Anna", "week", (2030, 1, 7), (2030, 1, 13)),
            row(2, "Anna", "absence", (2030, 1, 14), (2030, 1, 14)),
            row(3, "Ben", "cancellation", (2030, 2, 4), (2030, 2, 8)),
        ];
        let text = pending_items_text(&crate::i18n::Language::from_setting("de"), &items);
        assert_eq!(
            text,
            "Anna Muster\n- Eingereichte Woche: KW 2 (07.01.2030 bis 13.01.2030)\n- Urlaub: 14.01.2030\n\n\
             Ben Muster\n- Stornierungsanfrage, Urlaub: 04.02.2030 bis 08.02.2030"
        );
    }

    /// Approvers are asked on the same rhythm as the people who hand things in:
    /// every third day from the 1st, from 08:00, on whatever weekday that is.
    #[test]
    fn month_end_reminder_repeats_every_third_day() {
        for day in [1, 4, 7, 10] {
            assert!(
                month_end_reminder_is_due_now(&berlin_at(2026, 9, day, 8, 0, 0)),
                "expected a reminder on the {day}."
            );
        }
        for day in [2, 3, 5] {
            assert!(
                !month_end_reminder_is_due_now(&berlin_at(2026, 9, day, 8, 0, 0)),
                "expected no reminder on the {day}."
            );
        }
        assert!(!month_end_reminder_is_due_now(&berlin_at(
            2026, 9, 4, 7, 0, 0
        )));
    }

    #[test]
    fn monday_before_7am_targets_today() {
        // Monday 2026-05-04 06:00 → should target the same day at 07:00
        let now = berlin_at(2026, 5, 4, 6, 0, 0);
        let wait = duration_until_next_monday_7am(&now);
        let secs = wait.as_secs();
        assert!((3500..=3700).contains(&secs), "expected ~1h, got {secs}s");
    }

    #[test]
    fn scheduler_sleep_caps_long_approval_waits() {
        let now = berlin_at(2026, 5, 6, 12, 0, 0);
        let wait = duration_until_next_monday_7am(&now);
        assert_eq!(
            scheduler_sleep_duration(wait),
            StdDuration::from_secs(60),
            "long waits are capped so timezone settings are reloaded regularly"
        );
    }

    #[test]
    fn scheduler_sleep_keeps_imminent_approval_waits() {
        let now = berlin_at(2026, 5, 4, 6, 59, 30);
        let wait = duration_until_next_monday_7am(&now);
        assert_eq!(scheduler_sleep_duration(wait).as_secs(), 30);
    }

    #[test]
    fn approval_due_recheck_requires_monday_after_7am() {
        assert!(approval_reminder_is_due_now(&berlin_at(
            2026, 5, 4, 7, 0, 0
        )));
        assert!(!approval_reminder_is_due_now(&berlin_at(
            2026, 5, 4, 6, 59, 0
        )));
        assert!(!approval_reminder_is_due_now(&berlin_at(
            2026, 5, 5, 7, 0, 0
        )));
    }

    #[test]
    fn monday_after_7am_schedules_next_week() {
        // Monday 2026-05-04 08:00 → next Monday 2026-05-11 07:00 = ~6 days 23 h
        let now = berlin_at(2026, 5, 4, 8, 0, 0);
        let wait = duration_until_next_monday_7am(&now);
        let secs = wait.as_secs();
        assert!(secs > 6 * 86400, "should be >6 days, got {secs}s");
        assert!(secs < 7 * 86400, "should be <7 days, got {secs}s");
    }

    #[test]
    fn mid_week_schedules_next_monday() {
        // Wednesday 2026-05-06 12:00 → next Monday 2026-05-11 07:00 = ~4 days 19 h
        let now = berlin_at(2026, 5, 6, 12, 0, 0);
        let wait = duration_until_next_monday_7am(&now);
        let secs = wait.as_secs();
        assert!(secs > 4 * 86400, "should be >4 days, got {secs}s");
        assert!(secs < 5 * 86400, "should be <5 days, got {secs}s");
    }

    #[test]
    fn sunday_schedules_next_monday() {
        // Sunday 2026-05-10 20:00 → next Monday 2026-05-11 07:00 = ~11 h
        let now = berlin_at(2026, 5, 10, 20, 0, 0);
        let wait = duration_until_next_monday_7am(&now);
        let secs = wait.as_secs();
        assert!(secs > 10 * 3600, "should be >10h, got {secs}s");
        assert!(secs < 12 * 3600, "should be <12h, got {secs}s");
    }
}
