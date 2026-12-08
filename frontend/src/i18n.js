import { writable, derived, get } from "svelte/store";

// --- Configuration ---

const STORAGE_KEY = "zerf.ui-language";
export const DEFAULT_LANGUAGE = "en";

// Supported languages with their display labels and locale codes used for date formatting.
export const LANGUAGES = Object.freeze({
  en: { label: "English", locale: "en-US" },
  de: { label: "Deutsch", locale: "de-DE" },
});

// --- Translation tables ---

// Keys in `en` are the canonical translation keys used throughout the app.
// Keys absent from `de` fall back to the English value at runtime.
const TRANSLATIONS = {
  en: {
    hours_unit: "h",
    "{hours} / week": "{hours} / week",
    "Weekly hours": "Weekly hours",
    "As of {date}": "As of {date}",
    help_team_report:
      "One row per person who had started by the end of the month. The flextime balance counts approved weeks only and is stated as of the date below it. The monthly diff compares worked and target hours of the month's approved weeks, plus corrections booked by an admin. Leave columns show the days taken up to today / the approved days still to come this month. “All weeks submitted” means every week due so far has been handed in; for people without weekly hours, everything they booked. A week is due from its Friday.",
    help_category_breakdown:
      "Shows how tracked hours are distributed across the different categories.",
    help_absence_report:
      "View absence entries over a selected period with type distribution. Rejected and cancelled absences are excluded.",
    help_logged:
      "All hours booked on work categories in this period, including drafts and hours still waiting for approval, after any automatic break. Rejected entries do not count. The target below counts the working days up to and including today.",
    help_employee_details:
      "View detailed information about a user including balance and statistics.",
    help_my_balance:
      "Overview of your current flextime balance and submission status. The balance counts approved hours only and runs up to the end of your last fully approved week — the date shown below it. Hours from weeks that are still open or awaiting approval are not included yet.",
    help_flextime_chart:
      "Your cumulative flextime balance over the selected period. It counts approved hours only and runs up to the end of your last fully approved week, so the curve stays flat after that date.",
    "Show explanation": "Show explanation",
    label_cost_type_none: "Uses nothing (no vacation, no flextime)",
    help_cost_type_none:
      "The day is excused: no time has to be logged and the work target for that day falls away. No leave account or flextime is used, so the hours never have to be made up. If time is logged on such a day anyway (possible for categories with auto-approval, e.g. worked the morning and called in sick at noon), those hours count in full as a flextime gain. Whether the day is paid is decided in payroll, not by the application: training is normally paid, unpaid leave is not.",
    label_cost_type_vacation: "Uses a leave account",
    help_cost_type_vacation:
      "Every approved day is deducted from this category's leave account, including any carryover from the previous year and its expiry date. The work target for that day falls away, so the flextime balance is unaffected.",
    label_cost_type_flextime: "Uses flextime hours",
    help_cost_type_flextime:
      "Employees have the day off, but the work target for that day stays in place. The day therefore lowers the flextime balance by one daily target — this is how time off in lieu is taken. No leave-account days are used. The application checks the flextime balance when the request is made and again when it is approved, so the balance cannot drop below the configured minimum.",
    help_auto_approve_past:
      'Requests with a start date on or before today are approved automatically (no approver review). Time entries can coexist with the absence on the same day (allows partial-day overlap like "worked the morning, called in sick at noon"). Backdating is limited to 30 days. Typical use: sick leave.',
    label_unpaid: "Unpaid (reduces salary)",
    help_unpaid:
      "Only available when the category uses nothing: marks days in this category as unpaid, so they reduce the salary payout. Leave unchecked for paid days off that happen to use neither vacation nor flextime, such as special leave or paid training — those don't affect pay and must not appear in the monthly payroll report. Sick leave is always included in the payroll report regardless of this setting, since it needs separate handling for health-insurance reimbursement.",
    label_medical_certificate_relevant:
      "Counts toward the medical certificate (eAU) threshold",
    help_medical_certificate_relevant:
      "Absences in this category count toward the consecutive-sick-days threshold configured under Admin Settings. Once a continuous illness period reaches that threshold, affected requests are marked as requiring an electronic certificate of incapacity for work (eAU). Independent of the other options above — a category can behave like sick leave without this, or vice versa.",
    medical_certificate_chain_days_hint:
      "Continuous sick period: {days} day(s). An eAU is required from {threshold} day(s).",
    medical_certificate_required_warning_title: "Please obtain an eAU",
    medical_certificate_required_warning_body:
      "Your continuous sick period has reached {days} day(s). Please have your doctor issue an electronic certificate of incapacity for work (eAU) and inform your employer.",
    "Medical certificate (AU)": "Medical certificate (eAU)",
    "Consecutive sick days before a certificate is required":
      "Consecutive sick days before an eAU is required",
    "Applies only to absence categories marked accordingly under Categories. Counts consecutive calendar days, bridging weekends and public holidays.":
      "Applies only to absence categories marked accordingly under Categories. Counts consecutive calendar days, bridging weekends and public holidays.",
    "e.g. 4": "e.g. 4",
    "Leave accounts": "Leave accounts",
    "Leave account default days": "Leave account default days",
    "Leave account default days must be between 0 and 366.":
      "Leave account default days must be between 0 and 366.",
    "Please enter a valid carryover expiry date (MM-DD).":
      "Please enter a valid carryover expiry date (MM-DD).",
    "Changes to this default apply only to users created in the future. Existing individual values stay unchanged.":
      "Changes to this default apply only to users created in the future. Existing individual values stay unchanged.",
    "Changing this date recalculates carryover balances immediately, including for past years.":
      "Changing this date recalculates carryover balances immediately, including for past years.",
    "Base entitlement": "Base entitlement",
    "Loading leave accounts...": "Loading leave accounts...",
    "Leave accounts are still loading.": "Leave accounts are still loading.",
    "Leave accounts could not be loaded.":
      "Leave accounts could not be loaded.",
    "No leave accounts are configured.": "No leave accounts are configured.",
    "Leave account values must be between 0 and 366.":
      "Leave account values must be between 0 and 366.",
    "Taken / planned": "Taken / planned",
    "Approved planned": "Approved planned",
    "Not enough remaining leave-account days.":
      "Not enough remaining leave-account days.",
    "Please configure the country and default weekly hours before using the application.":
      "Please configure the country and default weekly hours before using the application.",
    "Please enter your name and configure the country and default weekly hours before using the application.":
      "Please enter your name and configure the country and default weekly hours before using the application.",
    "Used to calculate the prorated leave-account entitlement for employees who already worked before they started using the application. Leave empty to use the start date.":
      "Used to calculate the prorated leave-account entitlement for employees who already worked before they started using the application. Leave empty to use the start date.",
    "Counts as work": "Counts as work",
    help_submission_status:
      "How many weeks of the selected period have been submitted. A week counts as submitted no matter how many days were booked in it; a week that overlaps the start or end of the period counts as a whole week. Weeks in which there was nothing to submit are not counted, for example when only a weekend of the week falls into the period, or when public holidays and absences cover all of its working days. The week currently running counts from its Friday, when it is effectively over and can be submitted.",
    Approvals: "Approvals",
    "All approved": "All approved",
    Incomplete: "Incomplete",
    "All submitted": "All submitted",
    "All submitted and approved": "All submitted and approved",
    "All submitted (approvals pending)": "All submitted (approvals pending)",
    "Weeks missing": "Weeks missing",
    help_submissions_card:
      "Who has closed the month: everything submitted and approved, submitted and waiting for a decision, or still missing. A week that is not submitted counts as missing from its Friday on. Team leads see the people they approve. It says nothing about the payroll report — that has its own card.",
    "{absences} absences · {people} people with hours":
      "{absences} absences · {people} people with hours",
    "still running": "still running",
    sent: "sent",
    "What this month is shaping up to report.":
      "What this month is shaping up to report.",
    "What this month's report contained.":
      "What this month's report contained.",
    "What this month's report will contain.":
      "What this month's report will contain.",
    "Nothing to report for this month.": "Nothing to report for this month.",
    "Working days and hours": "Working days and hours",
    "Corrections to earlier months": "Corrections to earlier months",
    "Reported later": "Reported later",
    "Cancelled absences": "Cancelled absences",
    "Review earlier payroll reports and correct any affected declarations.":
      "Review earlier payroll reports and correct any affected declarations.",
    "Absences requiring review": "Absences requiring review",
    "Check earlier reports to determine the absence days for these periods.":
      "Check earlier reports to determine the absence days for these periods.",
    "Absences recorded after the report for their own month had already been sent. They go into this month's report with the days they actually cover.":
      "Absences recorded after the report for their own month had already been sent. They go into this month's report with the days they actually cover.",
    "Working time that changed after the report for its month was sent. Positive hours add time and negative hours reduce it. This report lists each correction under the day it belongs to.":
      "Working time that changed after the report for its month was sent. Positive hours add time and negative hours reduce it. This report lists each correction under the day it belongs to.",
    "{days} days": "{days} days",
    "{submitted} of {total} weeks": "{submitted} of {total} weeks",
    "Current week: still open": "Current week: still open",
    "Current week: draft": "Current week: draft",
    "Current week: partially submitted": "Current week: partially submitted",
    "Current week: needs revision": "Current week: needs revision",
    "Who is absent": "Who is absent",
    "Previous week": "Previous week",
    "Next week": "Next week",
    Today: "Today",
    "No absences this week.": "No absences this week.",
    "Employee Details": "Employee Details",
    "Total days": "Total days",
    Flextime: "Flextime",
    "Flextime Reduction": "Flextime Reduction",
    Vacation: "Vacation",
    Entitlement: "Entitlement",
    Taken: "Taken",
    Planned: "Planned",
    Requested: "Requested",
    Remaining: "Remaining",
    Export: "Export",
    "Export PDF": "Export PDF",
    "CSV download started.": "CSV download started.",
    "PDF download started.": "PDF download started.",
    Timesheet: "Timesheet",
    Filter: "Filter",
    Show: "Show",
    Hide: "Hide",
    "Show all": "Show all",
    "Hide all": "Hide all",
    Entries: "Entries",
    Days: "Days",
    audit_table_users: "User",
    audit_table_absences: "Absence",
    audit_table_time_entries: "Time Entry",
    audit_table_time_entry_weeks: "Timesheet Week",
    audit_table_categories: "Category",
    audit_table_holidays: "Holiday",
    audit_table_sessions: "Session",
    audit_table_notifications: "Notification",
    audit_table_app_settings: "Setting",
    audit_table_reopen_requests: "Edit Request",
    audit_table_flextime_adjustments: "Flextime Entry",
    audit_action_created: "Created",
    audit_action_updated: "Updated",
    audit_action_deleted: "Deleted",
    audit_action_approved: "Approved",
    audit_action_auto_approved: "Auto-approved",
    audit_action_rejected: "Rejected",
    audit_action_cancelled: "Cancelled",
    audit_action_status_changed: "Status Changed",
    audit_action_team_settings_updated: "Team Setting Updated",
    audit_action_password_reset: "Password Reset",
    audit_action_deactivated: "Deactivated",
    audit_action_archived: "Archived",
    audit_action_restored: "Restored",
    audit_action_reopened: "Editing Enabled",
    audit_action_reversed: "Reversed",
    audit_system_user: "System",
    audit_time_entries_week_summary:
      "Week {week}: {from} - {to} ({count} day entries)",
    Before: "Before",
    After: "After",
    For: "For",
    Date: "Date",
    Start: "Start",
    End: "End",
    Note: "Note",
    Email: "Email",
    Role: "Role",
    Type: "Type",
    From: "From",
    To: "To",
    Name: "Name",
    Color: "Color",
    Description: "Description",
    Setting: "Setting",
    Value: "Value",
    "Week start": "Week start",
    Yes: "Yes",
    No: "No",
    "of {target} target": "of {target} target",
    "of {target} target so far": "of {target} target so far",
    "from {date}: {hours}": "from {date}: {hours}",
    "no work target": "no work target",
    "Total (approved)": "Total (approved)",
    "Open calendar": "Open calendar",
    "Open time picker": "Open time picker",
    Year: "Year",
    "Invalid date": "Invalid date.",
    "Invalid date.": "Invalid date.",
    "Select an employee.": "Select an employee.",
    All: "All",
    "CSV export is only available for a single employee.":
      "CSV export is only available for a single employee.",
    "end_date must be >= start_date.": "From cannot be after To.",
    "Absence range exceeds one year.": "Absence range exceeds one year.",
    "Absence must include at least one workday.":
      "Absence must include at least one workday.",
    "Conflict: Overlap with existing absence":
      "Conflict: Overlap with existing absence.",
    "Overlap with existing absence": "Overlap with existing absence.",
    "Yes, cancel absence": "Yes, cancel absence",
    you: "you",
    "Public holiday": "Public holiday",
    Holiday: "Holiday",
    Work: "Work",
    "Work time": "Work time",
    Close: "Close",
    "Cancel absence": "Cancel absence",
    Absent: "Absent",
    Created: "Created",
    Cleared: "Cleared",
    "Please change at least one field.": "Please change at least one field.",
    "At least one actual change is required.":
      "At least one actual change is required.",
    "Carryover from {year}": "Carryover from {year}",
    "Expired on {date}": "Expired on {date}",
    "Expires on {date}": "Expires on {date}",
    "Carryover expiry date (MM-DD)": "Carryover expiry date (MM-DD)",
    "Shown on the login screen and in the navigation.":
      "Shown on the login screen and in the navigation.",
    "Users will be notified on this day of each month if they have unsubmitted time entries for previous months. Leave empty to disable. (1\u201328)":
      "Users will be notified on this day of each month if they have unsubmitted weeks from previous months. Leave empty to disable. (1\u201328)",
    "All draft entries of this week will be submitted for approval.":
      "All draft days of this week will be submitted for approval.",
    Override: "Override",
    "Working days": "Working days",
    "Pick at least one weekday this person works.":
      "Pick at least one weekday this person works.",
    "Changes apply from": "Changes apply from",
    "Weeks before this date keep the hours and working days they were worked with.":
      "Weeks before this date keep the hours and working days they were worked with.",
    "Weekly hours history": "Weekly hours history",
    "No target hours": "No target hours",
    "Changes to the working time must start between the contract start and today.":
      "Changes to the working time must start between the contract start and today.",
    "A day that is not ticked carries no target hours, costs no leave day, and any time booked on it counts as overtime.":
      "A day that is not ticked carries no target hours, costs no leave day, and any time booked on it counts as overtime.",
    "Workdays per week": "Workdays per week",
    "Workdays per week must be between 1 and 7.":
      "Workdays per week must be between 1 and 7.",
    "Workdays per week must be between 1 and 5.":
      "Workdays per week must be between 1 and 5.",
    days: "days",
    workday: "workday",
    workdays: "workdays",
    Set: "Set",
    "Not enough flextime balance for this absence.":
      "Not enough flextime balance for this absence.",
    "Flextime account": "Flextime account",
    "Approved hours counted up to {date}":
      "Approved hours counted up to {date}",
    "Flextime balance updated.": "Flextime balance updated.",
    "Flextime adjustment": "Flextime adjustment",
    "Flextime adjustments": "Flextime adjustments",
    Cancellation: "Cancellation",
    Cancelled: "Cancelled",
    "Takes effect later": "Takes effect later",
    "Hours brought along": "Hours brought along",
    "Added by {name} on {date}": "Added by {name} on {date}",
    "Balance as of {date}": "Balance as of {date}",
    "Cannot change absence category cost type (vacation ↔ flextime). Cancel and re-request with the new category.":
      "Cannot change absence category cost type (vacation ↔ flextime). Cancel and re-request with the new category.",
    "Absence Request Details": "Absence Request Details",
    "Show details": "Show details",
    "Requested at": "Requested at",
    "Forgot password?": "Forgot password?",
    "Enter your email to receive a password reset link.":
      "Enter your email to receive a password reset link.",
    "Send reset link": "Send reset link",
    "Sending...": "Sending...",
    "If your email address is registered, you will receive a reset link shortly.":
      "If your email address is registered, you will receive a reset link shortly.",
    "Back to sign in": "Back to sign in",
    "Choose a new password for your account.":
      "Choose a new password for your account.",
    "New password": "New password",
    "Confirm password": "Confirm password",
    "Passwords do not match.": "Passwords do not match.",
    "Set new password": "Set new password",
    "Password reset successfully. Please sign in.":
      "Password reset successfully. Please sign in.",
    password_reset_unavailable:
      "Password reset is not available. Please contact the administrator.",
    reset_token_expired:
      "This reset link has expired. Please request a new one.",
    reset_token_invalid: "This reset link is invalid or has already been used.",
    account_deactivated:
      "Your account has been deactivated. Please contact your administrator.",
    account_archived:
      "Your account has been archived. Please contact your administrator.",
    "Account active": "Account active",
    "User activated.": "User activated.",
    Active: "Active",
    Inactive: "Inactive",
    // Reports - new section labels and team report columns
    "Employee report": "Employee report",
    "Export timesheet": "Export timesheet",
    "Export team PDF": "Export team PDF",
    future_period_no_time_data:
      "This period is entirely in the future — hours and flextime data will appear once it begins.",
    team_table_month_only:
      "The team overview table is only available in month view.",
    report_range_too_long:
      "The selected period is too long. Please choose a range of one year or less.",
    "Flextime balance as of": "Flextime balance as of",
    "Monthly diff": "Monthly diff",
    Weekend: "Weekend",
    Weekends: "Weekends",
    "Sick days": "Sick days",
    "All weeks submitted": "All weeks submitted",
    // Dashboard request detail labels
    Approval: "Approval",
    Change: "Change",
    "Edit Request Details": "Edit Request Details",
    "Absence Type": "Absence Type",
    "Request Type": "Request Type",
    Changes: "Changes",
    "Diff unavailable for this request.": "Diff unavailable for this request.",
    Empty: "Empty",
    Week: "Week",
    Timezone: "Timezone",
    "Please select a timezone.": "Please select a timezone.",
    "Enable approval reminders": "Enable approval reminders",
    "When enabled, approvers are reminded by email about pending approvals every Monday.":
      "When enabled, approvers are reminded by email about pending approvals every Monday.",
    // --- Nextcloud upload settings ---
    "Nextcloud Backups": "Nextcloud Backups",
    "Database backups": "Database backups",
    Timesheets: "Timesheets",
    "Upload database backups": "Upload database backups",
    "Upload timesheets": "Upload timesheets",
    "Nextcloud share link": "Nextcloud share link",
    "Password (optional)": "Password (optional)",
    "Upload day (1-28)": "Upload day (1-28)",
    "Days between backups": "Days between backups",
    "Upload now": "Upload now",
    "Uploading...": "Uploading...",
    "Upload started.": "Upload started.",
    "Upload failed.": "Upload failed.",
    "Back up now": "Back up now",
    "Requesting...": "Requesting...",
    "Backup requested.": "Backup requested.",
    "Backup request failed.": "Backup request failed.",
    "Last backup: {time}": "Last backup: {time}",
    "No backup has run yet.": "No backup has run yet.",
    "The backup runs in the background and usually starts within a few seconds.":
      "The backup runs in the background and usually starts within a few seconds.",
    "The 10 latest backups stay on this server; older ones are deleted. Files in Nextcloud are not deleted automatically.":
      "The 10 latest backups stay on this server; older ones are deleted. Files in Nextcloud are not deleted automatically.",
    "Uploads the previous month's timesheets on the selected day. If submissions or approvals are missing, the upload happens later automatically.":
      "Uploads the previous month's timesheets on the selected day. If submissions or approvals are missing, the upload happens later automatically.",
    // --- Payroll report settings ---
    "Payroll Report": "Payroll Report",
    "Automatic delivery": "Automatic delivery",
    "Send the payroll report automatically":
      "Send the payroll report automatically",
    "Sends the previous month's report as a PDF on the selected day. If working hours are not approved yet or absences are still undecided, it is sent later automatically. Email must be set up first.":
      "Sends the previous month's report as a PDF on the selected day. If working hours are not approved yet or absences are still undecided, it is sent later automatically. Email must be set up first.",
    Recipients: "Recipients",
    "Enter one email address per line. Everyone receives the same report.":
      "Enter one email address per line. Everyone receives the same report.",
    "Send day (1-28)": "Send day (1-28)",
    Content: "Content",
    Absences: "Absences",
    "Shows each absence and its number of workdays.":
      "Shows each absence and its number of workdays.",
    "Sick and unpaid categories are included automatically. You can change this under Categories.":
      "Sick and unpaid categories are included automatically. You can change this under Categories.",
    "Workdays and hours": "Workdays and hours",
    "Shows each person's workdays and approved hours. Hours are also shown as a decimal.":
      "Shows each person's workdays and approved hours. Hours are also shown as a decimal.",
    Assistants: "Assistants",
    "All other employees": "All other employees",
    inactive: "inactive",
    "Send now": "Send now",
    "Send {month} now": "Send {month} now",
    "Sends the current state of the named month right away, with the times approved so far. It does not replace the automatic delivery — the complete report is still sent on the selected day.":
      "Sends the current state of the named month right away, with the times approved so far. It does not replace the automatic delivery — the complete report is still sent on the selected day.",
    "{month} sent.": "{month} sent.",
    "Nothing to send for {month} — no approved times yet.":
      "Nothing to send for {month} — no approved times yet.",
    "Nothing to send for {month} — nobody to report on.":
      "Nothing to send for {month} — nobody to report on.",
    "Nothing sent for {month} — nobody has finished the month.":
      "Nothing sent for {month} — nobody has finished the month.",
    "Email is not set up, so nothing could be sent.":
      "Email is not set up, so nothing could be sent.",
    "Automatic sending of the payroll report is now off.":
      "Automatic sending of the payroll report is now off.",
    "Nothing to send for {month} — nothing to report.":
      "Nothing to send for {month} — nothing to report.",
    "Nothing was sent for {month}.": "Nothing was sent for {month}.",
    // --- Payroll report: people included ---
    "People included": "People included",
    "All employees and assistants": "All employees and assistants",
    "Administrators never appear in the payroll report.":
      "Administrators never appear in the payroll report.",
    except: "except",
    "Anyone ticked here is left out of the report and does not hold up its delivery.":
      "Anyone ticked here is left out of the report and does not hold up its delivery.",
    "No people to select.": "No people to select.",
    "{included} of {total} people included":
      "{included} of {total} people included",
    // --- Payroll report: dashboard tile ---
    "{ready} of {total} done": "{ready} of {total} done",
    "{ready} of {total} up to date": "{ready} of {total} up to date",
    "{count} not submitted": "{count} not submitted",
    "{count} waiting for approval": "{count} waiting for approval",
    "Go to approvals": "Go to approvals",
    // The team card, named apart from the own "Submissions" tile on the same
    // dashboard.
    "Team submissions": "Team submissions",
    "{month} sent": "{month} sent",
    "Nothing left to do this month.": "Nothing left to do this month.",
    "Show {month}": "Show {month}",
    "No people in this month.": "No people in this month.",
    Done: "Done",
    "Up to date": "Up to date",
    "Waiting for approval": "Waiting for approval",
    "Not submitted": "Not submitted",
    help_payroll_report:
      "The payroll report for the previous month is sent automatically on day {day} of the month, shortly after midnight. It waits only for unapproved working time that the report prints, undecided payroll-relevant absences, or content before a person's start date, and is checked again every night. The separate Team submissions card shows who still has weeks to finish.",
    "A recipient address is required to enable the payroll report.":
      "Enter at least one recipient.",
    "The payroll report is not enabled.": "Automatic delivery is off.",
    "No recipient address configured for the payroll report.":
      "No recipient has been entered.",
    "Email delivery is not configured; the payroll report cannot be sent.":
      "Set up email before sending the report.",
    "Invalid payroll report recipient.": "Check the recipient address.",
    "payroll_report_day_of_month must be between 1 and 28.":
      "The send day must be between 1 and 28.",
    "Select at least one section for the payroll report.":
      "Select at least one type of content.",
    "Email must be set up before the payroll report can be enabled.":
      "Set up email before turning this on.",
    "Category not available for you.": "Category not available for you.",
    "Absence category not available for you.":
      "Absence category not available for you.",
    "Available to employees": "Available to employees",
    "Unknown employee id.": "Unknown employee id.",
    "Unknown category id.": "Unknown category id.",
    "Unknown absence category id.": "Unknown absence category id.",
    "Team leads": "Team leads",
    "Allow team leads to create assistant users":
      "Allow team leads to create assistant users",
    'When enabled, team leads get a restricted Users tab where they may only create and manage "Assistant" users assigned to them. No other role can be created there. Disabled by default.':
      'When enabled, team leads get a restricted Users tab where they may only create and manage "Assistant" users assigned to them. No other role can be created there. Disabled by default.',
    "You can only manage assistants assigned to you.":
      "You can only manage assistants assigned to you.",
    "You will be set as their approver.": "You will be set as their approver.",
    // --- User archive / restore ---
    "Archive user?": "Archive user?",
    Archive: "Archive",
    "User archived.": "User archived.",
    "Archived Users": "Archived Users",
    "Archived on {date}": "Archived on {date}",
    Restore: "Restore",
    "Restore user?": "Restore user?",
    "User restored.": "User restored.",
    "No archived users.": "No archived users.",
    "This account will be deactivated and the user will no longer be able to log in. All data is preserved and the account can be restored later.":
      "This account will be deactivated and the user will no longer be able to log in. All data is preserved and the account can be restored later.",
    "This user approves {n} active user(s). Choose a replacement approver for each.":
      "This user approves {n} active user(s). Choose a replacement approver for each.",
    "Replacement approver for {name}": "Replacement approver for {name}",
    "Select approver": "Select approver",
    "All users must have a replacement approver assigned.":
      "All users must have a replacement approver assigned.",
    "Restore this archived account? The user will receive a temporary password and must change it on first login.":
      "Restore this archived account? The user will receive a temporary password and must change it on first login.",
    "New start date (optional)": "New start date (optional)",
    "Reset start date to avoid flextime gap":
      "Reset start date to avoid flextime gap",
    "Keep original start date": "Keep original start date",
    "If the account was archived for an extended period, resetting the start date prevents a large negative flextime balance from accumulating during the absence.":
      "If the account was archived for an extended period, resetting the start date prevents a large negative flextime balance from accumulating during the absence.",
    "Approver required for non-admin users.":
      "Approver required for non-admin users.",
    "User has historical data. Use archive instead.":
      "User has historical data. Use archive instead.",
    "System Log": "System Log",
    "Log entry": "Log entry",
    "No log entries.": "No log entries.",
    Warning: "Warning",
    Source: "Source",
    Previous: "Previous",
    Next: "Next",
    "Page {page} of {count}": "Page {page} of {count}",
  },
  de: {
    "Loading...": "Wird geladen...",
    Error: "Fehler",
    Time: "Zeit",
    Absences: "Abwesenheiten",
    Calendar: "Kalender",
    "My Calendar": "Mein Kalender",
    "Team Calendar": "Teamkalender",
    Account: "Konto",
    Dashboard: "Dashboard",
    Reports: "Berichte",
    Admin: "Admin",
    More: "Mehr",
    "Sign out": "Abmelden",
    "Sign in": "Anmelden",
    "Sign in to your time-tracking workspace.":
      "Melden Sie sich in Ihrem Zeiterfassungsbereich an.",
    Email: "E-Mail",
    Password: "Passwort",
    "Page not found": "Seite nicht gefunden",
    Forbidden: "Kein Zugriff",
    Cancel: "Abbrechen",
    OK: "OK",
    Reason: "Begründung",
    "Reason required": "Begründung erforderlich",
    Save: "Speichern",
    Delete: "Löschen",
    Edit: "Bearbeiten",
    Add: "Hinzufügen",
    Submit: "Senden",
    Approve: "Genehmigen",
    Reject: "Ablehnen",
    Yes: "Ja",
    No: "Nein",
    Show: "Anzeigen",
    Run: "Starten",
    Date: "Datum",
    Weekday: "Wochentag",
    Start: "Start",
    End: "Ende",
    Category: "Kategorie",
    Minutes: "Minuten",
    Comment: "Kommentar",
    "Comment (optional)": "Kommentar (optional)",
    Status: "Status",
    Absence: "Abwesenheit",
    Total: "Gesamt",
    "Export failed.": "Export fehlgeschlagen.",
    Action: "Aktion",
    Type: "Typ",
    From: "Von",
    To: "Bis",
    Created: "Erstellt",
    Cleared: "Gelöscht",
    "Please change at least one field.":
      "Bitte ändern Sie mindestens ein Feld.",
    "At least one actual change is required.":
      "Mindestens eine tatsächliche Änderung ist erforderlich.",

    Name: "Name",
    Role: "Rolle",
    Hours: "Stunden",
    Leave: "Urlaub",
    Active: "Aktiv",
    Inactive: "Inaktiv",
    Color: "Farbe",
    Description: "Beschreibung",
    Order: "Reihenfolge",
    "First name": "Vorname",
    "Last name": "Nachname",
    "Your Name": "Ihr Name",
    "Please enter your first name and last name.":
      "Bitte geben Sie Ihren Vornamen und Nachnamen ein.",
    "Create the initial administrator account to get started.":
      "Erstellen Sie das erste Administratorkonto, um loszulegen.",
    "Please enter a valid email address.":
      "Bitte geben Sie eine gültige E-Mail-Adresse ein.",
    "Password must be at least 8 characters.":
      "Das Passwort muss mindestens 8 Zeichen lang sein.",
    "Password must be at least 12 characters.":
      "Das Passwort muss mindestens 12 Zeichen lang sein.",
    "Passwords do not match.": "Passwörter stimmen nicht überein.",
    "Confirm password": "Passwort bestätigen",
    "Creating account…": "Konto wird erstellt…",
    "Create admin account": "Administratorkonto erstellen",
    "Setup has already been completed.":
      "Die Einrichtung wurde bereits abgeschlossen.",
    "Invalid email address.": "Ungültige E-Mail-Adresse.",
    "First name and last name are required.":
      "Vorname und Nachname sind erforderlich.",
    "Name too long.": "Name zu lang.",
    "Password must be between 8 and 128 characters.":
      "Das Passwort muss zwischen 8 und 128 Zeichen lang sein.",
    "Weekly hours": "Wochenstunden",
    "Working days": "Arbeitstage",
    "Pick at least one weekday this person works.":
      "Wähle mindestens einen Wochentag aus, an dem diese Person arbeitet.",
    "Changes apply from": "Änderungen gelten ab",
    "Weeks before this date keep the hours and working days they were worked with.":
      "Wochen vor diesem Datum behalten die Stunden und Arbeitstage, mit denen sie gearbeitet wurden.",
    "Weekly hours history": "Verlauf der Wochenstunden",
    "No target hours": "Keine Sollstunden",
    "Changes to the working time must start between the contract start and today.":
      "Änderungen der Arbeitszeit müssen zwischen Vertragsbeginn und heute beginnen.",
    "A day that is not ticked carries no target hours, costs no leave day, and any time booked on it counts as overtime.":
      "Ein Tag ohne Haken hat keine Sollzeit, kostet keinen Urlaubstag, und dort gebuchte Zeit zählt als Überstunden.",
    "Workdays per week": "Arbeitstage pro Woche",
    "Workdays per week must be between 1 and 7.":
      "Arbeitstage pro Woche muss zwischen 1 und 7 liegen.",
    "Workdays per week must be between 1 and 5.":
      "Arbeitstage pro Woche muss zwischen 1 und 5 liegen.",
    "Annual leave days": "Urlaubstage pro Jahr",
    "Flextime hours brought along": "Mitgebrachte Gleitzeitstunden",
    "Flextime hours this person has already built up elsewhere. Booked once on their start date. Negative means they start with a shortfall.":
      "Gleitzeitstunden, die diese Person bereits angesammelt hat. Wird einmalig zum Startdatum gebucht. Negativ bedeutet: Sie startet mit einem Minus.",
    "The flextime balance is managed on the user's flextime account, not here.":
      "Der Gleitzeitsaldo wird im Gleitzeitkonto der Person verwaltet, nicht hier.",
    "Flextime account": "Gleitzeitkonto",
    "Approved hours counted up to {date}":
      "Genehmigte Stunden gezählt bis {date}",
    "Balance as of {date}": "Saldo per {date}",
    "This person has not started yet, so there is no day an entry could take effect on.":
      "Diese Person hat noch nicht angefangen, daher gibt es keinen Tag, an dem ein Eintrag wirken könnte.",
    "This person has no flextime account, so there is no balance to correct.":
      "Diese Person hat kein Gleitzeitkonto, daher gibt es keinen Saldo zu korrigieren.",
    "Add an entry": "Eintrag hinzufügen",
    "Effective from": "Wirksam ab",
    "No note": "Keine Notiz",
    "Negative subtracts hours, for example when overtime is paid out. Balances before the chosen date stay as they are.":
      "Ein negativer Wert zieht Stunden ab, zum Beispiel bei einer Auszahlung von Überstunden. Salden vor dem gewählten Datum bleiben unverändert.",
    "No entries yet — the balance comes purely from booked hours.":
      "Noch keine Einträge – der Saldo ergibt sich allein aus den gebuchten Stunden.",
    "Hours brought along": "Mitgebrachte Stunden",
    Correction: "Korrektur",
    "Added by {name} on {date}": "Erfasst von {name} am {date}",
    System: "System",
    "Enter the number of hours to add or subtract.":
      "Bitte geben Sie an, wie viele Stunden hinzukommen oder abgezogen werden.",
    "Cancel this entry?": "Diesen Eintrag stornieren?",
    "The opposite amount is booked on the same date, so the balance returns to what it was. Both entries stay on the record.":
      "Der Gegenbetrag wird auf dasselbe Datum gebucht, der Saldo entspricht danach wieder dem Stand davor. Beide Einträge bleiben erhalten.",
    "Cancel entry": "Stornieren",
    "Takes effect later": "Wirkt später",
    "This entry has already been reversed.":
      "Dieser Eintrag wurde bereits storniert.",
    "This entry is itself a reversal and cannot be reversed.":
      "Dieser Eintrag ist selbst eine Stornierung und kann nicht storniert werden.",
    "Flextime balance updated.": "Gleitzeitsaldo aktualisiert.",
    "Flextime adjustment": "Gleitzeitkorrektur",
    "Flextime adjustments": "Gleitzeitkorrekturen",
    "Start date": "Startdatum",
    "Hire date": "Eintrittsdatum",
    "Used to calculate the prorated leave-account entitlement for employees who already worked before they started using the application. Leave empty to use the start date.":
      "Wird verwendet, um den anteiligen Anspruch der Tageskonten für Mitarbeitende zu berechnen, die bereits vor der Nutzung der Anwendung gearbeitet haben. Leer lassen, um das Startdatum zu verwenden.",
    Clear: "Löschen",
    Settings: "Einstellungen",
    "Language settings": "Spracheinstellungen",
    "Interface language": "Oberflächensprache",
    Timezone: "Zeitzone",
    "Please select a timezone.": "Bitte wählen Sie eine Zeitzone aus.",
    "Missing translations fall back to English.":
      "Fehlende Übersetzungen fallen auf Englisch zurück.",
    "Language saved.": "Sprache gespeichert.",
    Employee: "Mitarbeitende",
    Assistant: "Aushilfe",
    "Team lead": "Teamleitung",
    Users: "Benutzer",
    Categories: "Kategorien",
    Holidays: "Feiertage",
    "Audit log": "Audit-Protokoll",
    audit_system_user: "System",
    audit_time_entries_week_summary:
      "Woche {week}: {from} - {to} ({count} Tagesbuchungen)",
    "Time tracking": "Zeiterfassung",
    "Previous week": "Vorherige Woche",
    "Next week": "Nächste Woche",
    Today: "Heute",
    "Week {week}: {from} - {to}": "Woche {week}: {from} - {to}",
    "Week {week}": "Woche {week}",

    "Add entry": "Eintrag hinzufügen",
    "Edit entry": "Eintrag bearbeiten",
    "Delete?": "Löschen?",
    "Delete this entry?": "Diesen Eintrag löschen?",
    "Submit week ({count})": "Woche einreichen ({count})",
    "Submit this week?": "Diese Woche einreichen?",
    "All draft entries of this week will be submitted for approval.":
      "Alle Entwürfe dieser Woche werden zur Genehmigung eingereicht.",
    "Week submitted.": "Woche eingereicht.",
    "Week approved.": "Woche genehmigt.",
    "Submit request": "Anfrage senden",
    "Annual entitlement": "Jahresanspruch",
    "Already taken": "Bereits genommen",
    "Approved upcoming": "Genehmigt bevorstehend",
    Requested: "Beantragt",
    Available: "Verfügbar",
    "Request vacation": "Urlaub beantragen",
    "Report sick": "Krank melden",
    Training: "Fortbildung",
    "Special leave": "Sonderurlaub",
    Unpaid: "Unbezahlt",
    "General absence": "Allgemeine Abwesenheit",
    "Cancel?": "Abbrechen?",
    "Cancel this request?": "Diese Anfrage abbrechen?",
    "Cancel absence": "Stornieren",
    "Edit absence": "Abwesenheit bearbeiten",
    "Sick leave saved.": "Krankmeldung gespeichert.",
    "Request submitted.": "Anfrage eingereicht.",
    "Absence calendar": "Abwesenheitskalender",
    "Previous month": "Vorheriger Monat",
    "Next month": "Nächster Monat",
    Vacation: "Urlaub",
    Entitlement: "Anspruch",
    Taken: "Genommen",
    Planned: "Geplant",
    Sick: "Krank",
    Holiday: "Feiertag",
    Work: "Arbeitszeit",
    "Work time": "Arbeitszeit",
    Copy: "Kopieren",
    "Copied!": "Kopiert!",
    Close: "Schließen",
    "My account": "Mein Konto",
    "Please change your password.": "Bitte ändern Sie Ihr Passwort.",
    "You are using a temporary password.":
      "Sie verwenden ein temporäres Passwort.",
    "Personal data": "Persönliche Daten",
    "Change password": "Passwort ändern",
    "Current password": "Aktuelles Passwort",
    "New password (min 12 chars)": "Neues Passwort (mind. 12 Zeichen)",
    "Confirm new password": "Neues Passwort bestätigen",
    "Password changed.": "Passwort geändert.",
    Balance: "Saldo",
    Month: "Monat",
    Year: "Jahr",
    "Submitted entries": "Eingereichte Wochen",
    "Open requests": "Offene Anträge",
    "Submitted time entries": "Eingereichte Wochenzeiten",
    "No open entries.": "Keine offenen Wochen.",
    Approved: "Genehmigt",
    "Approved.": "Genehmigt.",
    "Approve all": "Alle genehmigen",
    "Open absence requests": "Offene Abwesenheitsanträge",
    "No open requests.": "Keine offenen Anträge.",
    "Reason: {reason}": "Begründung: {reason}",
    "Monthly report": "Monatsbericht",
    Export: "Export",
    "Export CSV": "CSV exportieren",
    "Export PDF": "PDF exportieren",
    "CSV download started.": "CSV-Download gestartet.",
    "PDF download started.": "PDF-Download gestartet.",
    Timesheet: "Stundennachweis",
    Entries: "Einträge",
    Note: "Notiz",
    "By category": "Nach Kategorie",
    "Team report": "Teambericht",
    "Category breakdown": "Kategorieauswertung",
    "No data.": "Keine Daten.",
    "Please change your temporary password.":
      "Bitte ändern Sie Ihr temporäres Passwort.",
    "New user": "Neuer Benutzer",
    "Edit user": "Benutzer bearbeiten",
    "New category": "Neue Kategorie",
    "Edit category": "Kategorie bearbeiten",
    "Add holiday": "Feiertag hinzufügen",
    "Date and name required": "Datum und Name sind erforderlich",
    "Reset password?": "Passwort zurücksetzen?",
    "A temporary password will be generated.":
      "Es wird ein temporäres Passwort erzeugt.",
    "Temporary password: {password}": "Temporäres Passwort: {password}",
    "User created. Temporary password: {password}":
      "Benutzer erstellt. Temporäres Passwort: {password}",
    "Reset PW": "PW zurücksetzen",
    User: "Benutzer",
    Table: "Tabelle",
    Record: "Eintrag",
    Draft: "Entwurf",
    Submitted: "Eingereicht",
    Rejected: "Abgelehnt",
    "Waiting for approval": "Warten auf Genehmigung",
    "Waiting for release": "Warten auf Freigabe",
    Partial: "Teilweise",
    Cancelled: "Storniert",
    "Cancellation pending": "Stornierung beantragt",
    Open: "Offen",
    Monday: "Montag",
    Tuesday: "Dienstag",
    Wednesday: "Mittwoch",
    Thursday: "Donnerstag",
    Friday: "Freitag",
    Saturday: "Samstag",
    Sunday: "Sonntag",
    // Redesign keys
    "Time Entry": "Zeiterfassung",
    "This Week": "Diese Woche",
    "My Balance": "Meine Bilanz",
    "My Team": "Mein Team",
    contract: "Vertrag",
    Logged: "Erfasst",
    "of {target} target": "von {target} Soll",
    "of {target} target so far": "von {target} Soll bis heute",
    "from {date}: {hours}": "ab {date}: {hours}",
    "no work target": "kein Soll",
    "Total (approved)": "Gesamt (genehmigt)",
    Overtime: "Überstunden",
    Remaining: "Verbleibend",
    Pending: "Ausstehend",
    Language: "Sprache",
    "this week": "diese Woche",
    "to target": "bis zum Soll",
    "Submit Week": "Woche einreichen",
    "Request Absence": "Abwesenheit beantragen",
    "Vacation, sick leave & training days":
      "Urlaub, Krankmeldung & Fortbildung",
    "Total Days": "Gesamttage",
    "Absence History": "Abwesenheitshistorie",
    "No absences yet.": "Noch keine Abwesenheiten.",
    "Absence cancelled.": "Abwesenheit storniert.",
    "Cancel this absence request?": "Diese Abwesenheitsanfrage stornieren?",
    "Request cancellation?": "Stornierung beantragen?",
    "Request cancellation of this approved absence? Your team lead must approve the cancellation.":
      "Stornierung dieser genehmigten Abwesenheit beantragen? Die Stornierung muss vom Teamleiter genehmigt werden.",
    "Yes, request cancellation": "Ja, Stornierung beantragen",
    "Cancellation requested. Your team lead will review it.":
      "Stornierung beantragt. Dein Teamleiter wird sie prüfen.",
    "Request cancellation": "Stornierung beantragen",
    "Reject cancellation?": "Stornierung ablehnen?",
    "Reject this cancellation request? The absence will remain approved.":
      "Diese Stornierungsanfrage ablehnen? Die Abwesenheit bleibt genehmigt.",
    Cancellation: "Stornierung",
    "Approve weeks & manage requests": "Wochen genehmigen & Anträge verwalten",
    "Your overview": "Deine Übersicht",
    "Your hours overview": "Deine Stundenübersicht",
    "Pending Weeks": "Ausstehende Wochen",
    "Absence Requests": "Abwesenheitsanträge",
    "Week Approvals": "Wochen-Genehmigungen",
    "View in report": "Im Bericht ansehen",
    "Approve All": "Alle genehmigen",
    "Approve all?": "Alle genehmigen?",
    "Approve all {n} weeks across all users?":
      "Alle {n} Wochen aller Benutzer genehmigen?",
    "All caught up!": "Alles erledigt!",
    "No pending requests": "Keine ausstehenden Anträge",
    "Team hours overview": "Teamstunden-Übersicht",
    "Your profile & preferences": "Ihr Profil & Einstellungen",
    "Manage your team": "Team verwalten",
    "Add User": "Benutzer hinzufügen",
    "Edit User": "Benutzer bearbeiten",
    "Delete user?": "Benutzer löschen?",
    "Delete user permanently? All data of this user will be deleted. This cannot be undone.":
      "Benutzer dauerhaft löschen? Alle Daten dieses Benutzers werden gelöscht. Dies kann nicht rückgängig gemacht werden.",
    "Delete permanently": "Dauerhaft löschen",
    "User deleted.": "Benutzer gelöscht.",
    "User updated.": "Benutzer aktualisiert.",
    "Time Categories": "Zeitkategorien",
    "Add Category": "Kategorie hinzufügen",
    "Edit Category": "Kategorie bearbeiten",
    "Counts as work": "Zählt als Arbeitszeit",
    "Absence Categories": "Abwesenheitskategorien",
    "Add Absence Category": "Abwesenheitskategorie hinzufügen",
    "Edit Absence Category": "Abwesenheitskategorie bearbeiten",
    label_cost_type_none: "Verbraucht nichts (kein Urlaub, keine Gleitzeit)",
    label_cost_type_vacation: "Verwendet ein Tageskonto",
    label_cost_type_flextime: "Verbraucht Gleitzeitstunden",
    label_unpaid: "Unbezahlt (mindert das Gehalt)",
    label_medical_certificate_relevant: "Zählt für die eAU-Pflicht-Berechnung",
    medical_certificate_chain_days_hint:
      "Durchgehender Krankheitszeitraum: {days} Tag(e). Ab {threshold} Tag(en) ist eine eAU erforderlich.",
    medical_certificate_required_warning_title: "Bitte eAU einholen",
    medical_certificate_required_warning_body:
      "Ihr durchgehender Krankheitszeitraum hat {days} Tag(e) erreicht. Bitte lassen Sie sich von Ihrer Ärztin oder Ihrem Arzt eine elektronische Arbeitsunfähigkeitsbescheinigung (eAU) ausstellen und informieren Sie Ihren Arbeitgeber.",
    "Medical certificate (AU)":
      "Elektronische Arbeitsunfähigkeitsbescheinigung (eAU)",
    "Consecutive sick days before a certificate is required":
      "Durchgehende Krankheitstage, ab denen eine eAU erforderlich ist",
    "Applies only to absence categories marked accordingly under Categories. Counts consecutive calendar days, bridging weekends and public holidays.":
      "Gilt nur für Abwesenheitskategorien, die entsprechend unter Kategorien markiert sind. Zählt durchgehende Kalendertage, wobei Wochenenden und Feiertage überbrückt werden.",
    "e.g. 4": "z.B. 4",
    "Auto-approve past dates": "Vergangene Daten automatisch genehmigen",
    "Type is required.": "Typ ist erforderlich.",
    "Not enough flextime balance for this absence.":
      "Nicht genügend Gleitzeitguthaben für diese Abwesenheit.",
    "Leave accounts": "Tageskonten",
    "Leave account default days": "Standardtage des Tageskontos",
    "Leave account default days must be between 0 and 366.":
      "Die Standardtage des Tageskontos müssen zwischen 0 und 366 liegen.",
    "Please enter a valid carryover expiry date (MM-DD).":
      "Bitte geben Sie ein gültiges Verfallsdatum für den Übertrag ein (MM-TT).",
    "Changes to this default apply only to users created in the future. Existing individual values stay unchanged.":
      "Änderungen dieses Standards gelten nur für künftig angelegte Benutzer. Bestehende individuelle Werte bleiben unverändert.",
    "Changing this date recalculates carryover balances immediately, including for past years.":
      "Eine Änderung dieses Datums berechnet Überträge sofort neu, auch für vergangene Jahre.",
    "Base entitlement": "Basisanspruch",
    "Loading leave accounts...": "Tageskonten werden geladen...",
    "Leave accounts are still loading.": "Tageskonten werden noch geladen.",
    "Leave accounts could not be loaded.":
      "Tageskonten konnten nicht geladen werden.",
    "No leave accounts are configured.":
      "Es sind keine Tageskonten eingerichtet.",
    "Leave account values must be between 0 and 366.":
      "Die Werte des Tageskontos müssen zwischen 0 und 366 liegen.",
    "Taken / planned": "genommen / geplant",
    "Approved planned": "Genehmigt geplant",
    "Not enough remaining leave-account days.":
      "Nicht genügend verfügbare Tage im Tageskonto.",
    "Cannot change absence category cost type (vacation ↔ flextime). Cancel and re-request with the new category.":
      "Der Kostentyp der Abwesenheitskategorie (Urlaub ↔ Gleitzeit) kann nicht geändert werden. Bitte Abwesenheit stornieren und neu beantragen.",
    "Absence category slug already exists.":
      "Abwesenheitskategorie-Slug existiert bereits.",
    "A category cannot both deduct vacation and reduce flextime.":
      "Eine Kategorie kann nicht gleichzeitig Urlaub abziehen und Gleitzeit reduzieren.",
    "This category is already in use. Create a new one instead.":
      "Diese Kategorie wird bereits verwendet. Bitte eine neue anlegen.",
    "A category cannot deduct leave days and auto-approve at the same time.":
      "Eine Kategorie kann nicht gleichzeitig Urlaubstage abziehen und automatisch genehmigen.",
    "This absence type can be requested at most 60 days ahead.":
      "Diese Abwesenheitsart kann höchstens 60 Tage im Voraus beantragt werden.",
    "Auto-approved absences cannot be backdated more than 30 days.":
      "Automatisch genehmigte Abwesenheiten können höchstens 30 Tage rückwirkend eingetragen werden.",
    "General Settings": "Allgemeine Einstellungen",
    General: "Allgemein",
    Organization: "Organisation",
    "Organization name": "Organisationsname",
    "e.g. My Company": "z.B. Mein Unternehmen",
    "Shown on the login screen and in the navigation.":
      "Wird auf dem Anmeldebildschirm und in der Navigation angezeigt.",
    "Save Changes": "Änderungen speichern",
    "Saving...": "Speichert...",
    "Signing in…": "Anmeldung läuft…",
    "Settings saved.": "Einstellungen gespeichert.",
    "SMTP settings saved.": "SMTP-Einstellungen gespeichert.",
    "Email (SMTP)": "E-Mail (SMTP)",
    "Enable SMTP": "SMTP aktivieren",
    "When enabled, notification emails are sent for approvals, rejections, and edit requests.":
      "Wenn aktiviert, werden Benachrichtigungs-E-Mails bei Genehmigungen, Ablehnungen und Bearbeitungsanfragen gesendet.",
    "Enable reminders": "Erinnerungen aktivieren",
    "When enabled, users who have not submitted all time entries are reminded by email on the configured deadline day.":
      "Wenn aktiviert, werden Benutzer, die noch nicht alle Wochen eingereicht haben, am konfigurierten Stichtag per E-Mail erinnert.",
    "Enable approval reminders": "Genehmigungs-Erinnerungen aktivieren",
    "When enabled, approvers are reminded by email about pending approvals every Monday.":
      "Wenn aktiviert, werden Genehmiger jeden Montag per E-Mail an ausstehende Genehmigungen erinnert.",
    "SMTP Host": "SMTP-Host",
    "SMTP Port": "SMTP-Port",
    Username: "Benutzername",
    "From address": "Absenderadresse",
    Encryption: "Verschlüsselung",
    None: "Keine",
    stored: "gespeichert",
    "Test Connection": "Verbindung testen",
    "Testing...": "Teste...",
    "SMTP connection successful.": "SMTP-Verbindung erfolgreich.",
    "SMTP enabled": "SMTP aktiviert",
    "SMTP disabled": "SMTP deaktiviert",
    "Connection OK": "Verbindung OK",
    "Not tested": "Nicht getestet",
    "SMTP connection test failed": "SMTP-Verbindungstest fehlgeschlagen",
    "The payroll report could not be sent":
      "Die Lohnmeldung konnte nicht gesendet werden",
    "Initial setup required.": "Ersteinrichtung erforderlich.",
    "Please configure the country and default weekly hours before using the application.":
      "Bitte konfigurieren Sie Land und Standard-Wochenstunden, bevor Sie die Anwendung nutzen.",
    "Please enter your name and configure the country and default weekly hours before using the application.":
      "Bitte geben Sie Ihren Namen ein und konfigurieren Sie Land und Standard-Wochenstunden, bevor Sie die Anwendung nutzen.",
    "Please select a country.": "Bitte ein Land auswählen.",
    "Please select a region.": "Bitte eine Region auswählen.",
    "Please wait for regions to load.":
      "Bitte warten, bis die Regionen geladen sind.",
    "Could not load regions for the selected country.":
      "Regionen für das ausgewählte Land konnten nicht geladen werden.",
    "Clear stored password": "Gespeichertes Passwort löschen",
    "Please enter default weekly hours.":
      "Bitte Standard-Wochenstunden eingeben.",
    "- Please select -": "- Bitte auswählen -",
    Country: "Land",
    Region: "Region",
    "Could not load regions.": "Regionen konnten nicht geladen werden.",
    "No regions available.": "Keine Regionen verfügbar.",
    "e.g. US-CA": "z.B. US-CA",
    "Audit Log": "Audit-Protokoll",
    "Holiday name": "Feiertagsname",
    "Holiday added.": "Feiertag hinzugefügt.",
    "No holidays for {year}.": "Keine Feiertage für {year}.",
    "Delete this holiday?": "Diesen Feiertag löschen?",
    "Repeats every year": "Wiederholt sich jedes Jahr",
    Recurring: "Jährlich",
    "Recurs every year.": "Wiederholt sich jährlich.",
    "Recurs until {year}.": "Wiederholt sich bis {year}.",
    "This holiday repeats every year. Deleting it removes it for every year, not only {year}.":
      "Dieser Feiertag wiederholt sich jedes Jahr. Beim Löschen wird er für alle Jahre entfernt, nicht nur für {year}.",
    "Add Entry": "Eintrag hinzufügen",
    "Edit Entry": "Eintrag bearbeiten",
    "Edit Absence": "Abwesenheit bearbeiten",
    "Submit Request": "Anfrage senden",
    "Notes (optional)": "Anmerkungen (optional)",
    Entry: "Eintrag",
    Duration: "Dauer",
    Days: "Tage",
    Used: "Verbraucht",
    "awaiting approval": "Genehmigung ausstehend",
    pending: "ausstehend",
    open: "offen",
    "All approved.": "Alle genehmigt.",
    "Reject?": "Ablehnen?",
    "Reject this entry?": "Diese Woche ablehnen?",
    "Reject this request?": "Diese Anfrage ablehnen?",
    Request: "Anfrage",
    "Rejected.": "Abgelehnt.",
    Retry: "Erneut versuchen",
    // Default category names
    "Core Duties": "Kernaufgaben",
    "Preparation Time": "Vorbereitungszeit",
    "Leadership Tasks": "Leitungsaufgaben",
    "Team Meeting": "Teambesprechung",
    Other: "Sonstiges",
    "Switch to dark mode": "Dunklen Modus aktivieren",
    "Switch to light mode": "Hellen Modus aktivieren",
    Appearance: "Erscheinungsbild",
    "Dark mode": "Dunkler Modus",
    "Use dark colour scheme": "Dunkles Farbschema verwenden",
    "Choose which notifications you receive in the app and by email.":
      "Legen Sie fest, welche Benachrichtigungen Sie in der App und per E-Mail erhalten.",
    "Notification type": "Benachrichtigungsart",
    App: "App",
    "Decisions on my absences": "Entscheidungen zu meinen Abwesenheiten",
    "Decisions on my weeks": "Entscheidungen zu meinen Wochen",
    "Decisions on my edit requests":
      "Entscheidungen zu meinen Bearbeitungsanfragen",
    "Submission reminders": "Erinnerungen ans Einreichen",
    "Absence requests from my team": "Abwesenheitsanträge aus meinem Team",
    "Auto-approved absences of my team":
      "Automatisch genehmigte Abwesenheiten in meinem Team",
    "Weeks submitted by my team": "Eingereichte Wochen aus meinem Team",
    "Edit requests from my team": "Bearbeitungsanfragen aus meinem Team",
    "Approval reminders": "Erinnerungen an offene Genehmigungen",
    "Payroll report held back": "Zurückgehaltene Lohnmeldung",
    Enabled: "Aktiviert",
    Disabled: "Deaktiviert",
    // Reopen-week feature
    Approvers: "Verantwortliche",
    "Approvers (Team leads / Admins)": "Verantwortliche Teamleitungen / Admins",
    "Approver (Team lead / Admin)": "Verantwortliche Teamleitung / Admin",
    "At least one approver is required for employees and team leads.":
      "Für Mitarbeitende und Teamleitungen ist mindestens eine verantwortliche Person erforderlich.",
    "Required for employees and team leads.":
      "Pflichtfeld für Mitarbeitende und Teamleitungen.",
    "An approver is required for employees and team leads.":
      "Für Mitarbeitende und Teamleitungen ist eine verantwortliche Person erforderlich.",
    "No eligible approvers found.":
      "Keine geeigneten Verantwortlichen gefunden.",
    "Request edit": "Bearbeitung anfordern",
    "Request edit for this week?": "Bearbeitung für diese Woche anfordern?",
    "Your team lead will be notified and must approve before the week becomes editable again.":
      "Ihre Teamleitung wird benachrichtigt und muss zustimmen, bevor die Woche wieder bearbeitet werden kann.",
    "This week will be reopened immediately for editing.":
      "Diese Woche wird sofort wieder zur Bearbeitung freigegeben.",
    "Edit request sent.": "Bearbeitungsanfrage gesendet.",
    "Week editing enabled.": "Woche zur Bearbeitung freigegeben.",
    "Edit request pending approval.":
      "Bearbeitungsanfrage wartet auf Genehmigung.",
    "Edit request approved.": "Bearbeitungsanfrage genehmigt.",
    "Edit request rejected.": "Bearbeitungsanfrage abgelehnt.",
    "Week edit requests": "Bearbeitungsanfragen",
    "Edit request": "Bearbeitungsanfrage",
    "wants to edit {week_label}": "möchte {week_label} wieder bearbeiten",
    "Team Settings": "Team-Einstellungen",
    "Allow employees to submit edit requests without approval":
      "Mitarbeitende dürfen Bearbeitungsanfragen ohne Genehmigung stellen",
    Notifications: "Benachrichtigungen",
    "No notifications.": "Keine Benachrichtigungen.",
    "No categories available.": "Keine Kategorien verfügbar.",
    "Mark all as read": "Alle als gelesen markieren",
    "Clear all": "Alle löschen",
    "Failed to load categories. Some features may be unavailable.":
      "Kategorien konnten nicht geladen werden. Einige Funktionen sind möglicherweise nicht verfügbar.",
    "Could not reach the server. Please check your connection.":
      "Server nicht erreichbar. Bitte prüfen Sie Ihre Verbindung.",
    "Network error. Please check your connection.":
      "Netzwerkfehler. Bitte prüfen Sie Ihre Verbindung.",
    "Session expired. Please sign in again.":
      "Sitzung abgelaufen. Bitte erneut anmelden.",
    "Your session has expired. Please sign in again.":
      "Ihre Sitzung ist abgelaufen. Bitte melden Sie sich erneut an.",
    "Invalid email or password.":
      "Ungültige E-Mail-Adresse oder ungültiges Passwort.",
    "Not authenticated": "Nicht angemeldet.",
    "Not found": "Nicht gefunden.",
    "Internal server error": "Interner Serverfehler.",
    "Invalid body": "Ungültiger Anfrageinhalt.",
    "Invalid JSON": "Ungültiges JSON.",
    "Current password required.": "Aktuelles Passwort erforderlich.",
    "Current password is incorrect.": "Aktuelles Passwort ist falsch.",
    "New password must differ from the current one.":
      "Neues Passwort muss sich vom aktuellen Passwort unterscheiden.",
    "Password must be at least {min} characters.":
      "Passwort muss mindestens {min} Zeichen lang sein.",
    "Password is too long (max 256 chars).":
      "Passwort ist zu lang (max. 256 Zeichen).",
    "Password must include at least 3 of: lowercase, uppercase, digit, symbol.":
      "Passwort muss mindestens 3 davon enthalten: Kleinbuchstabe, Großbuchstabe, Ziffer, Symbol.",
    "Invalid language.": "Ungültige Sprache.",
    "Invalid time format.": "Ungültiges Uhrzeitformat.",
    "Country must be a 2-letter ISO code (or empty to clear).":
      "Land muss ein zweistelliger ISO-Code sein (oder leer zum Zurücksetzen).",
    "Region code must be at most 20 characters.":
      "Regionscode darf höchstens 20 Zeichen lang sein.",
    "Invalid default_weekly_hours.": "Ungültige Standard-Wochenstunden.",
    "Invalid role": "Ungültige Rolle.",
    "Invalid email.": "Ungültige E-Mail-Adresse.",
    "Invalid name.": "Ungültiger Name.",
    "Invalid weekly_hours.": "Ungültige Wochenstunden.",
    "Assistants must have weekly_hours set to 0.":
      "Aushilfen müssen Wochenstunden auf 0 gesetzt haben.",
    "Assistants cannot have a flextime opening balance.":
      "Aushilfen dürfen keinen Gleitzeit-Startsaldo haben.",
    "Invalid flextime_opening_balance_min.": "Ungültiger Gleitzeit-Startsaldo.",
    "This user has no flextime account.":
      "Diese Person hat kein Gleitzeitkonto.",
    "The adjustment must not be zero.":
      "Der Eintrag darf nicht null Stunden betragen.",
    "The adjustment is too large.": "Der Eintrag ist zu groß.",
    "The date must be on or after the user's start date.":
      "Das Datum muss am oder nach dem Startdatum der Person liegen.",
    "The note is too long.": "Die Notiz ist zu lang.",
    "Invalid leave_days.": "Ungültige Urlaubstage.",
    "An approver (Team lead or Admin) is required for non-admin users.":
      "Für alle Nicht-Admin-Benutzer ist eine Teamleitung oder ein Admin als verantwortliche Person erforderlich.",
    "Approver cannot be the user themselves.":
      "Verantwortliche Person darf nicht dieselbe Person sein.",
    "Approver must be an active Team lead or Admin.":
      "Verantwortliche Person muss eine aktive Teamleitung oder ein Admin sein.",
    "Approver not found.": "Verantwortliche Person nicht gefunden.",
    "Email already exists.": "E-Mail existiert bereits.",
    "First name and last name already exist.":
      "Diese Kombination aus Vorname und Nachname existiert bereits.",
    "User already exists.": "Benutzer existiert bereits.",
    "Could not create user.": "Benutzer konnte nicht angelegt werden.",
    "Could not update user.": "Benutzer konnte nicht aktualisiert werden.",
    "Email already exists or invalid approver.":
      "E-Mail existiert bereits oder verantwortliche Person ist ungültig.",
    "Could not update user (e.g. email conflict).":
      "Benutzer konnte nicht aktualisiert werden (z.B. E-Mail-Konflikt).",
    "Could not update approver.":
      "Verantwortliche Person konnte nicht aktualisiert werden.",
    "You cannot remove your own admin role.":
      "Sie können Ihre eigene Admin-Rolle nicht entfernen.",
    "You cannot delete yourself.": "Sie können sich nicht selbst löschen.",
    "Cannot delete: {count} active user(s) still have this person as their approver. Reassign them first.":
      "Löschen nicht möglich: {count} aktive Benutzer haben diese Person noch als verantwortliche Person. Weisen Sie sie zuerst neu zu.",
    "Cannot delete the last active admin.":
      "Der letzte aktive Administrator kann nicht gelöscht werden.",
    "User not found or inactive.": "Benutzer nicht gefunden oder inaktiv.",
    "Inactive users cannot log in.":
      "Inaktive Benutzer können sich nicht anmelden.",
    // tracks_time
    "Enable time tracking": "Zeiterfassung aktivieren",
    "Enable time tracking for this account":
      "Zeiterfassung für dieses Konto aktivieren",
    "Disable time tracking": "Zeiterfassung deaktivieren",
    "Disable time tracking?": "Zeiterfassung deaktivieren?",
    "When disabled, this admin works in management-only mode (no time entries or absences).":
      "Wenn deaktiviert, arbeitet dieser Admin nur in der Verwaltung (keine Zeiteinträge oder Abwesenheiten).",
    // Error notifications (admin opt-in)
    "Receives notifications about technical system errors":
      "Erhält Benachrichtigungen über technische Fehler vom System",
    "When enabled, this admin is alerted in the app and by email about technical errors.":
      "Wenn aktiviert, wird dieser Admin in der App und per E-Mail über technische Fehler benachrichtigt.",
    "Disabling time tracking hides this user's time entries and absences everywhere in the app instead of deleting them. Submitted entries reset to draft, and pending absence or reopen requests are rejected.":
      "Das Deaktivieren der Zeiterfassung blendet die Zeiteinträge und Abwesenheiten dieses Benutzers überall in der App aus, statt sie zu löschen. Eingereichte Einträge werden auf Entwurf zurückgesetzt, offene Abwesenheits- oder Wiedereröffnungsanfragen werden abgelehnt.",
    'Type "{phrase}" to confirm': 'Geben Sie "{phrase}" zur Bestätigung ein',
    "I understand": "Ich verstehe",
    "Cannot log time on a day with an approved absence ({kind}). Please cancel or adjust the absence first.":
      "An einem Tag mit genehmigter Abwesenheit ({kind}) kann keine Zeit erfasst werden. Bitte stornieren oder ändern Sie zuerst die Abwesenheit.",
    "Invalid time: {time}": "Ungültige Uhrzeit: {time}",
    "Invalid kind": "Ungültiger Typ.",
    "month=YYYY-MM required": "Monat im Format JJJJ-MM erforderlich.",
    "month=YYYY-MM": "Monat im Format JJJJ-MM erforderlich.",
    "Invalid year": "Ungültiges Jahr.",
    "Invalid month": "Ungültiger Monat.",
    year: "Ungültiges Jahr.",
    month: "Ungültiger Monat.",
    date: "Ungültiges Datum.",
    "from must not be after to.": "Von darf nicht nach Bis liegen.",
    "Date range must not exceed 366 days.":
      "Der Zeitraum darf 366 Tage nicht überschreiten.",
    "from is required.": "Von ist erforderlich.",
    "to is required.": "Bis ist erforderlich.",
    "CSV export failed.": "CSV-Export fehlgeschlagen.",
    "Name already exists": "Name existiert bereits.",
    "Holiday already exists": "Feiertag existiert bereits.",
    "An end year requires the recurring option to be enabled.":
      "Ein Endjahr setzt voraus, dass die Wiederholung aktiviert ist.",
    "The recurrence end year cannot be before the holiday's year.":
      "Das Endjahr der Wiederholung darf nicht vor dem Jahr des Feiertags liegen.",
    "Conflict: {message}": "Konflikt: {message}",
    "week_start must be a Monday (ISO).":
      "Wochenbeginn muss ein Montag sein (ISO).",
    "Cannot request edit - this week has no submitted, approved, or rejected entries.":
      "Bearbeitung nicht möglich: Diese Woche enthält keine eingereichten, genehmigten oder abgelehnten Einträge.",
    "A pending edit request already exists (id {id}).":
      "Eine offene Bearbeitungsanfrage existiert bereits (ID {id}).",
    "A pending request for this week already exists.":
      "Für diese Woche existiert bereits eine offene Anfrage.",
    "Request was already resolved by someone else.":
      "Anfrage wurde bereits von jemand anderem bearbeitet.",
    "Leave balance unavailable.": "Urlaubsstand nicht verfügbar.",
    "Overtime data unavailable.": "Überstundendaten nicht verfügbar.",
    "Overtime overview": "Überstundenübersicht",
    "This month: {value}": "Diesen Monat: {value}",
    Submissions: "Einreichungen",
    "Could not check submission status.":
      "Einreichungen konnte nicht geprüft werden.",
    "Auto-approve edit requests": "Bearbeitungsanfragen automatisch genehmigen",
    // Flextime chart
    "Flextime balance": "Gleitzeitkontostand",
    "Flextime opening balance": "Gleitzeitkontostand Anfang",
    "Flextime closing balance": "Gleitzeitkontostand Ende",
    "Daily diff": "Tagesdifferenz",
    Weekend: "Wochenende",
    Weekends: "Wochenenden",
    "Last 30 days": "Letzte 30 Tage",
    "Last 90 days": "Letzte 90 Tage",
    "Last 6 months": "Letzte 6 Monate",
    "Last year": "Letztes Jahr",
    "Custom range": "Benutzerdefinierter Zeitraum",
    Range: "Bereich",
    "From cannot be after To.": "Von kann nicht nach Bis liegen.",
    "Select an employee.": "Mitarbeiter auswählen.",
    All: "Alle",
    "CSV export is only available for a single employee.":
      "CSV-Export ist nur für einzelne Mitarbeitende möglich.",
    "Category required.": "Kategorie erforderlich.",
    // Hours unit
    hours_unit: "Std.",
    "{value}{unit}": "{value} {unit}",
    "{hours} / week": "{hours} / Woche",
    "Open calendar": "Kalender öffnen",
    "Open time picker": "Uhrzeitauswahl öffnen",
    "Invalid date": "Ungültiges Datum.",
    "Invalid date.": "Ungültiges Datum.",
    "end_date must be >= start_date.": "Von kann nicht nach Bis liegen.",
    "Absence range exceeds one year.":
      "Der Abwesenheitszeitraum darf ein Jahr nicht überschreiten.",
    "Absence must include at least one workday.":
      "Die Abwesenheit muss mindestens einen Arbeitstag enthalten.",
    "Non-sick absences cannot overlap days with logged time. Please remove or reject the time entries first.":
      "Nicht-Krank-Abwesenheiten dürfen sich nicht mit Tagen mit gebuchter Zeit überschneiden. Bitte entfernen oder verwerfen Sie die Zeiteinträge zuerst.",
    you: "Sie",
    // Overlap / absence conflict
    "Conflict: Overlap with existing absence":
      "Konflikt: Überschneidung mit bestehender Abwesenheit.",
    "Conflict: Overlap with existing absence.":
      "Konflikt: Überschneidung mit bestehender Abwesenheit.",
    "Overlap with existing absence":
      "Überschneidung mit bestehender Abwesenheit.",
    "Overlap with existing absence.":
      "Überschneidung mit bestehender Abwesenheit.",
    // Time entry errors
    "Entry date is before user start date.":
      "Eintragsdatum liegt vor dem Startdatum des Benutzers.",
    "Overlap with an existing entry.":
      "Überschneidung mit einem bestehenden Eintrag.",
    "This entry would mean {stretch} of work in a row without a break; at most {limit} are allowed. Leave a break of at least {rest} min or shorten the entry.":
      "Dieser Eintrag würde {stretch} Arbeitszeit am Stück ergeben. Erlaubt sind höchstens {limit} ohne Pause. Bitte planen Sie eine Pause von mindestens {rest} Min. ein oder kürzen Sie den Eintrag.",
    "Entries in the future are not allowed.":
      "Einträge in der Zukunft sind nicht erlaubt.",
    "Editing would create overlapping draft entries.":
      "Bearbeitung würde überschneidende Entwürfe erzeugen.",
    "End time must be after start time.":
      "Endzeit muss nach der Startzeit liegen.",
    "End time cannot be in the future.":
      "Endzeit darf nicht in der Zukunft liegen.",
    "Comment too long (max 2000).": "Kommentar zu lang (max. 2000).",
    "Comment too long.": "Kommentar zu lang.",
    "Category not found.": "Kategorie nicht gefunden.",
    "Category is inactive.": "Kategorie ist inaktiv.",
    "Only drafts can be deleted.": "Nur Entwürfe können gelöscht werden.",
    "Only draft entries can be edited. Submit a week edit request to make the whole week editable again.":
      "Nur Entwürfe können direkt bearbeitet werden. Bitte fordern Sie eine Bearbeitung der Woche an, um die gesamte Woche wieder bearbeitbar zu machen.",
    "Only submitted entries can be approved.":
      "Nur eingereichte Wochen können genehmigt werden.",
    "Only submitted entries can be rejected.":
      "Nur eingereichte Wochen können abgelehnt werden.",
    "Entry was already reviewed by someone else.":
      "Woche wurde bereits von jemand anderem geprüft.",
    "Reason too long.": "Begründung zu lang.",
    "Reason required.": "Begründung erforderlich.",
    // Absence errors
    "Absence start date is before user start date.":
      "Abwesenheitsbeginn liegt vor dem Startdatum des Benutzers.",
    "Cannot edit.": "Bearbeitung nicht möglich.",
    "Absence was already reviewed by someone else.":
      "Abwesenheit wurde bereits von jemand anderem geprüft.",
    "Only requested absences can be approved.":
      "Nur beantragte Abwesenheiten können genehmigt werden.",
    "Only requested absences can be rejected.":
      "Nur beantragte Abwesenheiten können abgelehnt werden.",
    "Only requested absences and auto-approved sick absences can be cancelled.":
      "Nur beantragte oder genehmigte Abwesenheiten können storniert werden.",
    "Only requested absences can be cancelled.":
      "Nur beantragte oder genehmigte Abwesenheiten können storniert werden.",
    "Only requested or approved absences can be cancelled.":
      "Nur beantragte oder genehmigte Abwesenheiten können storniert werden.",
    "Only approved absences can be revoked.":
      "Nur genehmigte Abwesenheiten können widerrufen werden.",
    "Approved absences cannot change type.":
      "Genehmigte Abwesenheiten können den Typ nicht ändern.",
    "Sick absences cannot change type.":
      "Krankmeldungen können den Typ nicht ändern.",
    "Sick leave cannot be backdated more than 30 days.":
      "Krankmeldungen können nicht mehr als 30 Tage rückdatiert werden.",
    // Reopen request errors
    "Request is not pending.": "Anfrage ist nicht ausstehend.",
    "Yes, cancel absence": "Ja, Abwesenheit stornieren",
    // Calendar: work-time categories + public holiday
    "Public holiday": "Feiertag",
    Absent: "Abwesend",
    // Reports help tooltips
    "As of {date}": "Stand: {date}",
    help_team_report:
      "Eine Zeile pro Person, die bis zum Monatsende angefangen hat. Der Gleitzeitkontostand zählt nur genehmigte Wochen und gilt zum Datum darunter. Die Monatsdifferenz vergleicht Ist- und Soll-Stunden der genehmigten Wochen des Monats, dazu Korrekturen durch Admins. Die Urlaubsspalten zeigen die bis heute genommenen / die genehmigten, noch kommenden Tage des Monats. „Alle Wochen eingereicht“ heißt: Jede bisher fällige Woche ist eingereicht, bei Personen ohne Wochenstunden alles, was sie gebucht haben. Eine Woche ist ab ihrem Freitag fällig.",
    help_category_breakdown:
      "Zeigt die Verteilung der erfassten Stunden auf die verschiedenen Kategorien.",
    help_absence_report:
      "Zeigt Abwesenheitseinträge über einen gewählten Zeitraum mit Typverteilung. Abgelehnte und stornierte Abwesenheiten werden nicht angezeigt.",
    help_logged:
      "Alle in diesem Zeitraum auf Arbeitskategorien gebuchten Stunden, auch Entwürfe und noch nicht genehmigte Stunden, nach Abzug einer automatischen Pause. Abgelehnte Einträge zählen nicht. Das Soll darunter zählt die Arbeitstage bis einschließlich heute.",
    help_employee_details:
      "Zeigt detaillierte Informationen über einen Mitarbeiter einschließlich Saldo und Statistiken.",
    help_my_balance:
      "Überblick über deinen aktuellen Gleitzeitstand und deine Einreichungen. Der Gleitzeitstand zählt nur genehmigte Stunden und reicht bis zum Ende deiner letzten vollständig genehmigten Woche — das Datum steht darunter. Stunden aus Wochen, die noch offen oder noch nicht genehmigt sind, sind noch nicht enthalten.",
    help_flextime_chart:
      "Verlauf deines kumulierten Gleitzeitkontostands über den gewählten Zeitraum. Gezählt werden nur genehmigte Stunden bis zum Ende deiner letzten vollständig genehmigten Woche — danach verläuft die Kurve flach.",
    "Show explanation": "Erklärung anzeigen",
    help_cost_type_none:
      "Der Tag ist entschuldigt: Es muss keine Zeit erfasst werden, das Arbeitssoll für den Tag entfällt. Es wird weder ein Tageskonto noch Gleitzeit verbraucht — die Stunden müssen also nicht nachgearbeitet werden. Wird an einem solchen Tag trotzdem Zeit gebucht (möglich bei Kategorien mit automatischer Genehmigung, z. B. vormittags gearbeitet, mittags krankgemeldet), zählen diese Stunden voll als Plus auf dem Gleitzeitkonto. Ob der Tag bezahlt wird, entscheidet die Lohnabrechnung und nicht die Anwendung: Fortbildung ist normalerweise bezahlt, unbezahlter Urlaub nicht.",
    help_cost_type_vacation:
      "Jeder genehmigte Tag wird vom Tageskonto dieser Kategorie abgezogen — einschließlich eines Übertrags aus dem Vorjahr und dessen Verfallsfrist. Das Arbeitssoll für den Tag entfällt, der Gleitzeitstand bleibt unverändert.",
    help_cost_type_flextime:
      "Mitarbeitende haben frei, das Arbeitssoll für den Tag bleibt aber bestehen. Der Tag senkt den Gleitzeitstand dadurch um ein Tagessoll — so wird Gleitzeit abgebaut. Es werden keine Tage eines Tageskontos verbraucht. Die Anwendung prüft den Gleitzeitstand bei der Beantragung und noch einmal bei der Genehmigung, damit der eingestellte Mindeststand nicht unterschritten wird.",
    help_auto_approve_past:
      "Anträge mit Startdatum heute oder in der Vergangenheit werden automatisch genehmigt (ohne Freigabe durch eine vorgesetzte Person). Zeitbuchungen am selben Tag bleiben erlaubt (z. B. „vormittags gearbeitet, mittags krankgemeldet“). Rückdatieren ist auf 30 Tage begrenzt. Typische Verwendung: Krankmeldung.",
    help_unpaid:
      "Nur verfügbar, wenn die Kategorie nichts verbraucht: markiert Tage dieser Kategorie als unbezahlt, sodass sie das Gehalt mindern. Bei bezahlten freien Tagen, die zufällig weder Urlaub noch Gleitzeit verbrauchen — etwa Sonderurlaub oder bezahlte Fortbildung —, bitte nicht aktivieren: Diese wirken sich nicht aufs Gehalt aus und dürfen nicht in der monatlichen Lohnmeldung erscheinen. Krankmeldungen erscheinen unabhängig von dieser Einstellung immer in der Lohnmeldung, da sie für die Krankenkassen-Erstattung gesondert behandelt werden müssen.",
    help_medical_certificate_relevant:
      "Abwesenheiten dieser Kategorie zählen für die Schwelle durchgehender Krankheitstage, die in den Admin-Einstellungen konfiguriert ist. Sobald ein durchgehender Krankheitszeitraum diese Schwelle erreicht, werden die betroffenen Anträge als eAU-pflichtig markiert. Unabhängig von den obigen Optionen — eine Kategorie kann sich wie eine Krankmeldung verhalten, ohne dies zu zählen, oder umgekehrt.",
    help_submission_status:
      "Zeigt, wie viele Wochen des gewählten Zeitraums eingereicht sind. Eine Woche zählt als eingereicht, egal an wie vielen Tagen gebucht wurde; eine Woche, die über Anfang oder Ende des Zeitraums hinausragt, zählt als ganze Woche. Wochen, in denen nichts einzureichen war, zählen nicht mit, etwa wenn von der Woche nur ein Wochenende in den Zeitraum fällt oder wenn Feiertage und Abwesenheiten alle ihre Arbeitstage abdecken. Die laufende Woche zählt ab ihrem Freitag mit, wenn sie praktisch vorbei ist und eingereicht werden kann.",
    Approvals: "Genehmigungen",
    "All approved": "Alle genehmigt",
    Incomplete: "Unvollständig",
    "All submitted": "Alles eingereicht",
    "All submitted and approved": "Alles eingereicht und genehmigt",
    "All submitted (approvals pending)":
      "Alles eingereicht (Genehmigungen ausstehend)",
    "Weeks missing": "Wochen fehlen",
    help_submissions_card:
      "Wer den Monat abgeschlossen hat: alles eingereicht und genehmigt, eingereicht und auf Entscheidung wartend, oder noch offen. Eine nicht eingereichte Woche gilt ab ihrem Freitag als fehlend. Teamleitungen sehen die Personen, die sie genehmigen. \u00dcber die Lohnmeldung sagt die Kachel nichts \u2014 daf\u00fcr gibt es eine eigene.",
    "{absences} absences · {people} people with hours":
      "{absences} Abwesenheiten · {people} Personen mit Stunden",
    "still running": "l\u00e4uft noch",
    "{ready} of {total} ready": "{ready} von {total} bereit",
    "Ready to send": "Bereit zum Versand",
    "Still missing": "Es fehlt noch",
    "The report is sent automatically once all of these are settled.":
      "Die Meldung wird automatisch versendet, sobald alles hiervon erledigt ist.",
    sent: "versendet",
    "What this month is shaping up to report.":
      "Was sich f\u00fcr diesen Monat abzeichnet.",
    "What this month's report contained.":
      "Was die Meldung dieses Monats enthielt.",
    "What this month's report will contain.":
      "Was die Meldung dieses Monats enthalten wird.",
    "Nothing to report for this month.":
      "F\u00fcr diesen Monat gibt es nichts zu melden.",
    "Working days and hours": "Arbeitstage und Stunden",
    "Corrections to earlier months": "Korrekturen fr\u00fcherer Monate",
    "Reported later": "Nachtr\u00e4glich gemeldet",
    "Cancelled absences": "Stornierte Abwesenheiten",
    "Review earlier payroll reports and correct any affected declarations.":
      "Fr\u00fchere Lohnmeldungen pr\u00fcfen und betroffene Angaben korrigieren.",
    "Absences requiring review": "Abwesenheiten zur Pr\u00fcfung",
    "Check earlier reports to determine the absence days for these periods.":
      "Fr\u00fchere Meldungen pr\u00fcfen und die Abwesenheitstage f\u00fcr diese Zeitr\u00e4ume bestimmen.",
    "Absences recorded after the report for their own month had already been sent. They go into this month's report with the days they actually cover.":
      "Abwesenheiten, die erst erfasst wurden, nachdem die Meldung f\u00fcr ihren eigenen Monat schon verschickt war. Sie kommen mit den Tagen, die sie tats\u00e4chlich betreffen, in die Meldung dieses Monats.",
    "Working time that changed after the report for its month was sent. Positive hours add time and negative hours reduce it. This report lists each correction under the day it belongs to.":
      "Arbeitszeiten, die nach dem Versand der Meldung ihres Monats ge\u00e4ndert wurden. Positive Stunden erh\u00f6hen die gemeldete Zeit, negative Stunden mindern sie. Diese Meldung f\u00fchrt jede Korrektur unter dem betroffenen Tag auf.",
    "{days} days": "{days} Tage",
    "{submitted} of {total} weeks": "{submitted} von {total} Wochen",
    "Current week: still open": "Aktuelle Woche: noch offen",
    "Current week: draft": "Aktuelle Woche: Entwurf",
    "Current week: partially submitted":
      "Aktuelle Woche: teilweise eingereicht",
    "Current week: needs revision": "Aktuelle Woche: zur Überarbeitung",
    "Who is absent": "Wer ist abwesend",
    "No absences this week.": "Keine Abwesenheiten diese Woche.",
    "Employee Details": "Mitarbeiterdetails",
    "Total days": "Tage gesamt",
    Flextime: "Gleitzeit",
    "Flextime Reduction": "Gleitzeitabbau",
    Filter: "Filter",
    Hide: "Ausblenden",
    "Show all": "Alle anzeigen",
    "Hide all": "Alle ausblenden",
    // Reports help (English defaults)
    // (English keys fall through)
    // Audit log
    audit_table_users: "Benutzer",
    audit_table_absences: "Abwesenheit",
    audit_table_time_entries: "Zeiteintrag",
    audit_table_time_entry_weeks: "Zeiterfassungswoche",
    audit_table_categories: "Kategorie",
    audit_table_holidays: "Feiertag",
    audit_table_sessions: "Sitzung",
    audit_table_notifications: "Benachrichtigung",
    audit_table_app_settings: "Einstellung",
    audit_table_reopen_requests: "Bearbeitungsanfrage",
    audit_table_flextime_adjustments: "Gleitzeiteintrag",
    audit_action_created: "Erstellt",
    audit_action_updated: "Bearbeitet",
    audit_action_deleted: "Gelöscht",
    audit_action_approved: "Genehmigt",
    audit_action_auto_approved: "Automatisch genehmigt",
    audit_action_rejected: "Abgelehnt",
    audit_action_cancelled: "Storniert",
    audit_action_status_changed: "Status geändert",
    audit_action_team_settings_updated: "Team-Einstellung geändert",
    audit_action_password_reset: "Passwort zurückgesetzt",
    audit_action_deactivated: "Deaktiviert",
    audit_action_archived: "Archiviert",
    audit_action_restored: "Wiederhergestellt",
    audit_action_reopened: "Bearbeitung freigegeben",
    audit_action_reversed: "Storniert",
    Before: "Vorher",
    After: "Nachher",
    For: "Für",
    Setting: "Einstellung",
    Value: "Wert",
    "Week start": "Wochenbeginn",
    Data: "Daten",
    Summary: "Zusammenfassung",
    // Admin settings
    "Time format": "Uhrzeitformat",
    "Default weekly hours": "Standard-Wochenstunden",
    "Generate password": "Passwort generieren",
    "Password (min 12 chars)": "Passwort (mind. 12 Zeichen)",
    "The registration email is queued for sending.":
      "Die Registrierungs-E-Mail wird für den Versand vorgemerkt.",
    "The email with the new password is queued for sending.":
      "Die E-Mail mit dem neuen Passwort wird für den Versand vorgemerkt.",
    "No email was sent! Email / SMTP is not configured.":
      "Es wurde keine E-Mail gesendet! E-Mail / SMTP ist nicht konfiguriert.",
    "You must deliver this password to the user in person!":
      "Sie müssen dieses Passwort persönlich an den Benutzer übergeben!",
    "User created.": "Benutzer erstellt.",
    "Password reset.": "Passwort zurückgesetzt.",
    "Temporary password:": "Temporäres Passwort:",
    // Team Settings
    "Edit Requests": "Bearbeitungsanfragen",
    "When enabled for a user, their edit requests are automatically approved. No one is notified and no emails are sent.":
      "Wenn aktiviert, werden die Bearbeitungsanfragen des Benutzers automatisch genehmigt. Niemand wird benachrichtigt und es werden keine E-Mails versendet.",
    "Time Submissions": "Zeiteinreichungen",
    "When enabled for a user, their submitted weeks are automatically approved. No one is notified and no emails are sent.":
      "Wenn aktiviert, werden die eingereichten Wochen des Benutzers automatisch genehmigt. Niemand wird benachrichtigt und es werden keine E-Mails versendet.",
    "Auto-approve submissions": "Einreichungen automatisch genehmigen",
    // Notification polling
    // (no new keys needed)
    "Carryover from {year}": "Übertrag aus {year}",
    "Expired on {date}": "Verfallen am {date}",
    "Expires on {date}": "Verfällt am {date}",
    "Carryover expiry date (MM-DD)": "Verfallsdatum für den Übertrag (MM-TT)",
    "Time submission deadline": "Einreichungsfrist",
    "Submission deadline day of month": "Stichtag (Tag des Monats)",
    "e.g. 5": "z.B. 5",
    "Users will be notified on this day of each month if they have unsubmitted time entries for previous months. Leave empty to disable. (1\u201328)":
      "Benutzer werden an diesem Tag jedes Monats benachrichtigt, wenn sie noch nicht eingereichte Wochen aus Vormonaten haben. Leer lassen zum Deaktivieren. (1\u201328)",
    // Auto break deduction settings
    "Automatic break deduction": "Automatischer Pausenabzug",
    "Enable automatic break deduction": "Automatischen Pausenabzug aktivieren",
    "When enabled, a break is automatically deducted from time entries that form a continuous work block meeting or exceeding the configured threshold.":
      "Wenn aktiviert, wird automatisch eine Pause von Zeiteintr\u00e4gen abgezogen, die einen zusammenh\u00e4ngenden Arbeitsblock bilden, der die konfigurierte Schwelle erreicht oder \u00fcberschreitet.",
    "Break threshold (hours)": "Pausenschwelle (Stunden)",
    "After how many consecutive hours a break is deducted.":
      "Nach wie vielen zusammenh\u00e4ngenden Arbeitsstunden eine Pause abgezogen wird.",
    "Break deduction (minutes)": "Pausenabzug (Minuten)",
    "How many minutes are deducted per qualifying work block.":
      "Wie viele Minuten pro qualifizierendem Arbeitsblock abgezogen werden.",
    "e.g. 6": "z.B. 6",
    "e.g. 30": "z.B. 30",
    "Please enter the break threshold.": "Bitte Pausenschwelle eingeben.",
    "Please enter the break deduction minutes.": "Bitte Pausenabzug eingeben.",
    "Second threshold (hours)": "Zweite Schwelle (Stunden)",
    "Optional. If the work block reaches this duration, the second deduction applies instead of the first.":
      "Optional. Wird diese Dauer erreicht, gilt der zweite Abzug anstelle des ersten.",
    "Second deduction (minutes)": "Zweiter Abzug (Minuten)",
    "Total minutes deducted when the second threshold is reached.":
      "Gesamte Minuten, die beim Erreichen der zweiten Schwelle abgezogen werden.",
    "e.g. 9 (optional)": "z. B. 9 (optional)",
    "e.g. 45 (optional)": "z. B. 45 (optional)",
    "Please enter both second threshold and second deduction, or leave both empty.":
      "Bitte beide Felder der zweiten Stufe ausfüllen oder beide leer lassen.",
    "Forbid entries with too long work time in a row":
      "Einträge mit zu langer Arbeitszeit am Stück verbieten",
    "When enabled, a time entry cannot be saved if it would mean more work in a row than the break threshold without a break. This applies to new entries and to later changes of their times.":
      "Wenn aktiviert, kann ein Zeiteintrag nicht gespeichert werden, wenn dadurch mehr Arbeitszeit am Stück als die Pausenschwelle ohne Pause entstünde.",
    "Minimum break length (minutes)": "Mindestlänge einer Pause (Minuten)",
    "A pause counts as a break only from this length. Shorter pauses are part of the work in a row. The Working Hours Act (ArbZG §4) sets 15 minutes.":
      "Eine Unterbrechung gilt erst ab dieser Länge als Pause. Kürzere Unterbrechungen zählen zur Arbeitszeit am Stück. Das Arbeitszeitgesetz (§ 4 ArbZG) sieht 15 Minuten vor.",
    "e.g. 15": "z.B. 15",
    "Please enter the minimum break length as a whole number of minutes between 1 and 480.":
      "Bitte die Mindestlänge einer Pause als ganze Minutenzahl zwischen 1 und 480 eingeben.",
    Break: "Pause",
    "Break too short: {taken}/{required} min":
      "Pause zu kurz: {taken}/{required} Min.",
    Override: "Abweichung",
    days: "Tage",
    workday: "Arbeitstag",
    workdays: "Arbeitstage",
    Set: "Setzen",
    // "Not enough flextime balance..." and "Cannot change absence category
    // cost type..." are translated earlier in this block (near the absence
    // category dialog strings). Don't re-declare them — eslint no-dupe-keys.
    "Absence Request Details": "Details des Abwesenheitsantrags",
    "Show details": "Details anzeigen",
    "Requested at": "Beantragt am",
    "Forgot password?": "Passwort vergessen?",
    "Enter your email to receive a password reset link.":
      "Geben Sie Ihre E-Mail-Adresse ein, um einen Link zum Zurücksetzen zu erhalten.",
    "Send reset link": "Reset-Link senden",
    "Sending...": "Wird gesendet...",
    "If your email address is registered, you will receive a reset link shortly.":
      "Falls Ihre E-Mail-Adresse registriert ist, erhalten Sie in Kürze einen Reset-Link.",
    "Back to sign in": "Zurück zur Anmeldung",
    "Choose a new password for your account.":
      "Wählen Sie ein neues Passwort für Ihr Konto.",
    "New password": "Neues Passwort",
    "Set new password": "Neues Passwort festlegen",
    "Password reset successfully. Please sign in.":
      "Passwort erfolgreich zurückgesetzt. Bitte melden Sie sich an.",
    password_reset_unavailable:
      "Passwort-Reset ist nicht verfügbar. Bitte wenden Sie sich an den Administrator.",
    reset_token_expired:
      "Dieser Reset-Link ist abgelaufen. Bitte fordern Sie einen neuen an.",
    reset_token_invalid:
      "Dieser Reset-Link ist ungültig oder wurde bereits verwendet.",
    account_deactivated:
      "Ihr Konto wurde deaktiviert. Bitte wenden Sie sich an Ihren Administrator.",
    account_archived:
      "Ihr Konto wurde archiviert. Bitte wenden Sie sich an Ihren Administrator.",
    "Account active": "Konto aktiv",
    "User activated.": "Benutzer aktiviert.",
    // Reports - labels and team report columns
    "Employee report": "Mitarbeiterbericht",
    "Export timesheet": "Export Stundennachweis",
    "Export team PDF": "Team-PDF exportieren",
    future_period_no_time_data:
      "Dieser Zeitraum liegt vollständig in der Zukunft — Stunden- und Gleitzeitdaten erscheinen, sobald er beginnt.",
    team_table_month_only:
      "Die Teamübersichtstabelle ist nur in der Monatsansicht verfügbar.",
    report_range_too_long:
      "Der gewählte Zeitraum ist zu lang. Bitte wählen Sie einen Zeitraum von einem Jahr oder weniger.",
    "Flextime balance as of": "Gleitzeitkontostand per",
    "Monthly diff": "Monatsdifferenz",
    "Sick days": "Krankheitstage",
    "All weeks submitted": "Alle Wochen eingereicht",
    // Dashboard request detail labels
    Approval: "Genehmigung",
    Change: "Änderung",
    "Edit Request Details": "Details der Bearbeitungsanfrage",
    "Absence Type": "Abwesenheitstyp",
    "Request Type": "Anfragetyp",
    Changes: "Änderungen",
    "Diff unavailable for this request.":
      "Änderungen nicht verfügbar für diese Anfrage.",
    Empty: "Leer",
    Week: "Woche",
    // --- Nextcloud upload settings ---
    "Nextcloud Backups": "Nextcloud-Backup",
    "Database backups": "Datenbank-Backups",
    Timesheets: "Stundenzettel",
    "Upload database backups": "Datenbank-Backups hochladen",
    "Upload timesheets": "Stundenzettel hochladen",
    "Nextcloud share link": "Nextcloud-Freigabelink",
    "Password (optional)": "Passwort (optional)",
    "Upload day (1-28)": "Tag für den Upload (1-28)",
    "Days between backups": "Tage zwischen Backups",
    "Upload now": "Jetzt hochladen",
    "Uploading...": "Wird hochgeladen...",
    "Upload started.": "Upload gestartet.",
    "Upload failed.": "Upload fehlgeschlagen.",
    "Back up now": "Jetzt sichern",
    "Requesting...": "Wird angefordert...",
    "Backup requested.": "Sicherung angefordert.",
    "Backup request failed.": "Anfrage fehlgeschlagen.",
    "Last backup: {time}": "Letzte Sicherung: {time}",
    "No backup has run yet.": "Es wurde noch keine Sicherung durchgeführt.",
    "The backup runs in the background and usually starts within a few seconds.":
      "Die Sicherung läuft im Hintergrund und startet normalerweise innerhalb weniger Sekunden.",
    "A Nextcloud share URL is required to enable database backup upload.":
      "Bitte einen Nextcloud-Link für die Backups eingeben.",
    "The 10 latest backups stay on this server; older ones are deleted. Files in Nextcloud are not deleted automatically.":
      "Die 10 neuesten Backups bleiben auf diesem Server; ältere werden gelöscht. Dateien in Nextcloud werden nicht automatisch gelöscht.",
    "Uploads the previous month's timesheets on the selected day. If submissions or approvals are missing, the upload happens later automatically.":
      "Lädt am gewählten Tag die Stundenzettel des Vormonats hoch. Fehlen Einreichungen oder Genehmigungen, erfolgt der Upload später automatisch.",
    // --- Lohnmeldung ---
    "Payroll Report": "Lohnmeldung",
    "Automatic delivery": "Automatischer Versand",
    "Send the payroll report automatically": "Lohnmeldung automatisch senden",
    "Sends the previous month's report as a PDF on the selected day. If working hours are not approved yet or absences are still undecided, it is sent later automatically. Email must be set up first.":
      "Sendet die Lohnmeldung für den Vormonat am gewählten Tag als PDF. Sind noch Arbeitszeiten nicht genehmigt oder Abwesenheiten nicht entschieden, erfolgt der Versand später automatisch. Der E-Mail-Versand muss eingerichtet sein.",
    Recipients: "Empfänger",
    "Enter one email address per line. Everyone receives the same report.":
      "Eine E-Mail-Adresse pro Zeile. Alle erhalten dieselbe Lohnmeldung.",
    "Send day (1-28)": "Versandtag (1-28)",
    Content: "Inhalt",
    "Shows each absence and its number of workdays.":
      "Zeigt jede Abwesenheit und die Zahl der Arbeitstage.",
    "Sick and unpaid categories are included automatically. You can change this under Categories.":
      "Kategorien für Krankheit und unbezahlte Abwesenheiten sind automatisch enthalten. Änderungen sind unter Kategorien möglich.",
    "Workdays and hours": "Arbeitstage und Stunden",
    "Shows each person's workdays and approved hours. Hours are also shown as a decimal.":
      "Zeigt Arbeitstage und genehmigte Stunden je Person. Die Stunden erscheinen zusätzlich als Dezimalzahl.",
    Assistants: "Aushilfen",
    "All other employees": "Alle übrigen Mitarbeitenden",
    inactive: "inaktiv",
    "Send now": "Jetzt senden",
    "Send {month} now": "{month} jetzt senden",
    "Sends the current state of the named month right away, with the times approved so far. It does not replace the automatic delivery — the complete report is still sent on the selected day.":
      "Sendet sofort den aktuellen Stand des genannten Monats mit den bisher genehmigten Zeiten. Das ersetzt nicht den automatischen Versand — die vollständige Meldung wird am gewählten Tag trotzdem verschickt.",
    "{month} sent.": "{month} gesendet.",
    "Nothing to send for {month} — no approved times yet.":
      "Für {month} gibt es nichts zu senden — noch keine genehmigten Zeiten.",
    "Nothing to send for {month} — nobody to report on.":
      "Für {month} gibt es niemanden zu melden.",
    "Nothing sent for {month} — nobody has finished the month.":
      "Für {month} wurde nichts versendet — noch niemand hat den Monat abgeschlossen.",
    "Email is not set up, so nothing could be sent.":
      "Der E-Mail-Versand ist nicht eingerichtet, es konnte nichts gesendet werden.",
    "Automatic sending of the payroll report is now off.":
      "Der automatische Versand der Lohnmeldung ist jetzt ausgeschaltet.",
    "Nothing to send for {month} — nothing to report.":
      "Für {month} gibt es nichts zu melden.",
    "Nothing was sent for {month}.": "Für {month} wurde nichts versendet.",
    // --- Lohnmeldung: einbezogene Personen ---
    "People included": "Einbezogene Personen",
    "All employees and assistants": "Alle Mitarbeitenden und Aushilfen",
    "Administrators never appear in the payroll report.":
      "Administratoren erscheinen nie in der Lohnmeldung.",
    except: "außer",
    "Anyone ticked here is left out of the report and does not hold up its delivery.":
      "Wer hier angehakt ist, wird in der Lohnmeldung nicht berücksichtigt und hält den Versand nicht auf.",
    "No people to select.": "Keine Personen zur Auswahl.",
    "{included} of {total} people included":
      "{included} von {total} Personen einbezogen",
    // --- Lohnmeldung: Dashboard-Kachel ---
    "{ready} of {total} done": "{ready} von {total} fertig",
    "{ready} of {total} up to date": "{ready} von {total} ohne R\u00fcckstand",
    "{count} not submitted": "{count} nicht eingereicht",
    "{count} waiting for approval": "{count} warten auf Genehmigung",
    "Go to approvals": "Zu den Genehmigungen",
    "Team submissions": "Team-Einreichungen",
    "{month} sent": "{month} versendet",
    "Nothing left to do this month.": "Diesen Monat ist nichts mehr zu tun.",
    "Show {month}": "{month} anzeigen",
    "No people in this month.": "Keine Personen in diesem Monat.",
    Done: "Fertig",
    "Up to date": "Kein R\u00fcckstand",
    "Not submitted": "Nicht eingereicht",
    help_payroll_report:
      "Die Lohnmeldung f\u00fcr den Vormonat wird am Tag {day} des Monats kurz nach Mitternacht automatisch versendet. Sie wartet nur auf noch nicht genehmigte Arbeitszeiten, die in der Meldung erscheinen, auf noch nicht entschiedene lohnrelevante Abwesenheiten oder auf Daten vor dem Eintrittsdatum einer Person und wird jede Nacht erneut gepr\u00fcft. Die separate Karte Team-Einreichungen zeigt, wer noch Wochen abschlie\u00dfen muss.",
    "A recipient address is required to enable the payroll report.":
      "Bitte mindestens einen Empfänger eingeben.",
    "The payroll report is not enabled.":
      "Der automatische Versand ist ausgeschaltet.",
    "No recipient address configured for the payroll report.":
      "Es wurde kein Empfänger eingetragen.",
    "Email delivery is not configured; the payroll report cannot be sent.":
      "Vor dem Versand muss der E-Mail-Versand eingerichtet werden.",
    "Invalid payroll report recipient.": "Bitte die Empfängeradresse prüfen.",
    "payroll_report_day_of_month must be between 1 and 28.":
      "Der Versandtag muss zwischen 1 und 28 liegen.",
    "Select at least one section for the payroll report.":
      "Bitte mindestens einen Inhalt auswählen.",
    "Email must be set up before the payroll report can be enabled.":
      "Vor dem Einschalten muss der E-Mail-Versand eingerichtet werden.",
    "Category not available for you.":
      "Diese Kategorie ist für Sie nicht verfügbar.",
    "Absence category not available for you.":
      "Diese Abwesenheitskategorie ist für Sie nicht verfügbar.",
    "Available to employees": "Verfügbar für Mitarbeiter",
    "Unknown employee id.": "Unbekannte Mitarbeiter-ID.",
    "Unknown category id.": "Unbekannte Kategorie-ID.",
    "Unknown absence category id.": "Unbekannte Abwesenheitskategorie-ID.",
    "Team leads": "Teamleitungen",
    "Allow team leads to create assistant users":
      "Teamleitungen erlauben, Aushilfen anzulegen",
    'When enabled, team leads get a restricted Users tab where they may only create and manage "Assistant" users assigned to them. No other role can be created there. Disabled by default.':
      'Wenn aktiviert, erhalten Teamleitungen einen eingeschränkten Benutzer-Tab, auf dem sie nur ihnen zugewiesene Benutzer mit Rolle "Aushilfe" anlegen und verwalten können. Andere Rollen können dort nicht angelegt werden. Standardmäßig deaktiviert.',
    "You can only manage assistants assigned to you.":
      "Sie können nur Ihnen zugewiesene Aushilfen verwalten.",
    "You will be set as their approver.":
      "Sie werden als deren Genehmiger festgelegt.",
    // --- User archive / restore ---
    "Archive user?": "Benutzer archivieren?",
    Archive: "Archivieren",
    "User archived.": "Benutzer archiviert.",
    "Archived Users": "Archivierte Benutzer",
    "Archived on {date}": "Archiviert am {date}",
    Restore: "Wiederherstellen",
    "Restore user?": "Benutzer wiederherstellen?",
    "User restored.": "Benutzer wiederhergestellt.",
    "No archived users.": "Keine archivierten Benutzer.",
    "This account will be deactivated and the user will no longer be able to log in. All data is preserved and the account can be restored later.":
      "Dieses Konto wird deaktiviert und der Benutzer kann sich nicht mehr anmelden. Alle Daten bleiben erhalten und das Konto kann später wiederhergestellt werden.",
    "This user approves {n} active user(s). Choose a replacement approver for each.":
      "Dieser Benutzer genehmigt {n} aktive(n) Benutzer. Wähle für jeden einen Ersatz-Genehmiger.",
    "Replacement approver for {name}": "Ersatz-Genehmiger für {name}",
    "Select approver": "Genehmiger auswählen",
    "All users must have a replacement approver assigned.":
      "Alle Benutzer müssen einen Ersatz-Genehmiger erhalten.",
    "Restore this archived account? The user will receive a temporary password and must change it on first login.":
      "Dieses archivierte Konto wiederherstellen? Der Benutzer erhält ein temporäres Passwort und muss es beim ersten Login ändern.",
    "New start date (optional)": "Neues Startdatum (optional)",
    "Reset start date to avoid flextime gap":
      "Startdatum zurücksetzen, um Gleitzeitlücke zu vermeiden",
    "Keep original start date": "Ursprüngliches Startdatum beibehalten",
    "If the account was archived for an extended period, resetting the start date prevents a large negative flextime balance from accumulating during the absence.":
      "Wenn das Konto längere Zeit archiviert war, verhindert das Zurücksetzen des Startdatums einen großen negativen Gleitzeitkontosaldo.",
    "Approver required for non-admin users.":
      "Genehmiger ist für Nicht-Admin-Benutzer erforderlich.",
    "User has historical data. Use archive instead.":
      "Benutzer hat historische Daten. Bitte stattdessen archivieren.",
    "System Log": "Systemprotokoll",
    "Log entry": "Protokolleintrag",
    "No log entries.": "Keine Protokolleinträge.",
    Warning: "Warnung",
    Source: "Quelle",
    Previous: "Zurück",
    Next: "Weiter",
    "Page {page} of {count}": "Seite {page} von {count}",
  },
};

// --- Language store ---

function hasLanguage(language) {
  return Object.prototype.hasOwnProperty.call(LANGUAGES, language);
}
export function resolveLanguage(language) {
  return hasLanguage(language) ? language : DEFAULT_LANGUAGE;
}

function readStored() {
  try {
    return resolveLanguage(
      localStorage.getItem(STORAGE_KEY) || DEFAULT_LANGUAGE,
    );
  } catch {
    return DEFAULT_LANGUAGE;
  }
}

export const language = writable(readStored());

language.subscribe((lang) => {
  try {
    localStorage.setItem(STORAGE_KEY, lang);
  } catch {}
  if (typeof document !== "undefined") {
    document.documentElement.lang = lang;
  }
});

// --- Core translation helpers ---

// Replaces {placeholder} tokens in a template string with values from params.
function interpolate(template, params) {
  return template.replace(/\{(\w+)\}/g, (_, key) =>
    params[key] == null ? `{${key}}` : String(params[key]),
  );
}

export function translate(lang, key, params = {}) {
  const tpl = TRANSLATIONS[lang]?.[key] ?? key;
  return interpolate(tpl, params);
}

// --- Error message localization ---

// Regex patterns for backend error messages that carry dynamic values.
// Each entry maps a pattern to a translation key and optionally transforms
// the captured groups into interpolation params.
const ERROR_PATTERNS = Object.freeze([
  {
    pattern: /^Password must be at least (?<min>\d+) characters\.$/,
    key: "Password must be at least {min} characters.",
  },
  {
    pattern:
      /^Cannot delete: (?<count>\d+) active user\(s\) still have this person as their approver\. Reassign them first\.$/,
    key: "Cannot delete: {count} active user(s) still have this person as their approver. Reassign them first.",
  },
  {
    pattern:
      /^Cannot log time on a day with an approved absence \((?<kind>[^)]+)\)\. Please cancel or adjust the absence first\.$/,
    key: "Cannot log time on a day with an approved absence ({kind}). Please cancel or adjust the absence first.",
    params(match) {
      return { kind: absenceKindLabel(match.groups.kind) };
    },
  },
  {
    // The server states minutes; the page shows durations the way it shows
    // every other duration, in hours.
    pattern:
      /^This entry would mean (?<stretch>\d+) min of work in a row without a break; at most (?<limit>\d+) min are allowed\. Leave a break of at least (?<rest>\d+) min or shorten the entry\.$/,
    key: "This entry would mean {stretch} of work in a row without a break; at most {limit} are allowed. Leave a break of at least {rest} min or shorten the entry.",
    params(match) {
      const { stretch, limit, rest } = match.groups;
      return {
        stretch: formatHours(Number(stretch) / 60),
        limit: formatHours(Number(limit) / 60),
        rest,
      };
    },
  },
  {
    pattern: /^Invalid time: (?<time>.+)$/,
    key: "Invalid time: {time}",
  },
  {
    pattern: /^A pending edit request already exists \(id (?<id>\d+)\)\.$/,
    key: "A pending edit request already exists (id {id}).",
  },
  {
    pattern:
      /^Cannot request edit [-\u2013\u2014] this week has no submitted, approved, or rejected entries\.$/,
    key: "Cannot request edit - this week has no submitted, approved, or rejected entries.",
  },
]);

function normalizedErrorMessage(message) {
  return String(message || "Error")
    .replace(/\s+/g, " ")
    .trim();
}

function translateDirectOrPattern(lang, message) {
  const direct = translate(lang, message);
  if (direct !== message) return direct;

  for (const item of ERROR_PATTERNS) {
    const match = message.match(item.pattern);
    if (!match) continue;
    return translate(
      lang,
      item.key,
      item.params ? item.params(match, lang) : match.groups,
    );
  }

  return null;
}

export function localizeErrorMessage(message, lang = get(language)) {
  const normalized = normalizedErrorMessage(message);
  const translated = translateDirectOrPattern(lang, normalized);
  if (translated) return translated;

  const conflictPrefix = "Conflict: ";
  if (normalized.startsWith(conflictPrefix)) {
    const detail = normalized.slice(conflictPrefix.length).trim();
    const translatedDetail = translateDirectOrPattern(lang, detail) || detail;
    return translate(lang, "Conflict: {message}", {
      message: translatedDetail,
    });
  }

  const smtpPrefix = "SMTP_CONNECTION_FAILED:";
  if (normalized.startsWith(smtpPrefix)) {
    const detail = normalized.slice(smtpPrefix.length).trim();
    return translate(lang, "SMTP connection test failed") + ": " + detail;
  }

  const payrollPrefix = "PAYROLL_SEND_FAILED:";
  if (normalized.startsWith(payrollPrefix)) {
    const detail = normalized.slice(payrollPrefix.length).trim();
    return (
      translate(lang, "The payroll report could not be sent") + ": " + detail
    );
  }

  return normalized;
}

// --- Reactive translation store ---

// `$t(key, params?)` is the primary translation function used in Svelte components.
export const t = derived(
  language,
  ($lang) => (key, params) => translate($lang, key, params),
);

// --- Utility exports ---

export function setLanguage(lang) {
  language.set(resolveLanguage(lang));
}
export function getLanguage() {
  return get(language);
}
export function getLocale() {
  return LANGUAGES[get(language)]?.locale || LANGUAGES[DEFAULT_LANGUAGE].locale;
}

// Format a number using the current locale's decimal separator.
// Uses Intl.NumberFormat so any locale added to LANGUAGES is handled automatically.
export function fmtDecimal(value, fractionDigits = 1) {
  return new Intl.NumberFormat(getLocale(), {
    minimumFractionDigits: fractionDigits,
    maximumFractionDigits: fractionDigits,
  }).format(value);
}

// Parse a locale-formatted decimal string back to a JS number.
// Detects the decimal separator by position: the separator that appears last is
// treated as the decimal point (e.g. "1.234,56" → comma is decimal, "1,234.56"
// → period is decimal). This makes the function accept both "2,5" and "2.5"
// regardless of the current locale, so users who accidentally type the wrong
// separator are still handled correctly.
export function parseDecimal(value) {
  if (value === "" || value == null) return NaN;
  const str = String(value).trim();
  const lastComma = str.lastIndexOf(",");
  const lastPeriod = str.lastIndexOf(".");
  if (lastComma > lastPeriod) {
    // Comma is the decimal separator (e.g. "1.234,56" or "2,57")
    return parseFloat(str.replace(/\./g, "").replace(",", "."));
  }
  // Period is the decimal separator (e.g. "1,234.56" or "2.57")
  return parseFloat(str.replace(/,/g, ""));
}

export function formatDayCount(value) {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    return value;
  }
  return fmtDecimal(value, value % 1 === 0 ? 0 : 1);
}

export function roleLabel(role) {
  const labels = {
    employee: "Employee",
    assistant: "Assistant",
    team_lead: "Team lead",
    admin: "Admin",
  };
  return translate(get(language), labels[role] || role);
}
export function statusLabel(status) {
  const labels = {
    draft: "Draft",
    submitted: "Submitted",
    approved: "Approved",
    rejected: "Rejected",
    partial: "Partial",
    requested: "Requested",
    cancelled: "Cancelled",
    cancellation_pending: "Cancellation pending",
    open: "Open",
  };
  return translate(get(language), labels[status] || status);
}
export function hoursUnit() {
  const result = translate(get(language), "hours_unit");
  return result === "hours_unit" ? "h" : result;
}

export function formatHours(value) {
  // When a raw number is passed, apply locale-aware decimal formatting.
  // Strings (e.g. pre-formatted HH:MM values like "+5:30") are passed through as-is.
  const formatted = typeof value === "number" ? fmtDecimal(value, 2) : value;
  return translate(get(language), "{value}{unit}", {
    value: formatted,
    unit: hoursUnit(),
  });
}

export function auditTableLabel(tableName) {
  const key = `audit_table_${tableName}`;
  const result = translate(get(language), key);
  // If no translation found, key is returned as-is; fallback to capitalized name
  return result === key
    ? tableName.replace(/_/g, " ").replace(/\b\w/g, (c) => c.toUpperCase())
    : result;
}

export function auditActionLabel(action) {
  const key = `audit_action_${action}`;
  const result = translate(get(language), key);
  return result === key
    ? action.replace(/_/g, " ").replace(/\b\w/g, (c) => c.toUpperCase())
    : result;
}

// Module-level cache populated by setAbsenceCategoryCache (called from App.svelte).
// Avoids importing the Svelte store directly, which causes module-isolation
// issues in tests that vi.mock("svelte").
let _absenceCategoryCache = [];

export function setAbsenceCategoryCache(categories) {
  _absenceCategoryCache = categories || [];
}

// Render an absence category's display label for a given slug.
//
// The store-backed cache only carries ACTIVE categories (the
// `/absence-categories` endpoint that populates it intentionally hides
// inactive ones from the request dialog), so a slug from an absence whose
// category has since been deactivated would otherwise resolve to the raw
// slug. Callers that have access to the absence's stored category name
// (e.g. via audit-log payloads, calendar entry responses, etc.) should
// pass it as `fallbackName` — we then translate it via the regular table
// so seeded categories like "Vacation" still localize to "Urlaub" in German.
export function absenceKindLabel(kind, fallbackName) {
  const cat = _absenceCategoryCache.find((c) => c.slug === kind);
  if (cat) return translate(get(language), cat.name);
  if (fallbackName) return translate(get(language), fallbackName);
  return translate(get(language), kind);
}
