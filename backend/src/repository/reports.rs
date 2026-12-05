use crate::db::{DatabasePool, PgTransaction};
use crate::error::AppResult;
use crate::repository::time_entries::{
    PayrollCarryScope, PayrollEntrySnapshot, TimeEntryDb, EFFECTIVE_REJECTED_TIME_ENTRY_CONDITION,
    INCOMPLETE_TIME_ENTRY_CONDITION,
};
use crate::repository::users::User;
use crate::repository::{from_sql, ToSql};
use jiff::civil::Date;
use sqlx::{Postgres, QueryBuilder};
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
pub struct ReportDb {
    pool: DatabasePool,
}

/// One approved entry on a person-day whose declared payroll total may have
/// changed. A missing time range means the day exists only in the declaration
/// ledger, so deleting all of its entries can produce a negative correction.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CarriedDayEntry {
    pub user_id: i64,
    #[sqlx(try_from = "jiff_sqlx::Date")]
    pub day: Date,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub counts_as_work: bool,
    pub already_reported: bool,
}

/// Net minutes one payroll report declared for one person-day.
///
/// `minutes` is signed because a correction can reduce a previously declared
/// day. Summing all rows for one `(user_id, day)` is the total payroll has
/// already received for that day.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct PayrollDeclaredDay {
    pub user_id: i64,
    #[sqlx(try_from = "jiff_sqlx::Date")]
    pub day: Date,
    pub minutes: i64,
}

/// One rendered row from a delivered payroll document.
///
/// The signed day ledger is the source of truth for future corrections. This
/// separate snapshot is the source of truth for the delivered dashboard card,
/// which must not be rebuilt under later settings, exclusions, names, or
/// absence state.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PayrollReportedContentRow {
    pub user_id: i64,
    pub employee: String,
    pub kind: String,
    pub category: Option<String>,
    #[sqlx(try_from = "crate::repository::sql_time::Nullable<jiff_sqlx::Date>")]
    pub from_date: Option<Date>,
    #[sqlx(try_from = "crate::repository::sql_time::Nullable<jiff_sqlx::Date>")]
    pub to_date: Option<Date>,
    pub days: f64,
    pub minutes: Option<i64>,
    pub medical_certificate_required: Option<bool>,
}

impl ReportDb {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    /// Record the first reported month and mark the history before it, once
    /// and atomically.
    ///
    /// Everything approved for a date before the first reported month at this
    /// moment is existing history, not a late item: it is marked `'0000-00'`,
    /// a value no real period can take, so the catch-up path never offers it.
    /// Drafts and pending requests stay unmarked. Approved after this point,
    /// they are exactly the late items the next report has to carry.
    pub async fn initialize_payroll_history(&self, period: &str, first_day: Date) -> AppResult<()> {
        let mut tx = self.pool.begin().await?;
        let inserted: Option<String> = sqlx::query_scalar(
            "INSERT INTO app_settings(key, value) VALUES ('payroll_report_first_period', $1) \
             ON CONFLICT (key) DO UPDATE SET value=EXCLUDED.value, updated_at=CURRENT_TIMESTAMP \
             WHERE app_settings.value='' RETURNING key",
        )
        .bind(period)
        .fetch_optional(&mut *tx)
        .await?;
        if inserted.is_some() {
            sqlx::query(
                "UPDATE time_entries SET payroll_reported_period='0000-00' \
                 WHERE payroll_reported_period IS NULL AND status='approved' AND entry_date < $1",
            )
            .bind(first_day.to_sql())
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE absences SET payroll_reported_period='0000-00' \
                 WHERE payroll_reported_period IS NULL \
                 AND status IN ('approved','cancellation_pending') AND start_date < $1",
            )
            .bind(first_day.to_sql())
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Check whether `target_id` is a non-admin direct report of `requester_id`.
    pub async fn is_direct_report(&self, target_id: i64, approver_id: i64) -> AppResult<bool> {
        Ok(sqlx::query_scalar::<_, Option<bool>>(
            "SELECT TRUE FROM user_approvers ua \
             WHERE ua.user_id=$1 AND ua.approver_id=$2 \
             AND EXISTS (SELECT 1 FROM users u WHERE u.id=$1 AND u.active=TRUE AND u.role != 'admin')",
        )
        .bind(target_id)
        .bind(approver_id)
        .fetch_optional(&self.pool)
        .await?
        .flatten()
        .is_some())
    }

    /// Time entries joined with category metadata for a user in a date range.
    /// Returns: (entry_date, start_time, end_time, cat_name, cat_color, category_id, counts_as_work, status, comment)
    #[allow(clippy::type_complexity)]
    pub async fn time_entry_rows(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<
        Vec<(
            Date,
            String,
            String,
            String,
            String,
            i64,
            bool,
            String,
            Option<String>,
        )>,
    > {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT z.entry_date, z.start_time, z.end_time, c.name, c.color, \
             z.category_id, c.counts_as_work, z.status, z.comment \
             FROM time_entries z JOIN categories c ON c.id=z.category_id \
             WHERE z.user_id=$1 AND z.entry_date BETWEEN $2 AND $3 \
             ORDER BY z.entry_date, z.start_time",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// Active absences in range: (id, start_date, end_date, slug, category_name).
    ///
    /// `cancellation_pending` still blocks time logging until an approver
    /// decides, so reporting/flextime must treat it like approved.
    /// `category_name` is returned alongside the slug so PDF rendering can
    /// localise admin-created custom categories (which have no static i18n key).
    /// `id` lets the payroll report look up the "AU required" verdict computed
    /// by `services::medical_certificate` for this specific absence.
    pub async fn approved_absence_rows(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<(i64, Date, Date, String, String)>> {
        Ok(self
            .approved_absence_rows_as_reported(user_id, from, to, None)
            .await?
            .into_iter()
            .map(|(id, start, end, slug, name, _)| (id, start, end, slug, name))
            .collect())
    }

    /// As [`Self::approved_absence_rows`], but able to answer the narrower
    /// question "which of these did the report for `reported_as` contain".
    ///
    /// `None` is the live view: every approved absence overlapping the window,
    /// which is what a report being assembled now would print.
    ///
    /// `Some(period)` additionally requires the absence to have been marked by
    /// that period's report or an earlier one. That is what stops a sick note
    /// *filed after* a month was reported from showing on that month's card as
    /// though the tax office had received it — it has not; it is waiting to be
    /// carried into a later report, where it appears under "Reported later".
    /// Without this the same days show twice across two months' cards.
    ///
    /// The comparison is `<=`, not `=`, because the mark records the *first*
    /// period that showed any part of an absence. One spanning July and August
    /// is marked `2026-07`, and August's report still legitimately printed its
    /// August portion.
    pub async fn approved_absence_rows_as_reported(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
        reported_as: Option<&str>,
    ) -> AppResult<Vec<(i64, Date, Date, String, String, String)>> {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT a.id, a.start_date, a.end_date, c.slug, c.name, a.xmin::text \
             FROM absences a JOIN absence_categories c ON c.id = a.category_id \
             WHERE a.user_id=$1 AND a.status IN ('approved','cancellation_pending') \
             AND a.end_date >= $2 AND a.start_date <= $3 \
             AND (($4::text) IS NULL \
                  OR (a.payroll_reported_period IS NOT NULL \
                      AND a.payroll_reported_period <> '0000-00' \
                      AND a.payroll_reported_period <= $4)) \
             ORDER BY a.start_date, a.id",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .bind(reported_as)
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// Holidays in range as (date, name, local_name) tuples. Delegates to
    /// HolidayDb, the single source of truth for holiday dates: it also
    /// accounts for recurring manual holidays, which a literal
    /// `holiday_date BETWEEN` query here would miss for any year after the
    /// one they were first added for.
    pub async fn holiday_rows(
        &self,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<(Date, String, Option<String>)>> {
        crate::repository::HolidayDb::new(self.pool.clone())
            .get_rows_in_range(from, to)
            .await
    }

    pub async fn holiday_set(&self, from: Date, to: Date) -> AppResult<HashSet<Date>> {
        crate::repository::HolidayDb::new(self.pool.clone())
            .get_dates_in_range(from, to)
            .await
    }

    /// Submitted/approved dates (for all_weeks_submitted check).
    /// Includes ALL entries regardless of counts_as_work: non-crediting entries
    /// fully participate in the submission workflow, so a day covered only by
    /// submitted non-crediting entries still counts as submitted.
    pub async fn submitted_dates_in_range(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<HashSet<Date>> {
        let rows: Vec<(Date,)> = from_sql(
            sqlx::query_as(
                "SELECT DISTINCT entry_date FROM time_entries \
             WHERE user_id=$1 AND status IN ('submitted','approved') \
             AND entry_date BETWEEN $2 AND $3",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?,
        );
        Ok(rows.into_iter().map(|(d,)| d).collect())
    }

    /// Dates that have at least one incomplete entry (for all_weeks_submitted check).
    /// Incomplete means any status outside submitted/approved (e.g. draft or rejected).
    /// Includes ALL entries regardless of counts_as_work.
    pub async fn incomplete_dates_in_range(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<HashSet<Date>> {
        let sql = format!(
            "SELECT DISTINCT te.entry_date FROM time_entries te \
             WHERE te.user_id=$1 AND ({INCOMPLETE_TIME_ENTRY_CONDITION}) \
             AND te.entry_date BETWEEN $2 AND $3"
        );
        // AssertSqlSafe: the formatted fragment is a compile-time status predicate.
        let rows: Vec<(Date,)> = from_sql(
            sqlx::query_as(sqlx::AssertSqlSafe(sql))
                .bind(user_id)
                .bind(from.to_sql())
                .bind(to.to_sql())
                .fetch_all(&self.pool)
                .await?,
        );
        Ok(rows.into_iter().map(|(d,)| d).collect())
    }

    /// Dates with at least one `status='approved'` entry (for the flextime
    /// balance cutoff: weeks are approved as a whole, so a day only "counts"
    /// once its entries have cleared approval).
    pub async fn approved_dates_in_range(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<HashSet<Date>> {
        let rows: Vec<(Date,)> = from_sql(
            sqlx::query_as(
                "SELECT DISTINCT entry_date FROM time_entries \
             WHERE user_id=$1 AND status='approved' \
             AND entry_date BETWEEN $2 AND $3",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?,
        );
        Ok(rows.into_iter().map(|(d,)| d).collect())
    }

    /// Dates with at least one entry that is not settled: draft, submitted, or
    /// a rejection nobody has corrected yet. Any such date blocks its week from
    /// counting as "fully approved" for the flextime balance cutoff, even if
    /// every required day already has an approved entry alongside it.
    ///
    /// Rejections that an approved correction already closed
    /// (`rejection_resolved_at IS NOT NULL`) are pure history — same rule as
    /// `INCOMPLETE_TIME_ENTRY_CONDITION`. Counting them would freeze the cutoff
    /// forever on the week of any rejection that was later fixed.
    pub async fn unapproved_entry_dates_in_range(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<HashSet<Date>> {
        let rows: Vec<(Date,)> = from_sql(
            sqlx::query_as(
                "SELECT DISTINCT entry_date FROM time_entries \
             WHERE user_id=$1 AND status <> 'approved' \
             AND (status <> 'rejected' OR rejection_resolved_at IS NULL) \
             AND entry_date BETWEEN $2 AND $3",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?,
        );
        Ok(rows.into_iter().map(|(d,)| d).collect())
    }

    /// Returns presence flags `(has_draft, has_submitted, has_approved, has_rejected)`
    /// for time entries in the given range. Used to derive the frontend
    /// `weekStatus` value on the backend without shipping every entry.
    pub async fn week_status_flags(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<(bool, bool, bool, bool)> {
        let sql = format!(
            "SELECT \
                BOOL_OR(te.status = 'draft'), \
                BOOL_OR(te.status = 'submitted'), \
                BOOL_OR(te.status = 'approved'), \
                BOOL_OR({EFFECTIVE_REJECTED_TIME_ENTRY_CONDITION}) \
             FROM time_entries te \
             WHERE te.user_id = $1 AND te.entry_date BETWEEN $2 AND $3"
        );
        // AssertSqlSafe: the formatted fragment is a compile-time status predicate.
        let row: (Option<bool>, Option<bool>, Option<bool>, Option<bool>) =
            sqlx::query_as(sqlx::AssertSqlSafe(sql))
                .bind(user_id)
                .bind(from.to_sql())
                .bind(to.to_sql())
                .fetch_one(&self.pool)
                .await?;
        Ok((
            row.0.unwrap_or(false),
            row.1.unwrap_or(false),
            row.2.unwrap_or(false),
            row.3.unwrap_or(false),
        ))
    }

    /// Returns true when at least one entry with status='submitted' (pending approval)
    /// exists in the given date range.
    pub async fn has_pending_submitted_entries_in_range(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<bool> {
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM time_entries \
             WHERE user_id=$1 AND status='submitted' \
             AND entry_date BETWEEN $2 AND $3",
        )
        .bind(user_id)
        .bind(from.to_sql())
        .bind(to.to_sql())
        .fetch_one(&self.pool)
        .await?;
        Ok(count > 0)
    }

    /// Returns true when the period still contains time-entry workflow state
    /// that nobody has finalized. Historical-only users cannot resolve these
    /// rows themselves, so the archive export must wait instead of producing a
    /// PDF with draft, pending, or still-rejected data.
    pub async fn has_unresolved_time_entries_in_range(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<bool> {
        let sql = format!(
            "SELECT EXISTS ( \
                SELECT 1 FROM time_entries te \
                WHERE te.user_id=$1 \
                AND te.entry_date BETWEEN $2 AND $3 \
                AND (te.status IN ('draft','submitted') \
                     OR ({EFFECTIVE_REJECTED_TIME_ENTRY_CONDITION})) \
             )"
        );
        // AssertSqlSafe: the formatted fragment is a compile-time status predicate.
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_one(&self.pool)
            .await?)
    }

    /// Returns true when the period contains time entries the employee has not
    /// handed in: drafts, or rejected rows nobody has corrected. Unlike
    /// [`Self::has_unresolved_time_entries_in_range`] this deliberately
    /// excludes `submitted` — those *are* waiting for an approver, and telling
    /// the two apart is what keeps "not submitted" from being reported as
    /// "waiting for approval" on the dashboard's Submissions card.
    pub async fn has_unsubmitted_time_entries_in_range(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<bool> {
        let sql = format!(
            "SELECT EXISTS ( \
                SELECT 1 FROM time_entries te \
                WHERE te.user_id=$1 \
                AND te.entry_date BETWEEN $2 AND $3 \
                AND (te.status = 'draft' \
                     OR ({EFFECTIVE_REJECTED_TIME_ENTRY_CONDITION})) \
             )"
        );
        // AssertSqlSafe: the formatted fragment is a compile-time status predicate.
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_one(&self.pool)
            .await?)
    }

    /// User IDs who still hold time entries in the period that they have not
    /// handed in — drafts, or rejected rows nobody corrected. Drives the
    /// month-end reminder: these are the people whose finished month keeps the
    /// monthly exports waiting.
    pub async fn user_ids_with_unsubmitted_time_entries_in_range(
        &self,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<i64>> {
        let sql = format!(
            "SELECT DISTINCT te.user_id FROM time_entries te \
             WHERE te.entry_date BETWEEN $1 AND $2 \
             AND (te.status = 'draft' OR ({EFFECTIVE_REJECTED_TIME_ENTRY_CONDITION}))"
        );
        // AssertSqlSafe: the formatted fragment is a compile-time status predicate.
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?)
    }

    /// User IDs holding drafts or uncorrected rejections in the period, counting
    /// only days on or after each person's start date. Rows before it are
    /// hidden everywhere in the app, so nobody could hand them in. Drives the
    /// dashboard's Submissions card.
    pub async fn user_ids_with_unsubmitted_entries_since_start(
        &self,
        from: Date,
        to: Date,
    ) -> AppResult<HashSet<i64>> {
        let sql = format!(
            "SELECT DISTINCT te.user_id FROM time_entries te \
             JOIN users u ON u.id = te.user_id \
             WHERE te.entry_date BETWEEN $1 AND $2 \
             AND te.entry_date >= u.start_date \
             AND (te.status = 'draft' OR ({EFFECTIVE_REJECTED_TIME_ENTRY_CONDITION}))"
        );
        // AssertSqlSafe: the formatted fragment is a compile-time status predicate.
        let rows: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().collect())
    }

    /// User IDs with something in the period that waits for an approver's
    /// decision — exactly what the dashboard's approval lists offer: a
    /// submitted time entry, an absence request or a request to cancel an
    /// approved absence, or a request to reopen a week. Only days on or after
    /// each person's start date count, since earlier rows are hidden
    /// everywhere. Drives the dashboard's Submissions card.
    pub async fn user_ids_awaiting_a_decision(
        &self,
        from: Date,
        to: Date,
    ) -> AppResult<HashSet<i64>> {
        let rows: Vec<i64> = sqlx::query_scalar(
            "SELECT te.user_id FROM time_entries te \
             JOIN users u ON u.id = te.user_id \
             WHERE te.status = 'submitted' \
             AND te.entry_date BETWEEN $1 AND $2 \
             AND te.entry_date >= u.start_date \
             UNION \
             SELECT a.user_id FROM absences a \
             JOIN users u ON u.id = a.user_id \
             WHERE a.status IN ('requested','cancellation_pending') \
             AND a.end_date >= GREATEST($1, u.start_date) AND a.start_date <= $2 \
             UNION \
             SELECT r.user_id FROM reopen_requests r \
             JOIN users u ON u.id = r.user_id \
             WHERE r.status = 'pending' \
             AND r.week_start <= $2 AND r.week_start + 6 >= GREATEST($1, u.start_date)",
        )
        .bind(from.to_sql())
        .bind(to.to_sql())
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().collect())
    }

    /// User IDs whose time entries in the period are handed in but still
    /// waiting for an approver. The other half of the month-end reminder: here
    /// the employee has done their part and the decision is owed.
    pub async fn user_ids_with_submitted_time_entries_in_range(
        &self,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<i64>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT user_id FROM time_entries \
             WHERE entry_date BETWEEN $1 AND $2 AND status = 'submitted'",
        )
        .bind(from.to_sql())
        .bind(to.to_sql())
        .fetch_all(&self.pool)
        .await?)
    }

    /// User IDs with at least one time entry in the period, regardless of its
    /// workflow status. Payroll uses this to ignore assistants who did not
    /// work at all in a given month while retaining every assistant who has
    /// started recording hours for it.
    pub async fn user_ids_with_time_entries_in_range(
        &self,
        from: Date,
        to: Date,
    ) -> AppResult<HashSet<i64>> {
        let rows: Vec<(i64,)> = sqlx::query_as(
            "SELECT DISTINCT user_id FROM time_entries \
             WHERE entry_date BETWEEN $1 AND $2",
        )
        .bind(from.to_sql())
        .bind(to.to_sql())
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(user_id,)| user_id).collect())
    }

    /// People holding an approved, work-crediting time entry from before
    /// `before` that a payroll report either still has to carry
    /// (`reported_as` = `None`) or already carried (`reported_as` = that
    /// report's period).
    ///
    /// Returns whole user rows rather than ids because the payroll report has
    /// to be able to add somebody its period-scoped member query never saw: an
    /// assistant who left in the reported month is no longer active and has no
    /// activity in the month now being reported, so nothing else would bring
    /// them back — and the hours they are still owed would be dropped.
    pub async fn users_with_carried_time_entries_before(
        &self,
        reported_as: Option<&str>,
        since: Date,
        before: Date,
        owed_periods: &[String],
    ) -> AppResult<Vec<User>> {
        Ok(sqlx::query_as(
            "SELECT DISTINCT u.id, u.email, u.password_hash, u.first_name, u.last_name, u.role, \
             u.weekly_hours, u.workdays_per_week, u.start_date, u.hire_date, u.active, \
             u.must_change_password, u.created_at, u.allow_reopen_without_approval, \
             u.allow_submission_without_approval, u.dark_mode, u.tracks_time, u.archived_at, \
             u.receives_error_notifications \
             FROM users u \
             JOIN time_entries z ON z.user_id = u.id \
             JOIN categories c ON c.id = z.category_id \
             WHERE ((($1::text) IS NULL AND z.payroll_reported_period IS NULL) \
                    OR z.payroll_reported_period = $1) \
             AND z.entry_date >= $2 AND z.entry_date < $3 \
             AND to_char(z.entry_date, 'YYYY-MM') <> ALL($4) \
             AND z.status='approved' AND c.counts_as_work \
             AND z.entry_date >= u.start_date",
        )
        .bind(reported_as)
        .bind(since.to_sql())
        .bind(before.to_sql())
        .bind(owed_periods)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Approved, work-crediting time entries from before `before` for the
    /// report's catch-up section.
    ///
    /// `reported_as` = `None` asks what a report produced now would carry:
    /// entries no report has accounted for. `Some(period)` asks what that
    /// period's report did carry, read back from the mark it left — which is
    /// how an already-delivered month can be shown as it went out rather than
    /// as it would look if it were assembled again today.
    ///
    /// Returns (user_id, entry_date, start_time, end_time) so the caller can
    /// compute minutes with the same helpers the regular hours use, including
    /// the automatic break deduction.
    pub async fn carried_time_entries_before(
        &self,
        reported_as: Option<&str>,
        since: Date,
        before: Date,
        owed_periods: &[String],
    ) -> AppResult<Vec<(i64, Date, String, String)>> {
        Ok(from_sql(
            sqlx::query_as(
                // Every condition here has to match `TimeEntryDb::mark_payroll_reported`
                // exactly. A day this query returns but that one never marks would
                // keep its owner in the report's member set month after month,
                // waiting to be carried by a report that can never print it.
                "SELECT z.user_id, z.entry_date, z.start_time, z.end_time FROM time_entries z \
             JOIN categories c ON c.id = z.category_id \
             JOIN users u ON u.id = z.user_id \
             WHERE ((($1::text) IS NULL AND z.payroll_reported_period IS NULL) \
                    OR z.payroll_reported_period = $1) \
             AND z.entry_date >= $2 AND z.entry_date < $3 \
             AND to_char(z.entry_date, 'YYYY-MM') <> ALL($4) \
             AND z.status='approved' AND c.counts_as_work \
             AND z.entry_date >= u.start_date \
             ORDER BY z.user_id, z.entry_date, z.start_time",
            )
            .bind(reported_as)
            .bind(since.to_sql())
            .bind(before.to_sql())
            .bind(owed_periods)
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// Payroll-relevant absences that no report has ever shown any part of,
    /// ending before `before` and not before `since`.
    ///
    /// Cancelled absences that payroll must check against earlier reports.
    #[allow(clippy::type_complexity)]
    pub async fn pending_payroll_absence_cancellations(
        &self,
    ) -> AppResult<Vec<(i64, i64, Date, Date, String, String, String)>> {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT a.user_id, a.id, a.start_date, a.end_date, c.slug, c.name, a.xmin::text \
             FROM absences a JOIN absence_categories c ON c.id = a.category_id \
             WHERE a.status = 'cancelled' AND a.payroll_cancellation_pending = TRUE \
             ORDER BY a.user_id, a.start_date, a.id",
            )
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// Earlier absences with a payroll marker, for checking a shared week.
    pub async fn reported_payroll_absence_ranges(
        &self,
        user_id: i64,
        from: Date,
        before: Date,
    ) -> AppResult<Vec<(Date, Date)>> {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT start_date, end_date FROM absences \
             WHERE user_id=$1 AND payroll_reported_period IS NOT NULL \
             AND payroll_reported_period <> '0000-00' \
             AND start_date < $3 AND end_date >= $2 ORDER BY start_date, id",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(before.to_sql())
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// The absence half of the catch-up path. It exists because
    /// `AbsenceCategory::is_payroll_relevant` is `auto_approve_past OR unpaid`:
    /// a sick-like absence filed for *past* dates is approved on the spot, so it
    /// never sits in `requested`, never trips the readiness gate, and can
    /// therefore appear only after the month it belongs to has been filed.
    /// Without this it would be in no document at all.
    ///
    /// Selected on `start_date < before`, not `end_date < before`, so an absence
    /// *spanning* into the reported month is included: only its earlier days
    /// went unreported, and dropping the whole row would lose them for good
    /// while the normal clamped path printed the in-month part and marked it.
    /// The caller clamps to the portion that actually predates the report and
    /// drops any that falls in a month still owed — see
    /// `payroll_report::build_late_absence_rows`.
    ///
    /// Returns the owner, absence identity, dates, category labels and row
    /// version. The version lets the sender avoid marking a changed row.
    #[allow(clippy::type_complexity)]
    pub async fn unreported_payroll_absences_before(
        &self,
        since: Date,
        before: Date,
    ) -> AppResult<Vec<(i64, i64, Date, Date, String, String, String)>> {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT a.user_id, a.id, a.start_date, a.end_date, c.slug, c.name, a.xmin::text \
             FROM absences a \
             JOIN absence_categories c ON c.id = a.category_id \
             JOIN users u ON u.id = a.user_id \
             WHERE a.payroll_reported_period IS NULL \
             AND a.status IN ('approved','cancellation_pending') \
             AND (c.auto_approve_past=TRUE OR c.unpaid=TRUE) \
             AND a.start_date < $1 AND a.end_date >= $2 \
             AND a.end_date >= u.start_date \
             ORDER BY a.user_id, a.start_date, a.id",
            )
            .bind(before.to_sql())
            .bind(since.to_sql())
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// Record that `period`'s report showed part of these absences.
    ///
    /// Marks every payroll-relevant, approved absence overlapping the reported
    /// month that belongs to one of `printed_user_ids` — the people whose
    /// absences the document actually prints (never assistants). The
    /// `IS NULL` guard makes this "the *first* report that showed any of it",
    /// which is what lets one column serve an absence spanning a month
    /// boundary: the marker gates only the catch-up path, so each month's
    /// report still prints its own clamped part through the normal path.
    ///
    /// `carried_absence_ids` are the catch-up absences the assembled document
    /// declared, handed over by the builder rather than re-derived here (see
    /// `PayrollReportData::late_absence_snapshots`). A carried absence lies wholly
    /// before the reported month, so the overlap test can never match it: left
    /// unmarked it would be declared again by every later report, and marked on
    /// a guess that does not match what was printed its days are lost outright.
    pub async fn mark_payroll_reported_absences(
        &self,
        period: &str,
        period_start: Date,
        period_end: Date,
        printed_user_ids: &[i64],
        carried_absence_ids: &[i64],
    ) -> AppResult<u64> {
        let mut tx = self.pool.begin().await?;
        let rows = Self::mark_payroll_reported_absences_tx(
            &mut tx,
            period,
            period_start,
            period_end,
            printed_user_ids,
            carried_absence_ids,
        )
        .await?;
        tx.commit().await?;
        Ok(rows)
    }

    async fn mark_payroll_reported_absences_tx(
        tx: &mut PgTransaction<'_>,
        period: &str,
        period_start: Date,
        period_end: Date,
        printed_user_ids: &[i64],
        carried_absence_ids: &[i64],
    ) -> AppResult<u64> {
        let result = sqlx::query(
            "UPDATE absences AS a SET payroll_reported_period=$1 \
             WHERE (a.payroll_reported_period IS NULL OR a.payroll_reported_period = '0000-00') \
             AND a.status IN ('approved','cancellation_pending') \
             AND a.user_id = ANY($4) \
             AND EXISTS (SELECT 1 FROM absence_categories c \
                         WHERE c.id = a.category_id \
                         AND (c.auto_approve_past=TRUE OR c.unpaid=TRUE)) \
             AND ((a.end_date >= $2 AND a.start_date <= $3) OR a.id = ANY($5))",
        )
        .bind(period)
        .bind(period_start.to_sql())
        .bind(period_end.to_sql())
        .bind(printed_user_ids)
        .bind(carried_absence_ids)
        .execute(&mut **tx)
        .await?;
        Ok(result.rows_affected())
    }

    /// Mark only the row versions read while assembling the document. A row
    /// changed while the document was built must remain eligible for a later
    /// report, rather than having its new values silently marked as declared.
    async fn mark_payroll_reported_absences_exact_tx(
        tx: &mut PgTransaction<'_>,
        period: &str,
        snapshots: &[(i64, String)],
    ) -> AppResult<u64> {
        let ids: Vec<i64> = snapshots.iter().map(|(id, _)| *id).collect();
        let versions: Vec<String> = snapshots
            .iter()
            .map(|(_, version)| version.clone())
            .collect();
        let result = sqlx::query(
            "UPDATE absences AS a SET payroll_reported_period=$1 \
             WHERE (a.payroll_reported_period IS NULL OR a.payroll_reported_period = '0000-00') \
             AND EXISTS (SELECT 1 FROM unnest($2::bigint[], $3::text[]) snapshot(id, version) \
                         WHERE snapshot.id = a.id AND snapshot.version = a.xmin::text) \
             AND a.status IN ('approved','cancellation_pending') \
             AND EXISTS (SELECT 1 FROM absence_categories c \
                         WHERE c.id = a.category_id \
                         AND (c.auto_approve_past=TRUE OR c.unpaid=TRUE))",
        )
        .bind(period)
        .bind(&ids)
        .bind(&versions)
        .execute(&mut **tx)
        .await?;
        let cancellations = sqlx::query(
            "UPDATE absences AS a SET payroll_cancellation_pending = FALSE \
             WHERE a.status = 'cancelled' AND a.payroll_cancellation_pending = TRUE \
             AND EXISTS (SELECT 1 FROM unnest($1::bigint[], $2::text[]) snapshot(id, version) \
                         WHERE snapshot.id = a.id AND snapshot.version = a.xmin::text)",
        )
        .bind(&ids)
        .bind(&versions)
        .execute(&mut **tx)
        .await?;
        Ok(result.rows_affected() + cancellations.rows_affected())
    }

    /// Approved entries on every older day whose declaration can have changed.
    ///
    /// Every declaration-ledger day travels, because deleting or rejecting one
    /// of several previously declared shifts can change a day without leaving
    /// any unmarked row behind. Approved, unmarked work on a day with no ledger
    /// row travels too, preserving the pre-ledger late-booking path. A move is
    /// therefore represented by the old ledger day and the new unmarked day.
    /// Unsettled entries in a month whose own report is still owed do not block
    /// corrections from delivered months; that pending month owns those rows.
    ///
    /// The deferral for a genuinely unsettled row — draft, submitted, or an
    /// unresolved rejection — is scoped to its own `(user, day)`, not to the
    /// person as a whole: a reopen touches the days it actually reopened, and
    /// an unrelated day's correction must not wait on a completely different
    /// day's edit to finish. Scoping this per person instead would defer every
    /// correction for someone with even one abandoned, never-resubmitted draft
    /// anywhere in the carry-over window — which never advances — for good.
    ///
    /// The returned time range is absent for a ledger-only day. `counts_as_work`
    /// and `already_reported` let the service preserve the pre-ledger fallback:
    /// when no declaration exists, only unmarked work entries count.
    pub async fn carried_day_entries_before(
        &self,
        since: Date,
        before: Date,
        owed_periods: &[String],
    ) -> AppResult<Vec<CarriedDayEntry>> {
        Ok(sqlx::query_as(
            "WITH blocked_days AS ( \
                 SELECT DISTINCT z.user_id, z.entry_date AS day \
                 FROM time_entries z \
                 WHERE z.entry_date >= $1 AND z.entry_date < $2 \
                 AND to_char(z.entry_date, 'YYYY-MM') <> ALL($3) \
                 AND (z.status IN ('draft', 'submitted') \
                      OR (z.status = 'rejected' AND z.rejection_resolved_at IS NULL)) \
             ), wanted_days AS ( \
                 SELECT DISTINCT z.user_id, z.entry_date AS day \
                 FROM time_entries z \
                 JOIN categories c ON c.id = z.category_id \
                 JOIN users u ON u.id = z.user_id \
                 WHERE z.entry_date >= $1 AND z.entry_date < $2 \
                 AND to_char(z.entry_date, 'YYYY-MM') <> ALL($3) \
                 AND z.status='approved' AND z.payroll_reported_period IS NULL \
                 AND c.counts_as_work AND z.entry_date >= u.start_date \
                 AND NOT EXISTS (SELECT 1 FROM blocked_days blocked \
                                 WHERE blocked.user_id = z.user_id \
                                 AND blocked.day = z.entry_date) \
                 UNION \
                 SELECT DISTINCT d.user_id, d.day \
                 FROM payroll_reported_days d \
                 JOIN users u ON u.id = d.user_id \
                 WHERE d.day >= $1 AND d.day < $2 \
                 AND to_char(d.day, 'YYYY-MM') <> ALL($3) \
                 AND d.day >= u.start_date \
                 AND NOT EXISTS (SELECT 1 FROM blocked_days blocked \
                                 WHERE blocked.user_id = d.user_id \
                                 AND blocked.day = d.day) \
             ) \
             SELECT wanted.user_id, wanted.day, entry.start_time, entry.end_time, \
                    COALESCE(entry.counts_as_work, FALSE) AS counts_as_work, \
                    COALESCE(entry.already_reported, FALSE) AS already_reported \
             FROM wanted_days wanted \
             LEFT JOIN LATERAL ( \
                 SELECT z.start_time, z.end_time, c.counts_as_work, \
                        z.payroll_reported_period IS NOT NULL AS already_reported \
                 FROM time_entries z \
                 JOIN categories c ON c.id = z.category_id \
                 WHERE z.user_id = wanted.user_id AND z.entry_date = wanted.day \
                 AND z.status='approved' \
             ) entry ON TRUE \
             ORDER BY wanted.user_id, wanted.day, entry.start_time NULLS FIRST",
        )
        .bind(since.to_sql())
        .bind(before.to_sql())
        .bind(owed_periods)
        .fetch_all(&self.pool)
        .await?)
    }

    /// What earlier reports have already declared for these person-days.
    ///
    /// Absent means "no figure recorded" — either the day was never declared,
    /// or it was declared before this ledger existed. The caller decides which
    /// (see `payroll_report::build_late_entry_rows`); this only reports what is
    /// stored.
    pub async fn declared_minutes_for_days(
        &self,
        days: &[(i64, Date)],
    ) -> AppResult<HashMap<(i64, Date), i64>> {
        if days.is_empty() {
            return Ok(HashMap::new());
        }
        let user_ids: Vec<i64> = days.iter().map(|(user_id, _)| *user_id).collect();
        let dates: Vec<Date> = days.iter().map(|(_, day)| *day).collect();
        let rows: Vec<(i64, Date, i64)> = from_sql(
            sqlx::query_as(
                "WITH wanted AS ( \
                 SELECT DISTINCT pair.user_id, pair.day \
                 FROM unnest($1::bigint[], $2::date[]) AS pair(user_id, day) \
             ) \
             SELECT d.user_id, d.day, SUM(d.minutes)::bigint AS minutes \
             FROM payroll_reported_days d \
             JOIN wanted ON wanted.user_id = d.user_id AND wanted.day = d.day \
             GROUP BY d.user_id, d.day",
            )
            .bind(&user_ids)
            .bind(dates.to_sql())
            .fetch_all(&self.pool)
            .await?,
        );
        Ok(rows
            .into_iter()
            .map(|(user_id, day, minutes)| ((user_id, day), minutes))
            .collect())
    }

    /// Reported months whose per-day baseline is known, including zero days.
    pub async fn declared_periods_for_days(
        &self,
        days: &[(i64, Date)],
    ) -> AppResult<HashSet<String>> {
        let periods: HashSet<String> = days
            .iter()
            .map(|(_, day)| day.strftime("%Y-%m").to_string())
            .collect();
        if periods.is_empty() {
            return Ok(HashSet::new());
        }
        let mut periods: Vec<String> = periods.into_iter().collect();
        periods.sort();
        Ok(
            sqlx::query_scalar(
                "SELECT period FROM payroll_reported_periods WHERE period = ANY($1)",
            )
            .bind(&periods)
            .fetch_all(&self.pool)
            .await?
            .into_iter()
            .collect(),
        )
    }

    /// Record the signed person-day declarations this report printed.
    ///
    /// Repeating the same report replaces its own rows instead of adding a
    /// duplicate. A later report writes a separate row, preserving both the
    /// earlier document and the sum that represents what payroll has received.
    pub async fn record_declared_days(
        &self,
        period: &str,
        days: &[(i64, Date, i64)],
    ) -> AppResult<u64> {
        let mut tx = self.pool.begin().await?;
        let rows = Self::record_declared_days_tx(&mut tx, period, days).await?;
        tx.commit().await?;
        Ok(rows)
    }

    async fn record_declared_days_tx(
        tx: &mut PgTransaction<'_>,
        period: &str,
        days: &[(i64, Date, i64)],
    ) -> AppResult<u64> {
        if days.is_empty() {
            return Ok(0);
        }
        let user_ids: Vec<i64> = days.iter().map(|(user_id, _, _)| *user_id).collect();
        let dates: Vec<Date> = days.iter().map(|(_, day, _)| *day).collect();
        let minutes: Vec<i64> = days.iter().map(|(_, _, minutes)| *minutes).collect();
        let result = sqlx::query(
            "INSERT INTO payroll_reported_days (user_id, day, period, minutes) \
             SELECT d.user_id, d.day, $3, SUM(d.minutes)::bigint \
             FROM unnest($1::bigint[], $2::date[], $4::bigint[]) \
                  AS d(user_id, day, minutes) \
             GROUP BY d.user_id, d.day \
             ON CONFLICT (period, user_id, day) DO UPDATE \
             SET minutes = EXCLUDED.minutes, \
                 reported_at = CURRENT_TIMESTAMP",
        )
        .bind(&user_ids)
        .bind(dates.to_sql())
        .bind(period)
        .bind(&minutes)
        .execute(&mut **tx)
        .await?;
        Ok(result.rows_affected())
    }

    /// Every signed day declaration recorded by one report, in stable order.
    pub async fn declared_days_for_period(
        &self,
        period: &str,
    ) -> AppResult<Vec<PayrollDeclaredDay>> {
        Ok(sqlx::query_as(
            "SELECT user_id, day, minutes FROM payroll_reported_days \
             WHERE period = $1 ORDER BY user_id, day",
        )
        .bind(period)
        .fetch_all(&self.pool)
        .await?)
    }

    /// People whose working time this report declared, including people who
    /// have since been archived or whose live entries were corrected away.
    pub async fn users_with_declared_days_for_period(&self, period: &str) -> AppResult<Vec<User>> {
        Ok(sqlx::query_as(
            "SELECT DISTINCT u.id, u.email, u.password_hash, u.first_name, u.last_name, u.role, \
             u.weekly_hours, u.workdays_per_week, u.start_date, u.hire_date, u.active, \
             u.must_change_password, u.created_at, u.allow_reopen_without_approval, \
             u.allow_submission_without_approval, u.dark_mode, u.tracks_time, u.archived_at, \
             u.receives_error_notifications \
             FROM users u \
             JOIN payroll_reported_days d ON d.user_id = u.id \
             WHERE d.period = $1",
        )
        .bind(period)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Whether a period was settled after exact payroll accounting became
    /// available. An accounted period with no content rows is a known-empty
    /// report; an older period with no rows needs the legacy live readback.
    pub async fn payroll_period_accounted(&self, period: &str) -> AppResult<bool> {
        Ok(sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM payroll_reported_periods WHERE period=$1)",
        )
        .bind(period)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Exact rendered rows recorded for one delivered payroll report.
    pub async fn payroll_reported_content(
        &self,
        period: &str,
    ) -> AppResult<Vec<PayrollReportedContentRow>> {
        Ok(sqlx::query_as(
            "SELECT user_id, employee, kind, category, from_date, to_date, days, minutes, \
                    medical_certificate_required \
             FROM payroll_reported_content WHERE period=$1 ORDER BY position",
        )
        .bind(period)
        .fetch_all(&self.pool)
        .await?)
    }

    async fn record_payroll_reported_content_tx(
        tx: &mut PgTransaction<'_>,
        period: &str,
        rows: &[PayrollReportedContentRow],
    ) -> AppResult<u64> {
        sqlx::query("DELETE FROM payroll_reported_content WHERE period=$1")
            .bind(period)
            .execute(&mut **tx)
            .await?;
        if rows.is_empty() {
            return Ok(0);
        }

        let mut query = QueryBuilder::<Postgres>::new(
            "INSERT INTO payroll_reported_content (period, position, user_id, employee, kind, \
             category, from_date, to_date, days, minutes, medical_certificate_required) ",
        );
        query.push_values(rows.iter().enumerate(), |mut values, (position, row)| {
            values
                .push_bind(period)
                .push_bind(position as i64)
                .push_bind(row.user_id)
                .push_bind(&row.employee)
                .push_bind(&row.kind)
                .push_bind(&row.category)
                .push_bind(row.from_date.to_sql())
                .push_bind(row.to_date.to_sql())
                .push_bind(row.days)
                .push_bind(row.minutes)
                .push_bind(row.medical_certificate_required);
        });
        Ok(query.build().execute(&mut **tx).await?.rows_affected())
    }

    /// Atomically record every declaration in a sent report, mark the live
    /// rows it accounted for, snapshot its rendered content, and settle its
    /// queue entry.
    ///
    /// When a PDF is sent, SMTP has accepted it before this runs. Keeping the
    /// declaration ledger, both marker families, and queue deletion in one
    /// transaction means a retry sees either the original document's complete
    /// accounting state or none of it. A transient failure is retried by the
    /// caller; if all attempts fail, the period remains queued rather than
    /// exposing partially committed accounting state. Returns `None` when an
    /// absence version no longer matches, leaving the whole period queued.
    #[allow(clippy::too_many_arguments)]
    pub async fn record_payroll_report_delivery(
        &self,
        period: &str,
        period_start: Date,
        period_end: Date,
        period_entries: &[PayrollEntrySnapshot],
        declared_days: &[(i64, Date, i64)],
        carried: PayrollCarryScope<'_>,
        reported_absence_snapshots: &[(i64, String)],
        carried_absence_snapshots: &[(i64, String)],
        content_rows: &[PayrollReportedContentRow],
    ) -> AppResult<Option<(u64, u64, u64, u64)>> {
        let mut tx = self.pool.begin().await?;
        let mut versions = HashMap::new();
        for (id, version) in reported_absence_snapshots
            .iter()
            .chain(carried_absence_snapshots)
        {
            if versions
                .insert(*id, version.as_str())
                .is_some_and(|old| old != version.as_str())
            {
                return Ok(None);
            }
        }
        let ids: Vec<i64> = versions.keys().copied().collect();
        let current: Vec<(i64, String)> =
            sqlx::query_as("SELECT id, xmin::text FROM absences WHERE id = ANY($1) FOR UPDATE")
                .bind(&ids)
                .fetch_all(&mut *tx)
                .await?;
        for (id, version) in current {
            if versions.remove(&id) != Some(version.as_str()) {
                return Ok(None);
            }
        }
        if !versions.is_empty() {
            return Ok(None);
        }
        sqlx::query(
            "INSERT INTO payroll_reported_periods (period) VALUES ($1) \
             ON CONFLICT (period) DO NOTHING",
        )
        .bind(period)
        .execute(&mut *tx)
        .await?;
        let declared = Self::record_declared_days_tx(&mut tx, period, declared_days).await?;
        let mut snapshots = reported_absence_snapshots.to_vec();
        snapshots.extend_from_slice(carried_absence_snapshots);
        snapshots.sort_unstable();
        snapshots.dedup();
        let absences =
            Self::mark_payroll_reported_absences_exact_tx(&mut tx, period, &snapshots).await?;
        let entries = TimeEntryDb::mark_payroll_reported_tx(
            &mut tx,
            period,
            period_start,
            period_end,
            period_entries,
            carried,
        )
        .await?;
        let content =
            Self::record_payroll_reported_content_tx(&mut tx, period, content_rows).await?;
        sqlx::query("DELETE FROM payroll_report_queue WHERE period = $1")
            .bind(period)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(Some((declared, absences, entries, content)))
    }

    /// Legacy readback for approved, work-crediting entries in `[from, to]`
    /// marked as accounted for by `period`'s report.
    ///
    /// Reports sent after migration 047 use `declared_days_for_period`, which
    /// preserves exact net values. This remains for older reports that have no
    /// ledger rows and cannot be reconstructed more precisely.
    pub async fn time_entries_reported_in_range(
        &self,
        period: &str,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<(i64, Date, String, String)>> {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT z.user_id, z.entry_date, z.start_time, z.end_time FROM time_entries z \
             JOIN categories c ON c.id = z.category_id \
             WHERE z.payroll_reported_period = $1 \
             AND z.entry_date BETWEEN $2 AND $3 \
             AND z.status='approved' AND c.counts_as_work \
             ORDER BY z.user_id, z.entry_date, z.start_time",
            )
            .bind(period)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// User IDs with payroll-relevant absences (auto_approve_past OR unpaid) in period.
    pub async fn user_ids_with_payroll_absences_in_range(
        &self,
        from: Date,
        to: Date,
    ) -> AppResult<HashSet<i64>> {
        let rows: Vec<(i64,)> = sqlx::query_as(
            "SELECT DISTINCT a.user_id FROM absences a JOIN absence_categories c ON c.id = a.category_id \
             WHERE a.status IN ('approved','cancellation_pending') AND (c.auto_approve_past=TRUE OR c.unpaid=TRUE) \
             AND a.end_date >= $1 AND a.start_date <= $2",
        )
        .bind(from.to_sql())
        .bind(to.to_sql())
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// User IDs with an undecided absence request overlapping the period.
    /// Their approvers are the ones who can settle it, and an undecided request
    /// is one of the few things that genuinely holds the payroll report back.
    pub async fn user_ids_with_requested_absences_in_range(
        &self,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<i64>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT user_id FROM absences \
             WHERE status='requested' AND end_date >= $1 AND start_date <= $2",
        )
        .bind(from.to_sql())
        .bind(to.to_sql())
        .fetch_all(&self.pool)
        .await?)
    }

    /// Whether an undecided absence request in the period falls into a category
    /// the payroll report actually prints — sick-like or unpaid.
    ///
    /// The plain [`Self::has_requested_absences_in_period`] answers a different
    /// question and is right for the timesheet PDF, which shows every absence.
    /// For payroll it would hold the report back over an undecided holiday
    /// request that would never have appeared in the document.
    pub async fn has_requested_payroll_absences_in_period(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<bool> {
        Ok(sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS ( \
                SELECT 1 FROM absences a \
                JOIN absence_categories c ON c.id = a.category_id \
                WHERE a.user_id=$1 AND a.status='requested' \
                AND (c.auto_approve_past=TRUE OR c.unpaid=TRUE) \
                AND a.end_date >= $2 AND a.start_date <= $3 \
             )",
        )
        .bind(user_id)
        .bind(from.to_sql())
        .bind(to.to_sql())
        .fetch_one(&self.pool)
        .await?)
    }

    /// Returns true when the current start date would cause the PDF renderer to
    /// hide existing report content in this period.
    pub async fn has_report_content_before_start_date(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
        user_start_date: Date,
    ) -> AppResult<bool> {
        if user_start_date <= from {
            return Ok(false);
        }

        Ok(sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS ( \
                SELECT 1 FROM time_entries te \
                WHERE te.user_id=$1 \
                AND te.entry_date BETWEEN $2 AND $3 \
                AND te.entry_date < $4 \
                AND te.status != 'rejected' \
                UNION ALL \
                SELECT 1 FROM absences a \
                WHERE a.user_id=$1 \
                AND a.status IN ('approved','cancellation_pending') \
                AND a.end_date >= $2 \
                AND a.start_date <= $3 \
                AND a.start_date < $4 \
             )",
        )
        .bind(user_id)
        .bind(from.to_sql())
        .bind(to.to_sql())
        .bind(user_start_date.to_sql())
        .fetch_one(&self.pool)
        .await?)
    }

    /// Absence ranges in a period for the submission-reminder and user-facing
    /// completeness check.
    ///
    /// Includes `requested`, `approved`, and `cancellation_pending` absences.
    /// A `requested` absence already blocks time-entry creation via `validate_entry`
    /// (the employee cannot log work on days covered by a pending non-auto-approve
    /// absence), so those days must also be treated as excused here.  Excluding them
    /// would make any week containing a backdated requested absence permanently
    /// unsubmittable and trigger endless submission reminders until the approver
    /// decides.
    pub async fn absence_ranges_in_period(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<(Date, Date, String)>> {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT a.start_date, a.end_date, c.slug \
             FROM absences a JOIN absence_categories c ON c.id = a.category_id \
             WHERE a.user_id=$1 AND a.status IN ('requested','approved','cancellation_pending') \
             AND a.end_date >= $2 AND a.start_date <= $3",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// Absence ranges in a period using only finalized statuses (`approved`,
    /// `cancellation_pending`).  Used by the PDF-export gate: a `requested`
    /// absence means the month is not yet decided, so it should not pass the gate
    /// because the PDF content side (`approved_absence_rows`) excludes requested
    /// absences, so those days would render as 0-hour rows with a full daily
    /// deficit in the archived timesheet.
    pub async fn finalized_absence_ranges_in_period(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<(Date, Date, String)>> {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT a.start_date, a.end_date, c.slug \
             FROM absences a JOIN absence_categories c ON c.id = a.category_id \
             WHERE a.user_id=$1 AND a.status IN ('approved','cancellation_pending') \
             AND a.end_date >= $2 AND a.start_date <= $3",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// Absence ranges in a period that still wait for a decision: a request
    /// nobody has approved or turned down yet (`requested`), or an approved
    /// absence somebody asked to cancel (`cancellation_pending`). Either
    /// decision can change the target of the days the absence covers, which is
    /// why the flextime balance leaves such a week out until it is made.
    pub async fn undecided_absence_ranges_in_period(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<(Date, Date, String)>> {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT a.start_date, a.end_date, c.slug \
             FROM absences a JOIN absence_categories c ON c.id = a.category_id \
             WHERE a.user_id=$1 AND a.status IN ('requested','cancellation_pending') \
             AND a.end_date >= $2 AND a.start_date <= $3",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// Returns true when an undecided absence request overlaps the period.
    /// The report-upload gate uses this as a hard stop: even if the affected
    /// days already have submitted entries, the month is not final until the
    /// request is approved, rejected, or withdrawn.
    pub async fn has_requested_absences_in_period(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<bool> {
        Ok(sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS ( \
                SELECT 1 FROM absences a \
                WHERE a.user_id=$1 AND a.status='requested' \
                AND a.end_date >= $2 AND a.start_date <= $3 \
             )",
        )
        .bind(user_id)
        .bind(from.to_sql())
        .bind(to.to_sql())
        .fetch_one(&self.pool)
        .await?)
    }

    /// All active users for team report. Admins see everyone; team leads see their team.
    pub async fn active_team_members(
        &self,
        requester_id: i64,
        is_admin: bool,
    ) -> AppResult<Vec<User>> {
        const SEL: &str =
            "SELECT id, email, password_hash, first_name, last_name, role, \
             weekly_hours, workdays_per_week, start_date, hire_date, active, must_change_password, created_at, \
             allow_reopen_without_approval, allow_submission_without_approval, dark_mode, \
             tracks_time, archived_at, \
             receives_error_notifications \
             FROM users";
        if is_admin {
            Ok(QueryBuilder::<Postgres>::new(format!(
                "{SEL} WHERE active=TRUE ORDER BY last_name, first_name, id"
            ))
            .build_query_as::<User>()
            .fetch_all(&self.pool)
            .await?)
        } else {
            // Non-admin leads see themselves plus direct reports, but admin
            // subjects are excluded from lead-scoped team views (user-guide).
            Ok(QueryBuilder::<Postgres>::new(format!(
                "{SEL} WHERE active=TRUE \
                 AND (id=$1 OR id IN (\
                     SELECT ua.user_id FROM user_approvers ua \
                     JOIN users u ON u.id = ua.user_id \
                     WHERE ua.approver_id=$1 AND u.active=TRUE AND u.role != 'admin'\
                 )) \
                 ORDER BY last_name, first_name, id"
            ))
            .build_query_as::<User>()
            .bind(requester_id)
            .fetch_all(&self.pool)
            .await?)
        }
    }

    /// All users who should appear in a monthly timesheet export for a given period.
    ///
    /// Only users currently active and tracking time qualify. Once someone is
    /// deactivated or switched to tracking-disabled (pure-admin) mode, none of
    /// their activity is archived anymore, no matter what it contains — nobody
    /// can act on a stuck queue entry for such an account (they cannot manage
    /// their own data, and it is hidden from every other admin's view too), so
    /// including it would only queue an export that can never become ready.
    /// Users whose current start date is after the period are intentionally
    /// excluded because the renderer would suppress those pre-start rows.
    pub async fn timesheet_members_for_period(&self, to: Date) -> AppResult<Vec<User>> {
        const SQL: &str =
            "SELECT id, email, password_hash, first_name, last_name, role, \
             weekly_hours, workdays_per_week, start_date, hire_date, active, must_change_password, created_at, \
             allow_reopen_without_approval, allow_submission_without_approval, dark_mode, \
             tracks_time, archived_at, \
             receives_error_notifications \
             FROM users \
             WHERE start_date <= $1 \
             AND active=TRUE AND tracks_time=TRUE \
             ORDER BY last_name, first_name, id";
        Ok(sqlx::query_as(SQL)
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?)
    }

    /// The date a user's flextime ledger starts at.
    pub async fn user_start_date(&self, user_id: i64) -> AppResult<Date> {
        Ok(from_sql(
            sqlx::query_scalar("SELECT start_date FROM users WHERE id=$1")
                .bind(user_id)
                .fetch_one(&self.pool)
                .await?,
        ))
    }

    /// Time entry rows for flextime (raw: date, start, end, status, counts_as_work).
    pub async fn flextime_entries(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<(Date, String, String, String, bool)>> {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT z.entry_date, z.start_time, z.end_time, z.status, c.counts_as_work \
             FROM time_entries z \
             JOIN categories c ON c.id = z.category_id \
             WHERE z.user_id=$1 AND z.entry_date BETWEEN $2 AND $3 \
             ORDER BY entry_date, start_time",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// Category entries for a user (for per-category report).
    /// Returns (date, start, end, cat_name, cat_color, minutes, counts_as_work, status, comment).
    #[allow(clippy::type_complexity)]
    pub async fn category_entries_for_user(
        &self,
        user_id: i64,
        from: Date,
        to: Date,
    ) -> AppResult<
        Vec<(
            Date,
            String,
            String,
            String,
            String,
            i64,
            bool,
            String,
            Option<String>,
        )>,
    > {
        Ok(from_sql(
            sqlx::query_as(
                "SELECT z.entry_date, z.start_time, z.end_time, c.name, c.color, \
             z.category_id, c.counts_as_work, z.status, z.comment \
             FROM time_entries z JOIN categories c ON c.id=z.category_id \
             WHERE z.user_id=$1 AND z.entry_date BETWEEN $2 AND $3 \
             ORDER BY z.entry_date, z.start_time",
            )
            .bind(user_id)
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?,
        ))
    }

    /// All active time-tracking users in the team scope for the category report
    /// whose contract has begun by `period_end`. Pure-admin users
    /// (tracks_time=FALSE) are excluded to stay consistent with the team
    /// overview report, which filters them out via `.filter(|m| m.tracks_time)`
    /// and leaves out people who had not started yet in the same way.
    pub async fn team_category_members(
        &self,
        requester_id: i64,
        is_admin: bool,
        period_end: Date,
    ) -> AppResult<Vec<(i64, String, String)>> {
        if is_admin {
            Ok(sqlx::query_as(
                "SELECT id, first_name, last_name FROM users \
                 WHERE active=TRUE AND tracks_time=TRUE AND start_date <= $1 \
                 ORDER BY last_name, first_name, id",
            )
            .bind(period_end.to_sql())
            .fetch_all(&self.pool)
            .await?)
        } else {
            // Non-admin leads: exclude admin subjects from lead-scoped views.
            Ok(sqlx::query_as(
                "SELECT id, first_name, last_name FROM users \
                 WHERE active=TRUE AND tracks_time=TRUE AND start_date <= $2 \
                 AND (id=$1 OR id IN (\
                     SELECT ua.user_id FROM user_approvers ua \
                     JOIN users u ON u.id = ua.user_id \
                     WHERE ua.approver_id=$1 AND u.active=TRUE AND u.role != 'admin'\
                 )) \
                 ORDER BY last_name, first_name, id",
            )
            .bind(requester_id)
            .bind(period_end.to_sql())
            .fetch_all(&self.pool)
            .await?)
        }
    }

    /// Category rows for either a specific user or the requester's team scope.
    /// Returns (category_name, color, start_time, end_time).
    pub async fn category_rows_for_scope(
        &self,
        requester_id: i64,
        is_admin: bool,
        target_user_id: Option<i64>,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<(String, String, String, String)>> {
        if let Some(user_id) = target_user_id {
            return Ok(sqlx::query_as(
                "SELECT c.name, c.color, z.start_time, z.end_time \
                 FROM time_entries z \
                 JOIN users u ON u.id=z.user_id \
                 JOIN categories c ON c.id=z.category_id \
                 WHERE z.status != 'rejected' AND z.entry_date >= u.start_date \
                 AND z.entry_date BETWEEN $1 AND $2 AND z.user_id = $3",
            )
            .bind(from.to_sql())
            .bind(to.to_sql())
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?);
        }

        if is_admin {
            Ok(sqlx::query_as(
                "SELECT c.name, c.color, z.start_time, z.end_time \
                 FROM time_entries z \
                 JOIN users u ON u.id=z.user_id \
                 JOIN categories c ON c.id=z.category_id \
                 WHERE z.status != 'rejected' AND u.active=TRUE AND u.tracks_time=TRUE \
                 AND z.entry_date >= u.start_date \
                 AND z.entry_date BETWEEN $1 AND $2",
            )
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?)
        } else {
            Ok(sqlx::query_as(
                "SELECT c.name, c.color, z.start_time, z.end_time \
                 FROM time_entries z \
                 JOIN users u ON u.id=z.user_id \
                 JOIN categories c ON c.id=z.category_id \
                 WHERE z.status != 'rejected' AND u.active=TRUE AND u.tracks_time=TRUE \
                 AND z.entry_date >= u.start_date \
                 AND z.entry_date BETWEEN $1 AND $2 \
                 AND z.user_id IN (SELECT id FROM users WHERE id = $3 \
                     OR id IN (SELECT ua.user_id FROM user_approvers ua \
                               JOIN users u2 ON u2.id = ua.user_id \
                               WHERE ua.approver_id = $3 AND u2.active=TRUE AND u2.role != 'admin'))",
            )
            .bind(from.to_sql())
            .bind(to.to_sql())
            .bind(requester_id)
            .fetch_all(&self.pool)
            .await?)
        }
    }

    /// Team-scope category rows. Returns (user_id, category_name, color, start_time, end_time).
    pub async fn team_category_entry_rows(
        &self,
        requester_id: i64,
        is_admin: bool,
        from: Date,
        to: Date,
    ) -> AppResult<Vec<(i64, String, String, String, String)>> {
        if is_admin {
            Ok(sqlx::query_as(
                "SELECT z.user_id, c.name, c.color, z.start_time, z.end_time \
                 FROM time_entries z \
                 JOIN users u ON u.id=z.user_id \
                 JOIN categories c ON c.id=z.category_id \
                 WHERE z.status != 'rejected' AND u.active=TRUE AND u.tracks_time=TRUE \
                 AND z.entry_date >= u.start_date \
                 AND z.entry_date BETWEEN $1 AND $2",
            )
            .bind(from.to_sql())
            .bind(to.to_sql())
            .fetch_all(&self.pool)
            .await?)
        } else {
            Ok(sqlx::query_as(
                "SELECT z.user_id, c.name, c.color, z.start_time, z.end_time \
                 FROM time_entries z \
                 JOIN users u ON u.id=z.user_id \
                 JOIN categories c ON c.id=z.category_id \
                 WHERE z.status != 'rejected' AND u.active=TRUE AND u.tracks_time=TRUE \
                 AND z.entry_date >= u.start_date \
                 AND z.entry_date BETWEEN $1 AND $2 \
                 AND z.user_id IN (SELECT id FROM users WHERE id = $3 \
                     OR id IN (SELECT ua.user_id FROM user_approvers ua \
                               JOIN users u2 ON u2.id = ua.user_id \
                               WHERE ua.approver_id = $3 AND u2.active=TRUE AND u2.role != 'admin'))",
            )
            .bind(from.to_sql())
            .bind(to.to_sql())
            .bind(requester_id)
            .fetch_all(&self.pool)
            .await?)
        }
    }
}
