use crate::audit;
use crate::error::{AppError, AppResult};
use crate::i18n;
use crate::middleware::auth::User;
use crate::AppState;
use jiff::civil::Date;
use jiff::Timestamp;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// DTO
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone)]
pub struct TimeEntry {
    pub id: i64,
    pub user_id: i64,
    pub entry_date: Date,
    pub start_time: String,
    pub end_time: String,
    pub category_id: i64,
    pub counts_as_work: Option<bool>,
    /// Name and colour of the entry's own category. The owner's category list
    /// holds only what they may book on today, so a category that was
    /// deactivated or withdrawn since cannot be looked up there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_color: Option<String>,
    pub comment: Option<String>,
    pub status: String,
    pub submitted_at: Option<Timestamp>,
    pub reviewed_by: Option<i64>,
    pub reviewed_at: Option<Timestamp>,
    pub rejection_reason: Option<String>,
    pub rejection_resolved_at: Option<Timestamp>,
    pub rejection_resolved_by: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A team time entry includes the owner's display name for list views.
#[derive(Serialize)]
pub struct TeamTimeEntry {
    #[serde(flatten)]
    pub time_entry: TimeEntry,
    pub user_name: String,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Load the UI language for notification text; falls back to English on error.
/// Delegates to the canonical implementation in `services::notifications`.
pub async fn notification_language(pool: &crate::db::DatabasePool) -> i18n::Language {
    crate::services::notifications::load_language(pool).await
}

/// Map a repository-level entry to the service-level DTO.
pub fn repo_entry_to_service(e: crate::repository::TimeEntry) -> TimeEntry {
    TimeEntry {
        id: e.id,
        user_id: e.user_id,
        entry_date: e.entry_date,
        start_time: e.start_time,
        end_time: e.end_time,
        category_id: e.category_id,
        // The category's own fields are filled by attach_category_details.
        counts_as_work: None,
        category_name: None,
        category_color: None,
        comment: e.comment,
        status: e.status,
        submitted_at: e.submitted_at,
        reviewed_by: e.reviewed_by,
        reviewed_at: e.reviewed_at,
        rejection_reason: e.rejection_reason,
        rejection_resolved_at: e.rejection_resolved_at,
        rejection_resolved_by: e.rejection_resolved_by,
        created_at: e.created_at,
        updated_at: e.updated_at,
    }
}

/// Compute the ISO week start (Monday) for a given date.
/// Delegates to the canonical implementation in `time_calc`.
pub fn week_start(date: Date) -> Date {
    crate::time_calc::week_monday(date)
}

const LEGACY_TIMESHEET_SUBMISSION_REFERENCE_TYPE: &str = "timesheet_submission";

pub fn timesheet_submission_reference_type(week_monday: Date) -> String {
    format!(
        "{}:{}",
        LEGACY_TIMESHEET_SUBMISSION_REFERENCE_TYPE,
        week_monday.strftime("%Y-%m-%d")
    )
}

pub async fn clear_submission_pending_for_weeks(
    app_state: &AppState,
    user_id: i64,
    week_mondays: &[Date],
) {
    if week_mondays.is_empty() {
        return;
    }

    let mut unique_weeks: Vec<Date> = week_mondays.to_vec();
    unique_weeks.sort();
    unique_weeks.dedup();
    for week_monday in unique_weeks {
        match app_state
            .db
            .time_entries
            .has_submitted_entries_in_week(user_id, week_monday)
            .await
        {
            Ok(false) => {
                let reference_type = timesheet_submission_reference_type(week_monday);
                crate::services::notifications::clear_pending_for_reference(
                    app_state,
                    &reference_type,
                    user_id,
                )
                .await;
            }
            Ok(true) => {}
            Err(e) => {
                tracing::error!(
                    target: "zerf::time_entries",
                    "has_submitted_entries_in_week({}, {}) failed: {e}",
                    user_id,
                    week_monday
                );
            }
        }
    }

    match app_state
        .db
        .time_entries
        .has_any_submitted_entries(user_id)
        .await
    {
        Ok(false) => {
            crate::services::notifications::clear_pending_for_reference(
                app_state,
                LEGACY_TIMESHEET_SUBMISSION_REFERENCE_TYPE,
                user_id,
            )
            .await;
        }
        Ok(true) => {}
        Err(e) => {
            tracing::error!(
                target: "zerf::time_entries",
                "has_any_submitted_entries({}) failed: {e}",
                user_id
            );
        }
    }
}

/// Enrich entries with the `counts_as_work` flag, name and colour of their
/// category. Fetches each distinct category only once to minimise DB
/// round-trips. Missing categories (deleted or race) count as not work so we
/// never inflate credited hours.
pub async fn attach_category_details(
    app_state: &AppState,
    entries: &mut [TimeEntry],
) -> AppResult<()> {
    let category_ids: HashSet<i64> = entries.iter().map(|e| e.category_id).collect();
    let mut categories = HashMap::new();
    for category_id in category_ids {
        if let Some(category) = app_state.db.categories.find_by_id(category_id).await? {
            categories.insert(category_id, category);
        }
    }
    for entry in entries {
        let category = categories.get(&entry.category_id);
        entry.counts_as_work = Some(category.is_some_and(|c| c.counts_as_work));
        entry.category_name = category.map(|c| c.name.clone());
        entry.category_color = category.map(|c| c.color.clone());
    }
    Ok(())
}

/// Send week-level status-change notifications consolidated per user.
///
/// Groups the affected entries by owner, computes distinct ISO weeks per owner,
/// and sends one notification per user (not per entry). When `reason` is
/// `Some`, it is included as a template parameter for rejection messages.
/// `requester_id` is the approver who decided: replies to the email go to them.
pub async fn notify_week_status_change(
    app_state: &AppState,
    requester_id: i64,
    entries: &[crate::repository::TimeEntry],
    event: &str,
    reason: Option<&str>,
) {
    let language = notification_language(&app_state.pool).await;

    // Group entries by owner and collect distinct week-starts per owner.
    let mut weeks_by_user: HashMap<i64, HashSet<Date>> = HashMap::new();
    for entry in entries {
        weeks_by_user
            .entry(entry.user_id)
            .or_default()
            .insert(week_start(entry.entry_date));
    }

    // Send one consolidated notification per affected user.
    for (user_id, weeks) in weeks_by_user {
        let mut sorted_weeks: Vec<Date> = weeks.into_iter().collect();
        sorted_weeks.sort();
        let week_list = sorted_weeks
            .iter()
            .map(|ws| i18n::format_week_label(&language, *ws))
            .collect::<Vec<_>>()
            .join("\n");
        let week_count = i18n::week_count(&language, sorted_weeks.len() as i64);
        let mut params: Vec<(&'static str, String)> =
            vec![("week_list", week_list), ("week_count", week_count)];
        if let Some(r) = reason {
            params.push(("reason", r.to_string()));
        }

        let text = i18n::notification_event_text(&language, event, &params);
        let email_body = i18n::notification_email_body(&language, event, &params);
        let channels = if user_id != requester_id {
            crate::services::notifications::Channels::InAppAndEmail
        } else {
            crate::services::notifications::Channels::InAppOnly
        };
        crate::services::notifications::deliver(
            app_state,
            &crate::services::notifications::Outgoing::new(
                user_id,
                &language,
                event,
                &text.title,
                &text.body,
            )
            .email_body(&email_body)
            .channels(channels)
            .reply_to_user(requester_id)
            .reference("time_entries", None),
        )
        .await;
    }
}

/// Logical table name used for week-level time entry audit rows.
///
/// Submitting, approving and rejecting are week operations: the employee sends
/// a whole week and the approver decides a whole week with a single click.
/// Recording one audit row per day entry described the database write, not the
/// action a person took, and buried every other event in the log. These
/// transitions therefore get their own logical table whose *record* is the
/// affected employee; the week itself is carried in `week_start_date` inside
/// the payload. Per-entry rows (`time_entries`) still cover create/update/
/// delete, where each row really is an individual action.
pub const TIME_ENTRY_WEEK_AUDIT_TABLE: &str = "time_entry_weeks";

/// Write one audit row per affected (employee, ISO week) for a week-level
/// status transition.
///
/// The payload embeds a full snapshot of every entry in the week (date, time
/// range, category, comment) so the detail popup can show "all days, all
/// entries" without depending on the live `time_entries` rows, which may since
/// have been edited, reopened, or deleted. Best-effort, like every other audit
/// write: called after the transaction has committed and never fails the
/// request.
pub async fn log_week_status_audit(
    pool: &crate::db::DatabasePool,
    actor_id: i64,
    action: &str,
    from_status: &str,
    to_status: &str,
    entries: &[crate::repository::TimeEntry],
    reason: Option<&str>,
) {
    // Resolve category names once for the whole batch. Embedding the name
    // (rather than just category_id) keeps the snapshot readable even after
    // the category is later renamed or deactivated.
    let category_db = crate::repository::CategoryDb::new(pool.clone());
    let mut category_names: HashMap<i64, String> = HashMap::new();
    for category_id in entries
        .iter()
        .map(|e| e.category_id)
        .collect::<HashSet<_>>()
    {
        if let Ok(Some(category)) = category_db.find_by_id(category_id).await {
            category_names.insert(category_id, category.name);
        }
    }

    let mut entries_by_week: HashMap<(i64, Date), Vec<&crate::repository::TimeEntry>> =
        HashMap::new();
    for entry in entries {
        entries_by_week
            .entry((entry.user_id, week_start(entry.entry_date)))
            .or_default()
            .push(entry);
    }

    // Stable order (employee, then week) so a multi-week batch always produces
    // the same sequence of audit rows.
    let mut weeks: Vec<_> = entries_by_week.into_iter().collect();
    weeks.sort_by_key(|(key, _)| *key);

    for ((user_id, week_monday), mut week_entries) in weeks {
        week_entries.sort_by_key(|e| (e.entry_date, e.id));
        let entry_details: Vec<serde_json::Value> = week_entries
            .iter()
            .map(|e| {
                serde_json::json!({
                    "id": e.id,
                    "entry_date": e.entry_date,
                    "start_time": e.start_time,
                    "end_time": e.end_time,
                    "category_id": e.category_id,
                    "category_name": category_names.get(&e.category_id),
                    "comment": e.comment,
                })
            })
            .collect();

        let mut after = serde_json::json!({
            "status": to_status,
            "user_id": user_id,
            "week_start_date": week_monday,
            "entry_count": entry_details.len(),
            "entries": entry_details,
        });
        if let Some(reason) = reason {
            after["reason"] = serde_json::Value::String(reason.to_string());
        }
        audit::log(
            pool,
            actor_id,
            action,
            TIME_ENTRY_WEEK_AUDIT_TABLE,
            // The record identified by a week row is the employee whose week
            // changed; `?table_name=time_entry_weeks&record_id=<user id>`
            // therefore yields that employee's full week-level history.
            user_id,
            Some(serde_json::json!({"status": from_status})),
            Some(after),
        )
        .await;
    }
}

/// Return `Forbidden` when the requesting user has time tracking disabled.
/// Delegates to the canonical implementation in `services::users`.
pub fn require_tracks_time(user: &User) -> AppResult<()> {
    crate::services::users::require_tracks_time(user)
}

/// What the work-in-a-row guard enforces when an entry is created or changed —
/// `None` when the guard is off.
///
/// The longest stretch is the first break tier's threshold: the point from
/// which the day owes a break at all, six hours under ArbZG §4. The shortest
/// pause that ends a stretch is its own setting, 15 minutes unless an admin
/// chose otherwise. The guard only exists next to the automatic break
/// deduction, so it is off whenever that is.
async fn work_stretch_limit(
    pool: &crate::db::DatabasePool,
) -> AppResult<Option<crate::time_calc::WorkStretchLimit>> {
    let guard_enabled = crate::services::settings::load_setting(
        pool,
        crate::services::settings::AUTO_BREAK_FORBID_LONG_STRETCH_KEY,
        "false",
    )
    .await?
        == "true";
    if !guard_enabled {
        return Ok(None);
    }
    let break_rules = crate::services::reports::load_auto_break_config(pool).await?;
    let Some(max_minutes) = break_rules.and_then(|rules| {
        rules
            .first()
            .map(|(threshold_minutes, _)| *threshold_minutes)
    }) else {
        return Ok(None);
    };
    Ok(Some(crate::time_calc::WorkStretchLimit {
        max_minutes,
        min_rest_minutes: crate::services::settings::load_min_rest_break_minutes(pool).await?,
    }))
}

pub async fn create(
    app_state: &AppState,
    requester: &User,
    entry_date: Date,
    start_time: String,
    end_time: String,
    category_id: i64,
    comment: Option<String>,
) -> AppResult<TimeEntry> {
    require_tracks_time(requester)?;
    if !app_state
        .db
        .categories
        .is_enabled_for_user(category_id, requester.id)
        .await?
    {
        return Err(AppError::BadRequest(
            "Category not available for you.".into(),
        ));
    }
    let entry_data = crate::repository::NewEntryData {
        entry_date,
        start_time,
        end_time,
        category_id,
        comment,
    };
    let created = match work_stretch_limit(&app_state.pool).await? {
        Some(limit) => {
            app_state
                .db
                .time_entries
                .create_within_work_stretch(requester.id, &entry_data, limit)
                .await?
        }
        None => {
            app_state
                .db
                .time_entries
                .create(requester.id, &entry_data)
                .await?
        }
    };
    let created_entry = repo_entry_to_service(created);
    audit::log(
        &app_state.pool,
        requester.id,
        "created",
        "time_entries",
        created_entry.id,
        None,
        serde_json::to_value(&created_entry).ok(),
    )
    .await;
    Ok(created_entry)
}

pub struct TimeEntryInput {
    pub entry_date: Date,
    pub start_time: String,
    pub end_time: String,
    pub category_id: i64,
    pub comment: Option<String>,
}

pub async fn update(
    app_state: &AppState,
    requester: &User,
    entry_id: i64,
    input: TimeEntryInput,
) -> AppResult<TimeEntry> {
    let stored_entry = app_state.db.time_entries.find_by_id(entry_id).await?;
    let owner_id = stored_entry.user_id;
    // Always validate against the entry owner, not just the requester.
    // For self-edits this is the requester, for admin corrections it is the target user.
    let owner = app_state
        .db
        .users
        .find_by_id(owner_id)
        .await?
        .ok_or(AppError::NotFound)?;
    if !owner.tracks_time {
        return Err(AppError::Forbidden);
    }
    // An entry may keep the category it was booked on, also when the owner may
    // no longer book new time on it. Only a change of category is a new choice.
    if input.category_id != stored_entry.category_id
        && !app_state
            .db
            .categories
            .is_enabled_for_user(input.category_id, owner_id)
            .await?
    {
        return Err(AppError::BadRequest(
            "Category not available for you.".into(),
        ));
    }
    // For self-edits additionally enforce the requester's own tracking guard
    // (mirrors create path); admin path already covered by owner check above.
    if owner_id == requester.id {
        require_tracks_time(requester)?;
    }
    let entry_data = crate::repository::NewEntryData {
        entry_date: input.entry_date,
        start_time: input.start_time,
        end_time: input.end_time,
        category_id: input.category_id,
        comment: input.comment,
    };
    let (prev, updated) = match work_stretch_limit(&app_state.pool).await? {
        Some(limit) => {
            app_state
                .db
                .time_entries
                .update_within_work_stretch(
                    entry_id,
                    requester.id,
                    requester.is_admin(),
                    &entry_data,
                    limit,
                )
                .await?
        }
        None => {
            app_state
                .db
                .time_entries
                .update(entry_id, requester.id, requester.is_admin(), &entry_data)
                .await?
        }
    };
    let previous_entry = repo_entry_to_service(prev);
    let updated_entry = repo_entry_to_service(updated);
    audit::log(
        &app_state.pool,
        requester.id,
        "updated",
        "time_entries",
        entry_id,
        serde_json::to_value(&previous_entry).ok(),
        serde_json::to_value(&updated_entry).ok(),
    )
    .await;
    // Requeue when the entry was already report-relevant (non-draft) or when
    // its date changed – a draft moving months can affect the pre-start-content
    // gate which counts draft entries as blocking.
    if previous_entry.status != "draft" || previous_entry.entry_date != updated_entry.entry_date {
        crate::services::reports::requeue_export_for_dates(
            &app_state.pool,
            &[
                (previous_entry.user_id, previous_entry.entry_date),
                (updated_entry.user_id, updated_entry.entry_date),
            ],
        )
        .await;
    }
    Ok(updated_entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time_calc::ymd;
    use jiff::Timestamp;

    fn sample_repo_entry(id: i64, status: &str) -> crate::repository::TimeEntry {
        let now = Timestamp::now();
        crate::repository::TimeEntry {
            id,
            user_id: 3,
            entry_date: ymd(2026, 5, 18).unwrap(),
            start_time: "09:00".to_string(),
            end_time: "17:00".to_string(),
            category_id: 2,
            comment: Some("deep work".to_string()),
            status: status.to_string(),
            submitted_at: Some(now),
            reviewed_by: None,
            reviewed_at: None,
            rejection_reason: None,
            rejection_resolved_at: None,
            rejection_resolved_by: None,
            created_at: now,
            updated_at: now,
        }
    }

    /// Every field from the repository row must reach the service DTO unchanged;
    /// `counts_as_work` is left as `None` because it is filled later by
    /// `attach_category_details` (separate DB call per distinct category).
    #[test]
    fn repo_entry_to_service_maps_all_fields() {
        let repo = sample_repo_entry(7, "submitted");
        let svc = repo_entry_to_service(repo);
        assert_eq!(svc.id, 7);
        assert_eq!(svc.user_id, 3);
        assert_eq!(svc.entry_date, ymd(2026, 5, 18).unwrap());
        assert_eq!(svc.start_time, "09:00");
        assert_eq!(svc.end_time, "17:00");
        assert_eq!(svc.category_id, 2);
        assert_eq!(svc.comment.as_deref(), Some("deep work"));
        assert_eq!(svc.status, "submitted");
        assert!(svc.rejection_resolved_at.is_none());
        assert!(svc.rejection_resolved_by.is_none());
        assert!(
            svc.counts_as_work.is_none(),
            "counts_as_work is filled later by attach_category_details"
        );
    }

    /// A rejected entry carries a reviewer id and a free-text reason; both
    /// must survive the repo → service mapping without mutation.
    #[test]
    fn repo_entry_to_service_preserves_rejection_reason() {
        let mut repo = sample_repo_entry(12, "rejected");
        repo.rejection_reason = Some("incorrect category".to_string());
        repo.reviewed_by = Some(1);
        let svc = repo_entry_to_service(repo);
        assert_eq!(svc.status, "rejected");
        assert_eq!(svc.rejection_reason.as_deref(), Some("incorrect category"));
        assert_eq!(svc.reviewed_by, Some(1));
    }

    #[test]
    fn timesheet_submission_reference_type_is_week_scoped() {
        let week_monday = ymd(2026, 5, 18).unwrap();
        assert_eq!(
            timesheet_submission_reference_type(week_monday),
            "timesheet_submission:2026-05-18"
        );
    }

    /// `require_tracks_time` is a thin delegation guard; verify that
    /// `tracks_time = true` passes and `tracks_time = false` returns Forbidden.
    #[test]
    fn require_tracks_time_delegates_to_users_service() {
        use crate::middleware::auth::User;
        use jiff::Timestamp;
        let tracking_user = User {
            id: 1,
            email: "a@b.com".to_string(),
            password_hash: "h".to_string(),
            first_name: "A".to_string(),
            last_name: "B".to_string(),
            role: "employee".to_string(),
            weekly_hours: 40.0,
            workdays_per_week: 5,
            start_date: ymd(2026, 1, 1).unwrap(),
            hire_date: None,
            active: true,
            must_change_password: false,
            created_at: Timestamp::now(),
            allow_reopen_without_approval: false,
            allow_submission_without_approval: false,
            dark_mode: false,
            tracks_time: true,
            archived_at: None,
            receives_error_notifications: false,
        };
        assert!(require_tracks_time(&tracking_user).is_ok());
        let mut non_tracking = tracking_user.clone();
        non_tracking.tracks_time = false;
        assert!(require_tracks_time(&non_tracking).is_err());
    }
}
