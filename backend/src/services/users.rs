use crate::audit;
use crate::error::{AppError, AppResult};
use crate::i18n;
use crate::middleware::auth::User;
use crate::repository::{
    AbsenceDb, ReopenRequestDb, SessionDb, TimeEntryDb, UserDb, MAX_ADJUSTMENT_MIN,
};
use crate::roles::{
    is_admin_role, is_assistant_role, is_team_lead_role, normalize_role, ROLE_ASSISTANT,
};
use crate::AppState;
use jiff::civil::Date;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// Values supplied for one category-specific leave account. The repository
/// validates category identity, duplicate ids, and day ranges while applying
/// these values inside the caller-owned transaction.
#[derive(Clone, Debug)]
pub struct LeaveAccountInput {
    pub category_id: i64,
    pub base_days: i64,
    pub current_year_days: i64,
    pub next_year_days: i64,
}

/// A leave-account category available to the requester when configuring a
/// user. The public API deliberately uses `default_base_days` to distinguish
/// this category default from a user's `base_days` value.
#[derive(Clone, Serialize)]
pub struct LeaveAccountDefinition {
    pub category_id: i64,
    pub category_name: String,
    pub color: String,
    pub default_base_days: i64,
    pub active: bool,
    pub carryover_expiry: String,
}

/// One user's category-specific leave-account values for the current and next
/// app-local calendar year.
#[derive(Clone, Serialize)]
pub struct UserLeaveAccountDetails {
    pub category_id: i64,
    pub category_name: String,
    pub color: String,
    pub active: bool,
    pub base_days: i64,
    pub current_year: i32,
    pub current_year_days: i64,
    pub next_year: i32,
    pub next_year_days: i64,
    pub carryover_expiry: String,
}

/// The account-specific portion of a user audit record. Category metadata is
/// deliberately omitted because `category_id` is the stable identity and the
/// metadata is already audited with the category itself.
#[derive(Serialize)]
struct UserLeaveAccountAuditDetails {
    category_id: i64,
    base_days: i64,
    current_year: i32,
    current_year_days: i64,
    next_year: i32,
    next_year_days: i64,
}

#[derive(Serialize)]
struct UserAuditSnapshot<'a> {
    user: &'a User,
    leave_accounts: Vec<UserLeaveAccountAuditDetails>,
}

fn leave_account_definition_from_repo(
    definition: crate::repository::LeaveAccountDefinition,
) -> LeaveAccountDefinition {
    LeaveAccountDefinition {
        category_id: definition.category_id,
        category_name: definition.category_name,
        color: definition.color,
        default_base_days: definition.default_days,
        active: definition.active,
        carryover_expiry: definition.carryover_expiry,
    }
}

pub struct NewUser {
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub role: String,
    pub weekly_hours: f64,
    pub workdays_per_week: Option<i16>,
    /// The weekdays the contract works, ISO 1 to 5. When given, these are the
    /// pattern; `workdays_per_week` is derived from how many there are.
    pub work_weekdays: Option<Vec<i16>>,
    pub leave_accounts: Option<Vec<LeaveAccountInput>>,
    pub start_date: Date,
    pub hire_date: Option<Date>,
    /// Carry-in flextime minutes, booked once as an `opening_balance`
    /// adjustment dated on `start_date`. `None`/`Some(0)` books nothing.
    pub flextime_opening_balance_min: Option<i64>,
    pub password: Option<String>,
    pub approver_ids: Vec<i64>,
    pub tracks_time: bool,
    /// Time categories enabled for this employee. `None` means "all existing
    /// categories" (the previous default); `Some(ids)` is used verbatim.
    pub category_ids: Option<Vec<i64>>,
    /// Absence categories enabled for this employee. Same `None` semantics
    /// as `category_ids`.
    pub absence_category_ids: Option<Vec<i64>>,
    /// Admin-only: opt in to technical error notifications. Coerced to FALSE
    /// for non-admin roles by the service.
    pub receives_error_notifications: bool,
}

pub struct CreateResponse {
    pub id: i64,
    pub user: User,
    pub temporary_password: String,
}

pub fn repo_user_to_auth_user(u: crate::repository::User) -> User {
    User {
        id: u.id,
        email: u.email,
        password_hash: u.password_hash,
        first_name: u.first_name,
        last_name: u.last_name,
        role: u.role,
        weekly_hours: u.weekly_hours,
        workdays_per_week: u.workdays_per_week,
        start_date: u.start_date,
        hire_date: u.hire_date,
        active: u.active,
        must_change_password: u.must_change_password,
        created_at: u.created_at,
        allow_reopen_without_approval: u.allow_reopen_without_approval,
        allow_submission_without_approval: u.allow_submission_without_approval,
        dark_mode: u.dark_mode,
        tracks_time: u.tracks_time,
        archived_at: u.archived_at,
        receives_error_notifications: u.receives_error_notifications,
    }
}

/// Return `Forbidden` when the requesting user has time tracking disabled.
/// This is the canonical implementation — service-level copies delegate here.
pub fn require_tracks_time(user: &User) -> AppResult<()> {
    if !user.tracks_time {
        return Err(AppError::Forbidden);
    }
    Ok(())
}

pub async fn assert_can_access_user(
    app_state: &AppState,
    requester: &User,
    target_id: i64,
) -> AppResult<()> {
    if requester.is_admin() || requester.id == target_id {
        return Ok(());
    }
    if !requester.is_lead() {
        return Err(AppError::Forbidden);
    }
    let is_report = app_state
        .db
        .users
        .is_direct_report(target_id, requester.id)
        .await?;
    if !is_report {
        return Err(AppError::Forbidden);
    }
    Ok(())
}

/// List leave-account definitions the requester may use in a user form.
/// Admins and team leads with delegated assistant management need every
/// category so they can configure a newly created person; other users only
/// receive categories for which their own account row exists.
pub async fn leave_account_definitions(
    app_state: &AppState,
    requester: &User,
) -> AppResult<Vec<LeaveAccountDefinition>> {
    let may_manage_all_accounts = requester.is_admin()
        || (requester.is_lead()
            && crate::services::settings::team_lead_assistant_management_enabled(&app_state.pool)
                .await?);
    if may_manage_all_accounts {
        return Ok(app_state
            .db
            .users
            .list_leave_account_definitions()
            .await?
            .into_iter()
            .map(leave_account_definition_from_repo)
            .collect());
    }

    Ok(app_state
        .db
        .users
        .leave_account_definitions_for_user(requester.id)
        .await?
        .into_iter()
        .map(leave_account_definition_from_repo)
        .collect())
}

/// Read the category-specific leave accounts for a target user. The existing
/// admin/self/direct-report authorization rule is shared with the normal user
/// detail endpoint.
pub async fn leave_accounts_for_user(
    app_state: &AppState,
    requester: &User,
    target_id: i64,
) -> AppResult<Vec<UserLeaveAccountDetails>> {
    assert_can_access_user(app_state, requester, target_id).await?;
    app_state
        .db
        .users
        .find_by_id(target_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let current_year = crate::services::settings::app_current_year(&app_state.pool).await;
    Ok(app_state
        .db
        .users
        .user_leave_accounts_for_years(target_id, current_year, current_year + 1)
        .await?
        .into_iter()
        .map(|account| UserLeaveAccountDetails {
            category_id: account.category_id,
            category_name: account.category_name,
            color: account.color,
            active: account.active,
            base_days: account.base_days,
            current_year: account.current_year,
            current_year_days: account.current_year_days,
            next_year: account.next_year,
            next_year_days: account.next_year_days,
            carryover_expiry: account.carryover_expiry,
        })
        .collect())
}

/// Build an audit payload for a user together with the values of every leave
/// account. Audit delivery is best-effort after a committed mutation, so a
/// failed read returns `None` and lets the caller retain the normal user-only
/// audit record instead of turning a successful write into an API failure.
pub async fn user_audit_snapshot(app_state: &AppState, user: &User) -> Option<serde_json::Value> {
    let current_year = crate::services::settings::app_current_year(&app_state.pool).await;
    let leave_accounts = app_state
        .db
        .users
        .user_leave_accounts_for_years(user.id, current_year, current_year + 1)
        .await
        .ok()?
        .into_iter()
        .map(|account| UserLeaveAccountAuditDetails {
            category_id: account.category_id,
            base_days: account.base_days,
            current_year: account.current_year,
            current_year_days: account.current_year_days,
            next_year: account.next_year,
            next_year_days: account.next_year_days,
        })
        .collect();
    serde_json::to_value(UserAuditSnapshot {
        user,
        leave_accounts,
    })
    .ok()
}

/// Guard for the `/team-users` list/create endpoints: only active, non-admin
/// team leads may use them, and only while the admin setting is enabled.
pub async fn assert_team_lead_assistant_list_access(
    app_state: &AppState,
    requester: &User,
) -> AppResult<()> {
    if requester.is_admin() || !requester.is_lead() {
        return Err(AppError::Forbidden);
    }
    if !crate::services::settings::team_lead_assistant_management_enabled(&app_state.pool).await? {
        return Err(AppError::Forbidden);
    }
    Ok(())
}

/// Guard for the `/team-users/{id}` get/update/archive/restore endpoints: the
/// requester must pass [`assert_team_lead_assistant_list_access`], the target
/// must be one of their direct reports (including archived ones — so a lead
/// can view and restore an assistant they previously archived), and the
/// target's role must be "assistant". Returns the fetched target user on
/// success. Delete capability is intentionally absent.
pub async fn assert_team_lead_can_manage_assistant(
    app_state: &AppState,
    requester: &User,
    target_id: i64,
) -> AppResult<User> {
    assert_team_lead_assistant_list_access(app_state, requester).await?;
    let target = app_state
        .db
        .users
        .find_by_id(target_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let approver_ids = app_state.db.users.get_approver_ids(target_id).await?;
    if !approver_ids.contains(&requester.id) {
        return Err(AppError::Forbidden);
    }
    if !is_assistant_role(&target.role) {
        return Err(AppError::Forbidden);
    }
    Ok(repo_user_to_auth_user(target))
}

/// Validate that each id refers to an existing time category, so a typo or a
/// stale id from a slow admin UI surfaces as a clear 400 rather than a
/// foreign-key error during the insert.
async fn validate_category_ids(app_state: &AppState, category_ids: &[i64]) -> AppResult<()> {
    for category_id in category_ids {
        if app_state
            .db
            .categories
            .find_by_id(*category_id)
            .await?
            .is_none()
        {
            return Err(AppError::BadRequest("Unknown category id.".into()));
        }
    }
    Ok(())
}

/// Validate that each id refers to an existing absence category. See
/// `validate_category_ids`.
async fn validate_absence_category_ids(
    app_state: &AppState,
    category_ids: &[i64],
) -> AppResult<()> {
    for category_id in category_ids {
        if app_state
            .db
            .absence_categories
            .find_by_id(*category_id)
            .await?
            .is_none()
        {
            return Err(AppError::BadRequest("Unknown absence category id.".into()));
        }
    }
    Ok(())
}

/// Validate that each approver_id refers to an active lead/admin and is not the user themselves.
/// Also enforces the rule that non-admin users must have at least one approver.
pub async fn validate_approver_ids(
    app_state: &AppState,
    role: &str,
    user_self_id: Option<i64>,
    approver_ids: &[i64],
) -> AppResult<()> {
    let mut seen = HashSet::new();
    for approver_id in approver_ids {
        if !seen.insert(*approver_id) {
            return Err(AppError::BadRequest(
                "Approver list contains duplicates.".into(),
            ));
        }
    }
    if !is_admin_role(role) && approver_ids.is_empty() {
        return Err(AppError::BadRequest(
            "An approver is required for non-admin users.".into(),
        ));
    }
    for aid in approver_ids {
        if Some(*aid) == user_self_id {
            return Err(AppError::BadRequest(
                "Approver cannot be the user themselves.".into(),
            ));
        }
        let approver_row = app_state.db.users.get_approver_info(*aid).await?;
        match approver_row {
            None => return Err(AppError::BadRequest("Approver not found.".into())),
            Some((approver_role, true))
                if is_admin_role(&approver_role)
                    || (!is_admin_role(role) && is_team_lead_role(&approver_role)) => {}
            Some(_) => {
                return Err(AppError::BadRequest(if is_admin_role(role) {
                    "Admins may only report to an active Admin.".into()
                } else {
                    "Approver must be an active Team lead or Admin.".into()
                }))
            }
        }
    }
    // Cycle detection: ensure no approver transitively reports to the user themselves.
    // Use unfiltered graph so a cycle hidden by an inactive intermediate is still caught.
    if let Some(self_id) = user_self_id {
        let mut visited: HashSet<i64> = HashSet::new();
        let mut queue: Vec<i64> = approver_ids.to_vec();
        while let Some(current) = queue.pop() {
            if !visited.insert(current) {
                continue;
            }
            if current == self_id {
                return Err(AppError::BadRequest(
                    "Approver assignment would create a cycle.".into(),
                ));
            }
            let parents = app_state
                .db
                .users
                .get_all_approver_ids_for_user(current)
                .await?;
            for p in parents {
                if !visited.contains(&p) {
                    queue.push(p);
                }
            }
        }
    }
    Ok(())
}

pub fn normalize_user_name(first_name: &str, last_name: &str) -> AppResult<(String, String)> {
    let first_name = first_name.trim().to_string();
    let last_name = last_name.trim().to_string();
    if first_name.is_empty()
        || last_name.is_empty()
        || first_name.len() > 200
        || last_name.len() > 200
    {
        return Err(AppError::BadRequest("Invalid name.".into()));
    }
    Ok((first_name, last_name))
}

pub fn normalize_optional_user_name(name: Option<&String>) -> AppResult<Option<String>> {
    let Some(value) = name else { return Ok(None) };
    let trimmed = value.trim().to_string();
    if trimmed.is_empty() || trimmed.len() > 200 {
        return Err(AppError::BadRequest("Invalid name.".into()));
    }
    Ok(Some(trimmed))
}

pub async fn ensure_email_available(
    app_state: &AppState,
    email: &str,
    excluded_user_id: Option<i64>,
) -> AppResult<()> {
    app_state
        .db
        .users
        .check_email_available(email, excluded_user_id)
        .await
}

pub async fn ensure_user_name_available(
    app_state: &AppState,
    first_name: &str,
    last_name: &str,
    excluded_user_id: Option<i64>,
) -> AppResult<()> {
    app_state
        .db
        .users
        .check_name_available(first_name, last_name, excluded_user_id)
        .await
}

pub fn user_unique_conflict(error: &crate::db::SqlxError) -> Option<AppError> {
    let crate::db::SqlxError::Database(db_error) = error else {
        return None;
    };
    match db_error.constraint() {
        Some("users_email_key") => Some(AppError::Conflict("Email already exists.".into())),
        Some("idx_users_first_last_name_unique") => Some(AppError::Conflict(
            "First name and last name already exist.".into(),
        )),
        _ if db_error.code().as_deref() == Some("23505") && db_error.table() == Some("users") => {
            Some(AppError::Conflict("User already exists.".into()))
        }
        _ => None,
    }
}

/// Map a failed write of a user row. A unique violation is the admin's own
/// input — an email or name that already exists — and comes back as a readable
/// conflict; nothing is broken, so it is only a warning. Anything else is a
/// database failure, logged as an error so the opted-in admins hear about it,
/// while the client gets the plain `fallback` message.
pub fn user_write_error(action: &str, error: &crate::db::SqlxError, fallback: &str) -> AppError {
    match user_unique_conflict(error) {
        Some(conflict) => {
            tracing::warn!(target: "zerf::users", "{action} rejected: {error}");
            conflict
        }
        None => {
            tracing::error!(target: "zerf::users", "{action} failed: {error}");
            AppError::Conflict(fallback.into())
        }
    }
}

pub async fn fetch_for_update(tx: &mut crate::db::PgConnection, user_id: i64) -> AppResult<User> {
    UserDb::fetch_for_update(tx, user_id)
        .await
        .map(repo_user_to_auth_user)
}

pub async fn insert_approver_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
    approver_id: i64,
) -> AppResult<()> {
    UserDb::insert_approver_tx(tx, user_id, approver_id).await
}

pub async fn get_approver_ids_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
) -> AppResult<Vec<i64>> {
    UserDb::get_approver_ids_tx(tx, user_id).await
}

pub async fn count_active_admins_tx(tx: &mut crate::db::PgConnection) -> AppResult<i64> {
    UserDb::count_active_admins_tx(tx).await
}

pub async fn count_active_direct_reports_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
) -> AppResult<i64> {
    UserDb::count_active_direct_reports_tx(tx, user_id).await
}

/// When disabling time tracking for a user, close out any items they have
/// sitting in an approval queue: submitted time entries revert to draft (so
/// they don't reappear if tracking is re-enabled), and pending absences /
/// reopen requests are rejected. All three writes share the caller's transaction.
pub async fn close_pending_for_user_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
    reviewer_id: i64,
) -> AppResult<Vec<Date>> {
    let submitted_weeks = TimeEntryDb::revert_submitted_to_draft_tx(tx, user_id).await?;
    AbsenceDb::reject_pending_for_user_tx(tx, user_id, reviewer_id, "Time tracking disabled.")
        .await?;
    ReopenRequestDb::reject_pending_for_user_tx(
        tx,
        user_id,
        reviewer_id,
        "Time tracking disabled.",
    )
    .await?;
    Ok(submitted_weeks)
}

#[allow(clippy::too_many_arguments)]
pub async fn update_basic_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
    email: Option<String>,
    first_name: Option<String>,
    last_name: Option<String>,
    role: Option<String>,
    weekly_hours: Option<f64>,
    workdays_per_week: Option<i16>,
    start_date: Option<Date>,
    hire_date: Option<Option<Date>>,
    allow_reopen_without_approval: Option<bool>,
    allow_submission_without_approval: Option<bool>,
    tracks_time: Option<bool>,
) -> Result<(), crate::db::SqlxError> {
    // Reset links were mailed to the address on file. When that address is
    // replaced, the links still open are withdrawn first, so the old mailbox
    // cannot set this account's password any more.
    if let Some(new_email) = email.as_deref() {
        SessionDb::delete_reset_tokens_if_email_changes_tx(&mut *tx, user_id, new_email).await?;
    }
    UserDb::update_basic(
        tx,
        user_id,
        email,
        first_name,
        last_name,
        role,
        weekly_hours,
        workdays_per_week,
        start_date,
        hire_date,
        allow_reopen_without_approval,
        allow_submission_without_approval,
        tracks_time,
    )
    .await
}

/// Create missing category-specific leave-account rows for a user. This is
/// idempotent so callers can safely invoke it before applying a partial form
/// payload while holding the shared user/category graph lock.
pub async fn seed_leave_accounts_for_user_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
    role: &str,
) -> AppResult<()> {
    UserDb::seed_leave_accounts_for_user_tx(tx, user_id, role).await
}

/// Persist all supplied leave-account values atomically. The repository owns
/// the SQL validation for duplicate, unknown, or non-account category ids so
/// every caller receives the same client-facing error.
pub async fn apply_leave_account_values_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
    current_year: i32,
    values: &[LeaveAccountInput],
) -> AppResult<()> {
    let repository_values: Vec<crate::repository::UserLeaveAccountInput> = values
        .iter()
        .map(|value| crate::repository::UserLeaveAccountInput {
            category_id: value.category_id,
            base_days: value.base_days,
            current_year_days: value.current_year_days,
            next_year_days: value.next_year_days,
        })
        .collect();
    UserDb::apply_leave_account_values_tx(tx, user_id, current_year, &repository_values).await
}

pub async fn set_approvers_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
    approver_ids: &[i64],
) -> AppResult<()> {
    UserDb::set_approvers_tx(tx, user_id, approver_ids).await
}

/// Persist the admin-only "receives technical error notifications" flag.
/// Callers force `false` for non-admin roles.
pub async fn set_receives_error_notifications_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
    enabled: bool,
) -> AppResult<()> {
    UserDb::set_receives_error_notifications_tx(tx, user_id, enabled).await
}

pub async fn delete_sessions_for_user_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
) -> AppResult<()> {
    SessionDb::delete_for_user_tx(tx, user_id).await
}

/// Delegate to the repository: check whether `user_id` has any time entries,
/// absences, or payroll declarations. Used by the delete handler to guard
/// against hard-deleting users with historical data.
pub async fn has_time_data_tx(tx: &mut crate::db::PgConnection, user_id: i64) -> AppResult<bool> {
    UserDb::has_time_data_tx(tx, user_id).await
}

pub async fn delete_tx(tx: &mut crate::db::PgConnection, user_id: i64) -> AppResult<()> {
    UserDb::delete_tx(tx, user_id).await
}

/// Set a user's password and withdraw every reset link still open for them:
/// a link issued before an admin handed out a new password must not be able
/// to replace that password afterwards.
pub async fn update_password_tx(
    tx: &mut crate::db::PgConnection,
    user_id: i64,
    password_hash: &str,
    must_change_password: bool,
) -> AppResult<()> {
    UserDb::update_password(&mut *tx, user_id, password_hash, must_change_password).await?;
    SessionDb::delete_reset_tokens_for_user_tx(tx, user_id).await
}

/// Generate a 16-char temporary password with at least one of each class
/// (lower / upper / digit / symbol) so it satisfies the strength policy.
/// Uses the OS CSPRNG (`SysRng`) — never the thread RNG — for security.
/// Uses rejection sampling to avoid modulo bias.
pub fn generate_password() -> String {
    use rand::rand_core::{Rng, UnwrapErr};
    use rand::rngs::SysRng;
    use rand::seq::SliceRandom;
    let lower_chars: &[u8] = b"abcdefghjkmnpqrstuvwxyz";
    let upper_chars: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    let digit_chars: &[u8] = b"23456789";
    // Avoid characters that may confuse shells / JSON / URLs when copy-pasted:
    // backslash, quotes, $, &, ?, =, %, /
    let symbol_chars: &[u8] = b"!@#*-_+";
    let character_pools = [lower_chars, upper_chars, digit_chars, symbol_chars];
    let mut rng = UnwrapErr(SysRng);

    // Pick one character from a pool using rejection sampling to avoid modulo bias.
    let pick_from = |rng: &mut UnwrapErr<SysRng>, pool: &[u8]| -> u8 {
        let len = pool.len();
        let limit = 256 - (256 % len);
        loop {
            let mut buf = [0u8; 1];
            rng.fill_bytes(&mut buf);
            let value = buf[0] as usize;
            if value < limit {
                return pool[value % len];
            }
        }
    };

    let mut password_bytes: Vec<u8> = character_pools
        .iter()
        .map(|pool| pick_from(&mut rng, pool))
        .collect();
    let all_chars: Vec<u8> = character_pools
        .iter()
        .flat_map(|pool| pool.iter().copied())
        .collect();
    while password_bytes.len() < 16 {
        password_bytes.push(pick_from(&mut rng, &all_chars));
    }
    password_bytes.shuffle(&mut rng);
    String::from_utf8(password_bytes).unwrap()
}

pub async fn team_settings_update(
    app_state: &AppState,
    requester: &User,
    target_id: i64,
    allow_reopen_without_approval: Option<bool>,
    allow_submission_without_approval: Option<bool>,
) -> AppResult<()> {
    if !requester.is_lead() {
        return Err(AppError::Forbidden);
    }
    if !requester.is_admin() && target_id == requester.id {
        return Err(AppError::Forbidden);
    }
    if !requester.is_admin() {
        let is_report = app_state
            .db
            .users
            .is_direct_report(target_id, requester.id)
            .await?;
        if !is_report {
            return Err(AppError::Forbidden);
        }
    }
    let mut tx = app_state.db.users.begin().await?;
    let previous_user = UserDb::fetch_for_update(&mut tx, target_id).await?;
    if !previous_user.active {
        return Err(AppError::BadRequest("User not found or inactive.".into()));
    }
    UserDb::update_basic(
        &mut tx,
        target_id,
        None, // email
        None, // first_name
        None, // last_name
        None, // role
        None, // weekly_hours
        None, // workdays_per_week
        None, // start_date
        None, // hire_date
        allow_reopen_without_approval,
        allow_submission_without_approval,
        None, // tracks_time
    )
    .await?;
    tx.commit().await?;
    audit::log(
        &app_state.pool,
        requester.id,
        "team_settings_updated",
        "users",
        target_id,
        Some(serde_json::json!({
            "allow_reopen_without_approval": previous_user.allow_reopen_without_approval,
            "allow_submission_without_approval": previous_user.allow_submission_without_approval,
        })),
        Some(serde_json::json!({
            "allow_reopen_without_approval": allow_reopen_without_approval
                .unwrap_or(previous_user.allow_reopen_without_approval),
            "allow_submission_without_approval": allow_submission_without_approval
                .unwrap_or(previous_user.allow_submission_without_approval),
        })),
    )
    .await;
    Ok(())
}

pub async fn create(
    app_state: &AppState,
    requester: &User,
    mut body: NewUser,
) -> AppResult<CreateResponse> {
    body.role = normalize_role(&body.role);
    if !requester.is_admin() {
        // The only non-admin path allowed: an active team lead creating an
        // "assistant" (Aushilfe) user, and only when an admin has enabled it.
        // The approver is always forced to the requester, never client-supplied.
        let allowed = is_team_lead_role(&requester.role)
            && requester.active
            && is_assistant_role(&body.role)
            && crate::services::settings::team_lead_assistant_management_enabled(&app_state.pool)
                .await?;
        if !allowed {
            return Err(AppError::Forbidden);
        }
        body.approver_ids = vec![requester.id];
    }
    if !["employee", "team_lead", "admin", ROLE_ASSISTANT].contains(&body.role.as_str()) {
        return Err(AppError::BadRequest("Invalid role".into()));
    }
    let normalized_email = body.email.trim().to_lowercase();
    if normalized_email.is_empty()
        || normalized_email.len() > 254
        || normalized_email.contains(' ')
        || normalized_email.matches('@').count() != 1
        || normalized_email.starts_with('@')
        || normalized_email.ends_with('@')
    {
        return Err(AppError::BadRequest("Invalid email.".into()));
    }
    // Basic format check: local@domain with at least one dot in domain
    let domain_part = normalized_email.split('@').nth(1).unwrap_or("");
    if !domain_part.contains('.') || domain_part.starts_with('.') || domain_part.ends_with('.') {
        return Err(AppError::BadRequest("Invalid email.".into()));
    }
    let (first_name, last_name) = normalize_user_name(&body.first_name, &body.last_name)?;
    if !(0.0..=168.0).contains(&body.weekly_hours) {
        return Err(AppError::BadRequest("Invalid weekly_hours.".into()));
    }
    let effective_workdays: i16 = if is_assistant_role(&body.role) {
        if body.weekly_hours != 0.0 {
            return Err(AppError::BadRequest(
                "Assistants must have weekly_hours set to 0.".into(),
            ));
        }
        if body.flextime_opening_balance_min.unwrap_or(0) != 0 {
            return Err(AppError::BadRequest(
                "Assistants cannot have a flextime opening balance.".into(),
            ));
        }
        if body.workdays_per_week.is_some() || body.work_weekdays.is_some() {
            return Err(AppError::BadRequest(
                "Assistants cannot have fixed working days.".into(),
            ));
        }
        7
    } else if let Some(weekdays) = &body.work_weekdays {
        // Naming the days is the authoritative statement. The count follows
        // from it, so the two can never contradict each other.
        let normalised = crate::repository::WorkScheduleDb::normalised_weekdays(weekdays)?;
        i16::try_from(normalised.len()).unwrap_or(5)
    } else {
        let wdpw = body.workdays_per_week.unwrap_or(5);
        if !(1..=5).contains(&wdpw) {
            return Err(AppError::BadRequest("Invalid workdays_per_week.".into()));
        }
        wdpw
    };
    ensure_email_available(app_state, &normalized_email, None).await?;
    ensure_user_name_available(app_state, &first_name, &last_name, None).await?;
    if !is_admin_role(&body.role) && !body.tracks_time {
        return Err(AppError::BadRequest(
            "tracks_time can only be disabled for admin users.".into(),
        ));
    }
    let temporary_password = match body.password {
        Some(provided) if !provided.is_empty() => {
            crate::services::auth::validate_password_strength(&provided)?;
            provided
        }
        _ => generate_password(),
    };
    let password_hash =
        crate::services::auth::hash_password_async(temporary_password.clone()).await?;
    // The carry-in balance is only meaningful for an account that actually has
    // a flextime ledger. A pure-admin user (tracks_time = false) has none, so
    // the value is dropped rather than booked into a ledger nobody reads —
    // enabling tracking later starts the ledger from that day (see the
    // start_date reset in handlers::users::update) and the admin can book an
    // opening correction then.
    let opening_balance_min = if body.tracks_time {
        body.flextime_opening_balance_min.unwrap_or(0)
    } else {
        0
    };
    if !(-MAX_ADJUSTMENT_MIN..=MAX_ADJUSTMENT_MIN).contains(&opening_balance_min) {
        return Err(AppError::BadRequest(
            "Invalid flextime_opening_balance_min.".into(),
        ));
    }
    if let Some(ref ids) = body.category_ids {
        validate_category_ids(app_state, ids).await?;
    }
    if let Some(ref ids) = body.absence_category_ids {
        validate_absence_category_ids(app_state, ids).await?;
    }
    let mut transaction = app_state.db.users.begin().await?;
    crate::services::auth::lock_user_graph(&mut transaction).await?;
    validate_approver_ids(app_state, &body.role, None, &body.approver_ids).await?;
    let new_user_id = UserDb::create(
        &mut transaction,
        &normalized_email,
        &password_hash,
        &first_name,
        &last_name,
        &body.role,
        body.weekly_hours,
        effective_workdays,
        body.start_date,
        body.hire_date,
        true,
        body.tracks_time,
        body.category_ids.as_deref(),
        body.absence_category_ids.as_deref(),
    )
    .await
    .map_err(|e| user_write_error("create user insert", &e, "Could not create user."))?;
    // Record which weekdays this person works, in the same transaction as the
    // user row. Somebody with a work target but no recorded pattern would fall
    // back to the old spread over Monday to Friday without anyone noticing, so
    // the two facts are written together or not at all.
    //
    // Assistants get none: they are paid for the hours they are present, have
    // no work target and no flextime account, so there is nothing for a weekday
    // pattern to decide. Pure-admin users likewise.
    if crate::roles::has_work_target(&body.role, body.tracks_time) {
        // The days named on the form, or the Monday-first guess when the form
        // only gave a count.
        let weekdays = match &body.work_weekdays {
            Some(days) => crate::repository::WorkScheduleDb::normalised_weekdays(days)?,
            None => crate::repository::WorkScheduleDb::default_weekdays(effective_workdays),
        };
        crate::repository::WorkScheduleDb::set_for_user_tx(
            &mut transaction,
            new_user_id,
            body.start_date,
            &weekdays,
            Some(requester.id),
        )
        .await?;
    }
    // Book the carry-in balance as the account's opening ledger entry, in the
    // same transaction as the user row so a failure can never leave a user
    // without their starting balance.
    if opening_balance_min != 0 {
        crate::repository::FlextimeAdjustmentDb::create_tx(
            &mut transaction,
            new_user_id,
            body.start_date,
            opening_balance_min,
            crate::repository::KIND_OPENING_BALANCE,
            None,
            Some(requester.id),
            None,
        )
        .await?;
    }
    for approver_id in &body.approver_ids {
        UserDb::insert_approver_tx(&mut transaction, new_user_id, *approver_id).await?;
    }
    if let Some(leave_accounts) = &body.leave_accounts {
        let current_year = crate::services::settings::app_current_year(&app_state.pool).await;
        apply_leave_account_values_tx(&mut transaction, new_user_id, current_year, leave_accounts)
            .await?;
    }
    // Admin-only opt-in for technical error notifications; forced off otherwise.
    let receives_error_notifications =
        body.receives_error_notifications && crate::roles::is_admin_role(&body.role);
    UserDb::set_receives_error_notifications_tx(
        &mut transaction,
        new_user_id,
        receives_error_notifications,
    )
    .await?;
    transaction.commit().await?;
    let created_user = app_state
        .db
        .users
        .find_by_id(new_user_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let created_auth_user = repo_user_to_auth_user(created_user);
    let created_audit_snapshot = user_audit_snapshot(app_state, &created_auth_user)
        .await
        .or_else(|| serde_json::to_value(&created_auth_user).ok());
    audit::log(
        &app_state.pool,
        requester.id,
        "created",
        "users",
        new_user_id,
        None,
        created_audit_snapshot,
    )
    .await;
    let language = i18n::load_ui_language(&app_state.pool)
        .await
        .unwrap_or_default();
    let login_line = i18n::email_login_line(&language, app_state.cfg.public_url.as_deref());
    let org_name_raw =
        crate::services::settings::load_setting(&app_state.pool, "organization_name", "")
            .await
            .unwrap_or_default();
    let org_name = i18n::email_organization_name(&language, &org_name_raw);
    let text = i18n::notification_text(
        &language,
        "account_created_subject",
        "account_created_body",
        &[
            ("org_name", org_name),
            ("first_name", first_name.clone()),
            ("last_name", last_name.clone()),
            ("email", normalized_email.clone()),
            ("password", temporary_password.clone()),
            ("login_line", login_line),
        ],
    );
    // Email-only transactional mail (temporary password); no in-app row and no
    // footer — the body is already the complete onboarding message.
    crate::services::notifications::deliver(
        app_state,
        &crate::services::notifications::Outgoing::new(
            new_user_id,
            &language,
            "account_created",
            &text.title,
            &text.body,
        )
        .channels(crate::services::notifications::Channels::EmailOnly)
        .append_email_footer(false)
        // The admin who set the account up is who the new user asks when the
        // sign-in does not work.
        .reply_to_user(requester.id),
    )
    .await;
    Ok(CreateResponse {
        id: new_user_id,
        user: created_auth_user,
        temporary_password,
    })
}

/// Archive request payload passed from handler to service.
pub struct ArchiveRequest {
    /// Map of user_id -> new_approver_id for every active user that currently
    /// has the archived user as an approver. Required when the target is an
    /// active approver.
    pub approver_replacements: HashMap<i64, i64>,
}

/// Restore request payload passed from handler to service.
pub struct RestoreRequest {
    /// Optional new start date for the restored user (avoids flextime gap).
    pub new_start_date: Option<Date>,
    /// New approver IDs for the restored user (required for non-admin).
    pub approver_ids: Vec<i64>,
}

/// Archive a user: auto-reject their pending absences/reopen requests,
/// reassign active dependent users, kill sessions, set archived_at.
///
/// All mutations happen inside a single transaction protected by the
/// user-graph advisory lock. The audit log entry is written after commit.
pub async fn archive(
    app_state: &AppState,
    requester: &User,
    target_id: i64,
    req: ArchiveRequest,
) -> AppResult<()> {
    if !requester.is_admin() {
        return Err(AppError::Forbidden);
    }
    if target_id == requester.id {
        return Err(AppError::BadRequest("You cannot archive yourself.".into()));
    }

    let mut tx = app_state.db.users.begin().await?;
    UserDb::lock_user_graph_tx(&mut tx).await?;

    let target = UserDb::fetch_for_update(&mut tx, target_id).await?;

    // Archived users cannot be archived again.
    if target.archived_at.is_some() {
        return Err(AppError::BadRequest("User is already archived.".into()));
    }

    // Protect the last active admin.
    if target.active && is_admin_role(&target.role) {
        let active_admins = UserDb::count_active_admins_tx(&mut tx).await?;
        if active_admins <= 1 {
            return Err(AppError::BadRequest(
                "Cannot archive the last active admin.".into(),
            ));
        }
    }

    // Enumerate active dependents (users for whom target is an approver).
    let dependents = UserDb::find_active_dependents_tx(&mut tx, target_id).await?;

    // An assistant should never be an approver. If corrupt data says otherwise,
    // log it and let the loop below reassign the dependents like for any other
    // role — refusing outright would leave the admin with no way out, because
    // the replacement mechanism is exactly the tool for this situation.
    if is_assistant_role(&target.role) && !dependents.is_empty() {
        tracing::warn!(
            target: "zerf::assistant_role",
            assistant_id = target_id,
            dependent_count = dependents.len(),
            "archiving an assistant that is still an approver; reassigning dependents"
        );
    }

    for (dep_id, dep_first, dep_last, dep_role) in &dependents {
        let new_approver_id = req
            .approver_replacements
            .get(dep_id)
            .copied()
            .ok_or_else(|| {
                AppError::BadRequest(format!(
                    "No replacement approver provided for user {} {} (id={}).",
                    dep_first, dep_last, dep_id
                ))
            })?;
        // Prevent self-assignment and re-assigning the user being archived.
        if new_approver_id == *dep_id {
            return Err(AppError::BadRequest(format!(
                "Replacement approver for user {} {} (id={}) cannot be themselves.",
                dep_first, dep_last, dep_id
            )));
        }
        if new_approver_id == target_id {
            return Err(AppError::BadRequest(format!(
                "Replacement approver id={} is the user being archived.",
                new_approver_id
            )));
        }
        // Validate the replacement approver based on the dependent's role.
        let requires_admin_approver = is_admin_role(dep_role);
        let valid = UserDb::is_valid_replacement_approver_tx(
            &mut tx,
            new_approver_id,
            requires_admin_approver,
        )
        .await?;
        if !valid {
            return Err(AppError::BadRequest(format!(
                "Replacement approver id={} is not a valid active approver.",
                new_approver_id
            )));
        }
        // Cycle detection: new approver must not transitively report to dependent.
        {
            let mut visited: HashSet<i64> = HashSet::new();
            let mut queue: Vec<i64> = vec![new_approver_id];
            while let Some(current) = queue.pop() {
                if !visited.insert(current) {
                    continue;
                }
                if current == *dep_id {
                    return Err(AppError::BadRequest(format!(
                        "Replacement approver for user {} {} would create a cycle.",
                        dep_first, dep_last
                    )));
                }
                let parents = UserDb::get_approver_ids_tx(&mut tx, current).await?;
                for p in parents {
                    if !visited.contains(&p) {
                        queue.push(p);
                    }
                }
            }
        }
        // Reassign: remove old approver link, add new one atomically.
        UserDb::reassign_approver_tx(&mut tx, *dep_id, target_id, new_approver_id).await?;
    }

    // Close out anything still sitting in an approval queue, mirroring the
    // tracks_time-disable path: submitted time entries go back to draft so
    // they stop counting toward approval queues and weekly approval reminders.
    // Approved/rejected history is untouched.
    let submitted_weeks_to_clear =
        TimeEntryDb::revert_submitted_to_draft_tx(&mut tx, target_id).await?;

    // Auto-reject pending absences owned by the archived user.
    AbsenceDb::reject_pending_for_user_tx(
        &mut tx,
        target_id,
        requester.id,
        "User account archived.",
    )
    .await?;

    // Auto-reject pending reopen requests owned by the archived user.
    ReopenRequestDb::reject_pending_for_user_tx(
        &mut tx,
        target_id,
        requester.id,
        "User account archived.",
    )
    .await?;

    // Archive the user: active=FALSE, archived_at=NOW().
    UserDb::archive_tx(&mut tx, target_id).await?;

    // Kill all sessions — forces immediate logout.
    SessionDb::delete_for_user_tx(&mut tx, target_id).await?;

    tx.commit().await?;

    crate::services::time_entries::clear_submission_pending_for_weeks(
        app_state,
        target_id,
        &submitted_weeks_to_clear,
    )
    .await;

    audit::log(
        &app_state.pool,
        requester.id,
        "archived",
        "users",
        target_id,
        serde_json::to_value(repo_user_to_auth_user(target)).ok(),
        Some(serde_json::json!({"archived": true})),
    )
    .await;

    Ok(())
}

/// Restore an archived user: clear archived state, optionally reset start_date,
/// set must_change_password=TRUE, restore approver assignments.
pub async fn restore(
    app_state: &AppState,
    requester: &User,
    target_id: i64,
    req: RestoreRequest,
) -> AppResult<User> {
    if !requester.is_admin() {
        return Err(AppError::Forbidden);
    }

    let mut tx = app_state.db.users.begin().await?;
    UserDb::lock_user_graph_tx(&mut tx).await?;

    let target = UserDb::fetch_for_update(&mut tx, target_id).await?;

    // Only archived users can be restored.
    if target.archived_at.is_none() {
        return Err(AppError::BadRequest("User is not archived.".into()));
    }

    // Validate approver IDs for the restored user.
    validate_approver_ids(app_state, &target.role, Some(target_id), &req.approver_ids).await?;

    let start_date_change_to_requeue = req
        .new_start_date
        .filter(|new_start_date| *new_start_date != target.start_date);

    // Restore: active=TRUE, archived_at=NULL, must_change_password=TRUE.
    UserDb::restore_tx(&mut tx, target_id, req.new_start_date).await?;

    // A restored contract keeps the working days it had. Two things still need
    // doing: a start date moved earlier has to pull the oldest pattern back
    // with it, or the days between the new start and that pattern are left
    // without one; and a contract that somehow has no pattern at all gets a
    // starting one rather than falling back silently to the old spread over
    // Monday to Friday.
    if crate::roles::has_work_target(&target.role, target.tracks_time) {
        let start_date_now = req.new_start_date.unwrap_or(target.start_date);
        crate::repository::WorkScheduleDb::ensure_for_user_tx(
            &mut tx,
            target_id,
            start_date_now,
            &crate::repository::WorkScheduleDb::default_weekdays(target.workdays_per_week),
            Some(requester.id),
        )
        .await?;
        crate::repository::WorkScheduleDb::extend_earliest_to_tx(
            &mut tx,
            target_id,
            start_date_now,
        )
        .await?;
    }

    // Set approvers for the restored user.
    UserDb::set_approvers_tx(&mut tx, target_id, &req.approver_ids).await?;

    tx.commit().await?;

    if let Some(new_start_date) = start_date_change_to_requeue {
        crate::services::reports::requeue_export_for_start_date_change(
            &app_state.pool,
            target_id,
            target.start_date,
            new_start_date,
        )
        .await;
    }

    // Fetch the updated user to return.
    let updated = app_state
        .db
        .users
        .find_by_id(target_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let updated_auth = repo_user_to_auth_user(updated);

    audit::log(
        &app_state.pool,
        requester.id,
        "restored",
        "users",
        target_id,
        None,
        serde_json::to_value(&updated_auth).ok(),
    )
    .await;

    Ok(updated_auth)
}

/// Archive an assistant user on behalf of a team lead.
///
/// Enforces the same assistant-management guard as `assert_team_lead_can_manage_assistant`.
/// Assistants cannot themselves be approvers of other users, so no
/// `approver_replacements` map is needed — the archive service validates this.
/// The requester must be an active team lead with `allow_team_lead_manage_assistants` enabled.
pub async fn archive_assistant(
    app_state: &AppState,
    requester: &User,
    target_id: i64,
) -> AppResult<()> {
    // Validate the requester-target relationship (same guard as the update endpoint).
    assert_team_lead_can_manage_assistant(app_state, requester, target_id).await?;

    // Reuse the core archive logic, passing the requester as the acting admin.
    // archive() checks requester.is_admin() — for team leads we bypass by calling
    // the lower-level transaction logic directly, matching what archive() does but
    // without the admin-role check, since team leads have explicit permission via
    // the assistant-management feature flag.
    if target_id == requester.id {
        return Err(AppError::BadRequest("You cannot archive yourself.".into()));
    }

    let mut tx = app_state.db.users.begin().await?;
    UserDb::lock_user_graph_tx(&mut tx).await?;

    let target = UserDb::fetch_for_update(&mut tx, target_id).await?;
    if target.archived_at.is_some() {
        return Err(AppError::BadRequest("User is already archived.".into()));
    }

    // Even assistants should not be archived if they are still an approver (corrupt data guard).
    let dependents = UserDb::find_active_dependents_tx(&mut tx, target_id).await?;
    if !dependents.is_empty() {
        return Err(AppError::BadRequest(
            "User is still an approver for active users; reassign them first.".into(),
        ));
    }

    let submitted_weeks_to_clear =
        TimeEntryDb::revert_submitted_to_draft_tx(&mut tx, target_id).await?;

    // Auto-reject pending absences and reopen requests.
    AbsenceDb::reject_pending_for_user_tx(
        &mut tx,
        target_id,
        requester.id,
        "User account archived.",
    )
    .await?;
    ReopenRequestDb::reject_pending_for_user_tx(
        &mut tx,
        target_id,
        requester.id,
        "User account archived.",
    )
    .await?;

    UserDb::archive_tx(&mut tx, target_id).await?;
    SessionDb::delete_for_user_tx(&mut tx, target_id).await?;
    tx.commit().await?;

    crate::services::time_entries::clear_submission_pending_for_weeks(
        app_state,
        target_id,
        &submitted_weeks_to_clear,
    )
    .await;

    audit::log(
        &app_state.pool,
        requester.id,
        "archived",
        "users",
        target_id,
        serde_json::to_value(repo_user_to_auth_user(target)).ok(),
        Some(serde_json::json!({"archived": true})),
    )
    .await;

    Ok(())
}

/// Restore an archived assistant user on behalf of a team lead.
///
/// The requester must pass the assistant-management guard; the target must be
/// archived. After restore the user gets `must_change_password=TRUE` and the
/// team lead's own id is set as approver (preserving the original relationship).
pub async fn restore_assistant(
    app_state: &AppState,
    requester: &User,
    target_id: i64,
    new_start_date: Option<Date>,
) -> AppResult<User> {
    // Use assert_team_lead_can_manage_assistant — it also fetches by id without an
    // active filter so archived assistants are reachable.
    let _target_user =
        assert_team_lead_can_manage_assistant(app_state, requester, target_id).await?;

    // Extra validation: lead must still be active and valid approver (covers case where lead archived in meantime)
    if !requester.active {
        return Err(AppError::BadRequest("Restoring lead is not active.".into()));
    }
    if !is_team_lead_role(&requester.role) && !is_admin_role(&requester.role) {
        return Err(AppError::BadRequest(
            "Restoring lead must be an active team lead or admin.".into(),
        ));
    }
    // Ensure unfiltered approver relationship still exists
    let all_approvers = app_state
        .db
        .users
        .get_all_approver_ids_for_user(target_id)
        .await?;
    if !all_approvers.contains(&requester.id) {
        return Err(AppError::BadRequest(
            "Lead is no longer assigned as approver for this assistant.".into(),
        ));
    }

    let mut tx = app_state.db.users.begin().await?;
    UserDb::lock_user_graph_tx(&mut tx).await?;

    let target = UserDb::fetch_for_update(&mut tx, target_id).await?;
    if target.archived_at.is_none() {
        return Err(AppError::BadRequest("User is not archived.".into()));
    }

    let start_date_change_to_requeue =
        new_start_date.filter(|new_start_date| *new_start_date != target.start_date);

    // Restore the user; keep the existing approver relationship (the lead is still their approver).
    // No need to re-insert approver if it already exists – original code didn't, but we ensure idempotency.
    UserDb::restore_tx(&mut tx, target_id, new_start_date).await?;

    tx.commit().await?;

    if let Some(new_start_date) = start_date_change_to_requeue {
        crate::services::reports::requeue_export_for_start_date_change(
            &app_state.pool,
            target_id,
            target.start_date,
            new_start_date,
        )
        .await;
    }

    let updated = app_state
        .db
        .users
        .find_by_id(target_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let updated_auth = repo_user_to_auth_user(updated);

    audit::log(
        &app_state.pool,
        requester.id,
        "restored",
        "users",
        target_id,
        None,
        serde_json::to_value(&updated_auth).ok(),
    )
    .await;

    Ok(updated_auth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time_calc::ymd;
    use jiff::Timestamp;

    // Helper: construct a repository User with minimal fields.
    fn repo_user(id: i64, email: &str, role: &str) -> crate::repository::User {
        crate::repository::User {
            id,
            email: email.to_string(),
            password_hash: "hash".to_string(),
            first_name: "Alice".to_string(),
            last_name: "Smith".to_string(),
            role: role.to_string(),
            weekly_hours: 39.0,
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
        }
    }

    /// `repo_user_to_auth_user` must copy every field from the repository type
    /// to the middleware `User` type unchanged.
    #[test]
    fn repo_user_to_auth_user_maps_all_fields() {
        let src = repo_user(42, "alice@example.com", "admin");
        let auth = repo_user_to_auth_user(src);
        assert_eq!(auth.id, 42);
        assert_eq!(auth.email, "alice@example.com");
        assert_eq!(auth.role, "admin");
        assert_eq!(auth.weekly_hours, 39.0);
        assert_eq!(auth.workdays_per_week, 5);
        assert_eq!(auth.hire_date, None);
        assert!(auth.active);
        assert!(!auth.must_change_password);
        assert!(auth.tracks_time);
    }

    /// The mapping must faithfully reflect non-default boolean flags.
    #[test]
    fn repo_user_to_auth_user_respects_flag_fields() {
        let mut src = repo_user(7, "bob@example.com", "employee");
        src.hire_date = ymd(2020, 3, 1);
        src.must_change_password = true;
        src.allow_reopen_without_approval = true;
        src.allow_submission_without_approval = true;
        src.dark_mode = true;
        src.tracks_time = false;
        let auth = repo_user_to_auth_user(src);
        assert_eq!(auth.hire_date, ymd(2020, 3, 1));
        assert!(auth.must_change_password);
        assert!(auth.allow_reopen_without_approval);
        assert!(auth.allow_submission_without_approval);
        assert!(auth.dark_mode);
        assert!(!auth.tracks_time);
    }

    #[test]
    fn normalize_user_name_trims_and_accepts_valid_names() {
        let (first, last) = normalize_user_name("  Alice  ", "  Smith ").unwrap();
        assert_eq!(first, "Alice");
        assert_eq!(last, "Smith");
    }

    #[test]
    fn normalize_user_name_rejects_empty_or_too_long_names() {
        assert!(normalize_user_name("", "Smith").is_err());
        assert!(normalize_user_name("Alice", " ").is_err());

        let too_long = "x".repeat(201);
        assert!(normalize_user_name(&too_long, "Smith").is_err());
        assert!(normalize_user_name("Alice", &too_long).is_err());
    }

    #[test]
    fn normalize_optional_user_name_handles_none_and_validation() {
        assert_eq!(normalize_optional_user_name(None).unwrap(), None);
        assert_eq!(
            normalize_optional_user_name(Some(&"  Bob ".to_string())).unwrap(),
            Some("Bob".to_string())
        );
        assert!(normalize_optional_user_name(Some(&"   ".to_string())).is_err());
    }

    #[test]
    fn generated_password_has_required_strength_character_classes() {
        for _ in 0..128 {
            let password = generate_password();
            assert_eq!(password.len(), 16);
            assert!(password.chars().any(|c| c.is_ascii_lowercase()));
            assert!(password.chars().any(|c| c.is_ascii_uppercase()));
            assert!(password.chars().any(|c| c.is_ascii_digit()));
            assert!(password.chars().any(|c| "!@#*-_+".contains(c)));
        }
    }
}
