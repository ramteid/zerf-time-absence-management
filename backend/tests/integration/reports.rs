//! End-to-end reports workflow tests running in a single container for efficiency.
//! All test cases run sequentially within the same app instance.

use jiff::civil::Date;
use reqwest::StatusCode;
use serde_json::json;
use zerf::time_calc::Days;

use crate::common::{TestApp, TestClient};
use crate::helpers::*;
use zerf::repository::ToSql;
use zerf::time_calc::hms;
use zerf::time_calc::week_monday;
use zerf::time_calc::ymd;
use zerf::time_calc::CalendarNumbers;

async fn assert_get_forbidden(client: &TestClient, path: &str, label: &str) {
    let (status, _) = client.get(path).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{label}");
}

#[tokio::test]
async fn report_export_queue_requeues_past_month_mutations() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    app.state
        .db
        .settings
        .save_setting(zerf::services::settings::REPORT_UPLOAD_ENABLED_KEY, "true")
        .await
        .expect("enable report upload");

    let (_lead_id, lead_pw, emp_id, emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "export-requeue").await;
    let lead = login_change_pw(&app, "lead-export-requeue@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-export-requeue@example.com", &emp_pw).await;

    let original_day = next_monday(-75);
    let moved_day = next_monday(-40);
    let absence_day = original_day + Days::new(1);
    let revoked_absence_day = moved_day + Days::new(1);
    let original_iso = original_day.strftime("%Y-%m-%d").to_string();
    let moved_iso = moved_day.strftime("%Y-%m-%d").to_string();
    let absence_iso = absence_day.strftime("%Y-%m-%d").to_string();
    let revoked_absence_iso = revoked_absence_day.strftime("%Y-%m-%d").to_string();
    let original_period = original_day.strftime("%Y-%m").to_string();
    let moved_period = moved_day.strftime("%Y-%m").to_string();
    assert_ne!(
        original_period, moved_period,
        "test setup must span two past months"
    );

    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": original_iso,
                "start_time": "08:00",
                "end_time": "12:00",
                "category_id": cat_id,
                "comment": "approval export queue"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create export queue entry");
    let entry_id = id(&body);
    let (status, _) = emp
        .post("/api/v1/time-entries/submit", &json!({"ids": [entry_id]}))
        .await;
    assert_eq!(status, StatusCode::OK, "submit export queue entry");
    let (status, _) = lead
        .post(
            "/api/v1/time-entries/batch-approve",
            &json!({"ids": [entry_id]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "approve queues original month");
    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    let pending_pairs: Vec<(i64, String)> = pending
        .iter()
        .map(|entry| (entry.user_id, entry.period.clone()))
        .collect();
    assert_eq!(
        pending_pairs,
        vec![(emp_id, original_period.clone())],
        "batch approval must requeue the approved entry month"
    );
    app.state
        .db
        .export_queue
        .delete_entry(emp_id, &original_period)
        .await
        .unwrap();

    let (status, _) = admin
        .put(
            &format!("/api/v1/team-settings/{emp_id}"),
            &json!({"allow_reopen_without_approval": false, "allow_submission_without_approval": true}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "enable submission auto-approval");
    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": original_iso,
                "start_time": "12:15",
                "end_time": "12:45",
                "category_id": cat_id,
                "comment": "auto-approved export queue"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create auto-approved queue entry");
    let auto_approved_entry_id = id(&body);
    let (status, body) = emp
        .post(
            "/api/v1/time-entries/submit",
            &json!({"ids": [auto_approved_entry_id]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "auto-approved submit queues month");
    assert_eq!(body["auto_approved"], true);
    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    let pending_pairs: Vec<(i64, String)> = pending
        .iter()
        .map(|entry| (entry.user_id, entry.period.clone()))
        .collect();
    assert_eq!(
        pending_pairs,
        vec![(emp_id, original_period.clone())],
        "auto-approved submission must requeue the approved entry month"
    );
    app.state
        .db
        .export_queue
        .delete_entry(emp_id, &original_period)
        .await
        .unwrap();
    let (status, _) = admin
        .put(
            &format!("/api/v1/team-settings/{emp_id}"),
            &json!({"allow_reopen_without_approval": false, "allow_submission_without_approval": false}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "disable submission auto-approval");

    let (status, _) = admin
        .put(
            &format!("/api/v1/time-entries/{entry_id}"),
            &json!({
                "entry_date": moved_iso,
                "start_time": "08:00",
                "end_time": "12:00",
                "category_id": cat_id,
                "comment": "moved approved entry"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "admin moves approved entry");
    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    let pending_pairs: Vec<(i64, String)> = pending
        .iter()
        .map(|entry| (entry.user_id, entry.period.clone()))
        .collect();
    assert_eq!(
        pending_pairs,
        vec![
            (emp_id, original_period.clone()),
            (emp_id, moved_period.clone())
        ],
        "admin correction must requeue both the source and destination months"
    );
    for period in [&original_period, &moved_period] {
        app.state
            .db
            .export_queue
            .delete_entry(emp_id, period)
            .await
            .unwrap();
    }

    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": original_iso,
                "start_time": "13:00",
                "end_time": "14:00",
                "category_id": cat_id,
                "comment": "rejection export queue"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create rejection candidate");
    let rejected_entry_id = id(&body);
    let (status, _) = emp
        .post(
            "/api/v1/time-entries/submit",
            &json!({"ids": [rejected_entry_id]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "submit rejection candidate");
    let (status, _) = lead
        .post(
            "/api/v1/time-entries/batch-reject",
            &json!({"ids": [rejected_entry_id], "reason": "needs correction"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "reject queues original month");
    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    let pending_pairs: Vec<(i64, String)> = pending
        .iter()
        .map(|entry| (entry.user_id, entry.period.clone()))
        .collect();
    assert_eq!(
        pending_pairs,
        vec![(emp_id, original_period.clone())],
        "batch rejection must requeue the rejected entry month"
    );
    app.state
        .db
        .export_queue
        .delete_entry(emp_id, &original_period)
        .await
        .unwrap();

    let (status, body) = emp
        .post(
            "/api/v1/absences",
            &json!({
                "kind": "special_leave",
                "start_date": absence_iso,
                "end_date": absence_iso
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create report-affecting absence");
    let absence_id = id(&body);
    let (status, _) = lead
        .post(
            &format!("/api/v1/absences/{absence_id}/approve"),
            &json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "absence approval queues month");
    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    let pending_pairs: Vec<(i64, String)> = pending
        .iter()
        .map(|entry| (entry.user_id, entry.period.clone()))
        .collect();
    assert_eq!(
        pending_pairs,
        vec![(emp_id, original_period.clone())],
        "absence approval must requeue the affected month"
    );
    app.state
        .db
        .export_queue
        .delete_entry(emp_id, &original_period)
        .await
        .unwrap();
    let (status, _) = emp.delete(&format!("/api/v1/absences/{absence_id}")).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "requesting absence cancellation succeeds"
    );
    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    assert!(
        pending.is_empty(),
        "cancellation request keeps the absence report-effective and should not requeue yet"
    );
    let (status, _) = lead
        .post(
            &format!("/api/v1/absences/{absence_id}/approve-cancellation"),
            &json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "cancellation approval queues month");
    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    let pending_pairs: Vec<(i64, String)> = pending
        .iter()
        .map(|entry| (entry.user_id, entry.period.clone()))
        .collect();
    assert_eq!(
        pending_pairs,
        vec![(emp_id, original_period.clone())],
        "approved cancellation must requeue the affected month"
    );
    app.state
        .db
        .export_queue
        .delete_entry(emp_id, &original_period)
        .await
        .unwrap();

    let (status, body) = emp
        .post(
            "/api/v1/absences",
            &json!({
                "kind": "special_leave",
                "start_date": revoked_absence_iso,
                "end_date": revoked_absence_iso
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create revoke candidate absence");
    let revoke_absence_id = id(&body);
    let (status, _) = lead
        .post(
            &format!("/api/v1/absences/{revoke_absence_id}/approve"),
            &json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "approve revoke candidate absence");
    app.state
        .db
        .export_queue
        .delete_entry(emp_id, &moved_period)
        .await
        .unwrap();
    let (status, _) = admin
        .post(
            &format!("/api/v1/absences/{revoke_absence_id}/revoke"),
            &json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "admin revoke queues month");
    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    let pending_pairs: Vec<(i64, String)> = pending
        .iter()
        .map(|entry| (entry.user_id, entry.period.clone()))
        .collect();
    assert_eq!(
        pending_pairs,
        vec![(emp_id, moved_period.clone())],
        "admin revocation must requeue the affected month"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn report_export_requeue_preserves_period_after_start_date_change() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    app.state
        .db
        .settings
        .save_setting(zerf::services::settings::REPORT_UPLOAD_ENABLED_KEY, "true")
        .await
        .expect("enable report upload");

    let (_lead_id, _lead_pw, emp_id, _emp_pw, _default_monday, _cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "export-pre-start-requeue").await;
    let old_day = next_monday(-75);
    let old_period = old_day.strftime("%Y-%m").to_string();
    let period_start = ymd(old_day.year(), old_day.month(), 1).unwrap();
    let period_end = ymd(
        old_day.year(),
        old_day.month(),
        zerf::time_calc::last_day_of_month(old_day.year_number(), old_day.month_number()),
    )
    .unwrap();
    sqlx::query("UPDATE users SET start_date=$2 WHERE id=$1")
        .bind(emp_id)
        .bind(period_start.to_sql())
        .execute(&app.state.pool)
        .await
        .expect("set original start date to the start of the exported period");
    let new_start_date = period_start + Days::new(14);
    let (status, _) = admin
        .put(
            &format!("/api/v1/users/{emp_id}"),
            &json!({ "start_date": new_start_date }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "move start date into old period");

    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    assert_eq!(
        pending.len(),
        1,
        "period {old_period} must stay queued after start_date moved to {new_start_date}"
    );
    assert_eq!(pending[0].user_id, emp_id);
    assert_eq!(pending[0].period, old_period);
    assert!(
        pending[0].requires_start_date_review,
        "mid-month start-date changes require explicit review before upload"
    );

    zerf::services::reports::requeue_export_for_dates(&app.state.pool, &[(emp_id, old_day)]).await;

    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    assert_eq!(
        pending.len(),
        1,
        "normal requeues must not duplicate the pending start-date review row"
    );
    assert_eq!(pending[0].user_id, emp_id);
    assert_eq!(pending[0].period, old_period);
    assert!(
        pending[0].requires_start_date_review,
        "normal requeues must not clear the review flag"
    );

    let has_hidden_content = app
        .state
        .db
        .reports
        .has_report_content_before_start_date(emp_id, period_start, period_end, new_start_date)
        .await
        .expect("check pre-start content");
    assert!(
        !has_hidden_content,
        "the start-date review flag must cover target-only partial-month drift"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn report_export_queue_excludes_tracking_disabled_users_even_with_history() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    app.state
        .db
        .settings
        .save_setting(zerf::services::settings::REPORT_UPLOAD_ENABLED_KEY, "true")
        .await
        .expect("enable report upload");
    let (_, categories) = admin.get("/api/v1/categories").await;
    let cat_id = categories.as_array().unwrap()[0]["id"].as_i64().unwrap();

    let historical_day = next_monday(-75);
    let period = historical_day.strftime("%Y-%m").to_string();
    let month_end = ymd(
        historical_day.year(),
        historical_day.month(),
        zerf::time_calc::last_day_of_month(
            historical_day.year_number(),
            historical_day.month_number(),
        ),
    )
    .expect("valid month end");

    let (status, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "historical-export-admin@example.com",
                "first_name": "Historical",
                "last_name": "Admin",
                "role": "admin",
                "tracks_time": true,
                "weekly_hours": 39,
                "start_date": "2024-01-01"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create tracking admin");
    let admin_id = id(&body);

    sqlx::query(
        "INSERT INTO time_entries \
         (user_id, entry_date, start_time, end_time, category_id, status, reviewed_by, reviewed_at) \
         VALUES ($1, $2, '08:00', '12:00', $3, 'approved', 1, NOW())",
    )
    .bind(admin_id)
    .bind(historical_day.to_sql())
    .bind(cat_id)
    .execute(&app.state.pool)
    .await
    .expect("insert approved historical entry");

    let (status, _) = admin
        .put(
            &format!("/api/v1/users/{admin_id}"),
            &json!({ "tracks_time": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "disable tracking");

    let members = app
        .state
        .db
        .reports
        .timesheet_members_for_period(month_end)
        .await
        .expect("list export members");
    assert!(
        !members.iter().any(|member| member.id == admin_id),
        "once tracking is disabled, even approved historical activity must not be selected for export again"
    );

    zerf::services::reports::requeue_export_for_dates(
        &app.state.pool,
        &[(admin_id, historical_day)],
    )
    .await;
    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    assert_eq!(
        pending.len(),
        1,
        "disabled user's historical month is requeued"
    );
    assert_eq!(pending[0].user_id, admin_id);
    assert_eq!(pending[0].period, period);

    app.cleanup().await;
}

#[tokio::test]
async fn report_export_holds_tracking_disabled_users_with_unresolved_time_rows() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    app.state
        .db
        .settings
        .save_setting(zerf::services::settings::REPORT_UPLOAD_ENABLED_KEY, "true")
        .await
        .expect("enable report upload");
    let (_, categories) = admin.get("/api/v1/categories").await;
    let cat_id = categories.as_array().unwrap()[0]["id"].as_i64().unwrap();

    let historical_day = next_monday(-75);
    let period = historical_day.strftime("%Y-%m").to_string();
    let month_start =
        ymd(historical_day.year(), historical_day.month(), 1).expect("valid month start");
    let month_end = ymd(
        historical_day.year(),
        historical_day.month(),
        zerf::time_calc::last_day_of_month(
            historical_day.year_number(),
            historical_day.month_number(),
        ),
    )
    .expect("valid month end");

    let (status, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "historical-unresolved-admin@example.com",
                "first_name": "Historical",
                "last_name": "Unresolved",
                "role": "admin",
                "tracks_time": true,
                "weekly_hours": 39,
                "start_date": "2024-01-01"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create tracking admin");
    let admin_id = id(&body);

    sqlx::query(
        "INSERT INTO time_entries \
         (user_id, entry_date, start_time, end_time, category_id, status, submitted_at) \
         VALUES ($1, $2, '08:00', '12:00', $3, 'submitted', NOW())",
    )
    .bind(admin_id)
    .bind(historical_day.to_sql())
    .bind(cat_id)
    .execute(&app.state.pool)
    .await
    .expect("insert submitted historical entry");

    let (status, _) = admin
        .put(
            &format!("/api/v1/users/{admin_id}"),
            &json!({ "tracks_time": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "disable tracking");

    let status_after_disable: String =
        sqlx::query_scalar("SELECT status FROM time_entries WHERE user_id=$1 AND entry_date=$2")
            .bind(admin_id)
            .bind(historical_day.to_sql())
            .fetch_one(&app.state.pool)
            .await
            .expect("load reverted entry status");
    assert_eq!(
        status_after_disable, "draft",
        "disabling tracking reverts submitted rows to draft"
    );

    let has_unresolved_rows = app
        .state
        .db
        .reports
        .has_unresolved_time_entries_in_range(admin_id, month_start, month_end)
        .await
        .expect("check unresolved rows");
    assert!(
        has_unresolved_rows,
        "historical-only exports must hold while draft rows remain in the month"
    );

    zerf::services::reports::requeue_export_for_dates(
        &app.state.pool,
        &[(admin_id, historical_day)],
    )
    .await;
    let pending = app.state.db.export_queue.list_pending().await.unwrap();
    assert_eq!(
        pending.len(),
        1,
        "unresolved historical month stays queued for visible follow-up"
    );
    assert_eq!(pending[0].user_id, admin_id);
    assert_eq!(pending[0].period, period);

    app.cleanup().await;
}

#[tokio::test]
async fn report_export_gate_waits_for_pending_absence_decision() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, lead_pw, emp_id, emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "export-pending-absence").await;
    let lead = login_change_pw(&app, "lead-export-pending-absence@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-export-pending-absence@example.com", &emp_pw).await;

    let day = next_monday(-75);
    sqlx::query("UPDATE users SET weekly_hours=8, workdays_per_week=1, start_date=$2 WHERE id=$1")
        .bind(emp_id)
        .bind(day.to_sql())
        .execute(&app.state.pool)
        .await
        .expect("set one-day work week from test day");

    let day_iso = day.strftime("%Y-%m-%d").to_string();
    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": day_iso,
                "start_time": "08:00",
                "end_time": "16:00",
                "category_id": cat_id,
                "comment": "submitted despite pending absence"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create submitted entry candidate");
    let entry_id = id(&body);
    let (status, _) = emp
        .post("/api/v1/time-entries/submit", &json!({"ids": [entry_id]}))
        .await;
    assert_eq!(status, StatusCode::OK, "submit entry");

    let mut later_day = day + Days::new(7);
    while later_day.month() == day.month() {
        let later_iso = later_day.strftime("%Y-%m-%d").to_string();
        let (status, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": later_iso,
                    "start_time": "08:00",
                    "end_time": "16:00",
                    "category_id": cat_id,
                    "comment": "submitted later one-day week"
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "create later submitted entry");
        let later_entry_id = id(&body);
        let (status, _) = emp
            .post(
                "/api/v1/time-entries/submit",
                &json!({"ids": [later_entry_id]}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "submit later entry");
        later_day += Days::new(7);
    }

    let special_leave = absence_cat(&app.state.pool, "special_leave").await;
    let (status, body) = emp
        .post(
            "/api/v1/absences",
            &json!({
                "category_id": special_leave.id,
                "start_date": day_iso,
                "end_date": day_iso,
            }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create pending absence over submitted day"
    );
    let absence_id = id(&body);

    let user_start_date = day;
    let user_facing_ready_while_pending = zerf::services::reports::all_weeks_submitted_for_month(
        &app.state.pool,
        emp_id,
        day,
        day,
        user_start_date,
        false,
    )
    .await
    .expect("check user-facing completeness while absence pending");
    assert!(
        user_facing_ready_while_pending,
        "pending absence must excuse user-facing completeness when entries are blocked"
    );
    let month = day.strftime("%Y-%m").to_string();
    let (status, team_rows) = admin
        .get(&format!("/api/v1/reports/team?month={month}"))
        .await;
    assert_eq!(status, StatusCode::OK, "team report while absence pending");
    let employee_row = team_rows["rows"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row["user_id"].as_i64() == Some(emp_id))
        })
        .expect("employee row in team report");
    assert_eq!(
        employee_row["weeks_all_submitted"], true,
        "team report must use the same user-facing pending-absence completeness"
    );

    let export_ready_while_pending = zerf::services::reports::all_weeks_ready_for_timesheet_export(
        &app.state.pool,
        emp_id,
        day,
        day,
        user_start_date,
        false,
    )
    .await
    .expect("check export gate while absence pending");
    assert!(
        !export_ready_while_pending,
        "pending absence must hold the export gate even when time is submitted"
    );

    let (status, _) = lead
        .post(
            &format!("/api/v1/absences/{absence_id}/reject"),
            &json!({"reason": "not an absence"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "reject pending absence");
    let ready_after_rejection = zerf::services::reports::all_weeks_ready_for_timesheet_export(
        &app.state.pool,
        emp_id,
        day,
        day,
        user_start_date,
        false,
    )
    .await
    .expect("check export gate after absence rejection");
    assert!(
        ready_after_rejection,
        "decided absence should release the export gate once entries are submitted"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn report_export_gate_ignores_pending_absence_outside_export_month() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, _lead_pw, emp_id, _emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "export-adjacent-absence").await;

    let month_start = ymd(2025, 7, 1).unwrap();
    let month_end = ymd(2025, 7, 31).unwrap();
    let user_start_date = ymd(2025, 7, 28).unwrap();
    sqlx::query("UPDATE users SET weekly_hours=40, workdays_per_week=5, start_date=$2 WHERE id=$1")
        .bind(emp_id)
        .bind(user_start_date.to_sql())
        .execute(&app.state.pool)
        .await
        .expect("set user start date to last week of July");

    for day in 28..=31 {
        let entry_date = ymd(2025, 7, day).unwrap();
        sqlx::query(
            "INSERT INTO time_entries \
             (user_id, entry_date, start_time, end_time, category_id, status, reviewed_by, reviewed_at) \
             VALUES ($1, $2, '08:00', '16:00', $3, 'approved', 1, NOW())",
        )
        .bind(emp_id)
        .bind(entry_date.to_sql())
        .bind(cat_id)
        .execute(&app.state.pool)
        .await
        .expect("insert approved July entry");
    }

    let special_leave = absence_cat(&app.state.pool, "special_leave").await;
    let adjacent_pending_day = ymd(2025, 8, 1).unwrap();
    sqlx::query(
        "INSERT INTO absences (user_id, category_id, start_date, end_date, status) \
         VALUES ($1, $2, $3, $3, 'requested')",
    )
    .bind(emp_id)
    .bind(special_leave.id)
    .bind(adjacent_pending_day.to_sql())
    .execute(&app.state.pool)
    .await
    .expect("insert adjacent pending absence");

    let export_ready = zerf::services::reports::all_weeks_ready_for_timesheet_export(
        &app.state.pool,
        emp_id,
        month_start,
        month_end,
        user_start_date,
        false,
    )
    .await
    .expect("check export gate with adjacent pending absence");

    assert!(
        export_ready,
        "a pending absence outside the exported month must not hold that month's export"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn reports_full_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;

    // -- Range CSV and category totals for booked entries --
    {
        let (lead_id, lead_pw, emp_id, emp_pw, monday, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "1").await;
        let lead = login_change_pw(&app, "lead-1@example.com", &lead_pw).await;
        let emp = login_change_pw(&app, "emp-1@example.com", &emp_pw).await;

        let (st, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": monday,
                    "start_time": "08:00",
                    "end_time": "12:00",
                    "category_id": cat_id,
                    "comment": "=draft formula"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create draft report entry");
        let entry_id = id(&body);

        let (st, _) = lead
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": monday,
                    "start_time": "13:00",
                    "end_time": "17:00",
                    "category_id": cat_id,
                    "comment": "lead own time"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create lead draft entry");

        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({
                    "email": "pure-admin-category-scope@example.com",
                    "first_name": "Pure",
                    "last_name": "CategoryScope",
                    "role": "admin",
                    "weekly_hours": 0,
                    "start_date": "2024-01-01",
                    "approver_ids": [1],
                    "tracks_time": false
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create pure-admin scope fixture");
        let pure_admin_id = id(&body);

        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({
                    "email": "inactive-category-scope@example.com",
                    "first_name": "Inactive",
                    "last_name": "CategoryScope",
                    "role": "employee",
                    "weekly_hours": 39,
                    "start_date": "2024-01-01",
                    "approver_ids": [lead_id]
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create inactive scope fixture");
        let inactive_id = id(&body);
        // Set user inactive via direct DB mutation (deactivation feature removed).
        sqlx::query("UPDATE users SET active=FALSE WHERE id=$1")
            .bind(inactive_id)
            .execute(&app.state.pool)
            .await
            .expect("set scope fixture inactive");

        for excluded_user_id in [pure_admin_id, inactive_id] {
            sqlx::query(
                "INSERT INTO time_entries(user_id, entry_date, start_time, end_time, category_id, status, reviewed_by, reviewed_at) \
                 VALUES ($1,$2,'08:00','12:00',$3,'approved',$4,CURRENT_TIMESTAMP)",
            )
            .bind(excluded_user_id)
            .bind(Date::strptime("%Y-%m-%d", &monday).unwrap().to_sql())
            .bind(cat_id)
            .bind(lead_id)
            .execute(&app.state.pool)
            .await
            .unwrap();
        }

        // Draft entries are booked time and should appear in category totals.
        let (st, body) = lead
            .get(&format!(
                "/api/v1/reports/categories?user_id={}&from={}&to={}",
                emp_id, monday, monday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "category report with only draft");
        assert_eq!(body.as_array().unwrap()[0]["minutes"], 240);

        let (st, body) = lead
            .get(&format!(
                "/api/v1/reports/categories?from={}&to={}",
                monday, monday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "lead aggregate category report");
        assert_eq!(
            body.as_array().unwrap()[0]["minutes"],
            480,
            "aggregate must include lead + direct report booked time"
        );

        let (st, body) = admin
            .get(&format!(
                "/api/v1/reports/categories?from={}&to={}",
                monday, monday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "admin aggregate category scope");
        assert_eq!(
            body.as_array().unwrap()[0]["minutes"],
            480,
            "admin aggregate must exclude pure-admin and inactive legacy entries"
        );

        // Submit and approve the entry
        let (st, _) = emp
            .post("/api/v1/time-entries/submit", &json!({"ids": [entry_id]}))
            .await;
        assert_eq!(st, StatusCode::OK, "submit entry");
        let (st, _) = lead
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [entry_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "approve entry");

        // Approved entries remain visible in category totals.
        let (st, body) = lead
            .get(&format!(
                "/api/v1/reports/categories?user_id={}&from={}&to={}",
                emp_id, monday, monday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "category report with approved");
        assert_eq!(body.as_array().unwrap()[0]["minutes"], 240);

        let (st, csv_body) = lead
            .get_raw(&format!(
                "/api/v1/reports/csv?user_id={}&from={}&to={}",
                emp_id, monday, monday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "range CSV export");
        assert!(csv_body.contains("08:00"));
        assert!(csv_body.contains("'=draft formula"));

        let (st, _) = lead
            .get(&format!(
                "/api/v1/reports/csv?user_id={}&from=2026-05-02&to=2026-05-01",
                emp_id
            ))
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "CSV inverted range rejected");

        let too_far = (Date::strptime("%Y-%m-%d", &monday).unwrap() + Days::new(367))
            .strftime("%Y-%m-%d")
            .to_string();
        let (st, _) = lead
            .get(&format!(
                "/api/v1/reports/csv?user_id={}&from={}&to={}",
                emp_id, monday, too_far
            ))
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "CSV max range rejected");

        let (st, _) = emp
            .get(&format!(
                "/api/v1/reports/csv?user_id={}&from={}&to={}",
                lead_id, monday, monday
            ))
            .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "employee cannot export lead CSV");

        let month = &monday[..7];
        let (st, _) = lead
            .get_raw(&format!(
                "/api/v1/reports/month/csv?user_id={}&month={}",
                emp_id, month
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "legacy month CSV remains available");
    }

    // -- Flextime reduction blocks the day but does not credit hours or submission coverage --
    {
        let (_lead_id, lead_pw, emp_id, emp_pw, monday, _cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "5").await;
        let lead = login_change_pw(&app, "lead-5@example.com", &lead_pw).await;
        let emp = login_change_pw(&app, "emp-5@example.com", &emp_pw).await;
        let tuesday = (Date::strptime("%Y-%m-%d", &monday).unwrap() + Days::new(1))
            .strftime("%Y-%m-%d")
            .to_string();

        let (_, categories_body) = admin.get("/api/v1/categories").await;
        let flextime_reduction_category_id =
            category_id_by_name(&categories_body, "Flextime Reduction")
                .expect("flextime reduction category exists");

        // Give the employee a large opening flextime balance so B8
        // (validate_flextime_balance) passes. The integration test user is
        // created with start_date=2024-01-01 but has no approved hours, so
        // without a positive seed the balance would be deeply negative.
        set_flextime_opening_balance(&app.state.pool, emp_id, 9_999_999)
            .await
            .expect("seed flextime balance");

        let (st, body) = emp
            .post(
                "/api/v1/absences",
                &json!({
                    "kind": "flextime_reduction",
                    "start_date": monday,
                    "end_date": monday,
                    "comment": "use balance"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create flextime reduction absence");
        let absence_id = id(&body);

        let (st, _) = lead
            .post(
                &format!("/api/v1/absences/{absence_id}/approve"),
                &json!({}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "approve flextime reduction absence");

        let (st, _) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": monday,
                    "start_time": "08:00",
                    "end_time": "12:00",
                    "category_id": flextime_reduction_category_id,
                    "comment": "should still be blocked"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "approved flextime reduction absence blocks the day"
        );

        let (st, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": tuesday,
                    "start_time": "08:00",
                    "end_time": "12:00",
                    "category_id": flextime_reduction_category_id,
                    "comment": "flex reduction entry"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create flextime reduction entry");
        let entry_id = id(&body);

        let (st, _) = emp
            .post("/api/v1/time-entries/submit", &json!({"ids": [entry_id]}))
            .await;
        assert_eq!(st, StatusCode::OK, "submit flextime reduction entry");

        let (st, _) = lead
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [entry_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "approve flextime reduction entry");

        let month = &monday[..7];
        let (st, body) = emp
            .get(&format!("/api/v1/reports/month?month={month}"))
            .await;
        assert_eq!(st, StatusCode::OK, "month report with flextime reduction");

        let monday_row = body["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["date"] == monday)
            .unwrap();
        assert_eq!(monday_row["absence"], "flextime_reduction");
        assert_eq!(monday_row["target_min"], per_day_target_minutes(39));
        assert_eq!(monday_row["actual_min"], 0);

        let tuesday_row = body["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["date"] == tuesday)
            .unwrap();
        assert_eq!(tuesday_row["actual_min"], 0);
        assert_eq!(tuesday_row["entries"].as_array().unwrap().len(), 1);
        // The approved entry is on a category that does not count as work,
        // so nothing of it is logged time.
        assert_eq!(body["logged_min"], 0);
        // Category totals include all non-rejected entries regardless of
        // crediting status (user-guide: "not only crediting categories").
        // The approved flextime-reduction entry (4h = 240 min) appears here.
        let cat_totals = body["category_totals"].as_object().unwrap();
        assert_eq!(cat_totals.len(), 1, "one category in totals");
        assert_eq!(
            cat_totals
                .get("Flextime Reduction")
                .and_then(|v| v.as_i64()),
            Some(240)
        );
        assert_eq!(body["weeks_all_submitted"], false);

        let (st, body) = emp
            .get(&format!(
                "/api/v1/reports/flextime?from={}&to={}",
                monday, tuesday
            ))
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "flextime report with flextime reduction"
        );
        let rows = body["days"].as_array().unwrap();
        // Weeks are judged as a whole: Tuesday's approved entry hands the week
        // in, so the week counts toward the balance even though Wednesday to
        // Friday hold nothing. Both days keep their target — a flextime
        // reduction day is paid out of the flextime account, so it keeps its
        // target too — while neither books crediting minutes.
        assert_eq!(rows[0]["target_min"], per_day_target_minutes(39));
        assert_eq!(rows[0]["actual_min"], 0);
        assert_eq!(rows[1]["target_min"], per_day_target_minutes(39));
        assert_eq!(rows[1]["actual_min"], 0);

        let (st, _body) = emp
            .get(&format!(
                "/api/v1/reports/categories?from={}&to={}",
                monday, tuesday
            ))
            .await;
        assert_eq!(
            st,
            StatusCode::FORBIDDEN,
            "employee still needs user_id for category report"
        );

        let (st, body) = lead
            .get(&format!(
                "/api/v1/reports/categories?user_id={}&from={}&to={}",
                emp_id, monday, tuesday
            ))
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "category report includes non-crediting entries"
        );
        // Category breakdowns include all non-rejected entries regardless of
        // crediting status (user-guide: "not only crediting categories").
        let cat_arr = body.as_array().unwrap();
        assert_eq!(cat_arr.len(), 1, "one category in report");
        assert_eq!(cat_arr[0]["category"], "Flextime Reduction");
        assert_eq!(cat_arr[0]["minutes"], 240);

        let (st, csv_body) = lead
            .get_raw(&format!(
                "/api/v1/reports/month/csv?user_id={}&month={}",
                emp_id, month
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "month CSV with flextime reduction");
        assert!(
            csv_body.contains(",Total,,,,0,"),
            "CSV total must ignore non-crediting flextime reduction entries: {csv_body}"
        );
    }

    // -- Partial sick day counts worked time and removes target --
    {
        let (_lead_id, lead_pw, _emp_id, emp_pw, monday, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "2").await;
        let lead = login_change_pw(&app, "lead-2@example.com", &lead_pw).await;
        let emp = login_change_pw(&app, "emp-2@example.com", &emp_pw).await;

        let (st, body) = emp
            .post(
                "/api/v1/absences",
                &json!({
                    "kind": "sick",
                    "start_date": monday,
                    "end_date": monday,
                    "comment": "cold"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create sick leave");
        assert_eq!(body["status"], "approved");

        let (st, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": monday,
                    "start_time": "08:00",
                    "end_time": "12:00",
                    "category_id": cat_id,
                    "comment": "worked half day"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create partial sick-day entry");
        let entry_id = id(&body);

        let (st, _) = emp
            .post("/api/v1/time-entries/submit", &json!({"ids": [entry_id]}))
            .await;
        assert_eq!(st, StatusCode::OK, "submit partial sick-day entry");

        let (st, _) = lead
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [entry_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "approve partial sick-day entry");

        // Sick leave removes the target for that day. Actual remains the approved
        // worked time only; absence credit is shown separately in absence reporting.
        let month = &monday[..7];
        let (st, body) = emp
            .get(&format!("/api/v1/reports/month?month={}", month))
            .await;
        assert_eq!(st, StatusCode::OK, "month report");
        let day = body["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["date"] == monday)
            .unwrap();
        assert_eq!(day["absence"], "sick");
        assert_eq!(day["target_min"], 0);
        assert_eq!(day["actual_min"], 240);

        let (st, body) = emp
            .get(&format!(
                "/api/v1/reports/flextime?from={}&to={}",
                monday, monday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "flextime report");
        let rows = body["days"].as_array().unwrap();
        assert_eq!(rows[0]["target_min"], 0);
        // The approved Monday hands the whole week in, so the week counts
        // toward the balance: the sick day carries no target, and the hours
        // worked on it still count as worked.
        assert_eq!(rows[0]["actual_min"], 240);
    }

    // -- Reports include current day in hours and categories --
    {
        let (_lead_id, lead_pw, emp_id, emp_pw, _monday, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "3").await;
        let lead = login_change_pw(&app, "lead-3@example.com", &lead_pw).await;
        let emp = login_change_pw(&app, "emp-3@example.com", &emp_pw).await;
        let today = today();

        let (st, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": today,
                    "start_time": "00:00",
                    "end_time": "00:01",
                    "category_id": cat_id,
                    "comment": "today should report"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create today entry");
        let entry_id = id(&body);

        let (st, _) = emp
            .post("/api/v1/time-entries/submit", &json!({"ids": [entry_id]}))
            .await;
        assert_eq!(st, StatusCode::OK, "submit today entry");

        let (st, _) = lead
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [entry_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "approve today entry");

        let month = &today[..7];
        let (st, body) = emp
            .get(&format!("/api/v1/reports/month?month={month}"))
            .await;
        assert_eq!(st, StatusCode::OK, "month report");
        // Month report is now month-to-date and therefore includes today's approved entries.
        assert_eq!(body["actual_min"], 1);
        assert!(!body["category_totals"].as_object().unwrap().is_empty());
        let today_row = body["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["date"] == today)
            .unwrap();
        assert_eq!(today_row["actual_min"], 1);
        assert_eq!(today_row["entries"].as_array().unwrap().len(), 1);

        let (st, body) = emp
            .get(&format!(
                "/api/v1/reports/categories?user_id={}&from={}&to={}",
                emp_id, today, today
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "category report for today");
        let rows = body.as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["minutes"], 1);
    }

    // -- cancellation_pending absences remove day target like approved absences --
    {
        let (_lead_id, _lead_pw, emp_id, emp_pw, monday, _cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "3b").await;
        let emp = login_change_pw(&app, "emp-3b@example.com", &emp_pw).await;

        // Insert a cancellation_pending vacation absence directly to pin report semantics.
        // Time-entry validation treats this status as blocking, so reports/flextime must
        // also remove target minutes for the covered day.
        sqlx::query(
            "INSERT INTO absences(user_id, category_id, start_date, end_date, status, created_at) \
             SELECT $1, id, $2, $2, 'cancellation_pending', CURRENT_TIMESTAMP \
             FROM absence_categories WHERE slug='vacation'",
        )
        .bind(emp_id)
        .bind(Date::strptime("%Y-%m-%d", &monday).unwrap().to_sql())
        .execute(&app.state.pool)
        .await
        .unwrap();

        let month = &monday[..7];
        let (st, body) = emp
            .get(&format!("/api/v1/reports/month?month={month}"))
            .await;
        assert_eq!(st, StatusCode::OK, "month report for cancellation_pending");
        let day = body["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["date"] == monday)
            .unwrap();
        assert_eq!(day["absence"], "vacation");
        assert_eq!(day["target_min"], 0);

        let (st, body) = emp
            .get(&format!(
                "/api/v1/reports/flextime?from={}&to={}",
                monday, monday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "flextime for cancellation_pending");
        let rows = body["days"].as_array().unwrap();
        assert_eq!(rows[0]["absence"], "vacation");
        assert_eq!(rows[0]["target_min"], 0);
    }

    // -- requested absences do not remove day target before approval --
    {
        let expected_day_target = per_day_target_minutes(39);
        let (_lead_id, _lead_pw, emp_id, emp_pw, monday, _cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "3c").await;
        let emp = login_change_pw(&app, "emp-3c@example.com", &emp_pw).await;

        // Insert a requested vacation absence directly to pin report semantics.
        // Requested absences are not yet approved and therefore must NOT remove
        // target minutes in month/flextime views.
        sqlx::query(
            "INSERT INTO absences(user_id, category_id, start_date, end_date, status, created_at) \
             SELECT $1, id, $2, $2, 'requested', CURRENT_TIMESTAMP \
             FROM absence_categories WHERE slug='vacation'",
        )
        .bind(emp_id)
        .bind(Date::strptime("%Y-%m-%d", &monday).unwrap().to_sql())
        .execute(&app.state.pool)
        .await
        .unwrap();

        let month = &monday[..7];
        let (st, body) = emp
            .get(&format!("/api/v1/reports/month?month={month}"))
            .await;
        assert_eq!(st, StatusCode::OK, "month report for requested absence");
        let day = body["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["date"] == monday)
            .unwrap();
        assert!(day["absence"].is_null());
        assert_eq!(day["target_min"], expected_day_target);

        let (st, body) = emp
            .get(&format!(
                "/api/v1/reports/flextime?from={}&to={}",
                monday, monday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "flextime for requested absence");
        let rows = body["days"].as_array().unwrap();
        assert!(rows[0]["absence"].is_null());
        // Requested absences do not alter the month report above. This
        // incomplete week is after the flextime cutoff, so its balance target
        // remains zero regardless of absence status.
        assert_eq!(rows[0]["target_min"], 0);
    }

    // -- Reports ignore legacy time before user start date --
    {
        let (lead_id, lead_pw, emp_id, emp_pw, _monday, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "4").await;
        let lead = login_change_pw(&app, "lead-4@example.com", &lead_pw).await;
        let emp = login_change_pw(&app, "emp-4@example.com", &emp_pw).await;
        let legacy_date = ymd(2023, 12, 29).unwrap();
        let legacy_date_iso = legacy_date.strftime("%Y-%m-%d").to_string();

        sqlx::query(
            "INSERT INTO time_entries(user_id, entry_date, start_time, end_time, category_id, status, reviewed_by, reviewed_at) \
             VALUES ($1,$2,$3,$4,$5,'approved',$6,CURRENT_TIMESTAMP)",
        )
        .bind(emp_id)
        .bind(legacy_date.to_sql())
        .bind("08:00")
        .bind("12:00")
        .bind(cat_id)
        .bind(lead_id)
        .execute(&app.state.pool)
        .await
        .unwrap();

        let (st, body) = emp.get("/api/v1/reports/month?month=2023-12").await;
        assert_eq!(st, StatusCode::OK, "month report before start date");
        assert_eq!(body["actual_min"], 0);
        assert!(body["category_totals"].as_object().unwrap().is_empty());
        let legacy_day = body["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["date"] == legacy_date_iso)
            .unwrap();
        assert_eq!(legacy_day["target_min"], 0);
        assert_eq!(legacy_day["actual_min"], 0);
        assert!(legacy_day["entries"].as_array().unwrap().is_empty());

        let (st, body) = emp
            .get(&format!(
                "/api/v1/reports/flextime?from={}&to={}",
                legacy_date_iso, legacy_date_iso
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "flextime before start date");
        let rows = body["days"].as_array().unwrap();
        assert_eq!(rows[0]["actual_min"], 0);
        assert_eq!(rows[0]["target_min"], 0);

        let (st, body) = lead
            .get(&format!(
                "/api/v1/reports/categories?user_id={}&from={}&to={}",
                emp_id, legacy_date_iso, legacy_date_iso
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "category report before start date");
        assert!(body.as_array().unwrap().is_empty());
    }

    // -- Assistant behavior is role-based, not weekly_hours-based --
    {
        let (lead_id, _lead_pw, _emp_id, _emp_pw, _monday, _cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "assistant-role").await;
        let month = today()[..7].to_string();

        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({
                    "email":"assistant-reports@example.com",
                    "first_name":"Role",
                    "last_name":"Assistant",
                    "role":"assistant",
                    "weekly_hours":0,
                    "start_date":"2024-01-01",
                    "approver_ids":[lead_id]
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create assistant for reports");
        let assistant_id = id(&body);

        // Simulate legacy/imported inconsistency that bypasses API validation:
        // an assistant with contract hours AND a flextime carry-in balance,
        // neither of which their role can have.
        sqlx::query("UPDATE users SET weekly_hours = 39.0 WHERE id = $1")
            .bind(assistant_id)
            .execute(&app.state.pool)
            .await
            .unwrap();
        set_flextime_opening_balance(&app.state.pool, assistant_id, 120)
            .await
            .expect("seed assistant flextime balance");

        let (st, body) = admin
            .get(&format!(
                "/api/v1/reports/month?user_id={assistant_id}&month={month}"
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "assistant month report");
        assert_eq!(
            body["target_min"], 0,
            "assistant month target must remain 0"
        );
        assert_eq!(
            body["full_month_target_min"], 0,
            "assistant full-month target must remain 0"
        );

        let (st, body) = admin
            .get(&format!("/api/v1/reports/team?month={month}"))
            .await;
        assert_eq!(st, StatusCode::OK, "team report for assistant checks");
        let row = body["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["user_id"].as_i64() == Some(assistant_id))
            .expect("assistant row present in team report");
        assert!(
            row["flextime_balance_min"].is_null(),
            "assistant team flextime balance must be null"
        );
        assert!(
            row["diff_min"].is_null(),
            "assistant team monthly diff must be null"
        );
    }

    // -- Range, overtime, and team category reports enforce scope and aggregate correctly --
    {
        let (lead_id, lead_pw, emp_id, emp_pw, monday, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "6").await;
        let lead = login_change_pw(&app, "lead-6@example.com", &lead_pw).await;
        let emp = login_change_pw(&app, "emp-6@example.com", &emp_pw).await;
        let tuesday = (Date::strptime("%Y-%m-%d", &monday).unwrap() + Days::new(1))
            .strftime("%Y-%m-%d")
            .to_string();

        let (st, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": monday,
                    "start_time": "08:00",
                    "end_time": "12:00",
                    "category_id": cat_id,
                    "comment": "range approved"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create monday entry");
        let monday_entry = id(&body);

        let (st, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": tuesday,
                    "start_time": "09:00",
                    "end_time": "11:00",
                    "category_id": cat_id,
                    "comment": "range draft"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create tuesday entry");
        let tuesday_entry = id(&body);

        // Drafts are logged time too, exactly as on the time-tracking page:
        // the Reports page's "Logged" tile must not read zero for a week that
        // is booked but not handed in yet.
        let (st, draft_body) = emp
            .get(&format!(
                "/api/v1/reports/range?from={}&to={}",
                monday, tuesday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "own range report with drafts");
        assert_eq!(draft_body["logged_min"], 360, "drafts count as logged");
        assert_eq!(draft_body["actual_min"], 0, "nothing is approved yet");

        let (st, _) = emp
            .post(
                "/api/v1/time-entries/submit",
                &json!({"ids": [monday_entry, tuesday_entry]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "submit both entries");

        let (st, _) = lead
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [monday_entry]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "approve monday entry");

        let (st, range_body) = emp
            .get(&format!(
                "/api/v1/reports/range?from={}&to={}",
                monday, tuesday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "own range report");
        assert_eq!(
            range_body["actual_min"], 240,
            "range actual counts only approved time"
        );
        assert_eq!(
            range_body["logged_min"], 360,
            "logged_min includes work that is not approved yet"
        );

        let (st, _) = emp
            .get(&format!(
                "/api/v1/reports/range?user_id={lead_id}&from={}&to={}",
                monday, tuesday
            ))
            .await;
        assert_eq!(
            st,
            StatusCode::FORBIDDEN,
            "employee cannot read another user's range report"
        );

        let monday_year = &monday[..4];
        let (st, overtime_body) = emp
            .get(&format!("/api/v1/reports/overtime?year={monday_year}"))
            .await;
        assert_eq!(st, StatusCode::OK, "own overtime report");
        assert!(
            overtime_body["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["month"] == monday[..7]),
            "overtime contains the active month"
        );

        let (st, lead_team_categories) = lead
            .get(&format!(
                "/api/v1/reports/team-categories?from={}&to={}",
                monday, tuesday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "lead team category report");
        let rows = lead_team_categories.as_array().unwrap();
        assert!(rows
            .iter()
            .any(|row| row["user_id"].as_i64() == Some(emp_id)));
        let emp_row = rows
            .iter()
            .find(|row| row["user_id"].as_i64() == Some(emp_id))
            .expect("employee row in team categories");
        assert!(
            emp_row["categories"]
                .as_array()
                .unwrap()
                .iter()
                .any(|cat| cat["minutes"].as_i64().unwrap_or(0) >= 360),
            "team categories aggregate submitted and approved entry minutes"
        );
    }

    // -- Assistant overtime is empty and admin subjects are excluded from lead-scoped team categories --
    {
        let (lead_id, lead_pw, _emp_id, _emp_pw, monday, _cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "7").await;
        let lead = login_change_pw(&app, "lead-7@example.com", &lead_pw).await;

        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({
                    "email":"assistant-report@example.com",
                    "first_name":"Assist",
                    "last_name":"Report",
                    "role":"assistant",
                    "weekly_hours":0,
                    "start_date":"2024-01-01",
                    "approver_ids":[lead_id]
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create assistant report user");
        let assistant_id = id(&body);
        let assistant_pw = temp_pw(&body);
        let assistant = login_change_pw(&app, "assistant-report@example.com", &assistant_pw).await;

        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({
                    "email":"admin-report-subject@example.com",
                    "first_name":"Admin",
                    "last_name":"Subject",
                    "role":"admin",
                    "weekly_hours":39,
                    "start_date":"2024-01-01",
                    "approver_ids":[1]
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create admin subject");
        let admin_subject_id = id(&body);

        let monday_year = &monday[..4];
        let (st, assistant_overtime) = assistant
            .get(&format!("/api/v1/reports/overtime?year={monday_year}"))
            .await;
        assert_eq!(st, StatusCode::OK, "assistant overtime request succeeds");
        assert_eq!(
            assistant_overtime["rows"].as_array().unwrap().len(),
            0,
            "assistants have no overtime rows"
        );

        let (st, team_categories) = lead
            .get(&format!(
                "/api/v1/reports/team-categories?from={}&to={}",
                monday, monday
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "lead team categories loads");
        let rows = team_categories.as_array().unwrap();
        assert!(
            rows.iter()
                .any(|row| row["user_id"].as_i64() == Some(assistant_id)),
            "assistant direct report stays visible"
        );
        assert!(
            !rows
                .iter()
                .any(|row| row["user_id"].as_i64() == Some(admin_subject_id)),
            "admin subjects are excluded from lead-scoped team category reports"
        );
    }

    app.cleanup().await;
}

#[tokio::test]
async fn report_permission_guards_reject_non_reportable_users_on_every_personal_endpoint() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, _lead_pw, _emp_id, _emp_pw, monday, _cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "permission-guard").await;
    let month = monday[..7].to_string();
    let year = &monday[..4];

    let (status, pure_admin_body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "reports-pure-admin-target@example.com",
                "first_name": "Pure",
                "last_name": "ReportTarget",
                "role": "admin",
                "tracks_time": false,
                "weekly_hours": 39,
                "start_date": "2024-01-01"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create pure-admin report target");
    let pure_admin_id = id(&pure_admin_body);
    let pure_admin_password = temp_pw(&pure_admin_body);
    let pure_admin = login_change_pw(
        &app,
        "reports-pure-admin-target@example.com",
        &pure_admin_password,
    )
    .await;

    let (status, inactive_body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "reports-inactive-target@example.com",
                "first_name": "Inactive",
                "last_name": "ReportTarget",
                "role": "employee",
                "weekly_hours": 39,
                "start_date": "2024-01-01",
                "approver_ids": [lead_id]
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create inactive report target");
    let inactive_id = id(&inactive_body);
    // Archive the report target (archive sets active=FALSE; archived users are
    // still included in historical reports since they had time data).
    let (status, _) = admin
        .post(&format!("/api/v1/users/{inactive_id}/archive"), &json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "archive report target");

    let personal_paths = |target_id: i64| {
        vec![
            format!("/api/v1/reports/month?user_id={target_id}&month={month}"),
            format!("/api/v1/reports/month/csv?user_id={target_id}&month={month}"),
            format!("/api/v1/reports/range?user_id={target_id}&from={monday}&to={monday}"),
            format!("/api/v1/reports/csv?user_id={target_id}&from={monday}&to={monday}"),
            format!("/api/v1/reports/categories?user_id={target_id}&from={monday}&to={monday}"),
            format!("/api/v1/reports/overtime?user_id={target_id}&year={year}"),
            format!("/api/v1/reports/flextime?user_id={target_id}&from={monday}&to={monday}"),
        ]
    };

    for path in personal_paths(pure_admin_id) {
        assert_get_forbidden(&admin, &path, "admin cannot report on a pure-admin account").await;
    }
    for path in personal_paths(inactive_id) {
        assert_get_forbidden(&admin, &path, "admin cannot report on an inactive account").await;
    }

    let self_paths = vec![
        format!("/api/v1/reports/month?month={month}"),
        format!("/api/v1/reports/month/csv?month={month}"),
        format!("/api/v1/reports/range?from={monday}&to={monday}"),
        format!("/api/v1/reports/csv?from={monday}&to={monday}"),
        format!("/api/v1/reports/categories?user_id={pure_admin_id}&from={monday}&to={monday}"),
        format!("/api/v1/reports/overtime?year={year}"),
        format!("/api/v1/reports/flextime?from={monday}&to={monday}"),
    ];
    for path in self_paths {
        assert_get_forbidden(
            &pure_admin,
            &path,
            "pure-admin cannot default or explicitly report on themselves",
        )
        .await;
    }

    app.cleanup().await;
}

/// A non-assistant employee with `weekly_hours=0` owes no weeks
/// (`roles::has_submission_obligation`): a week they booked nothing in is no
/// gap, so the week-completeness checks (Submissions tile, team report) must
/// not flag them for it. A normal employee with unlogged past weeks is the
/// control that confirms the exemption is specific to zero hours, not a
/// blanket pass.
///
/// What they *did* book still has to be handed in. The dashboard's Team
/// submissions card shows such a person red for a draft on a due day, and the
/// reports used to call the same person done regardless.
#[tokio::test]
async fn zero_weekly_hours_employee_exempt_from_week_completeness_checks() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, lead_pw, _emp_id, _emp_pw, monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "zero-hours").await;
    let lead = login_change_pw(&app, "lead-zero-hours@example.com", &lead_pw).await;
    let month = monday[..7].to_string();

    let (st, zero_hours_body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "zero-hours-emp@example.com",
                "first_name": "Zero",
                "last_name": "Hours",
                "role": "employee",
                "weekly_hours": 0,
                "start_date": "2024-01-01",
                "approver_ids": [lead_id]
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create zero-weekly-hours employee");
    let zero_hours_id = id(&zero_hours_body);

    let (st, control_body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "normal-hours-emp@example.com",
                "first_name": "Normal",
                "last_name": "Hours",
                "role": "employee",
                "weekly_hours": 39,
                "start_date": "2024-01-01",
                "approver_ids": [lead_id]
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create normal-hours control employee");
    let control_id = id(&control_body);

    // Neither employee logs any time entries for the fully elapsed past week
    // returned by bootstrap (`monday`, two weeks ago) — the control employee
    // must be flagged "weeks missing" for it; the zero-hours employee must not.
    let (st, zero_hours_report) = admin
        .get(&format!(
            "/api/v1/reports/month?user_id={zero_hours_id}&month={month}"
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "zero-hours employee month report");
    assert_eq!(
        zero_hours_report["weeks_all_submitted"], true,
        "zero-weekly-hours employee is exempt from week-completeness checks"
    );
    assert_eq!(zero_hours_report["weeks_all_approved"], true);

    let (st, control_report) = admin
        .get(&format!(
            "/api/v1/reports/month?user_id={control_id}&month={month}"
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "control employee month report");
    assert_eq!(
        control_report["weeks_all_submitted"], false,
        "a normal employee with unlogged past weeks is still flagged (control case)"
    );

    // The team report's per-row `weeks_all_submitted` must reflect the same
    // exemption for the same reason.
    let (st, team_rows) = lead
        .get(&format!("/api/v1/reports/team?month={month}"))
        .await;
    assert_eq!(st, StatusCode::OK, "team report");
    let team_rows = team_rows["rows"].as_array().unwrap();
    let zero_hours_row = team_rows
        .iter()
        .find(|row| row["user_id"].as_i64() == Some(zero_hours_id))
        .expect("zero-hours employee present in team report");
    assert_eq!(
        zero_hours_row["weeks_all_submitted"], true,
        "team report exempts the zero-weekly-hours employee too"
    );
    let control_row = team_rows
        .iter()
        .find(|row| row["user_id"].as_i64() == Some(control_id))
        .expect("control employee present in team report");
    assert_eq!(
        control_row["weeks_all_submitted"], false,
        "team report still flags the normal-hours control employee"
    );

    // A draft on a due day is booked work that was never handed in.
    let zero_hours = login_change_pw(
        &app,
        "zero-hours-emp@example.com",
        &temp_pw(&zero_hours_body),
    )
    .await;
    let (st, draft) = zero_hours
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": monday, "start_time": "08:00", "end_time": "10:00",
                "category_id": cat_id, "comment": "booked, not handed in"
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "zero-hours employee books a draft");
    let draft_id = id(&draft);

    assert_eq!(
        submission_verdicts(&lead, zero_hours_id, &month).await,
        (json!(false), json!(false), json!(false)),
        "a draft on a due day is not handed in, in the month and the team report alike"
    );

    let (st, _) = zero_hours
        .post("/api/v1/time-entries/submit", &json!({"ids": [draft_id]}))
        .await;
    assert_eq!(st, StatusCode::OK, "hand the draft in");
    assert_eq!(
        submission_verdicts(&lead, zero_hours_id, &month).await,
        (json!(true), json!(false), json!(true)),
        "handed in and waiting for the approver"
    );

    let (st, _) = lead
        .post(
            "/api/v1/time-entries/batch-approve",
            &json!({"ids": [draft_id]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "approve the entry");
    assert_eq!(
        submission_verdicts(&lead, zero_hours_id, &month).await,
        (json!(true), json!(true), json!(true)),
        "approved"
    );

    app.cleanup().await;
}

/// What the month report (handed in, approved) and the team report (handed
/// in) say about one person's month.
async fn submission_verdicts(
    client: &TestClient,
    user_id: i64,
    month: &str,
) -> (serde_json::Value, serde_json::Value, serde_json::Value) {
    let (st, report) = client
        .get(&format!(
            "/api/v1/reports/month?user_id={user_id}&month={month}"
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "month report: {report}");
    let (st, team) = client
        .get(&format!("/api/v1/reports/team?month={month}"))
        .await;
    assert_eq!(st, StatusCode::OK, "team report: {team}");
    let team_row = team["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["user_id"].as_i64() == Some(user_id))
        .cloned()
        .expect("person present in team report");
    (
        report["weeks_all_submitted"].clone(),
        report["weeks_all_approved"].clone(),
        team_row["weeks_all_submitted"].clone(),
    )
}

/// The combined "all employees" timesheet PDF (`GET /reports/pdf` with no
/// `user_id`) must order its per-user sections by role — team leads, then
/// employees, then assistants, then admins — and alphabetically within each
/// role, matching every on-screen user roster. This mirrors
/// `roles::role_sort_rank` / `services::reports::build_team_timesheet_sections`.
///
/// The names below are chosen so a naive global-alphabetical order would give a
/// different sequence (the team lead's last name sorts last, the admin's sorts
/// first), so the assertion genuinely exercises the role grouping rather than
/// coincidental alphabetical order.
#[tokio::test]
async fn combined_timesheet_pdf_orders_sections_by_role_then_name() {
    let app = TestApp::spawn().await;
    // The seeded admin is "Test Admin" (role admin, tracks_time defaults TRUE).
    let admin = admin_login(&app).await;

    // Team lead whose last name ("Zeta") sorts last alphabetically — role rank
    // must still place them first.
    let (st, _) = admin
        .post(
            "/api/v1/users",
            &json!({"email":"tl-pdf@example.com","first_name":"Tim","last_name":"Zeta",
                "role":"team_lead","weekly_hours":39,
                "start_date":"2024-01-01","approver_ids":[1]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create team lead");

    // Two employees prove alphabetical ordering *within* the employee group.
    let (st, _) = admin
        .post(
            "/api/v1/users",
            &json!({"email":"empa-pdf@example.com","first_name":"Ann","last_name":"Alpha",
                "role":"employee","weekly_hours":39,
                "start_date":"2024-01-01","approver_ids":[1]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create employee Alpha");
    let (st, _) = admin
        .post(
            "/api/v1/users",
            &json!({"email":"empb-pdf@example.com","first_name":"Bob","last_name":"Beta",
                "role":"employee","weekly_hours":39,
                "start_date":"2024-01-01","approver_ids":[1]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create employee Beta");

    // Assistant: weekly_hours must be 0 with no fixed workdays per week.
    let (st, _) = admin
        .post(
            "/api/v1/users",
            &json!({"email":"asst-pdf@example.com","first_name":"Sam","last_name":"Sigma",
                "role":"assistant","weekly_hours":0,"workdays_per_week":null,
                "start_date":"2024-01-01","approver_ids":[1]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create assistant");

    let (st, _) = admin
        .post(
            "/api/v1/users",
            &json!({"email":"technical-admin-pdf@example.com","first_name":"Nora","last_name":"NoTime",
                "role":"admin","tracks_time":false,"weekly_hours":39,
                "start_date":"2024-01-01"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create non-tracking admin");

    // Starts well after the exported period, so like the team table the PDF
    // must not list her yet.
    let (st, _) = admin
        .post(
            "/api/v1/users",
            &json!({"email":"future-pdf@example.com","first_name":"Fay","last_name":"Future",
                "role":"employee","weekly_hours":39,
                "start_date": date_offset(60),"approver_ids":[1]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create employee starting later");

    // Omitting user_id requests the combined team export (admin scope = all).
    let from = date_offset(-7);
    let to = today();
    let (st, pdf) = admin
        .get_raw(&format!("/api/v1/reports/pdf?from={from}&to={to}"))
        .await;
    assert_eq!(st, StatusCode::OK, "combined PDF export");
    assert!(pdf.starts_with("%PDF"), "response body is a PDF");

    // Each section header embeds the user's full name in the (uncompressed)
    // content stream, so section order equals the byte order of those names.
    let position = |needle: &str| {
        pdf.find(needle)
            .unwrap_or_else(|| panic!("section for '{needle}' missing from PDF"))
    };
    let team_lead = position("Tim Zeta");
    let employee_alpha = position("Ann Alpha");
    let employee_beta = position("Bob Beta");
    let assistant = position("Sam Sigma");
    let admin_section = position("Test Admin");

    assert!(
        team_lead < employee_alpha,
        "team lead section precedes employees despite a later last name"
    );
    assert!(
        employee_alpha < employee_beta,
        "employees are alphabetical within their role group (Alpha before Beta)"
    );
    assert!(employee_beta < assistant, "employees precede the assistant");
    assert!(
        assistant < admin_section,
        "assistant precedes the admin, which sorts last despite an early last name"
    );
    assert!(
        !pdf.contains("Nora NoTime"),
        "combined PDF must exclude users with time tracking disabled"
    );
    assert!(
        !pdf.contains("Fay Future"),
        "combined PDF must exclude people whose contract starts after the period"
    );

    app.cleanup().await;
}

/// Creates and submits 5 weekday entries (Mon-Fri) starting at `monday`, each
/// exactly `minutes` long from 08:00, then decides the whole batch as the
/// given lead — approved or rejected. Local to the test below since it needs
/// to book a whole week and immediately decide it, which none of the shared
/// helpers do in one step.
async fn book_and_decide_week(
    emp: &TestClient,
    lead: &TestClient,
    monday: Date,
    cat_id: i64,
    minutes: i64,
    approve: bool,
) {
    let end_time = (hms(8, 0, 0).unwrap() + jiff::SignedDuration::from_mins(minutes))
        .strftime("%H:%M")
        .to_string();

    let mut entry_ids = Vec::new();
    for offset in 0..5i64 {
        let day = (monday + Days::new(offset))
            .strftime("%Y-%m-%d")
            .to_string();
        let (st, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": day,
                    "start_time": "08:00",
                    "end_time": end_time,
                    "category_id": cat_id,
                    "comment": "approved-weeks-gate"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create entry: {body}");
        entry_ids.push(id(&body));
    }
    let (st, body) = emp
        .post("/api/v1/time-entries/submit", &json!({"ids": entry_ids}))
        .await;
    assert_eq!(st, StatusCode::OK, "submit week: {body}");

    let (path, payload) = if approve {
        (
            "/api/v1/time-entries/batch-approve",
            json!({"ids": entry_ids}),
        )
    } else {
        (
            "/api/v1/time-entries/batch-reject",
            json!({"ids": entry_ids, "reason": "needs correction"}),
        )
    };
    let (st, body) = lead.post(path, &payload).await;
    assert_eq!(st, StatusCode::OK, "decide week: {body}");
}

/// A rejected week sitting behind the flextime cutoff must never become a
/// phantom deficit just because a *later* week got approved.
///
/// `flex_balance_cutoff_date` finds the cutoff by jumping straight to the
/// most recent fully approved week; before the fix, every balance pipeline
/// then treated that single date as a plain "count everything up to here"
/// threshold, so a rejected week sitting *before* the cutoff still charged
/// its full target against zero approved hours. This regression-guards the
/// fix: only weeks that are themselves approved contribute anything at all,
/// wherever they fall relative to the cutoff.
#[tokio::test]
async fn a_rejected_week_behind_the_cutoff_does_not_pull_the_balance_down() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, lead_pw, emp_id, emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "approved-weeks-gate").await;
    let lead = login_change_pw(&app, "lead-approved-weeks-gate@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-approved-weeks-gate@example.com", &emp_pw).await;

    // Three consecutive, already-elapsed weeks, chosen far enough back to
    // stay clear of the holidays seeded around the reference date itself
    // (`TestApp` seeds holidays only for the reference year and the next —
    // see `tests/common/app.rs` — so a date safely inside the *prior* year
    // is guaranteed holiday-free rather than merely holiday-free today).
    // Anchoring the user's start date to week A keeps the balance free of
    // any history from bootstrap's default 2024-01-01 start date. No week
    // after week C is ever touched, so it remains the most recently
    // *approved* week regardless of how many untouched weeks sit between it
    // and today — those never enter the approved set at all.
    let week_a = next_monday(-49);
    let week_b = next_monday(-42);
    let week_c = next_monday(-35);
    sqlx::query("UPDATE users SET start_date=$1 WHERE id=$2")
        .bind(week_a.to_sql())
        .bind(emp_id)
        .execute(&app.state.pool)
        .await
        .expect("anchor start date to the first of the three test weeks");

    let per_day_target = per_day_target_minutes(39); // bootstrap's default weekly_hours

    // Week A: fully approved, booked exactly at target -> nets to 0.
    book_and_decide_week(&emp, &lead, week_a, cat_id, per_day_target, true).await;
    // Week B: booked exactly at target too, but REJECTED. A week that never
    // got approved must contribute nothing — not a full week's deficit.
    book_and_decide_week(&emp, &lead, week_b, cat_id, per_day_target, false).await;
    // Week C: the most recently *approved* week (nothing later is ever
    // touched), also fully approved at target -> nets to 0. Its Sunday
    // becomes the balance cutoff.
    book_and_decide_week(&emp, &lead, week_c, cat_id, per_day_target, true).await;

    let cutoff_iso = (week_c + Days::new(6)).strftime("%Y-%m-%d").to_string();
    let (st, body) = emp
        .get(&format!(
            "/api/v1/reports/flextime?from={cutoff_iso}&to={cutoff_iso}"
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "flextime as of the cutoff: {body}");
    assert_eq!(
        body["balance_as_of"], cutoff_iso,
        "the cutoff must still land on week C's Sunday, unaffected by week B's rejection: {body}"
    );
    let days = body["days"].as_array().unwrap();
    assert_eq!(
        days[0]["cumulative_min"], 0,
        "week A and week C both net to zero; the rejected week B in between \
         must contribute nothing at all, not a full week's deficit: {body}"
    );

    app.cleanup().await;
}

fn iso(day: Date) -> String {
    day.strftime("%Y-%m-%d").to_string()
}

/// Book `minutes` from 08:00 on each of `days`, hand them in and approve them.
async fn book_and_approve_days(
    emp: &TestClient,
    lead: &TestClient,
    days: &[Date],
    cat_id: i64,
    minutes: i64,
) {
    let end_time = (hms(8, 0, 0).unwrap() + jiff::SignedDuration::from_mins(minutes))
        .strftime("%H:%M")
        .to_string();
    let mut entry_ids = Vec::new();
    for day in days {
        let (st, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": iso(*day),
                    "start_time": "08:00",
                    "end_time": end_time,
                    "category_id": cat_id,
                    "comment": "worked"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create entry: {body}");
        entry_ids.push(id(&body));
    }
    let (st, body) = emp
        .post("/api/v1/time-entries/submit", &json!({"ids": entry_ids}))
        .await;
    assert_eq!(st, StatusCode::OK, "submit entries: {body}");
    let (st, body) = lead
        .post(
            "/api/v1/time-entries/batch-approve",
            &json!({"ids": entry_ids}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "approve entries: {body}");
}

/// The flextime balance the report shows for `day`, and the date it is valid for.
async fn flextime_balance_on(client: &TestClient, day: Date) -> (i64, String) {
    let day_iso = iso(day);
    let (st, body) = client
        .get(&format!(
            "/api/v1/reports/flextime?from={day_iso}&to={day_iso}"
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "flextime report: {body}");
    let balance = body["days"][0]["cumulative_min"]
        .as_i64()
        .unwrap_or_else(|| panic!("no balance in {body}"));
    let as_of = body["balance_as_of"]
        .as_str()
        .unwrap_or_else(|| panic!("no balance date in {body}"))
        .to_string();
    (balance, as_of)
}

/// An absence request nobody has decided yet keeps its week out of the
/// flextime balance, just like a submitted entry does. Counting the week anyway
/// charged the requested day's full target against zero hours: the balance
/// showed a deficit that disappeared again the moment the request was approved.
#[tokio::test]
async fn an_undecided_absence_request_keeps_its_week_out_of_the_balance() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, lead_pw, emp_id, emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "undecided-absence").await;
    let lead = login_change_pw(&app, "lead-undecided-absence@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-undecided-absence@example.com", &emp_pw).await;

    // Two elapsed weeks in the year before the reference date, which has no
    // seeded holidays (see the previous test). The start date is anchored to
    // the first week so no older history reaches the balance.
    let settled_week = next_monday(-49);
    let week_with_request = next_monday(-42);
    sqlx::query("UPDATE users SET start_date=$1 WHERE id=$2")
        .bind(settled_week.to_sql())
        .bind(emp_id)
        .execute(&app.state.pool)
        .await
        .expect("anchor the start date to the first test week");
    let per_day_target = per_day_target_minutes(39);
    book_and_decide_week(&emp, &lead, settled_week, cat_id, per_day_target, true).await;

    // The second week: Friday requested as vacation, Monday to Thursday
    // approved with 30 minutes over the target each, two hours in all.
    let friday = week_with_request + Days::new(4);
    let (st, body) = emp
        .post(
            "/api/v1/absences",
            &json!({"kind": "vacation", "start_date": iso(friday), "end_date": iso(friday)}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "request the Friday off: {body}");
    let vacation_id = id(&body);
    let monday_to_thursday: Vec<Date> = (0..4i64)
        .map(|offset| week_with_request + Days::new(offset))
        .collect();
    book_and_approve_days(
        &emp,
        &lead,
        &monday_to_thursday,
        cat_id,
        per_day_target + 30,
    )
    .await;

    let week_sunday = week_with_request + Days::new(6);
    let (balance, as_of) = flextime_balance_on(&emp, week_sunday).await;
    assert_eq!(
        (balance, as_of),
        (0, iso(settled_week + Days::new(6))),
        "while the request waits for a decision, its week is not settled: the \
         balance must neither charge the Friday's target nor move past the first week"
    );

    let (st, body) = lead
        .post(
            &format!("/api/v1/absences/{vacation_id}/approve"),
            &json!({}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "approve the vacation: {body}");
    let (balance, as_of) = flextime_balance_on(&emp, week_sunday).await;
    assert_eq!(
        (balance, as_of),
        (120, iso(week_sunday)),
        "once approved, the week counts: the vacation day asks for no hours and \
         Monday to Thursday bring their two hours"
    );

    app.cleanup().await;
}

/// Somebody who starts in the middle of a week works a first week like any
/// other: once it is over and approved it belongs to the flextime balance.
/// Measured from the start date instead of its week, it stayed out until the
/// week after it was over as well.
///
/// A row from before the start date is hidden everywhere, so nobody can hand it
/// in or decide it. It must change neither the balance nor any verdict about
/// the month.
#[tokio::test]
async fn a_first_week_that_starts_midweek_counts_as_soon_as_it_is_over() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, lead_pw, emp_id, emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "midweek-start").await;
    let lead = login_change_pw(&app, "lead-midweek-start@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-midweek-start@example.com", &emp_pw).await;

    // The week before the one running now. A public holiday in it would change
    // the figures below with the calendar, so the test works without any.
    let first_week = week_monday(reference_date()) - Days::new(7);
    let start_date = first_week + Days::new(2);
    sqlx::query("DELETE FROM holidays")
        .execute(&app.state.pool)
        .await
        .expect("remove the seeded holidays");
    sqlx::query("UPDATE users SET start_date=$1 WHERE id=$2")
        .bind(start_date.to_sql())
        .bind(emp_id)
        .execute(&app.state.pool)
        .await
        .expect("start on the Wednesday of the last finished week");

    // Wednesday to Friday, half an hour over the target each.
    let worked_days: Vec<Date> = (0..3i64)
        .map(|offset| start_date + Days::new(offset))
        .collect();
    book_and_approve_days(
        &emp,
        &lead,
        &worked_days,
        cat_id,
        per_day_target_minutes(39) + 30,
    )
    .await;

    let week_sunday = first_week + Days::new(6);
    let settled_first_week = (3 * 30, iso(week_sunday));
    assert_eq!(
        flextime_balance_on(&emp, week_sunday).await,
        settled_first_week,
        "the approved first week counts from the day it is over"
    );
    let start_month = start_date.strftime("%Y-%m").to_string();
    let verdicts = submission_verdicts(&lead, emp_id, &start_month).await;

    // One hidden row of each open kind on the two days before the start.
    for (day, status) in [
        (first_week, "draft"),
        (first_week + Days::new(1), "submitted"),
    ] {
        sqlx::query(
            "INSERT INTO time_entries(user_id, entry_date, start_time, end_time, category_id, status) \
             VALUES ($1, $2, '08:00', '12:00', $3, $4)",
        )
        .bind(emp_id)
        .bind(day.to_sql())
        .bind(cat_id)
        .bind(status)
        .execute(&app.state.pool)
        .await
        .expect("insert a row from before the start date");
    }
    assert_eq!(
        flextime_balance_on(&emp, week_sunday).await,
        settled_first_week,
        "rows from before the start date keep no week out of the balance"
    );
    assert_eq!(
        submission_verdicts(&lead, emp_id, &start_month).await,
        verdicts,
        "rows from before the start date change no verdict about the month"
    );

    app.cleanup().await;
}

/// A day off paid for out of flextime keeps its target whether the request is
/// approved or not, so an open request of that kind holds no week back. The
/// hours worked on the other days of the same week are what pays for the day,
/// and the balance check run on approval has to see them.
#[tokio::test]
async fn a_flextime_day_off_can_be_approved_against_hours_of_its_own_week() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, lead_pw, emp_id, emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "flextime-day-off").await;
    let lead = login_change_pw(&app, "lead-flextime-day-off@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-flextime-day-off@example.com", &emp_pw).await;

    let week = next_monday(-42);
    sqlx::query("UPDATE users SET start_date=$1 WHERE id=$2")
        .bind(week.to_sql())
        .bind(emp_id)
        .execute(&app.state.pool)
        .await
        .expect("anchor the start date to the test week");
    // Monday to Thursday two hours over the target each: eight hours, enough
    // for the Friday's target of 7:48 with twelve minutes to spare.
    let per_day_target = per_day_target_minutes(39);
    let monday_to_thursday: Vec<Date> = (0..4i64).map(|offset| week + Days::new(offset)).collect();
    book_and_approve_days(
        &emp,
        &lead,
        &monday_to_thursday,
        cat_id,
        per_day_target + 120,
    )
    .await;

    let friday = week + Days::new(4);
    let (st, body) = emp
        .post(
            "/api/v1/absences",
            &json!({"kind": "flextime_reduction", "start_date": iso(friday), "end_date": iso(friday)}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "request the Friday off: {body}");
    let (st, body) = lead
        .post(
            &format!("/api/v1/absences/{}/approve", id(&body)),
            &json!({}),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::OK,
        "the week's own overtime pays for the Friday, so approving it must pass \
         the balance check: {body}"
    );

    let (balance, _) = flextime_balance_on(&emp, week + Days::new(6)).await;
    assert_eq!(balance, 4 * 120 - per_day_target);

    app.cleanup().await;
}

/// The balance and its date in one person's row of the team report.
async fn team_report_balance(lead: &TestClient, month: &str, user_id: i64) -> (i64, String) {
    let (st, report) = lead
        .get(&format!("/api/v1/reports/team?month={month}"))
        .await;
    assert_eq!(st, StatusCode::OK, "team report: {report}");
    let row = report["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["user_id"] == user_id))
        .unwrap_or_else(|| panic!("no row for user {user_id} in {report}"));
    (
        row["flextime_balance_min"]
            .as_i64()
            .unwrap_or_else(|| panic!("no balance in {row}")),
        row["flextime_balance_as_of"]
            .as_str()
            .unwrap_or_else(|| panic!("no balance date in {row}"))
            .to_string(),
    )
}

/// A daily target that is not a whole number of minutes must not lose its
/// fraction. 11.7 hours a week are 702 minutes, or 140.4 on each of five days.
/// Rounding every day to 140 asked for two minutes less than the contract each
/// week, so six weeks of 140 minutes a day read as a balance of zero instead of
/// twelve minutes short.
#[tokio::test]
async fn a_daily_target_with_a_fraction_adds_up_to_the_weekly_hours() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, lead_pw, emp_id, emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "exact-target").await;
    let lead = login_change_pw(&app, "lead-exact-target@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-exact-target@example.com", &emp_pw).await;

    // Six finished weeks, the last one ending right before the running week.
    // They cross at least one month end. Holidays would move the figures with
    // the calendar, so the test works without any.
    let this_week = week_monday(reference_date());
    let first_week = this_week - Days::new(42);
    let last_sunday = this_week - Days::new(1);
    sqlx::query("DELETE FROM holidays")
        .execute(&app.state.pool)
        .await
        .expect("remove the seeded holidays");
    sqlx::query("UPDATE users SET start_date=$1, weekly_hours=11.7 WHERE id=$2")
        .bind(first_week.to_sql())
        .bind(emp_id)
        .execute(&app.state.pool)
        .await
        .expect("11.7 hours a week from the first test week on");
    let worked_days: Vec<Date> = (0..42i64)
        .filter(|offset| offset % 7 < 5)
        .map(|offset| first_week + Days::new(offset))
        .collect();
    book_and_approve_days(&emp, &lead, &worked_days, cat_id, 140).await;

    // The time page: the days of a week add up to the weekly hours, while each
    // day card on its own asks for the same.
    let (st, week_report) = emp
        .get(&format!(
            "/api/v1/reports/range?from={}&to={}",
            iso(first_week),
            iso(first_week + Days::new(6))
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "range report: {week_report}");
    let week_days = week_report["days"].as_array().expect("days of the week");
    let sum_of = |days: &[serde_json::Value], field: &str| -> i64 {
        days.iter()
            .map(|day| day[field].as_i64().expect("whole minutes"))
            .sum()
    };
    assert_eq!(sum_of(week_days, "target_min"), 702);
    assert_eq!(week_report["target_min"], 702);
    for day in &week_days[..5] {
        assert_eq!(day["full_target_min"], 140, "{day}");
    }

    // The ledger: every row explains its own step, and no step is lost.
    let (st, ledger) = emp
        .get(&format!(
            "/api/v1/reports/flextime?from={}&to={}",
            iso(first_week),
            iso(last_sunday)
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "flextime report: {ledger}");
    let ledger_days = ledger["days"].as_array().expect("ledger days");
    for day in ledger_days {
        assert_eq!(
            day["actual_min"].as_i64().unwrap() - day["target_min"].as_i64().unwrap(),
            day["diff_min"].as_i64().unwrap(),
            "{day}"
        );
    }
    assert_eq!(sum_of(ledger_days, "target_min"), 6 * 702);
    assert_eq!(sum_of(ledger_days, "diff_min"), -12);
    assert_eq!(ledger_days.last().unwrap()["cumulative_min"], -12);

    // Asking for the last day alone seeds the balance from the months before,
    // and the team report reads it off the monthly rows. Both end up the same.
    let settled = (-12, iso(last_sunday));
    assert_eq!(flextime_balance_on(&emp, last_sunday).await, settled);
    let this_month = reference_date().strftime("%Y-%m").to_string();
    assert_eq!(
        team_report_balance(&lead, &this_month, emp_id).await,
        settled
    );

    // Each monthly row leads from the balance before it to its own.
    let mut balance = 0;
    for year in first_week.year_number()..=reference_date().year_number() {
        let (st, overtime) = emp
            .get(&format!("/api/v1/reports/overtime?year={year}"))
            .await;
        assert_eq!(st, StatusCode::OK, "overtime report: {overtime}");
        for row in overtime["rows"].as_array().expect("monthly rows") {
            balance += row["diff_min"].as_i64().unwrap();
            assert_eq!(row["cumulative_min"], balance, "{row}");
        }
    }
    assert_eq!(balance, -12);

    // 152 minutes on top leave 140, shown as 2:20. A day off is priced at 140.4
    // minutes and shown as 2:20 as well, so one day fits and two do not.
    let (st, body) = admin
        .post(
            &format!("/api/v1/users/{emp_id}/flextime-adjustments"),
            &json!({"effective_date": iso(reference_date()), "minutes": 152, "reason": "test"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "book the adjustment: {body}");
    let friday = this_week + Days::new(11);
    for (first_day, expected) in [
        (friday - Days::new(1), StatusCode::BAD_REQUEST),
        (friday, StatusCode::OK),
    ] {
        let (st, body) = emp
            .post(
                "/api/v1/absences",
                &json!({
                    "kind": "flextime_reduction",
                    "start_date": iso(first_day),
                    "end_date": iso(friday)
                }),
            )
            .await;
        assert_eq!(st, expected, "days off from {first_day}: {body}");
    }

    app.cleanup().await;
}

/// Targets are exact from 28 December 2026 on. Before that, every day was
/// rounded to whole minutes, and the balances people saw were built on it. The
/// change must not take time away from anybody: an earlier day asks for the
/// lower of the two targets, a later one for the exact target.
///
/// The dates are fixed because the rule is about one fixed day. They lie before
/// `TEST_REFERENCE_DATE`.
#[tokio::test]
async fn the_exact_target_takes_no_time_from_balances_already_shown() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, lead_pw, emp_id, emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "no-time-lost").await;
    let lead = login_change_pw(&app, "lead-no-time-lost@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-no-time-lost@example.com", &emp_pw).await;

    // Two full weeks on either side of the day the exact calculation starts.
    let first_week = ymd(2026, 12, 14).unwrap();
    let last_rounded_day = ymd(2026, 12, 27).unwrap();
    let last_day = ymd(2027, 1, 10).unwrap();
    sqlx::query("DELETE FROM holidays")
        .execute(&app.state.pool)
        .await
        .expect("remove the seeded holidays");
    sqlx::query("UPDATE users SET start_date=$1 WHERE id=$2")
        .bind(first_week.to_sql())
        .bind(emp_id)
        .execute(&app.state.pool)
        .await
        .expect("start with the first test week");
    let worked_days: Vec<Date> = (0..28i64)
        .filter(|offset| offset % 7 < 5)
        .map(|offset| first_week + Days::new(offset))
        .collect();
    book_and_approve_days(&emp, &lead, &worked_days, cat_id, 140).await;

    for (weekly_hours, before, after) in [
        // 140.4 minutes a day, once shown as 140: ten days even, as they always
        // read, then ten days that are 0.4 minutes short.
        (11.7, 0, -4),
        // 397.8 minutes a day, once shown as 398: the exact target is the lower
        // one, so it applies to all twenty days.
        (33.15, -2578, -5156),
    ] {
        sqlx::query("UPDATE users SET weekly_hours=$1 WHERE id=$2")
            .bind(weekly_hours)
            .bind(emp_id)
            .execute(&app.state.pool)
            .await
            .expect("set the weekly hours");
        assert_eq!(
            flextime_balance_on(&emp, last_rounded_day).await.0,
            before,
            "{weekly_hours}h before the exact calculation"
        );
        assert_eq!(
            flextime_balance_on(&emp, last_day).await.0,
            after,
            "{weekly_hours}h after it"
        );
    }

    app.cleanup().await;
}

/// A month still ahead of today has no worked time of its own, so the team
/// report shows the balance as it stands. It used to show the admin bookings
/// alone, dropping every hour worked so far, next to the very "as of" date the
/// current month showed with the full balance.
#[tokio::test]
async fn the_team_report_keeps_the_balance_for_a_month_still_ahead() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, lead_pw, emp_id, emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "month-ahead").await;
    let lead = login_change_pw(&app, "lead-month-ahead@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-month-ahead@example.com", &emp_pw).await;

    let week = next_monday(-42);
    sqlx::query("UPDATE users SET start_date=$1 WHERE id=$2")
        .bind(week.to_sql())
        .bind(emp_id)
        .execute(&app.state.pool)
        .await
        .expect("anchor the start date to the test week");
    // One approved week, 24 minutes over the target each day: two hours.
    let per_day_target = per_day_target_minutes(39);
    book_and_decide_week(&emp, &lead, week, cat_id, per_day_target + 24, true).await;
    let expected = (120, iso(week + Days::new(6)));

    let this_month = reference_date().strftime("%Y-%m").to_string();
    let next_month = (reference_date().last_of_month() + Days::new(1))
        .strftime("%Y-%m")
        .to_string();
    assert_eq!(
        team_report_balance(&lead, &this_month, emp_id).await,
        expected
    );
    assert_eq!(
        team_report_balance(&lead, &next_month, emp_id).await,
        expected,
        "nothing can be worked off or on before the month has begun"
    );

    app.cleanup().await;
}

/// The Submissions tile of a month report: weeks handed in, weeks counted.
async fn month_week_counts(client: &TestClient, month: &str) -> (i64, i64) {
    let (st, report) = client
        .get(&format!("/api/v1/reports/month?month={month}"))
        .await;
    assert_eq!(st, StatusCode::OK, "month report: {report}");
    (
        report["weeks_submitted"].as_i64().unwrap_or(-1),
        report["weeks_total"].as_i64().unwrap_or(-1),
    )
}

/// The Submissions tile counts only weeks that asked the person to hand
/// something in. A month that begins on a Saturday overlaps the week before it
/// by two weekend days; counting that week read as a week handed in, so an
/// employee who had handed in nothing saw "1 of 6 weeks". A booking still
/// brings a week into the count, whatever day it lies on.
#[tokio::test]
async fn the_submission_count_leaves_out_weeks_that_asked_nothing() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, _lead_pw, _emp_id, emp_pw, _default_monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "weeks-asked").await;
    let emp = login_change_pw(&app, "emp-weeks-asked@example.com", &emp_pw).await;

    // A month of the year before the reference date, which is over and has no
    // seeded holidays. Every calendar year has a month beginning on a Saturday.
    let previous_year = reference_date().year_number() - 1;
    let first_day = (1..=12)
        .filter_map(|month| ymd(previous_year, month, 1))
        .find(|day| day.weekday() == jiff::civil::Weekday::Saturday)
        .expect("every calendar year has a month that begins on a Saturday");
    let month = first_day.strftime("%Y-%m").to_string();
    let following_monday = first_day + Days::new(2);
    let weeks_with_a_weekday = {
        let mut mondays = std::collections::HashSet::new();
        let mut day = following_monday;
        while day <= first_day.last_of_month() {
            if day.weekday().to_monday_zero_offset() < 5 {
                mondays.insert(zerf::time_calc::week_monday(day));
            }
            day += Days::new(1);
        }
        mondays.len() as i64
    };

    assert_eq!(
        month_week_counts(&emp, &month).await,
        (0, weeks_with_a_weekday),
        "nothing is handed in, and the weekend the month begins with is no week of its own"
    );

    create_and_submit_entry(&emp, &iso(following_monday), cat_id).await;
    assert_eq!(
        month_week_counts(&emp, &month).await,
        (1, weeks_with_a_weekday),
        "one submitted day hands its week in"
    );

    // A draft on the first Saturday has to be handed in, so that week now counts.
    let (st, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": iso(first_day), "start_time": "08:00", "end_time": "12:00",
                "category_id": cat_id, "comment": "weekend"
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "book the Saturday: {body}");
    let saturday_entry = id(&body);
    assert_eq!(
        month_week_counts(&emp, &month).await,
        (1, weeks_with_a_weekday + 1),
        "a draft on a day off still waits to be handed in"
    );

    let (st, body) = emp
        .post(
            "/api/v1/time-entries/submit",
            &json!({"ids": [saturday_entry]}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "submit the Saturday: {body}");
    assert_eq!(
        month_week_counts(&emp, &month).await,
        (2, weeks_with_a_weekday + 1)
    );

    app.cleanup().await;
}

/// The Submissions tile counts whole weeks of the shown period. Submitting a
/// single day hands its week in, and a period that only covers part of a week
/// still counts that week as a whole — the employee submits weeks, not days.
#[tokio::test]
async fn report_counts_submitted_weeks_of_the_shown_period() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, _lead_pw, _emp_id, emp_pw, monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "week-counts").await;
    let emp = login_change_pw(&app, "emp-week-counts@example.com", &emp_pw).await;

    create_and_submit_entry(&emp, &monday, cat_id).await;

    let monday_date = Date::strptime("%Y-%m-%d", &monday).expect("monday");
    let wednesday = (monday_date + Days::new(2))
        .strftime("%Y-%m-%d")
        .to_string();

    // A range that starts on the Wednesday of the booked week: one week, in.
    let (st, report) = emp
        .get(&format!(
            "/api/v1/reports/range?from={wednesday}&to={wednesday}"
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "range report for a single day");
    assert_eq!(
        report["weeks_total"], 1,
        "a period inside one week counts that whole week"
    );
    assert_eq!(
        report["weeks_submitted"], 1,
        "one submitted day hands the whole week in"
    );

    // The following week has nothing booked at all, so it is still owed.
    let next_week_monday = (monday_date + Days::new(7))
        .strftime("%Y-%m-%d")
        .to_string();
    let next_week_tuesday = (monday_date + Days::new(8))
        .strftime("%Y-%m-%d")
        .to_string();
    let (st, report) = emp
        .get(&format!(
            "/api/v1/reports/range?from={next_week_monday}&to={next_week_tuesday}"
        ))
        .await;
    assert_eq!(st, StatusCode::OK, "range report for the unbooked week");
    assert_eq!(report["weeks_total"], 1);
    assert_eq!(
        report["weeks_submitted"], 0,
        "a week with nothing booked is not handed in"
    );

    app.cleanup().await;
}

/// The week being worked is not due before its Friday. The employee's own
/// month view must not report weeks missing while they are still working the
/// only one there is — the dashboard showed "weeks missing" every Monday to
/// Thursday — and the "x of y" count leaves it out until then as well. Handing
/// it in early is still possible and settles it ahead of time. (The last days
/// of a *finished* month stay due, see the next test.)
#[tokio::test]
async fn the_month_report_asks_for_the_week_being_worked_from_its_friday() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, lead_pw, _emp_id, _emp_pw, _monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "running-week").await;
    let lead = login_change_pw(&app, "lead-running-week@example.com", &lead_pw).await;

    let today = reference_date();
    assert!(
        today.weekday().to_monday_zero_offset() < 4,
        "the reference date must fall before the Friday of its week"
    );
    let month = today.strftime("%Y-%m").to_string();
    // Starting today leaves exactly one week of this month: the one being worked.
    let (status, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "running-week@example.com",
                "first_name": "Rita",
                "last_name": "Running",
                "role": "employee",
                "weekly_hours": 39,
                "start_date": today.strftime("%Y-%m-%d").to_string(),
                "approver_ids": [lead_id],
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create employee: {body}");
    let employee = login_change_pw(&app, "running-week@example.com", &temp_pw(&body)).await;

    let (status, report) = employee
        .get(&format!("/api/v1/reports/month?month={month}"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        report["weeks_all_submitted"],
        json!(true),
        "the week being worked is not missing before its Friday: {report}"
    );
    assert_eq!(
        report["weeks_total"],
        json!(0),
        "nor does it count towards x of y yet: {report}"
    );
    assert_eq!(
        report["current_week_status"],
        json!("draft"),
        "the open week is still shown as open: {report}"
    );

    let entry_id =
        create_and_submit_entry(&employee, &today.strftime("%Y-%m-%d").to_string(), cat_id).await;
    let (status, _) = lead
        .post(
            "/api/v1/time-entries/batch-approve",
            &json!({"ids": [entry_id]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "approve the day");

    let (status, report) = employee
        .get(&format!("/api/v1/reports/month?month={month}"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        report["weeks_all_approved"],
        json!(true),
        "handing the week in early settles it: {report}"
    );
    assert_eq!(report["current_week_status"], json!("approved"));

    app.cleanup().await;
}

/// A finished month's submission status is decided by that month's own days.
///
/// The week carrying a month's last day reaches into the next month. Judging
/// that whole week meant a draft booked on the 1st — or an entry still waiting
/// for approval there — made the month just closed look unfinished on the
/// dashboard for as long as it stayed open, while the team report (which always
/// clamped to the month) said the opposite about the very same month.
#[tokio::test]
async fn a_finished_month_is_settled_by_its_own_days() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, lead_pw, _emp_id, _emp_pw, _monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "month-edge").await;
    let lead = login_change_pw(&app, "lead-month-edge@example.com", &lead_pw).await;

    let today = reference_date();
    // The month that has just ended, and the week carrying its last day.
    let this_month_start = ymd(today.year(), today.month(), 1).expect("first of this month");
    let last_month_end = this_month_start - Days::new(1);
    let last_month = last_month_end.strftime("%Y-%m").to_string();
    let last_month_start =
        ymd(last_month_end.year(), last_month_end.month(), 1).expect("first of last month");
    let final_week_monday = zerf::time_calc::week_monday(last_month_end);
    // Start the employee in the last month's closing week so the earlier weeks
    // are trivially covered and only that week has to be handed in.
    let start_date = final_week_monday.max(last_month_start);

    let (status, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "month-edge@example.com",
                "first_name": "Mona",
                "last_name": "Monthedge",
                "role": "employee",
                "weekly_hours": 39,
                "start_date": start_date.strftime("%Y-%m-%d").to_string(),
                "approver_ids": [lead_id],
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create employee: {body}");
    let employee = login_change_pw(&app, "month-edge@example.com", &temp_pw(&body)).await;

    // Hand in and approve the month's last day — that settles its week.
    let entry_id = create_and_submit_entry(
        &employee,
        &last_month_end.strftime("%Y-%m-%d").to_string(),
        cat_id,
    )
    .await;
    let (status, body) = lead
        .post(
            "/api/v1/time-entries/batch-approve",
            &json!({"ids": [entry_id]}),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "approve the month's last day: {body}"
    );

    let (status, report) = employee
        .get(&format!("/api/v1/reports/month?month={last_month}"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        report["weeks_all_submitted"],
        json!(true),
        "the month's own days are all handed in: {report}"
    );
    assert_eq!(
        report["weeks_all_approved"],
        json!(true),
        "and all decided: {report}"
    );

    // Now book in the new month, inside the same calendar week: a draft on the
    // 1st and an entry submitted but not yet decided on the 2nd. Neither
    // belongs to the month that just closed.
    let (status, body) = employee
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": this_month_start.strftime("%Y-%m-%d").to_string(),
                "start_time": "08:00", "end_time": "12:00",
                "category_id": cat_id, "comment": "new month draft"
            }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "book a draft in the new month: {body}"
    );
    create_and_submit_entry(
        &employee,
        &(this_month_start + Days::new(1))
            .strftime("%Y-%m-%d")
            .to_string(),
        cat_id,
    )
    .await;

    let (status, report) = employee
        .get(&format!("/api/v1/reports/month?month={last_month}"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        report["weeks_all_submitted"],
        json!(true),
        "a draft in the new month cannot reopen the closed one: {report}"
    );
    assert_eq!(
        report["weeks_all_approved"],
        json!(true),
        "nor can one still awaiting a decision there: {report}"
    );
    assert_eq!(
        report["weeks_submitted"], report["weeks_total"],
        "the Submissions tile agrees: {report}"
    );

    app.cleanup().await;
}

/// The month's last day falls in a week that runs on into the new month. Nobody
/// worked on it, and the days of the new month are handed in: the week is
/// submitted, so the old month has nothing left to ask for. It used to read
/// "weeks missing" for good, on every screen, and its timesheet was never
/// archived.
#[tokio::test]
async fn a_week_handed_in_after_the_month_end_settles_the_old_month() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, lead_pw, _emp_id, _emp_pw, _monday, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "month-turn").await;
    let lead = login_change_pw(&app, "lead-month-turn@example.com", &lead_pw).await;

    // A finished month whose last day is a Monday. The year before the
    // reference date has no seeded holidays, and every calendar year has at
    // least one such month before December.
    let previous_year = reference_date().year_number() - 1;
    let month_end = (1..=11)
        .filter_map(|month| ymd(previous_year, month, 1))
        .map(|first_day| first_day.last_of_month())
        .find(|day| day.weekday() == jiff::civil::Weekday::Monday)
        .expect("every calendar year has a month before December that ends on a Monday");
    let old_month = month_end.strftime("%Y-%m").to_string();
    let new_month_day = month_end + Days::new(1);

    // Starting on that Monday leaves the old month exactly one week to judge.
    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "month-turn@example.com",
                "first_name": "Mia",
                "last_name": "Monthturn",
                "role": "employee",
                "weekly_hours": 39,
                "start_date": iso(month_end),
                "approver_ids": [lead_id],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create employee: {body}");
    let employee_id = id(&body);
    let employee = login_change_pw(&app, "month-turn@example.com", &temp_pw(&body)).await;
    let export_ready = || async {
        zerf::services::reports::all_weeks_ready_for_timesheet_export(
            &app.state.pool,
            employee_id,
            month_end.first_of_month(),
            month_end,
            month_end,
            false,
        )
        .await
        .expect("export gate")
    };

    assert_eq!(month_week_counts(&employee, &old_month).await, (0, 1));
    assert!(!export_ready().await, "nothing of the week is handed in");

    book_and_approve_days(&employee, &lead, &[new_month_day], cat_id, 240).await;

    assert_eq!(
        month_week_counts(&employee, &old_month).await,
        (1, 1),
        "the week is handed in, so the old month counts it"
    );
    let (st, report) = employee
        .get(&format!("/api/v1/reports/month?month={old_month}"))
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(report["weeks_all_submitted"], json!(true), "{report}");
    assert_eq!(report["weeks_all_approved"], json!(true), "{report}");
    assert!(
        export_ready().await,
        "and its timesheet is no longer held back"
    );

    app.cleanup().await;
}

/// Somebody who is away for the whole running week has nothing to submit, so the
/// week has no status. It used to be announced as a draft.
#[tokio::test]
async fn a_running_week_with_nothing_due_has_no_status() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, _lead_pw, _emp_id, emp_pw, _monday, _cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "away-this-week").await;
    let employee = login_change_pw(&app, "emp-away-this-week@example.com", &emp_pw).await;

    let today = reference_date();
    let running_monday = zerf::time_calc::week_monday(today);
    let month = today.strftime("%Y-%m").to_string();
    let week_status = || async {
        let (st, report) = employee
            .get(&format!("/api/v1/reports/month?month={month}"))
            .await;
        assert_eq!(st, StatusCode::OK, "month report: {report}");
        report["current_week_status"].clone()
    };
    let request_leave = |from: Date, to: Date| {
        let body = json!({"kind": "vacation", "start_date": iso(from), "end_date": iso(to)});
        let employee = &employee;
        async move {
            let (st, body) = employee.post("/api/v1/absences", &body).await;
            assert_eq!(st, StatusCode::OK, "request leave: {body}");
        }
    };

    request_leave(running_monday, running_monday + Days::new(3)).await;
    assert_eq!(
        week_status().await,
        json!("draft"),
        "the Friday is still to be worked"
    );

    request_leave(running_monday + Days::new(4), running_monday + Days::new(4)).await;
    assert_eq!(
        week_status().await,
        serde_json::Value::Null,
        "every working day is covered, so there is nothing to submit"
    );

    app.cleanup().await;
}

/// A contract's target follows the weekdays it actually works.
///
/// This is the rule fixed working days exist for. Somebody on Tuesday to Friday
/// has four working days, each worth a quarter of their week. Their Monday
/// carries nothing: a public holiday on it takes nothing away, because there
/// was nothing there to take.
///
/// The numbers: the contract is 32 hours over four days. 32 times 60 is 1920
/// minutes a week, and 1920 divided by 4 is 480 minutes a working day.
#[tokio::test]
async fn the_target_follows_the_weekdays_the_contract_works() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let start = reference_date() - Days::new(400);

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "tue-fri@example.com",
                "first_name": "Tilo", "last_name": "Dienstag",
                "role": "employee", "weekly_hours": 32.0,
                "workdays_per_week": 4,
                "start_date": start.strftime("%Y-%m-%d").to_string(),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = id(&body);

    // The admin records the days actually worked: Tuesday to Friday.
    app.state
        .db
        .work_schedules
        .set_for_user(user_id, start, &[2, 3, 4, 5], Some(1))
        .await
        .expect("record the real days");

    // Three quiet weeks in mid-February, well clear of any public holiday.
    // reference_date() is a Monday, so adding whole weeks keeps that.
    let week_a = reference_date() + Days::new(35);
    let week_b = week_a + Days::new(7);
    let week_c = week_b + Days::new(7);

    let week_target = |monday: Date| {
        let admin = &admin;
        async move {
            let (st, body) = admin
                .get(&format!(
                    "/api/v1/reports/range?user_id={user_id}&from={}&to={}",
                    monday,
                    monday + Days::new(6)
                ))
                .await;
            assert_eq!(st, StatusCode::OK, "range report: {body}");
            body["full_month_target_min"].as_i64().expect("target")
        }
    };

    assert_eq!(
        week_target(week_a).await,
        1920,
        "four working days of 480 minutes is the whole 32-hour week"
    );

    // A public holiday on a Monday this contract never works.
    let (st, body) = admin
        .post(
            "/api/v1/holidays",
            &json!({"holiday_date": week_b.to_string(), "name": "Quiet Monday"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "holiday on Monday: {body}");
    assert_eq!(
        week_target(week_b).await,
        1920,
        "a holiday on a day the contract does not work takes nothing away"
    );

    // A public holiday on a Tuesday, which this contract does work.
    let tuesday_c = week_c + Days::new(1);
    let (st, body) = admin
        .post(
            "/api/v1/holidays",
            &json!({"holiday_date": tuesday_c.to_string(), "name": "Busy Tuesday"}),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "holiday on Tuesday: {body}");
    assert_eq!(
        week_target(week_c).await,
        1440,
        "a holiday on a working day removes exactly that day: 1920 minus 480"
    );

    app.cleanup().await;
}

/// A leave day costs one of the contract's own working days, and a day it does
/// not work costs nothing at all.
///
/// The same Tuesday-to-Friday contract as above. Booking their whole week off
/// costs four leave days however the request is written: Tuesday to Friday, or
/// Monday to Friday, because the Monday was never going to be worked. Asking
/// for that Monday on its own is refused, since there is nothing on it to take
/// off.
#[tokio::test]
async fn a_leave_day_costs_one_of_the_contracts_own_working_days() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let start = reference_date() - Days::new(400);

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "tue-fri-leave@example.com",
                "first_name": "Tina", "last_name": "Dienstag",
                "role": "employee", "weekly_hours": 32.0,
                "workdays_per_week": 4,
                "start_date": start.strftime("%Y-%m-%d").to_string(),
                "approver_ids": [1],
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create: {body}");
    let user_id = id(&body);
    app.state
        .db
        .work_schedules
        .set_for_user(user_id, start, &[2, 3, 4, 5], Some(1))
        .await
        .expect("record the real days");

    // A quiet week in mid-February, well clear of any public holiday.
    let monday = reference_date() + Days::new(35);
    let tuesday = monday + Days::new(1);
    let friday = monday + Days::new(4);
    let sunday = monday + Days::new(6);

    let charged = |ranges: Vec<(Date, Date)>| {
        let pool = app.state.pool.clone();
        async move {
            zerf::services::absence_balance::counted_workdays_for_user(
                &pool, user_id, &ranges, monday, sunday,
            )
            .await
            .expect("count")
        }
    };

    assert_eq!(
        charged(vec![(tuesday, friday)]).await.len(),
        4,
        "Tuesday to Friday is this contract's whole week"
    );
    assert_eq!(
        charged(vec![(monday, friday)]).await.len(),
        4,
        "writing the request from Monday adds nothing: that day is not worked"
    );
    assert!(
        charged(vec![(monday, monday)]).await.is_empty(),
        "a Monday on its own costs no leave day"
    );

    // And the request itself is refused, rather than being accepted at a cost
    // of nothing.
    assert!(
        zerf::services::absence_balance::validate_absence_has_workday(
            &app.state.pool,
            user_id,
            monday,
            monday,
        )
        .await
        .is_err(),
        "there is nothing on that Monday to take off"
    );
    assert!(
        zerf::services::absence_balance::validate_absence_has_workday(
            &app.state.pool,
            user_id,
            tuesday,
            tuesday,
        )
        .await
        .is_ok(),
        "the Tuesday after it is a working day"
    );

    app.cleanup().await;
}

/// Somebody whose contract starts after the shown month was not part of it.
/// The team report and the category table beside it list only people who had
/// started by the month's end. A future hire used to appear as a row of zeros
/// with every week handed in, which reads like somebody who did no work.
#[tokio::test]
async fn people_who_start_after_the_month_are_not_in_the_team_report() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, lead_pw, emp_id, _emp_pw, monday, _cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "future-hire").await;
    let lead = login_change_pw(&app, "lead-future-hire@example.com", &lead_pw).await;

    let monday_date = Date::strptime("%Y-%m-%d", &monday).expect("monday");
    let month_start = monday_date.first_of_month();
    let next_month_start = (month_start + Days::new(31)).first_of_month();
    let month_end = next_month_start - Days::new(1);
    let month = month_start.strftime("%Y-%m").to_string();
    let next_month = next_month_start.strftime("%Y-%m").to_string();

    let (st, body) = admin
        .post(
            "/api/v1/users",
            &json!({
                "email": "future-hire@example.com",
                "first_name": "Fiona",
                "last_name": "Future",
                "role": "employee",
                "weekly_hours": 39,
                "start_date": next_month_start.strftime("%Y-%m-%d").to_string(),
                "approver_ids": [lead_id]
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "create future hire: {body}");
    let future_hire_id = id(&body);

    let user_ids = |rows: &serde_json::Value| -> Vec<i64> {
        rows.as_array()
            .expect("rows")
            .iter()
            .filter_map(|row| row["user_id"].as_i64())
            .collect()
    };

    for (viewer, label) in [(&lead, "lead"), (&admin, "admin")] {
        let (st, team) = viewer
            .get(&format!("/api/v1/reports/team?month={month}"))
            .await;
        assert_eq!(st, StatusCode::OK, "{label}: team report");
        let listed = user_ids(&team["rows"]);
        assert!(listed.contains(&emp_id), "{label}: employee is listed");
        assert!(
            !listed.contains(&future_hire_id),
            "{label}: nobody who starts after the month: {team}"
        );

        let (st, categories) = viewer
            .get(&format!(
                "/api/v1/reports/team-categories?from={month_start}&to={month_end}"
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "{label}: team categories");
        let listed = user_ids(&categories);
        assert!(listed.contains(&emp_id), "{label}: employee is listed");
        assert!(
            !listed.contains(&future_hire_id),
            "{label}: the category table lists the same people: {categories}"
        );
    }

    // The month the contract starts in lists them.
    let (st, team) = lead
        .get(&format!("/api/v1/reports/team?month={next_month}"))
        .await;
    assert_eq!(st, StatusCode::OK, "team report of the starting month");
    assert!(
        user_ids(&team["rows"]).contains(&future_hire_id),
        "listed from the month their contract starts: {team}"
    );

    app.cleanup().await;
}
