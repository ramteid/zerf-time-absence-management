use crate::error::{AppError, AppResult};
use crate::middleware::auth::User;
use crate::report_pdf::render_timesheet_pdf;
use crate::services::reports::{
    active_reportable_team_members, assert_can_access_user, build_flextime_for_user, build_month,
    build_overtime_rows_for_year, build_range, build_range_for_page, build_team_report,
    build_team_timesheet_sections, build_timesheet_section, category_totals, team_category_report,
    validate_range, CategoryTotal, FlextimeDay, MonthReport, MonthRow, TeamReport, UserCategoryRow,
};
use crate::AppState;
use axum::{
    extract::{Query, State},
    response::Response,
    Json,
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// Flextime ledger plus the date the closing balance is stated as of (the end
/// of the user's last fully approved week). Days after that date are listed but
/// contribute neither target nor actual minutes.
#[derive(Serialize)]
pub struct FlextimeResponse {
    pub days: Vec<FlextimeDay>,
    pub balance_as_of: Date,
}

/// Monthly overtime rows plus the same cutoff date, so the dashboard tile can
/// label its balance instead of implying it is current as of today.
#[derive(Serialize)]
pub struct OvertimeResponse {
    pub rows: Vec<MonthRow>,
    pub balance_as_of: Date,
}

#[derive(Deserialize)]
pub struct MonthQuery {
    pub user_id: Option<i64>,
    pub month: String,
}

pub async fn month(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<MonthQuery>,
) -> AppResult<Json<MonthReport>> {
    // Default to the requester's own data if no user_id is specified.
    let target_user_id = query.user_id.unwrap_or(requester.id);
    assert_can_access_user(&app_state, &requester, target_user_id).await?;
    Ok(Json(
        build_month(&app_state.pool, target_user_id, &query.month).await?,
    ))
}

#[derive(Deserialize)]
pub struct CsvQuery {
    pub user_id: Option<i64>,
    pub month: Option<String>,
    pub from: Option<Date>,
    pub to: Option<Date>,
}

pub async fn month_csv(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<CsvQuery>,
) -> AppResult<Response> {
    let target_user_id = query.user_id.unwrap_or(requester.id);
    assert_can_access_user(&app_state, &requester, target_user_id).await?;
    let month = query
        .month
        .as_ref()
        .ok_or_else(|| AppError::BadRequest("month=YYYY-MM".into()))?;
    let report = build_month(&app_state.pool, target_user_id, month).await?;
    csv_response(report, target_user_id, month)
}

#[derive(Deserialize)]
pub struct RangeQuery {
    pub user_id: Option<i64>,
    pub from: Date,
    pub to: Date,
}

pub async fn range(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<RangeQuery>,
) -> AppResult<Json<MonthReport>> {
    let target_user_id = query.user_id.unwrap_or(requester.id);
    assert_can_access_user(&app_state, &requester, target_user_id).await?;
    validate_range(query.from, query.to)?;
    let label = format!("{}_to_{}", query.from, query.to);
    // The page variant: the Reports page shows the Submissions tile for a
    // custom range too, so the week counts have to come along.
    let report = build_range_for_page(
        &app_state.pool,
        target_user_id,
        query.from,
        query.to,
        &label,
    )
    .await?;
    Ok(Json(report))
}

pub async fn range_csv(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<CsvQuery>,
) -> AppResult<Response> {
    let target_user_id = query.user_id.unwrap_or(requester.id);
    assert_can_access_user(&app_state, &requester, target_user_id).await?;
    let from = query
        .from
        .ok_or_else(|| AppError::BadRequest("from is required.".into()))?;
    let to = query
        .to
        .ok_or_else(|| AppError::BadRequest("to is required.".into()))?;
    validate_range(from, to)?;
    let label = format!("{}_to_{}", from, to);
    let report = build_range(&app_state.pool, target_user_id, from, to, &label).await?;
    csv_response(report, target_user_id, &label)
}

pub async fn range_pdf(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<CsvQuery>,
) -> AppResult<Response> {
    let from = query
        .from
        .ok_or_else(|| AppError::BadRequest("from is required.".into()))?;
    let to = query
        .to
        .ok_or_else(|| AppError::BadRequest("to is required.".into()))?;
    validate_range(from, to)?;
    let label = format!("{}_to_{}", from, to);
    let language = crate::i18n::load_ui_language(&app_state.pool).await?;

    let (sections, file_label) = if let Some(target_user_id) = query.user_id {
        assert_can_access_user(&app_state, &requester, target_user_id).await?;
        let user = crate::services::users::repo_user_to_auth_user(
            app_state
                .db
                .users
                .find_by_id(target_user_id)
                .await?
                .ok_or(AppError::NotFound)?,
        );
        let section = build_timesheet_section(&app_state.pool, &user, from, to, &label).await?;
        (vec![section], format!("user-{}-{}", target_user_id, label))
    } else {
        // Omitting user_id requests the combined "All" export — leads/admins
        // only, scoped to their active team (mirrors the `categories` handler's
        // "omit user_id => team scope for leads" auth pattern).
        if !requester.is_lead() {
            return Err(AppError::Forbidden);
        }
        let sections =
            build_team_timesheet_sections(&app_state, &requester, from, to, &label).await?;
        (sections, format!("team-{}", label))
    };

    let bytes = render_timesheet_pdf(&sections, from, to, &language);
    pdf_response(bytes, &file_label)
}

#[derive(Deserialize)]
pub struct TeamQuery {
    pub month: String,
}

pub async fn team(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<TeamQuery>,
) -> AppResult<Json<TeamReport>> {
    if !requester.is_lead() {
        return Err(AppError::Forbidden);
    }
    Ok(Json(
        build_team_report(&app_state, &requester, &query.month).await?,
    ))
}

#[derive(Deserialize)]
pub struct CategoryQuery {
    pub from: Date,
    pub to: Date,
    pub user_id: Option<i64>,
}

pub async fn categories(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<CategoryQuery>,
) -> AppResult<Json<Vec<CategoryTotal>>> {
    Ok(Json(
        category_totals(&app_state, &requester, query.user_id, query.from, query.to).await?,
    ))
}

pub async fn team_categories(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<CategoryQuery>,
) -> AppResult<Json<Vec<UserCategoryRow>>> {
    if !requester.is_lead() {
        return Err(AppError::Forbidden);
    }
    Ok(Json(
        team_category_report(&app_state, &requester, query.from, query.to).await?,
    ))
}

/// Query parameters for the overtime endpoint (used by the Dashboard).
#[derive(Deserialize)]
pub struct OvertimeQuery {
    pub user_id: Option<i64>,
    pub year: Option<i32>,
}

/// Returns per-month overtime rows for the requested year, used by the
/// Dashboard to display the current flextime balance and monthly diff.
pub async fn overtime(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<OvertimeQuery>,
) -> AppResult<Json<OvertimeResponse>> {
    let target_user_id = query.user_id.unwrap_or(requester.id);
    assert_can_access_user(&app_state, &requester, target_user_id).await?;
    let year = match query.year {
        Some(y) => {
            // Sanity-check the year to prevent unreasonable computation ranges.
            if !(1970..=2100).contains(&y) {
                return Err(AppError::BadRequest("Year out of valid range.".into()));
            }
            y
        }
        None => crate::services::settings::app_current_year(&app_state.pool).await,
    };
    let (rows, balance_as_of) =
        build_overtime_rows_for_year(&app_state.pool, target_user_id, year).await?;
    Ok(Json(OvertimeResponse {
        rows,
        balance_as_of,
    }))
}

#[derive(Deserialize)]
pub struct FlextimeQuery {
    pub user_id: Option<i64>,
    pub from: Date,
    pub to: Date,
}

pub async fn flextime(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<FlextimeQuery>,
) -> AppResult<Json<FlextimeResponse>> {
    let target_user_id = query.user_id.unwrap_or(requester.id);
    assert_can_access_user(&app_state, &requester, target_user_id).await?;
    validate_range(query.from, query.to)?;

    let user: crate::middleware::auth::User = crate::services::users::repo_user_to_auth_user(
        app_state
            .db
            .users
            .find_by_id(target_user_id)
            .await?
            .ok_or(AppError::NotFound)?,
    );
    let (days, balance_as_of) =
        build_flextime_for_user(&app_state.pool, &user, query.from, query.to).await?;
    Ok(Json(FlextimeResponse {
        days,
        balance_as_of,
    }))
}

/// Query parameters for the two dashboard tiles.
#[derive(Deserialize)]
pub struct MonthTileQuery {
    /// Which month a card shows: `true` the running one, `false` the previous
    /// one. Never stored and never affects what actually gets delivered, which
    /// always tracks the previous month. Left out, the Team submissions card
    /// picks the month that needs attention (see
    /// `services::submission_status::build`) and the payroll card the previous
    /// month.
    #[serde(default)]
    pub current: Option<bool>,
}

/// Submission status for the Team submissions card: who has closed the
/// previous month, or how far the running month is. Leads only; a team lead
/// sees the people they approve, an admin everybody.
pub async fn submission_status(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<MonthTileQuery>,
) -> AppResult<Json<crate::services::submission_status::SubmissionStatus>> {
    if !requester.is_lead() {
        return Err(AppError::Forbidden);
    }
    let language = crate::i18n::load_ui_language(&app_state.pool).await?;
    Ok(Json(
        crate::services::submission_status::build(&app_state, &requester, &language, query.current)
            .await?,
    ))
}

/// What the payroll report for the tracked month holds — sick notes and the
/// assistants' hours — or, with `?current=true`, what the running month is
/// shaping up to hold. Admins only: they run and send the report, while a team
/// lead could only have been shown other teams' rows as anonymous lines.
pub async fn payroll_content(
    State(app_state): State<AppState>,
    requester: User,
    Query(query): Query<MonthTileQuery>,
) -> AppResult<Json<crate::services::payroll_report::PayrollContent>> {
    if !requester.is_admin() {
        return Err(AppError::Forbidden);
    }
    let language = crate::i18n::load_ui_language(&app_state.pool).await?;
    Ok(Json(
        crate::services::payroll_report::build_content(
            &app_state,
            &language,
            query.current.unwrap_or(false),
        )
        .await?,
    ))
}

/// Returns the list of users whose reports the requester is allowed to access.
/// Scoping mirrors the team report: leads see their direct reports + themselves,
/// admins see all active time-tracking users. Pure-admin users (tracks_time=false)
/// are excluded; inactive users are excluded.
pub async fn report_users(
    State(app_state): State<AppState>,
    requester: User,
) -> AppResult<Json<Vec<User>>> {
    if !requester.is_lead() {
        return Err(AppError::Forbidden);
    }
    let users = active_reportable_team_members(&app_state, &requester).await?;
    Ok(Json(users))
}

pub fn csv_response(r: MonthReport, uid: i64, file_label: &str) -> AppResult<Response> {
    // CSV formula-injection guard: bypass via leading spaces "  =cmd" – trim spaces then check.
    fn safe(s: &str) -> String {
        let trimmed_spaces = s.trim_start_matches(' ');
        if trimmed_spaces.starts_with(['=', '+', '-', '@', '\t', '\r']) {
            format!("'{}", s)
        } else {
            s.to_string()
        }
    }
    fn csv_err(error: csv::Error) -> AppError {
        tracing::error!(target: "zerf::reports", "CSV export failed: {error}");
        AppError::Internal("CSV export failed.".into())
    }
    let mut csv_writer = csv::Writer::from_writer(vec![]);
    csv_writer
        .write_record([
            "Date", "Weekday", "Start", "End", "Category", "Minutes", "Status", "Comment",
            "Absence", "Holiday",
        ])
        .map_err(csv_err)?;
    // Use the already break-adjusted actual_min from the report rather than
    // re-summing raw entry minutes, so the CSV Total matches the UI and the
    // documented auto-break deduction behaviour.
    let csv_total_min = r.actual_min;
    for day in &r.days {
        if day.entries.is_empty() {
            csv_writer
                .write_record([
                    day.date.to_string(),
                    day.weekday.clone(),
                    "".into(),
                    "".into(),
                    "".into(),
                    "0".into(),
                    "".into(),
                    "".into(),
                    // Use the stored category display name rather than the raw slug so admin-
                    // created categories (whose slugs are normalized identifiers like
                    // "comp_time_q3") render with their real name in the export. Seeded
                    // categories already store their canonical English name ("Vacation",
                    // "Sick Leave", ...) — consistent with how the day's weekday is
                    // exported in English regardless of UI language.
                    safe(&day.absence_name.clone().unwrap_or_default()),
                    safe(&day.holiday.clone().unwrap_or_default()),
                ])
                .map_err(csv_err)?;
        } else {
            for entry in &day.entries {
                csv_writer
                    .write_record([
                        day.date.to_string(),
                        day.weekday.clone(),
                        entry.start_time.clone(),
                        entry.end_time.clone(),
                        safe(&entry.category),
                        entry.minutes.to_string(),
                        entry.status.clone(),
                        safe(&entry.comment.clone().unwrap_or_default()),
                        // Use the stored category display name rather than the raw slug so admin-
                        // created categories (whose slugs are normalized identifiers like
                        // "comp_time_q3") render with their real name in the export. Seeded
                        // categories already store their canonical English name ("Vacation",
                        // "Sick Leave", ...) — consistent with how the day's weekday is
                        // exported in English regardless of UI language.
                        safe(&day.absence_name.clone().unwrap_or_default()),
                        safe(&day.holiday.clone().unwrap_or_default()),
                    ])
                    .map_err(csv_err)?;
            }
        }
    }
    csv_writer
        .write_record([
            "",
            "Total",
            "",
            "",
            "",
            &csv_total_min.to_string(),
            "",
            "",
            "",
            "",
        ])
        .map_err(csv_err)?;
    let csv_bytes = csv_writer.into_inner().map_err(|error| {
        tracing::error!(target: "zerf::reports", "CSV export finalize failed: {error}");
        AppError::Internal("CSV export failed.".into())
    })?;
    // Prepend the UTF-8 BOM so that Excel auto-detects the encoding and correctly
    // splits fields into columns regardless of the system locale.
    let mut data = Vec::with_capacity(3 + csv_bytes.len());
    data.extend_from_slice(b"\xEF\xBB\xBF");
    data.extend_from_slice(&csv_bytes);
    let mut response = Response::new(axum::body::Body::from(data));
    let content_type = axum::http::HeaderValue::from_str("text/csv; charset=utf-8")
        .map_err(|_| AppError::Internal("Failed to build CSV content-type header.".into()))?;
    response
        .headers_mut()
        .insert(axum::http::header::CONTENT_TYPE, content_type);
    let safe_label: String = file_label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(30)
        .collect();
    let content_disposition = format!(
        "attachment; filename=\"report-user-{}-{}.csv\"",
        uid, safe_label
    );
    response.headers_mut().insert(
        axum::http::header::CONTENT_DISPOSITION,
        axum::http::HeaderValue::from_str(&content_disposition).unwrap_or_else(|_| {
            axum::http::HeaderValue::from_static("attachment; filename=\"report.csv\"")
        }),
    );
    Ok(response)
}

/// Build an HTTP file-download response for a generated timesheet PDF.
/// `file_label` becomes the download filename verbatim (the caller assembles
/// it, e.g. `user-{id}-{range}` or `team-{range}`); it is sanitised the same
/// way `csv_response` sanitises its label so the header stays well-formed.
pub fn pdf_response(bytes: Vec<u8>, file_label: &str) -> AppResult<Response> {
    let mut response = Response::new(axum::body::Body::from(bytes));
    response.headers_mut().insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/pdf"),
    );
    let safe_label: String = file_label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(60)
        .collect();
    let content_disposition = format!("attachment; filename=\"report-{}.pdf\"", safe_label);
    response.headers_mut().insert(
        axum::http::header::CONTENT_DISPOSITION,
        axum::http::HeaderValue::from_str(&content_disposition).unwrap_or_else(|_| {
            axum::http::HeaderValue::from_static("attachment; filename=\"report.pdf\"")
        }),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::reports::{DayDetail, EntryDetail};
    use crate::time_calc::ymd;
    use axum::body::to_bytes;
    use axum::http::header;
    use std::collections::HashMap;

    #[tokio::test]
    async fn csv_response_adds_formula_injection_guard_and_headers() {
        let day = DayDetail {
            date: ymd(2026, 5, 1).unwrap(),
            weekday: "Friday".to_string(),
            entries: vec![EntryDetail {
                start_time: "08:00".to_string(),
                end_time: "10:00".to_string(),
                category: "=cmd".to_string(),
                color: "#000".to_string(),
                minutes: 120,
                counts_as_work: true,
                status: "approved".to_string(),
                comment: Some("@note".to_string()),
            }],
            actual_min: 120,
            target_min: 480,
            full_target_min: 480,
            absence: Some("+absence".to_string()),
            absence_name: Some("+absence".to_string()),
            holiday: Some("\tholiday".to_string()),
        };
        let report = MonthReport {
            user_id: 1,
            month: "2026-05".to_string(),
            days: vec![day],
            target_min: 480,
            exact_target: crate::time_calc::ExactMinutes::from_minutes(480),
            actual_min: 120,
            diff_min: -360,
            logged_min: 120,
            full_month_target_min: 480,
            weekly_hours: Vec::new(),
            category_totals: HashMap::new(),
            weeks_all_submitted: Some(true),
            weeks_all_approved: Some(true),
            weeks_submitted: None,
            weeks_total: None,
            current_week_status: None,
        };

        let response = csv_response(report, 1, "2026/05").unwrap();
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap(),
            "text/csv; charset=utf-8"
        );
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .unwrap()
                .to_str()
                .unwrap(),
            "attachment; filename=\"report-user-1-202605.csv\""
        );

        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert!(body.starts_with(&[0xEF, 0xBB, 0xBF]));

        let mut reader = csv::Reader::from_reader(&body[3..]);
        let rows: Vec<csv::StringRecord> = reader.records().map(|r| r.unwrap()).collect();
        assert_eq!(rows[0].get(4).unwrap(), "'=cmd");
        assert_eq!(rows[0].get(7).unwrap(), "'@note");
        assert_eq!(rows[0].get(8).unwrap(), "'+absence");
        assert_eq!(rows[0].get(9).unwrap(), "'\tholiday");
        assert_eq!(rows[1].get(1).unwrap(), "Total");
        assert_eq!(rows[1].get(5).unwrap(), "120");
    }
}
