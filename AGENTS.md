# Zerf - Agent Reference

Zerf (Zeiterfassung) is a self-hosted time tracking and absence management platform for teams. It covers working hours, leave requests, approvals, and monthly reports. Data stays on your infrastructure.

## General style
- Use simple language, concise and natural formulations.

## Development Workflow

- All development happens on `main`.
- Commit and push completed changes directly to `main` unless explicitly instructed otherwise.
- Do not create feature branches or pull requests unless explicitly requested.

## Repository Layout

```
backend/      Rust/Axum HTTP API + PostgreSQL integration
frontend/     Svelte 5 single-page app
docker/       Docker Compose configurations and Dockerfiles
migrations/   SQL migrations (backend/migrations/)
scripts/      Backup utility
```

## Backend

**Language/Runtime**: Rust (Edition 2021), async Tokio multi-thread runtime
**Framework**: Axum 0.8
**Database**: PostgreSQL via sqlx 0.9 (compile-time checked queries, built-in migrations)
**Crate name**: `zerf`

### Key dependencies

| Crate | Purpose |
|-------|---------|
| axum + tower | HTTP routing and middleware |
| sqlx | PostgreSQL queries and migrations |
| argon2 + subtle | Password hashing and constant-time comparison |
| rand | CSPRNG (session tokens) |
| lettre | SMTP email delivery |
| reqwest | External holiday API calls |
| jiff + jiff-sqlx | Dates, times and time zones; `jiff-sqlx` carries them to and from PostgreSQL |
| csv | Report CSV export |
| tracing | Structured logging |

### Architecture: 3-layer structure

The backend is organised into three strict layers. See `ARCHITECTURE.md` for the full spec.

```
handlers/ → services/ → repository/
```

| Layer | Location | Rule |
|-------|----------|------|
| **Handlers** | `src/handlers/*.rs` | HTTP only. Extract request, call service, return JSON. No `sqlx`, no `repository` imports. |
| **Services** | `src/services/*.rs` | Business logic. Own transactions, dispatch notifications. No `axum::extract/response`. |
| **Repository** | `src/repository/*.rs` | SQL only. No business rules. Only `AppError::NotFound` via `From<sqlx::Error>`. |

Additional modules:

| Module | Purpose |
|--------|---------|
| `middleware/auth.rs` | `auth_middleware`, `User` struct, cookie/token/CSRF helpers — single source of `User` |
| `background/` | Scheduled loops: submission reminders, approval reminders, holiday seeding, monthly timesheet upload, monthly payroll report |
| `state.rs` | `AppState` definition |
| `router.rs` | Route declarations (`build_api_router`, `build_app`) |
| `config.rs` | Environment variable loading |
| `db.rs` | Connection pool setup |
| `error.rs` | `AppError`, `AppResult` |
| `audit.rs` | Audit log dispatch |
| `email.rs` | SMTP delivery via lettre |
| `i18n.rs` | Backend translations |
| `time_calc.rs` | Time duration helpers |

**Key types:**

| Type | Location | Role |
|------|----------|------|
| `AppState` | `state.rs` | Holds `pool`, `db` (repo façade), `cfg`, `notifications` |
| `User` | `middleware/auth.rs` | Authenticated requester extracted by `auth_middleware` |
| `repository::Db` | `repository/mod.rs` | Façade owning all sub-repositories |
| `*Db` (e.g. `UserDb`) | `repository/*.rs` | Domain-specific query collections |

**Sub-repositories** (fields on `repository::Db`):

`sessions`, `users`, `time_entries`, `flextime_adjustments`, `absences`, `reopen_requests`, `categories`, `holidays`, `notifications`, `audit`, `settings`, `reports`, `export_queue`, `payroll_queue`, `error_queue`, `email_queue`, `work_schedules`

**Access patterns in services:**

```rust
// Simple reads via the façade
let entries = app_state.db.time_entries.list_for_user(user_id, from, to).await?;

// Transaction-bound writes (services own the transaction lifecycle)
let mut tx = app_state.db.users.begin().await?;
SubDb::method_tx(&mut *tx, ...).await?;
tx.commit().await?;
// Dispatch notifications AFTER commit:
services::notifications::create(...).await?;

// Standalone context (background tasks)
let user = UserDb::new(pool.clone()).find_by_id(id).await?;
```

**Type conversion:** Repository structs are converted to service/response types via `repo_*_to_service()` helpers located in the relevant service module (e.g. `services::users::repo_user_to_auth_user()`).

**Dates and times** use `jiff` (`civil::Date`, `civil::Time`, `Timestamp`,
`ZonedDateTime`). sqlx has no jiff support of its own, so every value crosses
the database boundary through a `jiff_sqlx` wrapper, and
`repository/sql_time.rs` keeps that to one pattern per direction:

- Binding: `.bind(value.to_sql())`, also for an `Option` or a slice.
- A `FromRow` field names its column type:
  `#[sqlx(try_from = "jiff_sqlx::Date")]` (or `Time`, `Timestamp`); an
  `Option` field wraps it in `Nullable`, as in
  `"crate::repository::sql_time::Nullable<jiff_sqlx::Timestamp>"`.
- A tuple or scalar is fetched as the wrapper type and converted with
  `from_sql(...)`.

jiff's calendar accessors return `i16`/`i8`; `time_calc::CalendarNumbers`
(`year_number`, `month_number`, `day_number`) gives the `i32`/`u32` the rest
of the code works with, and `time_calc::Days` adds or subtracts whole days.
Durations are `jiff::SignedDuration`; add one to a `Timestamp`, never a day
`Span`, which jiff refuses. The time zone database is built into the binary
(`tzdb-bundle-always`) because the production image has no system copy; where
the system has one, jiff prefers it. A local time the clocks skip has no
instant: `background::schedule::resolve_local_time` moves on to the next
minute that exists, and a repeated time resolves to its first occurrence.

**Rules:**
- SQL is allowed only in `backend/src/repository/*.rs` (plus `db.rs` bootstrap).
- Handlers must not import `sqlx` or `crate::repository`.
- Services must not import `axum::extract`, `axum::response`, or `axum::routing`.
- All new database operations must go through repository methods.

### Background tasks (spawned in main.rs)

- Auth cleanup: purge expired sessions and login attempts (hourly)
- Notification cleanup: delete notifications older than 90 days (daily)
- Holiday scheduler: ensure current and next year holidays exist (weekly, Monday noon).
  Imported holidays are replaced for this year and later only, also when the
  country or region changes: every target is recomputed on each query, so
  removing a past year's holidays would rewrite balances that are long settled
- Submission reminder scheduler. On the deadline day `run_check` reminds
  everybody who tracks time, with the question that fits the contract: people
  with a target schedule about every week not handed in, empty ones included
  (`find_unsubmitted_weeks`); assistants and contracts without weekly hours —
  the ones `roles::has_submission_obligation` exempts — only about weeks
  holding a draft or an uncorrected rejection
  (`find_weeks_with_unsubmitted_bookings`), for every past month. The second
  group was once left out, and since the month-end pass below only looks at the
  month just finished, an older draft was chased by nobody while it held that
  month's archive back and kept its hours out of the payroll report. It also
  carries two month-boundary passes, both at
  08:00 on every third day from the 1st — `month_reminder_is_due_now`).
  `run_month_end_check` asks the assistants who still hold a booking they never
  handed in; `run_month_weeks_reminder` names the finished month's missing weeks
  for people with a target schedule, where a bookingless week *is* evidence —
  for an assistant it is not. The week straddling the turn of the month joins
  that list only from its Friday and is judged solely on its in-month days
  (`reports::unsubmitted_weeks_in_month`). Both re-decide their audience on
  every run and only fire on something genuinely missing: a week handed in and
  merely awaiting a decision is the approver's move, not the employee's. They
  repeat rather than firing once because what they ask for is exactly what holds
  the payroll report up — chasing it once would leave a report blocked by
  something nobody is being reminded of, and would lose the whole month's
  reminder to a restart on the 1st. The deadline named is the organisation's own
  `submission_deadline_day`, with the payroll send day − 1 as a fallback; past
  that date the message drops to the plain missing-weeks wording rather than
  naming a day that has gone by)
- Approval reminder scheduler (weekly, plus a **month-end pass** on the same
  every-third-day rhythm for days of the finished month that are handed in but
  undecided — an undecided day holds the payroll report, so it is chased until
  it is decided, not once)
- Monthly timesheet PDF upload to Nextcloud (daily, after midnight)
- Monthly payroll report email to the tax office (daily, after midnight)
- Error-notification worker: drains `error_notification_queue` and alerts opted-in admins in-app + by email (poll every 10s)
- Email queue worker: drains `email_queue` and delivers via SMTP, guarded by a shared circuit breaker; retries a failed mail on a widening schedule (up to about 17 hours) and alerts opted-in admins only once it gives the mail up (poll every 2 minutes)

Both monthly jobs share `background/schedule.rs` (daily loop, `YYYY-MM` period
math, queue backfill through the previous month, day-of-month deferral) and the
`services::reports::month_export_readiness` gate, so they judge "this month is
final" by the same rules.

**Weeks, never days.** Submitting and approving are week-level operations in the
product, not day-level: `Submit Week` hands in every draft of that week and the
approver decides a `(user, week)` group as one block (`buildPendingWeeks`). No
UI can approve a single entry, and `roles::has_submission_obligation` does *not*
carve anyone out of that workflow — assistants submit and get approved like
everyone else; the flag only says whose weeks may be *demanded* to be complete.
Every completeness/finality judgement in the app works on
whole ISO weeks. `reports::week_is_accounted_for` is the single implementation:
because submitting and approving cover a week at a time, a single day carrying
the required status *is* the whole week being handed in, regardless of how many
days the person worked and regardless of
`workdays_per_week`; a week with nothing booked passes only when nothing was
due — every one of *that contract's* working days a holiday, an absence, or
before the start date. It asks the working-day timeline, so somebody on Tuesday
to Friday who takes their whole week off is not chased for the bare Monday
they never work. Judging against the whole Monday-to-Friday pool is exactly
what used to chase them.

`time_calc::scheduled_leave_days` is the single implementation of that
calendar, and it returns the *days*, not just their number, because a quota —
which a contract with no recorded pattern still has — must be applied once
across the whole window and the buckets cut out of the result afterwards.
Counting two narrower windows applies it to each: "taken up to today" plus
"upcoming from tomorrow", or the halves either side of a carryover expiry,
billed one straddling week twice over. Everything goes through it:
`workdays_for_ranges_in_window*`, the leave tiles, the team report's
taken/planned columns, the carryover chain and the leave-account budget check.
A proposed absence is priced as the difference between the year counted with it
and without it, never on its own, so a week already partly booked cannot cost
its quota a second time — pricing it alone rejected requests that in fact fit.

The count-based calendar this replaced survives only inside `time_calc`'s test
module, as the reference an equivalence test measures against: a contract with
no recorded pattern is charged exactly what it always was, swept over hundreds
of ranges and every day count.

`time_calc::scheduled_days_per_range` is the per-range counterpart, for callers
that print or bill each range separately and still need those numbers to add up
to what the days cost: it returns one count per range, attributing them in
chronological order. The payroll report's absence rows — the ordinary table and
the catch-up one alike — go through it, per person and across every row the
document prints for them. Counting each absence alone re-applied the quota to
each of them, so two sick notes inside one calendar week claimed more days of
continued pay from a part-time contract than that week can ever hold. A row left with no days of its own is still marked as reported: the
document did account for it, an earlier row simply held every day the week has,
and leaving it unmarked would hand it to a later report's catch-up section —
which, counting it alone, gives it exactly the days this document withheld.
Regular and late rows are counted together before either section is rendered,
so a week crossing a month boundary receives the quota only once.

The frontend keeps no calendar of its own. Every page showing a leave-day
figure — the Absences list, the person report's stat cards, the team report's
absence table — prints the `days` the server put on each row
(`services::absences::fill_counted_days`), and the request dialog asks
`GET /absences/workday-preview` rather than working its own number out. It used
to mirror the rule in `apiMappers.js`, and a mirror is a thing that can drift:
when the server learned a contract's weekdays and the browser had not, the
dialog promised a day count the booking was not charged.

The count belongs to a **leave account**, not to the person, so
`fill_counted_days` groups within one account and never across two. That is
what the rest of the backend does — `leave_account_absences_in_year` loads one
account's bookings at a time — and a week can legitimately draw on two
accounts: a
part-timer taking two days of one category and three of another in one week
costs the first account two days and the second three, even where that totals
more than the week's own working days. Pooling the quota across the person
instead silently took days off one account because another had already spent
them. A request that was turned down or withdrawn gets a group of its own: it
still shows how long it was, but it must not absorb days a live booking is
charged for. The account an absence is billed to stays off the wire
(`leave_account_category_id` is `skip_serializing`); nothing outside the server
needs it now that the server answers the question it was needed for.

**A year's budget has one formula**, `absence_balance::entitlement_days_used`:
days up to the carryover expiry spend carryover first, the rest of them and
every later day come out of the year's own entitlement. The balance cards and
the check of a request both use it. Two rules around it are easy to lose:

- Leftover days can be booked for next year before this year ends, so a booking
  is also checked against the *later* years whose carryover it reduces
  (`validate_carryover_spent_in_later_years`). Checking only the years a request
  touches let the same days be booked twice. A later year that is overdrawn
  anyway blocks nothing; only a request that makes it worse is refused.
- "Available" counts carryover only as far as working days exist before its
  expiry (`spendable_carryover_days`). An account whose carryover expires on
  1 January has none to spend, because that day is a holiday.

The payroll report's absence rows are the deliberate exception: they union per
*person* across categories, because their question is "how many working days
was this person absent", and a document claiming five absent days in a week
somebody works four is wrong whatever the days were booked as.

**Who may use a category** is saved as a full list, and the dialogs offer only
people who are not archived. `CategoryDb` and `AbsenceCategoryDb` therefore
leave archived people out of the comparison (`UserDb::archived_user_ids_tx`):
reading their absence from the list as "access withdrawn" took every category
and leave entitlement from somebody who was restored later. A new category goes
to everybody who is active and tracks time; the dialogs tick exactly those
(`userIdsGivenNewCategories`), because an untouched list is not sent.

**A leave day is worth one of the contract's own working days.** It did not
use to be: a leave day removed one *potential* day of target
(`weekly_hours / 5`) while the leave account was charged per calendar workday
capped at `workdays_per_week`. Those two units disagreed, so on a three-day,
24-hour contract the same three leave days bought a whole week off when booked
Monday to Friday and 60% of a week when booked Monday to Wednesday. Booking the
days somebody actually works cost them the leave days *and* left them nearly
ten hours short for the week. The root cause was that `workdays_per_week` only
ever said *how many* days somebody works, never *which*, so every calculation
had to guess and the guesses disagreed with each other.

**Fixed working weekdays are the replacement rule.** `user_work_weekdays`
(migration 048) records which weekdays a contract places work on, and
`time_calc::WorkSchedule`, `WorkScheduleHistory`, `scheduled_leave_days` and
`scheduled_day_minutes` implement the rule: a
working day carries `weekly_hours / <days actually worked>` and one covered by
an absence costs one leave day; a day that is not a working day carries nothing,
costs nothing, and makes hours booked on it pure overtime; a public holiday
costs the day's target and no leave.

**Every calculation goes through them.** The range and month report, the
flextime day ledger, the leave-day counters (including the bulk form team
reports use), the "does this request contain a working day" check, the cost of
a flextime-bearing absence, the payroll report's absence rows, and
`week_is_accounted_for` — which decides whether a week with nothing booked was
due anything — all ask the timeline, per day. Asking once for a whole span
would judge part of it under a pattern that was not in force on it.

`services::work_schedules::history_for` is the only way a calculation should
obtain a timeline, and `contract_schedule` the same thing looked up by user id
alone. Both apply the rule that **a contract with no work target never has
fixed working days**, whatever rows it carries: somebody who moves from
employee to assistant keeps their pattern rows, because the months they worked
that way really happened and a report over them has to read them, but nothing
applies those rows while the contract has no target. Deleting them instead
would lose the pattern for good if the same person moved back.

**The browser holds no copy of any of this.** The leave days a booking costs
travel with the booking (`Absence::days`, filled by the listing endpoints,
which know the window), the request dialog asks
`GET /absences/workday-preview`, and a day's target comes from the range
report's `target_min` (capped at today, for a running total) and
`full_target_min` (uncapped, for a day card). `apiMappers.js` and
`lib/domain/time.js` used to mirror the rule and could drift from it; they no
longer contain it.

With the days known there is no weekly quota and no whole-week arithmetic left:
a week cannot hold more of a contract's working days than the contract has, so
a week split by a month or year boundary is charged correctly with no special
handling — each day simply belongs to the period it falls in. That is also why
every target is summed **day by day over a range**, never week by week: summing
whole weeks to build a month puts the week straddling the month's end into both
months, which is the double count the per-day rule exists to remove.

**Targets are summed exactly and rounded once.** A day's share of the week is
often no whole minute (11.7 hours over five days are 140.4), and rounding every
day moved a balance by up to two and a half minutes a week.
`time_calc::ExactMinutes` therefore keeps targets and balances in hundredths of
a minute, which any contract with at most two decimals fills without a
remainder. Everything that keeps counting uses the exact value
(`MonthReport::exact_target`, `exact_balance` on the ledger days and monthly
rows, the flextime cost of an absence). The API and the documents get whole
minutes, read off the *rounded running total*: a ledger day, a monthly row or a
report day carries the step from one rounded total to the next, so the rows
always add up to the figure beside them and one day may show a minute more than
the next. Never round a day and add it up afterwards. `full_target_min` is the
exception, rounded for its day alone, because a day card shows one day. Rounding
halves up (not away from zero) is deliberate: whole minutes then never change
how the rest rounds, and a day without a target never shows one. The balance
check of a flextime day compares the rounded remainder with the floor, so a day
that visibly fits is not refused over a fraction of a minute.

`scheduled_day_minutes` is where that rule lives, and both report loops call
it. Its `excused` argument is the caller's own reason for a day to ask nothing
— a public holiday, an absence that removes the target, or, for the flextime
ledger, a week not yet approved. Those differ between callers; everything that
does not differ is in the one function, so the loops cannot drift apart.

The pattern is a **dated history**, not one stored value. Zerf recomputes every
flextime and leave figure on each query, so a single pattern would be applied to
the whole past as well and the day somebody's working days change, every week
they ever worked would be silently re-judged. Each row says "from this date on,
these are the working days"; a change adds a row and never edits one, and every
day asks the timeline for the pattern in force on *that day* — not once per
window, or a window spanning a change would judge part of it under a schedule
that was not in force. A pattern beginning mid-week therefore splits that week
honestly, and such a week can come to more or less than `weekly_hours`, which is
the truthful answer when the number of working days changed partway through it.

**Every contract with a work target must have a pattern**, or it falls back to
the old count silently and for that person alone. Five paths write one:
migration 048's backfill (the roster that existed when it ran),
`services::users::create`, `services::auth::setup` (the bootstrap admin, created
before any other user and outside the regular path), `services::users::restore`
and `handlers::users::update` — the last two through `ensure_for_user_tx` plus
`extend_earliest_to_tx`, which pulls the oldest pattern back when a contract
start moves earlier so no employed day is left uncovered. `update` goes through
`services::work_schedules::record_working_time_tx`, which also turns a changed
`workdays_per_week` alone into a pattern change: the count and the pattern are
two statements of the same fact, and without it somebody moved from five days a
week to three kept a Monday-to-Friday pattern for good. A pattern that already
works that many days is left untouched so an admin's hand-picked weekdays
survive an unrelated save.

**Weekly hours are dated too.** `user_weekly_hours` (migration 055) works like the
weekday history: `time_calc::WeeklyHoursHistory::on(date)` is asked per day by
the range report, the flextime ledger and `flextime_cost_minutes`, so a raise
from 20 to 30 hours never gives the weeks already worked a 30-hour target.
`users.weekly_hours` stays the value in force today (the latest row) for
everything that needs only the current contract. There is no backfill: the
first change writes the old value as a starting row at the contract start
(`WorkScheduleDb::record_hours_tx`). A NULL `weekly_hours` (migration 056) is a
period **without a work target**, which is not the same as zero hours: a
zero-hour contract still has a flextime account, a period without a target has
none. A contract that only gains a target in this save (an assistant promoted,
time tracking switched on) gets a NULL starting row, and one that loses its
target gets a NULL row from that day (`record_target_ended_tx`), so a target
that comes back never reaches into the gap. `WeeklyHoursHistory::on` reads such
a day as zero hours and `has_target_on` as false; the flextime ledger and the
balance pipelines (`build_range_for_balance`) leave those days out entirely,
worked minutes included, because hours booked as an assistant were paid as they
were and are not flextime. The plain range report still shows them as worked.
Contracts without a work target have no target for all time
(`services::work_schedules::weekly_hours_for` → `WeeklyHoursHistory::no_target`).
A report names the hours its period was worked under, never today's:
`MonthReport::weekly_hours` is `WeeklyHoursHistory::spans` over the period, one
span per change, `None` for a stretch without a target. The Reports page used to
label a month worked at 20 hours with a raise to 30 that came later.

The Reports page's **Logged** tile reads `MonthReport::logged_min`: every
non-rejected booking on a crediting category, drafts included, after the day's
automatic break — the figure the time page shows under the same label. It is
compared with `target_min`, the target of the same days up to today. It used to
leave drafts out and be compared with the whole month's target, so a booked but
unsubmitted week read as no work and the running month always looked behind.

**Hours and weekdays change from one date** (`changes_from`, formerly
`weekly_hours_from`, still accepted as an alias): not before the contract start,
not in the future, default today. Dating them apart is what let them disagree —
hours dated back with the days changing on the day of saving gave the weeks in
between the new hours spread over the old days. `record_working_time_tx`
records only what differs from the value in force today (the pattern on
`today.max(start_date)`, the hours the previous contract was judged by), so a
save that resends unchanged days never re-dates an earlier change. A change
replaces every row of the same kind dated after it
(`record_weekdays_change_tx`, `record_hours_tx`): from that date on, what was
saved applies, which is what the form shows afterwards. The same date again
replaces that row, and a row repeating its predecessor is removed.

Assistants and irregular contracts get no pattern, and their fallback has to
keep reading exactly as the app reads today. `WorkSchedule::weekly_leave_cap` is
what makes that true rather than merely intended: a recorded pattern needs no
cap, but a bare day *count* is a quota, so it stays a quota — without it a
three-day contract with no pattern was charged five days for one week away. An
irregular contract (`workdays_per_week` of zero) has no weekday pool at all: it
carries no target, yet every *weekday* of an absence is charged to it (never a
Saturday or Sunday, the assistants' seven-day sentinel included), so `covers`
answers true for Monday to Friday while `days_per_week` answers zero. The
two questions genuinely have different answers there, and reading the empty pool
literally made all of that person's leave free.

That quota carries the old calendar's caller rule with it, so the rule has not
gone away for everybody. A quota is counted per week *within one call*, so
splitting a span into two calls — "taken up to today" plus "upcoming from
tomorrow", or the halves either side of a carryover expiry — gives the week
straddling the split a fresh quota in each and bills it twice. Ask for the whole
span at once and cut the returned days into buckets afterwards. A contract whose
weekdays are recorded has no quota and is immune to it.

`WorkScheduleDb::delete_change` withdraws a later change and can never remove
the oldest row, as a property of the statement rather than a check a caller has
to remember: a contract left with no pattern at all would silently fall back for
that person alone. A wrong starting pattern is corrected by writing the same
date again, which replaces it and keeps the contract covered throughout.

A weekday outside Monday to Friday refuses the **whole** pattern rather than
being dropped from it (`WorkSchedule::fixed`, `WorkScheduleDb` normalisation):
reading `[1, 6]` as "Mondays only" would quietly hand somebody a one-day
contract and charge them four days of leave a week they never owed.

Auto-break tiers are compared in **whole minutes** (`exclusive_threshold_minutes`)
everywhere they are compared at all: the settings endpoint refuses a second
threshold that does not exceed the first at that resolution, and both
`services::reports::build_break_rules` and the frontend's `buildBreakRules`
keep a second tier only when it is *strictly higher* at that resolution —
equal or lower, it is dropped rather than applied. Comparing hours instead let
6.0 and 6.008 through as two tiers, and the two renderers then disagreed about
which deduction applied. Neither builder leans on the endpoint's validation:
they are handed whatever is stored and must agree on it, which is also why
both return no rules at all when tier 1 is missing — a lone tier 2 is not a
fallback for it. Every "total hours" figure takes the
report's own break-adjusted `actual_min` rather than re-summing the raw entry
minutes printed beside it — the server-side CSV, the timesheet PDF
(`range_total_minutes`) and the browser's own CSV export (`buildTimesheetCsv`)
alike. The entry rows deliberately stay raw; only the total is net, and
re-summing the rows to get it silently drops the deduction.

**Work in a row is a separate, optional rule from the break deduction.** The
deduction only tests the day's total, so 07:45-14:00 followed by a 30-minute
pause owes nothing although the first stretch runs past six hours.
`auto_break_forbid_long_stretch` (admin settings; cleared whenever the break
deduction is switched off, as is `auto_break_min_rest_minutes`) refuses such an
entry when it is created
(`TimeEntryDb::create_within_work_stretch`) and when its date, times or category
are changed (`update_within_work_stretch`) — a creation-only check could be
undone by stretching the entry afterwards. Both run in the same transaction and
per-user advisory lock as the overlap check, through
`time_calc::work_stretch_minutes_with`. Several decisions are deliberate. The
limit is the first break tier's whole-minute threshold (read through
`load_auto_break_config`, so it cannot disagree with the deduction about what six
hours is), and a stretch exactly that long is allowed. A pause ends a stretch
only from the configured minimum break length — the deduction credits any gap,
but here a one-minute gap would void the rule. That length is
`auto_break_min_rest_minutes`, 1-480 minutes, default
`DEFAULT_MIN_REST_BREAK_MINUTES` (15, the shortest part ArbZG §4 lets a break
be split into). `load_min_rest_break_minutes` reads it and falls back to that
default for a value that is unset or unusable, rather than switching the rule
off. Both numbers travel together as `time_calc::WorkStretchLimit`, built in
`services::time_entries::work_stretch_limit` and nowhere else. A stretch is
measured from its first start to its last end, shorter pauses included, a
started minute counting as a whole one. Only the stretch the entry joins is measured, so a longer
stretch elsewhere on the day blocks nothing unrelated and entries are never
re-judged unless they change. Only work counts, as in the deduction:
non-crediting categories and rejected entries are not part of a stretch. An
update that leaves date, times and category alone (a comment) is not checked at
all.

What existed before the guard is exempt from the *edit* check, never from being
a neighbour: `time_entries.work_stretch_exempt` (migration 051) is TRUE for every
row that existed when the column was added and FALSE for every row created since,
and an exempt entry stays exempt however it is edited. It is a column on the row
rather than a cut-off date in `app_settings` because a row's flag cannot go
missing or fail to parse, and the migration backfills it only when it creates the
column — re-running that UPDATE would exempt entries booked later and reopen the
loophole. Entries created after the update but before an admin switches the
option on are therefore not exempt. Admin corrections go through the same
update path and are checked like any other edit. The refusal's wording is a
contract with the frontend: `ERROR_PATTERNS` in `i18n.js` parses its minutes back
out to show them as hours.

The break belongs to a **day**, never to a set of entries, which is why the
approval queue is priced as a difference. A day can hold approved hours and a
fresh submission at once — nothing stops booking more time into a week that was
already signed off — so `buildPendingWeeks` states what approving the week
*adds*: for each day it touches, the credited minutes of the whole day minus
what that day credits already. It is handed the approved entries of those days
for exactly this (`getApprovalDashboard` fetches them over the span of the
submissions, and falling back to none costs the totals their precision rather
than the approver their queue). Deducting the break over the submitted entries
alone read four hours added to an approved five as a full four, when the day
crosses the six-hour tier and only three and a half are credited. The week total
is floored at zero: a couple of minutes that tip a day over a tier genuinely
credit less than nothing, but a negative figure on an approval card reads as an
error rather than as the edge case it is.
`reports::weeks_in_month_to_judge` decides *which* weeks a completeness check
sees: every week that overlaps the period and has already started, the one being
worked included. A week belongs to a month as soon as any of its days do.
Days on which the contract asked for no hours (`WeeklyHoursHistory::on` is zero:
somebody was an assistant then, time tracking was off, or the contract had zero
weekly hours) ask for no week either, just as `has_submission_obligation` says
of such a contract while it lasts. `reports::excuse_days_without_target` puts
them next to the holidays and absences in every week check, the approval of a
week and the submission reminder included. Without it, everybody promoted from
assistant had each empty week of the earlier time counted as missing, for good.
Bookings on those days still have to be handed in and decided.
Whether a week is already *due* is `reports::due_through`: **from its Friday**,
when the working week is effectively over and can be handed in — the rule the
month-end reminder (`unsubmitted_weeks_in_month`) always applied to the week
straddling a month's end. Every "is somebody behind?" verdict asks it: the
Team submissions card, the employee's own Submissions tile (the month report's
`weeks_all_submitted` pair), the team report's column and the "x of y weeks"
count (`weeks_submission_counts`). They used to disagree — the card left the
running week out while the others counted it from Monday — so one person read
"up to date" on one screen and "weeks missing" on the next, and nearly everybody
was behind on any day before Friday. A finished month is judged in full, except
that its straddling week waits for its Friday. The export gates
(`all_weeks_ready_for_timesheet_export`) do not use it: they only run on months
whose documents must be final.
People without a submission duty (`roles::has_submission_obligation`) owe no
weeks, but their verdict is no blanket yes either: the month report's pair and
the team report's column (`reports::bookings_handed_in`) ask whether anything
they booked on a due day is still a draft or an uncorrected rejection — the
question the Team submissions card asks them. Answering yes regardless left an
assistant green in the reports while the card showed the draft that held up the
payroll report. The team report and its category table list only people whose
contract had begun by the end of the period, like the card.
`reports::JudgedDays` decides which *days* of those weeks may be looked at.
Month-scoped checks (Submissions tile, month report, timesheet export gate,
month-end reminders) clamp to the month, so a draft booked in the new month
never makes the old one look unfinished and handing in the month's last day
settles it. That includes the month report's own `weeks_all_submitted` /
`weeks_all_approved` pair (`submission_status_for_month`) and the
still-awaiting-a-decision query behind it: both are bounded to the month, or the
dashboard contradicts the Submissions tile in the very same response. A freely chosen date range does *not* clamp — it is a window
somebody is looking through, not an accounting period, so its boundary weeks are
judged whole (`build_range_for_page` passes `None`, `build_month` clamps).
The clamp has one deliberate exception, in `week_is_accounted_for`: a day handed
in *after* the month's end settles the old month's days of the same week. The
week has been handed in, so a last day of the month without a booking is a day
nobody worked, as it would be mid-month. Without the exception such a month read
"weeks missing" for good, with nothing left to submit in it, and its timesheet
was never archived. It does not work forward: people hand in the last days of a
month before the week is over, so those say nothing about the new month's days.
A draft or rejection on the old month's own days still holds that month.
`reports::judged_period_end` bounds the entry-status questions the same way.
A month boundary is where the week rule and the calendar collide: a month ending
on a Monday puts its last day in a week that is not over until after the payroll
report is due. Nothing in the model needed changing — `Submit Week` hands in
whatever drafts exist, and the approver sees them as their own week block — but
the reminders above ask for those days, and `background::payroll_report`'s
`notify_admins_of_hold` tells the admins once per period
(`PAYROLL_REPORT_BLOCKED_NOTIFIED_KEY`) when a scheduled report is waiting and on
whom. The blocked path itself still neither errors nor retries differently.

**What the payroll report holds, and what holds it back.** The document prints
two things: the payroll-relevant absence days (sick-like or unpaid) of everyone
*except* assistants — `build_absence_rows` skips them, because an hourly worker
has no continued pay — and the working days and hours of the assistants, plus
everybody else when `payroll_report_include_employee_hours` is on. Only approved
entries and approved absences produce rows. `payroll_members` therefore admits an
assistant on recorded time alone; an absence of theirs cannot bring them in.

Three things hold the send back, and each is something the wait demonstrably
changes:

1. `UnapprovedEntries::AnyUnsettled` for anyone whose hours are printed — a
   draft, a submitted row, an unresolved rejection. Each is a booking that
   *exists*, so the work happened, and the document counts only approved
   minutes. Deliberately about entries, never weeks.
2. `PendingAbsences::PayrollRelevant` — an undecided request in a printed
   category, and never an assistant's. (The timesheet archive takes
   `PendingAbsences::Any` and `UnapprovedEntries::AnyUnsettled` for everyone:
   its document is one person's whole month.)
3. Content stored before a start date, which every renderer hides.

**Working time changed after its month was reported.** A late booking or a
change to an already-declared day belongs in a later report under its affected
date. `PayrollLateEntryRow` is therefore a signed correction: positive minutes
add time and negative minutes reduce it. The live path recomputes the whole
approved person-day, including one automatic-break deduction across all shifts,
then subtracts everything payroll has already received for that day.

Two records serve different purposes. `time_entries.payroll_reported_period`
records **that an entry row existed when a report was produced**. It deliberately
does not mean "these hours were paid", because the settings deciding whose hours
are printed can change. `payroll_reported_days` (migration 047) is the append-only
value ledger: one signed net-minute row per `(period, user, day)`. Summing a
person-day gives the exact total already declared. An unchanged delete/rebook
therefore produces zero, adding a shift carries only the net increase, and a
cross-month move produces a negative old-day correction plus a positive new-day
correction.

Migration 047 has no backfill. Exact historic day totals cannot be reconstructed
from row markers, and inventing zero would dump the full history into the next
report. `payroll_reported_periods` records every month settled with the ledger
available, so a missing day in one of those months is a known zero baseline. A
missing day from an older month stays on the marker-based behavior permanently,
even after that fallback prints a correction; recording only the new delta
would mistake it for the unknown full baseline on the next report. Migration
044 already marked every entry that existed when catch-up reporting was
introduced, so enabling the feature still cannot dump pre-existing history.

On a scheduled send, `PayrollReportData::declared_work_days` carries the exact
regular day totals and signed corrections from the assembled document to the
sender. `ReportDb::record_payroll_report_delivery` writes those ledger rows,
stores the exact rendered rows for delivered-card readback, marks the printed
absences and time entries, and removes the queue row in one transaction.
Own-period entries are marked only from the exact `(id,
updated_at)` snapshot captured before report assembly; an entry created or
materially edited while the document is built stays unmarked for a later
correction. Older approved rows are marked only on the exact `(user, day)` pairs
the document printed. The settle-without-sending branches pass empty
declarations and carried-day lists. If any write fails, the transaction rolls
back and the period remains queued. Manual sends never record declarations or
markers because the scheduled copy is still to come.

`payroll_reported_content` stores the ordered dashboard projection of each
post-migration delivery. A delivered card reads that snapshot instead of
reapplying current inclusion settings, exclusions, names, category labels, or
absence state to an old document. The stored user id is used only for the
viewer's current visibility check. Periods sent before migration 047 have no
snapshot and retain the marker-based readback.

A material edit to a ledger-backed entry clears its row marker, even inside the
same month, so the whole day can be compared with its declared total. A legacy
row with no ledger retains the established behavior: an edit inside the same
month keeps its marker and a cross-month move clears it.

A legacy day still gets the whole-day break computation, though, not just the
established marker behavior for *whether* it stays marked. The marked rows
were never deleted, only marked, so their current minutes are live, queryable
data — `late_entry_deltas` recomputes them the same way it recomputes the
whole day, and the correction is the difference. Pricing a newly added shift
in isolation, as the very first version of this feature did, silently
under-deducts the break whenever the *combined* day crosses a threshold the
new shift alone does not — exactly the bug the ledger exists to fix, still
live for every already-reported day the ledger cannot backfill.

`services::payroll_report::carry_over_boundary` decides how far back that
reaches, and returns the whole `CarriedDays` scope rather than a single date.
Three bounds, each guarding a different way of getting it wrong:

* `before` — the reported month's own start. Everything from there on belongs
  to its regular sections.
* `owed_periods` — every month whose own report is still to come, skipped
  individually rather than collapsed into "everything from the oldest one
  onwards". The queue can have gaps: one month stuck behind a late approval
  while later months were delivered must not freeze carry-over for those later
  months too, possibly for as long as the stuck month lasts. It is the queue
  **plus** `periods_to_backfill`, because a month is owed before it is queued —
  the queue is filled at the start of a run, so for the first days of every
  month, before the send day, the month just finished is due and absent from
  it. Reading the queue alone let the running month's card offer that whole
  month as catch-up days while its own report was still to come.
* `since` — excludes nothing (`NO_CARRY_OVER_FLOOR`); tests narrow it to keep
  a scenario small. History from before payroll reporting is kept out by a
  marker, never by a date. Migrations 044 and 046 marked everything that
  existed when carry-over arrived. A newer installation gets the baseline
  `'0000-00'` instead: when the first run records `payroll_report_first_period`,
  `ReportDb::initialize_payroll_history` marks every entry and absence already
  approved for a date before that month in the same transaction (migration 053
  does the same, once, for installations that set the key earlier). A date
  limit kept out what genuinely arrives late as well: a sick note or an
  assistant's hours for a month before the first report, entered or approved
  after reporting began. Those rows are unmarked, so the next report carries
  them, the very first one included. A date limit also cut an absence starting
  before it in two: the report printed and marked the in-month part, and the
  earlier days were never reported. The baseline is not a declaration: the
  catch-up queries skip it, the regular path may overwrite it with a real
  period, it raises no cancellation notice, and it never counts as an earlier
  report for the quota review. Otherwise it behaves exactly like a pre-ledger
  report marker, because its value is just as unknown. Reopening a week sets
  every entry in it back to draft, and approving it again keeps the baseline.
  Clearing it there re-reported the whole week's hours when one shift was
  fixed. A shift added to such a day is unmarked and carried as the difference
  over the whole day (the legacy path of `late_entry_deltas`). An edit inside
  the month stays silent, and a move to another month clears the marker, as for
  any legacy marker.

The scope travels in `ReportWindow::carried`. The live path reads candidate
person-days through `ReportDb::carried_day_entries_before`, calculates their
current net totals, and subtracts `declared_minutes_for_days`. A
`PayrollCarryScope` carries the same date bounds plus the exact printed
person-days, so marking cannot widen beyond the document. A day with an
unsettled entry — draft, submitted, or an unresolved rejection — is deferred
rather than treated as a deletion while a reopened correction is still in
progress; unsettled rows in a month still owed belong to that month's own
report and do not block older corrections. The deferral is scoped per
`(user, day)`, not per person: a reopen touches the days it actually reopened,
so an unrelated day's correction must not wait on a different day's edit, and a
single abandoned draft nobody ever resubmits cannot suppress every correction
someone is owed. `CarriedDays::reported_as`
picks the direction: `None` asks what a report produced now would correct;
`Some(period)` asks what that period actually declared. Post-migration reports
read both their regular hours and correction rows through
`declared_days_for_period`; reports with no ledger rows fall back to
`time_entries_reported_in_range` and the older marker queries. The dashboard card
uses the historical form for a delivered month, so later edits cannot rewrite
"what this month's report contained" or show the same time in two months.
Absences carry the same protection through a
second marker, `absences.payroll_reported_period` (migration 046), and they
need it *more* than entries do: `AbsenceCategory::is_payroll_relevant` is
`auto_approve_past OR unpaid`, so a sick-like absence entered for past dates is
approved on the spot. It never sits in `requested`, never trips
`PendingAbsences::PayrollRelevant`, and therefore cannot hold its own month's
report back — it just turns up after that month was filed. Without carry-over
those days reach no document at all and continued pay is never claimed.
`build_late_absence_rows` prints them under their real dates, and the mark
records the *first* period that showed any part of an absence, which is what
lets one column serve an absence spanning a month boundary: the marker gates
only the catch-up path, so each month's report still prints its own clamped
part normally. A delivered month's card shows no catch-up absences at all,
since a "first period" marker cannot answer "what did period P carry".

An absence is a *range*, which is where it stops resembling the entries path.
`reportable_segments` cuts the months still owed out of that range instead of
dropping the absence whole: a sick note running from a reported month into one
whose report is stuck must have its earlier days declared now, because the owed
month's report marks the absence the moment it prints its own half and the
catch-up path never looks at it again. It returns several stretches where it
has to, and the rows go through `merge_continuous_illness_rows` like the main
table's, so a catch-up row cannot carry a certificate verdict earned on a
longer period than it shows. The absences a document declared travel back to
the sender on the document itself (`PayrollReportData::late_absence_snapshots`).
The sender locks and checks the database versions against the document before
settling delivery. Scheduled sends hold the absence writers' per-user locks
from assembly through SMTP and accounting. If a row changes outside those
locks, the accounting transaction rolls back and the period stays queued.
If SMTP already accepted the first copy, a retry can send another copy for the
same period; a rebuilt empty report is settled without another email.
Member selection applies the same owed-month filter as the row builder, so an absence
that belongs entirely to a month still queued does not pull somebody into a
later month's report.

When an absence a sent report contained is cancelled or revoked, migration
052's `payroll_cancellation_pending` keeps a review notice until a scheduled
report actually includes it. The PDF and dashboard show its original dates and
ask payroll to check earlier declarations without assuming a historical day
count. A marker alone does not prove the report contained it: migration 046
marked every absence that existed when it ran, planned ones, other categories
and assistants' absences included. So `CANCELLATION_NEEDS_PAYROLL_REVIEW`
(`repository/absences.rs`) also requires what printing requires: a
payroll-relevant category, an owner who is not an assistant, and a month of the
absence whose report has gone out. Both the approved cancellation and an
admin's revoke set it. Migration 052 flagged cancellations approved after
migration 046 installed the marker; migration 054 cleared those that fail the
rule. Reapplying either never reopens a notice already sent. Manual sends do
not settle notices. Archived employees with pending notices remain report
members, while assistants and excluded people follow the ordinary report rules.

For a count-based schedule, a marked absence in an earlier report can already
have consumed some of the week's quota. The old marker does not preserve the
days declared, so `finish_absence_rows` sends affected people's report rows for
manual review rather than guessing a number. Recorded weekday patterns have no
weekly quota and continue to use automatic day counts. All rows in this report
for an affected person are reviewed together so a multi-week range cannot shift
quota onto a second row.

`payroll_members` also takes people who left: somebody archived before their
last month's report ran is no longer active, so `timesheet_members_for_period`
misses them, yet that month still holds their hours and absences. Anyone with
an entry or a payroll-relevant absence in the month is a member. Leaving them
out lost their last hours for good, because the send marks every entry of the
month as accounted for. Nobody can settle an archived person's entries any
more, so an unsettled one holds the report back only when the report prints
their hours (`month_export_readiness`), and the hold notice names them.

`payroll_members` takes corrections too, because somebody whose only activity is
an older changed day has no row in the month now being reported and may since
have been deactivated. The live member set uses only nonzero calculated deltas,
so an unchanged rebook cannot create a permanent phantom member. A delivered
report gets its historic users from that period's declaration ledger, with the
old entry-marker lookup only as the migration-047 fallback. A carried *absence* widens the member set only for non-assistants,
mirroring the rule that an assistant's absence never appears in the report.

`require_week_submission` is `false` for payroll and `true` for the archive. An
unhanded-in week proves nothing here: an assistant with no target schedule may
simply not have worked it, and a salaried employee's hours are not in the
document at all. `reports::JudgedDays` clamps a week-level check to the days of
one month, which is what lets the straddling week be settled by its in-month
days alone.

`reports::weeks_submission_counts` counts the same weeks for the personal
report's Submissions tile ("x of y weeks", month *and* custom range) — it hangs
off `build_month` and `build_range_for_page` only, never the plain
`build_range` the CSV and PDF paths use, so a team PDF does not pay for a week
scan per person. It counts only weeks whose judged days asked for something
(`week_asks_for_submission`): a working day that no holiday or absence excuses,
or a booking of any status. A week that asked nothing is neither missing nor
handed in. Counting it as handed in made a month beginning on a Saturday read
"1 of 6 weeks" for somebody who had handed in nothing, because the week before
it reaches in with two weekend days. Bookings keep a week in the count so the
tile cannot read "all handed in" while `check_weeks_all_submitted` still sees a
draft on a day off. `current_week_status` asks the same question about the
running week: with no booking and nothing due in it there is no status, so
somebody who is away all week is not told their week is a draft.

**System Log and admin alerts** (`log_capture.rs`): every `warn!` and `error!`
lands in `app_logs`, the admins' System Log, and every captured *error* is
raised to the opted-in admins in the app and by email (`raises_admin_alert`).
The level is therefore a promise. `error!` means something the app should have
done did not happen: an upload, a payroll send, a reminder run, a cleanup, a
holiday fetch, a queued mail. `warn!` means the app still did its job: a lockout
working, a fallback taking over, a conflict shown to the user, a retry that may
still succeed. Never log anything that impairs the app's function as a warning;
nobody would hear about it. A call site that raises its own, more specific alert
through `enqueue_error` still logs at error level and adds the field
`admin_notified = true`, so the capture does not raise a second, generic alert.
Targets on the loop-guard list (`zerf::notifications*`, `zerf::email*`,
`zerf::error_notify`, the writer's own) are logged but never alerted, because
their failure would feed back into the alert path. A database error is already
logged as an error where `From<sqlx::Error>` converts it, so a context line on
top of it may raise a second alert; that is accepted, because the context line
names what stopped working. A refused Nextcloud MKCOL is logged at info only:
the PUT that follows decides, and its failure is the error.

**Email delivery** (`email.rs`, `background/email_queue.rs`): almost every
outbound email (password resets, absence decisions, reminders, error alerts)
goes through `services::notifications::deliver` → `email::queue_email`, which
persists the already-rendered subject/body to `email_queue` rather than
sending it inline. The background worker above drains that table every 2
minutes and deletes a row only once SMTP confirmed delivery. That delete is
itself retried a few times (idempotent — deleting an already-gone row is a
no-op) before giving up, so a momentary DB hiccup right after a confirmed send
can't leave the row looking untouched and cause the same email to go out again
next cycle; the payroll report's own period delete gets the identical
treatment for the same reason. A message that fails is neither reported nor
dropped at once: it is retried on a widening schedule
(`RETRY_DELAYS_SECONDS`: 5 min, 15 min, 1 h, 4 h and 12 h after the previous
failed attempt, which makes `MAX_ATTEMPTS` = 6 attempts, the first plus five
retries, over 17 h 20 min), because the
mail server is usually unreachable for a short while only and the next try
succeeds. `EmailQueueDb::list_due` offers a row only once its wait since
`last_attempt_at` has passed (a row that failed more often than the schedule
is long keeps the longest wait), new messages first, then previously-failed
ones least-recently-retried first — so one undeliverable message can't
monopolize the circuit breaker's retry slot and starve everything queued
behind it. When the last attempt fails too, `EmailQueueDb::record_failure`
sets `email_queue.given_up_at` in the very statement that counts the attempt
(migration 057), so the failure and the decision to stop cannot be recorded
apart. The worker never offers a given-up row again, and the daily cleanup
deletes it after `GIVEN_UP_RETENTION_DAYS` (30) because its text can hold a
temporary password or a reset link. Rows queued before migration 057 have
`given_up_at` NULL, so they keep their remaining attempts (at least one, since
a row that already failed more often than the schedule allows gets one more)
and, if those fail, the same final report: the change cannot drop a mail
silently. Enqueueing
itself is gated on `SettingsDb::load_smtp_config()` returning `Some`
(SMTP enabled and fully configured); if SMTP is disabled after messages are
already queued, they are left in place untouched rather than dropped or
warned about. A shared `email::CircuitBreaker` (5 consecutive failures opens
it; a 5-minute cooldown then grants one half-open trial) guards every real
SMTP attempt so a longer outage stops being retried on every poll; the
breaker is shared with the payroll report's own `send_with_attachment` call so
both paths back off together. A failed delivery is never silent, but only its
end is an alert. Every failed attempt that another one will follow is logged as
a warning under the `zerf::email_queue` target ("a retry that may still
succeed"): it stays in the System Log, where a flaky mail server shows up as a
pattern, and reaches no admin, so an outage the schedule rides out alerts
nobody. The warnings are bounded by `MAX_ATTEMPTS` per mail, so a mail the
server keeps refusing cannot push every other entry out of `app_logs`, which
keeps 1000 rows. The attempt after which a mail is given up is logged as an
error and raised to the opted-in admins through `enqueue_error` (dedupe key
`email_delivery_failed_<queue id>`), once per mail; the alert says that Zerf
will not send that mail again. The target stays on the
log-capture loop guard's exclusion list (`zerf::email*`) on purpose, so the
automatic error → alert path never fires for it and the alert is raised
explicitly instead — except for a failed *admin alert*. Those mails carry
`email_queue.kind = system_error` (stored by `services::notifications::deliver`),
and their failure is logged but never reported: reporting it would queue another
alert mail, which fails the same way, endlessly, while the mail server is down.
The mail body is never logged or quoted (it can hold a temporary password or a
reset link). What Zerf cannot see is a bounce that arrives after the SMTP server
accepted the message — that lands in the sender mailbox. The one exception that
bypasses the queue entirely is the monthly payroll report PDF, which already has
its own period-keyed retry queue (`payroll_report_queue`) with "stays queued
until confirmed sent" semantics; it still routes its actual SMTP transaction
through the same breaker-guarded sender. The admin's SMTP "test connection"
probe also bypasses both the queue and the breaker deliberately — it never
sends a real message and must not be blocked by unrelated breaker state.

**Reply-To on mail that follows a person's action**: mail that is the direct
result of what one person did — an approver's or admin's decision on a week, an
absence, an absence cancellation or a reopen request; an employee's request to
their approvers; an admin setting up an account or resetting a password — names
that person as `Reply-To`, so an answer reaches them instead of the system
sender's mailbox. Producers opt in with `Outgoing::reply_to_user(actor_id)`;
`send_notification_email` resolves the actor's address when it queues the mail
and stores it in `email_queue.reply_to_address` / `reply_to_name` (empty = no
header). Mail the system starts on its own (reminders, payroll hold notice,
error alerts, the self-service password reset) carries none. An address that
`email::is_valid_address` rejects counts as "no Reply-To" at queue time; one
that is stored anyway is dropped at send time with a warning instead of failing
the send, because a failing row is retried forever.

**Every mail without a Reply-To ends with the "do not reply" notice**
(`i18n::email_with_no_reply_notice`, key `email_no_reply_notice`, rendered in
the mail's own language). `send_notification_email` appends it after the footer
whenever the *resolved* Reply-To is `None` — so also for mail with
`append_email_footer(false)`, and for a decision mail whose deciding person is
gone, or whose address cannot be used. The payroll report bypasses the queue, so
`background/payroll_report.rs` appends it in `email_for_sending`, after the
manual/provisional notes (not inside `email_text`, whose tests require the
manual body to extend the scheduled one).
The admin's SMTP test sends no message and needs none.

### Configuration (environment variables)

| Variable | Required | Default | Purpose |
|----------|----------|---------|---------|
| `ZERF_DATABASE_URL` | yes | - | PostgreSQL connection string |
| `ZERF_BIND` | no | `0.0.0.0:3333` | HTTP listen address |
| `ZERF_STATIC_DIR` | no | `static` | Frontend asset directory |
| `ZERF_PUBLIC_URL` | no | - | Public HTTPS URL (password reset links, CORS) |
| `ZERF_ALLOWED_ORIGINS` | no | derived | Comma-separated CORS origins |
| `ZERF_DEV` | no | false | Dev mode: disables secure cookies and CSRF |
| `ZERF_SECURE_COOKIES` | no | !DEV | Require HTTPS for cookies |
| `ZERF_ENFORCE_CSRF` | no | !DEV | Enforce CSRF double-submit tokens |
| `ZERF_ENFORCE_ORIGIN` | no | true if origins set | Enforce Origin/Referer checking |
| `ZERF_TRUST_PROXY` | no | true | Take the client address for the login lockout from `X-Real-IP` (set by Caddy). The local compose file sets it to false, because there a client could forge the header |

### Database schema (key tables)

| Table | Purpose |
|-------|---------|
| `users` | Users, approver hierarchy, weekly hours, start date |
| `sessions` | Hashed session tokens, CSRF tokens, activity timestamps |
| `login_attempts` | Failed login tracking for rate-limit lockout |
| `categories` | Work categories |
| `time_entries` | Daily entries (date, start/end, category, status, `payroll_reported_period`, `work_stretch_exempt`) |
| `payroll_reported_days` | Signed net working minutes declared per person and day by each payroll report |
| `payroll_reported_periods` | Months settled after exact per-day payroll accounting became available |
| `payroll_reported_content` | Ordered rendered rows of each delivered payroll report for exact dashboard readback |
| `flextime_adjustments` | Dated, signed changes to a flextime balance that no worked time explains (carry-in balance, admin corrections) |
| `absences` | Absence requests with status workflow |
| `holidays` | Public holidays (auto-fetched or manual) |
| `reopen_requests` | Requests to reopen a submitted week |
| `payroll_report_queue` | Months whose payroll report PDF still has to be emailed |
| `error_notification_queue` | Technical-error events awaiting fan-out to opted-in admins |
| `email_queue` | Outbound emails awaiting SMTP delivery (kind, attempts, last error, `given_up_at` once the retry schedule is exhausted) |
| `notifications` | Per-user in-app notifications |
| `app_settings` | Key-value app settings |
| `audit_log` | Before/after JSON snapshots of all mutations |
| `password_reset_tokens` | One-time hashed tokens (1h expiry) |
| `user_leave_accounts` | Per-user base entitlement for each leave-account absence category |
| `user_leave_account_year_overrides` | Per-user leave-account entitlement overrides by year |
| `user_work_weekdays` | Dated history of which weekdays a contract places work on |
| `user_notification_preferences` | Per-user in-app/email choice per notification type (migration 058); no row means both on. `services::notification_preferences` maps kinds to types and `notifications::deliver` applies it |
| `user_weekly_hours` | Dated history of weekly contract hours (migration 055); no rows means `users.weekly_hours` for all time |

Notable constraints: non-admin users must have an approver; users cannot approve themselves; vacation range <= 1 year; time entry end_time >= start_time; at most one `opening_balance` row and at most one reversal per row in `flextime_adjustments`.

**Flextime balances.** A balance is `sum(worked - target) through the flextime
cutoff + sum(flextime_adjustments effective on or before the date asked for)`.
The carry-in balance used to live in `users.overtime_start_balance_min`, where
editing it silently rewrote the employee's whole reported history; migration 043
moved every value into `flextime_adjustments` and then dropped the column, so
there is no second, writable copy of the same fact left anywhere. That makes the
migration one-way: an older binary still selects the column and cannot start
against a migrated database. Adjustments are **not** capped at the
flextime cutoff — an admin booking is authoritative immediately — and one dated
before a user's start date is pulled forward to that date, so moving a start
date relocates it instead of dropping it. The table is **append-only**: rows are
never updated or deleted, and a wrong entry is cancelled by a row carrying the
opposite minutes on the same date (`reverses_id`). Deleting would reintroduce
the original defect, so there is no delete endpoint. Effective dates may lie in
the future; every balance query asks "effective on or before date X", so a
future booking simply has not applied yet. `reports::flextime_effective_through`
is the single answer to what "on or before" means — `today.max(start_date)`, so
the carry-in booked on a contract start that is still ahead shows up the moment
a view reaches that date. Every balance view (the ledger, the monthly overtime
rows, the team report's balance and monthly-movement columns) bounds its
adjustment queries with it; when one of them used plain `today` instead, that
employee's balance read zero beside a ledger that already carried the booking.
The account dialog (`services::flextime_adjustments::account`) has no adjustment
query of its own — it reads the ledger for a single day — so it bounds *that
day* with the same function. Reading it at `today.max(cutoff)` instead reported
zero for a new hire whose contract starts next month, because their cutoff (and
so the day read) still lies before their own start date.

A week is judged only once it is over: `approved_weeks` never looks at the week
containing today, because "every required day is approved" would be a verdict on
a week that can still gain entries. The first week judged is the one that holds
the start date, whichever weekday that is. Days before the start date are hidden
everywhere, so a row left on one of them decides nothing: neither the week's
approval nor whether a week or month is handed in.

An absence request still waiting for a decision (`requested`, or
`cancellation_pending`) on one of a week's target days keeps that week out too,
like a submitted entry does (`days_awaiting_absence_decision`). The decision
changes the day's target, so the week's figure is not known before it.
Counting the week anyway charged a requested vacation day's full target against
zero hours, and the deficit vanished when the request was approved. A
flextime-cost category is the exception: its day keeps the target whatever is
decided. Holding its week back would also hide the hours that pay for the day
from `validate_flextime_balance`, which then refused to approve a day off
earned in the same week.

### Build

```
# Development
cargo build

# Production (strip + thin LTO)
cargo build --release
```

## Frontend

**Framework**: Svelte 5
**Build tool**: Vite 8
**Test runner**: Vitest 5 + jsdom
**Linter**: ESLint 10 + eslint-plugin-svelte (covers JS and `.svelte` files)
**Dev server port**: 5173 (proxies `/api` and `/healthz` to `http://127.0.0.1:3333`)
**Build output**: `frontend/dist/`

### NPM scripts

| Script | Command | Purpose |
|--------|---------|---------|
| `dev` | `vite` | Start dev server |
| `build` | `vite build` | Production build |
| `lint` | `eslint .` | Lint all JS and Svelte files |
| `format` | `prettier --check` | Check formatting |
| `format:write` | `prettier --write` | Auto-format |
| `test` | `vitest run` | Run tests |

### Linting

ESLint is configured via `frontend/eslint.config.js` and covers **both** `.js` and `.svelte` files using `eslint-plugin-svelte`.

**Run before committing:**
```bash
cd frontend
npm run lint
```

**Key rules in effect:**
- `no-unused-vars` / `no-unused-imports` — remove dead imports/variables
- `svelte/require-each-key` — every `{#each}` block must have a key expression `(item.id)`
- `no-dupe-keys` — no duplicate keys in object literals (catches i18n mistakes)
- `svelte/no-immutable-reactive-statements` — don't write `$:` blocks whose inputs never change

**Intentional suppressions (do not remove):**
- `svelte/prefer-svelte-reactivity` — disabled globally; using native `Map`/`Set`/`Date` is acceptable
- `svelte/no-reactive-functions` — disabled; Svelte 4-era rule that crashes on ESLint 10
- `<!-- eslint-disable-next-line svelte/no-at-html-tags -->` in `Icons.svelte` — SVG icon content is trusted static markup
- `// eslint-disable-next-line no-useless-assignment` on reactive tracker variables — ESLint cannot see cross-reactive-statement usage (e.g. `$: lastX = x;` paired with `$: if (x !== lastX) { ... }`)
- `// eslint-disable-next-line svelte/infinite-reactive-loop` — false positives when assignments occur inside `.then()` callbacks within `$:` blocks

### Svelte compiler warnings

`vite.config.js` turns every Svelte compiler warning into a failed build and a
failed test run, so none can pile up unnoticed. The one exception is a notice
whose code ends in `_deprecated`. Since Svelte 5.62 the compiler reports the
whole pre-runes syntax as deprecated (`$:`, `export let`, `on:`, `class:`,
slots, `<svelte:fragment>` and more), and every component here is written in
it. These notices announce a migration that is still to come, not a mistake,
so they are dropped.

Until the app moves to runes mode as a whole, write components in the existing
syntax. A component that uses `on:` directives and event attributes
(`onclick`) on its elements side by side does not compile.

### Key source files

| File | Purpose |
|------|---------|
| `src/api.js` | Fetch wrapper: CSRF header injection, 401/session-expiry handling, error mapping |
| `src/stores.js` | Svelte stores: current user, categories, routing path, notifications |
| `src/i18n.js` | Translation tables (en, de), localStorage preference |
| `src/App.svelte` | Root component, boot logic, session expiry gate |
| `src/Layout.svelte` | Main layout |
| `src/apiMappers.js` | Response-to-domain object mapping |
| `src/dialogs/` | Modal dialogs (AbsenceDialog, EntryDialog, CategoryDialog, etc.) |
| `src/routes/` | Page components (Time, Absences, Calendar, Reports, Admin*, Account) |
| `src/lib/app/settingsNav.js` | The settings menu: pages, groups and the permission each page needs. Menu and route guards both read it |
| `src/lib/app/routeTarget.js` | Which path a signed-in person gets to see (route guards) |
| `src/lib/app/tabReturn.js` | Refreshes the open page when the browser tab is shown again |
| `src/lib/ui/` | Shared form parts: `FormSection`, `FormField`, `CheckField`, `InfoTip`, `StoredPasswordField` |
| `src/styles/` | Global stylesheet modules, imported in order by `index.css` |

### Settings pages

The settings menu is defined once, in `lib/app/settingsNav.js`. `SettingsNav.svelte`
draws it (a link column beside the page above 1024px, one grouped dropdown below)
and `lib/app/routeTarget.js` takes the route guards from the same list, so a page
is never offered to somebody who is then turned away. Admins see five groups; a team lead
sees only "Team". A new settings page is added there and nowhere else.

Every settings page has the same anatomy, and a new one must follow it:

- `top-bar page-medium` with the `<h1>` and a one-line subtitle, then
  `content-area page-medium`.
- One `FormSection` (a card with a heading) per topic. Fields are `FormField`s
  inside `.zf-form-grid`; checkboxes are `CheckField`s; fields that only matter
  while a box is ticked sit in `.zf-form-sub` below it.
- A form with fields ends in one right-aligned `.zf-form-actions` row whose last
  button is the primary **Save**. A box that stands alone (a person's
  auto-approval, the team-lead permission) saves when it is ticked instead.
- Each page sends only its own fields. `PUT /settings` leaves everything it is
  not sent untouched, language and country included, which is what lets
  General, Rules and the box on the Users page share it. The upload endpoint
  checks a link or day only for the side that was sent. A page must never read
  and send back a field it does not show: that undoes another admin's change.
- **Save stays disabled until the stored settings are on the page** (`loaded`),
  and a failed load says so. An empty form that can be saved wipes what is
  stored. The global `settings` store gets a copy, never the form's own object.
- **A box that saves on its own sends only itself.** Auto-approval has two boxes
  per person; sending both wrote back an outdated value of the other.
- **A number that cannot be used is refused with a message**
  (`isWholeNumberBetween` in `lib/domain/numbers.js`), never replaced by a
  default. `parseInt(x) || 5` saved a number nobody had entered.
- **A "now" button works with the stored settings**, so Upload now and Send now
  are only enabled while the form equals what is stored. Fields locked by an
  unticked box are left out of the request (only an emptied one is sent), or a
  bad value nobody can edit would block the whole page.
- **A list that did not load is unknown, not empty.** The category dialogs send
  the people list, and `UserDialog` the category lists, only when they were
  loaded; the category dialogs also only when it changed. An empty list means
  "nobody" or "nothing" to the server. A team lead cannot load the category
  lists at all, so an assistant they created used to have no category.
- **Explanations are never printed on the page.** They go into the `info` prop
  of `FormSection` / `FormField` / `CheckField` (or a bare `InfoTip`), which
  shows them in a popup behind a small info button. Their texts are the `info_*`
  keys in `i18n.js`. Only facts and status stay visible (`.zf-form-note`), such
  as when the last backup ran. Dialogs follow the same rule.
- Texts are short and plain, and say what a setting does for the people using
  the app, not how it is stored.

### Coming back to the browser tab

`App.svelte` re-reads the signed-in person whenever the tab is shown again. The
open page must survive that, so it depends on a plain path, never on the user
object: `lib/app/routeTarget.js` works out the path a person gets to see. Pages
that show other people's changes register their reload with `onTabReturn`
(`lib/app/tabReturn.js`) and refresh in place, keeping what is on screen until
the answer arrives. Three things build the open page anew (`pageBuild`):

- A later day than the one the page was built on, because pages remember which
  day it is. That day is noted whenever a page is built, not only at the start:
  otherwise a page opened today in a tab from yesterday was replaced at the next
  return, together with an open dialog.
- A settings page nobody has clicked or typed on. Its form sends all its fields
  and its dialogs start from the listed rows, so an outdated one would undo what
  a colleague has changed. A page that was used stays, unsaved input included.
- Somebody else having signed in from another tab. Then everything is read again
  as at the start, categories and notifications included.

### Styling

- Global styles are split into ordered modules under `src/styles/` (tokens,
  base, buttons, badges, forms, layout, components, pages, feedback,
  notifications, responsive). `index.css` imports them in cascade order —
  `responsive.css` must stay last so its media queries win.
- **No inline `style=` attributes.** Shared/repeated patterns belong in the
  matching `src/styles/` module; page- or component-specific one-offs belong in
  that component's scoped `<style>` block. Truly dynamic values (colors from
  data, computed positions) use Svelte `style:property={value}` directives.
- Font sizes are declared in `rem`. The root size in `base.css` is the single
  knob for the type scale: 100% (16px) as default, raised to 106.25% (17px)
  on desktop viewports (>1024px). Never hardcode `px` font sizes.
- `base.css` provides small utilities for the most common one-liners
  (`.flex-1`, `.text-right`, `.text-tertiary`, `.fs-14`, `.mt-8`/`.mb-12` etc.)
  plus `.zf-row`/`.zf-col` stacks - reuse them before writing a new class.
- Page content is width-capped and centered via `--page-max-width` (default
  1200px), applied as horizontal padding on `.top-bar` and `.content-area`.
  Form-heavy pages narrow it with the `.page-narrow` (640px) or `.page-medium`
  (760px) class set on **both** elements so title and content stay aligned.

### i18n

Supported languages: `en` (en-US) and `de` (de-DE). Stored in localStorage key `zerf.ui-language`. Default: English. Locale used for `Intl` date/time formatting.

### API integration

- Base URL: `/api/v1` (relative to origin)
- CSRF token received from `GET /auth/me` or login response; sent as `X-CSRF-Token` header
- 401 triggers session-expiry handler (except on auth endpoints); a gate prevents duplicate handlers from concurrent requests
- `ZERF_FRONTEND_DEBUG_BUILD=true` disables minification and adds sourcemaps

## API routes (summary)

```
/auth/*             Login, logout, setup, forgot/reset password, preferences
/time-entries/*     CRUD, submit, batch-approve, batch-reject
/flextime-adjustments/{id}/reverse  Cancel a flextime entry out (admin; no delete exists)
/absences/*         CRUD, approve, reject, revoke, calendar, leave balances
/reopen-requests/*  Create, list pending, approve/reject
/users/*            CRUD, deactivate, reset password, leave-account entitlements, flextime account
/categories/*       CRUD
/holidays/*         CRUD, country/region lists
/reports/*          Month, range, team, categories, overtime, flextime, CSV
/audit-log          Read audit history
/settings/*         Public and admin settings, uploads, payroll report
/notifications/*    List, mark read, dismiss
```

## Security model

- **Passwords**: Argon2id, at most 2-8 hashes at once (`services::auth::PASSWORD_HASH_SLOTS`); lockout after 5 failed attempts per email and client in 15 min (`middleware::auth::client_key`: `X-Real-IP` behind Caddy, else the peer address, IPv6 by /64), and after 50 per email from all clients together. `SessionDb::start_login_attempt` checks both limits and records the attempt as failed in one step under a per-email advisory lock, *before* the password is checked; `record_successful_login` takes it back. Counting after the check let parallel requests slip past the limit
- **Sessions**: 256-bit random tokens (HttpOnly/Secure/SameSite=Strict), 4d idle / 14d absolute timeout
- **CSRF**: SameSite=Strict + Origin/Referer check + X-CSRF-Token double-submit
- **Database auth**: SCRAM-SHA-256, checksums, internal-only Docker network. The app connects as `zerf_app`, never as the superuser: `docker/app-role.sql` (run by the one-shot `db-setup` service before every app start, and by `scripts/restore.sh` after a restore) creates that account without superuser rights and hands it every non-extension object in schema `public`. Its password is `ZERF_APP_DB_PASSWORD`; the start scripts add one to an older `.env`
- **Data at rest**: [pg_tde](https://docs.percona.com/pg-tde/) (Percona Transparent Data Encryption) encrypts all tables and WAL segments at the PostgreSQL storage layer. The pg_tde principal key is auto-generated on first start, then encrypted with `ZERF_DB_ENCRYPTION_KEY` (AES-256-CBC, PBKDF2) and stored as `pg_tde_keyring.enc` in the data volume. On each container start the custom entrypoint decrypts the blob into a Docker-managed in-memory tmpfs (`/var/lib/pg_tde_keyring`); no elevated container capabilities are needed.
- **Backups**: Each backup is a zip archive (`zerf-<ts>.zip`) whose `dump.enc` entry is AES-256-CBC encrypted (PBKDF2, 100 000 iterations) using the same `ZERF_DB_ENCRYPTION_KEY`. One key governs both layers.
- **Audit log**: All mutations logged with JSON snapshots; passwords and secrets never logged
- **Password reset**: One-time 1h tokens, forced change on first login. Open reset links are withdrawn whenever the password is set another way (own change, admin reset) or the email address changes (`SessionDb::delete_reset_tokens_for_user_tx`, `delete_reset_tokens_if_email_changes_tx`)
- **Outbound uploads**: the Nextcloud client connects only to addresses it has checked (no private or reserved ranges) and follows a redirect only on that same host over https (`services::nextcloud::same_host_redirects`)

## Deployment

Two Docker Compose configurations in `docker/` (`docker-compose-public.yml` is an
overlay applied on top of the local file, not a standalone stack):

| File | Purpose |
|------|---------|
| `docker-compose-local.yml` | Local stack (supports `DEBUG=true` via `.env`) |
| `docker-compose-public.yml` | Public deployment overlay: adds Caddy, drops the host port |

Caddy handles HTTPS termination and serves the frontend static assets. Backend listens on port 3333.

Caddy's TLS policy is pinned in the `Caddyfile`: `key_type p384` (certificate
key) and `curves x25519mlkem768 secp384r1` (key exchange: post-quantum hybrid
with a P-384 fallback; X25519 and P-256 are refused). Caddy keeps a stored
certificate until renewal, so an existing installation only changes key type
once the old certificate is moved away; `SECURITY.md` has the steps and
`scripts/check-tls-groups.sh` verifies the result.

> ⚠ **Local mode is LAN-only.** `start_local.sh` publishes the app on
> `0.0.0.0:3333` with `ZERF_SECURE_COOKIES=false` and `ZERF_ENFORCE_ORIGIN=false`
> (plaintext HTTP, no Origin enforcement; CSRF tokens are still enforced). This is
> intended for a trusted LAN only. **Never expose a local-mode host to the
> internet** — session cookies would travel in cleartext. For any internet-facing
> deployment use `start_public.sh`, which terminates TLS at Caddy and re-enables
> secure cookies and Origin enforcement.

The PostgreSQL container is built from `docker/postgres.Dockerfile` (based on `percona/percona-distribution-postgresql:18`, which bundles pg_tde). A custom entrypoint (`docker/entrypoint-postgres.sh`) decrypts the pg_tde keyring from the data volume into an in-memory tmpfs before handing off to the official postgres entrypoint. The container runs with `cap_drop: [ALL]` and re-adds only the minimal capability set its root→gosu startup needs (`CHOWN`, `DAC_OVERRIDE`, `FOWNER`, `SETUID`, `SETGID`); `app`, `backup` and `db-setup` run with `cap_drop: [ALL]` and no added capabilities. All of them set `no-new-privileges`.

`db-setup` is a one-shot service on the backup image (it needs only psql and `docker/app-role.sql`, which `backup.Dockerfile` copies in). It runs as the superuser before every app start, sets up the app's restricted database account and exits; the app waits for it (`service_completed_successfully`). It is the only place besides postgres and backup that holds `ZERF_POSTGRES_PASSWORD`, and the app container never sees that password.

### Docker images

| Image | Dockerfile | Purpose |
|-------|-----------|---------|
| `zerf-time-absence-management` | `docker/app.Dockerfile` | Rust/Axum backend + frontend assets |
| `zerf-time-absence-management-postgres` | `docker/postgres.Dockerfile` | Percona PostgreSQL 18 with pg_tde |
| `zerf-time-absence-management-caddy` | `docker/Caddyfile.Dockerfile` | Caddy reverse proxy (built with the caddy-ratelimit module) |
| `zerf-time-absence-management-backup` | `docker/backup.Dockerfile` | PostgreSQL 18 client + curl, with `scripts/backup.sh` baked in (self-contained — no host bind-mount). Built from the repo root so the script is in the build context. Also runs the one-shot `db-setup` service (`docker/app-role.sql` is copied in). |

The `backup` service in `docker-compose-local.yml` is connected to two networks:
- `backup_net` — internal network shared with `db`, required for `pg_dump`.
- `backup_egress` — non-internal network for outbound HTTPS to Nextcloud. The app container is **not** in this network.

### Start scripts

| Script | Purpose |
|--------|---------|
| `setup.sh` | One-step first install: creates `.env` from `.env.example` with random secrets, then starts the stack via `start_local.sh` (or `start_public.sh` with `--domain`). Does nothing at all if `.env` exists, and refuses when the `zerf_postgres_*` volumes exist without one (a new key could not open them) |
| `start_local.sh` | Start local stack (set `DEBUG=true` in `.env` for debug build). Adds a generated `ZERF_APP_DB_PASSWORD` to an `.env` that lacks one |
| `start_public.sh` | Start public stack. Adds a generated `ZERF_APP_DB_PASSWORD` to an `.env` that lacks one |
| `scripts/backup.sh` | Dump, AES-encrypt, and bundle into a single zip archive (`zerf-<ts>.zip`, or `zerf-<ts>-manual.zip` for an on-demand backup — see `backup_requested_at` below), then optionally upload that archive to a Nextcloud share. The zip contains `dump.enc` (encrypted pg_dump), `metadata` (plaintext provenance), and — when the keyring volume is mounted at `/keyring-src` — `keyring.enc` (already-AES-encrypted pg_tde keyring for physical PGDATA recovery). Backup interval is read from `app_settings` at runtime via `psql`; local retention is a fixed count (the 10 most recent archives), tracked independently for scheduled and manual runs so repeated manual backups can never evict scheduled history. Refactored into sourceable functions (guarded by `BACKUP_LIB_ONLY=1`) for bats unit tests. |
| `scripts/restore.sh` | Interactive: extract and decrypt a backup archive, then restore it into the live instance. Supports both the new zip format (`zerf-<ts>.zip`) and legacy encrypted dumps (`zerf-<ts>.dump.enc`). `--keyring [DIR]` extracts the `keyring.enc` entry from the selected archive for physical recovery without touching the database. Container names, the backup volume, and the `.env` path default to the production values but are overridable (`ZERF_RESTORE_POSTGRES_CONTAINER`, `ZERF_RESTORE_APP_CONTAINER`, `ZERF_RESTORE_BACKUP_VOLUME`, `ZERF_RESTORE_ENV_FILE`) — used by `e2e/backup-restore-check.sh` to run it non-interactively against the isolated e2e stack. Requires `unzip` on the host. After restoring it runs `docker/app-role.sql`, because `--no-owner` leaves the restored objects owned by the superuser and the app connects as `zerf_app`. |
| `scripts/backup.bats` | bats unit tests for `backup.sh` helper functions (parse_share_url, interval resolution, upload credential handling, 0-byte rejection, zip archive creation with and without keyring, keyring-copy failure handling, retention pruning). Requires `zip` and `unzip` in the test environment. |
| `e2e/backup-restore-check.sh` | Final step of `e2e/run.sh`: triggers a real backup cycle, verifies the zip archive and its entries (dump.enc, metadata, keyring.enc), mutates the live e2e database, restores via `scripts/restore.sh`, and verifies the mutation is undone, every table's row count matches the pre-backup snapshot, and (via `e2e/post-restore-ui-check.mjs`, a real browser) the restored data renders in the app's UI. |

### Disaster recovery prerequisites

The database is encrypted at rest with pg_tde, and the keyring is wrapped with
`ZERF_DB_ENCRYPTION_KEY`. **Two distinct artifacts are required to read the data —
losing either renders the database unrecoverable:**

1. `ZERF_DB_ENCRYPTION_KEY` (from `.env`). `deploy.sh` never overwrites an existing
   key for exactly this reason.
2. The pg_tde keyring. It lives in the **`zerf_postgres_data`** volume
   (`/data/pg_tde_keyring.enc`), which is **separate** from the data directory in
   **`zerf_postgres_db_data`** (`/data/db`). A filesystem/volume snapshot that
   captures only the data volume **cannot be decrypted**.

For recovery you therefore need **either** both volumes (`zerf_postgres_db_data`
*and* `zerf_postgres_data`) **or** a logical backup archive `zerf-<ts>.zip` plus the
key. Each backup archive bundles a `keyring.enc` entry so an orphaned, encrypted
data volume can still be recovered with `scripts/restore.sh --keyring`.

### Key environment variables (encryption)

| Variable | Purpose |
|----------|---------|
| `ZERF_DB_ENCRYPTION_KEY` | Single passphrase that wraps the pg_tde keyring (DB at rest) and encrypts backups via openssl. Generate: `openssl rand -hex 32`. **Losing this key makes both the database and all backups unreadable.** |

### Backup and upload settings (app_settings)

Backup frequency, Nextcloud upload, and payroll report settings are stored in `app_settings` (not in `.env`) and are editable in the Admin UI under Settings → **Backups**, **Timesheets** and **Payroll Report**. The backup container reads them via `psql` at the start of each cycle. Local retention is not configurable — the 10 most recent backups are always kept, tracked separately for scheduled and manual runs (see `backup_requested_at` below).

| Key | Default | Description |
|-----|---------|-------------|
| `backup_interval_days` | 1 | Days between backup cycles |
| `backup_last_success_at` | — | UTC timestamp of the last successful **scheduled** backup; `is_backup_due` measures the interval from this. Written only by `scripts/backup.sh`, never by a manual run |
| `backup_requested_at` | — | Set by the admin's **Back up now** button (`request_backup_now`); the backup container's loop polls for a value it hasn't already handled (~every 20s, via `sleep_until_deadline_or_request` — which every sleep in the loop routes through, including the post-failure backoff) and runs an immediate backup. Never cleared by the app — the script tracks what it has handled itself (`backup_last_request_handled_at`, script-internal, no Rust constant), so a failed clear can't cause a repeat-backup loop. Not directly user-editable |
| `backup_last_manual_at` | — | UTC timestamp of the last successful **manual** backup, kept separate from `backup_last_success_at` so an on-demand backup never postpones or starves the schedule. The Admin UI shows the more recent of the two |
| `backup_upload_enabled` | false | Enable upload to Nextcloud |
| `backup_upload_url` | — | Nextcloud public share URL (`https://…/s/<token>`) |
| `backup_upload_password` | — | Optional share password (write-only) |
| `report_upload_enabled` | false | Enable monthly timesheet PDF upload |
| `report_upload_url` | — | Nextcloud public share URL for timesheets |
| `report_upload_password` | — | Optional share password (write-only) |
| `report_upload_day_of_month` | 5 | Day of month to upload previous month's PDF |
| `payroll_report_enabled` | false | Email the monthly payroll report |
| `payroll_report_recipient` | — | Comma-separated recipient addresses (tax office / payroll accountant). Singular key name, list value — see `parse_recipient_list` |
| `payroll_report_day_of_month` | 5 | Day of month the previous month's report is prepared |
| `payroll_report_include_assistant_hours` | true | List assistants' working days and hours |
| `payroll_report_include_employee_hours` | false | List all other employees' working days and hours |
| `payroll_report_excluded_users` | — | Comma-separated user IDs left out of the report entirely (they also stop blocking delivery). Admins are excluded unconditionally and never listed here |

The earlier `backup_interval_seconds`/`backup_retention_days` keys are gone: migration 023 replaced the interval with `backup_interval_days`, and migration 024 dropped the retention setting in favour of a fixed count (the 10 most recent backups). Neither is set via environment variables.

`payroll_report_absence_categories` is also gone: migration 036 removed it because the report now derives its categories automatically from `AbsenceCategory::is_payroll_relevant`. The key still appears read-only in `AdminSettingsData` so the UI can show which categories are currently included.

**Payroll report delivery rules** (`background/payroll_report.rs`): three send
modes, `SendMode`. `Scheduled` (nightly) sends only once every covered person's
month is final — a blocked month is logged, never raised as an error
notification — and deletes the queue entry once SMTP accepts it. The admin
"Send now" button never deletes a queue entry and picks its month via
`services::payroll_report::manual_send_target`: the oldest month still owed
(already queued, *or* one the next run's backfill would queue — both lists must
be consulted or the button names one month and sends another), else the month
currently running. An owed month goes out as `ManualPartial`: whoever is final,
with the rest named as missing in PDF and email. The running month goes out as
`ManualSnapshot`: no readiness gate at all, only people who booked something,
window clamped to today (absence rows do not self-clamp the way worked hours
do), and refused outright unless `people_in_report` finds somebody — only
approved data reaches the tables, so a booked-but-unapproved month would
otherwise mail an empty document. `ManualSnapshot` therefore deliberately uses
a *different* member filter and window from the dashboard tile; the two agree
only for a finished month. Enabling the report at all requires
`load_smtp_config()` to be `Some`, and disabling SMTP switches it back off
(`update_smtp_settings`). Two endpoints back the dashboard's month cards.
`GET /reports/submission-status` (`services::submission_status::build`) is the
**Team submissions** card: who has closed their month, judged with the week criterion
and full approval for everyone. It shares nothing with the payroll report — not
`payroll_members`, not the exclusion list, not the `month_export_readiness`
gate — because "what may this document contain" is a different question from
"has this person handed everything in". It asks its own questions in its own
order (red: a due week or a draft/uncorrected rejection on a due day; amber:
anything the dashboard's approval lists offer for a decision — a submitted
entry, an absence or cancellation request, a pending reopen request; red wins),
with one query per question for everybody at once
(`ReportDb::user_ids_with_unsubmitted_entries_since_start`,
`ReportDb::user_ids_awaiting_a_decision`) and only the week check per person.
Both queries skip rows before a person's start date, which are hidden
everywhere. Pending decisions count for the whole month even while it is
running — a request for a later week is in the approval list and can be decided
now — while *due* work stops at the last finished week. Assistants count when the month holds a booking or a pending
decision of theirs, so the card never misses a request the approval list shows.
A team lead sees the people they approve (`active_team_members` minus
themselves — their own items wait for their approver, so an amber row of their
own would point at a decision they cannot make), an admin everybody; there are
no anonymous rows. People who have left or stopped tracking time are
not on it: their rows are immutable and hidden from every team and approval
view (`TimeEntryDb::list_all`), so nothing shown for them could be acted on.
`GET /reports/payroll-content` (`build_content`) is the
**Payroll Report** card: it runs the very code that assembles the document
(`build_report_data`) on the same member set and window the matching send mode
would use, so the card cannot claim something the PDF would not print. It is
admin-only: admins run and send the report, and a team lead could only have been
shown other teams' rows as anonymous lines, so the masking those rows needed is
gone too. "Already delivered" is derived from the queue (period reached `payroll_report_queue_period` **and** no longer in `payroll_report_queue`) rather than a stored marker, so it is correct on installations that predate the card. Each card has its own month toggle; a card's link switches only that card, and only the newest response per card is applied. The payroll card starts on the previous month. The Team submissions card starts without a choice (`current` omitted): the server shows the previous month while anybody on it is not green, otherwise the running one (`submission_status::build`), so a settled month does not sit on the card for most of every month. In the running month the Submissions card says "up to date" instead of "done" (`SubmissionStatus::in_progress`). Clicking an amber person takes the reader to the dashboard approval list holding their decision (`Dashboard.svelte`'s `approvalSectionFor`) — the report has no approve button, so it would be a dead end; anybody else opens their report in month mode (`/reports?user=…&month=YYYY-MM`), never as a custom range: a range judges its boundary weeks whole and could contradict the card. The card spells out the red and amber counts next to the ring, and the "My Team" stat cards paint pending weeks and absence requests amber, not red, because red on the Submissions card means the employee has to act. The dashboard re-fetches the status when the detail dialog is opened (`Dashboard.svelte`'s `openPayrollDetail`), because approvals granted on that page are exactly what the reader opens the list to verify.

### Integration tests

Integration tests run against the plain `postgres:17` image (no pg_tde). This is intentional: pg_tde is a deployment concern and has no effect on application logic or SQL correctness. The Debian-based image is used rather than an Alpine one because lz4 TOAST compression requires PostgreSQL 14+ compiled with `--with-lz4`. It stays on 17 because from 18 on the image keeps its data outside the tmpfs the tests mount.

**One container per test run, never one per test.** Every container makes Docker
create and remove a virtual network interface, and a suite that started one per
test did so hundreds of times within minutes: desktop software took each change
for a network switch and dropped its open connections (`ERR_NETWORK_CHANGED` in
browsers). Isolation comes from a database per test instead
(`create_isolated_database`), which `TestApp` drops again when it is dropped so
the run's memory-backed data directory does not fill up. Do not start Postgres
containers from individual tests.

The container is started only through `tests/common/containers.rs`
(`shared_postgres_port`, via the Docker CLI, on a `OnceLock`). The first test
that needs it starts it; the others wait and share it. It cannot depend on this
process running any code at its end, so a small watcher process in its own
process group removes it as soon as the test process is gone, whether it exited,
was interrupted (Ctrl-C, SIGTERM) or killed (SIGKILL). The data directory is a
tmpfs (no volume can be left behind), and each run also removes containers
labelled `zerf.integration-test` whose owning test process (same PID namespace)
is gone, which catches a watcher that was itself killed, without touching a run
still in progress.

## Testing

### Frontend

```bash
cd frontend
npm run lint   # see Linting section above — must pass before committing
npm test -- --run && npm run build
```

Tests use Vitest + jsdom. Test files are co-located with source under `src/` and `src/routes/`.
`vite.config.js` makes Vitest resolve the `browser` entry points of packages:
since Svelte 5.60 a compiled component starts Svelte's DOM helpers through a
browser-only import, and on the server entry every component test fails with
`invalid_bundler_config`.

> **Note:** Lint is not part of CI — run it locally before committing.
> Formatting (`npm run format`) *is* checked by CI.

### End-to-end (browser)

```bash
./e2e/run.sh
```

A single realistic [Playwright](https://playwright.dev/) scenario in `e2e/` runs
against a **freshly provisioned, production-like Docker stack** (postgres with
pg_tde, the app, and the backup sidecar — the same services `start_local.sh`
brings up). The bash script `e2e/run.sh` is the entry point: it writes an
isolated env file with generated secrets, runs `docker compose ... up --build
--wait` under a dedicated project name (`zerf_e2e`), waits for the API, runs the
flow in `e2e/tests/full-flow.spec.js`, and always tears the stack down (`down
-v`) on exit.

The flow exercises the real UI: bootstrap the first admin → admin completes
first-run settings → admin creates an employee (reads the generated temporary
password) → employee changes the password, books time entries, submits the week,
and requests two absences → admin sees every pending request on the dashboard and
approves them. Admin and employee use separate browser contexts so both sessions
stay live at once.

Requires Docker + Node 22. First run builds images (several minutes); set
`ZERF_E2E_KEEP_UP=1` to keep the stack up for iterating with
`cd e2e && npx playwright test`. CI runs this as the `e2e` job (after the
`rust` and `frontend` jobs). See `e2e/README.md` for details.

### Backend

```bash
cd backend

# Unit tests only (no database required, ~3 s)
cargo test --lib

# Integration tests with Docker (each test gets its own container)
cargo test --test integration

# Integration tests without Docker — requires a local PostgreSQL instance
TEST_DATABASE_URL=postgres://<role>:<password>@127.0.0.1/<admin-db> cargo test --test integration
```

**Integration test isolation:** every `TestApp::spawn()` call creates a unique database
(`zerf_test_{pid}_{counter}`), migrates it, seeds it, and drops it via `cleanup()`.
Tests never share rows, ports, or sessions — parallel execution is safe.

**Parallelism:** `.cargo/config.toml` sets `test-threads = 8` by default, matching the
8-CPU dev container. Each test pool uses 3 connections max; peak usage is ~24 connections.
PostgreSQL `max_connections` must be ≥ 50 (set to 200 in the dev container).
The full suite runs in ~2 minutes.

**Running without Docker (local PostgreSQL):**

- Start PostgreSQL: `pg_ctlcluster 14 main start` (or `service postgresql start`).
- Verify: `pg_isready -h 127.0.0.1`.
- The local superuser role is `vscode` in this dev container. Enable TCP auth if needed:
  ```bash
  psql -h /var/run/postgresql -U vscode -d postgres -c "ALTER USER vscode PASSWORD 'secret';"
  ```
- Run tests:
  ```bash
  TEST_REFERENCE_DATE=2030-01-07 TEST_DATABASE_URL=postgres://vscode:secret@127.0.0.1/postgres cargo test --test integration
  ```

  > **Important:** Always set `TEST_REFERENCE_DATE=2030-01-07` (a Monday with no nearby public holidays)
  > when running locally. Without it the helpers fall back to wall-clock time and date-relative tests
  > will fail whenever today's date lands on or near a public holiday.

**Cleaning up between runs:**

Each test creates an isolated database (`zerf_test_{pid}_{counter}`) and drops it in `cleanup()`.
If a test run is killed mid-flight (e.g. Ctrl-C, OOM, crash), those databases are left behind and
accumulate over time. They do not affect correctness but they consume disk space and connections.
Drop them before the next run to start with a clean slate:

```bash
# List leftover test databases
psql -U vscode -h 127.0.0.1 postgres -c \
  "SELECT datname FROM pg_database WHERE datname LIKE 'zerf_test_%';"

# Drop all leftover test databases in one shot
psql -U vscode -h 127.0.0.1 postgres -t -c \
  "SELECT 'DROP DATABASE IF EXISTS \"' || datname || '\";' FROM pg_database WHERE datname LIKE 'zerf_test_%';" \
  | psql -U vscode -h 127.0.0.1 postgres
```

> **Note:** PostgreSQL must be restarted if it crashed mid-run (WAL recovery after an unclean
> shutdown can take up to 60 s before accepting connections):
> ```bash
> pg_ctlcluster 14 main stop -m immediate && pg_ctlcluster 14 main start
> # then wait:
> until pg_isready; do sleep 2; done
> ```

**Verification after changes:**

```bash
cargo build                              # zero compilation errors
cargo clippy -- -D warnings             # zero warnings
cargo test --lib                        # unit tests (no DB)
TEST_REFERENCE_DATE=2030-01-07 TEST_DATABASE_URL=... cargo test  # full suite including integration
grep -rn "sqlx::" backend/src/handlers/ # must be empty (no SQL in handlers)
grep -rn "axum::extract\|axum::response\|axum::routing\|axum::Json" backend/src/services/ # must be empty
```

`backend/tests/nager_contract.rs` validates the external Nager.Date holiday API contract.

## Coding Conventions

- Use explicit, descriptive variable and function names that reveal intent without requiring a comment.
- Prioritize readability for humans over brevity; code is read far more often than it is written.
- Keep functions and modules small and focused on a single responsibility.
- Reduce complexity: avoid unnecessary abstractions, indirection, and nesting.
- Prefer simple, direct solutions over clever ones. Keep it concise.
- Apply appropriate architectural patterns (e.g., handler/service/repository separation) consistently across the codebase.
- Keep database logic in repository modules only; handlers/services orchestrate business flow and call repository APIs.
- Do not introduce new `sqlx::query*` calls outside `backend/src/repository/*.rs`.
- Prefer adding repository methods over duplicating SQL in callers.
- Add comprehensive inline comments e. g. explaining decisions, intent and high-level logic.
- Translate all texts that are displayed to the user (UI, errors, E-Mail, etc.)
- Translations must be handled centrally in i18n.rs for the backend and i18n.js for the frontend.
- Frontend styling lives in CSS only — never in inline `style=` attributes. See the Styling section above for where rules belong.
- Update docs/user-guide.md to reflect the correct app behavior. It is a document meant for human users and should not contain technical background, but the mere user-view behavior. Use natural, simple and concise language.

### Migrations

- **Every migration must be idempotent.** Use `CREATE TABLE/INDEX … IF NOT EXISTS`,
  `ALTER TABLE … ADD COLUMN IF NOT EXISTS`, `INSERT … ON CONFLICT DO NOTHING`, and
  guarded `DO $$ … $$` blocks. A migration must be safe to re-run against a database
  that already has the change.
- **Never edit a migration that has already been committed/applied.** The app runs
  `sqlx::migrate!()` (`backend/src/db.rs`), which **checksums every applied migration
  on startup**; changing a committed migration's bytes triggers a `VersionMismatch`
  error and the **live application refuses to boot**. To change schema, always add a
  new, higher-numbered migration.

## Release Process

Commits follow [Conventional Commits](https://www.conventionalcommits.org/) format — git-cliff reads them to generate the changelog automatically.

Tag and push — the CI release workflow takes it from there:

```bash
git tag -a vX.Y.Z -m "Release vX.Y.Z"
git push origin vX.Y.Z
```

The CI release workflow (`release.yml`) then:
1. Injects the tag version into `Cargo.toml` and `package.json` (no commit)
2. Builds and pushes all four Docker images (app, postgres, caddy, backup) tagged with the version and `latest`
3. Generates the changelog via git-cliff and creates a GitHub Release with it as release notes
