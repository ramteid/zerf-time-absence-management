use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use reqwest::StatusCode;
use serde_json::json;
use zerf::repository::sessions::LoginLockout;
use zerf::time_calc::Days;

use crate::common::TestApp;
use crate::helpers::{
    absence_cat, admin_login, bootstrap_team_with_suffix, create_and_submit_entry, id,
    login_change_pw, reference_date, temp_pw,
};
use jiff::civil::Weekday;
use zerf::time_calc::ymd;
use zerf::time_calc::CalendarNumbers;

#[tokio::test]
async fn sessions_repository_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email":"repo-sessions@example.com",
                "first_name":"Repo",
                "last_name":"Sessions",
                "role":"employee",
                "weekly_hours":39,
                "start_date":"2024-01-01",
                "approver_ids":[1]
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    let user_id = id(&body);
    let _temp = temp_pw(&body);

    let sessions = zerf::repository::SessionDb::new(app.state.pool.clone());
    let since = Timestamp::now() - SignedDuration::from_hours(1);
    assert_eq!(
        sessions
            .count_recent_failures("repo-sessions@example.com", since)
            .await
            .expect("count failures"),
        0
    );

    let email = "repo-sessions@example.com";
    for client in ["203.0.113.1", "203.0.113.2"] {
        let lockout = sessions
            .start_login_attempt(email, client, since, 1, 10)
            .await
            .expect("start login attempt");
        assert_eq!(lockout, None, "first attempt from {client} goes ahead");
    }
    // The per-client limit (1 here) now stops the first client, and the
    // attempt it refuses is not recorded.
    assert_eq!(
        sessions
            .start_login_attempt(email, "203.0.113.1", since, 1, 10)
            .await
            .expect("start locked login attempt"),
        Some(LoginLockout::ThisClient)
    );
    assert_eq!(
        sessions
            .start_login_attempt(email, "203.0.113.3", since, 1, 2)
            .await
            .expect("start login attempt at the ceiling"),
        Some(LoginLockout::AllClients)
    );
    assert_eq!(
        sessions
            .count_recent_failures(email, since)
            .await
            .expect("count failures"),
        2
    );
    // Success clears that client's failures (avoid accumulating lockout after
    // a successful login) and leaves the other client's in place.
    sessions
        .record_successful_login(email, "203.0.113.1")
        .await
        .expect("record successful login");
    assert_eq!(
        sessions
            .count_recent_failures(email, since)
            .await
            .expect("count failures after success"),
        1
    );

    sessions
        .create("token-a", user_id, "csrf-a")
        .await
        .expect("create session a");
    sessions
        .create("token-b", user_id, "csrf-b")
        .await
        .expect("create session b");

    assert_eq!(
        sessions
            .get_user_id("token-a")
            .await
            .expect("session user")
            .expect("user id"),
        user_id
    );
    assert_eq!(
        sessions
            .get_csrf_token("token-a")
            .await
            .expect("csrf token")
            .expect("csrf"),
        "csrf-a"
    );
    let session_info = sessions
        .get_session_info("token-a")
        .await
        .expect("session info")
        .expect("session info row");
    assert_eq!(session_info.user_id, user_id);
    assert_eq!(session_info.csrf_token, "csrf-a");
    assert!(session_info.last_active_at >= session_info.created_at);

    sessions.touch("token-a").await.expect("touch session");
    sessions
        .delete_except(user_id, "token-a")
        .await
        .expect("delete except token-a");
    assert!(
        sessions
            .get_user_id("token-b")
            .await
            .expect("token-b lookup")
            .is_none(),
        "token-b should be removed by delete_except"
    );

    // Create and consume expired token first to hit explicit expired branch.
    let expired_hash = zerf::middleware::auth::hash_token("repo-expired-token");
    sessions
        .upsert_reset_token(
            &expired_hash,
            user_id,
            Timestamp::now() - SignedDuration::from_mins(1),
        )
        .await
        .expect("insert expired reset token");
    let expired_err = sessions
        .check_and_consume_expired_token(&expired_hash)
        .await
        .expect_err("expired token should error");
    assert!(
        expired_err.to_string().contains("reset_token_expired"),
        "expired branch should return reset_token_expired"
    );

    let old_hash =
        zerf::services::auth::hash_password("RepoCurrent!234").expect("hash old password");
    sqlx::query("UPDATE users SET password_hash=$1, must_change_password=TRUE WHERE id=$2")
        .bind(old_hash)
        .bind(user_id)
        .execute(&app.state.pool)
        .await
        .expect("seed user password state");

    sessions
        .create("token-c", user_id, "csrf-c")
        .await
        .expect("create session c");

    let reset_hash = zerf::middleware::auth::hash_token("repo-valid-token");
    let new_hash = zerf::services::auth::hash_password("RepoFresh!234").expect("hash new password");
    sessions
        .upsert_reset_token(
            &reset_hash,
            user_id,
            Timestamp::now() + SignedDuration::from_hours(1),
        )
        .await
        .expect("insert valid reset token");
    // A second, still-unused reset link for the same user (e.g. they clicked
    // "forgot password" twice). Migration 041 lets both coexist so the first
    // request doesn't get invalidated by the second — but consuming either
    // one must still retire *all* of that user's outstanding links, or the
    // other one could reset the password again later.
    let sibling_hash = zerf::middleware::auth::hash_token("repo-sibling-token");
    sessions
        .upsert_reset_token(
            &sibling_hash,
            user_id,
            Timestamp::now() + SignedDuration::from_hours(1),
        )
        .await
        .expect("insert sibling reset token");

    sessions
        .consume_reset_token_and_update_password_checked(&reset_hash, &new_hash, Some(&|_| false))
        .await
        .expect("consume valid token and update password");

    let sibling_still_valid: Option<i64> =
        sqlx::query_scalar("SELECT user_id FROM password_reset_tokens WHERE token_hash=$1")
            .bind(&sibling_hash)
            .fetch_optional(&app.state.pool)
            .await
            .expect("query sibling reset token");
    assert!(
        sibling_still_valid.is_none(),
        "consuming one reset token must invalidate every other outstanding \
         token for the same user, not just the one that was used"
    );

    let must_change: bool =
        sqlx::query_scalar("SELECT must_change_password FROM users WHERE id=$1")
            .bind(user_id)
            .fetch_one(&app.state.pool)
            .await
            .expect("load must_change_password");
    assert!(!must_change, "reset flow clears must_change_password");
    assert!(
        sessions
            .get_user_id("token-c")
            .await
            .expect("session lookup after reset")
            .is_none(),
        "password reset must revoke existing sessions"
    );

    sessions.record_reset_attempt("repo-reset-key").await;
    assert_eq!(
        sessions
            .count_reset_attempts(
                "repo-reset-key",
                Timestamp::now() - SignedDuration::from_hours(1)
            )
            .await,
        1
    );

    sessions.delete("token-a").await.expect("delete token-a");
    assert!(sessions
        .get_user_id("token-a")
        .await
        .expect("token-a lookup after delete")
        .is_none());

    sessions
        .create("token-d", user_id, "csrf-d")
        .await
        .expect("create session d");
    sessions
        .create("token-e", user_id, "csrf-e")
        .await
        .expect("create session e");
    let mut tx_conn = app
        .state
        .pool
        .acquire()
        .await
        .expect("acquire tx conn for sessions");
    zerf::repository::SessionDb::delete_except_tx(&mut tx_conn, user_id, "token-d")
        .await
        .expect("delete except tx");
    assert!(sessions
        .get_user_id("token-e")
        .await
        .expect("token-e lookup after delete_except_tx")
        .is_none());

    let reset_hash_two = zerf::middleware::auth::hash_token("repo-valid-token-two");
    sessions
        .upsert_reset_token(
            &reset_hash_two,
            user_id,
            Timestamp::now() + SignedDuration::from_hours(1),
        )
        .await
        .expect("insert second valid reset token");
    sessions
        .consume_reset_token_and_update_password(&reset_hash_two, &new_hash)
        .await
        .expect("consume token with public wrapper");

    sessions.cleanup_expired_sessions(0, 0).await;

    sqlx::query(
        "INSERT INTO login_attempts(email, success, attempted_at) VALUES ($1, FALSE, CURRENT_TIMESTAMP - INTERVAL '2 days')",
    )
    .bind("repo-cleanup@example.com")
    .execute(&app.state.pool)
    .await
    .expect("insert old login attempt");
    sessions.cleanup_login_attempts().await;

    sqlx::query(
        "INSERT INTO password_reset_tokens(token_hash, user_id, expires_at) VALUES ($1, $2, CURRENT_TIMESTAMP - INTERVAL '1 hour') ON CONFLICT (token_hash) DO UPDATE SET expires_at=EXCLUDED.expires_at",
    )
    .bind("expired-cleanup-token")
    .bind(user_id)
    .execute(&app.state.pool)
    .await
    .expect("insert expired reset token for cleanup");
    sessions.cleanup_reset_tokens().await;

    assert!(sessions
        .get_active_user_by_email("repo-sessions@example.com")
        .await
        .expect("active user lookup by email")
        .is_some());

    app.cleanup().await;
}

#[tokio::test]
async fn settings_and_metadata_repository_workflow() {
    let app = TestApp::spawn().await;

    let settings = zerf::repository::SettingsDb::new(app.state.pool.clone());
    assert_eq!(
        settings
            .load_setting("non_existing_key", "fallback")
            .await
            .expect("load default"),
        "fallback"
    );

    assert_eq!(
        settings
            .save_setting("ui_language", "de")
            .await
            .expect("save language"),
        "de"
    );
    assert_eq!(settings.load_ui_language_code().await, "de");

    settings
        .save_setting("smtp_enabled", "true")
        .await
        .expect("save smtp_enabled");
    settings
        .save_setting("smtp_host", "smtp.example.com")
        .await
        .expect("save smtp_host");
    settings
        .save_setting("smtp_from", "noreply@example.com")
        .await
        .expect("save smtp_from");
    settings
        .save_setting("smtp_port", "invalid")
        .await
        .expect("save smtp_port");
    settings
        .save_setting("smtp_username", "mailer")
        .await
        .expect("save smtp_username");
    settings
        .save_setting("smtp_password", "secret")
        .await
        .expect("save smtp_password");
    settings
        .save_setting("smtp_encryption", "tls")
        .await
        .expect("save smtp_encryption");

    let smtp = settings.load_smtp_config().await.expect("smtp config");
    assert_eq!(smtp.host, "smtp.example.com");
    assert_eq!(smtp.from, "noreply@example.com");
    assert_eq!(smtp.port, 587, "invalid numeric port falls back to 587");
    assert_eq!(smtp.username.as_deref(), Some("mailer"));
    assert_eq!(smtp.password.as_deref(), Some("secret"));
    assert_eq!(smtp.encryption, "tls");

    let mut conn = app.state.pool.acquire().await.expect("acquire connection");
    let tx_saved = zerf::repository::SettingsDb::save_setting_tx(
        &mut conn,
        "organization_name",
        "Repository Integration Org",
    )
    .await
    .expect("save setting in tx-style call");
    assert_eq!(tx_saved, "Repository Integration Org");
    assert_eq!(
        settings
            .get_raw("organization_name")
            .await
            .expect("get raw org")
            .as_deref(),
        Some("Repository Integration Org")
    );

    let metadata = zerf::repository::SystemMetadataDb::new(app.state.pool.clone());
    let max_version = metadata
        .max_successful_migration_version()
        .await
        .expect("max migration version");
    assert!(max_version > 0, "migrations should be present");
    assert!(metadata.users_exist().await.expect("users_exist"));

    metadata
        .record_runtime_metadata("create-a", "100", "runtime-a", "101")
        .await
        .expect("record runtime metadata first time");
    metadata
        .record_runtime_metadata("create-b", "200", "runtime-b", "201")
        .await
        .expect("record runtime metadata second time");

    let created_git: String = sqlx::query_scalar(
        "SELECT value FROM system_metadata WHERE key='database_created_git_commit'",
    )
    .fetch_one(&app.state.pool)
    .await
    .expect("created git key");
    let runtime_git: String =
        sqlx::query_scalar("SELECT value FROM system_metadata WHERE key='runtime_git_commit'")
            .fetch_one(&app.state.pool)
            .await
            .expect("runtime git key");
    assert_eq!(created_git, "create-a", "created keys are insert-only");
    assert_eq!(runtime_git, "runtime-b", "runtime keys are upserted");

    // Re-run db init against the existing migrated DB to exercise startup metadata path.
    let cfg = zerf::config::Config {
        database_url: app.state.cfg.database_url.clone(),
        app_version: app.state.cfg.app_version.clone(),
        git_commit: " repo-init-commit ".to_string(),
        bind: app.state.cfg.bind.clone(),
        static_dir: app.state.cfg.static_dir.clone(),
        public_url: app.state.cfg.public_url.clone(),
        allowed_origins: app.state.cfg.allowed_origins.clone(),
        secure_cookies: app.state.cfg.secure_cookies,
        enforce_origin: app.state.cfg.enforce_origin,
        enforce_csrf: app.state.cfg.enforce_csrf,
        trust_proxy: app.state.cfg.trust_proxy,
    };
    let _pool = zerf::db::init(&cfg).await.expect("db init should succeed");

    app.cleanup().await;
}

#[tokio::test]
async fn users_repository_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, _lead_pw, emp_id, emp_pw, monday_iso, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "repo-users").await;

    let users = zerf::repository::UserDb::new(app.state.pool.clone());
    let vacation_account_category_id = absence_cat(&app.state.pool, "vacation").await.id;
    assert!(users.count().await.expect("count users") >= 3);
    assert_eq!(users.count_active_admins().await.expect("count admins"), 1);

    let lead = users
        .find_by_email("lead-repo-users@example.com")
        .await
        .expect("find lead by email")
        .expect("lead exists");
    assert_eq!(lead.id, lead_id);
    assert!(lead.is_lead());
    assert!(!lead.is_admin());
    assert!(users
        .find_by_email("missing@example.com")
        .await
        .expect("find missing by email")
        .is_none());
    assert!(users
        .find_by_id_active(emp_id)
        .await
        .expect("find active")
        .is_some());
    assert!(users.find_all_ordered().await.expect("all ordered").len() >= 3);
    assert!(
        users
            .find_all_active_ordered()
            .await
            .expect("all active ordered")
            .len()
            >= 3
    );

    let lead_scope = users
        .find_for_approver(lead_id)
        .await
        .expect("find for approver");
    assert!(lead_scope.iter().any(|user| user.id == emp_id));
    assert!(lead_scope.iter().any(|user| user.id == lead_id));

    let lead_team = users
        .find_active_team_for_lead(lead_id)
        .await
        .expect("find team for lead");
    assert!(lead_team.iter().any(|user| user.id == emp_id));
    assert_eq!(
        users
            .count_active_direct_reports(lead_id)
            .await
            .expect("count active reports"),
        1
    );
    assert_eq!(
        users.get_active_flag(emp_id).await.expect("active flag"),
        Some(true)
    );
    assert_eq!(
        users
            .get_approver_info(lead_id)
            .await
            .expect("approver info"),
        Some(("team_lead".to_string(), true))
    );
    assert_eq!(
        users
            .get_id_role_active(emp_id)
            .await
            .expect("role active tuple"),
        Some((emp_id, "employee".to_string(), true))
    );
    assert!(users
        .is_direct_report(emp_id, lead_id)
        .await
        .expect("is direct report"));
    assert!(!users
        .is_direct_report(1, lead_id)
        .await
        .expect("admin not direct report"));
    assert_eq!(
        users.get_start_date(emp_id).await.expect("start date"),
        ymd(2024, 1, 1).unwrap()
    );
    assert!(users
        .check_email_available("lead-repo-users@example.com", None)
        .await
        .is_err());
    assert!(users
        .check_name_available("Lararepo-users", "Leadrepo-users", None)
        .await
        .is_err());

    let all_team_settings = users.team_settings_all().await.expect("all team settings");
    assert!(all_team_settings.iter().any(|row| row.0 == emp_id));
    let lead_team_settings = users
        .team_settings_for_lead(lead_id)
        .await
        .expect("lead team settings");
    assert_eq!(
        lead_team_settings.len(),
        1,
        "lead sees only one direct report"
    );

    let emp_client = login_change_pw(&app, "emp-repo-users@example.com", &emp_pw).await;
    let _ = create_and_submit_entry(&emp_client, &monday_iso, cat_id).await;

    let pending = users
        .pending_approvers_for_reminders()
        .await
        .expect("pending approver reminders");
    assert!(pending.iter().any(|row| row.0 == lead_id && row.1 > 0));

    users
        .update_allow_reopen(emp_id, true)
        .await
        .expect("update reopen policy");
    assert!(users
        .team_settings_for_lead(lead_id)
        .await
        .expect("team settings after update")
        .iter()
        .any(|row| row.0 == emp_id && row.5));
    assert!(users
        .is_active_direct_report(emp_id, lead_id)
        .await
        .expect("active direct report"));

    users
        .update_dark_mode(emp_id, true)
        .await
        .expect("update dark mode");
    assert!(
        users
            .find_by_id(emp_id)
            .await
            .expect("find emp")
            .unwrap()
            .dark_mode
    );

    let new_hash =
        zerf::services::auth::hash_password("RepoUserPass!234").expect("hash repo user password");
    users
        .update_password_self(emp_id, &new_hash)
        .await
        .expect("update password self");
    let stored_hash = users
        .get_password_hash(emp_id)
        .await
        .expect("get stored hash")
        .expect("hash exists");
    assert_eq!(stored_hash, new_hash);

    let account_year = reference_date().year_number();
    assert_eq!(
        users
            .effective_leave_account_days(emp_id, vacation_account_category_id, account_year)
            .await
            .expect("leave account falls back to the user's category-specific base days"),
        30
    );
    let mut entitlement_connection = app
        .state
        .pool
        .acquire()
        .await
        .expect("acquire leave-account connection");
    zerf::repository::UserDb::set_leave_account_year_days_tx(
        &mut entitlement_connection,
        emp_id,
        vacation_account_category_id,
        account_year,
        27,
    )
    .await
    .expect("set leave-account year override");
    drop(entitlement_connection);
    assert_eq!(
        users
            .effective_leave_account_days(emp_id, vacation_account_category_id, account_year)
            .await
            .expect("stored leave-account year override"),
        27
    );
    // A future year without an override uses the per-category base entitlement.
    let far_future_year = account_year + 5;
    assert_eq!(
        users
            .effective_leave_account_days(emp_id, vacation_account_category_id, far_future_year)
            .await
            .expect("leave-account base entitlement"),
        30
    );

    let vacation_definition = users
        .list_leave_account_definitions()
        .await
        .expect("list leave-account definitions")
        .into_iter()
        .find(|definition| definition.category_id == vacation_account_category_id)
        .expect("canonical vacation leave-account definition");
    assert_eq!(vacation_definition.default_days, 30);
    assert_eq!(vacation_definition.carryover_expiry, "03-31");

    let mut tx_conn = app
        .state
        .pool
        .acquire()
        .await
        .expect("acquire user tx conn");
    zerf::repository::UserDb::lock_user_graph_tx(&mut tx_conn)
        .await
        .expect("lock user graph tx");
    assert!(
        zerf::repository::UserDb::count_tx(&mut tx_conn)
            .await
            .expect("count users in tx")
            >= 3
    );
    let seeded_hash =
        zerf::services::auth::hash_password("RepoSeedAdmin!234").expect("hash seeded admin");
    let seeded_admin_id = zerf::repository::UserDb::create_initial_admin(
        &mut tx_conn,
        "repo-seeded-admin@example.com",
        &seeded_hash,
        "Repo",
        "SeededAdmin",
        ymd(2024, 1, 1).unwrap(),
        true,
    )
    .await
    .expect("create initial admin via repository");
    assert!(seeded_admin_id > 0);

    let update_missing = users.update_reopen_policy(9_999_999, true).await;
    assert!(
        update_missing.is_err(),
        "missing user update_reopen_policy should fail"
    );

    let missing_update_password =
        zerf::repository::UserDb::update_password(&mut tx_conn, 9_999_999, &seeded_hash, false)
            .await;
    assert!(
        missing_update_password.is_err(),
        "missing user update_password should fail"
    );

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email":"assistant-repo-users@example.com",
                "first_name":"Assist",
                "last_name":"Repo",
                "role":"assistant",
                "weekly_hours":0,
                "start_date":"2024-01-01",
                "approver_ids":[lead_id]
            }),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::OK,
        "create assistant for repository workflow"
    );
    let assistant_id = id(&body);

    let active_non_assistants = users
        .get_active_non_assistant_users()
        .await
        .expect("active non-assistant users");
    assert!(active_non_assistants.iter().any(|row| row.id == emp_id));
    assert!(!active_non_assistants
        .iter()
        .any(|row| row.id == assistant_id));

    let invalid_insert =
        zerf::repository::UserDb::insert_approver_tx(&mut tx_conn, emp_id, assistant_id).await;
    assert!(
        invalid_insert.is_err(),
        "assistant cannot be inserted as approver"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn time_entries_repository_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, _lead_pw, emp_id, _emp_pw, monday_iso, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "repo-time").await;
    let time_entries = zerf::repository::TimeEntryDb::new(app.state.pool.clone());
    let monday = Date::strptime("%Y-%m-%d", &monday_iso).unwrap();
    let tuesday = monday + Days::new(1);

    let monday_entry = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: monday,
                start_time: "08:00".to_string(),
                end_time: "12:00".to_string(),
                category_id: cat_id,
                comment: Some("repo monday".to_string()),
            },
        )
        .await
        .expect("create monday entry");
    let tuesday_entry = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: tuesday,
                start_time: "09:00".to_string(),
                end_time: "11:00".to_string(),
                category_id: cat_id,
                comment: Some("repo tuesday".to_string()),
            },
        )
        .await
        .expect("create tuesday entry");

    assert_eq!(
        time_entries
            .list_for_user(emp_id, Some(monday), Some(tuesday))
            .await
            .expect("list for user")
            .len(),
        2
    );
    assert!(
        time_entries
            .list_for_user(emp_id, None, None)
            .await
            .expect("list for user unfiltered")
            .len()
            >= 2
    );
    assert_eq!(
        time_entries
            .list_all(
                false,
                lead_id,
                Some(monday),
                Some(tuesday),
                Some(emp_id),
                Some("draft".to_string())
            )
            .await
            .expect("list all for lead")
            .len(),
        2
    );

    assert_eq!(
        time_entries
            .find_by_id(monday_entry.id)
            .await
            .expect("find by id")
            .id,
        monday_entry.id
    );
    assert!(time_entries
        .find_by_id_opt(999999)
        .await
        .expect("find by id opt")
        .is_none());
    assert_eq!(
        time_entries
            .get_user_id(monday_entry.id)
            .await
            .expect("get user id"),
        emp_id
    );
    assert_eq!(
        time_entries
            .get_date_for_entry(monday_entry.id)
            .await
            .expect("get date"),
        Some(monday)
    );
    assert!(time_entries
        .all_entries_owned_by_user(&[monday_entry.id, tuesday_entry.id], emp_id)
        .await
        .expect("owned by user"));
    assert!(!time_entries
        .all_entries_owned_by_user(&[monday_entry.id], lead_id)
        .await
        .expect("not owned by lead"));
    assert!(time_entries
        .all_entries_owned_by_user(&[], lead_id)
        .await
        .expect("empty owned list"));

    let updated = time_entries
        .update(
            tuesday_entry.id,
            emp_id,
            false,
            &zerf::repository::NewEntryData {
                entry_date: tuesday,
                start_time: "10:00".to_string(),
                end_time: "12:00".to_string(),
                category_id: cat_id,
                comment: Some("repo tuesday updated".to_string()),
            },
        )
        .await
        .expect("update draft entry");
    assert_eq!(updated.1.start_time, "10:00");

    let submitted_ids = time_entries
        .submit_batch(emp_id, &[monday_entry.id, tuesday_entry.id])
        .await
        .expect("submit batch");
    assert_eq!(submitted_ids.len(), 2);
    assert_eq!(
        time_entries
            .get_credited_submitted_dates_for_entries(emp_id, &[monday_entry.id, tuesday_entry.id])
            .await
            .expect("credited submitted dates")
            .len(),
        2
    );
    assert!(time_entries
        .get_credited_submitted_dates_for_entries(emp_id, &[])
        .await
        .expect("credited submitted empty ids")
        .is_empty());
    assert_eq!(
        time_entries
            .count_non_draft_in_week(emp_id, monday, monday + Days::new(6))
            .await
            .expect("non-draft in week"),
        2
    );

    let mut conn = app.state.pool.acquire().await.expect("acquire conn");
    assert!(
        zerf::repository::TimeEntryDb::check_direct_report_for_update(&mut conn, emp_id, lead_id)
            .await
            .expect("check direct report")
    );
    assert!(
        !zerf::repository::TimeEntryDb::check_direct_report_for_update(&mut conn, emp_id, emp_id)
            .await
            .expect("non-direct report should be false")
    );
    assert_eq!(
        zerf::repository::TimeEntryDb::find_by_id_for_update(&mut conn, monday_entry.id)
            .await
            .expect("find for update")
            .id,
        monday_entry.id
    );

    assert_eq!(
        time_entries
            .batch_approve(&[monday_entry.id], lead_id, false)
            .await
            .expect("batch approve")
            .len(),
        1
    );
    assert_eq!(
        time_entries
            .batch_approve(&[monday_entry.id], lead_id, false)
            .await
            .expect("batch approve already-approved entry")
            .len(),
        0
    );
    assert_eq!(
        time_entries
            .batch_reject(&[tuesday_entry.id], lead_id, false, "repo reject")
            .await
            .expect("batch reject")
            .len(),
        1
    );
    assert_eq!(
        time_entries
            .batch_reject(&[tuesday_entry.id], lead_id, false, "repo reject again")
            .await
            .expect("batch reject already-rejected entry")
            .len(),
        0
    );

    let non_draft_delete = time_entries.delete(monday_entry.id).await;
    assert!(non_draft_delete.is_err(), "non-draft delete should fail");

    let wrong_user_update = time_entries
        .update(
            tuesday_entry.id,
            lead_id,
            false,
            &zerf::repository::NewEntryData {
                entry_date: tuesday,
                start_time: "10:30".to_string(),
                end_time: "12:00".to_string(),
                category_id: cat_id,
                comment: Some("lead update should fail".to_string()),
            },
        )
        .await;
    assert!(
        wrong_user_update.is_err(),
        "non-owner non-admin update should fail"
    );

    let draft_to_delete = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: monday + Days::new(2),
                start_time: "08:00".to_string(),
                end_time: "09:00".to_string(),
                category_id: cat_id,
                comment: Some("delete me".to_string()),
            },
        )
        .await
        .expect("create draft to delete");
    assert_eq!(
        time_entries
            .delete(draft_to_delete.id)
            .await
            .expect("delete draft")
            .id,
        draft_to_delete.id
    );

    assert_eq!(
        time_entries
            .get_by_user_in_range(emp_id, monday, tuesday)
            .await
            .expect("by user in range")
            .len(),
        2
    );
    assert_eq!(
        time_entries
            .get_submitted_dates_in_range(emp_id, monday, tuesday)
            .await
            .expect("submitted dates in range")
            .len(),
        1,
        "approved entries still count as submitted days"
    );
    assert_eq!(
        time_entries
            .get_incomplete_dates_in_range(emp_id, monday, tuesday)
            .await
            .expect("incomplete dates")
            .len(),
        1,
        "rejected entries remain incomplete"
    );
    let monthly_stats = time_entries
        .get_monthly_submission_stats(emp_id, monday, tuesday)
        .await
        .expect("monthly submission stats");
    assert_eq!(monthly_stats.len(), 1);
    assert_eq!(monthly_stats[0].2, 2);
    assert_eq!(monthly_stats[0].3, 1);

    app.cleanup().await;
}

#[tokio::test]
async fn holidays_repository_workflow() {
    let app = TestApp::spawn().await;

    let holidays = zerf::repository::HolidayDb::new(app.state.pool.clone());
    let current_year = reference_date().year_number();
    assert_eq!(
        holidays
            .get_country_setting()
            .await
            .expect("country setting"),
        "DE"
    );
    assert_eq!(
        holidays.get_region_setting().await.expect("region setting"),
        "DE-BW"
    );
    assert!(
        holidays
            .count_auto_for_year(current_year)
            .await
            .expect("auto holiday count")
            > 0
    );
    assert!(!holidays
        .list_for_year(current_year)
        .await
        .expect("list holidays")
        .is_empty());

    let from = ymd(current_year, 1, 1).unwrap();
    let to = ymd(current_year, 12, 31).unwrap();
    assert!(!holidays
        .get_dates_in_range(from, to)
        .await
        .expect("holiday dates")
        .is_empty());
    assert!(!holidays
        .get_rows_in_range(from, to)
        .await
        .expect("holiday rows")
        .is_empty());

    let manual_date = ymd(current_year + 2, 12, 30).unwrap();
    holidays
        .create_manual(manual_date, "Repository Manual Holiday", false, None)
        .await
        .expect("create manual holiday");
    let created = holidays
        .list_for_year(current_year + 2)
        .await
        .expect("list future holidays");
    let manual_id = created
        .iter()
        .find(|row| row.holiday_date == manual_date)
        .expect("manual holiday exists")
        .id;
    holidays
        .delete(manual_id)
        .await
        .expect("delete manual holiday");

    let auto_year = current_year + 3;
    holidays
        .insert_auto_holidays(&[zerf::repository::PreparedHoliday {
            holiday_date: ymd(auto_year, 1, 2).unwrap(),
            name: "Repo Auto One".to_string(),
            local_name: "Repo Auto One".to_string(),
            year: auto_year,
        }])
        .await
        .expect("insert auto holidays");
    // The year before, which a later change of country must leave alone.
    holidays
        .insert_auto_holidays(&[zerf::repository::PreparedHoliday {
            holiday_date: ymd(auto_year - 1, 1, 2).unwrap(),
            name: "Repo Auto Earlier".to_string(),
            local_name: "Repo Auto Earlier".to_string(),
            year: auto_year - 1,
        }])
        .await
        .expect("insert an earlier auto holiday");
    assert_eq!(
        holidays
            .count_auto_for_year(auto_year)
            .await
            .expect("count repo auto"),
        1
    );

    holidays
        .replace_auto_holidays(
            auto_year,
            &[zerf::repository::PreparedHoliday {
                holiday_date: ymd(auto_year, 5, 1).unwrap(),
                name: "Repo Auto Replacement".to_string(),
                local_name: "Repo Auto Replacement".to_string(),
                year: auto_year,
            }],
        )
        .await
        .expect("replace auto holidays");
    let replaced = holidays
        .list_for_year(auto_year)
        .await
        .expect("list replaced auto holidays");
    assert_eq!(replaced.iter().filter(|row| row.is_auto).count(), 1);
    assert_eq!(replaced[0].name, "Repo Auto Replacement");
    assert_eq!(
        holidays
            .count_auto_for_year(auto_year - 1)
            .await
            .expect("count the earlier year"),
        1,
        "the years before the first replaced one keep their holidays"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn recurring_holidays_repository_workflow() {
    let app = TestApp::spawn().await;

    let holidays = zerf::repository::HolidayDb::new(app.state.pool.clone());
    let absences = zerf::repository::AbsenceDb::new(app.state.pool.clone());
    let reports = zerf::repository::ReportDb::new(app.state.pool.clone());
    let current_year = reference_date().year_number();

    // A recurring holiday with no end, defined on a date that is never a
    // real German public holiday (Heiligabend/Christmas Eve) so it can't
    // collide with an auto-imported Nager.Date row.
    let defining_date = ymd(current_year, 12, 24).unwrap();
    let recurring_id = holidays
        .create_manual(defining_date, "Recurring Test Holiday", true, None)
        .await
        .expect("create recurring holiday");

    let future_year = current_year + 5;
    let future_date = ymd(future_year, 12, 24).unwrap();

    let future_list = holidays
        .list_for_year(future_year)
        .await
        .expect("list future year");
    let projected = future_list
        .iter()
        .find(|h| h.holiday_date == future_date)
        .expect("recurring holiday must be projected into a future year");
    assert_eq!(
        projected.id, recurring_id,
        "the projected row must reuse the defining row's id, so deleting it \
         removes the whole series regardless of which year it was viewed from"
    );
    assert!(projected.recurring);

    let past_year = current_year - 5;
    assert!(
        !holidays
            .list_for_year(past_year)
            .await
            .expect("list past year")
            .iter()
            .any(|h| h.id == recurring_id),
        "a recurring holiday must not apply to years before it was defined"
    );

    let window_from = ymd(future_year, 12, 1).unwrap();
    let window_to = ymd(future_year, 12, 31).unwrap();
    assert!(holidays
        .get_dates_in_range(window_from, window_to)
        .await
        .expect("dates in range")
        .contains(&future_date));

    // The concrete proof the vacation-day-deduction path is fixed: it must
    // delegate to HolidayDb rather than running its own literal-date query.
    assert!(
        absences
            .holidays_set(window_from, window_to)
            .await
            .expect("absence holidays_set")
            .contains(&future_date),
        "AbsenceDb::holidays_set must respect recurring holidays"
    );

    // Same proof for the report-generation path.
    assert!(
        reports
            .holiday_set(window_from, window_to)
            .await
            .expect("report holiday_set")
            .contains(&future_date),
        "ReportDb::holiday_set must respect recurring holidays"
    );

    // A bounded recurring holiday: present through its end year, gone after.
    // August 20th is never near any moveable German holiday (Easter-linked
    // holidays fall between late March and late June at the latest), so this
    // can't collide with an auto-imported row in any year.
    let end_year = current_year + 3;
    let bounded_date = ymd(current_year, 8, 20).unwrap();
    holidays
        .create_manual(
            bounded_date,
            "Bounded Recurring Holiday",
            true,
            Some(end_year),
        )
        .await
        .expect("create bounded recurring holiday");

    let present_date = ymd(end_year, 8, 20).unwrap();
    assert!(
        holidays
            .list_for_year(end_year)
            .await
            .expect("list end year")
            .iter()
            .any(|h| h.holiday_date == present_date),
        "a bounded recurring holiday must still apply in its end year"
    );
    assert!(
        !holidays
            .list_for_year(end_year + 1)
            .await
            .expect("list year after end")
            .iter()
            .any(|h| h.name == "Bounded Recurring Holiday"),
        "a bounded recurring holiday must not apply after its end year"
    );

    // A recurring holiday defined on Feb 29 must not error, and must simply
    // not occur, when projected onto a non-leap year.
    let leap_year = (current_year..current_year + 8)
        .find(|y| ymd(*y, 2, 29).is_some())
        .expect("a leap year within range");
    let feb29 = ymd(leap_year, 2, 29).unwrap();
    holidays
        .create_manual(feb29, "Leap Day Holiday", true, None)
        .await
        .expect("create leap day recurring holiday");
    let non_leap_year = leap_year + 1;
    let non_leap_list = holidays
        .list_for_year(non_leap_year)
        .await
        .expect("list non-leap year");
    assert!(
        !non_leap_list.iter().any(|h| h.name == "Leap Day Holiday"),
        "a Feb 29 recurring holiday must not error or appear in a non-leap year"
    );

    // Deleting the one row removes the whole series, from every year's view.
    holidays
        .delete(recurring_id)
        .await
        .expect("delete recurring holiday");
    assert!(!holidays
        .list_for_year(current_year)
        .await
        .expect("list defining year after delete")
        .iter()
        .any(|h| h.id == recurring_id));
    assert!(
        !holidays
            .list_for_year(future_year)
            .await
            .expect("list future year after delete")
            .iter()
            .any(|h| h.id == recurring_id),
        "deleting a recurring holiday must remove it from every projected year too"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn absences_repository_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, _lead_pw, emp_id, _emp_pw, monday_iso, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "repo-absences").await;
    let absences = zerf::repository::AbsenceDb::new(app.state.pool.clone());
    let time_entries = zerf::repository::TimeEntryDb::new(app.state.pool.clone());
    let users = zerf::repository::UserDb::new(app.state.pool.clone());
    let monday = Date::strptime("%Y-%m-%d", &monday_iso).unwrap();
    let tuesday = monday + Days::new(1);
    let wednesday = monday + Days::new(2);
    let friday = monday + Days::new(4);

    // Pre-load category IDs used throughout this test.
    let vacation_cat = absence_cat(&app.state.pool, "vacation").await;
    let training_cat = absence_cat(&app.state.pool, "training").await;
    let sick_cat = absence_cat(&app.state.pool, "sick").await;
    let special_cat = absence_cat(&app.state.pool, "special_leave").await;

    let holidays = absences
        .holidays_set(monday, friday)
        .await
        .expect("holiday set");
    // Through the app's own leave calendar, not a second count written here:
    // this contract works Monday to Friday, so the week costs five days less
    // whatever public holidays fall in it.
    assert_eq!(
        zerf::services::absence_balance::counted_workdays_for_user(
            &app.state.pool,
            emp_id,
            &[(monday, friday)],
            monday,
            friday,
        )
        .await
        .expect("the leave days of that week")
        .len() as i32,
        (5 - holidays.len() as i32).max(0)
    );

    let requested = absences
        .create(
            emp_id,
            vacation_cat.id,
            vacation_cat.auto_approve_past,
            monday,
            tuesday,
            Some("repo requested absence"),
            "requested",
        )
        .await
        .expect("create requested absence");
    assert_eq!(
        absences
            .get_user_id(requested.id)
            .await
            .expect("absence user id"),
        emp_id
    );
    assert_eq!(
        absences
            .find_by_id(requested.id)
            .await
            .expect("find absence")
            .kind,
        "vacation"
    );
    assert_eq!(
        absences
            .list_for_user(emp_id, monday, friday)
            .await
            .expect("list for user")
            .len(),
        1
    );
    assert_eq!(
        absences
            .list_all(
                false,
                lead_id,
                Some(monday),
                Some(friday),
                Some("pending_review")
            )
            .await
            .expect("lead pending review list")
            .len(),
        1
    );
    assert_eq!(
        absences
            .list_all(true, lead_id, Some(monday), Some(friday), Some("requested"))
            .await
            .expect("admin requested list")
            .len(),
        1
    );

    assert_eq!(
        absences
            .calendar_scope_user_ids(lead_id, true, true)
            .await
            .expect("admin calendar scope"),
        None
    );
    let lead_scope = absences
        .calendar_scope_user_ids(lead_id, false, true)
        .await
        .expect("lead calendar scope")
        .expect("lead scoped ids");
    assert!(lead_scope.contains(&lead_id));
    assert!(lead_scope.contains(&emp_id));
    assert_eq!(
        absences
            .calendar_scope_user_ids(emp_id, false, false)
            .await
            .expect("employee calendar scope"),
        Some(vec![emp_id])
    );
    assert_eq!(
        absences
            .calendar_entries(monday, friday, Some(&[emp_id]))
            .await
            .expect("calendar entries")
            .len(),
        1
    );

    // Update via transaction (the old high-level `update` method was removed;
    // service layer owns the update flow).
    let before_kind = absences
        .find_by_id(requested.id)
        .await
        .expect("find absence before update")
        .kind
        .clone();
    let mut tx = absences.begin().await.expect("begin update tx");
    zerf::repository::AbsenceDb::update_fields_tx(
        &mut tx,
        zerf::repository::UpdateAbsenceRecord {
            absence_id: requested.id,
            category_id: training_cat.id,
            leave_account_category_id: None,
            start_date: monday,
            end_date: wednesday,
            comment: Some("repo updated absence"),
            new_status: "requested",
        },
    )
    .await
    .expect("update_fields_tx");
    tx.commit().await.expect("commit update tx");
    assert_eq!(before_kind, "vacation");
    assert_eq!(
        absences
            .find_by_id(requested.id)
            .await
            .expect("find absence after update")
            .kind,
        "training"
    );

    let mut conn = app
        .state
        .pool
        .acquire()
        .await
        .expect("acquire absence conn");
    assert!(
        zerf::repository::AbsenceDb::is_direct_report_for_update(&mut conn, emp_id, lead_id)
            .await
            .expect("absence direct report")
    );
    assert_eq!(
        zerf::repository::AbsenceDb::find_for_update(&mut conn, requested.id)
            .await
            .expect("find absence for update")
            .id,
        requested.id
    );
    assert_eq!(
        zerf::repository::AbsenceDb::approve_tx(&mut conn, requested.id, lead_id)
            .await
            .expect("approve requested absence"),
        1
    );
    assert_eq!(
        zerf::repository::AbsenceDb::request_cancellation_tx(&mut conn, requested.id)
            .await
            .expect("request cancellation"),
        1
    );
    assert_eq!(
        zerf::repository::AbsenceDb::reject_cancellation_tx(&mut conn, requested.id, lead_id)
            .await
            .expect("reject cancellation"),
        1
    );

    let mut approved_leave_account_transaction = absences
        .begin()
        .await
        .expect("begin approved leave-account transaction");
    let approved_vacation_id = zerf::repository::AbsenceDb::insert_tx(
        &mut approved_leave_account_transaction,
        zerf::repository::NewAbsenceRecord {
            user_id: emp_id,
            category_id: vacation_cat.id,
            leave_account_category_id: Some(vacation_cat.id),
            start_date: friday,
            end_date: friday,
            comment: Some("approved vacation"),
            initial_status: "approved",
        },
    )
    .await
    .expect("create approved leave-account absence");
    approved_leave_account_transaction
        .commit()
        .await
        .expect("commit approved leave-account absence");
    let approved_vacation = absences
        .find_by_id(approved_vacation_id)
        .await
        .expect("load approved leave-account absence");
    assert_eq!(
        absences
            .leave_account_absences_in_year(emp_id, vacation_cat.id, monday, friday)
            .await
            .expect("leave-account absences in year")
            .len(),
        1
    );
    assert_eq!(
        absences
            .approved_ranges_in_period(emp_id, monday, friday)
            .await
            .expect("approved ranges in period")
            .len(),
        2,
        "approved training and approved vacation are both included"
    );
    assert_eq!(
        absences
            .workdays_total_for_category(emp_id, vacation_cat.id, monday, friday)
            .await
            .expect("workdays total for vacation"),
        1.0
    );
    assert_eq!(
        absences
            .workdays_total_for_category_filtered(
                emp_id,
                training_cat.id,
                monday,
                friday,
                &["approved"]
            )
            .await
            .expect("filtered workdays total"),
        3.0
    );

    let sick_day = friday + Days::new(1);
    let draft_sick = absences
        .create(
            emp_id,
            sick_cat.id,
            sick_cat.auto_approve_past,
            sick_day,
            sick_day,
            Some("sick day"),
            "requested",
        )
        .await
        .expect("create sick absence");
    assert_eq!(
        absences
            .cancel(draft_sick.id, emp_id)
            .await
            .expect("cancel draft sick")
            .id,
        draft_sick.id
    );

    let requested_cancel = absences
        .create(
            emp_id,
            special_cat.id,
            special_cat.auto_approve_past,
            friday + Days::new(3),
            friday + Days::new(3),
            Some("cancel requested"),
            "requested",
        )
        .await
        .expect("create requested absence to cancel");
    let mut tx = absences.begin().await.expect("begin absence tx");
    zerf::repository::AbsenceDb::lock_user_scope_tx(&mut tx, emp_id)
        .await
        .expect("lock absence scope");
    zerf::repository::AbsenceDb::assert_no_overlap_tx(
        &mut tx,
        emp_id,
        friday + Days::new(4),
        friday + Days::new(4),
        None,
    )
    .await
    .expect("no overlap helper");
    let inserted_id = zerf::repository::AbsenceDb::insert_tx(
        &mut tx,
        zerf::repository::NewAbsenceRecord {
            user_id: emp_id,
            category_id: vacation_cat.id,
            leave_account_category_id: Some(vacation_cat.id),
            start_date: friday + Days::new(4),
            end_date: friday + Days::new(4),
            comment: Some("insert tx absence"),
            initial_status: "requested",
        },
    )
    .await
    .expect("insert tx absence");
    zerf::repository::AbsenceDb::update_fields_tx(
        &mut tx,
        zerf::repository::UpdateAbsenceRecord {
            absence_id: inserted_id,
            category_id: special_cat.id,
            leave_account_category_id: None,
            start_date: friday + Days::new(4),
            end_date: friday + Days::new(5),
            comment: Some("updated in tx"),
            new_status: "requested",
        },
    )
    .await
    .expect("update fields tx");
    zerf::repository::AbsenceDb::cancel_requested_tx(&mut tx, requested_cancel.id)
        .await
        .expect("cancel requested tx");
    let vacation_ranges = zerf::repository::AbsenceDb::leave_account_ranges_in_year_tx(
        &mut tx,
        emp_id,
        vacation_cat.id,
        monday,
        friday + Days::new(7),
        None,
    )
    .await
    .expect("leave-account ranges in year tx");
    assert_eq!(vacation_ranges.len(), 1);
    tx.commit().await.expect("commit absence tx");

    // Time-conflict is checked at approval, not at creation — requesting an absence
    // while logged time exists is now allowed. The approval path calls
    // ensure_no_time_conflict_tx and will reject.
    let non_sick_time_conflict_date = monday - Days::new(7);
    time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: non_sick_time_conflict_date,
                start_time: "08:00".to_string(),
                end_time: "09:00".to_string(),
                category_id: cat_id,
                comment: Some("time conflict seed".to_string()),
            },
        )
        .await
        .expect("create time entry for absence conflict");
    let _time_conflict_absence = absences
        .create(
            emp_id,
            vacation_cat.id,
            vacation_cat.auto_approve_past,
            non_sick_time_conflict_date,
            non_sick_time_conflict_date,
            Some("conflicting absence"),
            "requested",
        )
        .await
        .expect("absence creation allowed even with pre-existing time entry");

    sqlx::query(
        "INSERT INTO audit_log(user_id, action, table_name, record_id, before_data, after_data) \
         VALUES ($1, 'updated', 'absences', $2, '{\"status\":\"requested\"}', '{\"status\":\"approved\"}')",
    )
    .bind(lead_id)
    .bind(approved_vacation.id)
    .execute(&app.state.pool)
    .await
    .expect("insert absence audit log");
    assert!(zerf::repository::AbsenceDb::latest_update_before_data(
        &app.state.pool,
        approved_vacation.id
    )
    .await
    .expect("latest update before data")
    .expect("before data exists")
    .contains("requested"));
    let batch_before = zerf::repository::AbsenceDb::latest_update_before_data_batch(
        &app.state.pool,
        &[approved_vacation.id, requested.id],
    )
    .await
    .expect("latest update before batch");
    assert!(batch_before.contains_key(&approved_vacation.id));

    assert_eq!(
        vacation_cat.leave_account_carryover_expiry.as_deref(),
        Some("03-31"),
        "the canonical leave account owns its carryover expiry"
    );
    assert_eq!(
        users
            .effective_leave_account_days(emp_id, vacation_cat.id, 2032)
            .await
            .expect("default leave-account days"),
        30
    );
    sqlx::query(
        "INSERT INTO user_leave_account_year_overrides(user_id, category_id, year, days) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (user_id, category_id, year) DO UPDATE SET days=EXCLUDED.days",
    )
    .bind(emp_id)
    .bind(vacation_cat.id)
    .bind(2032)
    .bind(26_i64)
    .execute(&app.state.pool)
    .await
    .expect("seed leave-account year override");
    assert_eq!(
        users
            .effective_leave_account_days(emp_id, vacation_cat.id, 2032)
            .await
            .expect("overridden leave-account days"),
        26
    );

    app.cleanup().await;
}

#[tokio::test]
async fn time_entries_repository_validation_guards() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, _lead_pw, emp_id, _emp_pw, monday_iso, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "repo-time-guards").await;
    let time_entries = zerf::repository::TimeEntryDb::new(app.state.pool.clone());
    let absences = zerf::repository::AbsenceDb::new(app.state.pool.clone());

    let monday = Date::strptime("%Y-%m-%d", &monday_iso).unwrap();
    let next_day = monday + Days::new(1);

    let end_before_start = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: monday,
                start_time: "12:00".to_string(),
                end_time: "10:00".to_string(),
                category_id: cat_id,
                comment: Some("bad range".to_string()),
            },
        )
        .await;
    assert!(end_before_start.is_err());
    assert!(end_before_start
        .err()
        .unwrap()
        .to_string()
        .contains("after start"));

    let long_comment = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: monday,
                start_time: "08:00".to_string(),
                end_time: "09:00".to_string(),
                category_id: cat_id,
                comment: Some("x".repeat(2001)),
            },
        )
        .await;
    assert!(long_comment.is_err());
    assert!(long_comment
        .err()
        .unwrap()
        .to_string()
        .contains("Comment too long"));

    let unknown_category = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: monday,
                start_time: "08:00".to_string(),
                end_time: "09:00".to_string(),
                category_id: 999_999,
                comment: Some("unknown category".to_string()),
            },
        )
        .await;
    assert!(unknown_category.is_err());
    assert!(unknown_category
        .err()
        .unwrap()
        .to_string()
        .contains("Category not found"));

    let (status, created_category) = admin
        .post(
            "/api/v1/categories",
            &json!({"name":"Inactive Repo Cat","color":"#111111","counts_as_work":true,"active":true}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let inactive_cat_id = id(&created_category);
    let (status, _) = admin
        .put(
            &format!("/api/v1/categories/{inactive_cat_id}"),
            &json!({"name":"Inactive Repo Cat","color":"#111111","counts_as_work":true,"active":false}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let inactive_category = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: monday,
                start_time: "08:00".to_string(),
                end_time: "09:00".to_string(),
                category_id: inactive_cat_id,
                comment: Some("inactive category".to_string()),
            },
        )
        .await;
    assert!(inactive_category.is_err());
    assert!(inactive_category
        .err()
        .unwrap()
        .to_string()
        .contains("Category is inactive"));

    let future_date = reference_date() + Days::new(2);
    let future_entry = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: future_date,
                start_time: "08:00".to_string(),
                end_time: "09:00".to_string(),
                category_id: cat_id,
                comment: Some("future".to_string()),
            },
        )
        .await;
    assert!(future_entry.is_err());
    assert!(future_entry.err().unwrap().to_string().contains("future"));

    let base = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: monday,
                start_time: "08:00".to_string(),
                end_time: "12:00".to_string(),
                category_id: cat_id,
                comment: Some("base".to_string()),
            },
        )
        .await
        .expect("create base entry");

    let overlap = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: monday,
                start_time: "11:00".to_string(),
                end_time: "12:30".to_string(),
                category_id: cat_id,
                comment: Some("overlap".to_string()),
            },
        )
        .await;
    assert!(overlap.is_err());
    assert!(overlap.err().unwrap().to_string().contains("Overlap"));

    // No per-day hour cap exists: this pushes the day total to 14.5h and is
    // accepted. Zerf never validates entry length or a daily maximum.
    let second_long = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: monday,
                start_time: "12:30".to_string(),
                end_time: "23:00".to_string(),
                category_id: cat_id,
                comment: Some("long".to_string()),
            },
        )
        .await;
    assert!(
        second_long.is_ok(),
        "long entry accepted, no per-day hour cap"
    );

    let abs_cat = zerf::repository::AbsenceCategoryDb::new(app.state.pool.clone());
    let vacation_cat = abs_cat
        .find_by_slug("vacation")
        .await
        .expect("find vacation category")
        .expect("vacation category exists");
    absences
        .create(
            emp_id,
            vacation_cat.id,
            vacation_cat.auto_approve_past,
            next_day,
            next_day,
            Some("approved absence"),
            "approved",
        )
        .await
        .expect("create approved absence");
    let absence_conflict = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: next_day,
                start_time: "08:00".to_string(),
                end_time: "09:00".to_string(),
                category_id: cat_id,
                comment: Some("absence conflict".to_string()),
            },
        )
        .await;
    assert!(absence_conflict.is_err());
    assert!(absence_conflict
        .err()
        .unwrap()
        .to_string()
        .contains("day with an absence"));

    assert_eq!(
        time_entries
            .find_by_id(base.id)
            .await
            .expect("base still exists")
            .id,
        base.id
    );

    app.cleanup().await;
}

#[tokio::test]
async fn reports_repository_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, lead_pw, emp_id, emp_pw, monday_iso, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "repo-reports").await;
    let _lead = login_change_pw(&app, "lead-repo-reports@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-repo-reports@example.com", &emp_pw).await;

    let monday = Date::strptime("%Y-%m-%d", &monday_iso).unwrap();
    let tuesday = monday + Days::new(1);
    let wednesday = monday + Days::new(2);
    let report_db = zerf::repository::ReportDb::new(app.state.pool.clone());

    let entry_id = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
    let (_st, _body) = admin
        .put(
            &format!("/api/v1/time-entries/{entry_id}"),
            &json!({
                "entry_date": monday_iso,
                "start_time": "08:00",
                "end_time": "10:00",
                "category_id": cat_id,
                "comment": "report baseline"
            }),
        )
        .await;

    let (st, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": tuesday.strftime("%Y-%m-%d").to_string(),
                "start_time": "10:00",
                "end_time": "11:00",
                "category_id": cat_id,
                "comment": "report draft"
            }),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::OK,
        "create draft entry for report repository"
    );
    let draft_id = id(&body);

    assert!(report_db
        .is_direct_report(emp_id, lead_id)
        .await
        .expect("is direct report"));
    assert!(!report_db
        .is_direct_report(1, lead_id)
        .await
        .expect("admin subject is not lead direct report"));

    assert!(!report_db
        .time_entry_rows(emp_id, monday, tuesday)
        .await
        .expect("time entry rows")
        .is_empty());

    let vacation_cat_r = absence_cat(&app.state.pool, "vacation").await;
    let absences = zerf::repository::AbsenceDb::new(app.state.pool.clone());
    absences
        .create(
            emp_id,
            vacation_cat_r.id,
            vacation_cat_r.auto_approve_past,
            wednesday,
            wednesday,
            Some("repo report absence"),
            "approved",
        )
        .await
        .expect("create approved absence for reports");

    assert_eq!(
        report_db
            .approved_absence_rows(emp_id, monday, wednesday)
            .await
            .expect("approved absence rows")
            .len(),
        1
    );

    let _ = report_db
        .holiday_rows(monday, tuesday)
        .await
        .expect("holiday rows");
    let _ = report_db
        .holiday_set(monday, tuesday)
        .await
        .expect("holiday set");

    let submitted_dates = report_db
        .submitted_dates_in_range(emp_id, monday, tuesday)
        .await
        .expect("submitted dates");
    assert!(submitted_dates.contains(&monday));

    let incomplete_dates = report_db
        .incomplete_dates_in_range(emp_id, monday, tuesday)
        .await
        .expect("incomplete dates");
    assert!(incomplete_dates.contains(&tuesday));

    assert!(report_db
        .has_pending_submitted_entries_in_range(emp_id, monday, monday)
        .await
        .expect("pending submitted entries"));

    assert_eq!(
        report_db
            .absence_ranges_in_period(emp_id, monday, wednesday)
            .await
            .expect("absence ranges")
            .len(),
        1
    );

    assert!(
        report_db
            .active_team_members(1, true)
            .await
            .expect("active team members admin")
            .len()
            >= 2
    );
    assert!(report_db
        .active_team_members(lead_id, false)
        .await
        .expect("active team members lead")
        .iter()
        .any(|u| u.id == emp_id));

    let _ = report_db
        .user_start_date(emp_id)
        .await
        .expect("user start date");
    let _ = report_db
        .flextime_entries(emp_id, monday, tuesday)
        .await
        .expect("flextime entries");
    let _ = report_db
        .category_entries_for_user(emp_id, monday, tuesday)
        .await
        .expect("category entries for user");

    assert!(
        report_db
            .team_category_members(1, true, tuesday)
            .await
            .expect("team category members admin")
            .len()
            >= 2
    );
    assert!(report_db
        .team_category_members(lead_id, false, tuesday)
        .await
        .expect("team category members lead")
        .iter()
        .any(|(uid, _, _)| *uid == emp_id));
    // The team was set up with a 2024-01-01 start: a period ending before it
    // lists nobody of theirs.
    let before_anybody_started = ymd(2023, 12, 31).unwrap();
    assert!(!report_db
        .team_category_members(lead_id, false, before_anybody_started)
        .await
        .expect("team category members before the start")
        .iter()
        .any(|(uid, _, _)| *uid == emp_id || *uid == lead_id));

    let target_scope = report_db
        .category_rows_for_scope(lead_id, false, Some(emp_id), monday, tuesday)
        .await
        .expect("category rows for explicit target");
    assert!(!target_scope.is_empty());

    let admin_scope = report_db
        .category_rows_for_scope(1, true, None, monday, tuesday)
        .await
        .expect("category rows for admin scope");
    assert!(!admin_scope.is_empty());

    let lead_scope = report_db
        .category_rows_for_scope(lead_id, false, None, monday, tuesday)
        .await
        .expect("category rows for lead scope");
    assert!(!lead_scope.is_empty());

    let _ = report_db
        .team_category_entry_rows(1, true, monday, tuesday)
        .await
        .expect("team category entry rows admin");
    let _ = report_db
        .team_category_entry_rows(lead_id, false, monday, tuesday)
        .await
        .expect("team category entry rows lead");

    let deleted = zerf::repository::TimeEntryDb::new(app.state.pool.clone())
        .delete(draft_id)
        .await
        .expect("delete created draft entry");
    assert_eq!(deleted.id, draft_id);

    app.cleanup().await;
}

/// Directly exercises all `NotificationDb` methods including idempotency,
/// cleanup, and the broadcast/subscribe channel — ensuring repository-layer
/// paths are covered independently of the HTTP handler stack.
#[tokio::test]
async fn notifications_repository_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;

    // Create a user to receive notifications.
    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email":"notif-repo@example.com",
                "first_name":"Notif",
                "last_name":"Repo",
                "role":"employee",
                "weekly_hours":39,
                "start_date":"2024-01-01",
                "approver_ids":[1]
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    let user_id = id(&body);

    let notifications = zerf::repository::NotificationDb::new(
        app.state.pool.clone(),
        zerf::repository::new_broadcaster(),
    );

    // Subscribe to the broadcast channel before inserting so we can verify it fires.
    let mut rx = notifications.subscribe();

    notifications
        .insert(user_id, "test_kind", "Test Title", "Test body", None, None)
        .await
        .expect("insert notification");

    // Broadcast must fire when a notification is inserted.
    let signal = rx.try_recv().expect("broadcast signal after insert");
    assert_eq!(signal.user_id, user_id);

    // List and verify unread count.
    let list = notifications
        .list_for_user(user_id)
        .await
        .expect("list for user");
    assert_eq!(list.len(), 1);
    let notif_id = list[0].id;
    assert_eq!(list[0].kind, "test_kind");
    assert!(!list[0].is_read);

    let unread = notifications
        .count_unread(user_id)
        .await
        .expect("count unread");
    assert_eq!(unread, 1);

    // mark_read marks a single notification and returns the affected row count.
    let affected = notifications
        .mark_read(notif_id, user_id)
        .await
        .expect("mark read");
    assert_eq!(affected, 1);
    assert_eq!(
        notifications
            .count_unread(user_id)
            .await
            .expect("after mark read"),
        0
    );

    // Marking an already-read notification returns 1 (the row still matches).
    let again = notifications
        .mark_read(notif_id, user_id)
        .await
        .expect("mark read again");
    assert_eq!(again, 1);

    // Insert a second notification; mark_all_read should clear it.
    notifications
        .insert(
            user_id,
            "second_kind",
            "Second",
            "body2",
            Some("time_entries"),
            Some(42),
        )
        .await
        .expect("insert second");
    let all_read = notifications
        .mark_all_read(user_id)
        .await
        .expect("mark all read");
    assert!(all_read >= 1);
    assert_eq!(
        notifications
            .count_unread(user_id)
            .await
            .expect("after mark_all_read"),
        0
    );

    // insert_idempotent_with_dedupe_key uses an explicit dedupe key.
    let key_first = notifications
        .insert_idempotent_with_dedupe_key(
            user_id,
            "dedup_kind",
            "Dedup Title",
            "dedup body",
            None,
            None,
            Some("dedup-key-1"),
        )
        .await
        .expect("idempotent dedup first");
    assert!(key_first, "first dedup-key insert should return true");
    let key_second = notifications
        .insert_idempotent_with_dedupe_key(
            user_id,
            "dedup_kind",
            "Dedup Title",
            "dedup body",
            None,
            None,
            Some("dedup-key-1"),
        )
        .await
        .expect("idempotent dedup second");
    assert!(!key_second, "duplicate dedup-key insert must return false");

    let system_first = notifications
        .upsert_system_error(
            user_id,
            "system_error",
            "upload-failure",
            "Old upload failure",
            "detail",
        )
        .await
        .expect("insert first system error");
    assert!(system_first, "first system error upsert inserts a row");
    let system_same = notifications
        .upsert_system_error(
            user_id,
            "system_error",
            "upload-failure",
            "Old upload failure",
            "detail",
        )
        .await
        .expect("upsert same unread system error");
    assert!(!system_same, "same unread system error should stay deduped");
    let system_changed = notifications
        .upsert_system_error(
            user_id,
            "system_error",
            "upload-failure",
            "New upload failure",
            "detail",
        )
        .await
        .expect("upsert changed unread system error");
    assert!(
        system_changed,
        "changed system error title must refresh the unread notification"
    );

    // get_user_email returns the user's display info for email sending.
    let email_info = notifications
        .get_user_email(user_id)
        .await
        .expect("get_user_email must return Some for active user");
    assert_eq!(email_info.0, "notif-repo@example.com");
    assert_eq!(email_info.1, "Notif");
    assert_eq!(email_info.2, "Repo");

    // get_user_email for a non-existent id must return None.
    assert!(
        notifications.get_user_email(999_999).await.is_none(),
        "get_user_email must return None for unknown user"
    );

    // cleanup_old must complete without panicking; row count is not asserted
    // since notifications were just created and are well within the 90-day window.
    notifications.cleanup_old().await;

    // Seed old notification row directly so cleanup_old removes it.
    sqlx::query(
        "INSERT INTO notifications(user_id,kind,title,body,created_at) \
         VALUES ($1,'old_kind','Old','old body', CURRENT_TIMESTAMP - INTERVAL '91 days')",
    )
    .bind(user_id)
    .execute(&app.state.pool)
    .await
    .expect("insert old notification");
    let before_count = notifications
        .list_for_user(user_id)
        .await
        .expect("count before cleanup")
        .len();
    notifications.cleanup_old().await;
    let after_count = notifications
        .list_for_user(user_id)
        .await
        .expect("count after cleanup")
        .len();
    assert!(
        after_count < before_count,
        "cleanup_old must remove notifications older than 90 days"
    );

    // delete_all removes every notification for the user.
    let deleted = notifications.delete_all(user_id).await.expect("delete all");
    assert!(deleted > 0);
    assert!(notifications
        .list_for_user(user_id)
        .await
        .expect("empty after delete")
        .is_empty());

    app.cleanup().await;
}

/// Directly exercises `ReopenRequestDb` query and mutation methods that are
/// not fully covered by the HTTP-layer integration tests (list variants, direct
/// field lookups, access-check error branches).
#[tokio::test]
async fn reopen_requests_repository_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, lead_pw, emp_id, _emp_pw, monday_iso, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "rr-repo").await;
    let lead = login_change_pw(&app, "lead-rr-repo@example.com", &lead_pw).await;

    let monday = Date::strptime("%Y-%m-%d", &monday_iso).unwrap();
    let week_end = monday + Days::new(6);

    let reopen_requests = zerf::repository::ReopenRequestDb::new(app.state.pool.clone());

    // Create a time entry via the repository, submit it, then have the lead
    // approve it. The week must end up APPROVED (not merely submitted) for a
    // manual reopen request to be meaningful: a week that still has submitted
    // entries is auto-reopenable, so list_pending_admin / list_pending_for_lead
    // deliberately hide reopen requests for such weeks. Approving here sets up
    // the realistic "reopen an already-approved week" scenario the pending-list
    // assertions below exercise.
    let time_entries = zerf::repository::TimeEntryDb::new(app.state.pool.clone());
    let entry = time_entries
        .create(
            emp_id,
            &zerf::repository::NewEntryData {
                entry_date: monday,
                start_time: "08:00".to_string(),
                end_time: "12:00".to_string(),
                category_id: cat_id,
                comment: Some("rr repo test entry".to_string()),
            },
        )
        .await
        .expect("create entry for reopen repo test");
    time_entries
        .submit_batch(emp_id, &[entry.id])
        .await
        .expect("submit entry for reopen repo test");
    let (st, _) = lead
        .post(
            "/api/v1/time-entries/batch-approve",
            &json!({"ids": [entry.id]}),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::OK,
        "lead approves entry for reopen repo test"
    );

    // count_reopenable_entries returns the rows that can actually be reset by reopen.
    let non_draft = reopen_requests
        .count_reopenable_entries(emp_id, monday, week_end)
        .await
        .expect("count reopenable entries");
    assert_eq!(non_draft, 1, "one approved entry in the week");

    // get_user_full_name returns formatted name from the users table.
    let full_name = reopen_requests
        .get_user_full_name(emp_id)
        .await
        .expect("get user full name");
    assert!(
        full_name.contains("Emilrr-repo"),
        "full name contains first name"
    );

    // insert_pending creates a reopen request in 'pending' status.
    let (req_id, _created_at) = reopen_requests
        .insert_pending(emp_id, monday, "need to correct an entry")
        .await
        .expect("insert pending reopen request");
    assert!(req_id > 0);

    // find_pending_request_id returns the id of the pending request.
    let found = reopen_requests
        .find_pending_request_id(emp_id, monday)
        .await
        .expect("find pending request id")
        .expect("request id should be Some");
    assert_eq!(found, req_id);

    // list_mine returns the request for the employee.
    let mine = reopen_requests.list_mine(emp_id).await.expect("list mine");
    assert!(mine.iter().any(|r| r.id == req_id));

    // list_pending_admin returns all pending requests (admin view).
    let pending_admin = reopen_requests
        .list_pending_admin()
        .await
        .expect("list pending admin");
    assert!(pending_admin.iter().any(|r| r.id == req_id));

    // list_pending_for_lead returns the request visible to the assigned lead.
    let pending_lead = reopen_requests
        .list_pending_for_lead(lead_id)
        .await
        .expect("list pending for lead");
    assert!(
        pending_lead.iter().any(|r| r.id == req_id),
        "lead should see the pending request"
    );

    // find_by_id returns the request.
    let found_by_id = reopen_requests
        .find_by_id(req_id)
        .await
        .expect("find by id");
    assert_eq!(found_by_id.status, "pending");

    // approve_with_access_check by lead: must succeed because the lead is
    // the assigned approver for the employee.
    let (approved_req, affected) = reopen_requests
        .approve_with_access_check(req_id, lead_id, false)
        .await
        .expect("lead approve reopen request");
    assert_eq!(approved_req.id, req_id);
    assert_eq!(affected.len(), 1, "one entry reopened");

    // After approval the pending queue must be empty for this request.
    assert!(
        reopen_requests
            .find_pending_request_id(emp_id, monday)
            .await
            .expect("find after approve")
            .is_none(),
        "no pending request after approval"
    );

    // Re-submit the reopened entry via the repository to set up the rejection scenario.
    // Using the repository directly because only the entry owner can call the submit
    // endpoint, and this test has no employee session.
    time_entries
        .submit_batch(emp_id, &[entry.id])
        .await
        .expect("re-submit entry for rejection test");

    let (req2_id, _) = reopen_requests
        .insert_pending(emp_id, monday, "second request for rejection")
        .await
        .expect("insert second pending request");

    // reject_with_access_check by lead: must succeed.
    let rejected_req = reopen_requests
        .reject_with_access_check(req2_id, lead_id, false, "not needed")
        .await
        .expect("lead reject reopen request");
    assert_eq!(rejected_req.id, req2_id);

    app.cleanup().await;
}

/// Directly exercises `CategoryDb` methods that are only called indirectly
/// through the service layer in other integration tests.
#[tokio::test]
async fn categories_repository_workflow() {
    let app = TestApp::spawn().await;

    let categories = zerf::repository::CategoryDb::new(app.state.pool.clone());

    // list_active and list_all both return the seed categories.
    let active = categories.list_active().await.expect("list_active");
    assert!(!active.is_empty(), "seed categories must exist");
    let all = categories.list_all().await.expect("list_all");
    assert!(all.len() >= active.len());

    // find_by_id returns the category; find on unknown id returns None.
    let first_id = active[0].id;
    let found = categories.find_by_id(first_id).await.expect("find_by_id");
    assert_eq!(found.expect("category exists").id, first_id);
    assert!(
        categories
            .find_by_id(999_999)
            .await
            .expect("find unknown")
            .is_none(),
        "missing category must return None"
    );

    // get_active_flag returns the active status; unknown id returns None.
    let flag = categories
        .get_active_flag(first_id)
        .await
        .expect("get_active_flag");
    assert_eq!(flag, Some(true));
    assert!(categories
        .get_active_flag(999_999)
        .await
        .expect("missing flag")
        .is_none());

    // Create a new category and verify its id is returned.
    let new_id = categories
        .create(
            "Repo Test Cat",
            Some("Used in repo test"),
            "#aabbcc",
            99,
            false,
        )
        .await
        .expect("create category");
    assert!(new_id > 0);

    // Duplicate name must be rejected with a Conflict error.
    let dup = categories
        .create("Repo Test Cat", None, "#112233", 100, true)
        .await;
    assert!(dup.is_err(), "duplicate name must be rejected");

    // update modifies name and active flag.
    categories
        .update(
            new_id,
            Some("Repo Updated Cat".to_string()),
            None,
            None,
            None,
            None,
            Some(false),
        )
        .await
        .expect("update category");
    let updated = categories
        .find_by_id(new_id)
        .await
        .expect("find updated")
        .expect("exists");
    assert_eq!(updated.name, "Repo Updated Cat");
    assert!(!updated.active);

    // update on a missing id must return NotFound.
    let missing_update = categories
        .update(
            999_999,
            Some("Ghost".to_string()),
            None,
            None,
            None,
            None,
            None,
        )
        .await;
    assert!(
        missing_update.is_err(),
        "update on missing category must fail"
    );

    app.cleanup().await;
}

/// The dated working-weekday history: what the database keeps, what it refuses,
/// and the property the whole design exists for — recording a later change must
/// leave every earlier week reading exactly as it did.
#[tokio::test]
async fn work_schedule_history_repository_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "schedule@example.com",
                "first_name": "Wanda", "last_name": "Woche",
                "role": "employee", "weekly_hours": 23.4,
                "workdays_per_week": 4,
                "start_date": "2026-07-01",
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create user: {body}");
    let user_id = id(&body);
    let schedules = &app.state.db.work_schedules;

    // Creating somebody with a work target records their starting pattern in
    // the same transaction as the user row (migration 048 does the same for the
    // roster that already existed when it ran).
    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(rows.len(), 1, "one starting pattern: {rows:?}");
    assert_eq!(rows[0].valid_from, ymd(2026, 7, 1).unwrap());
    assert_eq!(
        rows[0].weekdays,
        vec![1, 2, 3, 4],
        "the first four weekdays"
    );

    // Correcting a guessed pattern replaces that date's row rather than adding
    // a second one, because nothing about the person's schedule changed.
    schedules
        .set_for_user(user_id, ymd(2026, 7, 1).unwrap(), &[5, 3, 2, 4, 4], Some(1))
        .await
        .expect("correct the pattern");
    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(rows.len(), 1, "a correction does not add a row");
    assert_eq!(
        rows[0].weekdays,
        vec![2, 3, 4, 5],
        "sorted and de-duplicated on write"
    );

    // A real change carries the date it takes effect.
    schedules
        .set_for_user(user_id, ymd(2027, 3, 1).unwrap(), &[1, 2, 3, 4], Some(1))
        .await
        .expect("record a change");
    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(rows.len(), 2, "the earlier pattern stays on the record");

    // And the timeline answers each week with the pattern it was worked under.
    let history = schedules
        .history_for_user(user_id, 4)
        .await
        .expect("history");
    let before = history.on(ymd(2027, 1, 4).unwrap());
    let after = history.on(ymd(2027, 3, 1).unwrap());
    assert!(
        !before.covers(ymd(2027, 1, 4).unwrap()),
        "Monday was not worked before the change"
    );
    assert!(
        after.covers(ymd(2027, 3, 1).unwrap()),
        "Monday is worked after it"
    );

    // A person with no recorded pattern falls back to the old count.
    let assistant_history = schedules
        .history_for_user(9_999_999, 7)
        .await
        .expect("history");
    assert!(assistant_history.is_empty());
    assert!(!assistant_history
        .on(ymd(2026, 7, 1).unwrap())
        .has_fixed_days());

    // What the database refuses.
    for (label, days) in [
        ("an empty pattern", vec![]),
        ("Saturday", vec![6i16]),
        ("Sunday", vec![7i16]),
        ("weekday zero", vec![0i16]),
        ("a real day beside a refused one", vec![1i16, 6]),
    ] {
        let result = schedules
            .set_for_user(user_id, ymd(2028, 1, 3).unwrap(), &days, None)
            .await;
        assert!(result.is_err(), "{label} must be refused");
    }

    // Withdrawing a later change removes that row and leaves the rest.
    let removed = schedules
        .delete_change(user_id, ymd(2027, 3, 1).unwrap())
        .await
        .expect("withdraw the change");
    assert_eq!(removed, 1);
    assert_eq!(
        schedules.list_for_user(user_id).await.expect("list").len(),
        1
    );

    // The starting pattern cannot be withdrawn, whatever a caller asks. Leaving
    // somebody with no working days recorded would send every calculation for
    // them back to the old spread over Monday to Friday, so the statement
    // itself refuses rather than relying on anyone to check first.
    let removed = schedules
        .delete_change(user_id, ymd(2026, 7, 1).unwrap())
        .await
        .expect("no error, simply nothing removed");
    assert_eq!(removed, 0, "the starting pattern stays");
    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(rows.len(), 1, "the contract is still covered: {rows:?}");
    assert_eq!(rows[0].weekdays, vec![2, 3, 4, 5], "and unchanged");

    // A wrong starting pattern is corrected by writing its date again.
    schedules
        .set_for_user(user_id, ymd(2026, 7, 1).unwrap(), &[1, 2, 3, 4], Some(1))
        .await
        .expect("correct the starting pattern");
    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(rows.len(), 1, "correcting is not adding");
    assert_eq!(rows[0].weekdays, vec![1, 2, 3, 4]);

    app.cleanup().await;
}

/// Gaining a work target after the fact must not leave somebody without a
/// pattern of working days. Two paths reach that state, and both are covered
/// here: switching time tracking on for an admin account, and promoting an
/// assistant. A start date moved earlier is covered too.
#[tokio::test]
async fn a_user_who_gains_a_work_target_gains_a_pattern() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let schedules = &app.state.db.work_schedules;

    // An admin account without time tracking starts with no pattern.
    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "pureadmin@example.com",
                "first_name": "Paula", "last_name": "Pur",
                "role": "admin", "weekly_hours": 0,
                "start_date": "2026-07-01",
                "tracks_time": false,
                "approver_ids": [],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create pure admin: {body}");
    let admin_id = id(&body);
    assert!(
        schedules
            .list_for_user(admin_id)
            .await
            .expect("list")
            .is_empty(),
        "no time tracking, no pattern"
    );

    // Switching time tracking on gives them one.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{admin_id}"),
            &json!({"tracks_time": true, "weekly_hours": 40, "workdays_per_week": 5}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "enable time tracking: {body}");
    let rows = schedules.list_for_user(admin_id).await.expect("list");
    assert_eq!(
        rows.len(),
        1,
        "enabling tracking records a pattern: {rows:?}"
    );
    assert_eq!(rows[0].weekdays, vec![1, 2, 3, 4, 5]);

    // An assistant has none, and gains one on promotion.
    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "promoted@example.com",
                "first_name": "Aaron", "last_name": "Aushilfe",
                "role": "assistant", "weekly_hours": 0,
                "start_date": "2026-07-01",
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create assistant: {body}");
    let promoted_id = id(&body);
    assert!(
        schedules
            .list_for_user(promoted_id)
            .await
            .expect("list")
            .is_empty(),
        "an assistant has no pattern"
    );
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{promoted_id}"),
            &json!({"role": "employee", "weekly_hours": 23.4, "workdays_per_week": 4}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "promote: {body}");
    let rows = schedules.list_for_user(promoted_id).await.expect("list");
    assert_eq!(rows.len(), 1, "promotion records a pattern: {rows:?}");
    assert_eq!(rows[0].weekdays, vec![1, 2, 3, 4]);

    // Moving a contract start earlier pulls the oldest pattern back with it,
    // so no employed day is left without one.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{promoted_id}"),
            &json!({"start_date": "2026-05-04"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "move the start date earlier: {body}");
    let rows = schedules.list_for_user(promoted_id).await.expect("list");
    assert_eq!(rows.len(), 1, "extending is not a change of pattern");
    assert_eq!(rows[0].valid_from, ymd(2026, 5, 4).unwrap());

    app.cleanup().await;
}

/// Restoring an archived contract must leave no employed day without a pattern
/// of working days, and must not invent a change that never happened.
#[tokio::test]
async fn restoring_a_contract_keeps_its_working_days_covered() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let schedules = &app.state.db.work_schedules;

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "archived@example.com",
                "first_name": "Rita", "last_name": "Rueck",
                "role": "employee", "weekly_hours": 23.4,
                "workdays_per_week": 4,
                "start_date": "2026-07-01",
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = id(&body);

    // Give them the days they really work, as an admin would.
    schedules
        .set_for_user(user_id, ymd(2026, 7, 1).unwrap(), &[2, 3, 4, 5], Some(1))
        .await
        .expect("record the real days");

    let (st, body) = admin
        .post(&format!("/api/v1/users/{user_id}/archive"), &json!({}))
        .await;
    assert_eq!(st, StatusCode::OK, "archive: {body}");

    // Restored with an earlier start date: the pattern must reach back to it,
    // and must still say Tuesday to Friday.
    let (st, body) = admin
        .post(
            &format!("/api/v1/users/{user_id}/restore"),
            &json!({"start_date": "2026-05-04", "approver_ids": [1]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "restore: {body}");

    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(
        rows.len(),
        1,
        "restoring is not a change of working days: {rows:?}"
    );
    assert_eq!(
        rows[0].valid_from,
        ymd(2026, 5, 4).unwrap(),
        "the pattern reaches back to the new start"
    );
    assert_eq!(
        rows[0].weekdays,
        vec![2, 3, 4, 5],
        "and still says Tuesday to Friday"
    );

    app.cleanup().await;
}

/// A contract can never be left with no working days recorded, however many
/// callers try to withdraw patterns at once.
///
/// The guarantee is structural rather than checked: each statement refuses the
/// row that is currently the oldest, and since that row exists by definition,
/// at least one always survives. This hammers it concurrently rather than
/// trusting the argument.
#[tokio::test]
async fn the_starting_pattern_survives_concurrent_withdrawals() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "concurrent@example.com",
                "first_name": "Cora", "last_name": "Concurrent",
                "role": "employee", "weekly_hours": 23.4,
                "workdays_per_week": 4,
                "start_date": "2026-07-01",
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = id(&body);
    let schedules = app.state.db.work_schedules.clone();

    // Four more dated changes on top of the starting pattern.
    let dates: Vec<Date> = vec![
        ymd(2026, 7, 1).unwrap(),
        ymd(2027, 1, 4).unwrap(),
        ymd(2027, 6, 7).unwrap(),
        ymd(2028, 2, 7).unwrap(),
        ymd(2028, 9, 4).unwrap(),
    ];
    for date in dates.iter().skip(1) {
        schedules
            .set_for_user(user_id, *date, &[2, 3, 4, 5], Some(1))
            .await
            .expect("record a change");
    }
    assert_eq!(
        schedules.list_for_user(user_id).await.expect("list").len(),
        5
    );

    // Every date withdrawn at once, including the starting pattern's own.
    let mut handles = Vec::new();
    for date in dates.clone() {
        let repo = schedules.clone();
        handles.push(tokio::spawn(async move {
            repo.delete_change(user_id, date).await
        }));
    }
    for handle in handles {
        handle.await.expect("task").expect("withdraw");
    }

    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(
        rows.len(),
        1,
        "exactly the starting pattern is left: {rows:?}"
    );
    assert_eq!(rows[0].valid_from, ymd(2026, 7, 1).unwrap());

    app.cleanup().await;
}

/// The contract's *count* of working days and the recorded *pattern* are two
/// statements of the same fact. Changing the count has to reach the pattern, or
/// somebody moved from five days a week to three keeps a Monday-to-Friday
/// pattern for good — and with it a five-day target and five days of leave a
/// week. Correcting a count must not overwrite days an admin picked by hand.
#[tokio::test]
async fn a_changed_contract_day_count_reaches_the_pattern() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let schedules = &app.state.db.work_schedules;

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "shrinking@example.com",
                "first_name": "Sina", "last_name": "Schrumpf",
                "role": "employee", "weekly_hours": 39.0,
                "workdays_per_week": 5,
                "start_date": "2026-01-05",
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = id(&body);
    let start = ymd(2026, 1, 5).unwrap();

    // Down to three days a week.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"weekly_hours": 23.4, "workdays_per_week": 3}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "shrink the contract: {body}");

    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(
        rows.len(),
        2,
        "the change is recorded, not applied backwards: {rows:?}"
    );
    assert_eq!(
        rows[0].valid_from, start,
        "the first pattern keeps its date"
    );
    assert_eq!(
        rows[0].weekdays,
        vec![1, 2, 3, 4, 5],
        "and the days it was worked under"
    );
    assert_eq!(
        rows[1].weekdays,
        vec![1, 2, 3],
        "the new pattern works three days"
    );
    assert!(
        rows[1].valid_from > start,
        "dated from the change, not the contract start"
    );
    let changed_on = rows[1].valid_from;

    // The timeline agrees: the old weeks keep five days, the new ones have three.
    let history = schedules
        .history_for_user(user_id, 3)
        .await
        .expect("history");
    assert_eq!(
        history.on(start).days_per_week(),
        5,
        "a week already worked"
    );
    assert_eq!(
        history.on(changed_on).days_per_week(),
        3,
        "and one after the change"
    );

    // An admin picks the days that contract really works.
    schedules
        .set_for_user(user_id, changed_on, &[3, 4, 5], Some(1))
        .await
        .expect("record the real days");

    // Saving the user again without touching the count must leave them alone.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"first_name": "Sina-Maria"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "unrelated edit: {body}");
    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(rows.len(), 2, "no pattern was added: {rows:?}");
    assert_eq!(
        rows[1].weekdays,
        vec![3, 4, 5],
        "Wednesday to Friday survives an unrelated edit"
    );

    // And so must re-sending the same count the pattern already works.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"workdays_per_week": 3}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "re-save the same count: {body}");
    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(
        rows.last().expect("a pattern").weekdays,
        vec![3, 4, 5],
        "a count that already matches overwrites nothing"
    );

    app.cleanup().await;
}

/// Correcting a stale *count* must not throw away the days an admin picked.
///
/// This is the live case, not a hypothetical: somebody works Tuesday to Friday
/// while their contract still records five days a week. An admin fixing that
/// count to four is confirming the pattern, not replacing it. Writing the
/// Monday-first guess over it would move their working days to Monday-Thursday
/// and quietly give every Monday a target they do not work.
///
/// The count and the pattern land on the same number here, which is what tells
/// the two apart: the alignment step runs — the count really did change — and
/// has to decide to leave the pattern alone.
#[tokio::test]
async fn a_corrected_count_leaves_hand_picked_days_alone() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let schedules = &app.state.db.work_schedules;

    let start = reference_date() - Days::new(400);
    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "tuefri@example.com",
                "first_name": "Orla", "last_name": "Dienstag",
                "role": "employee", "weekly_hours": 30.0,
                "workdays_per_week": 5,
                "start_date": start.strftime("%Y-%m-%d").to_string(),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = id(&body);

    // The admin records the days actually worked: Tuesday to Friday.
    let picked_on = reference_date() - Days::new(200);
    schedules
        .set_for_user(user_id, picked_on, &[2, 3, 4, 5], Some(1))
        .await
        .expect("record the real days");

    // Only now is the stale count corrected to match.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"workdays_per_week": 4}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "correct the count: {body}");

    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(
        rows.len(),
        2,
        "the correction adds no pattern of its own: {rows:?}"
    );
    assert_eq!(
        rows[1].weekdays,
        vec![2, 3, 4, 5],
        "Tuesday to Friday survives the correction"
    );
    assert_eq!(rows[1].valid_from, picked_on, "and keeps its date");

    // A count that genuinely disagrees still reaches the pattern.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"workdays_per_week": 2}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "shrink to two days: {body}");
    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(rows.len(), 3, "a real change is recorded: {rows:?}");
    assert_eq!(rows[2].weekdays, vec![1, 2], "two days, Monday first");
    assert!(
        rows[2].valid_from > picked_on,
        "dated from the change, leaving the weeks already worked alone"
    );

    app.cleanup().await;
}

/// A contract with no work target must never be judged by fixed working days,
/// even when it carries a pattern from an earlier role.
///
/// Somebody can move from employee to assistant. Their pattern rows stay on the
/// record, because the months they worked that way really did happen and a
/// report over them has to be able to read them. What must stop is any
/// calculation applying those rows while the contract has no target: an
/// assistant is paid for the hours they are present, so no weekday of theirs
/// carries a target, and every calendar day of an absence is charged to them.
/// Reading a leftover Monday-to-Thursday pattern would give them a target on
/// four days and none on Friday, and would make a leave day cost differently
/// depending on which weekday it lands on.
#[tokio::test]
async fn a_contract_without_a_work_target_is_never_judged_by_fixed_days() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let schedules = &app.state.db.work_schedules;
    let start = reference_date() - Days::new(300);

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "becomes-assistant@example.com",
                "first_name": "Wanda", "last_name": "Wechsel",
                "role": "employee", "weekly_hours": 23.4,
                "workdays_per_week": 4,
                "start_date": start.strftime("%Y-%m-%d").to_string(),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = id(&body);

    // While they are an employee the recorded pattern is what judges them.
    let history =
        zerf::services::work_schedules::history_for(&app.state.pool, user_id, "employee", true, 4)
            .await
            .expect("history for an employee");
    assert!(
        history.on(reference_date()).has_fixed_days(),
        "an employee is judged by the weekdays on record"
    );

    // Now they become an assistant.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"role": "assistant", "weekly_hours": 0}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "become an assistant: {body}");

    // The rows survive — the months already worked are still readable.
    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert!(
        !rows.is_empty(),
        "the pattern stays on the record: {rows:?}"
    );

    // But nothing judges them by it any more. Assistants carry the sentinel
    // day count of 7, which is what their contract now stores.
    let history =
        zerf::services::work_schedules::history_for(&app.state.pool, user_id, "assistant", true, 7)
            .await
            .expect("history for an assistant");
    let schedule = history.on(reference_date());
    assert!(
        !schedule.has_fixed_days(),
        "an assistant has no fixed working days"
    );
    // Every weekday can carry an absence for them — Wanda used to work Monday
    // to Thursday, and a Friday is charged all the same — but a weekend never
    // is.
    let weekday_on = |weekday: Weekday| {
        let mut d = reference_date();
        while d.weekday() != weekday {
            d += Days::new(1);
        }
        d
    };
    for weekday in [Weekday::Monday, Weekday::Thursday, Weekday::Friday] {
        assert!(
            schedule.covers(weekday_on(weekday)),
            "an assistant's absence is charged on a {weekday:?}"
        );
    }
    for weekday in [Weekday::Saturday, Weekday::Sunday] {
        assert!(
            !schedule.covers(weekday_on(weekday)),
            "an assistant's absence is never charged on a {weekday:?}"
        );
    }

    app.cleanup().await;
}

/// An administrator can state which weekdays a contract works, and the day
/// count follows from that statement instead of contradicting it.
///
/// Before this there was no way to say it at all: the working days came from a
/// blanket guess counting up from Monday, and correcting it meant editing the
/// database by hand. A contract that really runs Tuesday to Friday would have
/// been charged a leave day for a Monday it never works, while its Friday cost
/// nothing.
#[tokio::test]
async fn an_admin_can_state_which_weekdays_a_contract_works() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let schedules = &app.state.db.work_schedules;
    let start = reference_date() - Days::new(400);

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "stated@example.com",
                "first_name": "Silke", "last_name": "Sagt",
                "role": "employee", "weekly_hours": 32.0,
                "work_weekdays": [5, 2, 4, 3, 3],
                "start_date": start.strftime("%Y-%m-%d").to_string(),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create with named days: {body}");
    let user_id = id(&body);

    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(rows.len(), 1, "one starting pattern: {rows:?}");
    assert_eq!(
        rows[0].weekdays,
        vec![2, 3, 4, 5],
        "sorted, and the repeated Wednesday counted once"
    );
    assert_eq!(
        rows[0].valid_from, start,
        "in force from the contract start"
    );

    let (st, detail) = admin.get(&format!("/api/v1/users/{user_id}")).await;
    assert_eq!(st, StatusCode::OK, "read back: {detail}");
    assert_eq!(
        detail["work_weekdays"],
        json!([2, 3, 4, 5]),
        "the form is shown what is stored"
    );
    assert_eq!(
        detail["workdays_per_week"].as_i64(),
        Some(4),
        "the count follows from the four days named"
    );

    // Changing the days is recorded as a change, not applied backwards.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"work_weekdays": [1, 3, 5]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "restate the days: {body}");

    let rows = schedules.list_for_user(user_id).await.expect("list");
    assert_eq!(
        rows.len(),
        2,
        "the change is dated, not retroactive: {rows:?}"
    );
    assert_eq!(
        rows[0].weekdays,
        vec![2, 3, 4, 5],
        "the weeks already worked keep theirs"
    );
    assert_eq!(
        rows[1].weekdays,
        vec![1, 3, 5],
        "and the new days apply from the change"
    );
    assert!(
        rows[1].valid_from > start,
        "dated from today, not from the contract start"
    );

    let (st, detail) = admin.get(&format!("/api/v1/users/{user_id}")).await;
    assert_eq!(st, StatusCode::OK, "read back: {detail}");
    assert_eq!(
        detail["workdays_per_week"].as_i64(),
        Some(3),
        "three days now"
    );

    // A day outside Monday to Friday is refused outright.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"work_weekdays": [1, 6]}),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "Saturday is not a weekday: {body}"
    );
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"work_weekdays": []}),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "a contract works some day: {body}"
    );

    app.cleanup().await;
}

/// Changing the weekly hours after the start date is recorded as a dated
/// change. The weeks already worked keep the hours they were worked under, a
/// late entry can be dated back, and nothing can start before the contract or
/// in the future.
#[tokio::test]
async fn weekly_hours_changes_are_dated_and_not_retroactive() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let schedules = &app.state.db.work_schedules;
    let start = reference_date() - Days::new(400);
    let iso = |date: Date| date.strftime("%Y-%m-%d").to_string();

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "hours@example.com",
                "first_name": "Hanna", "last_name": "Hours",
                "role": "employee", "weekly_hours": 20.0,
                "start_date": iso(start),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = id(&body);
    assert!(
        schedules
            .list_hours_for_user(user_id)
            .await
            .unwrap()
            .is_empty(),
        "no history until the hours change"
    );

    // Change effective on a past date.
    let change = reference_date() - Days::new(100);
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            // `weekly_hours_from` is the field's earlier name, still accepted.
            &json!({"weekly_hours": 30.0, "weekly_hours_from": iso(change)}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "change hours: {body}");
    let rows = schedules.list_hours_for_user(user_id).await.unwrap();
    assert_eq!(rows.len(), 2, "starting row plus the change: {rows:?}");
    assert_eq!(
        (rows[0].valid_from, rows[0].weekly_hours),
        (start, Some(20.0))
    );
    assert_eq!(
        (rows[1].valid_from, rows[1].weekly_hours),
        (change, Some(30.0))
    );

    let (_, detail) = admin.get(&format!("/api/v1/users/{user_id}")).await;
    assert_eq!(detail["weekly_hours"].as_f64(), Some(30.0), "current hours");
    assert_eq!(
        detail["weekly_hours_history"].as_array().map(Vec::len),
        Some(2)
    );

    // A report names the hours in force over the period it shows, split where
    // they changed. A period from before the change must not be labelled with
    // today's hours, which it was never worked under.
    let report_hours = |from: Date, to: Date| {
        let admin = &admin;
        async move {
            let (st, report) = admin
                .get(&format!(
                    "/api/v1/reports/range?user_id={user_id}&from={from}&to={to}"
                ))
                .await;
            assert_eq!(st, StatusCode::OK, "range report: {report}");
            report["weekly_hours"].clone()
        }
    };
    let before_change = change - Days::new(10);
    let after_change = change + Days::new(10);
    assert_eq!(
        report_hours(before_change, after_change).await,
        json!([
            {"from": iso(before_change), "weekly_hours": 20.0},
            {"from": iso(change), "weekly_hours": 30.0},
        ]),
        "a period across the change shows both"
    );
    assert_eq!(
        report_hours(before_change, change - Days::new(1)).await,
        json!([{"from": iso(before_change), "weekly_hours": 20.0}]),
        "a period before the change shows the hours it was worked under"
    );

    // Before the contract start, and in the future, are refused.
    for bad in [start - Days::new(1), reference_date() + Days::new(30)] {
        let (st, body) = admin
            .put(
                &format!("/api/v1/users/{user_id}"),
                &json!({"weekly_hours": 10.0, "changes_from": iso(bad)}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "date {bad} must be refused: {body}"
        );
    }

    // The same date again replaces that row.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"weekly_hours": 25.0, "changes_from": iso(change)}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "correct the change: {body}");
    let rows = schedules.list_hours_for_user(user_id).await.unwrap();
    assert_eq!(rows.len(), 2, "replaced, not added: {rows:?}");
    assert_eq!(rows[1].weekly_hours, Some(25.0));

    // Correcting the same date back to the earlier hours removes the mistaken
    // entry instead of leaving two rows that say the same thing.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"weekly_hours": 20.0, "changes_from": iso(change)}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "correct back to the old hours: {body}");
    let rows = schedules.list_hours_for_user(user_id).await.unwrap();
    assert_eq!(rows.len(), 1, "the mistaken entry is gone: {rows:?}");
    assert_eq!(
        (rows[0].valid_from, rows[0].weekly_hours),
        (start, Some(20.0))
    );
    let (_, detail) = admin.get(&format!("/api/v1/users/{user_id}")).await;
    assert_eq!(detail["weekly_hours"].as_f64(), Some(20.0));
    assert_eq!(
        report_hours(before_change, after_change).await,
        json!([{"from": iso(before_change), "weekly_hours": 20.0}]),
        "a withdrawn change no longer splits the period"
    );

    app.cleanup().await;
}

/// The target one day carries, read from the range report for that day alone.
async fn day_target_minutes(admin: &crate::common::TestClient, user_id: i64, day: Date) -> i64 {
    let (st, body) = admin
        .get(&format!(
            "/api/v1/reports/range?user_id={user_id}&from={day}&to={day}"
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "range report for {day}: {body}");
    body["full_month_target_min"].as_i64().expect("target")
}

/// Hours and working days change from one date, and an unchanged half of the
/// form is never re-dated.
///
/// Before this the working days had no date of their own and always changed on
/// the day of saving. Hours dated back to an earlier Monday then ran over the
/// old days until that save: 32 hours over five days is 384 minutes, so the
/// Friday a four-day contract no longer works still carried a target.
///
/// The numbers: 40 hours over five days is 40 × 60 ÷ 5 = 480 minutes a day,
/// and 32 hours over four days is 32 × 60 ÷ 4 = 480 minutes a day.
#[tokio::test]
async fn hours_and_working_days_change_from_one_date() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let schedules = &app.state.db.work_schedules;
    let start = reference_date() - Days::new(400);
    let iso = |date: Date| date.strftime("%Y-%m-%d").to_string();

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "together@example.com",
                "first_name": "Tanja", "last_name": "Together",
                "role": "employee", "weekly_hours": 40.0,
                "work_weekdays": [1, 2, 3, 4, 5],
                "start_date": iso(start),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = id(&body);

    // reference_date() is a Monday, so the change starts on a Monday too, in
    // December, clear of any public holiday.
    let change = reference_date() - Days::new(28);
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({
                "weekly_hours": 32.0,
                "work_weekdays": [1, 2, 3, 4],
                "changes_from": iso(change),
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "change hours and days: {body}");

    let hours = schedules.list_hours_for_user(user_id).await.unwrap();
    let hours: Vec<_> = hours
        .iter()
        .map(|r| (r.valid_from, r.weekly_hours))
        .collect();
    assert_eq!(hours, vec![(start, Some(40.0)), (change, Some(32.0))]);
    let days = schedules.list_for_user(user_id).await.unwrap();
    let days: Vec<_> = days
        .iter()
        .map(|r| (r.valid_from, r.weekdays.clone()))
        .collect();
    assert_eq!(
        days,
        vec![(start, vec![1, 2, 3, 4, 5]), (change, vec![1, 2, 3, 4])],
        "the days change on the same date as the hours"
    );

    let friday_before = change - Days::new(3);
    let thursday_after = change + Days::new(3);
    let friday_after = change + Days::new(4);
    assert_eq!(
        day_target_minutes(&admin, user_id, friday_before).await,
        480,
        "the week before keeps 40 hours over five days"
    );
    assert_eq!(
        day_target_minutes(&admin, user_id, thursday_after).await,
        480,
        "32 hours over four days from the change on"
    );
    assert_eq!(
        day_target_minutes(&admin, user_id, friday_after).await,
        0,
        "the Friday no longer worked carries nothing from the change on"
    );

    // Saving again with the same hours and days writes nothing, whatever date
    // the form sends along: nothing changed, so nothing is re-dated.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({
                "first_name": "Tanja-Maria",
                "weekly_hours": 32.0,
                "work_weekdays": [1, 2, 3, 4],
                "changes_from": iso(start),
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "unrelated save: {body}");
    assert_eq!(schedules.list_for_user(user_id).await.unwrap().len(), 2);
    assert_eq!(
        schedules.list_hours_for_user(user_id).await.unwrap().len(),
        2
    );

    // A change dated before a later one replaces it: from that day on, the
    // days just saved apply. The hours were not touched and keep their history.
    let earlier = change - Days::new(14);
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({
                "weekly_hours": 32.0,
                "work_weekdays": [2, 3, 4, 5],
                "changes_from": iso(earlier),
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "earlier change of days: {body}");
    let days = schedules.list_for_user(user_id).await.unwrap();
    let days: Vec<_> = days
        .iter()
        .map(|r| (r.valid_from, r.weekdays.clone()))
        .collect();
    assert_eq!(
        days,
        vec![(start, vec![1, 2, 3, 4, 5]), (earlier, vec![2, 3, 4, 5])],
        "the later change is replaced"
    );
    assert_eq!(
        schedules.list_hours_for_user(user_id).await.unwrap().len(),
        2
    );
    let (_, detail) = admin.get(&format!("/api/v1/users/{user_id}")).await;
    assert_eq!(
        detail["work_weekdays"],
        json!([2, 3, 4, 5]),
        "in force today"
    );
    assert_eq!(detail["workdays_per_week"].as_i64(), Some(4));

    // A change of days is held to the same dates as a change of hours.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({
                "work_weekdays": [1, 2, 3],
                "changes_from": iso(reference_date() + Days::new(30)),
            }),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "no change in the future: {body}"
    );

    app.cleanup().await;
}

/// A contract that gains its first target keeps none for the weeks before.
///
/// Before this an assistant promoted to employee with 30 hours from a December
/// Monday was also given those 30 hours for every week since the contract
/// start, and every one of those weeks then counted as hours not worked. Nor
/// may the hours booked as an assistant turn into flextime: they were paid as
/// they were, and there was no flextime account to book them to.
///
/// The numbers: 30 hours over five days is 30 × 60 ÷ 5 = 360 minutes a day.
/// The assistant books 08:00 to 12:00, which is 240 minutes.
#[tokio::test]
async fn a_first_target_leaves_the_weeks_before_it_without_one() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let schedules = &app.state.db.work_schedules;
    let start = reference_date() - Days::new(400);
    let iso = |date: Date| date.strftime("%Y-%m-%d").to_string();

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "promoted@example.com",
                "first_name": "Paula", "last_name": "Promoted",
                "role": "assistant", "weekly_hours": 0.0,
                "start_date": iso(start),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create assistant: {body}");
    let user_id = id(&body);

    // A week of work as an assistant, handed in and approved.
    let change = reference_date() - Days::new(28);
    let assistant_monday = change - Days::new(7);
    let assistant = login_change_pw(&app, "promoted@example.com", &temp_pw(&body)).await;
    let (_, categories) = admin.get("/api/v1/categories").await;
    let category_id = categories[0]["id"].as_i64().expect("a work category");
    let entry_id = create_and_submit_entry(&assistant, &iso(assistant_monday), category_id).await;
    let (st, body) = admin
        .post(
            "/api/v1/time-entries/batch-approve",
            &json!({"ids": [entry_id]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "approve: {body}");

    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({
                "role": "employee",
                "weekly_hours": 30.0,
                "work_weekdays": [1, 2, 3, 4, 5],
                "changes_from": iso(change),
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "promote: {body}");

    let hours = schedules.list_hours_for_user(user_id).await.unwrap();
    let hours: Vec<_> = hours
        .iter()
        .map(|r| (r.valid_from, r.weekly_hours))
        .collect();
    assert_eq!(
        hours,
        vec![(start, None), (change, Some(30.0))],
        "no target until the promotion"
    );
    assert_eq!(
        day_target_minutes(&admin, user_id, change - Days::new(3)).await,
        0,
        "the weeks before the promotion keep no target"
    );
    assert_eq!(
        day_target_minutes(&admin, user_id, change + Days::new(4)).await,
        360,
        "30 hours over five days from the promotion on"
    );

    // The range report still shows the work, but the flextime account does
    // not count it.
    let (st, report) = admin
        .get(&format!(
            "/api/v1/reports/range?user_id={user_id}&from={assistant_monday}&to={assistant_monday}"
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "range report: {report}");
    assert_eq!(report["actual_min"].as_i64(), Some(240), "08:00 to 12:00");
    let (st, ledger) = admin
        .get(&format!(
            "/api/v1/reports/flextime?user_id={user_id}&from={}&to={}",
            assistant_monday,
            change - Days::new(1)
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "flextime: {ledger}");
    let days = ledger["days"].as_array().expect("ledger days");
    assert!(!days.is_empty(), "the ledger covers the assistant week");
    assert!(
        days.iter().all(|day| day["actual_min"].as_i64() == Some(0)
            && day["cumulative_min"].as_i64() == Some(0)),
        "assistant hours never become flextime: {days:?}"
    );

    // Nor are the weeks before it missing. Sixty days before the promotion lies
    // a month that ended before it, and nothing was booked in that month. An
    // assistant is never asked for such a week, so nobody may ask for it now.
    let earlier_month = change - Days::new(60);
    let (st, report) = admin
        .get(&format!(
            "/api/v1/reports/month?user_id={user_id}&month={}",
            earlier_month.strftime("%Y-%m")
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "month report: {report}");
    assert_eq!(
        report["weeks_all_submitted"],
        json!(true),
        "no week from the time as an assistant is missing: {report}"
    );
    assert_eq!(
        report["weeks_total"].as_i64(),
        Some(0),
        "and none of them is counted as asked for: {report}"
    );

    // The weeks since the promotion are asked for as usual.
    let (st, report) = admin
        .get(&format!(
            "/api/v1/reports/range?user_id={user_id}&from={change}&to={}",
            change + Days::new(6)
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "range after the promotion: {report}");
    assert_eq!(
        (
            report["weeks_submitted"].as_i64(),
            report["weeks_total"].as_i64()
        ),
        (Some(0), Some(1)),
        "the first week as an employee is missing: {report}"
    );

    app.cleanup().await;
}

/// A target that ends is kept on record, so that it does not reach into the
/// period without one when it comes back.
///
/// An employee on 20 hours becomes an assistant. Should they become an employee
/// again later, the months as an assistant must keep no target, rather than
/// reading the 20 hours from before and counting every week of them as hours
/// not worked. That reading itself is pinned in `time_calc`'s tests; this one
/// pins what is recorded.
#[tokio::test]
async fn a_target_that_ends_is_kept_on_record() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let schedules = &app.state.db.work_schedules;
    let start = reference_date() - Days::new(400);
    let iso = |date: Date| date.strftime("%Y-%m-%d").to_string();

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "back-again@example.com",
                "first_name": "Bea", "last_name": "Back",
                "role": "employee", "weekly_hours": 20.0,
                "start_date": iso(start),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = id(&body);

    // Becomes an assistant today.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"role": "assistant", "weekly_hours": 0.0}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "to assistant: {body}");
    let hours = schedules.list_hours_for_user(user_id).await.unwrap();
    let hours: Vec<_> = hours
        .iter()
        .map(|r| (r.valid_from, r.weekly_hours))
        .collect();
    assert_eq!(
        hours,
        vec![(start, Some(20.0)), (reference_date(), None)],
        "the 20 hours end where the target ends"
    );

    // And an employee again, from the same day: the change replaces the gap.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"role": "employee", "weekly_hours": 25.0, "work_weekdays": [1, 2, 3, 4, 5]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "back to employee: {body}");
    let hours = schedules.list_hours_for_user(user_id).await.unwrap();
    let hours: Vec<_> = hours
        .iter()
        .map(|r| (r.valid_from, r.weekly_hours))
        .collect();
    assert_eq!(
        hours,
        vec![(start, Some(20.0)), (reference_date(), Some(25.0))],
        "from today the new hours, before it the old ones"
    );

    app.cleanup().await;
}
