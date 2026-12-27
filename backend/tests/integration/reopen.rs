//! End-to-end reopen request workflow tests running in a single container for efficiency.
//! All test cases run sequentially within the same app instance.

use reqwest::StatusCode;
use serde_json::json;

use crate::common::TestApp;
use crate::helpers::*;
use jiff::civil::Date;
use zerf::time_calc::Days;

#[tokio::test]
async fn submitting_correction_auto_rejects_zombie_reopen_request() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, lead_pw, _emp_id, emp_pw, monday_iso, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "zombie-reopen").await;
    let lead = login_change_pw(&app, "lead-zombie-reopen@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-zombie-reopen@example.com", &emp_pw).await;

    let rejected_entry_id = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
    let (status, _) = lead
        .post(
            "/api/v1/time-entries/batch-reject",
            &json!({"ids": [rejected_entry_id], "reason": "wrong category"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "reject original entry");

    let (status, body) = emp
        .post(
            "/api/v1/reopen-requests",
            &json!({"week_start": monday_iso, "reason": "please reopen"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create pending reopen request");
    assert_eq!(body["status"], "pending");
    let request_id = id(&body);

    let (status, notifications) = lead.get("/api/v1/notifications").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "lead notifications before correction"
    );
    let pending_notice = notifications
        .as_array()
        .unwrap()
        .iter()
        .find(|notification| {
            notification["reference_type"] == "reopen_request"
                && notification["reference_id"].as_i64() == Some(request_id)
        })
        .expect("lead has pending reopen notification before correction");
    assert_eq!(
        pending_notice["is_read"], false,
        "pending reopen notification starts unread"
    );

    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": monday_iso,
                "start_time": "08:00",
                "end_time": "12:00",
                "category_id": cat_id,
                "comment": "corrected entry"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create corrected entry");
    let correction_id = id(&body);
    let (status, _) = emp
        .post(
            "/api/v1/time-entries/submit",
            &json!({"ids": [correction_id]}),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "submitting correction auto-rejects stale reopen"
    );

    let (status, body) = emp.get("/api/v1/reopen-requests").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "employee reopen list after correction"
    );
    let request = find_by_id(&body, request_id).expect("auto-rejected reopen remains in history");
    assert_eq!(request["status"], "rejected");
    assert_eq!(
        request["rejection_reason"],
        "Superseded by a new week submission."
    );

    let (status, notifications) = lead.get("/api/v1/notifications").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "lead notifications after correction"
    );
    let stale_notice = notifications
        .as_array()
        .unwrap()
        .iter()
        .find(|notification| {
            notification["reference_type"] == "reopen_request"
                && notification["reference_id"].as_i64() == Some(request_id)
        })
        .expect("lead notification remains as read history");
    assert_eq!(
        stale_notice["is_read"], true,
        "auto-rejected reopen clears approver notification"
    );

    let (status, notifications) = emp.get("/api/v1/notifications").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "employee notifications after correction"
    );
    assert!(
        notifications
            .as_array()
            .unwrap()
            .iter()
            .any(|notification| {
                notification["kind"] == "reopen_rejected"
                    && notification["reference_id"].as_i64() == Some(request_id)
                    && notification["is_read"] == false
            }),
        "employee receives unread in-app rejection notice for the auto-rejected request"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn approved_correction_only_supersedes_overlapping_rejected_entries() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (_lead_id, lead_pw, emp_id, emp_pw, monday_iso, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "overlap-rejected").await;
    let lead = login_change_pw(&app, "lead-overlap-rejected@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-overlap-rejected@example.com", &emp_pw).await;
    let monday = Date::strptime("%Y-%m-%d", &monday_iso).unwrap();

    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": monday_iso,
                "start_time": "08:00",
                "end_time": "10:00",
                "category_id": cat_id,
                "comment": "rejected morning"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create rejected morning entry");
    let morning_entry_id = id(&body);
    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": monday_iso,
                "start_time": "14:00",
                "end_time": "16:00",
                "category_id": cat_id,
                "comment": "rejected afternoon"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create rejected afternoon entry");
    let afternoon_entry_id = id(&body);
    let (status, _) = emp
        .post(
            "/api/v1/time-entries/submit",
            &json!({"ids": [morning_entry_id, afternoon_entry_id]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "submit both entries");
    let (status, _) = lead
        .post(
            "/api/v1/time-entries/batch-reject",
            &json!({"ids": [morning_entry_id, afternoon_entry_id], "reason": "split correction"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "reject both entries");

    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": monday_iso,
                "start_time": "08:00",
                "end_time": "10:00",
                "category_id": cat_id,
                "comment": "corrected morning only"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create morning correction");
    let correction_id = id(&body);
    let (status, _) = emp
        .post(
            "/api/v1/time-entries/submit",
            &json!({"ids": [correction_id]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "submit morning correction");
    let (status, _) = lead
        .post(
            "/api/v1/time-entries/batch-approve",
            &json!({"ids": [correction_id]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "approve morning correction");

    let time_incomplete_dates = zerf::repository::TimeEntryDb::new(app.state.pool.clone())
        .get_incomplete_dates_in_range(emp_id, monday, monday)
        .await
        .unwrap();
    assert_eq!(
        time_incomplete_dates,
        vec![monday],
        "non-overlapping rejected afternoon entry must still mark the day incomplete"
    );
    let report_incomplete_dates = zerf::repository::ReportDb::new(app.state.pool.clone())
        .incomplete_dates_in_range(emp_id, monday, monday)
        .await
        .unwrap();
    assert!(
        report_incomplete_dates.contains(&monday),
        "report completeness must keep the day incomplete until every rejected span is corrected"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn submitted_correction_resolves_rejected_entry_only_after_approval() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;
    let (lead_id, lead_pw, emp_id, emp_pw, monday_iso, cat_id) =
        bootstrap_team_with_suffix(&app, &admin, false, "partial-rejected").await;
    let lead = login_change_pw(&app, "lead-partial-rejected@example.com", &lead_pw).await;
    let emp = login_change_pw(&app, "emp-partial-rejected@example.com", &emp_pw).await;
    let monday = Date::strptime("%Y-%m-%d", &monday_iso).unwrap();

    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": monday_iso,
                "start_time": "08:00",
                "end_time": "16:00",
                "category_id": cat_id,
                "comment": "rejected full day"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create rejected full-day entry");
    let rejected_entry_id = id(&body);
    let (status, _) = emp
        .post(
            "/api/v1/time-entries/submit",
            &json!({"ids": [rejected_entry_id]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "submit full-day entry");
    let (status, _) = lead
        .post(
            "/api/v1/time-entries/batch-reject",
            &json!({"ids": [rejected_entry_id], "reason": "partial correction required"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "reject full-day entry");

    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": monday_iso,
                "start_time": "08:00",
                "end_time": "10:00",
                "category_id": cat_id,
                "comment": "partial correction"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "create partial correction");
    let correction_id = id(&body);
    let (status, _) = emp
        .post(
            "/api/v1/time-entries/submit",
            &json!({"ids": [correction_id]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "submit partial correction");

    let time_incomplete_dates = zerf::repository::TimeEntryDb::new(app.state.pool.clone())
        .get_incomplete_dates_in_range(emp_id, monday, monday)
        .await
        .expect("load time incomplete dates");
    assert_eq!(
        time_incomplete_dates,
        vec![monday],
        "submitted correction must not close the rejected entry"
    );
    let report_incomplete_dates = zerf::repository::ReportDb::new(app.state.pool.clone())
        .incomplete_dates_in_range(emp_id, monday, monday)
        .await
        .expect("load report incomplete dates");
    assert!(
        report_incomplete_dates.contains(&monday),
        "report completeness must wait for an approved correction"
    );

    let (status, _) = lead
        .post(
            "/api/v1/time-entries/batch-reject",
            &json!({"ids": [correction_id], "reason": "still wrong"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "reject partial correction");

    let (status, entries) = emp.get("/api/v1/time-entries").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "load entries after rejecting correction"
    );
    let rejected_entry = find_by_id(&entries, rejected_entry_id).expect("rejected entry");
    let correction_entry = find_by_id(&entries, correction_id).expect("correction entry");
    assert_eq!(rejected_entry["status"], "rejected");
    assert!(rejected_entry["rejection_resolved_at"].is_null());
    assert_eq!(correction_entry["status"], "rejected");
    assert!(correction_entry["rejection_resolved_at"].is_null());

    let (status, body) = emp
        .post(
            "/api/v1/time-entries",
            &json!({
                "entry_date": monday_iso,
                "start_time": "08:00",
                "end_time": "10:00",
                "category_id": cat_id,
                "comment": "approved partial correction"
            }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "create approved correction candidate"
    );
    let approved_correction_id = id(&body);
    let (status, _) = emp
        .post(
            "/api/v1/time-entries/submit",
            &json!({"ids": [approved_correction_id]}),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "submit approved correction candidate"
    );
    let (status, _) = lead
        .post(
            "/api/v1/time-entries/batch-approve",
            &json!({"ids": [approved_correction_id]}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "approve correction");

    let time_incomplete_dates = zerf::repository::TimeEntryDb::new(app.state.pool.clone())
        .get_incomplete_dates_in_range(emp_id, monday, monday)
        .await
        .expect("load time incomplete dates after approval");
    assert_eq!(
        time_incomplete_dates,
        Vec::<Date>::new(),
        "approved correction closes the overlapping rejected rows"
    );

    let (status, entries) = emp.get("/api/v1/time-entries").await;
    assert_eq!(status, StatusCode::OK, "load entries after approval");
    let rejected_entry = find_by_id(&entries, rejected_entry_id).expect("rejected entry");
    assert_eq!(rejected_entry["status"], "rejected");
    assert!(rejected_entry["rejection_resolved_at"].is_string());
    assert_eq!(
        rejected_entry["rejection_resolved_by"].as_i64(),
        Some(lead_id)
    );

    app.cleanup().await;
}

#[tokio::test]
async fn reopen_full_workflow() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;

    // -- Auto approve also reopens non-crediting submitted entries --
    {
        let (_lead_id, _lead_pw, _emp_id, emp_pw, monday_iso, _cat_id) =
            bootstrap_team_with_suffix(&app, &admin, true, "0").await;
        let emp = login_change_pw(&app, "emp-0@example.com", &emp_pw).await;

        let (st, categories_body) = emp.get("/api/v1/categories").await;
        assert_eq!(st, StatusCode::OK, "load categories");
        let non_crediting_category_id = categories_body
            .as_array()
            .unwrap()
            .iter()
            .find(|category| category["counts_as_work"].as_bool() == Some(false))
            .and_then(|category| category["id"].as_i64())
            .expect("non-crediting category exists");

        let (st, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": monday_iso,
                    "start_time":"08:00",
                    "end_time":"12:00",
                    "category_id": non_crediting_category_id,
                    "comment":"flextime reduction"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create non-crediting entry");
        let entry_id = id(&body);

        let (st, _) = emp
            .post("/api/v1/time-entries/submit", &json!({"ids": [entry_id]}))
            .await;
        assert_eq!(st, StatusCode::OK, "submit non-crediting entry");

        let (st, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Test reason"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "auto reopen non-crediting week");
        assert_eq!(body["status"], "auto_approved");
        assert_eq!(body["entries_reopened"], 1);

        let (st, body) = emp.get("/api/v1/time-entries").await;
        assert_eq!(st, StatusCode::OK);
        let entry = find_by_id(&body, entry_id).expect("entry present after reopen");
        assert_eq!(entry["status"], "draft");
    }

    // -- Auto approve when policy set --
    {
        let (st, _) = admin
            .put(
                "/api/v1/settings",
                &json!({
                    "ui_language": "de",
                    "time_format": "24h",
                    "country": "DE",
                    "region": "DE-BW",
                    "default_weekly_hours": 39
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "set German UI language");

        let (_lead_id, lead_pw, _emp_id, emp_pw, monday_iso, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, true, "1").await;
        let emp = login_change_pw(&app, "emp-1@example.com", &emp_pw).await;
        let lead = login_change_pw(&app, "lead-1@example.com", &lead_pw).await;
        let _eid = create_and_submit_entry(&emp, &monday_iso, cat_id).await;

        let (st, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Test reason"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "auto reopen");
        assert_eq!(body["status"], "auto_approved");
        assert_eq!(body["entries_reopened"], 1);

        let (st, body) = emp.get("/api/v1/time-entries").await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body[0]["status"], "draft");

        // Auto-approval is silent by design: the requester receives no
        // notification at all about it.
        let (_, emp_notifications) = emp.get("/api/v1/notifications").await;
        assert!(
            emp_notifications.as_array().unwrap().is_empty(),
            "requester must not be notified about their own auto-approved reopen"
        );
        // The approver also gets nothing about the auto-approval specifically
        // (they may still have the earlier, unrelated submission notification).
        let (_, lead_notifications) = lead.get("/api/v1/notifications").await;
        assert!(
            !lead_notifications
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["kind"] == "reopen_auto_approved_notice"),
            "approver must not be notified about an auto-approved reopen"
        );
    }

    // -- Pending then approve --
    {
        let (_lead_id, lead_pw, _emp_id, emp_pw, monday_iso, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "2").await;
        let emp = login_change_pw(&app, "emp-2@example.com", &emp_pw).await;
        let lead = login_change_pw(&app, "lead-2@example.com", &lead_pw).await;

        let eid = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
        let (st, body) = lead
            .post("/api/v1/time-entries/batch-approve", &json!({"ids": [eid]}))
            .await;
        assert_eq!(st, StatusCode::OK, "approve before manual reopen");
        assert_eq!(body["count"], 1);

        let (st, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Need to fix an entry"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["status"], "pending");
        let req_id = id(&body);

        // Duplicate pending rejected.
        let (st, _) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Need to fix an entry"}),
            )
            .await;
        assert_eq!(st, StatusCode::CONFLICT, "duplicate rejected");

        // Lead sees it in their queue.
        let (_, body) = lead.get("/api/v1/reopen-requests/pending").await;
        assert!(has_id(&body, req_id), "lead sees request: {body:?}");

        let (st, body) = lead
            .post(
                &format!("/api/v1/reopen-requests/{}/approve", req_id),
                &json!({}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "approve");
        assert_eq!(body["entries_reopened"], 1);

        let (_, body) = emp.get("/api/v1/time-entries").await;
        assert_eq!(body[0]["status"], "draft");

        let (_, body) = emp.get("/api/v1/notifications").await;
        assert!(body
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "reopen_approved"));
    }

    // -- Submitted but unapproved weeks reopen immediately --
    {
        let (_lead_id, lead_pw, emp_id, emp_pw, monday_iso, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "2a").await;
        let emp = login_change_pw(&app, "emp-2a@example.com", &emp_pw).await;
        let lead = login_change_pw(&app, "lead-2a@example.com", &lead_pw).await;

        let entry_id = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
        let (st, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Need to fix before approval"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "submitted week reopens immediately");
        assert_eq!(body["status"], "auto_approved");
        assert_eq!(body["auto_approved"], true);
        assert_eq!(body["entries_reopened"], 1);

        let (st, body) = emp.get("/api/v1/time-entries").await;
        assert_eq!(st, StatusCode::OK);
        let entry = find_by_id(&body, entry_id).expect("entry present after immediate reopen");
        assert_eq!(entry["status"], "draft");

        let (st, body) = lead
            .get(&format!(
                "/api/v1/time-entries/all?status=submitted&user_id={emp_id}"
            ))
            .await;
        assert_eq!(st, StatusCode::OK, "load submitted entries for employee");
        assert!(
            body.as_array().unwrap().is_empty(),
            "reopened week must leave no submitted timesheet approval behind"
        );

        let (st, body) = lead.get("/api/v1/reopen-requests/pending").await;
        assert_eq!(st, StatusCode::OK, "load pending reopen queue");
        assert!(
            body.as_array()
                .unwrap()
                .iter()
                .all(|request| request["user_id"].as_i64() != Some(emp_id)),
            "submitted week reopen must not create a parallel approval request"
        );

        let (st, notifications) = lead.get("/api/v1/notifications").await;
        assert_eq!(st, StatusCode::OK, "load lead notifications");
        let submission_notification = notifications
            .as_array()
            .unwrap()
            .iter()
            .find(|notification| {
                notification["kind"] == "timesheet_submitted"
                    && notification["reference_id"].as_i64() == Some(emp_id)
            })
            .expect("submission notification exists");
        assert_eq!(
            submission_notification["is_read"], true,
            "reopening a submitted week clears the obsolete submission notification"
        );
    }

    // -- Submitted corrections do not supersede rejected rows before approval --
    {
        let (_lead_id, lead_pw, emp_id, emp_pw, monday_iso, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "2c").await;
        let emp = login_change_pw(&app, "emp-2c@example.com", &emp_pw).await;
        let lead = login_change_pw(&app, "lead-2c@example.com", &lead_pw).await;
        let monday = Date::strptime("%Y-%m-%d", &monday_iso).unwrap();

        let rejected_entry_id = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
        let (st, _) = lead
            .post(
                "/api/v1/time-entries/batch-reject",
                &json!({"ids": [rejected_entry_id], "reason": "wrong category"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "lead rejects original entry");

        let correction_id = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
        let incomplete_dates = zerf::repository::TimeEntryDb::new(app.state.pool.clone())
            .get_incomplete_dates_in_range(emp_id, monday, monday)
            .await
            .expect("load incomplete dates");
        assert!(
            incomplete_dates.contains(&monday),
            "submitted replacement must not supersede the rejected row for completeness"
        );

        let (st, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Fix submitted correction"}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "submitted correction and unresolved rejection are a mixed pending state"
        );
        assert!(
            body.to_string()
                .contains("submitted entries awaiting approval"),
            "error should direct the user to finish approval first: {body}"
        );

        let (st, entries) = emp.get("/api/v1/time-entries").await;
        assert_eq!(st, StatusCode::OK, "load entries after blocked reopen");
        let rejected_entry = find_by_id(&entries, rejected_entry_id).expect("rejected entry");
        let correction_entry = find_by_id(&entries, correction_id).expect("correction entry");
        assert_eq!(rejected_entry["status"], "rejected");
        assert!(rejected_entry["rejection_resolved_at"].is_null());
        assert_eq!(correction_entry["status"], "submitted");
    }

    // -- Superseded rejected rows do not poison approved corrections or pending reopen approval --
    {
        let (_lead_id, lead_pw, emp_id, emp_pw, monday_iso, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "2d").await;
        let emp = login_change_pw(&app, "emp-2d@example.com", &emp_pw).await;
        let lead = login_change_pw(&app, "lead-2d@example.com", &lead_pw).await;
        let monday = Date::strptime("%Y-%m-%d", &monday_iso).unwrap();

        let rejected_entry_id = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
        let (st, _) = lead
            .post(
                "/api/v1/time-entries/batch-reject",
                &json!({"ids": [rejected_entry_id], "reason": "wrong category"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "lead rejects original entry");

        let correction_id = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
        let (st, body) = lead
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [correction_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "lead approves correction");
        assert_eq!(body["count"], 1);

        let time_incomplete_dates = zerf::repository::TimeEntryDb::new(app.state.pool.clone())
            .get_incomplete_dates_in_range(emp_id, monday, monday)
            .await
            .expect("load time incomplete dates");
        assert!(
            time_incomplete_dates.is_empty(),
            "approved replacement clears reminder completeness"
        );
        let report_incomplete_dates = zerf::repository::ReportDb::new(app.state.pool.clone())
            .incomplete_dates_in_range(emp_id, monday, monday)
            .await
            .expect("load report incomplete dates");
        assert!(
            report_incomplete_dates.is_empty(),
            "approved replacement clears report completeness"
        );

        let (st, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Fix approved correction"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create pending reopen");
        assert_eq!(body["status"], "pending");
        let req_id = id(&body);

        let (st, body) = lead
            .post(
                &format!("/api/v1/reopen-requests/{req_id}/approve"),
                &json!({}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "pending reopen approval should not resurrect superseded rejected row"
        );
        assert_eq!(body["entries_reopened"], 1);

        let (st, entries) = emp.get("/api/v1/time-entries").await;
        assert_eq!(st, StatusCode::OK, "load entries after pending reopen");
        let rejected_entry = find_by_id(&entries, rejected_entry_id).expect("rejected entry");
        let correction_entry = find_by_id(&entries, correction_id).expect("correction entry");
        assert_eq!(rejected_entry["status"], "rejected");
        assert_eq!(correction_entry["status"], "draft");
    }

    // -- Mixed submitted and reviewed weeks do not auto-reopen --
    {
        let (_lead_id, lead_pw, emp_id, emp_pw, monday_iso, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "2b").await;
        let emp = login_change_pw(&app, "emp-2b@example.com", &emp_pw).await;
        let lead = login_change_pw(&app, "lead-2b@example.com", &lead_pw).await;
        let tuesday_iso = (Date::strptime("%Y-%m-%d", &monday_iso).unwrap() + Days::new(1))
            .strftime("%Y-%m-%d")
            .to_string();

        let monday_entry_id = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
        let (st, body) = emp
            .post(
                "/api/v1/time-entries",
                &json!({
                    "entry_date": tuesday_iso,
                    "start_time":"08:00",
                    "end_time":"12:00",
                    "category_id": cat_id,
                    "comment":"work"
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create second entry");
        let tuesday_entry_id = id(&body);
        let (st, _) = emp
            .post(
                "/api/v1/time-entries/submit",
                &json!({"ids": [tuesday_entry_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "submit second entry");

        let (st, body) = lead
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [monday_entry_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "approve one entry only");
        assert_eq!(body["count"], 1);

        let (st, _) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Mixed state should not auto-reopen"}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "mixed submitted and reviewed weeks are not auto-reopened"
        );

        let (st, body) = emp.get("/api/v1/time-entries").await;
        assert_eq!(
            st,
            StatusCode::OK,
            "load entries after rejected reopen attempt"
        );
        let monday_entry = find_by_id(&body, monday_entry_id).expect("monday entry present");
        let tuesday_entry = find_by_id(&body, tuesday_entry_id).expect("tuesday entry present");
        assert_eq!(monday_entry["status"], "approved");
        assert_eq!(tuesday_entry["status"], "submitted");

        let (st, body) = lead.get("/api/v1/reopen-requests/pending").await;
        assert_eq!(st, StatusCode::OK, "load pending reopen queue");
        assert!(
            body.as_array()
                .unwrap()
                .iter()
                .all(|request| request["user_id"].as_i64() != Some(emp_id)),
            "mixed state must not create a parallel edit approval"
        );
    }

    // -- Pending then reject --
    {
        let (lead_id, lead_pw, _emp_id, emp_pw, monday_iso, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "3").await;
        let emp = login_change_pw(&app, "emp-3@example.com", &emp_pw).await;
        let lead = login_change_pw(&app, "lead-3@example.com", &lead_pw).await;

        let eid = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
        let (st, body) = lead
            .post("/api/v1/time-entries/batch-approve", &json!({"ids": [eid]}))
            .await;
        assert_eq!(st, StatusCode::OK, "approve before rejected reopen");
        assert_eq!(body["count"], 1);

        let (_, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Forgot to add overtime"}),
            )
            .await;
        let req_id = id(&body);

        // Reject without reason -> 400.
        let (st, _) = lead
            .post(
                &format!("/api/v1/reopen-requests/{}/reject", req_id),
                &json!({"reason": ""}),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        let (st, _) = lead
            .post(
                &format!("/api/v1/reopen-requests/{}/reject", req_id),
                &json!({"reason": "Not necessary"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK);

        let (st, body) = emp.get("/api/v1/reopen-requests").await;
        assert_eq!(st, StatusCode::OK);
        let request = find_by_id(&body, req_id).expect("reopen request present");
        assert_eq!(request["status"], "rejected");
        assert_eq!(request["reviewed_by"], lead_id);

        let (_, body) = emp.get("/api/v1/time-entries").await;
        assert_eq!(body[0]["status"], "approved", "entry stays approved");

        let (_, body) = emp.get("/api/v1/notifications").await;
        assert!(body
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "reopen_rejected"));
    }

    // -- Empty week rejected --
    {
        let (_lead_id, _lead_pw, _emp_id, emp_pw, monday_iso, _cat_id) =
            bootstrap_team_with_suffix(&app, &admin, true, "4").await;
        let emp = login_change_pw(&app, "emp-4@example.com", &emp_pw).await;

        let (st, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso}),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "empty week rejected");
        assert!(body["error"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("no submitted, approved, or rejected entries"));
    }

    // -- Not monday rejected --
    {
        let (_lead_id, _lead_pw, _emp_id, emp_pw, _monday_iso, _cat_id) =
            bootstrap_team_with_suffix(&app, &admin, true, "5").await;
        let emp = login_change_pw(&app, "emp-5@example.com", &emp_pw).await;

        let tuesday = (next_monday(-14) + Days::new(1))
            .strftime("%Y-%m-%d")
            .to_string();
        let (st, _) = emp
            .post("/api/v1/reopen-requests", &json!({"week_start": tuesday}))
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "tuesday rejected");
    }

    // -- Lead self-service --
    {
        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({"email":"solo@example.com","first_name":"Sol","last_name":"O",
                    "role":"team_lead","weekly_hours":39,
                    "start_date":"2024-01-01","approver_ids":[1]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK);
        let lead_id = id(&body);
        let pw = temp_pw(&body);
        let lead = login_change_pw(&app, "solo@example.com", &pw).await;

        let (st, _) = admin
            .put(
                &format!("/api/v1/team-settings/{}", lead_id),
                &json!({"allow_reopen_without_approval": true, "allow_submission_without_approval": false}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "set lead policy auto");

        let (_, body) = admin.get("/api/v1/categories").await;
        let cat_id = body.as_array().unwrap()[0]["id"].as_i64().unwrap();

        let monday_iso = next_monday(-14).strftime("%Y-%m-%d").to_string();
        let _ = create_and_submit_entry(&lead, &monday_iso, cat_id).await;

        let (st, body) = lead
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Self-service reopen"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "lead self-service auto");
        assert_eq!(body["status"], "auto_approved");
    }

    // -- Employees cannot see pending queue and pure-admins cannot use reopen workflow --
    {
        let (_lead_id, _lead_pw, _emp_id, emp_pw, _monday_iso, _cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "6").await;
        let emp = login_change_pw(&app, "emp-6@example.com", &emp_pw).await;

        let (st, _) = emp.get("/api/v1/reopen-requests/pending").await;
        assert_eq!(st, StatusCode::FORBIDDEN, "employees have no pending queue");

        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({
                    "email":"pure-admin-reopen@example.com",
                    "first_name":"Pure",
                    "last_name":"Admin",
                    "role":"admin",
                    "weekly_hours":39,
                    "start_date":"2024-01-01",
                    "approver_ids":[],
                    "tracks_time": false
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create pure admin");
        let pure_admin_pw = temp_pw(&body);
        let pure_admin =
            login_change_pw(&app, "pure-admin-reopen@example.com", &pure_admin_pw).await;

        let (st, _) = pure_admin.get("/api/v1/reopen-requests").await;
        assert_eq!(
            st,
            StatusCode::FORBIDDEN,
            "pure-admin cannot list own reopen requests"
        );

        let (st, _) = pure_admin
            .post(
                "/api/v1/reopen-requests",
                &json!({
                    "week_start": next_monday(-14).strftime("%Y-%m-%d").to_string(),
                    "reason": "n/a"
                }),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::FORBIDDEN,
            "pure-admin cannot create reopen request"
        );
    }

    // -- Admin action on a pending request notifies other explicit approvers --
    {
        let (lead_one_id, lead_one_pw, emp_id, emp_pw, monday_iso, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, false, "7").await;

        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({
                    "email":"lead-7b@example.com",
                    "first_name":"LaraB",
                    "last_name":"LeadB",
                    "role":"team_lead",
                    "weekly_hours":39,
                    "start_date":"2024-01-01",
                    "approver_ids":[1]
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create second approver lead");
        let lead_two_id = id(&body);
        let lead_two_pw = temp_pw(&body);

        let (st, _) = admin
            .put(
                &format!("/api/v1/users/{emp_id}"),
                &json!({"approver_ids": [lead_one_id, lead_two_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "assign both approvers");

        let emp = login_change_pw(&app, "emp-7@example.com", &emp_pw).await;
        let lead_one = login_change_pw(&app, "lead-7@example.com", &lead_one_pw).await;
        let lead_two = login_change_pw(&app, "lead-7b@example.com", &lead_two_pw).await;

        let entry_id = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
        let (st, body) = lead_one
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [entry_id]}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "lead approves before admin-handled reopen"
        );
        assert_eq!(body["count"], 1);

        let (st, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Admin will approve this"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create pending request");
        let req_id = id(&body);

        let (st, body) = admin
            .post(
                &format!("/api/v1/reopen-requests/{req_id}/approve"),
                &json!({}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "admin approval succeeds");
        assert_eq!(body["entries_reopened"], 1);

        for lead_client in [&lead_one, &lead_two] {
            let (st, notifications) = lead_client.get("/api/v1/notifications").await;
            assert_eq!(st, StatusCode::OK, "load approver notifications");
            assert!(
                notifications
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["kind"] == "reopen_approved_by_admin"),
                "other explicit approvers are informed when admin resolves the request"
            );
        }
    }

    // -- Regression: reopening a week must not be blocked by a rejected entry
    // that now sits on a day covered by a later-approved non-sick absence.
    // Time-entry conflicts are checked at absence-approval time, not at
    // reopen time; a rejected entry no longer counts as a conflict, so the
    // approver can already approve the absence over it. The employee must
    // then still be able to reopen the week and delete the stale rejected
    // entry — reopening only resets status, it does not re-run
    // creation-time conflict checks against the entries' unchanged data.
    {
        let (_lead_id, lead_pw, _emp_id, emp_pw, monday_iso, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, true, "8").await;
        let emp = login_change_pw(&app, "emp-8@example.com", &emp_pw).await;
        let lead = login_change_pw(&app, "lead-8@example.com", &lead_pw).await;

        let entry_id = create_and_submit_entry(&emp, &monday_iso, cat_id).await;
        let (st, _) = lead
            .post(
                "/api/v1/time-entries/batch-reject",
                &json!({"ids": [entry_id], "reason": "wrong category"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "lead rejects the entry");

        let (st, body) = emp
            .post(
                "/api/v1/absences",
                &json!({"kind":"vacation","start_date": monday_iso,"end_date": monday_iso}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "vacation can be requested over a rejected entry's day"
        );
        let absence_id = id(&body);

        let (st, _) = lead
            .post(
                &format!("/api/v1/absences/{absence_id}/approve"),
                &json!({}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "approval succeeds because the conflicting entry is rejected, not active"
        );

        let (st, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Remove the entry rejected due to the vacation conflict"}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "reopen must succeed even though the week's only entry now sits on an approved-absence day"
        );
        assert_eq!(body["entries_reopened"], 1);

        let (st, body) = emp.get("/api/v1/time-entries").await;
        assert_eq!(st, StatusCode::OK, "list own entries after reopen");
        let reopened_entry =
            find_by_id(&body, entry_id).expect("previously rejected entry present after reopen");
        assert_eq!(
            reopened_entry["status"], "draft",
            "reopen resets the rejected entry back to draft"
        );

        let (st, _) = emp
            .post("/api/v1/time-entries/submit", &json!({"ids": [entry_id]}))
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "reopened draft on an approved vacation day cannot be submitted unchanged"
        );

        sqlx::query("UPDATE time_entries SET status='submitted' WHERE id=$1")
            .bind(entry_id)
            .execute(&app.state.pool)
            .await
            .expect("force legacy submitted conflict");
        let (st, _) = lead
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [entry_id]}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::BAD_REQUEST,
            "submitted legacy conflict cannot be approved over vacation"
        );
        sqlx::query("UPDATE time_entries SET status='draft' WHERE id=$1")
            .bind(entry_id)
            .execute(&app.state.pool)
            .await
            .expect("restore draft for deletion");

        let (st, _) = emp
            .delete(&format!("/api/v1/time-entries/{entry_id}"))
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "the draft entry can now be deleted, resolving the conflict as documented"
        );
    }

    // -- Regression: reopening a week must not be blocked by a submitted
    // entry whose category was deactivated after submission. Deactivating a
    // category only blocks *new* entries; it must not retroactively lock an
    // existing week out of the reopen workflow.
    {
        let (_lead_id, lead_pw, _emp_id, emp_pw, monday_iso, cat_id) =
            bootstrap_team_with_suffix(&app, &admin, true, "9").await;
        let emp = login_change_pw(&app, "emp-9@example.com", &emp_pw).await;
        let lead = login_change_pw(&app, "lead-9@example.com", &lead_pw).await;

        let (st, body) = admin
            .post(
                "/api/v1/categories",
                &json!({"name": "Soon Deactivated 9", "color": "#334455"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "create dedicated category");
        let dedicated_cat_id = id(&body);

        let entry_id = create_and_submit_entry(&emp, &monday_iso, dedicated_cat_id).await;
        let (st, _) = lead
            .post(
                "/api/v1/time-entries/batch-approve",
                &json!({"ids": [entry_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "lead approves the entry");

        let (st, _) = admin
            .put(
                &format!("/api/v1/categories/{dedicated_cat_id}"),
                &json!({
                    "name": "Soon Deactivated 9",
                    "color": "#334455",
                    "active": false
                }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "admin deactivates the category");

        let (st, body) = emp
            .post(
                "/api/v1/reopen-requests",
                &json!({"week_start": monday_iso, "reason": "Category was deactivated after approval"}),
            )
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "reopen must succeed even though the entry's category is now inactive"
        );
        assert_eq!(body["entries_reopened"], 1);

        let (st, body) = emp.get("/api/v1/time-entries").await;
        assert_eq!(st, StatusCode::OK, "list own entries after reopen");
        let reopened_entry = find_by_id(&body, entry_id)
            .expect("entry present after reopen despite inactive category");
        assert_eq!(
            reopened_entry["status"], "draft",
            "reopen resets the approved entry back to draft"
        );
        // The employee's category list no longer holds this category, so the
        // entry has to bring its name and colour along.
        assert_eq!(reopened_entry["category_name"], "Soon Deactivated 9");
        assert_eq!(reopened_entry["category_color"], "#334455");

        // The reopened entry can be corrected and keeps its category.
        let correction = |category_id: i64| {
            json!({
                "entry_date": monday_iso, "start_time": "08:00", "end_time": "11:00",
                "category_id": category_id, "comment": "corrected"
            })
        };
        let entry_path = format!("/api/v1/time-entries/{entry_id}");
        let (st, body) = emp.put(&entry_path, &correction(dedicated_cat_id)).await;
        assert_eq!(
            st,
            StatusCode::OK,
            "times can be corrected on the entry's own category: {body}"
        );
        assert_eq!(body["end_time"], "11:00");
        assert_eq!(body["category_id"], dedicated_cat_id);

        // Nothing new can be booked on it, and once the entry has left the
        // category it cannot return.
        let (st, body) = emp
            .post("/api/v1/time-entries", &correction(dedicated_cat_id))
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "new entry refused: {body}");
        let (st, body) = emp.put(&entry_path, &correction(cat_id)).await;
        assert_eq!(st, StatusCode::OK, "move to an active category: {body}");
        let (st, body) = emp.put(&entry_path, &correction(dedicated_cat_id)).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "no way back: {body}");
    }

    app.cleanup().await;
}
