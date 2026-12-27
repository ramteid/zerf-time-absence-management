//! Auth business logic: password hashing, token generation, approval helpers,
//! session cleanup loop.

use crate::error::{AppError, AppResult};
use crate::middleware::auth::{User, ABSOLUTE_TIMEOUT_HOURS, IDLE_TIMEOUT_HOURS};
use crate::repository::{SessionDb, UserDb};
use crate::AppState;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::{Algorithm, Argon2, Params, Version};
use rand::rand_core::{Rng, UnwrapErr};
use rand::rngs::SysRng;
use std::sync::LazyLock;
use tokio::sync::Semaphore;

const MIN_PW_LEN: usize = 12;

pub fn argon2_instance() -> Argon2<'static> {
    // OWASP-recommended Argon2id parameters (memory=19 MiB, t=2, p=1).
    let params = Params::new(19456, 2, 1, None).expect("argon2 params");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

pub fn hash_password(password: &str) -> AppResult<String> {
    Ok(argon2_instance()
        .hash_password(password.as_bytes())
        .map_err(|e| AppError::Internal(e.to_string()))?
        .to_string())
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    // argon2 0.6: PasswordVerifier<str> lets us pass the PHC string directly.
    argon2_instance()
        .verify_password(password.as_bytes(), hash)
        .is_ok()
}

/// How many Argon2 computations may run at once.
///
/// Each one takes 19 MiB and tens of milliseconds of CPU. Without a cap, a
/// burst of login requests would start as many as Tokio has blocking threads
/// (up to 512, close to 10 GB), enough to exhaust a small host; anybody can
/// send login requests. With the cap the rest wait their turn, which costs
/// little: more parallel hashes than CPUs would not finish sooner anyway.
static PASSWORD_HASH_SLOTS: LazyLock<Semaphore> = LazyLock::new(|| {
    let cpus = std::thread::available_parallelism().map_or(2, |count| count.get());
    Semaphore::new(cpus.clamp(2, 8))
});

/// Run Argon2 work on a blocking thread, once a slot is free.
///
/// The slot moves into the blocking task, so it stays taken until the hash is
/// done even when the request that started it is cancelled meanwhile.
async fn run_password_hash<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let slot = PASSWORD_HASH_SLOTS.acquire().await.ok()?;
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        work()
    })
    .await
    .ok()
}

/// Async wrapper: offloads Argon2 hashing to a blocking thread so the Tokio
/// runtime is not starved during CPU-intensive work (especially important when
/// many integration tests run in parallel, each making concurrent requests).
pub async fn hash_password_async(password: String) -> AppResult<String> {
    run_password_hash(move || hash_password(&password))
        .await
        .ok_or_else(|| AppError::Internal("password hash task panicked".into()))?
}

/// Async wrapper: offloads Argon2 verification to a blocking thread.
pub async fn verify_password_async(password: String, hash: String) -> bool {
    run_password_hash(move || verify_password(&password, &hash))
        .await
        .unwrap_or(false)
}

/// Reject obviously weak passwords (length, character classes).
/// Uses char count, not byte length, so multi-byte passwords are evaluated
/// by user-visible length. Symbol class counts only ASCII non-alphanum
/// to avoid treating umlauts as symbols.
pub fn validate_password_strength(pw: &str) -> AppResult<()> {
    let char_count = pw.chars().count();
    if char_count < MIN_PW_LEN {
        return Err(AppError::BadRequest(format!(
            "Password must be at least {MIN_PW_LEN} characters."
        )));
    }
    if char_count > 256 {
        return Err(AppError::BadRequest(
            "Password is too long (max 256 chars).".into(),
        ));
    }
    let classes = [
        pw.chars().any(|c| c.is_ascii_lowercase()),
        pw.chars().any(|c| c.is_ascii_uppercase()),
        pw.chars().any(|c| c.is_ascii_digit()),
        pw.chars()
            .any(|c| c.is_ascii() && !c.is_ascii_alphanumeric()),
    ]
    .iter()
    .filter(|&&present| present)
    .count();
    if classes < 3 {
        return Err(AppError::BadRequest(
            "Password must include at least 3 of: lowercase, uppercase, digit, symbol.".into(),
        ));
    }
    Ok(())
}

pub fn new_token() -> String {
    let mut buf = [0u8; 32];
    UnwrapErr(SysRng).fill_bytes(&mut buf);
    hex::encode(buf)
}

/// Periodic cleanup of expired sessions and old login attempts.
/// Matches the timeout policy enforced in `auth_middleware`:
/// idle > IDLE_TIMEOUT_HOURS OR absolute age > ABSOLUTE_TIMEOUT_HOURS.
pub async fn cleanup_loop(pool: crate::db::DatabasePool) {
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(3600));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let sessions = crate::repository::SessionDb::new(pool);
    loop {
        interval.tick().await;
        sessions
            .cleanup_expired_sessions(IDLE_TIMEOUT_HOURS, ABSOLUTE_TIMEOUT_HOURS)
            .await;
        sessions.cleanup_login_attempts().await;
        sessions.cleanup_reset_tokens().await;
    }
}

/// Fetch all explicitly assigned approvers for a user from user_approvers.
///
/// Notification recipients must be explicit assignments. Global admin fallback
/// is intentionally not used for notifications.
pub async fn user_approver_ids(pool: &crate::db::DatabasePool, user_id: i64) -> Vec<i64> {
    let db = UserDb::new(pool.clone());
    db.get_approver_ids(user_id).await.unwrap_or_default()
}

pub async fn lock_user_graph(tx: &mut crate::db::PgConnection) -> AppResult<()> {
    UserDb::lock_user_graph_tx(tx).await
}

/// Fetch all active notification recipients for approval workflows.
/// Recipients are always the user's explicitly assigned approvers.
pub async fn approval_recipient_ids(pool: &crate::db::DatabasePool, requester: &User) -> Vec<i64> {
    user_approver_ids(pool, requester.id).await
}

/// Fetch approval notification recipients and enforce that non-admin users
/// always have at least one effective approver.
pub async fn required_approval_recipient_ids(
    pool: &crate::db::DatabasePool,
    requester: &User,
) -> AppResult<Vec<i64>> {
    let mut recipient_ids = approval_recipient_ids(pool, requester).await;
    if !requester.is_admin() {
        // Legacy safety: non-admin users must never route approval notifications
        // to themselves, even if stale user_approvers rows exist.
        recipient_ids.retain(|recipient_id| *recipient_id != requester.id);
    }
    if !requester.is_admin() && recipient_ids.is_empty() {
        return Err(AppError::Conflict(
            "No valid approver is available for this request.".into(),
        ));
    }
    Ok(recipient_ids)
}

pub async fn change_password(
    app_state: &AppState,
    user: &User,
    raw_token: &str,
    current_password: Option<String>,
    new_password: String,
) -> AppResult<()> {
    if !user.must_change_password {
        let current_password = current_password
            .as_deref()
            .filter(|password| !password.is_empty())
            .ok_or_else(|| AppError::BadRequest("Current password required.".into()))?;
        if !verify_password_async(current_password.to_string(), user.password_hash.clone()).await {
            return Err(AppError::BadRequest(
                "Current password is incorrect.".into(),
            ));
        }
    }
    validate_password_strength(&new_password)?;
    if verify_password_async(new_password.clone(), user.password_hash.clone()).await {
        return Err(AppError::BadRequest(
            "New password must differ from the current one.".into(),
        ));
    }
    let new_password_hash = hash_password_async(new_password).await?;
    let current_token_hash = crate::middleware::auth::hash_token(raw_token);
    let mut transaction = app_state.db.users.begin().await?;
    UserDb::update_password(&mut transaction, user.id, &new_password_hash, false).await?;
    SessionDb::delete_except_tx(&mut transaction, user.id, &current_token_hash).await?;
    // A reset link issued before this change must not be able to replace the
    // password that was just chosen.
    SessionDb::delete_reset_tokens_for_user_tx(&mut transaction, user.id).await?;
    transaction.commit().await?;
    Ok(())
}

pub async fn create_initial_admin(
    app_state: &AppState,
    email: String,
    password: String,
    first_name: String,
    last_name: String,
    tracks_time: bool,
) -> AppResult<()> {
    let email = email.trim().to_lowercase();
    if email.is_empty()
        || email.len() > 254
        || email.contains(' ')
        || email.matches('@').count() != 1
        || email.starts_with('@')
        || email.ends_with('@')
    {
        return Err(AppError::BadRequest("Invalid email address.".into()));
    }
    let domain_part = email.split('@').nth(1).unwrap_or("");
    if !domain_part.contains('.') || domain_part.starts_with('.') || domain_part.ends_with('.') {
        return Err(AppError::BadRequest("Invalid email address.".into()));
    }
    let first_name = first_name.trim().to_string();
    let last_name = last_name.trim().to_string();
    if first_name.is_empty() || last_name.is_empty() {
        return Err(AppError::BadRequest(
            "First name and last name are required.".into(),
        ));
    }
    if first_name.len() > 200 || last_name.len() > 200 {
        return Err(AppError::BadRequest("Name too long.".into()));
    }
    validate_password_strength(&password)?;

    let password_hash = hash_password_async(password).await?;
    let today = crate::services::settings::app_today(&app_state.pool).await;
    let mut transaction = app_state.db.users.begin().await?;
    UserDb::lock_user_graph_tx(&mut transaction).await?;
    let existing_user_count = UserDb::count_tx(&mut transaction).await?;
    if existing_user_count > 0 {
        tracing::warn!(target: "zerf::auth", "POST /auth/setup called after initial setup is already complete - possible probing");
        return Err(AppError::BadRequest(
            "Setup has already been completed.".into(),
        ));
    }
    let new_user_id = UserDb::create_initial_admin(
        &mut transaction,
        &email,
        &password_hash,
        &first_name,
        &last_name,
        today,
        tracks_time,
    )
    .await?;
    // Account definitions are category-owned. Seeding inside the same
    // transaction guarantees a first administrator can never exist without
    // the leave-account rows that were already configured for the instance.
    UserDb::seed_leave_accounts_for_user_tx(&mut transaction, new_user_id, "admin").await?;
    // Which weekdays they work, for the same reason. This account is created
    // before any other and outside `services::users::create`, and migration
    // 048's backfill ran against an empty roster, so nothing else would ever
    // give it a pattern: on every new installation the one account that runs
    // the place would be the one account whose working days are a guess.
    // `create_initial_admin` stores a five-day contract, which is Monday to
    // Friday.
    if crate::roles::has_work_target(crate::roles::ROLE_ADMIN, tracks_time) {
        crate::repository::WorkScheduleDb::set_for_user_tx(
            &mut transaction,
            new_user_id,
            today,
            &crate::repository::WorkScheduleDb::default_weekdays(5),
            Some(new_user_id),
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_strength_policy_enforces_length_and_character_classes() {
        assert!(validate_password_strength("short").is_err());
        assert!(validate_password_strength("alllowercase123").is_err());
        assert!(validate_password_strength("NOLOWERCASE123").is_err());
        assert!(validate_password_strength("NoDigitsOnly!").is_ok());
        assert!(validate_password_strength("StrongPass123!").is_ok());

        let too_long = "A1!".repeat(90);
        assert!(validate_password_strength(&too_long).is_err());
    }

    #[test]
    fn token_helpers_generate_hex_and_hash_is_deterministic() {
        use crate::middleware::auth::hash_token;
        let t1 = new_token();
        let t2 = new_token();
        assert_eq!(t1.len(), 64);
        assert_eq!(t2.len(), 64);
        assert_ne!(t1, t2);
        assert!(t1.chars().all(|c| c.is_ascii_hexdigit()));

        let h1 = hash_token("abc");
        let h2 = hash_token("abc");
        let h3 = hash_token("xyz");
        assert_eq!(h1.len(), 64);
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }

    #[test]
    fn password_hash_and_verify_roundtrip() {
        let password = "StrongPass123!";
        let hash = hash_password(password).unwrap();
        assert!(verify_password(password, &hash));
        assert!(!verify_password("WrongPass123!", &hash));
        assert!(!verify_password(password, "not-a-valid-hash"));
    }

    /// The boundary values of the password length constraint must be treated
    /// correctly: exactly MIN_PW_LEN passes, one below fails.
    #[test]
    fn password_strength_boundary_values() {
        // Exactly 12 characters with 3 character classes → accepted.
        assert!(validate_password_strength("Abcdefghi12!").is_ok()); // 12 chars

        // 11 characters → too short.
        assert!(validate_password_strength("Abcdefgh12!").is_err()); // 11 chars

        // Exactly 256 characters with 3 character classes → accepted.
        let exactly_256 = format!("Aa1!{}", "x".repeat(252));
        assert_eq!(exactly_256.len(), 256);
        assert!(validate_password_strength(&exactly_256).is_ok());

        // 257 characters → too long.
        let over_256 = format!("Aa1!{}", "x".repeat(253));
        assert_eq!(over_256.len(), 257);
        assert!(validate_password_strength(&over_256).is_err());
    }

    /// A password meeting exactly three of the four character classes must pass.
    /// All four classes must also pass.
    #[test]
    fn password_strength_three_and_four_classes_both_pass() {
        // Lower + Upper + Digit (3 classes, no symbol)
        assert!(validate_password_strength("SecurePass1234").is_ok());
        // Lower + Upper + Symbol (3 classes, no digit)
        assert!(validate_password_strength("SecurePasswd!!").is_ok());
        // Lower + Digit + Symbol (3 classes, no upper)
        assert!(validate_password_strength("securepass12!!").is_ok());
        // All four classes
        assert!(validate_password_strength("SecurePass12!!").is_ok());
    }

    /// A password with fewer than three character classes must be rejected
    /// regardless of length.
    #[test]
    fn password_strength_rejects_less_than_three_classes() {
        // Only lowercase + digit (2 classes)
        assert!(validate_password_strength("alllower12345678").is_err());
        // Only uppercase (1 class)
        assert!(validate_password_strength("ALLUPPERCASEONLY").is_err());
        // Only lowercase + uppercase (2 classes)
        assert!(validate_password_strength("OnlyLettersABCDE").is_err());
    }

    /// `argon2_instance` must return a valid Argon2id instance without panicking.
    #[test]
    fn argon2_instance_creates_valid_configuration() {
        // Simply ensure the function returns without panicking (the Params::new
        // call inside has `expect`, which would panic on invalid parameters).
        let instance = argon2_instance();
        // Verify it can actually hash a password (smoke test).
        use argon2::password_hash::PasswordHasher;
        assert!(instance.hash_password(b"test").is_ok());
    }

    /// `hash_password_async` / `verify_password_async` are async wrappers that
    /// offload Argon2 to a blocking thread. Verify the round-trip works correctly
    /// and that verifying against a wrong password returns false.
    #[tokio::test]
    async fn async_password_helpers_roundtrip() {
        let password = "AsyncPass123!".to_string();
        let hash = hash_password_async(password.clone()).await.unwrap();
        assert!(verify_password_async(password.clone(), hash.clone()).await);
        assert!(!verify_password_async("WrongAsyncPass1!".to_string(), hash).await);
        assert!(!verify_password_async(password, "not-a-valid-hash".to_string()).await);
    }
}
