//! End-to-end admin workflow tests running in a single container for efficiency.
//! All test cases run sequentially within the same app instance.

use reqwest::StatusCode;
use serde_json::json;

use crate::common::TestApp;
use crate::helpers::*;

#[tokio::test]
async fn admin_full_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;

    // -- Self submission is visible, but does not self-notify without an explicit approver --
    {
        let (_, body) = admin.get("/api/v1/categories").await;
        let cat_id = body.as_array().unwrap()[0]["id"].as_i64().unwrap();
        let monday = next_monday(-14).strftime("%Y-%m-%d").to_string();
        // Admin is seeded with start_date=today; move it back so past entries work.
        let (st, _) = admin
            .put("/api/v1/users/1", &json!({"start_date": "2024-01-01"}))
            .await;
        assert_eq!(st, StatusCode::OK, "update admin start_date");
        let entry_id = create_and_submit_entry(&admin, &monday, cat_id).await;

        let (st, body) = admin.get("/api/v1/notifications").await;
        assert_eq!(st, StatusCode::OK, "admin notifications");
        assert!(
            !body
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["kind"] == "timesheet_submitted"),
            "admin without explicit approver must not receive self-submission notification"
        );

        let (st, body) = admin.get("/api/v1/time-entries/all?status=submitted").await;
        assert_eq!(st, StatusCode::OK, "admin submitted entries visible");
        assert!(has_id(&body, entry_id));

        let (st, _) = admin
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [entry_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "admin can approve self-submitted entry");
    }

    // -- Settings validate and persist working-time defaults --
    {
        let (st, _) = admin
            .put(
                "/api/v1/settings",
                &json!({
                    "ui_language": "en",
                    "time_format": "24h",
                    "country": "DE",
                    "region": "DE-BW",
                    "default_weekly_hours": 169
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "invalid default hours rejected"
        );

        let (st, _) = admin
            .put(
                "/api/v1/settings",
                &json!({
                    "ui_language": "de",
                    "time_format": "24h",
                    "country": "DE",
                    "region": "DE-BW",
                    "default_weekly_hours": 35.5
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "valid defaults saved");

        let anon = app.client();
        let (st, body) = anon.get("/api/v1/settings/public").await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["ui_language"], "de");
        assert_eq!(body["default_weekly_hours"], 35.5);
        assert!(
            body.get("default_annual_leave_days").is_none(),
            "global annual leave default is no longer exposed"
        );
    }

    // -- Lead with admin approver notifies admin on self submission --
    {
        let (_, body) = admin.get("/api/v1/categories").await;
        let cat_id = body.as_array().unwrap()[0]["id"].as_i64().unwrap();
        let monday = next_monday(-14).strftime("%Y-%m-%d").to_string();

        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({"email":"lead-with-admin-approver@example.com","first_name":"Nora","last_name":"Lead",
                    "role":"team_lead","weekly_hours":39,"start_date":"2024-01-01","approver_ids":[1]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create lead");
        let lead_pw = temp_pw(&body);
        let lead = login_change_pw(&app, "lead-with-admin-approver@example.com", &lead_pw).await;

        let _entry_id = create_and_submit_entry(&lead, &monday, cat_id).await;

        let (st, body) = admin.get("/api/v1/notifications").await;
        assert_eq!(st, StatusCode::OK, "admin notifications");
        assert!(
            body.as_array()
                .unwrap()
                .iter()
                .any(|item| item["kind"] == "timesheet_submitted"),
            "admin received lead submission notification"
        );
    }

    // -- Settings and SMTP permissions + validation branches --
    {
        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({"email":"lead-settings@example.com","first_name":"Set","last_name":"Lead",
                    "role":"team_lead","weekly_hours":39,"start_date":"2024-01-01","approver_ids":[1]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create lead for settings permissions");
        let lead = login_change_pw(&app, "lead-settings@example.com", &temp_pw(&body)).await;

        let (st, _) = lead.get("/api/v1/settings").await;
        assert_eq!(
            st,
            StatusCode::FORBIDDEN,
            "non-admin cannot read admin settings"
        );
        let (st, _) = lead
            .put(
                "/api/v1/settings",
                &json!({
                    "ui_language": "en",
                    "time_format": "24h",
                    "timezone": "Europe/Berlin",
                    "country": "DE",
                    "region": "",
                    "default_weekly_hours": 39,
                    "organization_name": "Lead cannot update"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::FORBIDDEN,
            "non-admin cannot update admin settings"
        );
        let (st, _) = lead
            .put(
                "/api/v1/settings/smtp",
                &json!({
                    "smtp_enabled": false,
                    "smtp_host": "",
                    "smtp_from": ""
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::FORBIDDEN,
            "non-admin cannot update smtp settings"
        );
        let (st, _) = lead
            .post(
                "/api/v1/settings/smtp/test",
                &json!({
                    "smtp_enabled": true,
                    "smtp_host": "smtp.example.com",
                    "smtp_from": "ops@example.com"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::FORBIDDEN,
            "non-admin cannot test smtp settings"
        );

        let (st, settings) = admin.get("/api/v1/settings").await;
        assert_eq!(st, StatusCode::OK, "admin reads full settings");
        assert!(settings.get("smtp_password_set").is_some());

        let (st, _) = admin
            .put(
                "/api/v1/settings",
                &json!({
                    "ui_language": "en",
                    "time_format": "24h",
                    "timezone": "Invalid/Timezone",
                    "country": "DE",
                    "region": "",
                    "default_weekly_hours": 39,
                }),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "invalid timezone rejected");

        let (st, _) = admin
            .put(
                "/api/v1/settings",
                &json!({
                    "ui_language": "en",
                    "time_format": "24h",
                    "timezone": "Europe/Berlin",
                    "country": "DEU",
                    "region": "",
                    "default_weekly_hours": 39,
                }),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "invalid country rejected");

        let (st, _) = admin
            .put(
                "/api/v1/settings",
                &json!({
                    "ui_language": "en",
                    "time_format": "24h",
                    "timezone": "Europe/Berlin",
                    "country": "DE",
                    "region": "R".repeat(21),
                    "default_weekly_hours": 39,
                }),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "region length guard");

        let (st, _) = admin
            .put(
                "/api/v1/settings",
                &json!({
                    "ui_language": "en",
                    "time_format": "24h",
                    "timezone": "Europe/Berlin",
                    "country": "DE",
                    "region": "",
                    "default_weekly_hours": 39,
                    "organization_name": "X".repeat(201)
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "organization name length guard"
        );

        let (st, _) = admin
            .put(
                "/api/v1/settings",
                &json!({
                    "ui_language": "en",
                    "time_format": "24h",
                    "timezone": "Europe/Berlin",
                    "country": "AT",
                    "region": "",
                    "default_weekly_hours": 39,
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "settings refresh holidays when country changes"
        );

        let (st, body) = admin
            .put(
                "/api/v1/settings/smtp",
                &json!({
                    "smtp_enabled": false,
                    "smtp_host": "smtp.example.com",
                    "smtp_from": "ops@example.com",
                    "smtp_encryption": "bogus"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "invalid smtp encryption rejected"
        );
        assert!(body["error"]
            .as_str()
            .unwrap_or_default()
            .contains("smtp_encryption"));

        let (st, _) = admin
            .put(
                "/api/v1/settings/smtp",
                &json!({
                    "smtp_enabled": true,
                    "smtp_host": "",
                    "smtp_from": "ops@example.com",
                    "smtp_encryption": "starttls"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "smtp host required when enabling"
        );

        let (st, _) = admin
            .put(
                "/api/v1/settings/smtp",
                &json!({
                    "smtp_enabled": true,
                    "smtp_host": "smtp.example.com",
                    "smtp_from": "",
                    "smtp_encryption": "starttls"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "smtp from required when enabling"
        );

        let (st, _) = admin
            .post(
                "/api/v1/settings/smtp/test",
                &json!({
                    "smtp_enabled": true,
                    "smtp_host": "",
                    "smtp_from": "ops@example.com",
                    "smtp_encryption": "starttls"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "test endpoint requires smtp host"
        );

        let (st, _) = admin
            .post(
                "/api/v1/settings/smtp/test",
                &json!({
                    "smtp_enabled": true,
                    "smtp_host": "smtp.example.com",
                    "smtp_from": "",
                    "smtp_encryption": "starttls"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "test endpoint requires smtp from"
        );

        let (st, _) = admin
            .post(
                "/api/v1/settings/smtp/test",
                &json!({
                    "smtp_enabled": true,
                    "smtp_host": "smtp.example.com",
                    "smtp_from": "not-an-email",
                    "smtp_encryption": "starttls"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "invalid smtp from rejected by test endpoint"
        );

        let (st, body) = admin
            .post(
                "/api/v1/settings/smtp/test",
                &json!({
                    "smtp_enabled": true,
                    "smtp_host": "127.0.0.1",
                    "smtp_port": 1,
                    "smtp_from": "ops@example.com",
                    "smtp_encryption": "none"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "test endpoint surfaces connection failures"
        );
        assert!(body["error"]
            .as_str()
            .unwrap_or_default()
            .contains("SMTP_CONNECTION_FAILED"));

        let (st, _) = admin
            .put(
                "/api/v1/settings/smtp",
                &json!({
                    "smtp_enabled": false,
                    "smtp_host": "smtp.example.com",
                    "smtp_port": 587,
                    "smtp_username": "mailer",
                    "smtp_password": "secret-password",
                    "smtp_from": "ops@example.com",
                    "smtp_encryption": "starttls",
                    "submission_reminders_enabled": false,
                    "approval_reminders_enabled": false
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "smtp settings can store password and toggles when disabled"
        );

        let (st, settings) = admin.get("/api/v1/settings").await;
        assert_eq!(st, StatusCode::OK, "admin settings after smtp save");
        assert_eq!(settings["smtp_password_set"], true);
        assert_eq!(settings["submission_reminders_enabled"], false);
        assert_eq!(settings["approval_reminders_enabled"], false);

        let (st, _) = admin
            .put(
                "/api/v1/settings/smtp",
                &json!({
                    "smtp_enabled": false,
                    "smtp_host": "smtp.example.com",
                    "smtp_port": 587,
                    "smtp_username": "mailer",
                    "smtp_password": "",
                    "smtp_from": "ops@example.com",
                    "smtp_encryption": "starttls"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "smtp password can be explicitly cleared"
        );

        let (st, settings) = admin.get("/api/v1/settings").await;
        assert_eq!(
            st,
            StatusCode::OK,
            "admin settings after smtp password clear"
        );
        assert_eq!(settings["smtp_password_set"], false);

        let (st, _) = admin
            .put(
                "/api/v1/settings/smtp",
                &json!({
                    "smtp_enabled": false,
                    "smtp_host": "smtp.example.com",
                    "smtp_port": 587,
                    "smtp_username": "mailer",
                    "smtp_from": "ops@example.com",
                    "smtp_encryption": "starttls",
                    "submission_reminders_enabled": true,
                    "approval_reminders_enabled": true
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "smtp update falls back to stored password when omitted"
        );

        let (st, body) = admin
            .put(
                "/api/v1/settings/smtp",
                &json!({
                    "smtp_enabled": true,
                    "smtp_host": "127.0.0.1",
                    "smtp_port": 1,
                    "smtp_from": "ops@example.com",
                    "smtp_encryption": "none"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "smtp connection failure is surfaced when enabling"
        );
        assert!(body["error"]
            .as_str()
            .unwrap_or_default()
            .contains("SMTP_CONNECTION_FAILED"));
    }

    app.cleanup().await;
}

/// `PUT /settings/uploads` saves each field independently: fields the request
/// omits keep their stored value. Guards the shared `save_if_some!` helper the
/// upload and payroll-report tabs both use.
#[tokio::test]
async fn upload_settings_save_and_keep_omitted_fields() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;

    let (st, body) = admin
        .put(
            "/api/v1/settings/uploads",
            &json!({
                "report_upload_enabled": true,
                "report_upload_url": "https://cloud.example.com/s/token123",
                "report_upload_password": "share-secret",
                "report_upload_day_of_month": 9,
                "backup_interval_days": 3,
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "save upload settings: {body}");
    assert_eq!(body["report_upload_enabled"], true);
    assert_eq!(
        body["report_upload_url"],
        "https://cloud.example.com/s/token123"
    );
    assert_eq!(body["report_upload_password_set"], true);
    assert_eq!(body["report_upload_day_of_month"], 9);
    assert_eq!(body["backup_interval_days"], 3);

    // A partial update must not clear anything it does not mention.
    let (st, body) = admin
        .put(
            "/api/v1/settings/uploads",
            &json!({"backup_interval_days": 5}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "partial save: {body}");
    assert_eq!(body["backup_interval_days"], 5);
    assert_eq!(body["report_upload_enabled"], true);
    assert_eq!(
        body["report_upload_url"],
        "https://cloud.example.com/s/token123"
    );
    assert_eq!(body["report_upload_password_set"], true);
    assert_eq!(body["report_upload_day_of_month"], 9);

    // Validation still applies.
    let (st, _) = admin
        .put(
            "/api/v1/settings/uploads",
            &json!({"report_upload_day_of_month": 31}),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "upload day must be 1-28");
    let (st, _) = admin
        .put(
            "/api/v1/settings/uploads",
            &json!({"backup_upload_enabled": true, "backup_upload_url": ""}),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "enabling backup upload requires a share URL"
    );

    app.cleanup().await;
}

/// A settings page saves only its own fields, so whatever a request leaves out
/// keeps its stored value. The Users page used to resend language and country
/// with every tick of its one checkbox, taken from a page that might have been
/// open for hours, and so undid what somebody had changed on the General page.
#[tokio::test]
async fn a_partial_settings_update_keeps_everything_it_does_not_mention() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;

    let (st, body) = admin
        .put(
            "/api/v1/settings",
            &json!({
                "ui_language": "de",
                "time_format": "12h",
                "country": "DE",
                "region": "DE-BW",
                "organization_name": "Partial Org",
                "submission_deadline_day": 7,
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "full save: {body}");

    // The country is untouched, so its holidays must not be fetched again
    // either: that would delete and re-create them. A holiday that is marked
    // as imported but exists in no country proves whether that happened.
    let holidays = zerf::repository::HolidayDb::new(app.state.pool.clone());
    let year = year();
    holidays
        .insert_auto_holidays(&[zerf::repository::PreparedHoliday {
            holiday_date: zerf::time_calc::ymd(year, 7, 17).unwrap(),
            name: "Imported Marker".to_string(),
            local_name: "Imported Marker".to_string(),
            year,
        }])
        .await
        .expect("insert marker holiday");
    let auto_holidays_before = holidays
        .count_auto_for_year(year)
        .await
        .expect("count holidays before");

    let (st, body) = admin
        .put(
            "/api/v1/settings",
            &json!({"allow_team_lead_manage_assistants": true}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "one field only: {body}");

    let (st, stored) = admin.get("/api/v1/settings").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(stored["allow_team_lead_manage_assistants"], true);
    assert_eq!(stored["ui_language"], "de", "{stored}");
    assert_eq!(stored["time_format"], "12h", "{stored}");
    assert_eq!(stored["country"], "DE", "{stored}");
    assert_eq!(stored["region"], "DE-BW", "{stored}");
    assert_eq!(stored["organization_name"], "Partial Org", "{stored}");
    assert_eq!(stored["submission_deadline_day"], 7, "{stored}");
    assert_eq!(
        holidays
            .count_auto_for_year(year)
            .await
            .expect("count holidays after"),
        auto_holidays_before,
        "the holidays are not imported again"
    );
    assert!(
        holidays
            .list_for_year(year)
            .await
            .expect("list holidays")
            .iter()
            .any(|holiday| holiday.name == "Imported Marker"),
        "the imported holidays are left as they were"
    );

    app.cleanup().await;
}

/// The Backups page and the Timesheets page share one endpoint. A problem with
/// the fields of one page must not keep the other page from saving.
#[tokio::test]
async fn upload_settings_judge_only_the_page_that_is_saved() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let settings = zerf::repository::SettingsDb::new(app.state.pool.clone());

    // Longer than a year between two backups is refused.
    let (st, body) = admin
        .put(
            "/api/v1/settings/uploads",
            &json!({"backup_interval_days": 366}),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "366 days: {body}");
    let (st, body) = admin
        .put(
            "/api/v1/settings/uploads",
            &json!({"backup_interval_days": 365}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "365 days: {body}");

    // The timesheet upload is on, but its address has gone missing.
    settings
        .save_setting("report_upload_enabled", "true")
        .await
        .expect("enable the timesheet upload");
    settings
        .save_setting("report_upload_url", "")
        .await
        .expect("drop its address");
    let (st, body) = admin
        .put(
            "/api/v1/settings/uploads",
            &json!({"backup_interval_days": 2}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "the Backups page still saves: {body}");
    assert_eq!(body["backup_interval_days"], 2);
    let (st, _) = admin
        .put(
            "/api/v1/settings/uploads",
            &json!({"report_upload_enabled": true, "report_upload_day_of_month": 6}),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "the Timesheets page is told about its own missing address"
    );

    app.cleanup().await;
}

/// `POST /settings/uploads/backup/run-now` cannot trigger a real backup in
/// this test (the backup container is a separate, network-isolated process
/// that polls for the request -- see AGENTS.md's "Backup and upload
/// settings" section) so this only guards the HTTP contract: admin-only,
/// 200 + `{"ok": true}`, and a distinct token actually gets written to
/// `app_settings.backup_requested_at` on every call.
#[tokio::test]
async fn backup_run_now_requires_admin_and_records_a_fresh_request_token() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let settings = zerf::repository::SettingsDb::new(app.state.pool.clone());

    let before = settings
        .load_setting("backup_requested_at", "")
        .await
        .expect("load backup_requested_at before request");

    let (st, body) = admin
        .post("/api/v1/settings/uploads/backup/run-now", &json!({}))
        .await;
    assert_eq!(
        st,
        StatusCode::OK,
        "admin can request a manual backup: {body}"
    );
    assert_eq!(body["ok"], true);

    let after = settings
        .load_setting("backup_requested_at", "")
        .await
        .expect("load backup_requested_at after request");
    assert!(!after.is_empty(), "request token must be written");
    assert_ne!(before, after, "request must write a new token");

    // A second click must write a distinct token again: the app never
    // de-duplicates requests itself -- it is the backup container's own
    // handled-marker (backup_last_request_handled_at, not visible to the
    // app) that decides whether a request is still pending.
    let (st, _) = admin
        .post("/api/v1/settings/uploads/backup/run-now", &json!({}))
        .await;
    assert_eq!(st, StatusCode::OK, "second manual request");
    let after2 = settings
        .load_setting("backup_requested_at", "")
        .await
        .expect("load backup_requested_at after second request");
    assert_ne!(after, after2, "second click must write another new token");

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({"email":"lead-backup@example.com","first_name":"Bo","last_name":"Lead",
                "role":"team_lead","weekly_hours":39,"start_date":"2024-01-01","approver_ids":[1]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create lead");
    let lead = login_change_pw(&app, "lead-backup@example.com", &temp_pw(&body)).await;

    let (st, _) = lead
        .post("/api/v1/settings/uploads/backup/run-now", &json!({}))
        .await;
    assert_eq!(
        st,
        StatusCode::FORBIDDEN,
        "non-admin cannot request a manual backup"
    );

    app.cleanup().await;
}
