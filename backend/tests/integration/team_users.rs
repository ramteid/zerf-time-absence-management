//! Scoped self-service "assistant" (Aushilfe) management for non-admin team
//! leads, gated by the `allow_team_lead_manage_assistants` admin setting.

use reqwest::StatusCode;
use serde_json::json;

use crate::common::TestApp;
use crate::helpers::*;

async fn set_team_lead_assistant_management(
    app: &TestApp,
    admin: &crate::common::TestClient,
    enabled: bool,
) {
    let (st, _) = admin
        .put(
            "/api/v1/settings",
            &json!({
                "ui_language": "en",
                "time_format": "24h",
                "country": "DE",
                "region": "DE-BW",
                "allow_team_lead_manage_assistants": enabled
            }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "toggle setting");
    let _ = app; // app kept for symmetry with other helpers, unused otherwise
}

#[tokio::test]
async fn team_users_scoped_assistant_management() {
    let app = TestApp::spawn().await;
    let admin = admin_login(&app).await;

    let (lead_id, lead_pw, emp_id, _emp_pw, _monday, _cat) =
        bootstrap_team_with_suffix(&app, &admin, false, "tu1").await;
    let lead = login_change_pw(&app, "lead-tu1@example.com", &lead_pw).await;

    // -- Disabled by default; set it explicitly so the forbidden-path
    // assertions don't silently depend on the default value --
    set_team_lead_assistant_management(&app, &admin, false).await;

    // -- Disabled: every /team-users endpoint is forbidden --
    {
        let (st, _) = lead.get("/api/v1/team-users").await;
        assert_eq!(st, StatusCode::FORBIDDEN, "list forbidden while disabled");

        let (st, _) = lead
            .post(
                "/api/v1/team-users",
                &json!({"email":"asst-disabled@example.com","first_name":"Ash","last_name":"Disabled",
                    "start_date":"2024-01-01"}),
            )
            .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "create forbidden while disabled");
    }

    // Only an admin may flip the setting.
    {
        let (st, _) = lead
            .put(
                "/api/v1/settings",
                &json!({"ui_language":"en","time_format":"24h","country":"DE","region":"DE-BW",
                    "allow_team_lead_manage_assistants": true}),
            )
            .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "non-admin cannot toggle setting");
    }

    set_team_lead_assistant_management(&app, &admin, true).await;

    // -- List: lead sees self + direct report, name-only for non-assistants --
    {
        let (st, body) = lead.get("/api/v1/team-users").await;
        assert_eq!(st, StatusCode::OK);
        let rows = body.as_array().unwrap();
        assert_eq!(rows.len(), 2, "self + employee, admin excluded");

        let own_row = find_by_id(&body, lead_id).expect("lead sees own row");
        assert_eq!(own_row["can_manage"], false);
        assert!(own_row.get("email").is_none(), "own row is name-only");
        assert!(own_row.get("role").is_none());

        let emp_row = find_by_id(&body, emp_id).expect("lead sees employee row");
        assert_eq!(emp_row["can_manage"], false);
        assert!(emp_row.get("email").is_none(), "employee row is name-only");
        assert!(emp_row.get("role").is_none());
    }

    // -- Create: role and approver are always forced, client overrides ignored --
    let assistant_id;
    {
        let (st, definitions) = lead.get("/api/v1/leave-accounts").await;
        assert_eq!(
            st,
            StatusCode::OK,
            "lead can load leave-account definitions"
        );
        let leave_account_category_id = definitions
            .as_array()
            .and_then(|accounts| accounts.first())
            .and_then(|account| account["category_id"].as_i64())
            .expect("seeded leave account");
        let (st, body) = lead
            .post(
                "/api/v1/team-users",
                &json!({"email":"asst-tu1@example.com","first_name":"Ash","last_name":"Helper",
                    "leave_accounts":[{"category_id":leave_account_category_id,"base_days":10,"current_year_days":9,"next_year_days":8}],
                    "start_date":"2024-01-01",
                    "role":"admin","approver_ids":[1]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "lead creates assistant");
        assistant_id = id(&body);
        assert_eq!(
            body["user"]["role"], "assistant",
            "role forced to assistant"
        );
        let (st, accounts) = lead
            .get(&format!("/api/v1/users/{assistant_id}/leave-accounts"))
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "lead can inspect assistant leave accounts"
        );
        let account = accounts
            .as_array()
            .unwrap()
            .iter()
            .find(|account| account["category_id"] == leave_account_category_id)
            .expect("explicit assistant leave account");
        assert_eq!(account["base_days"], 10);
        assert_eq!(account["current_year_days"], 9);
        assert_eq!(account["next_year_days"], 8);
    }

    // -- List now includes the assistant with full fields --
    {
        let (st, body) = lead.get("/api/v1/team-users").await;
        assert_eq!(st, StatusCode::OK);
        let asst_row = find_by_id(&body, assistant_id).expect("assistant visible");
        assert_eq!(asst_row["can_manage"], true);
        assert_eq!(asst_row["role"], "assistant");
        assert_eq!(asst_row["email"], "asst-tu1@example.com");
    }

    // -- Get/update the assistant --
    {
        let (st, body) = lead
            .get(&format!("/api/v1/team-users/{}", assistant_id))
            .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["role"], "assistant");

        let (st, body) = lead
            .put(
                &format!("/api/v1/team-users/{}", assistant_id),
                &json!({"first_name":"Ashley"}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "lead updates own assistant");
        assert_eq!(body["first_name"], "Ashley");
    }

    // -- The hire date can be set and emptied again --
    {
        let path = format!("/api/v1/team-users/{assistant_id}");
        let (st, body) = lead.put(&path, &json!({"hire_date": "2020-03-01"})).await;
        assert_eq!(st, StatusCode::OK, "set the hire date: {body}");
        assert_eq!(body["hire_date"], "2020-03-01");
        // Leaving the field out changes nothing.
        let (st, body) = lead.put(&path, &json!({"last_name": "Helper"})).await;
        assert_eq!(st, StatusCode::OK, "unrelated save: {body}");
        assert_eq!(body["hire_date"], "2020-03-01");
        // The form sends `null` for an emptied field.
        let (st, body) = lead.put(&path, &json!({"hire_date": null})).await;
        assert_eq!(st, StatusCode::OK, "empty the hire date: {body}");
        assert!(body["hire_date"].is_null(), "{body}");
    }

    // -- Created without a choice of categories, the assistant has them all --
    {
        let (st, categories) = admin.get("/api/v1/categories/all").await;
        assert_eq!(st, StatusCode::OK);
        for category in categories.as_array().expect("categories") {
            let path = format!("/api/v1/categories/{}/users", id(category));
            let (st, user_ids) = admin.get(&path).await;
            assert_eq!(st, StatusCode::OK, "{path}");
            assert!(
                user_ids
                    .as_array()
                    .expect("user ids")
                    .iter()
                    .any(|value| value.as_i64() == Some(assistant_id)),
                "the new assistant can book on {category}"
            );
        }
    }

    // -- Lead cannot manage the employee (not an assistant) via /team-users --
    {
        let (st, _) = lead.get(&format!("/api/v1/team-users/{}", emp_id)).await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        let (st, _) = lead
            .put(
                &format!("/api/v1/team-users/{}", emp_id),
                &json!({"first_name":"Hacked"}),
            )
            .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        let (st, _) = lead
            .put(
                &format!("/api/v1/team-users/{}", emp_id),
                &json!({"active": false}),
            )
            .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        // There is no delete route at all for team leads.
        let (st, _) = lead.delete(&format!("/api/v1/team-users/{}", emp_id)).await;
        assert_eq!(st, StatusCode::METHOD_NOT_ALLOWED);
    }

    // -- A different team lead cannot manage an assistant assigned to lead 1 --
    {
        let (lead2_id, lead2_pw, _emp2_id, _emp2_pw, _monday2, _cat2) =
            bootstrap_team_with_suffix(&app, &admin, false, "tu2").await;
        let _ = lead2_id;
        let lead2 = login_change_pw(&app, "lead-tu2@example.com", &lead2_pw).await;

        let (st, _) = lead2
            .get(&format!("/api/v1/team-users/{}", assistant_id))
            .await;
        assert_eq!(
            st,
            StatusCode::FORBIDDEN,
            "unassigned assistant is inaccessible"
        );
    }

    // -- Archive, then restore, the assistant — the lead retains full
    //    control, and there is no delete route at all. --
    {
        let (st, body) = lead
            .post(
                &format!("/api/v1/team-users/{}/archive", assistant_id),
                &json!({}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "lead archives own assistant: {body}");
        assert_eq!(body["ok"], true);

        // The archived assistant stays visible (and manageable) in the list —
        // unlike every other lead-facing list, which only shows active members.
        let (st, body) = lead.get("/api/v1/team-users").await;
        assert_eq!(st, StatusCode::OK);
        let asst_row = find_by_id(&body, assistant_id)
            .expect("archived assistant remains visible for restore");
        assert_eq!(asst_row["can_manage"], true);
        assert!(
            asst_row["archived_at"].is_string(),
            "archived_at must be set in list row"
        );

        // The lead can still fetch the archived assistant.
        let (st, body) = lead
            .get(&format!("/api/v1/team-users/{}", assistant_id))
            .await;
        assert_eq!(
            st,
            StatusCode::OK,
            "archived assistant still reachable: {body}"
        );

        let (st, body) = lead
            .post(
                &format!("/api/v1/team-users/{}/restore", assistant_id),
                &json!({}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "lead restores own assistant: {body}");
        assert_eq!(body["active"], true);
        assert!(
            body["archived_at"].is_null(),
            "archived_at cleared after restore"
        );

        // No delete route exists for team leads.
        let (st, _) = lead
            .delete(&format!("/api/v1/team-users/{}", assistant_id))
            .await;
        assert_eq!(st, StatusCode::METHOD_NOT_ALLOWED);
    }

    // -- Admin is unaffected and keeps using the regular /users endpoints --
    {
        let (st, body) = admin
            .post(
                "/api/v1/users",
                &json!({"email":"admin-created-employee@example.com","first_name":"Reg","last_name":"Ular",
                    "role":"employee","weekly_hours":39,"start_date":"2024-01-01","approver_ids":[lead_id]}),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "admin still creates any role");
        assert_eq!(body["user"]["role"], "employee");
    }

    app.cleanup().await;
}
