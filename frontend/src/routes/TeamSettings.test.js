// Tests for the TeamSettings page. Team leads / admins use this page to
// enable or disable "auto-approve submissions" and "auto-approve edit
// requests" per employee. When enabled, an employee's timesheet submission
// or reopen request is approved automatically without requiring the
// approver to take action manually (and silently: no notifications or
// emails are sent). Tests verify:
//   - The roster loads and renders with the correct labels
//   - Toggling a checkbox calls the correct API endpoint
//   - A returned current-user row is labelled with "(you)"

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import TeamSettings from "./TeamSettings.svelte";
import { currentUser } from "../stores.js";
import { setLanguage } from "../i18n.js";

const apiMock = vi.hoisted(() => vi.fn());

vi.mock("svelte", async () => {
  return await import("../../node_modules/svelte/src/index-client.js");
});

vi.mock("../api.js", () => ({
  api: apiMock,
}));

async function settle() {
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
  await Promise.resolve();
}

async function waitForText(target, text, timeout = 5000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    if (target.textContent?.includes(text)) return;
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error(`Text not found: "${text}"`);
}

const adminRows = [
  {
    user_id: 1,
    first_name: "Alice",
    last_name: "Lead",
    role: "admin",
    email: "alice@example.com",
    allow_reopen_without_approval: false,
    allow_submission_without_approval: false,
  },
  {
    user_id: 2,
    first_name: "Bob",
    last_name: "Emp",
    role: "employee",
    email: "bob@example.com",
    allow_reopen_without_approval: true,
    allow_submission_without_approval: true,
  },
];

const sampleRows = [adminRows[1]];

// The page orders people by role, not as the server sent them, so a test finds
// a person's row by their name.
function rowOf(target, firstName) {
  return [...target.querySelectorAll(".team-setting-row")].find((row) =>
    row.textContent.includes(firstName),
  );
}

function boxesOf(row) {
  return [...row.querySelectorAll('input[type="checkbox"]')];
}

describe("TeamSettings", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
    currentUser.set({
      id: 1,
      role: "team_lead",
      permissions: { is_admin: false },
    });
    apiMock.mockReset();
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  it("renders the Auto-approval heading", async () => {
    apiMock.mockResolvedValue(sampleRows);
    component = mount(TeamSettings, { target });
    await waitForText(target, "Bob");
    expect(target.querySelector("h1").textContent).toBe("Auto-approval");
  });

  it("gives every person one box for weeks and one for edit requests", async () => {
    apiMock.mockResolvedValue(adminRows);
    currentUser.set({ id: 1, role: "admin", permissions: { is_admin: true } });
    component = mount(TeamSettings, { target });
    await waitForText(target, "Bob");

    const rows = [...target.querySelectorAll(".team-setting-row")];
    expect(rows).toHaveLength(2);
    for (const row of rows) {
      const captions = [...row.querySelectorAll("label")].map((label) =>
        label.textContent.trim(),
      );
      expect(captions).toEqual(["Weeks", "Edit requests"]);
    }
    // Alice has neither, Bob has both.
    const ticked = (firstName) =>
      boxesOf(rowOf(target, firstName)).map((box) => box.checked);
    expect(ticked("Alice")).toEqual([false, false]);
    expect(ticked("Bob")).toEqual([true, true]);
  });

  it("does not let a team lead change their own row", async () => {
    // Only somebody above them may let a lead approve their own weeks.
    apiMock.mockResolvedValue(adminRows);
    component = mount(TeamSettings, { target });
    await waitForText(target, "Bob");

    // The signed-in lead is Alice (user 1); Bob is somebody she approves.
    const ownBoxes = boxesOf(rowOf(target, "Alice"));
    const otherBoxes = boxesOf(rowOf(target, "Bob"));
    expect(ownBoxes).toHaveLength(2);
    expect(otherBoxes).toHaveLength(2);
    expect(ownBoxes.every((box) => box.disabled)).toBe(true);
    expect(otherBoxes.some((box) => box.disabled)).toBe(false);
  });

  it("renders each team member's name in the list", async () => {
    apiMock.mockResolvedValue(adminRows);
    component = mount(TeamSettings, { target });
    await waitForText(target, "Alice");
    await waitForText(target, "Bob");
  });

  it("marks a returned current-user row with '(you)'", async () => {
    currentUser.set({
      id: 1,
      role: "admin",
      permissions: { is_admin: true },
    });
    apiMock.mockResolvedValue(adminRows);
    component = mount(TeamSettings, { target });
    await waitForText(target, "you");
  });

  it("shows 'No data.' when the team list is empty", async () => {
    // An empty roster means no team members have been added yet or the
    // requester has no team to manage. A clear message avoids confusion.
    apiMock.mockResolvedValue([]);
    component = mount(TeamSettings, { target });
    await waitForText(target, "No data.");
  });

  it("shows the loading indicator before data arrives", async () => {
    // The loading state prevents the "No data." message from briefly
    // flashing before the first API response arrives.
    let resolveLoad;
    apiMock.mockReturnValue(
      new Promise((r) => {
        resolveLoad = r;
      }),
    );
    component = mount(TeamSettings, { target });
    await settle();
    expect(target.textContent).toContain("Loading...");
    resolveLoad(sampleRows);
    await waitForText(target, "Bob");
  });

  it("calls the team-settings PUT endpoint when a checkbox is toggled", async () => {
    // Each toggle immediately saves to the backend. If the save fails, the
    // page re-fetches server state to keep the UI in sync with reality.
    apiMock.mockResolvedValue(sampleRows);
    component = mount(TeamSettings, { target });
    await waitForText(target, "Bob");

    // One row per person with two boxes: "Weeks" first, then "Edit requests".
    // Bob is the only row here, and both of his boxes start ticked.
    const checkboxes = target.querySelectorAll('input[type="checkbox"]');
    expect(checkboxes).toHaveLength(2);
    const bobWeeksCheckbox = checkboxes[0];
    bobWeeksCheckbox.click();
    await settle();
    await settle();

    const putCall = apiMock.mock.calls.find(
      ([path, opts]) =>
        typeof path === "string" &&
        path.startsWith("/team-settings/") &&
        opts?.method === "PUT",
    );
    expect(putCall).toBeTruthy();
    expect(putCall[0]).toBe("/team-settings/2");
    // Only the box that was clicked is sent. The other one could be outdated
    // by now, and sending it would undo what somebody else changed.
    expect(putCall[1].body).toEqual({
      allow_submission_without_approval: false,
    });
  });
});
