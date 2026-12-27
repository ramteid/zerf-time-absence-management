// Shared building blocks for the e2e spec files.
//
// The suite is split into one numbered spec file per scenario/role (see
// e2e/README.md for the full list and execution order). Anything that more
// than one spec file needs — signing in, completing the forced first-login
// password change, driving the app's custom date/time picker widgets, and a
// small on-disk store for credentials/sessions created in one file and
// consumed by another — lives here instead of being copy-pasted into each
// spec. When adding a new spec file, prefer extending this module over
// re-implementing one of these interactions locally.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect } from "@playwright/test";

// __dirname isn't available in ESM, so derive it from this module's own URL.
const __dirname = path.dirname(fileURLToPath(import.meta.url));
// Gitignored (see .gitignore) — holds per-role Playwright storageState JSON
// files and the shared credentials.json. Created fresh on every run by
// run.sh's ephemeral Docker stack, so nothing here needs to survive restarts.
const AUTH_DIR = path.join(__dirname, "..", ".auth");
fs.mkdirSync(AUTH_DIR, { recursive: true });

const CREDENTIALS_FILE = path.join(AUTH_DIR, "credentials.json");

// Path to the storageState file for a given role ("admin", "team_lead",
// "employee", "assistant"). A spec file that needs to act as an
// already-onboarded role resumes its session with:
//   test.use({ storageState: storageStatePath("employee") });
// instead of signing in again — Playwright restores the session cookie into
// a fresh browser context, and the app's own boot sequence (App.svelte calling
// GET /auth/me) re-populates the in-memory CSRF token, so no further setup is
// needed beyond a plain `page.goto("/")`.
export function storageStatePath(role) {
  return path.join(AUTH_DIR, `${role}.json`);
}

// Small on-disk store for credentials created by one spec file and consumed
// by another — most importantly, the temporary password an admin/team-lead
// reads off the "Temporary password:" dialog when creating a user, which a
// later spec file needs in order to perform that user's very first login
// (before any session/storageState exists for them yet).
//
// Each role's existing entry is overwritten once that user changes their own
// password (see changeTempPassword below), so the file always reflects the
// password actually in effect server-side. A plain JSON file is sufficient
// because the whole suite runs in a single Playwright worker — there is never
// concurrent access to this file from two specs at once.
export function readCredentials() {
  try {
    return JSON.parse(fs.readFileSync(CREDENTIALS_FILE, "utf8"));
  } catch {
    // First call of the run: file doesn't exist yet. Treat as empty.
    return {};
  }
}

export function writeCredential(role, email, password) {
  const all = readCredentials();
  all[role] = { email, password };
  fs.writeFileSync(CREDENTIALS_FILE, JSON.stringify(all, null, 2));
}

// Returns an ISO date string (YYYY-MM-DD) offset from "today" by `days`
// (negative = past, positive = future). Used throughout the suite to derive
// dates relative to whenever the suite happens to run, e.g.:
//   - a negative offset backdates a new user's contract start date so they
//     have bookable past weekdays (time entries can't be in the future, and
//     never before the user's start date);
//   - positive offsets push absence requests safely into the future so they
//     never collide with each other or with already-booked time entries.
// The date is the local one, and playwright.config.js sets the local time
// zone to the app's, so "today" here is the app's today. toISOString() would
// give the UTC date instead, which is still yesterday for the first hour or
// two after midnight in Berlin.
export function isoOffset(days) {
  const date = new Date();
  date.setDate(date.getDate() + days);
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${date.getFullYear()}-${month}-${day}`;
}

// All holiday dates (YYYY-MM-DD) known to the app for the current and next
// calendar year — the seeded nationwide public holidays plus any manually
// created ones. Shared by freeHolidayDate and bookableDateOffset; targets are
// always within ~6 months of today, so two years of data always cover them.
//
// `request` is any authenticated Playwright APIRequestContext (e.g.
// page.request); GET /holidays is readable by any signed-in user.
async function holidayDates(request) {
  const currentYear = new Date().getFullYear();
  const taken = new Set();
  for (const year of [currentYear, currentYear + 1]) {
    const response = await request.get(`/api/v1/holidays?year=${year}`);
    if (!response.ok()) continue;
    for (const holiday of await response.json())
      taken.add(holiday.holiday_date);
  }
  return taken;
}

// Returns a future ISO date (YYYY-MM-DD), at least `minOffsetDays` out, on
// which an absence can actually be booked: not a Saturday/Sunday and not a
// public holiday. Needed for absence dates — the backend rejects absence
// ranges without a single workday ("Absence must include at least one
// workday"), and fixed offsets from "today" break in two calendar-dependent
// ways:
//   - week-multiple offsets (28/35/42) keep the weekday of "today", so a
//     suite run on a weekend puts every request on a weekend;
//   - any offset can land on a seeded public holiday (e.g. a late-November
//     run puts +28 on Dec 25), which counts as zero workdays just the same.
// Walking forward to the first bookable day makes the dates deterministic
// regardless of when the suite runs. Callers' offsets are spaced ≥ 5 days
// apart and holidays are sparse, so the small forward shifts can never make
// two ranges collide. The weekday is derived from the ISO string itself, so it
// is always the weekday of exactly the date returned.
export async function bookableDateOffset(request, minOffsetDays) {
  const holidays = await holidayDates(request);
  for (let offset = minOffsetDays; offset <= minOffsetDays + 60; offset++) {
    const iso = isoOffset(offset);
    const weekday = new Date(`${iso}T00:00:00Z`).getUTCDay();
    if (weekday !== 6 && weekday !== 0 && !holidays.has(iso)) return iso;
  }
  throw new Error(
    `no bookable date found within 60 days of offset ${minOffsetDays}`,
  );
}

// The days of the employee's absence requests (05, reviewed and checked in
// 06, 09, 10 and 11), all inside one calendar year.
//
// The absences page and the personal report show one year at a time, and the
// absences page jumps to the year of a request just saved. Fixed offsets of
// four to seven weeks put the later requests into January from mid-November
// on, and every later view then missed some of them. Here each request gets
// its own week, starting a week out; when the rest of this year cannot hold
// them all, the whole set moves to the next January. The result depends only
// on the day and the holiday calendar, so every spec computes the same dates.
export async function employeeAbsenceDates(request) {
  const holidays = await holidayDates(request);
  const addDays = (iso, days) => {
    const date = new Date(`${iso}T00:00:00Z`);
    date.setUTCDate(date.getUTCDate() + days);
    return date.toISOString().slice(0, 10);
  };
  const isBookable = (iso) => {
    const weekday = new Date(`${iso}T00:00:00Z`).getUTCDay();
    return weekday !== 6 && weekday !== 0 && !holidays.has(iso);
  };
  const firstBookableFrom = (iso) => {
    let day = iso;
    while (!isBookable(day)) day = addDays(day, 1);
    return day;
  };
  // Each request starts no earlier than a week after the one before it and
  // after the day that one ends, so no two can overlap.
  const datesFrom = (startIso) => {
    const vacationStart = firstBookableFrom(startIso);
    const vacationEnd = firstBookableFrom(addDays(vacationStart, 1));
    const training = firstBookableFrom(addDays(vacationStart, 7));
    const dayOff = firstBookableFrom(addDays(training, 7));
    const education = firstBookableFrom(addDays(dayOff, 7));
    return { vacationStart, vacationEnd, training, dayOff, education };
  };
  let dates = datesFrom(isoOffset(7));
  const year = dates.vacationStart.slice(0, 4);
  if (Object.values(dates).some((iso) => iso.slice(0, 4) !== year)) {
    dates = datesFrom(`${Number(year) + 1}-01-04`);
  }
  return { ...dates, year: Number(dates.vacationStart.slice(0, 4)) };
}

// Opens the absences page on `year` (this year or the next, the two the page
// can show), stepping forward with the page's own "Next year" button.
export async function openAbsencesForYear(page, year) {
  await page.goto("/absences");
  const yearLabel = page.locator(".abs-year-label");
  await expect(yearLabel).toHaveText(/^\d{4}$/);
  if (Number(await yearLabel.innerText()) < year) {
    await page.getByRole("button", { name: "Next year" }).click();
  }
  await expect(yearLabel).toHaveText(String(year));
}

// The day of the assistant's absence request (07, approved in 08 and checked
// in 11), with its year for openAbsencesForYear.
//
// The request dialog suggests today, and an assistant's leave is charged on
// weekdays only: on a weekend or a public holiday the request counts zero
// days and is refused ("Absence must include at least one workday"). So the
// request takes the first bookable day after today. That day is never in last
// week, where 07 books the assistant's shift, which matters because an
// absence on a booked day cannot be approved. From late December on it can
// fall into January; 04 gives the assistant leave for next year as well.
export async function assistantAbsenceDay(request) {
  const day = await bookableDateOffset(request, 1);
  return { day, year: Number(day.slice(0, 4)) };
}

// Returns a *past* ISO date (YYYY-MM-DD) on which an absence can be booked:
// a weekday that isn't a public holiday, searched backwards from
// `startOffsetDays` (negative) and no further back than `minOffsetDays`.
//
// The forward-walking bookableDateOffset above can't serve this: absences that
// have to be *already approved* must lie in the past, because only a past
// absence in an auto-approve category (e.g. Sick) skips the approval step. As
// with every other date in this suite, walking to a real workday instead of
// trusting a fixed offset keeps the suite deterministic no matter which day it
// runs on. The default floor stays inside the 21-day contract backdate
// createUserViaAdminUi applies, so the date is never before the user's start.
export async function pastBookableDateOffset(
  request,
  startOffsetDays = -1,
  minOffsetDays = -14,
) {
  const holidays = await holidayDates(request);
  for (let offset = startOffsetDays; offset >= minOffsetDays; offset--) {
    const iso = isoOffset(offset);
    const weekday = new Date(`${iso}T00:00:00Z`).getUTCDay();
    if (weekday !== 6 && weekday !== 0 && !holidays.has(iso)) return iso;
  }
  throw new Error(
    `no past bookable date found between offsets ${startOffsetDays} and ${minOffsetDays}`,
  );
}

// Returns a past ISO date (YYYY-MM-DD) that falls inside one *specific*
// Monday-Sunday week, expressed relative to the current week — weeksAgo=1
// always lands somewhere in last week, weeksAgo=2 always lands somewhere in
// the week before that, and so on. Never drifts into an adjacent week the
// way a plain day-count walk (pastBookableDateOffset) can once "today" gets
// close to a week boundary.
//
// Needed by specs that assert on the dashboard's week-by-week absence
// navigation (11b): those need several absences pinned to distinct,
// predictable weeks — not merely "sometime in the past" — so that clicking
// "previous week" N times can be asserted to reveal exactly the Nth week's
// data and nothing else.
//
// `preferredWeekday` is 0=Monday..4=Friday. If that day is a public holiday,
// the nearest other weekday within the same Monday-Friday window is used
// instead (order: +1, -1, +2, -2, ...) so the result never leaves the
// requested week.
export async function pastWeekWorkday(
  request,
  weeksAgo,
  preferredWeekday = 2,
) {
  const today = new Date();
  const todayMondayIndex = (today.getDay() + 6) % 7; // 0=Mon..6=Sun
  const baseDelta = preferredWeekday - todayMondayIndex - 7 * weeksAgo;
  const holidays = await holidayDates(request);
  for (const step of [0, 1, -1, 2, -2, 3, -3, 4, -4]) {
    const dayIndex = preferredWeekday + step;
    if (dayIndex < 0 || dayIndex > 4) continue;
    const iso = isoOffset(baseDelta + step);
    if (!holidays.has(iso)) return iso;
  }
  throw new Error(
    `no bookable workday found ${weeksAgo} week(s) ago (holidays block every weekday)`,
  );
}

// Records every uncaught exception and console error the page raises, and
// returns the collected list.
//
// Most of this suite asserts on what is rendered, which silently tolerates a
// component that throws as long as some other element still matches. An
// uncaught render error in Svelte aborts the surrounding subtree, so the
// symptom is a section that just never appears — exactly how the employee
// report's flextime chart failed in production. Asserting this list is empty
// turns that class of failure into a direct, readable error.
export function collectPageErrors(page) {
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(message.text());
  });
  return errors;
}

// Returns a future ISO date (YYYY-MM-DD), at least `minOffsetDays` out, that is
// NOT already occupied by a holiday — so creating a manual holiday on it can
// never hit the holidays.holiday_date UNIQUE constraint.
//
// Why this is needed: 01-bootstrap.spec.js sets the country to DE, which makes
// the backend seed that country's *nationwide* public holidays for the current
// and next year. A manual holiday created on a fixed offset (e.g. isoOffset(60))
// would therefore collide with a seeded holiday whenever "today + offset" lands
// on one — a calendar-dependent flake that only surfaces on a handful of run
// dates per year (e.g. a run on Aug 4 puts +60 on Oct 3, German Unity Day).
// Walking forward from the preferred offset to the first free day makes
// manual-holiday creation deterministic regardless of when the suite runs. It
// also skips any manual holiday a previous (failed, retried) attempt left
// behind, since those are returned by the same GET /holidays query.
export async function freeHolidayDate(request, minOffsetDays) {
  const taken = await holidayDates(request);
  // Nationwide holidays are sparse (<=9/year), so a free day is always found
  // within a couple of steps; the bound is just a defensive guard against an
  // unbounded loop if something ever went badly wrong.
  for (let offset = minOffsetDays; offset <= minOffsetDays + 60; offset++) {
    const iso = isoOffset(offset);
    if (!taken.has(iso)) return iso;
  }
  throw new Error(
    `no free holiday date found within 60 days of offset ${minOffsetDays}`,
  );
}

// Asserts that a toast with `text` appeared, then waits for it to disappear
// again.
//
// Toasts linger ~3.5s (lib/app/toast.js). Two actions that raise the *same*
// message back-to-back therefore put two identical toasts on screen at once,
// and any `getByText(...)` assertion against it fails Playwright's strict mode
// with a multi-match error. Draining the toast between such actions keeps the
// assertion unambiguous — use this instead of asserting the toast inline
// whenever another action raising the same message follows.
export async function expectToastAndWaitForItToClear(page, text) {
  const toast = page.getByText(text);
  await expect(toast).toBeVisible();
  await expect(toast).not.toBeVisible();
}

// Fills the Login form and submits it. Does not wait for the post-login
// redirect — callers should immediately assert on whatever the login lands
// on (the forced /account password-change screen for a temporary password,
// or the user's normal home route otherwise).
export async function signIn(page, email, password) {
  await page.goto("/");
  await page.locator("#email").fill(email);
  await page.locator("#password").fill(password);
  await page.getByRole("button", { name: "Sign in" }).click();
}

// Completes the forced first-login password change every newly created user
// hits on /account (the backend sets must_change_password=true whenever an
// admin/team-lead creates a user or resets/restores one — see AGENTS.md
// "Password reset: One-time 1h tokens, forced change on first login", which
// applies the same way to the temporary password issued at user creation).
//
// After the password is saved, this records the new password in
// credentials.json (so this same user's password is discoverable by any spec
// that might need to log in as them again from scratch) and snapshots the
// now-authenticated browser context as `storageState` under `role`, so later
// spec files can resume this exact session via
// `test.use({ storageState: storageStatePath(role) })` rather than repeating
// the sign-in + password-change dance.
//
// Tolerates being called when the change was already made: a Playwright
// retry re-runs a `beforeAll` that calls this from scratch, signing in again
// with the (already-updated) password a prior, partially-successful attempt
// wrote to credentials.json. The server then has nothing left to force, so
// login lands straight on the normal home route instead of /account —
// waiting for /account unconditionally would hang for the whole hook
// timeout and take the retry down with it.
export async function changeTempPassword(
  page,
  context,
  role,
  email,
  newPassword,
) {
  await page.waitForURL((url) => url.pathname !== "/");
  if (new URL(page.url()).pathname !== "/account") {
    await context.storageState({ path: storageStatePath(role) });
    return;
  }
  await page.locator("#account-new-password").fill(newPassword);
  await page.locator("#account-confirm-password").fill(newPassword);
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Password changed.")).toBeVisible();
  writeCredential(role, email, newPassword);
  await context.storageState({ path: storageStatePath(role) });
}

/**
 * Switch the report's period picker from a month to a freely chosen range.
 *
 * The name is matched exactly: the help button of the Submissions tile carries
 * its whole text as its name, and that text speaks of a custom range as well.
 */
export async function openCustomRange(page) {
  await page.getByRole("button", { name: "Custom range", exact: true }).click();
}

// Drives the app's flatpickr-backed DatePicker (src/DatePicker.svelte)
// directly through its own flatpickr instance, bypassing the calendar UI.
//
// Why not just click calendar days? flatpickr renders a popup calendar that
// has to be opened, then navigated month-by-month to reach the target date,
// then have the right day cell clicked — multiple steps, each a potential
// source of flakiness (the offset dates used across this suite can be months
// away from "today"). Driving the underlying flatpickr instance's setDate()
// API with triggerChange=true fires the exact same onChange callback a real
// click would, which is what actually updates the bound Svelte `value` — so
// this is equivalent to a real user interaction from the component's
// perspective, just without the brittle multi-step navigation.
//
// `altInputId` is the *visible* input's id (DatePicker.svelte assigns the id
// prop to flatpickr's altInput, not to the hidden original input it wraps).
// flatpickr keeps the actual instance on that hidden original input, which
// sits immediately before the altInput in the DOM, hence the
// previousElementSibling lookup.
export async function setDate(page, altInputId, iso) {
  // The DatePicker only builds its flatpickr instance in onMount, which
  // runs a tick after the surrounding route/dialog first renders. Callers
  // that invoke setDate as their very first interaction on a freshly
  // navigated page (no preceding `.fill()` to implicitly wait on) would
  // otherwise race that mount. Waiting for the element to attach makes this
  // safe regardless of what, if anything, ran before it.
  await page.locator(`#${altInputId}`).waitFor({ state: "attached" });
  await page.evaluate(
    ({ altInputId, iso }) => {
      const altInput = document.getElementById(altInputId);
      if (!altInput) throw new Error(`date input not found: ${altInputId}`);
      const original = altInput.previousElementSibling;
      const fp = (original && original._flatpickr) || altInput._flatpickr;
      if (!fp) throw new Error(`flatpickr instance not found: ${altInputId}`);
      fp.setDate(iso, true);
    },
    { altInputId, iso },
  );
  // Confirms the Svelte-bound value actually updated. In English locale (the
  // suite always switches the UI to English in 01-bootstrap.spec.js) the alt
  // display format for a plain date picker is the ISO string itself, so the
  // visible input's value should read back exactly what was set.
  await expect(page.locator(`#${altInputId}`)).toHaveValue(iso);
}

// Waits until a <select> whose options come from an API call has actually been
// filled in, and returns it.
//
// Playwright's actionability checks wait for the *element*, never for its
// options, so a select renders visible and empty for as long as its request is
// in flight. Two things go wrong without this wait: reading the options
// straight away snapshots an empty list, and selecting one by label spins
// until the whole test times out and then blames whatever line it was on. Both
// are timing-dependent, so they surface as rare CI failures on a loaded runner
// rather than reproducibly. Waiting on the options turns either into a bounded
// wait that says which select never filled in.
export async function waitForSelectOptions(scope, selector, minimum = 1) {
  const options = scope.locator(`${selector} option`);
  await expect
    .poll(() => options.count(), {
      message: `waiting for ${selector} to be populated with at least ${minimum} option(s)`,
    })
    .toBeGreaterThanOrEqual(minimum);
  return scope.locator(selector);
}

// Picks an absence type in the absence dialog. The type list is fetched, so
// the select needs the wait above before the label exists to match.
export async function selectAbsenceKind(dialog, label) {
  const select = await waitForSelectOptions(dialog, "#absence-kind");
  await select.selectOption({ label });
}

// Drives the app's custom TimePicker (src/TimePicker.svelte) — a button that
// opens a scrollable "drum" of hour/minute columns — via the keyboard
// digit-entry path the component implements for accessibility. Typing two
// digits for the hour and two for the minute commits that value immediately;
// minutes are snapped to 15-minute steps by the component itself, so callers
// must always pass a quarter-hour value (":00", ":15", ":30", ":45").
//
// The drum is closed through its own "OK" button so the helper exercises the
// same explicit confirmation path as pointer users and waits for it to close.
export async function setTime(page, controlId, hhmm) {
  const display = page.locator(`#${controlId}`);
  const picker = page.locator(`#${controlId}-picker`);
  await display.click();
  // Give the drum a moment to open and move keyboard focus onto itself —
  // openPicker() in TimePicker.svelte focuses it via a setTimeout(…, 0), so a
  // synchronous click-then-type would race that focus move.
  await page.waitForTimeout(60);
  const [hours, minutes] = hhmm.split(":");
  for (const digit of hours) await page.keyboard.press(digit);
  for (const digit of minutes) await page.keyboard.press(digit);
  await picker.locator(".tp-ok").click();
  await expect(picker).toBeHidden();
  await expect(display).toHaveText(hhmm);
}

// Creates a user through the admin's "Add User" dialog and returns the
// generated temporary password shown afterwards.
//
// Lives here rather than in 02-admin-create-users.spec.js because more than
// one spec file needs to onboard somebody: 02 builds the team the suite
// operates on, and 13 adds a person whose contract started early enough to
// land in the previous month's payroll report.
//
// `startDateOffsetDays` backdates the contract start. It must stay negative:
// per the user guide an entry's date has to fall on/after the user's
// start_date, so a future start date would make the account unusable.
export async function createUserViaAdminUi(
  page,
  {
    firstName,
    lastName,
    email,
    role,
    approverEmail,
    startDateOffsetDays = -21,
    // Optional carry-in flextime balance, in hours (e.g. "12.5" or "-4").
    // Only meaningful for non-assistant roles with time tracking on — the
    // dialog itself hides the field otherwise, so passing this for e.g. an
    // assistant would silently do nothing.
    openingBalanceHours = null,
  },
) {
  await page.goto("/settings/users");
  await page.getByRole("button", { name: "Add User" }).click();

  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();

  await dialog.locator("#user-first-name").fill(firstName);
  await dialog.locator("#user-last-name").fill(lastName);
  await dialog.locator("#user-email").fill(email);
  await dialog.locator("#user-role").selectOption(role);

  await setDate(page, "user-start-date", isoOffset(startDateOffsetDays));

  if (openingBalanceHours !== null) {
    await dialog.locator("#user-opening-balance").fill(openingBalanceHours);
  }

  // The approver checklist lists every active team_lead/admin user except
  // the one being created; each row's label includes "(email)", so matching
  // on the approver's email uniquely selects their checkbox regardless of
  // how many other eligible approvers are listed.
  await dialog
    .locator("label", { hasText: approverEmail })
    .locator('input[type="checkbox"]')
    .check();

  // No password is supplied, so the backend generates a random temporary one
  // and the UI surfaces it via TempPasswordDialog.
  await dialog.getByRole("button", { name: "Add User" }).click();

  const tempDialog = page.getByRole("dialog");
  await expect(tempDialog.getByText("Temporary password:")).toBeVisible();
  const password = (
    await tempDialog.locator("strong").first().innerText()
  ).trim();
  // Matches the backend's generated-password length floor (see
  // generate_password() in services/users.rs) — a loose sanity check that we
  // actually read a real generated value, not an empty string.
  expect(password.length).toBeGreaterThanOrEqual(12);
  await tempDialog.getByRole("button", { name: "OK" }).click();

  await expect(page.getByText(`${firstName} ${lastName}`)).toBeVisible();
  return password;
}

// Every list on a settings page (users, categories, the people on the
// auto-approval page) renders one `.zf-list-row` per entry. Returns the row
// that shows `text`, so a spec can reach that entry's own buttons and boxes by
// their accessible name ("Edit", "Archive", ...).
export function settingsListRow(page, text) {
  return page.locator(".zf-list-row", { hasText: text });
}

// Explanations on the settings pages are not on the page itself: each sits
// behind a small info button named after the thing it explains. Opens the one
// belonging to `label` and returns the popup that appears.
export async function openExplanation(page, label) {
  await page
    .getByRole("button", { name: `Show explanation: ${label}`, exact: true })
    .click();
  return page.getByRole("note");
}

// Waits until a settings page shows what is stored. The page puts the stored
// settings into its form once they arrive, so anything entered before that is
// silently replaced. Save stays disabled until then, which makes it the signal.
export async function settingsFormLoaded(page) {
  await expect(
    page.getByRole("button", { name: "Save", exact: true }),
  ).toBeEnabled();
}

// Hostname and port of the SMTP server the e2e stack runs (see
// docker-compose.e2e.yml). The app reaches it over the internal `private`
// network, so this is a container name, not a host address.
export const E2E_SMTP_HOST = "mailpit";
export const E2E_SMTP_PORT = "1025";

// Fills the Settings -> Email form. Does not save — callers decide whether to
// press Save, because saving in the enabled state makes the backend re-verify
// the connection and reject a host it cannot reach.
export async function fillSmtpSettings(
  page,
  { host, port = "587", from, encryption = "starttls", enabled },
) {
  await page.goto("/settings/email");
  await settingsFormLoaded(page);

  // `exact` matters: the box's info button is labelled "Show explanation:
  // Send emails", which a loose label match would pick up as well.
  const enableSmtp = page.getByLabel("Send emails", { exact: true });
  if (enabled) {
    await enableSmtp.check();
  } else {
    await enableSmtp.uncheck();
  }
  await page.locator("#smtp-host").fill(host);
  await page.locator("#smtp-port").fill(port);
  await page.locator("#smtp-from").fill(from);
  await page.locator("#smtp-encryption").selectOption(encryption);
}

// Switches email delivery on against the stack's own SMTP server and saves it.
// Saving with SMTP enabled only succeeds because that server is reachable —
// the backend re-runs its connection test on every enabled save.
//
// Features that require working email (currently the payroll report) cannot be
// configured until this has run.
export async function enableSmtpForE2E(page) {
  await fillSmtpSettings(page, {
    host: E2E_SMTP_HOST,
    port: E2E_SMTP_PORT,
    from: "Zerf <noreply@e2e.test>",
    // Plain SMTP: the stack's mail server is not configured for TLS.
    encryption: "none",
    enabled: true,
  });
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("SMTP settings saved.")).toBeVisible();
}
