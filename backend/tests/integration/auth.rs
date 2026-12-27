//! Authentication workflow tests running in a single container for efficiency.

use reqwest::StatusCode;
use serde_json::json;

use crate::common::TestApp;
use crate::helpers::{admin_login, login_change_pw, reference_date, temp_pw, today};
use jiff::{SignedDuration, Timestamp};
use zerf::middleware::auth::hash_token;
use zerf::middleware::auth::{LOCKOUT_MIN, MAX_FAILED_LOGINS, MAX_FAILED_LOGINS_PER_ACCOUNT};
use zerf::services::auth::hash_password;
use zerf::time_calc::Days;

#[tokio::test]
async fn auth_full_workflow() {
    let app = TestApp::spawn().await;

    // -- Me payload provides role-shaped view data --
    {
        let admin = admin_login(&app).await;

        let (st, me) = admin.get("/api/v1/auth/me").await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(me["role"], "admin");
        assert_eq!(me["home"], "/dashboard");

        let perms = &me["permissions"];
        for key in [
            "is_admin",
            "is_lead",
            "can_manage_users",
            "can_manage_categories",
            "can_manage_holidays",
            "can_view_audit_log",
            "can_view_logs",
            "can_manage_settings",
            "can_approve",
            "can_view_team_reports",
            "can_view_dashboard",
            "can_view_reports",
        ] {
            assert_eq!(perms[key], serde_json::Value::Bool(true), "{key} for admin");
        }

        let nav: Vec<&str> = me["nav"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["href"].as_str().unwrap())
            .collect();
        assert!(nav.contains(&"/settings/general"));
        assert!(nav.contains(&"/dashboard"));
        assert!(nav.contains(&"/reports"));

        // Employee gets a reduced payload.
        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({
                    "email":"emp-me@example.com","first_name":"E","last_name":"M",
                    "role":"employee","weekly_hours":39.0,"start_date": today(), "approver_ids": [1]
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK);
        let pw = temp_pw(&body);

        let emp = app.client();
        let (st, _) = emp.login("emp-me@example.com", &pw).await;
        assert_eq!(st, StatusCode::OK);
        let (_, eme) = emp.get("/api/v1/auth/me").await;
        assert_eq!(eme["role"], "employee");
        assert_eq!(eme["home"], "/dashboard");
        assert_eq!(eme["permissions"]["is_admin"], false);
        assert_eq!(eme["permissions"]["is_lead"], false);
        assert_eq!(eme["permissions"]["can_view_dashboard"], true);
        assert_eq!(eme["permissions"]["can_view_reports"], true);
        assert_eq!(eme["permissions"]["can_approve"], false);
        assert_eq!(eme["permissions"]["can_view_team_reports"], false);

        let nav: Vec<&str> = eme["nav"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["href"].as_str().unwrap())
            .collect();
        assert!(!nav.contains(&"/admin/users"));
        assert!(nav.contains(&"/dashboard"));
        assert!(nav.contains(&"/reports"));
        assert!(nav.contains(&"/time"));
        assert!(nav.contains(&"/account"));
    }

    // -- Public settings are anonymously readable --
    {
        let anon = app.client();
        let (st, body) = anon.get("/api/v1/settings/public").await;
        assert_eq!(st, StatusCode::OK);
        assert!(body["ui_language"].is_string());
    }

    // -- Notification stream requires authentication --
    {
        let anon = app.client();
        let (st, _) = anon.get("/api/v1/notifications/stream").await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
    }

    // -- Password reset token is single use and rejects current password --
    {
        let current_password = "CurrentPass!234";
        let new_password = "FreshPass!234";
        let replay_password = "ReplayPass!234";
        let token = "reset-token-one";
        let user_id = create_password_reset_user(
            &app,
            "reset-one@example.com",
            "Reset",
            "One",
            current_password,
            true,
        )
        .await;
        insert_reset_token(&app, user_id, token, "1 hour").await;

        let active_session = app.client();
        let (st, _) = active_session
            .login("reset-one@example.com", current_password)
            .await;
        assert_eq!(st, StatusCode::OK, "login before reset");

        let anon = app.client();
        let (st, body) = anon
            .post(
                "/api/v1/auth/reset-password",
                &json!({"token": token, "password": "short"}),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "weak password rejected");
        assert_eq!(
            body["error"], "Password must be at least 12 characters.",
            "weak-password reset error"
        );

        let token_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM password_reset_tokens WHERE user_id=$1")
                .bind(user_id)
                .fetch_one(&app.state.pool)
                .await
                .expect("count reset tokens after weak password");
        assert_eq!(token_count, 1, "token remains usable after weak password");

        let (st, body) = anon
            .post(
                "/api/v1/auth/reset-password",
                &json!({"token": token, "password": current_password}),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "current password rejected");
        assert_eq!(
            body["error"], "New password must differ from the current one.",
            "current-password reset error"
        );

        let token_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM password_reset_tokens WHERE user_id=$1")
                .bind(user_id)
                .fetch_one(&app.state.pool)
                .await
                .expect("count reset tokens");
        assert_eq!(
            token_count, 1,
            "token remains usable after validation error"
        );

        let (st, body) = anon
            .post(
                "/api/v1/auth/reset-password",
                &json!({"token": token, "password": new_password}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "reset with new password");
        assert_eq!(body["ok"], true, "reset ok payload");

        let token_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM password_reset_tokens WHERE user_id=$1")
                .bind(user_id)
                .fetch_one(&app.state.pool)
                .await
                .expect("count reset tokens after success");
        assert_eq!(token_count, 0, "successful reset consumes token");

        let (st, body) = anon
            .post(
                "/api/v1/auth/reset-password",
                &json!({"token": token, "password": replay_password}),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "replay rejected");
        assert_eq!(body["error"], "reset_token_invalid", "replay error");

        let (st, _) = active_session.get("/api/v1/auth/me").await;
        assert_eq!(
            st,
            StatusCode::UNAUTHORIZED,
            "existing sessions are revoked"
        );

        let old_login = app.client();
        let (st, _) = old_login
            .login("reset-one@example.com", current_password)
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "old password rejected");

        let new_login = app.client();
        let (st, _) = new_login.login("reset-one@example.com", new_password).await;
        assert_eq!(st, StatusCode::OK, "new password accepted");
    }

    // -- Password reset rejects inactive user and consumes token --
    {
        let token = "reset-token-inactive";
        let user_id = create_password_reset_user(
            &app,
            "reset-inactive@example.com",
            "Reset",
            "Inactive",
            "CurrentPass!234",
            false,
        )
        .await;
        insert_reset_token(&app, user_id, token, "1 hour").await;

        let anon = app.client();
        let (st, body) = anon
            .post(
                "/api/v1/auth/reset-password",
                &json!({"token": token, "password": "FreshPass!234"}),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "inactive user rejected");
        assert_eq!(body["error"], "reset_token_invalid", "inactive reset error");

        let token_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM password_reset_tokens WHERE user_id=$1")
                .bind(user_id)
                .fetch_one(&app.state.pool)
                .await
                .expect("count inactive reset tokens");
        assert_eq!(token_count, 0, "inactive-user token is consumed");
    }

    // -- Expired password reset token is consumed --
    {
        let token = "reset-token-expired";
        let user_id = create_password_reset_user(
            &app,
            "reset-expired@example.com",
            "Reset",
            "Expired",
            "CurrentPass!234",
            true,
        )
        .await;
        insert_reset_token(&app, user_id, token, "-1 hour").await;

        let anon = app.client();
        let (st, body) = anon
            .post(
                "/api/v1/auth/reset-password",
                &json!({"token": token, "password": "short"}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "expired token rejected before password validation"
        );
        assert_eq!(body["error"], "reset_token_expired", "expired reset error");

        let token_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM password_reset_tokens WHERE user_id=$1")
                .bind(user_id)
                .fetch_one(&app.state.pool)
                .await
                .expect("count expired reset tokens");
        assert_eq!(token_count, 0, "expired token is consumed");
    }

    // -- Password reset tokens are unique per user --
    {
        let user_id = create_password_reset_user(
            &app,
            "reset-unique@example.com",
            "Reset",
            "Unique",
            "CurrentPass!234",
            true,
        )
        .await;
        insert_reset_token(&app, user_id, "reset-token-original", "1 hour").await;

        let duplicate_result = sqlx::query(
            "INSERT INTO password_reset_tokens(token_hash, user_id, expires_at) \
             VALUES ($1, $2, CURRENT_TIMESTAMP + INTERVAL '1 hour')",
        )
        .bind(hash_token("reset-token-duplicate"))
        .bind(user_id)
        .execute(&app.state.pool)
        .await;
        assert!(
            duplicate_result.is_ok(),
            "multiple reset tokens per user are now allowed to prevent overwrite DoS"
        );

        let token_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM password_reset_tokens WHERE user_id=$1")
                .bind(user_id)
                .fetch_one(&app.state.pool)
                .await
                .expect("count reset tokens");
        assert_eq!(token_count, 2, "both tokens remain");
    }

    // -- Forgot password requires public url when SMTP is enabled --
    {
        sqlx::query(
            "INSERT INTO app_settings(key, value) VALUES \
             ('smtp_enabled', 'true'), \
             ('smtp_host', 'localhost'), \
             ('smtp_from', 'noreply@example.com') \
             ON CONFLICT (key) DO UPDATE SET value=EXCLUDED.value",
        )
        .execute(&app.state.pool)
        .await
        .expect("seed smtp settings");

        let anon = app.client();
        let (st, body) = anon
            .post(
                "/api/v1/auth/forgot-password",
                &json!({"email": "admin@example.com"}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "error when public_url is missing"
        );
        assert_eq!(
            body["error"], "password_reset_unavailable",
            "generic error code"
        );
    }

    // -- Preferences persist and logout revokes all sessions for the same user --
    {
        // Password was already changed to "AdminPass!234" by the first block.
        let admin = app.client();
        let (st, _) = admin.login("admin@example.com", "AdminPass!234").await;
        assert_eq!(st, StatusCode::OK, "admin login for preferences test");
        let second_session = app.client();
        let (st, _) = second_session
            .login("admin@example.com", "AdminPass!234")
            .await;
        assert_eq!(st, StatusCode::OK, "second admin session login");

        let (st, body) = admin
            .put("/api/v1/auth/preferences", &json!({"dark_mode": true}))
            .await;
        assert_eq!(st, StatusCode::OK, "update preferences");
        assert_eq!(body["ok"], true);

        let (st, me) = admin.get("/api/v1/auth/me").await;
        assert_eq!(st, StatusCode::OK, "me after preferences update");
        assert_eq!(me["dark_mode"], true, "dark mode persisted");

        let (st, body) = admin.post("/api/v1/auth/logout", &json!({})).await;
        assert_eq!(st, StatusCode::OK, "logout succeeds");
        assert_eq!(body["ok"], true);

        let (st, _) = admin.get("/api/v1/auth/me").await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "current session revoked");

        let (st, _) = second_session.get("/api/v1/auth/me").await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "other sessions revoked too");
    }

    app.cleanup().await;
}

/// Expired sessions must be rejected by the auth middleware with 401.
/// This covers the timeout-check branch in `auth_middleware` (lines 245-250) that
/// deletes the session row and returns Unauthorized.
#[tokio::test]
async fn expired_session_returns_unauthorized() {
    let app = TestApp::spawn().await;
    let admin = app.client();
    let (st, _) = admin.login("admin@example.com", &app.admin_password).await;
    assert_eq!(st, StatusCode::OK, "admin login");

    // The admin is authenticated — verify a protected endpoint works.
    let (st, _) = admin.get("/api/v1/auth/me").await;
    assert_eq!(st, StatusCode::OK, "me before session expiry");

    // Manually expire the session by back-dating both timestamps past the
    // idle timeout (`IDLE_TIMEOUT_HOURS`) in the database, simulating what
    // happens after prolonged inactivity without a refresh.
    sqlx::query(
        "UPDATE sessions SET \
         created_at = CURRENT_TIMESTAMP - INTERVAL '200 hours', \
         last_active_at = CURRENT_TIMESTAMP - INTERVAL '200 hours'",
    )
    .execute(&app.state.pool)
    .await
    .expect("expire all sessions");

    // The middleware must detect the expired session, delete it, and return 401.
    let (st, _) = admin.get("/api/v1/auth/me").await;
    assert_eq!(
        st,
        StatusCode::UNAUTHORIZED,
        "expired session must be rejected"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn forgot_password_rate_limit_and_generic_responses() {
    let app = TestApp::spawn_with_public_url("https://zerf.example.test").await;

    sqlx::query(
        "INSERT INTO app_settings(key, value) VALUES \
         ('smtp_enabled', 'true'), \
         ('smtp_host', 'localhost'), \
         ('smtp_from', 'noreply@example.com') \
         ON CONFLICT (key) DO UPDATE SET value=EXCLUDED.value",
    )
    .execute(&app.state.pool)
    .await
    .expect("seed smtp settings");

    let anon = app.client();
    for attempt in 1..=4 {
        let (st, body) = anon
            .post(
                "/api/v1/auth/forgot-password",
                &json!({"email": "admin@example.com"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "forgot-password attempt {attempt}");
        assert_eq!(body["ok"], true, "generic success response");
    }

    let reset_attempts = zerf::repository::SessionDb::new(app.state.pool.clone())
        .count_reset_attempts(
            "reset:admin@example.com",
            Timestamp::now() - jiff::SignedDuration::from_mins(15),
        )
        .await;
    assert_eq!(reset_attempts, 3, "rate limiter stores at most 3 attempts");

    let token_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM password_reset_tokens WHERE user_id=1")
            .fetch_one(&app.state.pool)
            .await
            .expect("count admin reset tokens");
    // Multiple tokens allowed to prevent overwrite DoS – each forgot request creates new token.
    assert_eq!(token_count, 3, "tokens are multiplied, not upserted");

    let (st, body) = anon
        .post(
            "/api/v1/auth/forgot-password",
            &json!({"email": "unknown@example.com"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "unknown email response stays generic");
    assert_eq!(body["ok"], true);

    let (st, body) = anon
        .post(
            "/api/v1/auth/forgot-password",
            &json!({"email": "x".repeat(300)}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "oversized email response stays generic");
    assert_eq!(body["ok"], true);

    app.cleanup().await;
}

/// Covers the `create_initial_admin` success path on a fresh database that has
/// no users yet.  Uses `TestApp::spawn_unseeded` to get a completely empty DB so
/// the setup endpoint can actually create the first admin user.
#[tokio::test]
async fn setup_success_creates_admin_on_empty_database() {
    let (app, _) = TestApp::spawn_unseeded().await;
    let anon = app.client();

    // -- setup-status confirms no users exist --
    {
        let (st, body) = anon.get("/api/v1/auth/setup-status").await;
        assert_eq!(st, StatusCode::OK, "setup-status on fresh db");
        assert_eq!(body["needs_setup"], true, "fresh DB needs setup: {body}");
    }

    // -- Valid setup call creates the first admin --
    {
        let (st, body) = anon
            .post(
                "/api/v1/auth/setup",
                &json!({
                    "email": "root@example.com",
                    "password": "SecureAdmin!234",
                    "first_name": "Root",
                    "last_name": "Admin",
                    "tracks_time": false
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "setup succeeds on fresh db: {body}");
        assert_eq!(body["ok"], true, "setup returns ok");
    }

    // -- setup-status now reports setup is done --
    {
        let (st, body) = anon.get("/api/v1/auth/setup-status").await;
        assert_eq!(st, StatusCode::OK, "setup-status after setup");
        assert_eq!(body["needs_setup"], false, "setup is done: {body}");
    }

    // -- The created admin can log in --
    {
        let (st, _) = anon.login("root@example.com", "SecureAdmin!234").await;
        assert_eq!(st, StatusCode::OK, "initial admin can log in");
    }

    app.cleanup().await;
}

/// The first administrator is created before any other user and outside the
/// regular user path, and migration 048's backfill ran against an empty roster.
/// Without a pattern written here, the one account that runs a new installation
/// would be the one account whose working days are a guess.
#[tokio::test]
async fn the_first_administrator_gets_a_pattern_of_working_days() {
    let (app, _) = TestApp::spawn_unseeded().await;
    let anon = app.client();

    let (st, body) = anon
        .post(
            "/api/v1/auth/setup",
            &json!({
                "email": "boss@example.com",
                "password": "SecureAdmin!234",
                "first_name": "Berta",
                "last_name": "Boss",
                "tracks_time": true
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "setup: {body}");

    let admin_id: i64 = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind("boss@example.com")
        .fetch_one(&app.state.pool)
        .await
        .expect("the new admin");
    let rows = app
        .state
        .db
        .work_schedules
        .list_for_user(admin_id)
        .await
        .expect("list");
    assert_eq!(rows.len(), 1, "the first admin has a pattern: {rows:?}");
    assert_eq!(
        rows[0].weekdays,
        vec![1, 2, 3, 4, 5],
        "a five-day contract is Monday to Friday"
    );

    app.cleanup().await;
}

/// An administrator who does not track time has no work target, so there is
/// nothing for a pattern of working days to decide.
#[tokio::test]
async fn a_first_administrator_without_time_tracking_gets_none() {
    let (app, _) = TestApp::spawn_unseeded().await;
    let anon = app.client();

    let (st, body) = anon
        .post(
            "/api/v1/auth/setup",
            &json!({
                "email": "pure@example.com",
                "password": "SecureAdmin!234",
                "first_name": "Paula",
                "last_name": "Pur",
                "tracks_time": false
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "setup: {body}");

    let admin_id: i64 = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind("pure@example.com")
        .fetch_one(&app.state.pool)
        .await
        .expect("the new admin");
    assert!(
        app.state
            .db
            .work_schedules
            .list_for_user(admin_id)
            .await
            .expect("list")
            .is_empty(),
        "no time tracking, no pattern"
    );

    app.cleanup().await;
}

/// Exercises the input-validation branches of `services::auth::create_initial_admin`.
///
/// The validation runs BEFORE the DB is consulted for all but the last case, so
/// even a fully-seeded TestApp (where setup is already "done") reaches every
/// early-return branch.
#[tokio::test]
async fn setup_validation_rejects_bad_inputs_and_duplicate_call() {
    let app = TestApp::spawn().await;
    let anon = app.client();

    // -- Invalid email (no @) --
    {
        let (st, body) = anon
            .post(
                "/api/v1/auth/setup",
                &json!({
                    "email": "not-an-email",
                    "password": "ValidPass!234",
                    "first_name": "Alice",
                    "last_name": "Admin",
                    "tracks_time": true
                }),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "invalid email: {body}");
        assert!(
            body["error"].as_str().unwrap_or("").contains("email"),
            "error mentions email: {body}"
        );
    }

    // -- Empty first name --
    {
        let (st, body) = anon
            .post(
                "/api/v1/auth/setup",
                &json!({
                    "email": "admin@setup.example.com",
                    "password": "ValidPass!234",
                    "first_name": "",
                    "last_name": "Admin",
                    "tracks_time": true
                }),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "empty first_name: {body}");
        assert!(
            body["error"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("name"),
            "error mentions name: {body}"
        );
    }

    // -- Name too long (> 200 chars) --
    {
        let long_name = "x".repeat(201);
        let (st, body) = anon
            .post(
                "/api/v1/auth/setup",
                &json!({
                    "email": "admin@setup.example.com",
                    "password": "ValidPass!234",
                    "first_name": long_name,
                    "last_name": "Admin",
                    "tracks_time": true
                }),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "name too long: {body}");
        assert!(
            body["error"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("name"),
            "error mentions name: {body}"
        );
    }

    // -- Setup already completed (admin was seeded by TestApp::spawn) --
    // Valid input but the DB already has a user, so the "already done" branch
    // inside the transaction is hit.
    {
        let (st, body) = anon
            .post(
                "/api/v1/auth/setup",
                &json!({
                    "email": "admin2@setup.example.com",
                    "password": "ValidPass!234",
                    "first_name": "Alice",
                    "last_name": "Admin",
                    "tracks_time": true
                }),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "already setup: {body}");
        assert!(
            body["error"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .contains("setup"),
            "error mentions setup: {body}"
        );
    }

    app.cleanup().await;
}

async fn create_password_reset_user(
    app: &TestApp,
    email: &str,
    first_name: &str,
    last_name: &str,
    password: &str,
    active: bool,
) -> i64 {
    let password_hash = hash_password(password).expect("hash reset test password");
    let user_id: i64 = sqlx::query_scalar(
        "INSERT INTO users(email, password_hash, first_name, last_name, role, weekly_hours, \
         start_date, active, must_change_password) \
         VALUES ($1, $2, $3, $4, 'employee', 39.0, CURRENT_DATE, $5, FALSE) \
         RETURNING id",
    )
    .bind(email)
    .bind(password_hash)
    .bind(first_name)
    .bind(last_name)
    .bind(active)
    .fetch_one(&app.state.pool)
    .await
    .expect("create reset test user");
    sqlx::query("INSERT INTO user_approvers(user_id, approver_id) VALUES ($1, 1)")
        .bind(user_id)
        .execute(&app.state.pool)
        .await
        .expect("link reset test user to admin approver");

    user_id
}

async fn insert_reset_token(app: &TestApp, user_id: i64, token: &str, interval: &str) {
    sqlx::query(
        "INSERT INTO password_reset_tokens(token_hash, user_id, expires_at) \
         VALUES ($1, $2, CURRENT_TIMESTAMP + $3::INTERVAL)",
    )
    .bind(hash_token(token))
    .bind(user_id)
    .bind(interval)
    .execute(&app.state.pool)
    .await
    .expect("insert reset token");
}

/// Somebody signing in is told which weekdays their contract works, so their
/// account page can name them instead of showing a bare count.
///
/// A number alone does not say which days carry target hours, which ones cost
/// a leave day when taken off, or which ones turn booked time into overtime.
#[tokio::test]
async fn auth_me_names_the_weekdays_the_contract_works() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let start = reference_date() - Days::new(200);

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "named-days@example.com",
                "first_name": "Nora", "last_name": "Namen",
                "role": "employee", "weekly_hours": 32.0,
                "work_weekdays": [2, 3, 4, 5],
                "start_date": start.strftime("%Y-%m-%d").to_string(),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let employee = login_change_pw(&app, "named-days@example.com", &temp_pw(&body)).await;

    let (st, me) = employee.get("/api/v1/auth/me").await;
    assert_eq!(st, StatusCode::OK, "me: {me}");
    assert_eq!(
        me["work_weekdays"],
        json!([2, 3, 4, 5]),
        "the days on record reach the person they belong to: {me}"
    );

    // An account with no work target has none, and says so plainly.
    let (st, me) = admin.get("/api/v1/auth/me").await;
    assert_eq!(st, StatusCode::OK, "me: {me}");
    assert!(
        me["work_weekdays"].as_array().is_some(),
        "the field is always present: {me}"
    );

    app.cleanup().await;
}

/// Log in as if from `client_address`; the app runs as behind the reverse
/// proxy, which names the client in `X-Real-IP`.
async fn login_from(
    app: &TestApp,
    client_address: &str,
    email: &str,
    password: &str,
) -> (StatusCode, serde_json::Value) {
    post_login_from(&app.base_url, client_address, email, password).await
}

async fn post_login_from(
    base_url: &str,
    client_address: &str,
    email: &str,
    password: &str,
) -> (StatusCode, serde_json::Value) {
    let response = reqwest::Client::new()
        .post(format!("{base_url}/api/v1/auth/login"))
        .header("x-real-ip", client_address)
        .json(&json!({"email": email, "password": password}))
        .send()
        .await
        .expect("login request");
    let status = response.status();
    let body = response.json().await.unwrap_or(serde_json::Value::Null);
    (status, body)
}

/// Failed logins recorded for `email` from `client_key`.
async fn recorded_failures(app: &TestApp, email: &str, client_key: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM login_attempts \
         WHERE email = $1 AND client_key = $2 AND success = FALSE",
    )
    .bind(email)
    .bind(client_key)
    .fetch_one(&app.state.pool)
    .await
    .expect("count recorded failures")
}

/// A burst of parallel guesses from one client gets no more tries than
/// guesses sent one after the other: each attempt is counted the moment it
/// is let through, before its slow password check.
#[tokio::test]
async fn parallel_login_guesses_cannot_slip_past_the_lockout() {
    let app = TestApp::spawn_behind_proxy().await;
    let guesses: Vec<_> = (0..12)
        .map(|_| {
            let base_url = app.base_url.clone();
            tokio::spawn(async move {
                post_login_from(
                    &base_url,
                    "203.0.113.50",
                    "admin@example.com",
                    "Wrong-Guess-123",
                )
                .await
            })
        })
        .collect();
    for guess in guesses {
        let (st, _) = guess.await.expect("guess task");
        assert_eq!(st, StatusCode::BAD_REQUEST, "every guess is refused");
    }
    assert_eq!(
        recorded_failures(&app, "admin@example.com", "203.0.113.50").await,
        5,
        "only the first five guesses were let through"
    );
    app.cleanup().await;
}

/// Without a reverse proxy the app counts the address of the connection and
/// ignores an `X-Real-IP` header, which anybody could set.
#[tokio::test]
async fn without_a_proxy_the_connection_address_is_counted() {
    let app = TestApp::spawn().await;
    let (st, _) = login_from(&app, "203.0.113.99", "admin@example.com", "Wrong-Guess-123").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(
        recorded_failures(&app, "admin@example.com", "127.0.0.1").await,
        1,
        "the attempt is counted for the connection's address"
    );
    assert_eq!(
        recorded_failures(&app, "admin@example.com", "203.0.113.99").await,
        0,
        "the forged header is ignored"
    );
    app.cleanup().await;
}

/// Somebody guessing a password from one place locks only that place out:
/// the real user still gets in from their own. Guessing spread over many
/// places still runs into a limit for the address as a whole.
#[tokio::test]
async fn login_lockout_counts_per_client_with_a_ceiling_per_account() {
    let app = TestApp::spawn_behind_proxy().await;
    let email = "admin@example.com";
    let password = app.admin_password.clone();

    for _ in 0..5 {
        let (st, _) = login_from(&app, "203.0.113.1", email, "Wrong-Guess-123").await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "wrong password refused");
    }
    let (st, _) = login_from(&app, "203.0.113.1", email, &password).await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "the guessing client is locked out"
    );
    let (st, _) = login_from(&app, "198.51.100.1", email, &password).await;
    assert_eq!(st, StatusCode::OK, "another client still gets in");

    // 5 failures so far; eight more clients bring it to 45, still below the
    // ceiling of 50 for the address. They are written directly: through the
    // login endpoint each one costs a password hash, which is slow in a
    // debug build. The endpoint's own recording is covered above.
    let record_failures = |client: String| {
        let sessions = app.state.db.sessions.clone();
        async move {
            let since = Timestamp::now() - SignedDuration::from_mins(LOCKOUT_MIN);
            for _ in 0..5 {
                let lockout = sessions
                    .start_login_attempt(
                        email,
                        &client,
                        since,
                        MAX_FAILED_LOGINS,
                        MAX_FAILED_LOGINS_PER_ACCOUNT,
                    )
                    .await
                    .expect("record failed login");
                assert_eq!(lockout, None, "still below every limit");
            }
        }
    };
    for client in 2..10 {
        record_failures(format!("203.0.113.{client}")).await;
    }
    let (st, _) = login_from(&app, "198.51.100.2", email, &password).await;
    assert_eq!(
        st,
        StatusCode::OK,
        "below the ceiling a fresh client gets in"
    );

    record_failures("203.0.113.10".to_string()).await;
    let (st, _) = login_from(&app, "198.51.100.3", email, &password).await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "at the ceiling every client is locked out"
    );

    app.cleanup().await;
}

/// A made-up reset token is refused before the new password is even looked
/// at, so guessing tokens costs the server no password hashing.
#[tokio::test]
async fn reset_password_refuses_an_unknown_token_first() {
    let app = TestApp::spawn().await;
    let (st, body) = app
        .client()
        .post(
            "/api/v1/auth/reset-password",
            &json!({"token": "no-such-token", "password": "short"}),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "reset_token_invalid");
    app.cleanup().await;
}

/// Reset links still open for `user_id`.
async fn open_reset_links(app: &TestApp, user_id: i64) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM password_reset_tokens WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&app.state.pool)
        .await
        .expect("count reset links")
}

/// A reset link is a second way to set a password. One that was issued
/// earlier must stop working as soon as the password is set by another route
/// or the address it was mailed to is replaced; otherwise whoever holds the
/// old link, or still reads the old mailbox, could take the account back for
/// as long as the link has not expired.
#[tokio::test]
async fn open_reset_links_end_with_a_new_password_or_a_new_address() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let start = reference_date() - Days::new(200);
    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "reset-stale@example.com",
                "first_name": "Reset", "last_name": "Stale",
                "role": "employee", "weekly_hours": 40.0,
                "start_date": start.strftime("%Y-%m-%d").to_string(),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = body["id"].as_i64().expect("id of the new user");
    // `login_change_pw` leaves the account with this password.
    let own_session = login_change_pw(&app, "reset-stale@example.com", &temp_pw(&body)).await;

    // The person changes their own password.
    insert_reset_token(&app, user_id, "stale-after-own-change", "1 hour").await;
    let (st, body) = own_session
        .change_password("GoodPass!234", "ChangedPass!234")
        .await;
    assert_eq!(st, StatusCode::OK, "own password change: {body}");
    let (st, body) = app
        .client()
        .post(
            "/api/v1/auth/reset-password",
            &json!({"token": "stale-after-own-change", "password": "TakenBack!234"}),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "old link after own change");
    assert_eq!(body["error"], "reset_token_invalid");

    // An admin hands out a new password.
    insert_reset_token(&app, user_id, "stale-after-admin-reset", "1 hour").await;
    let (st, body) = admin
        .post(
            &format!("/api/v1/users/{user_id}/reset-password"),
            &json!({}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "admin reset: {body}");
    assert_eq!(
        open_reset_links(&app, user_id).await,
        0,
        "an admin reset withdraws the links still open"
    );

    // Saving the same address again keeps a link somebody has just asked for.
    insert_reset_token(&app, user_id, "kept-with-same-address", "1 hour").await;
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"email": "Reset-Stale@example.com"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "save with the same address: {body}");
    assert_eq!(
        open_reset_links(&app, user_id).await,
        1,
        "an unchanged address keeps its link"
    );

    // A new address withdraws it: the link sits in the old mailbox.
    let (st, body) = admin
        .put(
            &format!("/api/v1/users/{user_id}"),
            &json!({"email": "reset-moved@example.com"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "change of address: {body}");
    assert_eq!(
        open_reset_links(&app, user_id).await,
        0,
        "a new address withdraws the links mailed to the old one"
    );

    app.cleanup().await;
}
