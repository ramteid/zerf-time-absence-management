use crate::db::DatabasePool;
use crate::error::{AppError, AppResult};
use crate::repository::ToSql;
use crate::time_calc::ymd;
use crate::time_calc::CalendarNumbers;
use jiff::civil::Date;
use serde::Serialize;
use sqlx::FromRow;
use std::collections::HashSet;

#[derive(FromRow, Serialize, Clone)]
pub struct Holiday {
    pub id: i64,
    #[sqlx(try_from = "jiff_sqlx::Date")]
    pub holiday_date: Date,
    pub name: String,
    #[sqlx(default)]
    pub local_name: Option<String>,
    pub year: i32,
    #[sqlx(default)]
    pub is_auto: bool,
    /// Whether this holiday also applies every year after `year` (optionally
    /// bounded by `recurrence_end_year`). Manual holidays only — is_auto rows
    /// are refreshed from the Nager.Date API every year and never recur.
    #[sqlx(default)]
    pub recurring: bool,
    /// Last year (inclusive) the recurrence still applies. `None` means it
    /// applies forever going forward. Meaningless unless `recurring` is true.
    #[sqlx(default)]
    pub recurrence_end_year: Option<i32>,
}

/// Whether a recurring holiday defined in `defining_year` (optionally ending
/// in `end_year`) still applies in `target_year`.
fn recurs_in_year(defining_year: i32, end_year: Option<i32>, target_year: i32) -> bool {
    target_year >= defining_year && end_year.is_none_or(|end| target_year <= end)
}

/// Project a recurring holiday's defining date onto `target_year` (same
/// month/day, different year). Returns `None` when the month/day has no
/// equivalent in that year (a Feb 29 definition projected onto a non-leap
/// year simply does not occur that year).
fn project_occurrence(original: Date, target_year: i32) -> Option<Date> {
    ymd(target_year, original.month(), original.day())
}

pub struct PreparedHoliday {
    pub holiday_date: Date,
    pub name: String,
    pub local_name: String,
    pub year: i32,
}

#[derive(Clone)]
pub struct HolidayDb {
    pool: DatabasePool,
}

impl HolidayDb {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn count_auto_for_year(&self, year: i32) -> AppResult<i64> {
        Ok(
            sqlx::query_scalar("SELECT COUNT(*) FROM holidays WHERE year = $1 AND is_auto = TRUE")
                .bind(year)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    pub async fn list_for_year(&self, year: i32) -> AppResult<Vec<Holiday>> {
        let jan1 = ymd(year, 1, 1).unwrap();
        let dec31 = ymd(year, 12, 31).unwrap();
        self.holidays_in_range(jan1, dec31).await
    }

    /// Fetch all holidays whose effective date falls within `[from, to]`,
    /// inclusive. This is the single source of truth for "what holidays are
    /// visible in this window" — it accounts for recurring manual holidays by
    /// projecting their defining (month, day) onto every year they still
    /// apply to, not just the year they were first added for.
    async fn holidays_in_range(&self, from: Date, to: Date) -> AppResult<Vec<Holiday>> {
        // Non-recurring rows, and — for recurring rows — their own defining
        // occurrence, when its literal date falls in range.
        let literal: Vec<Holiday> = sqlx::query_as(
            "SELECT id, holiday_date, name, local_name, year, is_auto, recurring, recurrence_end_year \
             FROM holidays WHERE holiday_date BETWEEN $1 AND $2",
        )
        .bind(from.to_sql())
        .bind(to.to_sql())
        .fetch_all(&self.pool)
        .await?;

        // All recurring definitions, unconditionally. The table holds one
        // country's public holidays across at most a few decades (at most a
        // few hundred rows even with recurring entries piling up over 20+
        // years), so doing all interval arithmetic in Rust — including the
        // exact-date recheck below — is both simpler and cheap. A year-level
        // SQL prefilter here would need that same per-date recheck anyway
        // (year overlap alone is not sufficient: e.g. a June-defined
        // recurring holiday must NOT be admitted into an unrelated
        // Dec 28 - Jan 3 window just because both years are in range), so
        // it would add complexity without removing any work.
        let candidates: Vec<Holiday> = sqlx::query_as(
            "SELECT id, holiday_date, name, local_name, year, is_auto, recurring, recurrence_end_year \
             FROM holidays WHERE recurring = TRUE",
        )
        .fetch_all(&self.pool)
        .await?;

        // Manual holidays must shadow auto holidays. Build map with priority: manual > auto, literal manual > projected.
        use std::collections::HashMap;
        let mut map: HashMap<Date, Holiday> = HashMap::new();
        // First insert manual literals (highest priority for literal).
        for h in literal.iter().filter(|h| !h.is_auto) {
            map.insert(h.holiday_date, h.clone());
        }
        // Then auto literals only if not already shadowed by manual.
        for h in literal.iter().filter(|h| h.is_auto) {
            map.entry(h.holiday_date).or_insert_with(|| h.clone());
        }
        // Recurring candidates are manual – they should shadow auto but not literal manual.
        for candidate in &candidates {
            // Recurring definitions are always manual (is_auto never true for recurring).
            for target_year in from.year_number()..=to.year_number() {
                if !recurs_in_year(candidate.year, candidate.recurrence_end_year, target_year) {
                    continue;
                }
                let Some(projected) = project_occurrence(candidate.holiday_date, target_year)
                else {
                    // Feb 29 on non-leap year simply does not occur – no fallback.
                    continue;
                };
                if projected < from || projected > to {
                    continue;
                }
                let entry = map.entry(projected);
                match entry {
                    std::collections::hash_map::Entry::Vacant(v) => {
                        v.insert(Holiday {
                            holiday_date: projected,
                            year: target_year,
                            ..candidate.clone()
                        });
                    }
                    std::collections::hash_map::Entry::Occupied(mut o) => {
                        // Manual recurring should replace auto literal/projection, but not manual literal.
                        if o.get().is_auto {
                            o.insert(Holiday {
                                holiday_date: projected,
                                year: target_year,
                                ..candidate.clone()
                            });
                        }
                    }
                }
            }
        }
        let mut result: Vec<Holiday> = map.into_values().collect();
        result.sort_by_key(|h| h.holiday_date);
        Ok(result)
    }

    /// Fetch all holiday dates in a date range (for workday calculations).
    pub async fn get_dates_in_range(&self, from: Date, to: Date) -> AppResult<HashSet<Date>> {
        Ok(self
            .holidays_in_range(from, to)
            .await?
            .into_iter()
            .map(|h| h.holiday_date)
            .collect())
    }

    /// Fetch holiday date+name+local_name rows in a range (for reports).
    pub async fn get_rows_in_range(
        &self,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<(Date, String, Option<String>)>> {
        Ok(self
            .holidays_in_range(from, to)
            .await?
            .into_iter()
            .map(|h| (h.holiday_date, h.name, h.local_name))
            .collect())
    }

    /// Load country setting from app_settings.
    pub async fn get_country_setting(&self) -> AppResult<String> {
        Ok(
            sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'country'")
                .fetch_optional(&self.pool)
                .await?
                .unwrap_or_default(),
        )
    }

    /// Load region setting from app_settings.
    pub async fn get_region_setting(&self) -> AppResult<String> {
        Ok(
            sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'region'")
                .fetch_optional(&self.pool)
                .await?
                .unwrap_or_default(),
        )
    }

    pub async fn insert(
        &self,
        holiday_date: Date,
        name: &str,
        local_name: &str,
        year: i32,
        is_auto: bool,
    ) -> AppResult<()> {
        sqlx::query(
            "INSERT INTO holidays(holiday_date, name, local_name, year, is_auto) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (holiday_date) DO NOTHING",
        )
        .bind(holiday_date.to_sql())
        .bind(name)
        .bind(local_name)
        .bind(year)
        .bind(is_auto)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn create_manual(
        &self,
        holiday_date: Date,
        name: &str,
        recurring: bool,
        recurrence_end_year: Option<i32>,
    ) -> AppResult<i64> {
        let year = holiday_date.year();
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO holidays(holiday_date, name, year, is_auto, recurring, recurrence_end_year) \
             VALUES ($1,$2,$3, FALSE, $4, $5) RETURNING id",
        )
        .bind(holiday_date.to_sql())
        .bind(name)
        .bind(year)
        .bind(recurring)
        .bind(recurrence_end_year)
        .fetch_one(&self.pool)
        .await
        .map_err(|_| AppError::conflict("Holiday already exists"))?;
        Ok(id)
    }

    /// Fetch a single holiday by id (used to snapshot state before delete for the audit log).
    pub async fn find_by_id(&self, id: i64) -> AppResult<Option<Holiday>> {
        Ok(sqlx::query_as::<_, Holiday>(
            "SELECT id, holiday_date, name, local_name, year, is_auto, recurring, recurrence_end_year \
             FROM holidays WHERE id=$1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn delete(&self, id: i64) -> AppResult<()> {
        let result = sqlx::query("DELETE FROM holidays WHERE id=$1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        if result.rows_affected() == 0 {
            return Err(AppError::NotFound);
        }
        Ok(())
    }

    /// Replace the auto-imported holidays from `first_year` on (within a tx).
    ///
    /// Later years are cleared completely, so none of the old country's days
    /// remain in a year the new list does not cover. Earlier years are left
    /// alone: the import never fetches them again, and without their holidays
    /// every past report, flextime balance and leave count would change.
    pub async fn replace_auto_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        first_year: i32,
        holidays: &[PreparedHoliday],
    ) -> AppResult<()> {
        sqlx::query("DELETE FROM holidays WHERE is_auto = TRUE AND year >= $1")
            .bind(first_year)
            .execute(&mut **tx)
            .await?;
        for h in holidays {
            sqlx::query(
                "INSERT INTO holidays(holiday_date, name, local_name, year, is_auto) \
                 VALUES ($1, $2, $3, $4, TRUE) \
                 ON CONFLICT (holiday_date) DO NOTHING",
            )
            .bind(h.holiday_date.to_sql())
            .bind(&h.name)
            .bind(&h.local_name)
            .bind(h.year)
            .execute(&mut **tx)
            .await?;
        }
        Ok(())
    }

    /// Begin a transaction on this pool.
    pub async fn begin(&self) -> AppResult<sqlx::Transaction<'_, sqlx::Postgres>> {
        Ok(self.pool.begin().await?)
    }

    /// Replace the auto-imported holidays from `first_year` on; see
    /// [`Self::replace_auto_tx`].
    pub async fn replace_auto_holidays(
        &self,
        first_year: i32,
        holidays: &[PreparedHoliday],
    ) -> AppResult<()> {
        let mut tx = self.begin().await?;
        Self::replace_auto_tx(&mut tx, first_year, holidays).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Delete auto-imported holidays for one year and re-insert the prepared
    /// list. Manual holidays are preserved.
    pub async fn replace_auto_holidays_for_year(
        &self,
        year: i32,
        holidays: &[PreparedHoliday],
    ) -> AppResult<()> {
        let mut tx = self.begin().await?;
        sqlx::query("DELETE FROM holidays WHERE is_auto = TRUE AND year = $1")
            .bind(year)
            .execute(&mut *tx)
            .await?;
        for h in holidays {
            sqlx::query(
                "INSERT INTO holidays(holiday_date, name, local_name, year, is_auto) \
                 VALUES ($1, $2, $3, $4, TRUE) \
                 ON CONFLICT (holiday_date) DO NOTHING",
            )
            .bind(h.holiday_date.to_sql())
            .bind(&h.name)
            .bind(&h.local_name)
            .bind(h.year)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Insert auto holidays without deleting existing ones (for initial population).
    pub async fn insert_auto_holidays(&self, holidays: &[PreparedHoliday]) -> AppResult<()> {
        for h in holidays {
            self.insert(h.holiday_date, &h.name, &h.local_name, h.year, true)
                .await?;
        }
        Ok(())
    }
}
