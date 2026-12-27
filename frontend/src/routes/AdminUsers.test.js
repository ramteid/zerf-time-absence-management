// Tests for the AdminUsers page. Admins manage the team roster here —
// creating new accounts, editing existing ones, and resetting passwords.
// The archive button opens ArchiveUserDialog so all historical data is
// preserved. Tests verify that the list renders correctly, that the
// add/edit dialogs open, and that the archive flow works as expected.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import AdminUsers from "./AdminUsers.svelte";
import { currentUser } from "../stores.js";
import { setLanguage } from "../i18n.js";

const apiMock = vi.hoisted(() => vi.fn());

vi.mock("svelte", async () => {
  return await import("../../node_modules/svelte/src/index-client.js");
});

vi.mock("../api.js", () => ({
  api: apiMock,
  csrfToken: { set: vi.fn() },
}));

// Auto-confirm all confirmation dialogs so tests can reach the API call
// without having to interact with the dialog DOM.
vi.mock("../confirm.js", () => ({
  confirmDialog: vi.fn().mockResolvedValue(true),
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

const sampleUsers = [
  {
    id: 1,
    first_name: "Alice",
    last_name: "Admin",
    role: "admin",
    email: "alice@example.com",
    active: true,
    tracks_time: false,
  },
  {
    id: 2,
    first_name: "Bob",
    last_name: "Employee",
    role: "employee",
    email: "bob@example.com",
    active: true,
    tracks_time: true,
  },
  {
    id: 3,
    first_name: "Carol",
    last_name: "Inactive",
    role: "employee",
    email: "carol@example.com",
    active: false,
    tracks_time: true,
  },
];

describe("AdminUsers", () => {
  let target;
  let component;
  let originalShowModal;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
    currentUser.set({ id: 1, role: "admin", permissions: { is_admin: true } });
    apiMock.mockReset();

    // Intercept showModal so dialogs open without triggering jsdom limitations
    originalShowModal = HTMLDialogElement.prototype.showModal;
    HTMLDialogElement.prototype.showModal = function () {
      this.setAttribute("open", "");
    };
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
    HTMLDialogElement.prototype.showModal = originalShowModal;
  });

  it("renders the Users heading", async () => {
    apiMock.mockResolvedValue(sampleUsers);
    component = mount(AdminUsers, { target });
    await waitForText(target, "Users");
  });

  it("renders a row for each user in the list", async () => {
    // Every team member (active or inactive) must appear in the list so
    // admins can see and manage the complete roster.
    apiMock.mockResolvedValue(sampleUsers);
    component = mount(AdminUsers, { target });
    await waitForText(target, "Alice");
    await waitForText(target, "Bob");
    await waitForText(target, "Carol");
  });

  it("opens the UserDialog when Add User is clicked", async () => {
    // The Add User flow creates a new account. The dialog must open with
    // empty fields, not pre-filled with another user's data.
    apiMock.mockResolvedValue([]);
    component = mount(AdminUsers, { target });
    await waitForText(target, "Users");

    const addBtn = [...target.querySelectorAll("button")].find((b) =>
      b.textContent.includes("Add User"),
    );
    expect(addBtn).not.toBeNull();
    addBtn.click();
    await settle();

    const dialog = target.querySelector("dialog");
    expect(dialog?.hasAttribute("open")).toBe(true);
  });

  it("fetches the full user record before opening the edit dialog", async () => {
    // The edit dialog needs fields that are not in the list response (e.g.
    // approver_ids, leave days). A fresh GET /users/:id is required.
    apiMock.mockResolvedValueOnce(sampleUsers);
    apiMock.mockResolvedValueOnce({ ...sampleUsers[1], approver_ids: [] });
    component = mount(AdminUsers, { target });
    await waitForText(target, "Bob");

    // Row action buttons use the "ghost" style; the "Add User" button uses
    // "primary". The first ghost icon button in the list is Edit-Alice.
    const firstEditBtn = [...target.querySelectorAll("button")].find(
      (b) => b.classList.contains("zf-btn-ghost") && b.querySelector("svg"),
    );
    firstEditBtn?.click();
    await settle();
    await settle();

    const getCall = apiMock.mock.calls.find(
      ([path]) => typeof path === "string" && path.startsWith("/users/"),
    );
    expect(getCall).toBeTruthy();
  });

  it("calls the reset-password endpoint when Reset PW is confirmed", async () => {
    // Resetting a password generates a new temporary credential. The
    // confirmation step prevents accidental resets — the admin must
    // explicitly confirm before the old password is invalidated.
    apiMock.mockResolvedValueOnce(sampleUsers);
    apiMock.mockResolvedValue({ temporary_password: "Temp123!" });
    component = mount(AdminUsers, { target });
    await waitForText(target, "Bob");

    // Every row button is named; the first one found belongs to the first
    // user in the list (Alice, user id 1).
    const resetBtn = target.querySelector('button[title="Reset password"]');
    expect(resetBtn).not.toBeNull();
    expect(resetBtn.getAttribute("aria-label")).toBe("Reset password");
    resetBtn.click();
    await settle();
    await settle();

    const resetCall = apiMock.mock.calls.find(
      ([path, opts]) =>
        typeof path === "string" &&
        path.includes("/reset-password") &&
        opts?.method === "POST",
    );
    expect(resetCall).toBeTruthy();
  });

  it("opens the ArchiveUserDialog when the archive button is clicked", async () => {
    // Archiving replaces permanent deletion: data is preserved so the account
    // can be restored. Clicking the archive button must open the dialog, NOT
    // immediately call the API — the admin can still cancel in the dialog.
    apiMock.mockResolvedValueOnce(sampleUsers);
    // ArchiveUserDialog fetches /users on mount to build the replacement list.
    apiMock.mockResolvedValue(sampleUsers);
    component = mount(AdminUsers, { target });
    await waitForText(target, "Alice");

    // The archive button has title="Archive".
    const archiveBtn = [...target.querySelectorAll("button")].find(
      (b) => b.title === "Archive",
    );
    expect(archiveBtn).not.toBeNull();
    archiveBtn.click();
    await settle();
    await settle();

    // A dialog should now be open.
    const dialog = target.querySelector("dialog");
    expect(dialog?.hasAttribute("open")).toBe(true);
  });

  it("does not expose a Delete permanently button", async () => {
    // Hard-deletion is no longer available through this UI.
    // Archived users can be restored; permanently deleted users cannot.
    apiMock.mockResolvedValue(sampleUsers);
    component = mount(AdminUsers, { target });
    await waitForText(target, "Alice");

    const deleteBtns = [...target.querySelectorAll("button")].filter(
      (b) => b.title === "Delete permanently",
    );
    expect(deleteBtns).toHaveLength(0);
  });

  describe("letting team leads create their own assistants", () => {
    const assistantLabel = "Team leads may create their own assistants";
    let storedSettings;
    let failNextSave;

    beforeEach(() => {
      storedSettings = {
        ui_language: "de",
        time_format: "24h",
        timezone: "Europe/Berlin",
        country: "DE",
        region: "DE-BW",
        allow_team_lead_manage_assistants: false,
        default_weekly_hours: 39,
        auto_break_enabled: true,
      };
      failNextSave = false;
      apiMock.mockImplementation(async (requestPath, options) => {
        if (requestPath === "/users") return sampleUsers;
        if (requestPath === "/users/archived") return [];
        if (requestPath === "/settings" && !options?.method) {
          return { ...storedSettings };
        }
        if (requestPath === "/settings" && options?.method === "PUT") {
          if (failNextSave) throw new Error("Error");
          storedSettings = { ...storedSettings, ...options.body };
          return { ...storedSettings };
        }
        return [];
      });
    });

    function assistantCheckbox() {
      const label = [...target.querySelectorAll("label")].find((element) =>
        element.textContent.includes(assistantLabel),
      );
      return label?.querySelector('input[type="checkbox"]') ?? null;
    }

    function saveCalls() {
      return apiMock.mock.calls.filter(
        ([requestPath, options]) =>
          requestPath === "/settings" && options?.method === "PUT",
      );
    }

    it("saves the moment the box is ticked, without a Save button", async () => {
      component = mount(AdminUsers, { target });
      await waitForText(target, assistantLabel);
      await settle();

      const saveButton = [...target.querySelectorAll("button")].find((button) =>
        button.textContent.includes("Save"),
      );
      expect(saveButton).toBeUndefined();

      assistantCheckbox().click();
      await settle();
      await settle();

      expect(saveCalls()).toHaveLength(1);
      expect(saveCalls()[0][1].body.allow_team_lead_manage_assistants).toBe(
        true,
      );
      expect(assistantCheckbox().checked).toBe(true);
    });

    it("sends only this setting", async () => {
      // Everything else on the settings object belongs to other pages. Left
      // out, the server keeps it — sending it back could overwrite a change
      // made there in the meantime.
      component = mount(AdminUsers, { target });
      await waitForText(target, assistantLabel);
      await settle();

      assistantCheckbox().click();
      await settle();
      await settle();

      expect(saveCalls()[0][1].body).toEqual({
        allow_team_lead_manage_assistants: true,
      });
    });

    it("keeps the box locked while the stored value is unknown", async () => {
      // Unloaded, the box reads "off" whatever is stored. Ticking it would
      // then not say what the admin meant to change.
      const answer = apiMock.getMockImplementation();
      apiMock.mockImplementation(async (requestPath, options) => {
        if (requestPath === "/settings") throw new Error("Error");
        return answer(requestPath, options);
      });
      component = mount(AdminUsers, { target });
      await waitForText(target, assistantLabel);
      await settle();

      expect(assistantCheckbox().disabled).toBe(true);
    });

    it("puts the box back when saving fails", async () => {
      component = mount(AdminUsers, { target });
      await waitForText(target, assistantLabel);
      await settle();

      failNextSave = true;
      assistantCheckbox().click();
      await settle();
      await settle();

      expect(assistantCheckbox().checked).toBe(false);
    });
  });
});
