# Zerf User Guide

When answering questions about Zerf, use the terms defined for the respective language in `backend/src/i18n.rs` and `frontend/src/i18n.js`.

This guide explains how to use Zerf in daily work and how core workflow logic behaves.

Use this document if you are:

- an employee who needs a quick start,
- an approver who needs to review requests,
- an admin who needs to understand role and process behavior,
- anyone who wants clear answers about status logic, balances, and edge cases.

## Table of contents

- [Quick start](#quick-start)
  - [1. First login](#1-first-login)
  - [2. Your first work week](#2-your-first-work-week)
  - [3. If you need to correct submitted data](#3-if-you-need-to-correct-submitted-data)
- [Core concept: crediting vs. non-crediting entries](#core-concept-crediting-vs-non-crediting-entries)
  - [Key insight: workflow vs. work-math](#key-insight-workflow-vs-work-math)
  - [Practical examples](#practical-examples)
- [Roles and approval model](#roles-and-approval-model)
  - [Role colors and list order](#role-colors-and-list-order)
- [Timezone and date behavior](#timezone-and-date-behavior)
- [Time entry workflow](#time-entry-workflow)
  - [Status lifecycle](#status-lifecycle)
  - [Weekly process](#weekly-process)
  - [Month end](#month-end)
  - [Time-entry summary tiles](#time-entry-summary-tiles)
  - [Understanding crediting vs. non-crediting entries](#understanding-crediting-vs-non-crediting-entries)
  - [Important workflow rule](#important-workflow-rule)
  - [Approval permissions and scope](#approval-permissions-and-scope)
- [Changes after submission](#changes-after-submission)
  - [Request edit (week level)](#request-edit-week-level)
- [Absence workflow](#absence-workflow)
  - [Status lifecycle](#status-lifecycle-1)
  - [Auto-approval](#auto-approval)
  - [Medical certificate (eAU) requirement](#medical-certificate-eau-requirement)
  - [Overlap rules](#overlap-rules)
- [Flextime logic](#flextime-logic)
  - [How daily targets are calculated](#how-daily-targets-are-calculated)
  - [What counts toward flextime actuals](#what-counts-toward-flextime-actuals)
  - [The flextime account](#the-flextime-account)
  - [Automatic break deduction](#automatic-break-deduction)
  - [Refusing too much work in a row](#refusing-too-much-work-in-a-row)
- [Submission status indicator](#submission-status-indicator)
  - [How completeness is determined](#how-completeness-is-determined)
  - [Important: non-crediting entries affect completeness](#important-non-crediting-entries-affect-completeness)
- [Leave accounts and carryover logic](#leave-accounts-and-carryover-logic)
  - [Balance cards](#balance-cards)
  - [Entitlement, start year, and carryover](#entitlement-start-year-and-carryover)
- [Notifications](#notifications)
  - [Employee receives notifications when](#employee-receives-notifications-when)
  - [Approver receives notifications when](#approver-receives-notifications-when)
  - [Exception: auto-approved submissions and reopen requests are silent](#exception-auto-approved-submissions-and-reopen-requests-are-silent)
  - [Who gets notified](#who-gets-notified)
  - [Important: non-crediting entries trigger reminders too](#important-non-crediting-entries-trigger-reminders-too)
  - [Monthly submission reminder](#monthly-submission-reminder)
  - [Choosing your notifications](#choosing-your-notifications)
  - [Weekly approval reminder](#weekly-approval-reminder)
  - [Reminder toggles (admin)](#reminder-toggles-admin)
  - [System error notifications (admin)](#system-error-notifications-admin)
  - [Notification timestamp display](#notification-timestamp-display)
- [Important edge case: sick leave with existing time entries](#important-edge-case-sick-leave-with-existing-time-entries)
- [Approval structure examples](#approval-structure-examples)
  - [Role organigram](#role-organigram)
  - [Example approval flow](#example-approval-flow)
  - [What explicit assignment means](#what-explicit-assignment-means)
- [Reporting behavior (important)](#reporting-behavior-important)
  - [Reports page layout](#reports-page-layout)
  - [Month and overtime/flextime math](#month-and-overtimeflextime-math)
  - [Category breakdown reports](#category-breakdown-reports)
  - [Team report scope](#team-report-scope)
- [Admin checklist for a correct setup](#admin-checklist-for-a-correct-setup)
- [FAQ](#faq)
  - [Why can my approver not see my entries?](#why-can-my-approver-not-see-my-entries)
  - [Why was my absence rejected even though dates were valid?](#why-was-my-absence-rejected-even-though-dates-were-valid)
  - [Why does my flextime increase on a sick day?](#why-does-my-flextime-increase-on-a-sick-day)
  - [Why does submission status show missing weeks even though current week is in progress?](#why-does-submission-status-show-missing-weeks-even-though-current-week-is-in-progress)
  - [Why don't the hours I booked today change my flextime balance?](#why-dont-the-hours-i-booked-today-change-my-flextime-balance)
- [Employee workflow reference](#employee-workflow-reference)
  - [Recording time entries](#recording-time-entries)
  - [Submitting a week](#submitting-a-week)
  - [Requesting a week reopen](#requesting-a-week-reopen)
  - [Absences: creating](#absences-creating)
  - [Absences: editing a pending absence](#absences-editing-a-pending-absence)
  - [Absences: cancelling](#absences-cancelling)
  - [Leave accounts](#leave-accounts)
- [Team lead workflow reference](#team-lead-workflow-reference)
  - [Scope of lead authority](#scope-of-lead-authority)
  - [Reviewing time entries (week level)](#reviewing-time-entries-week-level)
  - [Reviewing an absence](#reviewing-an-absence)
  - [Reviewing an absence cancellation](#reviewing-an-absence-cancellation)
  - [Reviewing a reopen request](#reviewing-a-reopen-request)
  - [Team settings: reopen policy](#team-settings-reopen-policy)
  - [Team settings: submission policy](#team-settings-submission-policy)
  - [Viewing team reports](#viewing-team-reports)
  - [Scoped assistant user management (optional)](#scoped-assistant-user-management-optional)
- [Admin workflow reference](#admin-workflow-reference)
  - [Reading the audit log](#reading-the-audit-log)
  - [Reading the system log](#reading-the-system-log)
  - [Creating a user](#creating-a-user)
  - [Working days](#working-days)
  - [Changing the weekly hours or working days](#changing-the-weekly-hours-or-working-days)
  - [Updating a user](#updating-a-user)
  - [Archiving a user](#archiving-a-user)
  - [Restoring an archived user](#restoring-an-archived-user)
  - [Deleting a user](#deleting-a-user)
  - [Resetting a password](#resetting-a-password)
  - [Managing approver assignments](#managing-approver-assignments)
  - [Direct correction of submitted or approved entries](#direct-correction-of-submitted-or-approved-entries)
  - [Managing leave accounts](#managing-leave-accounts)
  - [Revoking an approved absence](#revoking-an-approved-absence)
  - [System settings](#system-settings)
  - [Nextcloud Upload](#nextcloud-upload)
  - [Payroll Report](#payroll-report)
  - [Managing categories](#managing-categories)
  - [Managing holidays](#managing-holidays)
  - [Backup and restore](#backup-and-restore)
- [Status transition reference](#status-transition-reference)
  - [Time entry statuses](#time-entry-statuses)
  - [Absence statuses](#absence-statuses)
  - [Reopen request statuses](#reopen-request-statuses)
- [Security and access control](#security-and-access-control)
  - [Authentication](#authentication)
  - [Temporary passwords and forced password change](#temporary-passwords-and-forced-password-change)
  - [Role-based access control](#role-based-access-control)
  - [Pure-admin mode (tracks_time=false)](#pure-admin-mode-tracks_timefalse)
  - [Session invalidation](#session-invalidation)
  - [Audit trail](#audit-trail)
  - [Input validation and DoS prevention](#input-validation-and-dos-prevention)
  - [Information disclosure prevention](#information-disclosure-prevention)

## Quick start

### 1. First login

1. Open your Zerf URL and sign in with your account.
2. Check your profile settings (name, language, weekly hours).
3. Confirm that an approver is assigned if you are not an admin.

### 2. Your first work week

1. Create daily time entries as `Draft`.
2. Add absences if needed (vacation, sick leave, training, etc.).
3. At end of week, use `Submit Week`.
4. Track approval results and notifications.

### 3. If you need to correct submitted data

- Click `Request edit` on the affected week. Once your team lead approves
  (or auto-approval is enabled), every entry in that week becomes editable
  again.
- A submitted week is always handled as a single unit — individual entries
  inside it cannot be modified separately.

## Core concept: crediting vs. non-crediting entries

Zerf tracks two types of work time entries, and understanding the difference will help you use the system more effectively.

Every work category (like "Project work", "Team meeting", etc.) is configured as either **crediting** or **non-crediting**. This determines whether the hours count toward your work targets and flextime balance.

| Type | Examples | Counts toward targets? | Counts toward flextime? | Requires approval? |
| --- | --- | --- | --- | --- |
| **Crediting** | Project work, Client support, Sales | ✓ Yes | ✓ Yes | ✓ Yes |
| **Non-crediting** | Meetings, Training, Internal admin | ✗ No | ✗ No | ✓ Yes (same as all entries) |

### Key insight: workflow vs. work-math

- **Workflow** (submission, approval, reminders): All entries participate equally, whether crediting or non-crediting.
- **Work-math** (flextime, targets, reports): Only crediting entries count.

This means:

- You must submit both types of entries. Non-crediting entries do not skip the approval workflow.
- Your weekly completeness status includes both types. If you have unsubmitted non-crediting entries, your week is incomplete.
- Only crediting entry hours affect your flextime calculation and whether you hit your daily/monthly targets.
- Non-crediting entries are recorded for transparency and audit, but they do not impact your work metrics.

### Practical examples

**Example 1: Completeness check**
- You have 8h crediting work all week (submitted/approved).
- You have 2h team meetings (non-crediting, still in draft).
- Your week status: **Incomplete** — you must submit the meetings too.
- Once you submit them, your week is **Complete** and ready for reporting.

**Example 2: Flextime calculation**
- Your daily target: 8 hours
- You log: 6h crediting work + 2h training (non-crediting)
- Flextime delta: 6 − 8 = **−2 hours** (only the 6h crediting work counts)
- The 2h training is recorded but does not affect your flextime.

**Example 3: Reopen request**
- Your week has 8h crediting work and 2h meetings (both submitted).
- You request to reopen the week.
- Result: the reopenable entries in the week are reset to draft and can be edited again.

If you are unsure which categories in your organization are crediting, ask your admin or check the category list in the Settings. Inactive categories remain visible to admins for maintenance, but they are hidden from normal time-entry forms.

## Roles and approval model

Zerf uses explicit approver assignments. Approvals and notifications are not
inferred from role alone.

- Employee: records time and absences, submits weeks, requests changes.
- Assistant ("Aushilfe"): records time and absences like an employee, but has
  no working-hours quota — no fixed weekly/daily target and therefore no
  flextime account. Assistants are simply paid for the hours they are present
  and work. Their weekly hours are set to `0` by convention, but the role, not
  the zero, is what defines them: the "no target, no flextime" behaviour is
  strictly role-based and is never inferred from weekly hours being zero.
  Assistants submit their weeks and have them approved exactly like everybody
  else — their hours only count, and only reach the payroll report, once the
  week is approved. What they are exempt from is the *demand*: nobody can
  require a certain amount of booked time from them, so a week they booked
  nothing in is never missing and is never reminded of. A booking they made
  and have not handed in yet does count as missing — on the dashboard, in the
  team report and in reminders — until they submit it.
- A non-assistant with weekly hours set to `0` is treated the same way:
  approval logic still applies to anything they do book, and a week they
  booked nothing in is never missing. Like assistants, they are only asked for
  bookings they made and have not handed in yet.
- Approver: a user who has been explicitly assigned to another user and is
	active.
- Admin: manages users, categories, holidays, settings, and can also be an
	approver if explicitly assigned.

Important rules:

- Every approval workflow is driven by explicit assignment.
- A user can have multiple approvers. If more than one active approver is
	assigned, all of them are treated as valid recipients and reviewers for that
	user's requests.
- Admin users do not automatically receive notifications just because they are
	admins. They only receive approval notifications when they are explicitly
	assigned.
- Non-admin approvers cannot act on admin users. Admin-subject requests are
	handled by admins only.
- Only active approvers are considered. Inactive users are ignored for routing
	and review.

This means the assignment list is the single source of truth for who gets asked
to review a request.

### Role colors and list order

To make roles easy to recognise at a glance, Zerf colors each user's avatar
(the circle with their initials) by role, and shows the same color everywhere
that user appears (sidebar, account page, user lists, approval queues,
dashboards). The colors are pastel and consistent:

| Role | Avatar color |
|------|--------------|
| Team lead | Blue |
| Employee | Green |
| Assistant | Light green |
| Admin | Red |

Wherever a list of users is shown — the Users page in Settings, the Auto-approval page, the
approver pickers when creating/archiving/restoring a user, the report
employee dropdowns, and the dashboard "Who is absent" list — users are grouped
by role in the order **team leads, employees, assistants, admins**, and sorted
alphabetically by name within each group. The combined "all employees"
timesheet PDF export (see [Viewing team reports](#viewing-team-reports)) orders
its sections the same way.

One deliberate exception: on the **Users** page a non-admin team lead
sees (the optional assistant-management view), colleagues who are not the
lead's assistants have their role hidden by the server, so that list stays in
plain alphabetical order and those avatars use the neutral default color.

An admin can optionally grant non-admin team leads a narrow, additional
capability: creating and managing "Assistant" users assigned to them. This is
off by default and controlled by a single setting; see [Scoped assistant user
management (optional)](#scoped-assistant-user-management-optional) and [System
settings](#system-settings).

## Timezone and date behavior

Zerf uses one configurable application timezone for all business date logic.

What this means in practice:

- Admins can set the app timezone in settings (Settings → General, IANA zone, for example
	`Europe/Berlin`).
- "Today", current year/month boundaries, reminder scheduling dates, and
	date-based workflow checks are calculated in the configured app timezone.
- User-facing dates and timestamps in UI, emails, and notifications are
	formatted in the configured app timezone.
- End users do not need to configure a personal business timezone for workflow
	behavior; workflow date logic is consistent system-wide.

This prevents "wrong day" edge cases around midnight and daylight-saving
changes when users and server run in different timezones.

## Time entry workflow

### Status lifecycle

| Status | Meaning |
| --- | --- |
| Draft | Created by employee. Not yet in review. |
| Submitted | Week was submitted. Approvers can review. |
| Approved | Entry accepted. Included in reports and flextime logic. |
| Rejected | Entry rejected. It stays visible as history; an overlapping approved correction closes it for completeness and reopen checks. |

Users with submission auto-approval enabled skip `Submitted` entirely: their
entries go directly from `Draft` to `Approved` on submit (see [Team settings:
submission policy](#team-settings-submission-policy)).

### Weekly process

1. Create daily draft entries.
2. Submit the full week with `Submit Week`.
3. Approver accepts or rejects the week in batch.
4. Approved entries remain valid unless the whole week is reopened via a new edit request.

**Submitting and approving always happen on whole weeks.** There is no way to
submit or approve a single day: `Submit Week` hands in everything you have in
that week, and an approver sees and decides that week as one block. This is the
same for every role, assistants included.

A submitted week is treated atomically. Individual entries inside a submitted,
approved, or rejected week cannot be clicked or edited any more — the only way
to correct them is to reopen the whole week (see "Changes after submission").

### Month end

Weeks and months rarely end on the same day. When a month ends on a Monday, the
week carrying its last day does not finish until the Sunday after — long after
the monthly reports are prepared.

So at the start of a new month, hand in the days of the month that just ended,
even though their week is still running. `Submit Week` hands in exactly what you
have booked so far; the rest of that week is booked and submitted as usual once
it is over. Approvers see those days as their own small week block.

Nobody has to remember this on their own:

- **Every third day from the 1st** (so the 1st, 4th, 7th …), at 08:00:
  assistants who still hold days of the month that just ended are asked to hand
  them in, naming the deadline day set under Settings → Rules. They get their own
  message because the week rule does not apply to them.
- On the same days, everyone with a fixed working-time contract is reminded of
  the weeks of that month that are still missing, listed by name, with the same
  deadline. Assistants do not receive this one: they have no target schedule, so
  a week without a booking is no sign that anything is missing — they may simply
  not have worked.
- The reminders repeat because what they ask for is what holds the monthly
  reports up. They stop for you the moment you have handed your part in.
- Every reminder is decided fresh each time and only goes out when something is
  genuinely missing. A week you have handed in and that is merely waiting for a
  decision never produces one — that is the approver's move, not yours.
- The **week that runs across the turn of the month** is part of that list, but
  only from its **Friday**. Before that you are still working it, and asking for
  it would be asking for days that have not happened. It is then named on the
  next reminder day on or after that Friday. Only the days of it that belong to
  the finished month are asked for: hand those in, and the week counts as
  settled for that month, whatever you still book in it afterwards.
- On the same days, approvers are reminded of days from that month that are
  handed in but still waiting for a decision.
- If the payroll report cannot be sent on its send day, the administrators are
  told once, with the names of the people it is waiting for.

### Time-entry summary tiles

In the weekly Time Entry view, the first summary tile always shows recorded
crediting hours for the current week (rejected entries are excluded).

- Display format: decimal hour values always use two decimal places (for example `6.00h of 8.00h target`).
- Color logic:
  - red when logged hours are below the weekly target,
  - green when logged hours are equal to or above the weekly target.
- The `Status` tile remains workflow-only and uses the same value font size as
  the logged-hours tile for consistent readability.

### Understanding crediting vs. non-crediting entries

Each work category in Zerf is configured as either **crediting** or
**non-crediting**.

**Crediting entries** (for example project work, client support):

- count toward daily and monthly targets,
- affect flextime balances.

**Non-crediting entries** (for example meetings, training, internal admin):

- follow the same submission and approval workflow,
- do not change flextime or target-hour math.

### Important workflow rule

All entries participate in workflow equally:

- submission,
- approval/rejection,
- completeness checks,
- reminders,
- reopen workflows.

### Approval permissions and scope

- Non-admin approvers can review only users explicitly assigned to them.
- Non-admin approvers cannot manage admin-subject workflow items.
- Admins can review all users.

The same scope rule is applied across time entries, absences, reopen requests,
and lead-scoped team views.

## Changes after submission

A submitted week is locked at the week level. There is no per-entry edit
workflow: once you have submitted a week, clicking an individual time entry
does nothing. The only way to make corrections is to reopen the whole week.

### Request edit (week level)

- Use this whenever a submitted, approved, or rejected entry needs to be
  corrected — whether it is one entry or several.
- An approved reopen resets submitted and approved entries in that week back to
  `Draft`. Rejected entries are reset when they still have no submitted or
  approved replacement on the same day.
- Reopened entries become editable; once the corrections are done, submit the
  week again.
- If all reopenable entries in the week are still waiting for approval as
  `Submitted`, `Request edit` reopens it immediately and removes the submitted
  week from the approval queue. No separate edit approval is shown to approvers
  in parallel with the original submission.
- If a week has no submitted, approved, or rejected entries, the edit request
  is rejected with a message that the week has no submitted, approved, or
  rejected entries.
- Reopen requests can be pending review or auto-approved, depending on the
  requester's configuration (see Settings → Auto-approval → "Edit requests").

## Absence workflow

### Status lifecycle

| Status | Meaning |
| --- | --- |
| Requested | Sent by employee, waiting for decision. |
| Approved | Accepted by approver. Covered workdays have target hours 0. |
| Rejected | Declined by approver. |
| Cancellation pending | Employee asked to cancel an approved absence. |
| Cancelled | Approved absence was cancelled. Daily target returns to normal rules. |

### Auto-approval

- Absence categories marked **Auto-approve past dates** (e.g. sick leave) with a start date on or before today are auto-approved.
  Your approvers receive an informational notice, in-app and by email (not an action request).
- Other absence types require explicit approval.

### Medical certificate (eAU) requirement

For absence categories your admin has marked accordingly (typically sick
leave), Zerf tells you whether an eAU (the electronic certificate of
incapacity for work your doctor issues) is required for a request. This
shows up right in the request dialog once you pick dates:

- The number of consecutive sick days the request belongs to, and whether a
  certificate is required for that period.
- The count includes any sick period you already have that directly connects
  to this one — even if it was booked as a separate request. Weekends and
  public holidays in between don't break the connection: if you were sick
  Friday and Monday with no working day in between, that's treated as one
  four-day period, not two separate ones.
- Once that connected period reaches the number of days configured by your
  admin (Settings → Rules, default: 4), a prominent warning appears telling
  you to have your doctor issue an eAU and to inform your employer. This is
  informational only — you cannot change it yourself.

### Overlap rules

- A request must include at least one effective workday (not weekend-only, not holiday-only).
- An absence request can span at most 365 days (i.e., end_date - start_date ≤ 365).
- Requesting an absence that overlaps days with existing time entries is allowed; however, the approver will see the conflict and the approval will be blocked until the time entries are removed or rejected.
- Once an absence is in *requested* status, new time entries on the covered days are blocked (to prevent the conflict from worsening while approval is pending).
- If an approved absence covers a day that already has time entries, those entries remain and still count as worked time.

Review and privacy behavior:

- Non-admin approvers can approve/reject only direct-report absences for
	non-admin users.
- Admin-subject absences are handled by admins.
- Calendar visibility is strictly role-scoped:
	- Employees and assistants see only their own absences and time entries.
	- Team leads see their own data plus the absences and time entries of
		every user who has them assigned as approver (their direct reports,
		excluding admin subjects). Who an entry belongs to is shown when you
		open the day.
	- Admins see all users' data regardless of approver assignments.
- **Calendar visibility is governed solely by the requester's scope**:
	admins see all absences, leads see their own plus their direct reports',
	and employees see only their own. There is no per-category carve-out —
	a category is either visible because the viewer's scope covers the
	owner, or it is not visible at all.
- Comments carry no separate restriction: whoever's scope covers the
	absence owner (the owner themselves, their assigned leads, and any
	admin) sees the comment in the employee report that the calendar links
	to. There is no redacted or masked view — see [Information disclosure
	prevention](#information-disclosure-prevention).

How a day looks in the calendar:

- A day shows one coloured label per category, never one per person: if six
	people are on vacation, you see a single "Vacation" label with the number
	of people beside it.
- Click any day to see everything on it in one list, grouped by category and
	sorted by person, with the booked times next to each name. Public holidays
	come first, then absences, then working time.
- Each absence and each working-time line in that list is a link. It opens the
	employee report for that person and those dates, where the request's note and
	the rest of the detail are shown in full. Keeping notes out of the day list
	leaves room for the names and times.
- The **Categories** button above the calendar filters what you see. It lists
	only the categories the shown month actually contains. Picking one while
	everything is visible shows just that category; from then on each click
	switches a single category on or off. Hidden categories stay in the list,
	greyed out, so you can bring them back. **Hide all** and **Show all** switch
	everything at once, and the button shows how many categories are visible
	while a filter is on. A hidden category disappears from the days and from
	the day list.

Vacations and sick leave are checked against the employee's own work schedule.
A one-day request on a public holiday or on a non-working weekday does not
count as a valid absence day.

## Flextime logic

Flextime (positive or negative balance) is calculated as:

**Flextime = Actual work hours − Daily targets**

Only **crediting entries** count as actual work hours in this calculation. Non-crediting entries are recorded and approved like all others, but they do not contribute to your flextime.

**Only fully approved weeks count toward the flextime balance.** A week counts
once it has been approved and nothing in it is still waiting for approval or was
rejected. That includes absence requests: while a request or a cancellation
request for one of the week's working days is still open, the week waits for
that decision too. Only a request for a day off taken from your flextime does
not hold the week back. Approval always covers the whole week, so how many days
you worked in it makes no difference. A week you booked nothing in does not
count as handed in — unless nothing was due in it, every working day being a
public holiday or covered by an approved absence. A week that does not meet this
bar adds neither hours nor targets, so it can never pull your balance down or
up — whether it is the most recent week, or an older one still waiting to be
corrected and resubmitted while a later week has already been approved. The
balance is shown "as of" the most recent week that does count; see below.

Wherever a balance is shown (dashboard, reports, team overview, balance chart,
CSV and PDF exports) the date it refers to is shown right next to it, as
"As of <date>". Hours from days after that date still appear in your time
entries, the monthly logged-hours tile, and category breakdowns — they simply
do not move the balance until the week they belong to is approved.

Users with role `assistant` do not have a flextime account. This behavior is
role-based (not inferred from weekly hours). For assistants, flextime and
overtime reports return no rows, and a week they booked nothing in never counts
as missing. If an assistant later becomes an employee, the time as an
assistant still has no flextime: hours booked then do not count towards the
new flextime balance.

### How daily targets are calculated

Daily target is the number of hours you are expected to work on a given day.

Daily target hours are `0` when:

- Day is not one of your working days,
- Day is a public holiday,
- Day is covered by an approved absence (vacation, sick leave, training, etc.),
- Day is before your start date,
- Day is in the future.

Absences from categories with cost type `flextime` (e.g. flextime reduction) are the exception: they follow the absence workflow and block normal time entry creation on those days, but the daily work target is not removed. This lets the days reduce your flextime balance intentionally. To prevent the balance from going below the configured minimum (default 0 minutes; admin can override via the `flextime_min_balance_min` setting), the balance is checked TWICE: when you submit the request AND when the approver approves it. The check accounts for any other already-pending/approved flextime-cost absences you have — including ones in weeks that are not approved yet, which are not in your balance until they are — so multiple requests that each individually fit cannot together breach the floor, and the approver's re-check catches the case where you spent balance between request and approval.

Otherwise, your weekly hours are spread evenly over your working days: the
weekdays your contract places work on, which an admin records in your user
profile (see [Working days](#working-days)).
**Daily target = weekly hours ÷ number of working days.**

Example: if you work 40 hours per week from Monday to Friday, your daily target
is 8 hours. If you work 24 hours per week on Monday, Tuesday and Wednesday,
your daily target is 8 hours on each of those three days and `0` on Thursday
and Friday. Hours you book on a day that is not one of your working days count
in full as flextime gain. A public holiday on one of your working days removes
that day's target; a holiday on a day you never work changes nothing.

The daily target is not always a whole number of minutes. With 11.7 hours from
Monday to Friday it is 2 hours and 20.4 minutes. Zerf calculates with the exact
value and rounds only what it shows. A full week therefore always asks for
exactly your weekly hours, here 11 hours and 42 minutes.

Up to 27 December 2026 Zerf rounded the target of every day to whole minutes.
For those days the lower of the two targets counts, so nobody has lost any
flextime through the change.

### What counts toward flextime actuals

- **Approved crediting entries:** hours count fully.
- **Submitted crediting entries:** hours do NOT count — they count once the week is approved.
- **Draft crediting entries:** hours do NOT count.
- **Non-crediting entries (all statuses):** hours do NOT count, regardless of approval status.

**Overtime overview tile:** The `Overtime overview` tile on the dashboard shows the approved balance only, with the date it is stated as of underneath. Hours you have filed but that are not approved yet are not part of that number; they are added when your approver approves the week.

Example flextime scenario:

- Your daily target: 8 hours
- Monday approved work entries (crediting): 7 hours → Flextime delta: −1 hour
- Monday team meeting (non-crediting): 1 hour → Does NOT affect flextime
- Monday total actual hours for flextime: 7 hours (only crediting counted)
- Your Monday flextime result: 7 − 8 = −1 hour

If your team meeting were crediting instead, the result would be: (7+1) − 8 = 0 hours flextime.

### The flextime account

Everything above describes the balance the app works out on its own, from the
hours you book against your daily targets. Some changes to a balance have no
hours behind them at all: the hours somebody brought along when they started, or
overtime that was paid out. Those are recorded on the person's **flextime
account** as separate entries.

Each entry has a date, a number of hours (positive adds, negative subtracts) and
an optional note. It changes the balance from its date onwards and leaves every
earlier day exactly as it was, so a correction made today can never rewrite what
last year's reports showed.

Only admins can add entries. Open **Settings → Users**, then the clock button on
the person's row. Any date from the person's start date onwards can be chosen,
including one still ahead: an overtime payout agreed for the end of next month
is written down when it is agreed and takes effect on that day, not before. A
date that has already passed takes effect right away — it does not wait for a
week to be approved.

**Entries are never deleted.** A wrong entry is cancelled instead: the opposite
amount is booked on the same date, so the balance returns to what it was while
both the mistake and its cancellation stay on the record. Deleting would move
every balance reported since that date with nothing left to show why, which is
exactly the problem this account replaces. An entry can be cancelled once, and a
cancellation cannot itself be cancelled.

Employees are not asked to do anything with this and get no extra screen. The
entry shows up where the balance is looked at: hovering that day in the flextime
chart names it, and the monthly timesheet PDF and CSV export list the total for
the period, so the closing balance always adds up.

People without a flextime account (assistants, and admins with time tracking
switched off) have no balance to correct, so the account view simply says so.

### Automatic break deduction

When the feature is enabled in Settings → Rules, Zerf automatically deducts a configured number of break minutes from a day's credited work once your **total work time for that day** exceeds a configured threshold. The threshold is exclusive: a day totalling exactly 6 hours of work does not trigger a 6-hour rule, only 6 hours and 1 minute or more does (matching German labor law, ArbZG §4, which requires a break only for a day's work of *more than* six hours in total).

**How much is deducted:**

- Work time is examined per day only; it does not carry over across midnight. Two entries with no gap between them (one ends exactly when the next begins) count as one uninterrupted stretch; overlapping entries are combined the same way.
- Up to two break tiers can be configured. Only the **highest applicable tier** fires for the day — the tiers are **not cumulative**.
  - Example: tier 1 = 6 h → 30 min; tier 2 = 9 h → 45 min. A day totalling 10 hours of work deducts 45 min, not 75 min.
- Any real gap you already leave between entries that day — a lunch break you simply didn't log as an entry, for instance — counts toward the requirement. If the gap already covers what the day requires, nothing more is deducted; if it falls short, only the difference is deducted from your credited hours.
  - Example: tier 1 = 6 h → 30 min; tier 2 = 9 h → 45 min. You book 08:00–14:00 and 14:30–18:00 (9.5 hours of work, with a 30-minute gap between the two entries). The day's total exceeds 9 hours, so 45 minutes of break are required; only 30 were taken, so 15 minutes are deducted from your credited hours.
- The deduction is applied to approved crediting time. It reduces credited hours in month reports, overtime, and the flextime balance.

**What is not affected:**

- Non-crediting and rejected entries don't count toward a day's work time.
- The deduction is not labeled or shown in reports, team overviews, or CSV exports. It reduces the total silently there.
- For the official flextime balance and reports, only approved entries are used in the deduction calculation. Draft and submitted entries do not affect the flextime account.

**Visual indicators on the time tracking page:**

The time tracking page applies the break deduction as a preview for all non-rejected entries (including drafts and submitted entries) so you can see the impact before approval. The daily total shown next to each day already includes this preview deduction. This preview matches the deduction that will be applied to the flextime balance once entries are approved.

- When your day's work is one uninterrupted stretch and a break threshold is crossed, the entry where the threshold is crossed displays a horizontal marker. Its vertical position reflects the exact moment within that entry when the threshold is exceeded, and its height is proportional to the deduction duration relative to the entry's length.

  Example: threshold 6 hours, deduction 30 minutes. An employee books 3 hours of core work followed immediately by 4 hours of training (7 hours total, no gap). The threshold is crossed 3 hours into the training entry. The marker appears at three-quarters from the top of the training entry, and its height corresponds to 30 minutes of the 4-hour entry (about 12.5 % of the block height).

- When your day's work is split by a gap and that gap doesn't cover what the day requires, a **"Break too short"** badge appears under the day's header instead, showing how many minutes you took versus how many are required. This lets you notice and, if you want to, log a longer break before submitting the week — rather than finding out only afterwards. A day whose gap already covers the requirement shows no badge.

**Configuration (Settings → Rules, section "Breaks"):**

| Setting | Description |
| --- | --- |
| Deduct breaks automatically | Switches the feature on or off. Switching it off clears the values below. |
| Break after more than (hours) | A day with more work than this needs a break (above 0, up to 24 h). A day with exactly this much work does not. |
| Break length (minutes) | How long that break is (1–480 min). |
| Longer break after more than (hours) | Optional second step. Must be higher than the first. Once a day has more work than this, the longer break applies instead of the first one. |
| Longer break (minutes) | The full length of the longer break (1–480 min), not what is added to the first one — enter 45, not 15, for a 45-minute break. |
| Refuse too much work in a row | Off by default. When on, a time entry is refused if creating it, or later changing its date, times or category, would leave more work in a row than the first step allows without a break. Entries booked before the option existed are not affected. See [Refusing too much work in a row](#refusing-too-much-work-in-a-row). |
| Shortest pause that counts as a break (minutes) | Shown while the option above is on. How long a pause must last to count as a break and end a stretch of work (1–480 min). Default: 15, the shortest part the Working Hours Act (ArbZG §4) allows a break to be split into. Switching off the break deduction resets it. |

### Refusing too much work in a row

The break deduction only checks the day's total, so it does not notice
work stretches that run past the break threshold before the break starts —
for example 07:45–14:00 followed by a 30-minute pause. Switching on **Refuse
too much work in a row** (Settings → Rules, section "Breaks") closes that gap:
a new time entry is refused if it would leave you with more work in a row than
**Break after more than (hours)** allows without a break.

- **What counts as a break:** a pause of at least the **Shortest pause that counts as a break**
  — 15 minutes unless your admin chose another length. A shorter pause does not
  interrupt the work around it — the work before and after it counts as one
  stretch, pause included. A length below 15 minutes accepts pauses the law does
  not count as a break; the admin is responsible for that choice.
- **The limit:** a stretch exactly as long as the threshold is still fine; one
  minute more is not.
- **What you see:** when you try to save such an entry, the dialog stays open
  and tells you how long the stretch would be and how long it may be. Nothing is
  saved. Leave a break of at least the length it names or shorten the entry,
  then save again.
- **When it is checked:** when you add an entry, and when you later change an
  entry's date, times or category — otherwise an entry could simply be stretched
  after it was saved. Changing only the comment is never checked. An admin's
  correction of an entry is checked the same way.
- **Only the stretch the entry belongs to counts.** A long stretch elsewhere on
  the same day does not stop you from adding or changing an entry that is
  separated from it by a break.
- **Entries booked before the option existed are not affected.** Entries that
  were already booked when Zerf was updated to include this option stay as they
  are: they can still be changed in any way, submitted and approved, even if
  they run longer than the threshold. Entries booked after that update are
  checked, also if the option was only switched on later.
- **Only work counts.** Entries in categories that do not count as work, and
  rejected entries, are not part of a stretch.
- Switching off the automatic break deduction switches this option off as
  well, because the break threshold is what the limit is measured by.

## Submission status indicator

The `Submissions` tile shows whether all weeks that are due have been submitted and approved.

- **Scope:** from your start date up to and including the last week that is due.
- **A week is due from its Friday.** By then the working week is effectively
  over and can be submitted. Before that the current week is shown as *still
  open*, not as missing.

### How completeness is determined

Zerf always looks at whole weeks, never at single days. You hand a week in as
one piece, so once it is submitted it counts as submitted everywhere — no
matter how many days you worked in it, and no matter how many working days per
week your contract has. It also does not matter whether you reached your weekly
target hours.

On which days of the week you booked makes no difference either.

A week is considered **complete** when:

- No entry anywhere in the week is still in draft state, and no rejected entry
  remains without an overlapping approved correction, **and**
- You handed the week in — submitting covers the whole week at once, so a week
  with a single booked day is submitted just as completely as one with five.
  (A week you booked nothing in counts as **not** handed in, unless there was
  nothing to hand in: every working day excused by an approved,
  cancellation-pending, or requested absence, a public holiday, or falling
  before your contract start date — a full-vacation week, for example. This
  applies to people with a fixed working-time contract; for assistants an empty
  week means nothing, see below.)

For assistants and users without weekly hours, a week they booked nothing in is
never missing. A week counts as incomplete for them only when something they
booked is still a draft, or a rejected entry has not been corrected. They still
submit their weeks and still need an approver's decision before their hours
count anywhere.

A week is considered **incomplete** when:

- Any entry anywhere in the week is still in draft state, or a rejected entry
  has not yet been closed by an overlapping approved correction,
  **or**
- You booked nothing at all in a week that still had working days to account
  for.

The same rule drives the Submissions tile, the month report, the team
report's submission column, the dashboard's Team submissions card, the monthly
submission reminder, and the scheduled timesheet PDF upload, so they give the
same answer about the same week. The payroll report asks a different question,
see [Payroll Report](#payroll-report).

A month is judged by the weeks that overlap it, each one from its Friday on.
That includes the week at the end of a month that reaches into the next one:
as soon as its Friday has come, its days in the old month are part of what that
month is missing. Only the month's own days count, so whatever you are still
booking in the new month never makes the old one look unfinished, and handing
in the last days of a month settles it even though the week itself runs on.

If you did not book the last days of the old month at all, handing in the rest
of the week settles the old month too: the week is submitted, and which of its
days you worked makes no difference. For example, the month ends on a Monday
you had no hours on, and you hand in Tuesday to Friday. It does not work the
other way round: handing in the last days of the old month early says nothing
about the first days of the new one, so the new month still waits for them.

### Important: non-crediting entries affect completeness

Non-crediting entries count toward the submission check just like crediting
entries. If you have a non-crediting entry in draft, your week remains
**incomplete** until you submit it.

**Example:**

- Monday–Friday: all crediting work entries submitted/approved
- Wednesday: one team meeting (non-crediting) still in draft
- Week status: **Incomplete** — Wednesday's draft blocks the whole week
- Once you submit Wednesday's meeting, the entire week becomes **Complete**
- Flextime calculation then includes Mon–Tue, Thu–Fri crediting entries only
  (the non-crediting meeting is not counted in flextime regardless)

States:

- `All submitted and approved` (green): every elapsed week has been submitted and all entries are approved (no pending approvals remaining).
- `All submitted (approvals pending)` (orange): every elapsed week has been submitted, but at least one entry is still waiting for approval.
- `Weeks missing` (orange): at least one elapsed week has missing or unfinished submissions.

## Leave accounts and carryover logic

Each absence category that uses a leave account has its own independent yearly
budget. Vacation remains one leave account; an organisation can add accounts
such as educational leave without mixing their balances.

### Balance cards

The Absences page and personal report show one card per leave account. Each
card contains the category, annual entitlement, carryover, already taken,
approved upcoming, requested, available amount, and any remaining carryover.
The team report has one compact taken/planned column per account.

| Field | Meaning |
| --- | --- |
| Annual entitlement | The user's entitlement for this account and selected year, after any start-date proration. |
| Carryover days | Unused days from the same account in previous years. |
| Carryover expiry | The account's own month and day on which carryover expires. |
| Already taken | Approved account days in the past or today. |
| Approved upcoming | Approved account days after today. |
| Requested | Requested and cancellation-pending account days. |
| Available | Days that can still be booked. Carryover counts only as far as working days are left before it expires. |

A week off costs at most the person's configured days per week, no matter how it
is split between the taken and planned columns.

### Entitlement, start year, and carryover

An account starts for a user in the later of the user's Zerf start year and the
account's internal start year. Before that year it has neither entitlement nor
carryover. This prevents a newly added category from creating historic
entitlements.

Within a valid year, entitlement uses the account's user-specific base value
or a yearly override. If the hire date, or otherwise the Zerf start date, falls
in that year, entitlement is pro-rated. Each account has its own carryover
chain and expiry date; changing an account's expiry affects newly calculated
balances immediately, including historic views.

Approved, requested, and cancellation-pending absences reduce the source
year's carryover. Rejected and cancelled absences have no balance effect. A
cancellation remains reserved until it is decided.

If an absence crosses New Year's Day, Zerf validates each affected year for
the same leave account. Days after an account's carryover expiry must fit into
the remaining annual entitlement.

Days left over from this year can be booked for next year before this year
ends. They are then spent: Zerf refuses to book the same days again in this
year. Withdraw the booking in the next year first if you want to use them now.

## Notifications

Notification titles, bodies, and email wording use the interface language that
is configured when Zerf creates the notification.

### Employee receives notifications when

- a week is approved or rejected (one notification per action, identifying the affected weeks),
- absence is approved or rejected,
- absence cancellation is approved or rejected,
- reopen request is approved or rejected,
- a monthly submission reminder is triggered on the configured deadline day (lists past weeks that are still not submitted),
- **every third day from the 1st**, for assistants who still hold unsubmitted
  days of the month that just ended (see [Month end](#month-end)),
- **every third day from the 1st**, if weeks of that month are still missing —
  only for people with a fixed working-time contract.

Assistants receive their own message on those same days whenever they still hold
a booking they have not handed in.

If an admin approves or rejects their own item, Zerf records the audit event
and sends an in-app-only notification (no email) back to the same user.

### Replying to an email

Some emails are the direct result of something a person did in Zerf. Zerf sends
them from its own sender address. If you reply, your reply goes to that person:

- An email about a decision on a week, an absence, an absence cancellation, or
  a reopen request: your reply goes to the approver or admin who decided.
- An email about a request to the approvers (a week handed in, an absence
  request, a reopen request): your reply goes to the employee who made it.
- The email with a temporary password after an admin set up your account or
  reset your password: your reply goes to that admin.

When an admin decides a reopen request, the approvers assigned to the employee
are told about it. A reply to that email goes to the admin.

All other emails come from Zerf itself. These are reminders, the payroll report,
technical alerts, and the password reset that you start yourself. They have no
reply address. They end with the note "Please do not reply! This email was sent
automatically by the system." In German it reads "Bitte nicht antworten! Diese
E-Mail wurde automatisch vom System versendet."

### Approver receives notifications when

- a week is submitted (one notification identifying the submitted weeks),
- an absence request is submitted (the notification and email include the
  employee's comment, if one was added),
- a reopen request is submitted,
- a weekly approval reminder is triggered (pending items awaiting review),
- **every third day from the 1st**, if people they approve have handed in days
  of the month that just ended that are still waiting for a decision (see
  [Month end](#month-end)).

### Exception: auto-approved submissions and reopen requests are silent

When a user has submission or reopen auto-approval enabled (see Team settings
below), the corresponding action is recorded in the audit log as usual, but
**no in-app notification and no email are sent to anyone** — neither the
requester nor their approvers. This is different from every other
auto-approval in Zerf (e.g. past-dated sick leave), which still notifies the
approver informationally; submission and reopen auto-approval are
intentionally silent end-to-end.

### Who gets notified

- Only explicitly assigned approvers receive approval notifications and reminders.
- If a user has multiple active approvers, each of them receives the same
	request notification.
- Admin notifications and reminders are sent based on explicit assignment.
- Inactive approvers are skipped.
- For admin-subject workflows, only admins can act on the request.

This also applies to reminder emails and in-app reminders: Zerf reminds the
users who are actually assigned, not all users with a privileged role.

### Pending approval notifications clear automatically

As soon as a request has been decided by any one approver (approved, rejected,
revoked, or the cancellation thereof) — or is otherwise removed from the
queue by the requester (withdrawn, or edited into auto-approval) — the
related notification is marked as read for every other approver in the same
instant. This applies to:

- week submissions for time entries,
- absence requests and absence cancellation requests (including an employee
  withdrawing a `requested` absence, and an edit that flips a future-dated
  sick request into auto-approval),
- reopen requests.

The notification row stays in each approver's notification history (and the
audit log keeps the full trail), but the item no longer shows up in the
unread badge or in the dashboard's "open requests" lists for anyone else. So
once a colleague has acted, you do not need to refresh or re-check whether
your action is still required.

Week submission notifications are tracked per week. If one submitted week is
approved or rejected while another week from the same person is still pending,
only the decided week's notification is marked read.

### Important: non-crediting entries trigger reminders too

Because non-crediting entries participate in the full approval workflow:

- **Submission reminders** go to employees who have ANY incomplete entries (crediting or non-crediting).
  - If you have unsubmitted crediting work and unsubmitted non-crediting meetings, you receive the reminder.
  - If you have only unsubmitted non-crediting entries, you still receive the reminder (to complete the workflow).

- **Approval reminders** go to approvers when there are submitted entries awaiting their decision.
  - Approvers see and must review both crediting and non-crediting entries.
  - Approval reminders are triggered by any submitted entry type.

Duplicate reminders are automatically suppressed — you will not receive the same reminder twice for the same day.

### Monthly submission reminder

On the configured submission deadline day each month, every active user with weekly hours > 0 (employees and team leads alike) receives one reminder (in-app, plus email if SMTP is enabled) listing the past weeks that are not fully submitted up to that day. The current week is excluded.

Assistants and users with weekly hours set to `0` get the same reminder on the same day, but it only lists weeks in which they booked something and have not handed it in yet: a draft, or a rejected entry that has not been corrected. A week they booked nothing in is never listed. This covers every past month, not just the last one. Until such a booking is handed in and approved, its hours count nowhere: they do not reach the payroll report, and that month's timesheet is not archived.

The reminder is sent directly to the affected user, not to their approvers. Duplicate reminders for the same user and deadline day are suppressed.

**What triggers the reminder:**
- Any required workday in a past week not covered by a submitted/approved entry or a requested, approved, or cancellation-pending absence.
- Days with only draft or unresolved rejected entries count as incomplete.
- Non-crediting entries fully participate: a day covered only by an unsubmitted non-crediting entry keeps the week incomplete.

### Choosing your notifications

Under **Account → Notifications** you choose which notifications you receive.
The table lists one row per notification type, with a checkbox for the app and
one for email. You only see the types that fit your role: everybody who records
time sees decisions on their own absences, weeks and edit requests, plus the
submission reminders. Team leads and admins also see the requests and reminders
about their team, for example automatically approved absences. Admins also see
the notice about a held-back payroll report.

Everything is switched on until you change it. A change is saved right away.
Emails about your account and password, and technical error alerts, cannot be
switched off here.

### Weekly approval reminder

Zerf can send a weekly reminder to approvers when submitted items are waiting
for review. The reminder lists every open item, grouped by person: a submitted
week, an absence request, a cancellation request or an edit request, each with
the week or the dates it covers. Comments are not included.

- Reminder day/time follows the configured app timezone.
- Recipients are explicit active assignees only.
- Duplicate reminders for the same day are suppressed.

**What triggers the reminder:**
- Any submitted (not approved/rejected) entries from any category type.
- Non-crediting entries are included: if an approver has pending non-crediting entries, the reminder is sent.

### Reminder toggles (admin)

Admins switch the reminders on or off in Settings → Email, section
"Reminders":

- **Remind people of weeks not handed in**
- **Remind approvers of open requests**

Each box switches the whole reminder, in the app and by email. While **Send
emails** is off, reminders still appear in the app, so the boxes work then too.

### System error notifications (admin)

When a technical failure occurs — such as a database backup failure, a Nextcloud upload error, an email that cannot be delivered, or any error logged by the application — admins can be alerted. This is **opt-in per admin**: only admins whose profile has **"Receives notifications about technical system errors"** enabled are notified. The option is off by default and is set when creating or editing an admin user (it appears only for the Admin role).

- Opted-in admins receive both a **pinned** in-app notification (highlighted at the top of the notification panel) **and an email**.
- Every error in the System Log is reported this way, except problems with delivering these notifications themselves. Warnings are not reported: anything that keeps Zerf from doing its job is recorded as an error.
- If no admin has opted in, technical errors are still recorded in the System Log but no one is notified — enable the option for at least one admin to receive alerts.
- Each failure class produces **at most one active notification** per admin. If the notification is dismissed and the failure recurs, it is raised again.
- **Undeliverable emails are reported once, after the last attempt.** Zerf sends every email right away. If the email server cannot be reached or refuses it, Zerf tries again after 5 minutes, then after 15 minutes, 1 hour, 4 hours and 12 hours. If the server accepts the message at any of these tries, nobody is notified. If the last try fails too (about 17 hours after the first), the notification names the recipient, the subject and the reason the server gave. Zerf does not send that email again afterwards.
- If the email server is still down when the last try fails, the notification appears in the app anyway. The alert email is sent like any other email, so it is also tried again for several hours. An alert email that fails for good is not reported a second time.
- If no email server (SMTP) is configured, the in-app notification is still created and the missing email is noted in the System Log; no delivery is retried endlessly.
- **Backup and upload failure notifications are automatically resolved** when the next cycle succeeds. You do not need to dismiss them manually after fixing the underlying problem; the notification disappears on the next successful backup or upload.

### Notification timestamp display

Dates shown to users are rendered in the configured app timezone so users see
consistent local business time. Emails end with the link to the application
(when a public URL is configured); they carry no creation timestamp.

## Important edge case: sick leave with existing time entries

If approved absence overlaps a day with recorded work:

- daily target becomes `0`,
- existing time entries still count as actual worked hours.

Result: the day can produce a positive flextime delta.

This is intentional. It supports cases like partial sick days where someone worked part of the day.

The same mechanics apply to public holidays: logging time on a holiday is
allowed (someone may work or be on call that day). The daily target stays
`0`, so any logged hours become a pure flextime gain, exactly like the
sick-day case above.

## Approval structure examples

### Role organigram

```mermaid
flowchart TD
	Admin[Admin]
	LeadB[Approver team lead]
	LeadA[Team lead]

	subgraph TeamGroup[Operational team]
		E1[Employee 1]
		E2[Employee 2]
		EN[Employee n]
	end

	LeadA -->|approver for| E1
	LeadA -->|approver for| E2
	LeadA -->|approver for| EN
	LeadB -->|approver for| LeadA

	Admin -->|manages platform and users| LeadB
	Admin -->|can be explicitly assigned as approver| LeadA
```

### Example approval flow

```mermaid
flowchart LR
	Employee[Employee submits request]
	Lead1[Assigned team lead 1]
	Lead2[Assigned team lead 2]
	LeadApprover[Approver team lead]
	Approved[Approved]
	Rejected[Rejected]
	LeadOwn[Team lead submits own request]

	Employee -->|any assigned active approver can review| Lead1
	Employee --> Lead2
	Lead1 -->|approve| Approved
	Lead1 -->|reject| Rejected
	Lead2 -->|approve| Approved
	Lead2 -->|reject| Rejected

	LeadOwn -->|admin-subject requests require admin reviewers| LeadApprover
	LeadApprover -->|approve| Approved
	LeadApprover -->|reject| Rejected
```

### What explicit assignment means

When an approver is assigned to a user:

- that approver receives the user's approval-related notifications,
- that approver can review the user's submitted requests,
- the user appears in that approver's visible team scope,
- the assignment must point to an active user.

When no approver is assigned:

- no approver notification route exists,
- no review queue entry is created for that relationship,
- non-admin users should be configured with at least one approver.

For admins, the assignment list matters for notifications. If an admin is
not explicitly assigned, they will not receive approval reminders or request
notifications just because they are an admin.

## Reporting behavior (important)

Zerf distinguishes between workflow coverage and work-credit math.

### Reports page layout

- Employees without team-report access see a single report: their own balance,
  vacation, absences, category breakdown, entries, and flextime chart.
- The entries table includes a **Comment** column showing any note attached to
  an entry. Long comments are shortened with an ellipsis; hover over one to read
  the full text. Entries without a comment show a dash.
- Rows whose hours are not final yet are shown in grey: entries still in draft,
  and entries that have been submitted but not approved. Rejected entries are
  not listed; they count nowhere until they are corrected.
- The **Logged** tile shows every hour booked on work categories in the shown
  period, drafts and hours still waiting for approval included, after any
  automatic break. Rejected entries do not count. Below it is the target of the
  same days: for a finished period the whole target, for a period that runs up
  to today the target so far. People without weekly hours see their hours
  alone.
- Under the heading, **Weekly hours** names the hours the shown period was
  worked under. If they changed during the period, each part is listed with the
  date it started.
- Next to **Logged** a **Submissions** tile shows how many weeks of the shown
  period you have handed in, for example *3 of 4 weeks*. Weeks are counted
  whole: a week that reaches beyond the start or the end of the period is
  counted completely, and it makes no difference on how many days of it you
  booked. In a month view only that month's own days decide — hand in the last
  days of the month and the week counts, whatever you book afterwards. If you
  booked nothing on those last days, the week counts once you hand in its days
  in the new month. A freely chosen range judges its boundary weeks as whole
  weeks. Weeks in which you had
  nothing to hand in are not counted. For example, a month that begins on a
  Saturday does not count its first weekend as a week. The same goes for a week
  in which public holidays and absences cover all your working days. A week in
  which you booked something always counts. If nothing in the period had to be
  handed in, the tile is not shown. The week you are
  currently working joins the count on its Friday. You can submit it earlier,
  as soon as you know you will not book anything else in it. Missing weeks are
  always named first; the note about the current week only appears when
  nothing else is missing, and not at all in a week in which public holidays and
  absences cover all your working days. The tile is not shown for assistants or for users
  without weekly hours, who have no submission duty.
- Team leads and admins additionally see an **Employee** / **Team** switch at
  the top of the page. The Employee tab shows one person's report at a time
  (with a dropdown to pick who); the Team tab shows the whole team side by
  side: a per-person balance table, a category breakdown across everyone, and
  team absences.
- A single toolbar above the report controls both tabs: pick a month with the
  ◀ / ▶ arrows, or switch to **Custom range** to pick any from/to date span
  (useful for a quarter, or for looking ahead at planned absences beyond the
  current month) — up to one year at a time. Switching tabs keeps the
  selected person and period.
- Everything loads automatically as soon as you change the employee or the
  period — there is no separate "Show" button.
- **CSV** and **PDF** export buttons in the toolbar export exactly what is
  currently on screen: the selected employee and period on the Employee tab,
  or a combined PDF for the whole team on the Team tab. If part of the data
  cannot be loaded, no file is saved and the page shows an error.
- Absences look forward: picking a custom range that extends into the future
  still shows planned/approved time off in that range. Worked hours, flextime,
  and exports never include future days — a period entirely in the future
  shows a note instead of empty balance figures.

### Month and overtime/flextime math

- Work-credit calculations use only entries that count as work and match the
	relevant status rules (for example approved for actuals).
- Non-crediting entries remain visible in workflow but do not inflate worked
	hour balances.
- The flextime balance always runs up to the end of the last fully approved
	week. That date is shown next to the balance everywhere it appears
	(dashboard, reports, team overview, balance chart, CSV/PDF exports), so two
	people's balances can be read for the date each one actually refers to. For a
	period that ended before that week, the date is the last day of the period.
- Flextime balance charts mark absences, public holidays, and weekends with
	colored background bars so non-working days are visible in the timeline.
	Days after the balance date are still drawn on the axis, but they add
	nothing, so the curve runs flat there.

### Category breakdown reports

- Category breakdowns show all booked non-rejected time entries in scope (not only
	crediting categories).
- This gives a complete operational view of what was booked by category.
- Employees see their own breakdown. Leads and admins can view a team aggregate
  for active time-tracking users in their reporting scope.

### Team report scope

- Admins can see all active users who track time.
- Non-admin leads see themselves plus explicitly assigned direct reports.
- Non-admin leads do not see admin subjects in lead-scoped team reporting.
- Personal report endpoints (month, range, CSV export, categories, overtime,
	flextime) are available only for active users who track time. Pure-admin
	accounts and inactive users do not have reportable personal datasets.

## Admin checklist for a correct setup

Use this checklist after initial deployment or major configuration changes.

1. Set app timezone in settings (Settings → General).
2. Assign explicit active approvers for all non-admin users.
3. Review the two reminders (Settings → Email).
4. Confirm holiday data is loaded for current/next year.
5. Validate one end-to-end flow:
	 employee submits week -> approver receives notification -> approver reviews.

If one step is missing (especially explicit approver assignment), approval
notifications and pending queues will not behave as expected.

## FAQ

### Why can my approver not see my entries?

Your week is likely still in `Draft`. Approvers only review after `Submit Week`.

### Why was my absence rejected even though dates were valid?

Common reasons:

- range contains no effective workday,
- non-sick absence overlaps existing time entries. The request itself is
  accepted, but the approver is blocked from approving it until the
  conflicting entries are removed or rejected.

### Why does my flextime increase on a sick day?

Because approved absence sets target to `0`, and recorded work still counts as actual time.

### Why does submission status show missing weeks even though current week is in progress?

It does not count the current week as missing before its Friday. A week only
counts as missing once its Friday has come and it is still not submitted. If
the tile shows missing weeks, an earlier week is still open.

### Why don't the hours I booked this week change my flextime balance?

The balance only counts weeks your approver has already approved. Hours in the
current week — and in any earlier week still waiting for approval — are not in
it yet; they are added as soon as that week is approved. The upside is that a
week you have not booked yet does not count against you either: the balance
simply stops at the date shown under it instead of showing a deficit for days
nobody has looked at yet. Your entries still appear in the time entry list and
in the monthly logged-hours tile the whole time.

---

## Employee workflow reference

This section documents every action an employee can perform, with the exact
rules enforced by the system.

### Recording time entries

**Create a time entry**

A time entry requires a date, a start time, an end time, and a category. The
following rules apply:

- The date must be today or in the past (future dates are not allowed).
- The date must be on or after your employment start date.
- End time must be later than start time.
- When the date is today, end time must not be in the future.
- The time range must not overlap with any existing non-rejected entry on the
  same day.
- The day must not be covered by a non-sick absence that is approved,
  pending cancellation, or still awaiting approval. Sick-like (auto-approve)
  absences do not block time entry creation; all other absence types do.
- If your admin has switched on the option to forbid too much work in a row,
  the entry must not leave you with more work in a row than the break
  threshold allows. See [Refusing too much work in a row](#refusing-too-much-work-in-a-row).

There is intentionally **no maximum number of hours per day** and no limit on
the length of a single entry, apart from that optional rule about work in a
row. Zerf records whatever hours were actually worked — long or on-call days
are legitimate, and assistants (see the Roles section above) have no target to
measure against anyway.

A new entry is always created in draft status.

**Edit a time entry**

Only `draft` entries can be edited directly. Submitted, approved, or rejected
entries are part of a locked week — to change them you must first reopen the
whole week via a reopen request (see below). The same validation rules as
creation apply.

**Delete a time entry**

Only `draft` entries can be deleted. Submitted, approved, or rejected entries
cannot be deleted directly; use a reopen request to make them editable first.

### Submitting a week

`Submit Week` transitions a set of draft entries to `submitted` so that
approvers can review them.

Rules:

- Only your own draft entries are submitted; entries in another status are skipped.
- Once submitted, entries are locked for direct editing.

After submission, all your explicitly assigned approvers receive a notification
identifying the submitted weeks by their week labels.

**Auto-approval:** If your team lead or admin has enabled auto-approval of
submissions for you (Settings → Auto-approval → "Weeks"), submitted
weeks skip the approval queue entirely and go straight to `approved`. This is
silent by design: neither you nor your approvers receive any notification or
email about it.

### Requesting a week reopen

`Request edit` (a "reopen request") is the only way to amend a week after
submission. There is no per-entry change-request workflow — the week is the
unit of approval.

Rules:

- The week must contain at least one submitted, approved, or rejected entry.
  A week that is entirely draft is already editable and cannot be reopened.
- You cannot submit a second reopen request for the same week while one is
  still pending.

**Submitted but not yet approved:** If all reopenable entries in the week are
still waiting for approval as `submitted`, `Request edit`
reopens the week immediately. The submitted entries are reset to `draft`, the
obsolete submission approval is removed from the approver queue, and no separate
edit request is shown to approvers. If the same week already contains approved
or still-unresolved rejected entries and also still has submitted entries
awaiting approval, finish or reopen the pending submission first; Zerf will not
create a parallel edit request for that mixed state.

**Auto-approval:** If your team lead or admin has enabled auto-approval for your
reopen requests, the reopen takes effect immediately without requiring approval.
This is silent by design: neither you nor your approvers receive any
notification or email about it.

**Manual approval path:** If the week has no submitted entries left and reopen
auto-approval is not enabled for you, the request enters `pending` status and
all your assigned approvers are notified.

When a reopen is executed (either path), submitted and approved entries are
reset to `draft`. Rejected entries are also reset when they have not already
been replaced by a submitted or approved entry on the same day. You can then
edit and resubmit the week.

### Absences: creating

**Allowed absence kinds:**
Vacation, sick leave, training, special leave, unpaid leave, general absence, and flextime reduction.

**Rules that apply to all kinds:**

- End date must be on or after start date.
- The range must not exceed one year.
- The range must include at least one of your working days that is not a
  public holiday. A request covering only days you do not work, or only public
  holidays, is not valid.
- Start date must be on or after your employment start date.
- Comment, if provided, must not exceed 2000 characters.

**Additional rules for leave-account categories:**

- The balance of the selected leave account is validated for every year
  covered by the request. Insufficient balance blocks the request.

**Additional rules for sick leave:**

- Start date cannot be more than 30 days before today.
- If the start date is today or earlier: sick leave is **auto-approved** immediately.
  Your approvers receive an informational notice, in-app and by email (not an action request).
- If the start date is in the future: sick leave requires approval like any other absence.
- If the category is marked for it by your admin, the dialog also shows
  whether an eAU is required — see [Medical certificate (eAU)
  requirement](#medical-certificate-eau-requirement).

**Overlap and time-entry conflict:**

- Any absence overlapping another existing absence is rejected.
- A non-sick absence (vacation, training, etc.) that overlaps days with
  existing time entries can still be *requested*. The conflict is checked at
  **approval** time, not at creation. The approver cannot approve it until the
  conflicting entries are removed or rejected (see [Overlap
  rules](#overlap-rules)). Once the request is pending, creating *new* time
  entries on the covered days is blocked so the conflict cannot get worse.
- Sick leave overlapping existing time entries is allowed. The daily target
  becomes 0 for covered workdays, but the existing entries still count as
  worked hours.

After creation, assigned approvers receive a notification if the absence
entered `requested` status.

### Absences: editing a pending absence

Only absences in `requested` status can be edited. Approved absences cannot be
edited; cancel and re-request instead.

- The absence kind cannot be changed to or from `sick`.
- All creation validation rules apply to the updated values.

If the updated absence remains in `requested` status, approvers are notified
of the change. If it transitions to `approved` (sick leave with start_date
today or earlier), approvers receive an auto-approval notice.

### Absences: cancelling

The cancellation path depends on the current absence status:

| Current status | Action | Effect |
| --- | --- | --- |
| `requested` | Cancel | Immediate: status becomes `cancelled`. Approvers notified that request was withdrawn. No approval needed. |
| `approved` | Cancel | Deferred: status becomes `cancellation_pending`. Approvers notified to review the cancellation. Budget still reserved. |

Only `requested` and `approved` absences can be cancelled. Already cancelled,
rejected, or cancellation-pending absences cannot be cancelled again.

### Leave accounts

Your leave-account balances are visible in the leave overview. There is one
card for every account available to you. The balance fields are:

- **Annual entitlement**: configured leave days for the year, pro-rated if you
  started during the year.
- **Carryover days**: unused days from the same account carried over from the
  previous year (never below zero).
- **Carryover expiry**: date after which that account's carryover is no longer
  usable.
- **Carryover remaining**: carryover days you can still use. Every day on or
  before the expiry date uses carryover first — days booked for the future
  and requested days included, not only days already taken.
- **Already taken**: approved account days that are today or in the past.
- **Approved upcoming**: approved account days that are in the future.
- **Requested**: days in `requested` or `cancellation_pending` status.
  Budget is still reserved.
- **Available**: days you can still book: the annual entitlement plus the
  carryover remaining, minus the days already booked against the entitlement.
  Carryover counts only as far as there are working days left before it
  expires. If it expires on 1 January, it adds nothing, because that day is a
  public holiday.

A calendar week off never costs more than your configured days per week, however
the days are split across these fields. If you work three days a week and take a
Monday-to-Friday holiday, it costs three days — even when today falls in the
middle of it, so part of the week shows under "already taken" and the rest under
"approved upcoming".

The same holds when one week contains more than one booking. Two separate
requests inside one calendar week still cost that week's days once between them,
not once each, so the day counts shown in your absence list and in the reports
always add up to what the balance says. The first booking in the week keeps its
own days and a later one in the same week costs only what is left.

Cross-year requests are validated per year: days in year Y consume that
account's budget for Y, while days in year Y+1 consume its budget for Y+1.

---

## Team lead workflow reference

Team leads (role `team_lead`) and admins both have lead privileges. Unless
otherwise noted, all lead actions below apply to both roles.

### Scope of lead authority

Non-admin team leads can only act on users who are explicitly assigned to them.
This applies to:

- Viewing the team list
- Reviewing time entries, absences, and reopen requests
- Team reporting

Admin users can see and act on all users.

**Self-review restriction:** Non-admin leads cannot approve or reject their
own time entries, absences, or reopen requests. Their own submitted entries
are not shown in the Dashboard approval queue. Admins may approve or reject
their own items, and their own submitted entries appear in the queue like
any other user's.

**Admin-subject rule:** Non-admin leads cannot act on items submitted by admin
users. Admin-subject requests require an admin reviewer.

### Reviewing time entries (week level)

Approve or reject submitted time entries. All approval and rejection operates
at the week level. The week is the primary reviewable unit; individual entries
within a week are handled in the background.

- For approve: only submitted entries for users within your scope are changed.
  Entries outside your scope or in a different status are skipped.
- For reject: a rejection reason is required. The reason applies to all rejected
  entries in the batch.
- Non-admin leads cannot approve or reject their own entries. Admins may approve
  their own entries.
- Non-admin leads can only act on their direct reports' entries.
- Employees receive one notification per approval or rejection, identifying
  the affected weeks. Admins who review their own entries receive an in-app
  notification only (no email).
- Entries from users with submission auto-approval enabled never reach this
  queue — they are approved at submission time, silently (see [Team settings:
  submission policy](#team-settings-submission-policy)).
- When you open a pending week, the review dialog offers a `View in report`
  button. It takes you straight to that employee's detailed report for exactly
  that week, so you can inspect every entry — including any comments the
  employee added — before approving or rejecting.
- The hours shown on a pending week are what approving it will actually add. If
  a day already holds approved hours and more are handed in for it later, the
  automatic break is worked out over the whole day, so the new hours can credit
  less than they show on their own rows.

### Reviewing an absence

Approve or reject an absence in `requested` status.

- You must be a team lead or admin.
- Non-admin leads can only act on direct reports' absences.
- Non-admin leads cannot approve/reject their own absence.
- Only `requested` absences can be approved or rejected.
- Rejection requires a reason (non-empty, max 2000 characters).

**Leave-account re-validation at approval time:** When approving an absence
booked against a leave account, the system re-validates that account's balance
against the employee's current entitlement. If another absence in the same
account was approved in the meantime and exhausted the budget, approval is
blocked. The same applies if the days are needed for absences the employee has
already booked in the following year.

**Time-entry conflict check at approval:** For non-sick absences, the system
re-checks that no time entries exist on the covered days at approval time. If
entries were created after the request was submitted, the approval is blocked.

### Reviewing an absence cancellation

Approve or reject a `cancellation_pending` absence.

- You must be a team lead or admin.
- Non-admin leads can only act on direct reports' absences.
- Non-admin leads cannot act on their own absence.
- Only `cancellation_pending` absences can have their cancellation reviewed.

| Decision | Result | Employee notification |
| --- | --- | --- |
| Approve cancellation | Absence status → `cancelled`. Budget released. | Yes (unless self-action by admin) |
| Reject cancellation | Absence status → `approved` (restored). Budget still consumed. | Yes (unless self-action by admin) |

### Reviewing a reopen request

Approve or reject a `pending` reopen request.

- You must be a team lead or admin.
- Non-admin leads can only act if explicitly assigned as approver for the
  requesting user.
- Non-admin leads cannot approve or reject their own reopen request.
- Only pending reopen requests can be reviewed.
- A rejection reason is required for rejection.

On approval: the reopen is executed atomically. Submitted and approved entries,
plus rejected entries that still need correction, are reset to `draft`. Rejected
entries already closed by a correction stay as history. The employee receives a
notification.

On rejection: the week remains unchanged. The employee receives a rejection
notification with the reason.

Auto-approved reopen requests (see below) never reach this review queue — the
reopen already happened at request time, silently.

### Team settings: reopen policy

Team leads and admins find these settings under Settings → Auto-approval. The
page lists each person once, with two boxes: **Weeks** (see the submission
policy below) and **Edit requests** (this section). A box is saved the moment
it is ticked or unticked.

Team leads can enable or disable auto-approval of reopen requests for their
direct reports. They only see users for whom they are assigned as approver.
Admins can see and set it for any user (including themselves).

Non-admin team leads cannot modify their own reopen policy — only their own
approver (a higher lead or admin) may grant them auto-approval. This prevents
a lead from bypassing their own approval chain.

- When enabled: that user's future reopen requests are auto-approved immediately.
- When disabled: reopen requests require manual approval.
- Changes are recorded in the audit log.
- Auto-approval is silent: no notification or email is sent to the requester
  or to their approvers (see [Notifications](#notifications)).

### Team settings: submission policy

Team leads can enable or disable auto-approval of timesheet submissions for
their direct reports. They only see users for whom they are assigned as
approver. Admins can see and set it for any user (including themselves).
This is an independent setting from the reopen policy above — a user can have
either, both, or neither enabled.

The same self-service restriction applies: non-admin team leads cannot modify
their own submission policy.

- When enabled: that user's submitted weeks skip the `submitted` status and go
  straight to `approved`. The system records the user themselves as reviewer.
- When disabled (default): submissions require manual approval as usual.
- Changes are recorded in the audit log.
- Auto-approval is silent: no notification or email is sent to the requester
  or to their approvers (see [Notifications](#notifications)).

### Viewing team reports

Team leads can access team-scoped reports covering their direct reports plus
themselves.

- The team table and the category breakdown list the same people in the same
  order: employees and team leads first, then assistants, then admins, each
  group by last name. People whose contract starts after the shown month are
  not listed yet.
- **All weeks submitted** says *Yes* when every week that is due so far has
  been handed in. For assistants and people without weekly hours it says *Yes*
  when everything they booked has been handed in; a week they booked nothing in
  is never missing. A week is due from its Friday.
- The **Monthly diff** column shows how the flextime balance moved in the
  month, and it counts the same weeks the balance does: only fully approved
  weeks. A week that is still being worked or waits for approval is not in it,
  so it never appears as missing time.
- For a month that has not begun yet, the balance shows where it stands now:
  nothing in that month can have changed it yet.
- Report date ranges are validated: from must be ≤ to, and the date span must
  not exceed 366 days.
- Non-admin leads see only users explicitly assigned to them (plus themselves).
  Admin users are not visible in non-admin lead team reports.
- Admins see all active users who track time.
- The timesheet export can produce a single combined PDF for the whole team
  (rather than one user at a time). Its per-user sections are ordered by role
  — team leads, then employees, then assistants, then admins — and
  alphabetically within each role, matching the on-screen user lists. People
  whose contract starts after the exported period are left out, as in the team
  table.
- The PDF table and the CSV export show every non-rejected entry with a
  **Status** column (Draft, Submitted, or Approved) so you can see which entries
  are included in the **Total (approved)** row at the bottom. The Total counts only approved,
  work-crediting entries after automatic break deduction — entries that are
  still draft or submitted, or belong to a non-crediting category, appear in
  the Duration column but are not counted in the Total.

### Scoped assistant user management (optional)

An admin can tick **Team leads may create their own assistants** at the top of
Settings → Users (see [System settings](#system-settings)). This is off by
default. The box is saved the moment it is ticked.

When enabled, every non-admin team lead gets an additional **Users** page under
Settings, scoped strictly to their own assigned users:

- The list shows everyone assigned to the lead as approver, plus the lead
  themselves — including archived direct reports (unlike every other
  lead-facing list, which only shows active team members; this is needed so a
  lead can find and restore an assistant they previously archived). For
  anyone who is **not** an "Assistant" (including the lead's own row), only
  the name is shown; no other field is sent by the server, and no action is
  available.
- Only users with role "Assistant" who are assigned to the lead can be viewed
  in detail, edited, archived, or restored.
- There is no delete action here. A team lead can never delete a user — only
  an admin can, via the regular Users page.
- The **Add User** button only lets the lead create a new "Assistant" user.
  The role field is fixed and cannot be changed, and the new user's approver is
  always the creating lead — no other role or approver can be chosen. The new
  assistant can use every active category. An admin can restrict that later, see
  [Managing categories](#managing-categories).
- Admins are unaffected: they continue to use the full Users page and can
  create, manage, or delete users with any role, as described under [Admin
  workflow reference](#admin-workflow-reference).

This is enforced by the backend, not just hidden in the UI: every action a
non-admin lead can perform here is re-validated against the assigned-assistant
scope on the server, regardless of what the client sends (see [Security and
access control](#security-and-access-control)).

---

## Admin workflow reference

Admins have all team lead privileges plus exclusive access to user management,
system settings, and sensitive operations.

### Reading the audit log

- Audit rows are shown in a human-readable format (for example names, date
  ranges, category names, or setting keys) instead of raw field dumps.
- Submitting, approving, or rejecting a week each appear as a single row,
  because that is how a week is actually decided — one row names the week,
  how many day entries it covers, and (for a rejection) the reason. Clicking
  it opens every day entry the decision covered, with its time range,
  category, and comment. Adding, editing, or deleting a single day entry
  shows up as its own separate row instead, since that is an individual
  action, not a week-level decision.
- If the acting user has since been deleted, the actor column shows a
  placeholder instead of a name. The audit record itself is preserved.
- Entries are listed newest first, 100 per page. Use the pager below the list
  to move between pages.
- Click an entry to see its details in a popup.

### Reading the system log

Settings > System Log shows warnings and errors that occurred while the
application was running — for example a failed email delivery or an
unreachable holiday service. It helps admins understand why something did not
work without needing access to the server.

- Only warnings and errors are collected; routine activity is not logged here.
- An **error** means that something did not work, for example an upload, a
  reminder run or an email. Admins who opted in to technical error
  notifications are alerted about errors (see
  [System error notifications](#system-error-notifications-admin)).
- A **warning** is a note where Zerf still did its job, for example a login
  attempt while the account is locked. Warnings never send a notification.
- Entries are listed newest first, 100 per page. Long messages are shortened
  in the list — click an entry to see the full message with its context in a
  popup.
- The log keeps at most 1000 entries, and entries are removed after one year.
  Older entries are deleted automatically.
- A failed attempt to deliver an email is listed as a warning, because Zerf
  tries again later. If the last attempt fails too, it is listed as an error
  and admins who opted in are notified. One email causes at most six entries,
  so one address that keeps being refused cannot fill the log.

### Creating a user

Creating a user requires admin role.

Required information:

- Role (employee, assistant, team lead, or admin)
- Email address (must be unique)
- First and last name (the combination must be unique)
- Weekly hours and the weekdays this person works (see
  [Working days](#working-days))
- Leave-account entitlements and the current and next year's account overrides
  (see [Managing leave accounts](#managing-leave-accounts))
- Employment start date

Role-specific rules:

- Assistants must have zero weekly hours and no flextime hours brought along.
  The corresponding fields are hidden in the form.
- When the assistant role is selected, leave-account entitlements are reset to
  0. This is intentional: under German law, Minijob (assistant) leave
  entitlement is derived from the number of days actually worked, which varies
  per person and per year. Enter the correct entitlement for each account and
  year manually.

Optional: **flextime hours brought along** — hours the person had already built
up before they existed in Zerf. Enter them in hours; a negative value means they
start with a shortfall. This is asked only once, while the account is being
created, and only for people who will actually track time. It is booked as the
first entry on their flextime account, dated on their start date, and can be
corrected later on that account (see [The flextime
account](#the-flextime-account)) — never by editing the user again.

Optional: a hire date — the date the person actually joined the company, if it
differs from their start date in Zerf. This matters when introducing Zerf to an
existing team: someone who already worked the full year before adopting Zerf
should see their full account entitlement, not one pro-rated from the day they
started using Zerf. Set the hire date to their real employment start, and each
account entitlement is pro-rated from that date instead. Leave it empty to
pro-rate from the start date, which is correct when employment and Zerf usage
begin on the same day.

Optional: one or more approvers to assign to the new user.

Optional (admin role only): **Receives notifications about technical system
errors**. When enabled, this admin is alerted — in the app and by email —
whenever a technical error occurs (see
[System error notifications](#system-error-notifications-admin)). It is off by
default and only appears when the Admin role is selected; the same option is
available later when editing the admin.

Optional: which time categories and absence categories the new user can use.
The creation form shows both lists pre-checked (every existing category
enabled, the default), so deselecting one is the only action needed to
restrict it. See [Managing categories](#managing-categories) for how access
is adjusted later, after the user already exists.

A temporary password is generated automatically. The user must change it on
first login. A registration email with the temporary password is sent if
email delivery is configured.

After creation, assign at least one active approver for non-admin users so that
approval routing works.

### Working days

Every employee, team lead and time-tracking admin has a set of working days:
the weekdays their contract places work on. Tick them in the user form. Monday
to Friday is the default, and any combination of those five days is allowed.

What the working days decide:

- **Target hours.** The weekly hours are spread evenly over the working days.
  Someone on 32 hours over four days owes eight hours on each of them.
- **Leave.** One day off costs one leave day, and only on a working day. A
  request that runs from Monday to Friday costs a Tuesday-to-Friday contract
  four days, not five.
- **Public holidays.** A holiday only gives something back when it falls on a
  working day. A holiday on a day this person never works changes nothing.
- **Overtime.** Hours booked on a day that is not a working day count as
  overtime in full, because no target was expected there.

Changing someone's working days does not rewrite their past. The new days
apply from the date you choose; every week before that keeps the days it was
worked under. See [Changing the weekly hours or working
days](#changing-the-weekly-hours-or-working-days).

Assistants have no working days and no target hours. They are paid for the
hours they are present.

### Changing the weekly hours or working days

A contract can change after the start date, for example from 20 to 30 hours a
week, or from five to four working days. Open the user, enter the new weekly
hours or tick the new working days, and choose **Changes apply from**. The date
applies to both. It can be today or earlier, but not before the start date and
not in the future.

- Weeks before that date keep the hours and working days they were worked
  with. Nothing before it is recalculated.
- From that date on, the daily target, the flextime balance and the leave days
  an absence costs follow the new hours and days.
- Booked times and absences are never changed. Only the target they are
  compared with changes.
- If the person had no target before, for example as an assistant, the weeks
  before the date keep no target. Hours booked in those weeks stay visible in
  the reports, but they do not count towards the flextime balance. An empty week
  from that time does not count as missing.
- If a later change is already on record, the new one replaces it. From the
  chosen date on, what you saved applies.
- Saving the form without changing the hours or days leaves the history as it
  is.
- The form shows a **Weekly hours history** once there has been a change, so
  you can see which hours applied from when.
- If you entered wrong hours, save again with the same date and the right
  hours. This replaces that change.

### Updating a user

Only provided fields are changed when updating a user. The same rules as
creation apply to each field.

**Guards to prevent accidental lockout:**

- An admin cannot set their own role to a non-admin value.
- Removing admin rights from a user requires at least one other active admin
  to remain after the change (the last active admin can never be demoted).
- A user who still has *active* direct reports assigned cannot have their role
  changed to a non-approver role. Reassign those users first. Archived
  dependents (which keep their approver link for restore purposes) do not
  count toward this guard.
- A user who is the sole approver for *active* admin users cannot be
  downgraded to a role that cannot approve admin-subject requests.

When a user's role is changed, they are signed out immediately.

### Archiving a user

When a user has historical data (time entries, absences, payroll declarations,
or requests), the system blocks permanent deletion and requires archiving
instead. Archiving is a soft removal that preserves all history while
preventing the user from logging in and hiding them from active lists.

**Location:** Settings > Users > select a user > Archive.

What archiving does:

- The user can no longer log in; any active sessions end immediately.
- The user disappears from the normal user list, approver pickers, team
  reports, and dashboards.
- All historical time entries, approved absences, and audit records are kept.
- Time entries still waiting for approval (`submitted`) are reverted to
  `draft` so they leave every approval queue and stop triggering approval
  reminders. Approved and rejected entries are untouched.
- All pending absence requests and pending reopen requests owned by the user
  are auto-rejected with the reason "User account archived."
- Already-approved absences (including future ones) are preserved.

Guards:

- Cannot archive yourself.
- Cannot archive the last active admin.
- If the user is currently listed as an approver for any active users, you
  must provide a replacement approver for each of those users in the same
  request. The archive is rejected unless every dependent user has a valid
  replacement assigned.

**Viewing archived users:** Settings > Users. The archived accounts are shown
in a separate "Archived Users" list below the active users on the same page.
Each row shows the user's name, role, and the date they were archived.

### Restoring an archived user

Restore brings an archived user back as an active account.

**Location:** Settings > Users > Archived Users list > select a user > Restore.

Restore behavior:

- The user becomes active again and can log in with their previous password.
  They have to set a new one at the first login.
- Approver assignments must be provided as part of the restore request; the
  user will have no approvers until they are set here.
- Optionally, a new start date can be supplied. This resets the start date
  used for flextime and balance calculations, which avoids accumulating a
  flextime gap for the period the user was archived. If no new start date is
  given, the original start date is kept.
- Historical data created before archiving is unchanged.

### Deleting a user

Permanent deletion removes all user data (entries, absences, requests, leave
records).

If the user has any historical time data, deletion is blocked and the error
message instructs you to use archiving instead.

Guards:

- Cannot delete yourself.
- Cannot delete the last active admin.
- Cannot delete a user who is still listed as an approver for active users.

There is no undo. Use archiving if you want to preserve history.

### Resetting a password

Resets the password for any active user.

- Only active users can have their password reset.
- A new temporary password is generated automatically.
- The user is required to change it on next login.
- All existing sessions for that user end immediately.
- When SMTP is configured, the dialog says that the email with the new
  password is queued for sending; Zerf sends it within a few minutes. When SMTP
  is not configured, the dialog warns that no email is sent, and the admin must
  deliver the password to the user manually.
- Zerf can only tell whether the email server accepted the message, not
  whether it reached the user's inbox. If it does not arrive, reset the
  password again and hand the new one over directly — a password is shown only
  once, in the dialog.

### Managing approver assignments

The approver list for a user controls who receives notifications and can
review that user's requests.

Rules for valid approvers:

- The approver must be an active user.
- The approver must have the team lead or admin role.
- Non-admin approvers cannot review admin users (even if assigned). Only
  admins can act on admin-subject requests.

When an approver is removed, the change takes effect immediately for future
requests. Pending requests that were already routed are not re-routed;
previously notified approvers can still act on them.

Non-admin users without an assigned approver cannot submit time entries,
absence requests, or reopen requests.

### Direct correction of submitted or approved entries

Admins can directly edit a submitted or approved time entry that belongs to
another user, without going through the reopen workflow. This is the admin
correction path.

Rules:

- The admin must be a different user from the entry owner (not editing their own entry).
- Entry status must be submitted or approved.
- The same validation rules as time entry creation apply, with one exception:
  the per-user category enablement check is skipped. An admin correction may
  assign a category that is disabled for that specific employee (only an
  inactive category is still rejected); it does not, by itself, re-enable the
  category for the employee's own future entries.

Admins editing their *own* submitted or approved entries must instead go through
the regular reopen workflow — the admin correction path only applies to other
users' entries.

### Managing leave accounts

Every category configured as a leave account has an independent base
entitlement and optional per-year overrides for each user:

- **Base days**: the user's standing entitlement for that account, used for any
  year that has no explicit override.
- **Per-year overrides**: explicit account days for a specific year. When set,
  an override takes precedence over that account's base value for that year.
- Valid range: 0 to 366 days for both base values and overrides.
- **Assistants (Minijob)**: leave entitlement must be set manually each year
  because it is calculated from the actual number of days worked, which
  changes from year to year. Account values default to 0 when the assistant
  role is selected. Update the current-year and next-year overrides each
  January once the number of worked days for the previous year is known.
  Assistants have no fixed working days, so every weekday (Monday to Friday)
  in a leave-account request — public holidays excluded — counts as one leave
  day against their entitlement. Weekends never count.
- Changes take effect immediately for balance calculations. If you reduce a
  user's account entitlement after they have already used account days, their
  available balance may go negative.
- When onboarding someone who already worked for the company before adopting
  Zerf, set their hire date (in the user's edit dialog) to their real
  employment start. This anchors leave proration on that date instead of their
  (later) Zerf start date, so they see their full entitlement rather than one
  wrongly pro-rated from when they started using Zerf.

### Revoking an approved absence

Admins can forcibly cancel an approved absence (for example, to fix a mistaken
approval).

- Only approved absences can be revoked.
- The absence is cancelled and the absence owner receives a notification
  (unless the admin is revoking their own absence).
- Budget freed by the revocation is reflected immediately in the balance
  calculation.

Revoke is distinct from cancellation: employees request cancellation;
admins revoke.

### System settings

Settings are split into pages. On a wide screen the pages are listed in a menu
beside the page; on a narrow screen the same menu is a dropdown at the top.

| Group | Page | What it holds |
| --- | --- | --- |
| Organization | General | Organization name, country and region (they decide the public holidays), language, time format, timezone, and the weekly hours a new user starts with. |
| Organization | Holidays | The public holidays of each year, and your own additional days off. |
| Working time | Rules | Automatic break deduction, the deadline day for handing in times, and from how many sick days in a row a medical certificate is needed. |
| Working time | Categories | The categories for time entries and for absences. See [Managing categories](#managing-categories). |
| Team | Users | Everybody's account, and the box that lets team leads create their own assistants. |
| Team | Auto-approval | Whose weeks and edit requests are approved without anybody looking. |
| Monthly reports | Payroll Report | The monthly email to your payroll accountant or tax office. See [Payroll Report](#payroll-report). |
| Monthly reports | Timesheets | The monthly upload of everybody's timesheet PDF to Nextcloud. See [Nextcloud Upload](#nextcloud-upload). |
| System | Email | Whether Zerf sends emails, the mail server, and the two reminders. |
| System | Backups | How often the data is backed up, and the copy in Nextcloud. See [Nextcloud Upload](#nextcloud-upload). |
| System | Audit Log | Who changed what. |
| System | System Log | Warnings and errors of the application. |

Admins see all of it. A team lead sees only the **Team** group: the
Auto-approval page for the people they approve and, if an admin allowed it, a
Users page for their own assistants. With a single page there is no menu.

Coming back to Zerf from another browser tab or app keeps what you have entered
on a settings page but not saved yet.

Every page is built the same way. Related fields sit together in a box with a
heading. A form with fields has one **Save** button at the bottom right, and
nothing changes before it is pressed. If a value cannot be used, for example a
day of the month above 28, the page says so and saves nothing. A box that stands
alone — a person's
auto-approval, or the permission for team leads — is saved the moment it is
ticked. Explanations are not printed on the page: a small **ⓘ** next to a field
or heading opens them, and a click anywhere else or the Escape key closes them
again.

The settings in detail:

| Setting | Page | Description |
| --- | --- | --- |
| Country and region | General | Decide which public holidays are entered. A change applies to this year and the years after it. Earlier years keep their holidays, so past target hours and leave days stay as they were. |
| Timezone | General | Timezone name (e.g. `Europe/Berlin`). All date logic uses this timezone. |
| Language | General | The language of the app, its emails and its PDFs, for everybody. |
| Deadline (day of the month) | Rules | Day of the month (1–28) on which everybody who has not handed in all weeks of earlier months is reminded. Leave it empty for no such day. |
| Remind people of weeks not handed in | Email | Switches the submission reminders on or off. |
| Remind approvers of open requests | Email | Switches the approval reminders on or off. |
| Deduct breaks automatically | Rules | Deducts a break from each day whose work exceeds a set length. Optionally also refuses entries that would mean too much work in a row. See [Automatic break deduction](#automatic-break-deduction). |
| Sick days in a row before a certificate is needed | Rules | How many consecutive calendar days of illness trigger an eAU (electronic certificate of incapacity for work) requirement. Default: 4. Only applies to absence categories marked accordingly on the [Managing categories](#managing-categories) page. See [Medical certificate (eAU) requirement](#medical-certificate-eau-requirement). |
| Send emails, mail server | Email | Server, port, and credentials for outgoing email. Required for registration emails and email reminders. **Test Connection** tries the values on the page without saving them. |
| Team leads may create their own assistants | Users | Off by default. Only an admin can change it. When on, non-admin team leads get a Users page limited to creating and managing "Assistant" users assigned to them. See [Scoped assistant user management (optional)](#scoped-assistant-user-management-optional). |

The public address used for links in emails is not a setting in the app; it is
part of the server configuration.

Scheduled reminders and reports follow the app timezone, including summer and winter time. If a scheduled local time occurs twice, it is used once; if it does not exist, the job waits until the next valid local time. Changes to the app timezone take effect within one minute.

If the email server is temporarily unreachable, Zerf keeps every outgoing
email queued and automatically retries delivery every few minutes until it
succeeds — no email is silently lost. If SMTP is turned off while emails are
still waiting to go out, they stay queued and are sent once it is turned back
on.

Zerf can only see whether the email server accepted a message. If the server
accepts it and the recipient's email provider refuses it afterwards (for
example because the sending server is on a blocklist), the refusal arrives as
a bounce message in the mailbox of the sender address. Zerf does not show it.

### Nextcloud Upload

Zerf can automatically upload two types of files to Nextcloud shared folders using public share links. Each has its own settings page: **Settings → Backups** for the database backups and **Settings → Timesheets** for the monthly timesheet PDFs.

#### DB Backup Upload

Backups are always kept on the server. When the upload is enabled as well, the backup container uploads the backup archive (a `.zip` file) to a Nextcloud public share immediately after it is created. Each archive bundles the encrypted database dump, a plaintext metadata record, and (where available) the encrypted pg_tde keyring into a single file for easy off-site storage.

| Setting (Settings → Backups) | Description |
| --- | --- |
| Days between backups | How often the backup container runs a backup cycle, from 1 to 365 days. Default: 1 (daily). Changes take effect within one hour. |
| Upload database backups | Activates the upload step in the backup container. |
| Nextcloud share link | A Nextcloud public share URL in the form `https://cloud.example.com/s/<token>`. Only `https` links are accepted. |
| Password | Optional password protecting the share. Stored securely and never shown again; tick **Clear stored password** to remove it. |

You can also create a backup immediately with **Back up now**, without waiting for the scheduled interval. It runs in the background and usually starts within a few seconds; a large database may take a few minutes to finish. The time of the last backup is shown next to the button so you can confirm it completed. A manual backup does not change the automatic schedule.

The backup container tracks the last successful backup time in the database. This timestamp survives container restarts, so the interval is always measured from the last actual backup rather than from container start time. On a fresh install, migration 024 seeds the timestamp with the current time, so the first backup runs one full interval after setup (not immediately).

The **10 most recent** local backup archives are kept in the backup volume, and the same limit applies separately to backups made with Back up now — so creating manual backups never pushes out older scheduled ones (or vice versa). Older archives beyond that limit are deleted automatically after each successful backup. Uploaded files in Nextcloud are **not** deleted automatically — manage the shared folder manually to avoid unlimited growth.

The database dump inside the archive is AES-256-CBC encrypted, so a compromised share link does not expose plaintext data.

If a backup fails, admins who opted in to technical error notifications are alerted in the app and by email (see "System error notifications"). The notification is automatically re-raised if it was previously dismissed and the failure recurs.

#### Report PDF Upload

When enabled, Zerf queues an individual timesheet PDF for each employee on a configurable day each month. Each PDF covers the **previous calendar month**. A month is only uploaded once it is final: all weeks are submitted **and approved** — a week that is only submitted still waits, because the PDF's total row counts only approved hours, and uploading a merely-submitted month would archive too few. Late submitters and pending approvals are caught up automatically on the next daily check. If that month still contains a pending absence request, the PDF waits until that request is approved or rejected. Employees who were archived or had time tracking disabled after the period ended are included for archive correctness when the month still contains historical data.

If the feature was disabled for several months and is then re-enabled, or if the server missed a month boundary, Zerf automatically backfills all intervening months so no timesheet is silently skipped. **Upload now** has the same backfill behaviour.

If a past month is changed after the PDF was already uploaded - for example an entry is approved or rejected, an approved entry is corrected by an admin, a week is reopened and re-submitted, or an absence is approved, cancelled, or revoked - Zerf automatically re-queues the affected employee's timesheet for that month. If a start-date change would make a re-upload hide part of that month, if the user's current start date would hide stored rows in that month, or if an archived/tracking-disabled user still has draft, submitted, or unresolved rejected entries, the upload waits and admins who opted in to technical error notifications are alerted in the app and by email. Older months are uploaded on the next daily run once they are ready. The just-finished previous month waits until the configured upload day unless an admin clicks **Upload now**.

| Setting (Settings → Timesheets) | Description |
| --- | --- |
| Upload timesheets | Activates the monthly automatic upload. |
| Nextcloud share link | A Nextcloud public share URL. Only `https` links are accepted. The share must allow uploading **and editing**: when a past month is corrected, the new PDF replaces the one already stored there. |
| Password | Optional password protecting the share. |
| Upload day (1-28) | The day of the month on which the previous month's PDFs are queued. Default: 5. Set this after your team's submission deadline to maximise how many employees are already submitted when the queue is first processed. |

**Upload now** queues the previous month's PDFs for all employees immediately and uploads those whose month is already final. It uses the settings as they were last saved. After a change, the button is therefore only available again once you have saved. Employees who are not yet ready are uploaded on subsequent daily checks. This does not prevent the scheduled monthly run from processing remaining entries.

If an upload fails - for example because the share does not allow replacing a PDF that is already there - or a queued PDF cannot be safely generated yet, admins who opted in to technical error notifications are alerted in the app and by email. The scheduled upload retries automatically on the next daily check.

### Payroll Report

Zerf can email a monthly overview to the people who run your payroll — typically
a tax office or payroll accountant. The report replaces a hand-maintained
spreadsheet: it lists the absence days that change what has to be filed or paid,
and the working days and hours the people paid by the hour actually worked.

The report covers the **previous calendar month** and is sent as a PDF
attachment to every configured recipient — all of them receive the same email,
with no primary recipient or copy distinction. It uses the email server
configured under Settings → Email, so email must be set up first.

| Setting | Description |
| --- | --- |
| Send the payroll report automatically | Activates the monthly report. |
| Recipients | One or more addresses the report is sent to, one address per line. |
| Send day (1-28) | The day on which the previous month is prepared. Default: 5. Set it after your submission deadline so most months are already complete on the first attempt. |
| Absences | Which categories appear is decided automatically — there is nothing to tick. Sick-like categories and any category marked **Unpaid** are included, because those are exactly the days that change what payroll has to file: sick days are needed for health-insurance reimbursement, unpaid days reduce the salary payout. Categories that don't affect pay — such as paid special leave or paid training — are left out even if they don't count as vacation or flextime either. The categories currently included are listed for reference. To change what appears, mark or unmark categories as Unpaid on the [Managing categories](#managing-categories) page. |
| Workdays and hours | Tick whose working days and hours are listed: assistants, all other employees, or both. |
| People included | Everyone is included by default. Tick people under **Leave these people out** to leave them out. |

At least one recipient is required before the report can be switched on, and
the report must have at least one section with content (an absence category
that qualifies, or working hours). Email must be set up under Settings → Email
first — the report has no other way of reaching anyone. If email is switched
off again later, automatic delivery is switched off with it.

#### How sick days appear

An illness that was reported in more than one go appears as **one line**, not
one line per report. If you report sick Monday and Tuesday and then again from
Wednesday, the report shows a single absence from Monday to Wednesday with the
total number of days.

This matters for the eAU column. Whether a certificate is required depends on
how long the illness lasted altogether, not on how it was split up — so a line
covering two days can still say **Yes** if the illness carried straight on
afterwards. Showing the whole period on one line is what makes that visible.
Reports that are only separated by a weekend or a public holiday also count as
one illness, because an illness does not pause over the weekend.

Two illnesses separated by at least one working day stay separate lines and are
judged separately.

#### Choosing who is included

By default the report covers every employee. An assistant is included only if
they recorded at least one time entry in the reported month. An assistant with
no booked hours is irrelevant for that month: they do not appear in the PDF or
dashboard status and cannot hold up delivery. Under **People included** you can
tick individual people under **Leave these people out** - they are then left out of the report
entirely and no longer hold up its delivery.

Administrators never appear in the payroll report and are not offered in the
list. Deactivated and deleted accounts are not shown either. Somebody you left
out stays left out if you archive and later restore them.

Somebody who leaves is still in the report for the months they worked. If you
archive an assistant at the end of the month, their last month's hours still
reach that month's report. Approve their last week before you archive them:
archiving turns a week still waiting for approval back into a draft, and the
report then waits for it (see [When it is sent](#when-it-is-sent)).

#### What the PDF contains

- **Absence days**: one row per absence period — person, category, first and last
  day within the reported month, the number of contract working days it
  covers, and (for categories that track it) whether an eAU is required —
  see [Medical certificate (eAU)
  requirement](#medical-certificate-eau-requirement). Weekends, public
  holidays, and days before a person's start date are not counted; a period
  that covers only such days is left out entirely. A row that started in the
  previous month or continues into the next one is cut to the reported month.
- **Working days and hours**: one row per person — the number of days with
  approved working time and the total approved hours, given both as hours:minutes
  and as a decimal value for payroll. Automatic break deduction is already
  applied, exactly as on the timesheet PDF. Assistants without any time entry in
  the month are omitted.

#### Who and what the report covers

The report covers everybody the month concerns, except administrators and anyone
on the exclusion list. Assistants are in it only when they recorded time in that
month — nothing else can bring them in.

What it prints:

- **Absence days of employees and team leads** in the categories marked
  payroll-relevant — sick days and unpaid days. Only approved absences produce
  rows.
- **Working days and hours of the assistants**, and of everybody else if
  *List employees' working hours* is switched on. Only approved entries count.

**Assistants' absences never appear.** They are paid for the hours they work, so
continued pay does not apply to them; only their hours are payroll's business.

#### Working time changed after the report was sent

Working time can change after the report for its month has gone out: a shift may
be recorded or approved late, a second shift may be added, or a reported shift
may be shortened, deleted, or moved to another day.

The next report compares each affected day's current approved net minutes with
the total already declared for that day. Only a nonzero difference appears in
**Corrections to earlier months**, with one line per person and month. The line
holds the sum of all changes of that person in that month, and a last column
shows the new total hours of that person for the month (for example 20 hours
booked before plus 20 hours added shows 40). Changes that cancel
each other out within a month produce no line, and the table has no total row.
Positive hours add time; negative hours reduce or reverse it. Moving a shift
into another month therefore produces a negative correction for the old month
and a positive one for the new month. Automatic breaks are recalculated across
the whole current day before the difference is taken, so adding a second shift
cannot under-deduct the break.

The section appears only when there is something to adjust. Deleting and
rebooking an unchanged day produces no row. Once a correction is sent, its
signed value joins the total already declared and does not repeat. Nothing is
carried out of a month whose own report is still outstanding — that report is
still coming and will contain the day itself.

Only corrections for people whose hours the report prints are carried:
assistants' always, everybody else's when *List employees' working hours* is
switched on. A day that no report prints stays outstanding, so if you switch
that setting on later, changes recorded since are still there to be reported.

While a report has not been sent yet, the **Payroll Report** card shows a ring
with how many of the people it covers are ready. Everyone still holding the
report back is listed with the reason, for example time entries that are not
approved yet or an undecided absence request. The same list opens at the top of
the card's details. The report goes out automatically once nobody is left on it.

The **Payroll Report** card for a month that has already been sent shows exactly
what that report contained, not what it would look like if it were assembled
again today — nothing recorded or approved afterwards creeps into a delivered
month's figures.

The same applies to **absences**. A sick note entered for a month whose report
has already gone out is approved straight away, so it never holds that report
up — it simply arrives too late for it. Those days appear in the next report
under **Reported later**, with the dates they actually cover.

An absence that runs across a month boundary is split where it has to be. The
days belonging to a month that has already been reported are carried, and the
days belonging to a month whose report is still outstanding are left to that
report.

This also covers months before the first report Zerf sent. Working time and
absences that were already approved when the payroll report started are
treated as settled and are not reported. Anything entered or approved for
those months later is reported like any other late change, in the next report.
A change to a shift that was already approved back then is not reported
automatically. Tell payroll about such a change yourself.

If a previously reported absence is later cancelled or revoked, the next
report lists the person, category and original dates under **Cancelled
absences**. Payroll must check the earlier report and make any correction; the
notice does not guess how many days were previously declared. An absence that
was never reported needs no notice when it is cancelled, for example a planned
absence in a month whose report has not gone out yet, or a holiday.

For a contract without fixed working weekdays, an earlier report can already
have used part of a week's day quota. When the amount cannot be determined
from that earlier report, the affected absences are listed under **Absences
requiring review** instead of giving a potentially incorrect day count.

The **Payroll Report** card on the dashboard lists these signed corrections day
by day, so you can see before the send what the next report will carry.

#### When it is sent

The schedule works like the Nextcloud timesheet export. On the configured day the
previous month is prepared; if the month is not final yet the report waits and is
retried every day until it can be sent.

Three things hold it back, and only these three. Each one is something that can
be *shown* to be missing from the document — waiting for it changes what the tax
office receives:

1. **A booking that exists and is not approved yet**, from somebody whose hours
   the report prints. A draft, an entry waiting for a decision, a rejection
   nobody corrected — each of them is proof that the person worked, and the
   hours are missing from a report that counts only approved minutes. This also
   applies to somebody who has been archived since. Nobody can approve their
   booking any more, so restore the account to settle it. Leaving the person
   out under **People included** sends the report without any of their hours.
2. **An undecided absence request the report would print** — a sick or unpaid
   day of an employee or team lead. Those days are in the document, but only
   once they are approved.
3. **Stored entries or absences before a person's start date.** Those days are
   hidden from every report and would make the figures too low.

Just as importantly, these do **not** hold it back:

- **A week nobody handed in.** For an assistant an empty week proves nothing at
  all: they have no target hours and work irregularly, so a week without a
  booking is far more likely to be a week they did not work than one they
  forgot. For an employee or team lead their hours are not printed anyway.
- **An undecided holiday request.** Holiday never appears in the report, so no
  decision about it can change the document.
- **An assistant's absence**, of any kind, for the same reason.

A month that is still open is a normal situation, not a fault. The **Payroll
Report** card on the dashboard shows admins what the month holds.
Once the send day has passed and the report is being held back, the
administrators receive **one** notification naming the people it is waiting for —
once per month, not once per night. The report is then sent by itself as soon as
every covered month is final.

The most common reason for a wait is the calendar: when a month ends early in a
week, the days at its end belong to a week that is not over on the send day. The
reminders described under [Month end](#month-end) are there to get exactly those
days handed in and approved in time.

If the feature was switched off for a while, or the server missed a month
boundary, all intervening months are prepared as soon as it is switched on
again.

#### Sending a report right away

The button works with the saved settings. After a change, it is only available
again once you have saved.

It names the month it will send, for example **Send August 2026 now**.
Which month that is follows what is still owed:

- As long as a past month still owes its report, the button sends the **oldest**
  of those — usually the previous month during the first days of a month,
  before the send day, but also a month that has been waiting longer for a late
  submitter. It includes everybody who has already finished their month and
  marks the report clearly as **provisional**: the PDF and the email both state
  how many of the people it covers and name those who are missing, together
  with the reason. If nobody has finished the month yet, nothing is sent — an
  empty report helps nobody.
- Once no past month is outstanding any more, the button moves on to the
  **month currently running** and sends its state so far, up to today. It covers everyone who has
  booked time in the month, with the hours and absences approved up to that
  day. Nobody holds this up: people who have not submitted everything yet are
  simply reported with what is already approved, and people who have not booked
  anything at all are left out. The PDF and the email say clearly that this is
  an interim status and that the figures will still change. If nothing has been
  approved yet nothing is sent, because the report would be empty — early in a
  month that is normal, as the current week is usually still waiting for
  approval.

Either way you get a message telling you whether the report went out, that
there was nothing to send, or why sending failed.

**Send now** does not replace the scheduled monthly run: the month is not marked
as delivered, so the complete report still goes out automatically on the
configured day.

#### The two dashboard cards

Team leads and admins see the **Team submissions** card next to **Who is
absent** on their dashboard. Admins also see the **Payroll Report** card.
Employees see neither.

**Team submissions** answers "who has closed their month". It shows a ring split into
three colours and the summary **"X of Y done"**. It counts everybody who tracks
time and had started by the end of the month. Administrators are not counted,
and neither are assistants with nothing in the month — no booking and no open
request — since they have nothing to close. People who have left are not on it.

| Colour | Meaning |
| --- | --- |
| Green | Everything submitted and approved — this person is done. |
| Amber | Everything that is due is submitted, but something still waits for a decision: submitted time, an absence request, a request to cancel an absence, or a request to reopen a week. These are the same things the approval lists on the dashboard offer. |
| Red | A week or a booked day that is due has not been submitted yet. |

Team leads see the people they approve — the same people as in their approval
lists. Their own month is not on it; it is on their personal dashboard. Admins
see everybody.

Below the summary the card says how many people have not submitted yet and how
many are waiting for approval.

Clicking it opens the full list, with the people who are still missing at the
top. The list is re-read every time you open it, so approvals you just granted
on the dashboard are already reflected. Clicking someone who is waiting for
approval takes you to the approval list on the dashboard where their decision
is waiting. Clicking anyone else opens their report for that month, in the month
view, so it judges the weeks exactly as the card does. Drafts are never reported
as waiting for approval — nobody has handed them in yet.

The Team submissions card says nothing about the payroll report. An outstanding week is worth
chasing, but it does not hold a report back (see [When it is
sent](#when-it-is-sent)). Leaving somebody out of the payroll report does not
remove them from this card either.

**Payroll Report** shows what that month's report holds — the sick notes and the
assistants' working days and hours — or, while the month is still running, what
it is shaping up to hold. Clicking it lists the entries the document contains.
Once the report has been sent the card greys out; it is hidden entirely when the
payroll report is switched off. Only admins see it, since they run and send the
report.

When you open the dashboard, the Team submissions card shows the previous
month as long as anybody still has something open there, and the running month
once the previous one is settled. The Payroll Report card starts on the previous
month. Each card has a small **"Show [month]"** link that switches it between
the previous and the running month. Each link only changes its own card. The
choice is not saved — coming back to the dashboard starts over.

A week counts as missing from its Friday on, as everywhere else in Zerf.
Before that it is still being worked, so a draft in it does not turn anybody
red. This also applies to the last week of the previous month when it reaches
into the new one. Anything waiting for a decision does count, though —
something already handed in for this week, or a request for a later week of the
month — since you can decide on it right away. Because nobody can be done
with a month that is still running, the card says **"X of Y up to date"**
there, and green means *Up to date* instead of *Done*.

### Managing categories

#### Time categories

Categories define what employees can book time against.

- Each category has a name and a crediting flag.
- Inactive categories are hidden from time entry forms but remain visible to
  admins for maintenance.
- A category must be active to be used in a new time entry. An entry that
  already uses the category can still be corrected and keep it, for example
  after its week was reopened.
- Deleting a category with existing time entries is not possible; deactivate
  instead.
- Once a category has at least one time entry (any user, any status), the
  **crediting flag** is locked. Changing it would retroactively rewrite every
  user's flextime and overtime history. To change a flag, deactivate the
  existing category and create a new one with the desired setting.
- Each category can also be enabled or disabled per employee: both the
  creation and edit dialogs show a table of all employees with a checkbox per
  row. Only checked employees can see and use the category in the
  time-entry form. The table is pre-checked for every employee by default, so
  deselecting someone is the only action needed to restrict access; new
  employees default to every existing category. Disabling a category for an
  employee only blocks *new* entries — their existing time entries in that
  category stay as they are and can still be corrected, and reports/exports
  are unchanged. Archived people are not in the table. They keep the access
  they had and have it again once they are restored.

#### Absence categories

Absence categories define what types of absences employees can request. Each category has four behavior fields:

| Field | Effect |
| --- | --- |
| **Cost type** | A single 3-state field that determines the balance impact of approved days. `none` — no balance impact (e.g. unpaid leave, general absence): the day is removed from the daily work target but neither leave account nor flextime is debited. `vacation` — creates a separate leave account for this category and deducts from that account, using its own per-user entitlements, carryover, and expiry. `flextime` — keeps the daily work target intact so the absence costs flextime balance. The flextime balance is checked at BOTH request and approval time against the configured floor (default 0 minutes; admin can override via the `flextime_min_balance_min` setting); the check accounts for other already-pending/approved flextime-cost absences so multiple requests that each individually fit cannot together breach the floor, and the approver's re-check catches the case where the user spent balance between request and approval. A `none` category can be a paid day off (special leave, paid training) or an unpaid one — that distinction is what the **Unpaid** field below is for. |
| **Auto-approve past dates** | Absences with a start date on or before today are approved automatically. Approvers receive an informational notice, in-app and by email. This flag also disables the time-entry conflict check at creation, so partial-day overlaps are allowed (e.g. employee worked the morning and then called in sick). Auto-approved absences that start today may extend at most 60 days into the future; longer ongoing absences require a new submission. |
| **Unpaid** | Only available when cost type is `none`. Marks days in this category as actually reducing the employee's salary — as opposed to a `none`-cost category that is still fully paid, such as special leave or paid training. This is what drives which categories show up automatically in the monthly [Payroll Report](#payroll-report): sick-like categories and anything marked Unpaid. Unlike Cost type and Auto-approve past dates, this field is not locked once the category has existing absences — it can be changed at any time. |
| **Counts toward the medical certificate (eAU) threshold** | Marks this category as sick-like for the [medical certificate (eAU) requirement](#medical-certificate-eau-requirement): its absences count toward the consecutive-sick-days threshold configured under Settings → Rules. Independent of the other fields — a category can behave like sick leave without this, or vice versa. Can be changed at any time. |

Constraints:
- A category slug is auto-generated from the name and must be unique. Existing absences are not affected when a category is deactivated or renamed.
- Inactive categories are hidden from the absence request dialog but remain attached to existing absence records.
- A category with cost type `vacation` has leave-account settings: default days
  for newly created users, a carryover expiry month/day, and an internal start
  year. The start year stops a newly introduced account from generating
  entitlements or carryover for older years. The values are independent for
  every leave-account category.
- Changing the cost type of an absence (e.g. from a vacation category to a flextime category) after submission is not allowed. Cancel the existing request and re-submit with the correct category.
- Once a category has at least one referencing absence (any status), the **Cost type** and **Auto-approve past dates** fields are locked. Toggling them would retroactively change the financial or approval meaning of existing rows — past balance recomputations would suddenly debit or credit different ledgers and approval workflow guards would relax or tighten without the affected employees seeing it. To change a field, deactivate the existing category and create a new one with the desired settings. Cosmetic changes (name, color, sort order, active flag) are always allowed.
- **Cost type `vacation` and Auto-approve past dates cannot both be enabled on the same category.** Setting both would let employees bypass approver review for leave-account deductions and would cause account days to appear in both a leave-account and the sick-days report columns. Use separate categories: one with `vacation` cost type (requires approval) and one with auto-approve enabled (cost type `none` or `flextime`).
- **Unpaid can only be enabled together with cost type `none`.** Leave-account and flextime categories are always paid through their own balance mechanics.
- Like time categories, each absence category can be enabled or disabled per
  employee from the same creation and edit dialogs. Only checked employees can
  request the category going forward; existing absences already in that
  category are unaffected. If an employee still has a live absence in a
  category that is later disabled for them, Zerf keeps that category's
  behavior for the existing absence but does not offer it for new requests.
- For a leave-account category specifically, removing an employee's access
  also removes their entitlement for that account: it drops to zero and its
  balance card disappears from their Absences page and personal report,
  unless they still have an approved, requested, or cancellation-pending
  absence charged to that account that is not yet fully in the past — the
  card stays visible until that absence's end date has passed. Restoring
  access brings the card back with the category's standard entitlement for
  the current and next year (an admin can still adjust these values
  afterward, the same as for any employee). This lets an admin correct who
  is meant to use a leave account without leaving a balance an employee can
  see but not actually request.

### Managing holidays

Holidays define public holidays that are excluded from:

- Absence effective-workday checks (a date range spanning only holidays
  contains no effective workday).
- Submission-completeness checks (holidays are not required workdays).
- Submission-reminder unsubmitted-week detection.

Holidays are date-scoped. Load holiday data for the current and next year to
ensure all checks work correctly into the near future.
Zerf enters the public holidays of the chosen country and region by itself and
keeps this year and the next up to date. Holidays you added yourself are never
removed by this.

- Changing the country or region replaces the imported holidays of this year and
  the next. Earlier years keep theirs.
- Imported holidays of this year and the next cannot be deleted, because Zerf
  would enter them again. In earlier years they can be deleted.

A manually added holiday can be marked to repeat every year, optionally with
a last year it still applies. This is useful for days your organization
treats as time off that aren't official public holidays — for example,
Christmas Eve or New Year's Eve — so you don't have to re-add them every
year. Deleting a repeating holiday removes it for every year, not just the
one you were viewing.

### Backup and restore

Scheduled backups capture a full snapshot of the database. Each backup is stored as a single zip archive:

- `zerf-<ts>.zip` — contains all backup data in one file with these entries:
  - `dump.enc` — AES-256-CBC encrypted PostgreSQL custom-format dump (the data you restore from).
  - `metadata` — plaintext record with the backup timestamp and git commit, used to match a backup to a specific app version.
  - `keyring.enc` — copy of the encrypted pg_tde keyring, for physical volume recovery only. Not needed for a normal restore. Included only when the keyring volume is mounted in the backup container.

#### Restoring a backup

`unzip` must be available on the machine running `restore.sh` (`apt-get install unzip`). Then run the script from the server that has Docker access to the stack:

```bash
./scripts/restore.sh
```

The script:
1. Lists the available backup archives in the backup volume (newest first) and prompts you to choose one.
2. Extracts the encrypted dump from the archive and validates that it decrypts to a valid pg_dump archive.
3. Stops the app container and the backup container to prevent writes during restore.
4. Drops all non-extension objects in the database so that a backup from an older schema version restores cleanly even if the live schema is newer.
5. Restores all data and stops on the first error (the transaction is rolled back if anything fails).
6. Restarts the backup container, then asks whether to restart the app.

Enter the listed number exactly as shown, without leading zeroes. Invalid and out-of-range choices are rejected before the restore begins.

You can also supply the archive path directly to skip the interactive listing:

```bash
./scripts/restore.sh /path/to/zerf-<ts>.zip
```

Legacy backups created before this format change (individual `.dump.enc` files) are still listed and fully restorable.

**Migration compatibility:**
- Backup older than current code: the app applies pending database migrations automatically on startup.
- Backup newer than current code: update the app binary before restarting it, or the app may not understand the restored schema.

**Size limit:** The decrypted dump is staged inside the postgres container's `/tmp` tmpfs (256 MiB by default). If your dump exceeds that, increase the `size` of the `/tmp` tmpfs in `docker-compose-local.yml` and restart the postgres container before restoring.

#### Physical recovery (corrupted or orphaned data volume)

If the postgres data volume is lost or unreadable but you have both a backup archive and the `ZERF_DB_ENCRYPTION_KEY`, restore normally with `scripts/restore.sh`.

If you have an orphaned, encrypted PGDATA volume but the pg_tde keyring volume was lost, extract the keyring from a backup archive:

```bash
./scripts/restore.sh --keyring /tmp/keyring-out
```

This extracts the `keyring.enc` entry from the selected backup archive to `/tmp/keyring-out` (as `zerf-<ts>.keyring.enc`) without touching the database. Place the extracted file as `pg_tde_keyring.enc` inside the postgres keyring volume (`zerf_postgres_data`), then start postgres against the existing data directory.

> **Warning:** Do not overwrite a working keyring. Only use this procedure when the keyring volume itself is gone.

---

## Status transition reference

### Time entry statuses

```
draft ──[submit]──> submitted ──[approve]──> approved
                          └──[reject]───> rejected

unresolved rejected ──[reopen approved]──> draft
submitted ──[reopen approved]──> draft
approved ──[reopen approved]──> draft
```

### Absence statuses

```
(creation)
  sick (start ≤ today) ──> approved (auto)
  other / future sick  ──> requested

requested ──[approve]──────────────> approved
requested ──[reject]───────────────> rejected
requested ──[cancel by employee]───> cancelled

approved  ──[cancel by employee]───> cancellation_pending
                                          ├─[approve cancellation]──> cancelled
                                          └─[reject cancellation]───> approved
approved  ──[revoke by admin]───────> cancelled
```

### Reopen request statuses

```
(creation)
  all reopenable entries are submitted --> auto_approved (week immediately reopened, silent)
  reopen auto-approval enabled         --> auto_approved (week immediately reopened, silent)
  otherwise                            --> pending

pending --[approve]--> approved
pending --[reject]--> rejected
```

`approved`, `auto_approved`, and `rejected` are terminal for the request itself
(the week's *entries* are what move back to `draft` when the reopen executes —
see [Time entry statuses](#time-entry-statuses) above).

## Security and access control

### Authentication

- Sessions use SHA-256 hashed tokens stored server-side with absolute (168 h)
  and idle (8 h) timeouts enforced at the middleware level.
- Session cookies are `HttpOnly`, `SameSite=Strict`, and `Secure` (when
  configured) to prevent XSS and CSRF token theft.
- CSRF protection uses a double-submit pattern: every state-changing request
  must include an `X-CSRF-Token` header that matches the server-stored session
  token. Origin/Referer headers are additionally validated.
- Login is rate-limited: after 5 failed attempts within 15 minutes, sign-in
  to that account is blocked for 15 minutes on the device and network the
  attempts came from. Sign-in from elsewhere still works, so somebody guessing
  your password cannot lock you out. After 50 failed attempts within 15
  minutes from anywhere, the account is blocked everywhere for 15 minutes.
  Generic error messages prevent email enumeration.
- Password reset tokens are single-use, SHA-256 hashed, and expire after 1 h.
  Inactive accounts cannot request password resets.

### Temporary passwords and forced password change

- When an admin resets a user's password, the system issues a one-time
  temporary credential, marks the account with `must_change_password`, and
  sends the new password to the user via email (when SMTP is configured).
- Until the password is changed, the backend middleware blocks **all** API
  endpoints except `/auth/me`, `/auth/password`, `/auth/logout`,
  `/auth/preferences`, and `/settings/public`. This prevents temporary
  credentials from being used to access or modify any sensitive data.
- The frontend enforces the same restriction via route-level redirects.

### Role-based access control

- **Admin** – full access to all users, settings, and data.
- **Team lead** – can view/approve only for users explicitly assigned to them
  via the approver chain. Cannot view or act on admin-subject data.
- **Employee** – can only access their own time entries, absences, and reports.
- **Assistant** – same as employee but excluded from flextime/overtime and
  dashboard.

Non-admin team leads are prevented from:

- Viewing or approving time entries / absences for admin-role users.
- Accessing users not in their direct report list.
- Approving their own submissions (self-approval prevention).

**Scoped assistant management endpoints (`/team-users*`):** when a non-admin
team lead is granted this capability (see [Scoped assistant user management
(optional)](#scoped-assistant-user-management-optional)), every request is
re-validated server-side, independent of what the client sends:

- The admin setting must be enabled, or every `/team-users*` request is
  rejected.
- List results only ever include the requester's own assigned users
  (active or not); for anyone who is not an "Assistant" the server omits
  every field except the name — there is no payload to leak even if the
  frontend had a bug.
- Create always forces role `assistant` and approver = the requesting lead,
  ignoring any role or approver value sent by the client.
- Get/update require the target to be both a direct report of the requester
  (active or not) **and** role `assistant`; anyone else (including a
  different lead's assistant, or the requester's own account) is rejected
  with `403 Forbidden`.
- There is no delete route under `/team-users*` at all — a non-admin lead
  can archive and restore an assigned assistant via the dedicated
  `/team-users/{id}/archive` and `/team-users/{id}/restore` endpoints,
  but can never delete one.
- Admins are unaffected and always use the regular `/users*` endpoints.

### Pure-admin mode (tracks_time=false)

- Admins with `tracks_time=false` cannot create, view, or export their own
  time entries, absences, or reports.
- They have no target hours, so their weekly hours can be 0. Hours are only
  required once time tracking is switched on for them.
- They retain full access to team management, approval workflows, the calendar,
  and the Settings panel.
- The navigation bar automatically hides Time and Absences links for these
  accounts.
- The Calendar remains accessible since pure-admins need team schedule
  visibility for coordination.
- Report endpoints return Forbidden for targets with `tracks_time=false` or
  inactive status.
- **Disabling time tracking preserves all existing data.** Time entries,
  absences, and reopen requests are never deleted when `tracks_time` is set to
  `false`. The rows are retained immutably in the database but are silently
  excluded from all team views, approval queues, reminder notifications, and
  calculations. If automatic report PDF upload is enabled, months that already
  contain historical data can still be uploaded for archive completeness.

### Session invalidation

Sessions are automatically destroyed when:

- A user's role is changed.
- A user is archived or deleted (cascade on delete).
- A user changes their password (all other sessions are killed).
- An admin resets a user's password.
- A user logs out (all sessions for that user are killed).

### Audit trail

All significant administrative and approval actions are logged to the audit
table, including:

- User creation, update, archive, restore, and deletion.
- Password resets.
- Time entry status transitions (submit, approve, reject, reopen, and silent
  auto-approval on submit), recorded once per week and employee.
- Absence creation, approval, rejection, revocation, and cancellation.
- Admin settings changes (language, timezone, country, region).
- SMTP configuration changes.
- Team settings modifications (allow_reopen_without_approval,
  allow_submission_without_approval).
- Category creation, update, and deletion.
- Holiday creation, update, and deletion.

### Input validation and DoS prevention

- Date range queries are limited to a maximum of 366 days.
- Year parameters are bounded to 1970–2100.
- Batch operations (submit, approve, reject) are limited to 500 entries.
- Status filter parameters are validated against known values.
- Comments are limited to 2 000 characters.
- CSV exports include formula-injection guards (leading `=`, `+`, `-`, `@`,
  tab, or CR are prefixed with a single-quote).

### Information disclosure prevention

- Password hashes are never serialized in API responses.
- SMTP passwords are never returned; only a boolean `smtp_password_set`
  indicates whether one is configured.
- Absence and calendar visibility has no per-category masking (see
  [Overlap rules](#overlap-rules) above): if your scope doesn't cover a user
  at all, you see nothing about them; if it does (your own data, your direct
  report's, or any user's as an admin), you see the real kind, comment, and
  category — never a redacted placeholder.
