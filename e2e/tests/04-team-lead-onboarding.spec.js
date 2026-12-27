// File 4: the team lead's first login (forced password change), their own
// Auto-approval page (where they configure auto-approval for their direct
// reports), and onboarding an assistant they manage directly.
//
// Per docs/user-guide.md, "team lead" is a distinct role from "admin": a
// team lead can only approve/manage users explicitly assigned to them (here,
// the employee and the assistant created below), never the whole org. They
// can also be granted a scoped ability to create/manage "assistant"-role
// users — gated by an admin setting (allow_team_lead_manage_assistants,
// off by default) that is explicitly enabled by
// 03-admin-config.spec.js before this file runs.

import { test, expect } from "@playwright/test";
import {
  changeTempPassword,
  isoOffset,
  readCredentials,
  setDate,
  settingsListRow,
  signIn,
  storageStatePath,
  writeCredential,
} from "./helpers.js";
import { ASSISTANT, EMPLOYEE, TEAM_LEAD } from "./users.js";

const TEAM_LEAD_PASSWORD = "TeamLeadPass789!";

// A manually-managed context/page is needed here (rather than the `page`
// fixture) because this file performs Tom's very first login — using his
// temporary password read from credentials.json — and then needs to keep
// using that same authenticated context across all four tests below (the
// password change must happen before any of the other interactions, and we
// don't want to re-trigger login/password-change in every test() block).
// `changeTempPassword` snapshots this context's storageState once the
// password is set, so *other* files can resume the session without this
// dance — but within this file, we keep using the same context throughout.
let context;
let page;

test.beforeAll(async ({ browser }) => {
  context = await browser.newContext();
  page = await context.newPage();
  const { team_lead } = readCredentials();
  await signIn(page, team_lead.email, team_lead.password);
});

test.afterAll(async () => {
  await context?.close();
});

test("team lead: sign in and change the temporary password", async () => {
  // Same forced-password-change gate every newly created user hits, team
  // leads included — there's nothing role-specific about it.
  await expect(page.getByText("Please change your password.")).toBeVisible();
  await changeTempPassword(
    page,
    context,
    "team_lead",
    TEAM_LEAD.email,
    TEAM_LEAD_PASSWORD,
  );
});

// Resolves once a team-setting save has actually round-tripped. Must be called
// *before* the click that triggers it, so the listener is armed in time.
function waitForTeamSettingSave() {
  return page.waitForResponse(
    (response) =>
      response.request().method() === "PUT" &&
      response.url().includes("/team-settings/") &&
      response.ok(),
  );
}

test("team lead: toggle and revert an auto-approval setting", async () => {
  await page.goto("/settings/team");
  // TeamSettings.svelte lists every user this team lead approves, one row
  // each, with two boxes: "Weeks" (handed-in weeks are approved without
  // anybody looking) and "Edit requests". This test uses the first.
  const checkbox = settingsListRow(page, EMPLOYEE.email).getByLabel("Weeks", {
    exact: true,
  });

  // Toggled on then immediately back off: this only exercises the
  // PUT /team-settings/{user_id} endpoint and its "Settings saved." toast.
  // Leaving it permanently on would auto-approve Eve's week submission in
  // 05-employee-workflows.spec.js, which would silently remove the manual
  // approval coverage that 06-team-lead-approves-employee.spec.js is for —
  // so the round-trip here is deliberate, not an oversight.
  //
  // Each toggle waits for its own PUT to come back rather than for a toast.
  // Toasts linger 3.5s (lib/app/toast.js), so the *first* "Settings saved."
  // is still on screen when the second toggle fires and any toast-based
  // assertion — `.last()` included — matches that stale one and resolves
  // immediately. The test would then finish, the next test would navigate
  // away, and the in-flight revert PUT would be aborted, leaving
  // auto-approval switched ON. That is not a hypothetical: it silently
  // auto-approves Eve's week in 05, whose "Week submitted." toast becomes
  // "Week approved." instead.
  const savedOn = waitForTeamSettingSave();
  await checkbox.check();
  await savedOn;
  await expect(page.getByText("Settings saved.")).toBeVisible();

  const savedOff = waitForTeamSettingSave();
  await checkbox.uncheck();
  await savedOff;
  // Assert the end state itself, so a silently-failed revert cannot pass.
  await expect(checkbox).not.toBeChecked();
});

test("team lead: create an assistant", async () => {
  await page.goto("/settings/team-users");
  await page.getByRole("button", { name: "Add User" }).click();

  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await dialog.locator("#user-first-name").fill(ASSISTANT.firstName);
  await dialog.locator("#user-last-name").fill(ASSISTANT.lastName);
  await dialog.locator("#user-email").fill(ASSISTANT.email);
  await setDate(page, "user-start-date", isoOffset(-21));
  // This dialog is the same UserDialog component used by the admin's "Add
  // Member" flow, but opened with lockedRole="assistant" and
  // apiBase="/team-users" (TeamUsers.svelte): the role field becomes a
  // disabled, pre-filled "Assistant" display, there's no approver checklist
  // (the team lead is implicitly the sole approver), and the request goes
  // to /team-users instead of /users. Nothing else to fill in before
  // submitting.
  await dialog.getByRole("button", { name: "Add User" }).click();

  const tempDialog = page.getByRole("dialog");
  await expect(tempDialog.getByText("Temporary password:")).toBeVisible();
  const password = (
    await tempDialog.locator("strong").first().innerText()
  ).trim();
  await tempDialog.getByRole("button", { name: "OK" }).click();

  await expect(
    page.getByText(`${ASSISTANT.firstName} ${ASSISTANT.lastName}`),
  ).toBeVisible();
  // 07-assistant-workflows.spec.js needs this to perform Amy's first login.
  writeCredential("assistant", ASSISTANT.email, password);
});

// A team lead may not load the category lists, so the dialog creates the
// assistant without naming any category, and the server makes all of them
// available. It once sent empty lists instead: the assistant existed, but could
// book nothing until an admin granted access. This checks the access as an
// admin sees it; 07-assistant-workflows.spec.js then books with it.
test.describe(() => {
  test.use({ storageState: storageStatePath("admin") });

  test("admin: the new assistant may book time and absences", async ({
    page,
  }) => {
    await page.goto("/settings/categories");
    for (const [category, title] of [
      ["Core Duties", "Edit Category"],
      ["Vacation", "Edit Absence Category"],
    ]) {
      await settingsListRow(page, category)
        .getByRole("button", { name: "Edit" })
        .click();
      const dialog = page.getByRole("dialog");
      await expect(dialog.getByText(title)).toBeVisible();
      await expect(
        dialog
          .locator("tr", { hasText: ASSISTANT.firstName })
          .locator('input[type="checkbox"]'),
      ).toBeChecked();
      await dialog.getByRole("button", { name: "Cancel" }).click();
      await expect(dialog).toBeHidden();
    }
  });
});

test("team lead: edit the assistant", async () => {
  await page.goto("/settings/team-users");
  await settingsListRow(page, ASSISTANT.firstName)
    .getByRole("button", { name: "Edit" })
    .click();

  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  // UserDialog forces weekly_hours/workdays_per_week/overtime to 0 and
  // disables those inputs for the assistant role (assistants don't accrue
  // contract hours or overtime), but individual leave-account values remain
  // editable. Changing the first current-year account value proves the
  // account-based update path works for a role-locked dialog too.
  await dialog.locator('[id^="leave-account-"][id$="-current"]').first().fill("25");
  // Next year's value too: from late December on, the assistant's absence
  // request in 07 can fall into January (see assistantAbsenceDay in helpers.js).
  await dialog.locator('[id^="leave-account-"][id$="-next"]').first().fill("25");
  await dialog.getByRole("button", { name: "Save" }).click();

  await expect(page.getByText("User updated.")).toBeVisible();
});
