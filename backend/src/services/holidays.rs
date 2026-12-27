use crate::error::{AppError, AppResult};
use crate::time_calc::CalendarNumbers;
use jiff::civil::Date;
use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};

/// A single holiday from the Nager.Date API.
#[derive(Clone, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct NagerHoliday {
    pub date: Date,
    pub local_name: String,
    pub name: String,
    /// County codes like ["DE-BW","DE-BY"]. null means nation-wide.
    pub counties: Option<Vec<String>>,
}

/// A country entry from the Nager.Date AvailableCountries API.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NagerCountry {
    pub country_code: String,
    pub name: String,
}

pub struct PreparedHoliday {
    pub holiday_date: Date,
    pub name: String,
    pub local_name: String,
    pub year: i32,
}

const NAGER_BASE_URL: &str = "https://date.nager.at/api/v3";

/// Longest wait for one answer from the holiday API. It normally answers
/// within a second. Without a limit a connection that stalls would keep the
/// weekly holiday run, and an admin's settings page, waiting for good.
const NAGER_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// Requests one JSON document from the holiday API.
async fn fetch_nager_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, AppError> {
    fetch_json_within(url, NAGER_REQUEST_TIMEOUT).await
}

/// Requests one JSON document and gives up after `time_limit`. The limit
/// covers the whole exchange: connecting, the status line and the body.
async fn fetch_json_within<T: serde::de::DeserializeOwned>(
    url: &str,
    time_limit: std::time::Duration,
) -> Result<T, AppError> {
    let client = reqwest::Client::builder()
        .timeout(time_limit)
        .build()
        .map_err(|e| AppError::Internal(format!("Nager API client could not be built: {e}")))?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Nager API request failed: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::Internal(format!(
            "Nager API returned status {}",
            resp.status()
        )));
    }
    resp.json()
        .await
        .map_err(|e| AppError::Internal(format!("Nager parse failed: {e}")))
}

fn prepared_holiday_from_tuple(
    year: i32,
    (holiday_date, name, local_name): (Date, String, String),
) -> PreparedHoliday {
    PreparedHoliday {
        holiday_date,
        name,
        local_name,
        year,
    }
}

fn prepared_holidays_match_existing_auto(
    existing: &[crate::repository::Holiday],
    prepared: &[PreparedHoliday],
) -> bool {
    // Collect the set of dates occupied by manual holidays. When a manual
    // holiday shadows a date that the API also returns, `replace_auto_holidays`
    // skips that date via ON CONFLICT DO NOTHING, so an auto row for that
    // date will never exist. Excluding such dates from the prepared list
    // ensures the comparison converges instead of triggering a fruitless
    // delete+reinsert cycle on every startup/scheduler tick.
    let manual_dates: std::collections::HashSet<_> = existing
        .iter()
        .filter(|h| !h.is_auto)
        .map(|h| h.holiday_date)
        .collect();

    let mut existing_auto: Vec<_> = existing
        .iter()
        .filter(|holiday| holiday.is_auto)
        .map(|holiday| {
            (
                holiday.holiday_date,
                holiday.name.as_str(),
                holiday.local_name.as_deref().unwrap_or(""),
            )
        })
        .collect();
    let mut prepared_rows: Vec<_> = prepared
        .iter()
        .filter(|holiday| !manual_dates.contains(&holiday.holiday_date))
        .map(|holiday| {
            (
                holiday.holiday_date,
                holiday.name.as_str(),
                holiday.local_name.as_str(),
            )
        })
        .collect();
    existing_auto.sort_unstable();
    prepared_rows.sort_unstable();
    existing_auto == prepared_rows
}

pub async fn fetch_available_countries() -> Result<Vec<NagerCountry>, AppError> {
    fetch_nager_json(&format!("{}/AvailableCountries", NAGER_BASE_URL)).await
}

fn collect_region_codes(holidays: &[NagerHoliday]) -> Vec<String> {
    let region_codes: std::collections::BTreeSet<String> = holidays
        .iter()
        .filter_map(|holiday| holiday.counties.as_ref())
        .flatten()
        .cloned()
        .collect();
    region_codes.into_iter().collect()
}

fn filter_holidays_by_region(
    holidays: Vec<NagerHoliday>,
    region: &str,
) -> Vec<(Date, String, String)> {
    holidays
        .into_iter()
        .filter(|holiday| {
            if region.is_empty() {
                return holiday.counties.is_none();
            }
            holiday
                .counties
                .as_ref()
                .is_none_or(|codes| codes.iter().any(|code| code == region))
        })
        .map(|holiday| (holiday.date, holiday.name, holiday.local_name))
        .collect()
}

fn validate_region_selection(region: &str, available_regions: &[String]) -> AppResult<()> {
    if region.is_empty() || available_regions.iter().any(|code| code == region) {
        return Ok(());
    }

    Err(AppError::BadRequest(
        "Selected region is not valid for this country.".into(),
    ))
}

/// Fetch raw holidays from the Nager.Date API for a given country and year.
async fn fetch_nager_holidays(country: &str, year: i32) -> Result<Vec<NagerHoliday>, AppError> {
    let url = format!("{}/PublicHolidays/{}/{}", NAGER_BASE_URL, year, country);
    fetch_nager_json(&url).await
}

/// Fetch holidays from https://date.nager.at for a given year and country.
/// Optionally filter by region (e.g. "DE-BW").
pub async fn fetch_holidays_for_year(
    country: &str,
    region: &str,
    year: i32,
) -> Result<Vec<(Date, String, String)>, AppError> {
    let holidays = fetch_nager_holidays(country, year).await?;

    Ok(filter_holidays_by_region(holidays, region))
}

pub async fn fetch_available_regions(
    pool: &crate::db::DatabasePool,
    country: &str,
) -> AppResult<Vec<String>> {
    // Normalize and validate the country code before it reaches the external
    // URL, mirroring `update_admin_settings`/`prepare_holiday_refresh`. This
    // keeps a user-supplied path parameter from being interpolated raw into the
    // upstream request path.
    let normalized_country = country.trim().to_uppercase();
    if normalized_country.len() != 2 || !normalized_country.chars().all(|c| c.is_ascii_alphabetic())
    {
        return Err(AppError::BadRequest(
            "Country must be a 2-letter ISO code.".into(),
        ));
    }
    let year = crate::services::settings::app_current_year(pool).await;
    let current = fetch_nager_holidays(&normalized_country, year).await?;
    let next = fetch_nager_holidays(&normalized_country, year + 1)
        .await
        .unwrap_or_default();
    let mut combined = current;
    combined.extend(next);
    Ok(collect_region_codes(&combined))
}

/// Fetch the holidays of `year` and the year after it for a country and region
/// that are about to be stored.
pub async fn prepare_holiday_refresh(
    country: &str,
    region: &str,
    year: i32,
) -> AppResult<Vec<PreparedHoliday>> {
    let normalized_country = country.trim().to_uppercase();
    let normalized_region = region.trim().to_string();

    if normalized_country.is_empty() {
        if normalized_region.is_empty() {
            return Ok(Vec::new());
        }
        return Err(AppError::BadRequest(
            "Region cannot be set without a country.".into(),
        ));
    }

    let countries = fetch_available_countries().await?;
    if !countries
        .iter()
        .any(|item| item.country_code == normalized_country)
    {
        return Err(AppError::BadRequest(
            "Selected country is not supported for holiday import.".into(),
        ));
    }

    let current_year_holidays = fetch_nager_holidays(&normalized_country, year).await?;
    let next_year = year + 1;
    let next_year_holidays = fetch_nager_holidays(&normalized_country, next_year).await?;

    // Collect regions from both years to avoid rejecting a region that only exists next year.
    let mut combined_for_regions = current_year_holidays.clone();
    combined_for_regions.extend(next_year_holidays.clone());
    let available_regions = collect_region_codes(&combined_for_regions);
    validate_region_selection(&normalized_region, &available_regions)?;

    let mut prepared: Vec<PreparedHoliday> =
        filter_holidays_by_region(current_year_holidays, &normalized_region)
            .into_iter()
            .map(|holiday| prepared_holiday_from_tuple(year, holiday))
            .collect();

    prepared.extend(
        filter_holidays_by_region(next_year_holidays, &normalized_region)
            .into_iter()
            .map(|holiday| prepared_holiday_from_tuple(next_year, holiday)),
    );

    Ok(prepared)
}

/// Replace the imported holidays of `first_year` and later with `holidays`.
/// Earlier years keep theirs; see `HolidayDb::replace_auto_tx`.
pub async fn replace_auto_holidays_exec(
    tx: &mut crate::db::PgTransaction<'_>,
    first_year: i32,
    holidays: &[PreparedHoliday],
) -> AppResult<()> {
    let prepared: Vec<crate::repository::PreparedHoliday> = holidays
        .iter()
        .map(|h| crate::repository::PreparedHoliday {
            holiday_date: h.holiday_date,
            name: h.name.clone(),
            local_name: h.local_name.clone(),
            year: h.year,
        })
        .collect();
    crate::repository::HolidayDb::replace_auto_tx(tx, first_year, &prepared).await
}

/// Create a manually-added holiday (admin-only) and record it in the audit log.
///
/// `recurring` marks the holiday as also applying every year after
/// `holiday_date`'s own year. `recurrence_end_year`, only meaningful when
/// `recurring` is set, bounds how far forward it recurs (inclusive); `None`
/// means it applies forever going forward. Both invariants are also enforced
/// by DB CHECK constraints (see migration 034) — validating them here first
/// gives a clean, translatable 400 instead of a raw constraint-violation error.
pub async fn create_manual(
    pool: &crate::db::DatabasePool,
    requester: &crate::middleware::auth::User,
    holiday_date: Date,
    name: &str,
    recurring: bool,
    recurrence_end_year: Option<i32>,
) -> AppResult<i64> {
    if !requester.is_admin() {
        return Err(AppError::Forbidden);
    }
    let name = name.trim();
    if name.is_empty() || name.len() > 200 {
        return Err(AppError::BadRequest("Invalid holiday name.".into()));
    }
    if let Some(end_year) = recurrence_end_year {
        if !recurring {
            return Err(AppError::BadRequest(
                "An end year requires the recurring option to be enabled.".into(),
            ));
        }
        if end_year < holiday_date.year_number() {
            return Err(AppError::BadRequest(
                "The recurrence end year cannot be before the holiday's year.".into(),
            ));
        }
    }
    let db = crate::repository::HolidayDb::new(pool.clone());
    let new_id = db
        .create_manual(holiday_date, name, recurring, recurrence_end_year)
        .await?;
    let created = db
        .find_by_id(new_id)
        .await?
        .ok_or_else(|| AppError::Internal("Created holiday not found".into()))?;
    crate::audit::log(
        pool,
        requester.id,
        "created",
        "holidays",
        new_id,
        None,
        serde_json::to_value(&created).ok(),
    )
    .await;
    Ok(new_id)
}

/// Delete a manually-added holiday (admin-only) and record it in the audit log.
pub async fn delete_manual(
    pool: &crate::db::DatabasePool,
    requester: &crate::middleware::auth::User,
    holiday_id: i64,
) -> AppResult<()> {
    if !requester.is_admin() {
        return Err(AppError::Forbidden);
    }
    let db = crate::repository::HolidayDb::new(pool.clone());
    let existing = db.find_by_id(holiday_id).await?.ok_or(AppError::NotFound)?;
    db.delete(holiday_id).await?;
    crate::audit::log(
        pool,
        requester.id,
        "deleted",
        "holidays",
        holiday_id,
        serde_json::to_value(&existing).ok(),
        None,
    )
    .await;
    Ok(())
}

/// Ensure holidays exist for a given year (called on startup).
pub async fn ensure_holidays(pool: &crate::db::DatabasePool, year: i32) -> AppResult<()> {
    let db = crate::repository::HolidayDb::new(pool.clone());
    // Load country/region from settings.
    let settings_db = crate::repository::SettingsDb::new(pool.clone());
    let country = settings_db.get_raw("country").await?.unwrap_or_default();
    let region = settings_db.get_raw("region").await?.unwrap_or_default();

    // Country not yet configured or cleared: imported holidays of this and
    // later years would otherwise go on affecting the workday count.
    if country.is_empty() {
        db.replace_auto_holidays(year, &[]).await?;
        return Ok(());
    }

    match fetch_holidays_for_year(&country, &region, year).await {
        Ok(list) => {
            let prepared: Vec<crate::repository::PreparedHoliday> = list
                .into_iter()
                .map(|holiday| {
                    let prepared = prepared_holiday_from_tuple(year, holiday);
                    crate::repository::PreparedHoliday {
                        holiday_date: prepared.holiday_date,
                        name: prepared.name,
                        local_name: prepared.local_name,
                        year: prepared.year,
                    }
                })
                .collect();
            let existing = db.list_for_year(year).await?;
            let service_prepared: Vec<PreparedHoliday> = prepared
                .iter()
                .map(|holiday| PreparedHoliday {
                    holiday_date: holiday.holiday_date,
                    name: holiday.name.clone(),
                    local_name: holiday.local_name.clone(),
                    year: holiday.year,
                })
                .collect();
            if !prepared_holidays_match_existing_auto(&existing, &service_prepared) {
                db.replace_auto_holidays_for_year(year, &prepared).await?;
            }
        }
        Err(e) => {
            // The stored holidays stay as they were, so target hours for that
            // year may be wrong until a later fetch succeeds: an error.
            tracing::error!("Failed to fetch holidays for {}/{}: {:?}", country, year, e);
        }
    }

    Ok(())
}

pub fn next_monday_noon(now: &ZonedDateTime) -> AppResult<ZonedDateTime> {
    crate::background::schedule::next_monday_at(now, 12)
        .ok_or_else(|| AppError::Internal("Failed to resolve local scheduler time.".into()))
}

pub fn duration_until_next_monday_noon(now: &ZonedDateTime) -> AppResult<std::time::Duration> {
    std::time::Duration::try_from(next_monday_noon(now)?.duration_since(now))
        .map_err(|_| AppError::Internal("Holiday scheduler target is in the past.".into()))
}

/// Prepare holidays from an API fetch for use in a query context.
/// This is a named alias for the function previously called `fetch_holidays_from_api`.
pub async fn prepare_holidays(
    country: &str,
    region: &str,
    year: i32,
) -> Result<Vec<(Date, String, String)>, AppError> {
    fetch_holidays_for_year(country, region, year).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time_calc::ymd;

    fn sample_holidays() -> Vec<NagerHoliday> {
        vec![
            NagerHoliday {
                date: ymd(2026, 1, 1).unwrap(),
                local_name: "Neujahr".into(),
                name: "New Year's Day".into(),
                counties: None,
            },
            NagerHoliday {
                date: ymd(2026, 1, 6).unwrap(),
                local_name: "Heilige Drei Konige".into(),
                name: "Epiphany".into(),
                counties: Some(vec!["DE-BW".into(), "DE-BY".into()]),
            },
        ]
    }

    fn repo_holiday(
        date: Date,
        name: &str,
        local_name: Option<&str>,
        year: i32,
        is_auto: bool,
    ) -> crate::repository::Holiday {
        crate::repository::Holiday {
            id: 1,
            holiday_date: date,
            name: name.into(),
            local_name: local_name.map(str::to_string),
            year,
            is_auto,
            recurring: false,
            recurrence_end_year: None,
        }
    }

    fn prepared_holiday(date: Date, name: &str, local_name: &str, year: i32) -> PreparedHoliday {
        PreparedHoliday {
            holiday_date: date,
            name: name.into(),
            local_name: local_name.into(),
            year,
        }
    }

    fn berlin_at(year: i32, month: u32, day: u32, hour: u32) -> ZonedDateTime {
        crate::time_calc::berlin_at(year, month, day, hour, 0, 0)
    }

    #[test]
    fn next_monday_noon_uses_same_day_before_noon() {
        let now = berlin_at(2026, 5, 4, 11);
        let target = next_monday_noon(&now).unwrap();
        assert_eq!(target.date(), now.date());
        assert_eq!(target.hour(), 12);
    }

    #[test]
    fn next_monday_noon_advances_after_monday_noon() {
        let now = berlin_at(2026, 5, 4, 12);
        let target = next_monday_noon(&now).unwrap();
        assert_eq!(target.date(), ymd(2026, 5, 11).unwrap());
        assert_eq!(target.hour(), 12);
    }

    #[test]
    fn next_monday_noon_advances_from_midweek() {
        let now = berlin_at(2026, 5, 6, 9);
        let target = next_monday_noon(&now).unwrap();
        assert_eq!(target.date(), ymd(2026, 5, 11).unwrap());
        assert_eq!(target.hour(), 12);
    }

    #[test]
    fn collect_region_codes_returns_sorted_unique_codes() {
        let regions = collect_region_codes(&sample_holidays());
        assert_eq!(regions, vec!["DE-BW", "DE-BY"]);
    }

    #[test]
    fn validate_region_selection_accepts_empty_or_known_codes() {
        let available_regions = vec!["DE-BW".to_string(), "DE-BY".to_string()];
        assert!(validate_region_selection("", &available_regions).is_ok());
        assert!(validate_region_selection("DE-BW", &available_regions).is_ok());
        assert!(validate_region_selection("DE-XX", &available_regions).is_err());
    }

    #[test]
    fn filter_holidays_by_region_keeps_nationwide_and_matching_entries() {
        let filtered = filter_holidays_by_region(sample_holidays(), "DE-BW");
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].1, "New Year's Day");
        assert_eq!(filtered[1].1, "Epiphany");
    }

    #[test]
    fn filter_holidays_by_region_without_region_keeps_only_nationwide_entries() {
        let filtered = filter_holidays_by_region(sample_holidays(), "");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].1, "New Year's Day");
    }

    #[test]
    fn prepared_holidays_match_existing_auto_ignores_manual_holidays() {
        let new_year = ymd(2026, 1, 1).unwrap();
        let manual = ymd(2026, 2, 2).unwrap();
        let existing = vec![
            repo_holiday(new_year, "New Year's Day", Some("Neujahr"), 2026, true),
            repo_holiday(manual, "Company Holiday", None, 2026, false),
        ];
        let prepared = vec![
            prepared_holiday(new_year, "New Year's Day", "Neujahr", 2026),
            prepared_holiday(manual, "Shadowed API Holiday", "API Feiertag", 2026),
        ];

        assert!(prepared_holidays_match_existing_auto(&existing, &prepared));
    }

    #[test]
    fn prepared_holidays_match_existing_auto_detects_missing_holiday() {
        let new_year = ymd(2026, 1, 1).unwrap();
        let whit_monday = ymd(2026, 5, 25).unwrap();
        let existing = vec![repo_holiday(
            new_year,
            "New Year's Day",
            Some("Neujahr"),
            2026,
            true,
        )];
        let prepared = vec![
            prepared_holiday(new_year, "New Year's Day", "Neujahr", 2026),
            prepared_holiday(whit_monday, "Whit Monday", "Pfingstmontag", 2026),
        ];

        assert!(!prepared_holidays_match_existing_auto(&existing, &prepared));
    }

    #[test]
    fn duration_until_next_monday_noon_is_positive_from_tuesday() {
        // Tuesday 2026-05-05 09:00 — next Monday noon is 2026-05-11 12:00 (6 days 3 h)
        let now = berlin_at(2026, 5, 5, 9);
        let dur = duration_until_next_monday_noon(&now).unwrap();
        assert!(dur.as_secs() > 0, "duration must be positive");
        // 6 days 3 hours = 6*86400 + 3*3600 = 529200 seconds
        assert_eq!(dur.as_secs(), 6 * 86_400 + 3 * 3_600);
    }

    #[test]
    fn duration_until_next_monday_noon_same_day_before_noon() {
        // Monday 2026-05-04 09:00 — same-day noon is in 3 hours
        let now = berlin_at(2026, 5, 4, 9);
        let dur = duration_until_next_monday_noon(&now).unwrap();
        assert_eq!(dur.as_secs(), 3 * 3_600);
    }

    #[test]
    fn validate_region_selection_rejects_unknown_code() {
        let available = vec!["DE-BW".to_string()];
        let err = validate_region_selection("DE-ZZ", &available).unwrap_err();
        // Ensure the error is a BadRequest variant
        assert!(matches!(err, AppError::BadRequest(_)));
    }

    #[tokio::test]
    async fn a_holiday_api_that_never_answers_ends_in_an_error() {
        // A listener that is never read from: the connection is accepted by
        // the system, the request is sent, and no answer ever comes back.
        let silent_server = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind a local port");
        let url = format!(
            "http://{}/",
            silent_server.local_addr().expect("local address")
        );

        let started = std::time::Instant::now();
        let outcome: Result<Vec<NagerCountry>, AppError> =
            fetch_json_within(&url, std::time::Duration::from_millis(300)).await;

        assert!(
            matches!(outcome, Err(AppError::Internal(_))),
            "a request without an answer must fail instead of waiting"
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "the request must stop at its time limit"
        );
    }
}
