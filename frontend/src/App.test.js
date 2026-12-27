// Tests for what happens to the open page when the reader comes back to the
// browser tab. Coming back re-reads the signed-in person; the page must survive
// that, or everything typed into a settings form is gone. It must not survive
// when it is outdated or belongs to somebody else.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import App from "./App.svelte";
import { currentUser, go } from "./stores.js";

const state = vi.hoisted(() => ({
  me: null,
  organizationName: "Forest Kindergarten",
  today: "2026-06-15",
}));

const apiMock = vi.hoisted(() =>
  vi.fn(async (path) => {
    if (path === "/auth/me") return structuredClone(state.me);
    if (path === "/auth/setup-status") return { needs_setup: false };
    if (path === "/settings/public" || path === "/settings") {
      return {
        ui_language: "en",
        time_format: "24h",
        timezone: "Europe/Berlin",
        country: "DE",
        region: "",
        organization_name: state.organizationName,
        default_weekly_hours: 39,
      };
    }
    if (path === "/users/earliest-start-date") {
      return { earliest_start_date: null };
    }
    // Categories, countries, regions: lists this test does not look at.
    return [];
  }),
);

vi.mock("svelte", async () => {
  return await import("../node_modules/svelte/src/index-client.js");
});

// The day the app believes it is, so a test can let one pass.
vi.mock("./format.js", async () => {
  const actual = await vi.importActual("./format.js");
  return { ...actual, appTodayIsoDate: () => state.today };
});

vi.mock("./api.js", async () => {
  const { writable } = await import("svelte/store");
  return {
    api: apiMock,
    csrfToken: writable(null),
    setUnauthorizedHandler: vi.fn(),
    setGateResetHandler: vi.fn(),
    resetUnauthorizedGate: vi.fn(),
  };
});

vi.mock("./notificationService.js", () => ({
  startNotifications: vi.fn(),
  stopNotifications: vi.fn(),
  clearNotifications: vi.fn(async () => {}),
  markAllNotificationsRead: vi.fn(async () => {}),
  markNotificationRead: vi.fn(async () => {}),
  refreshNotifications: vi.fn(async () => {}),
}));

// The page is loaded on demand, so wait for it instead of counting ticks.
async function waitFor(find, description) {
  const deadline = Date.now() + 10000;
  while (Date.now() < deadline) {
    const found = find();
    if (found) return found;
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
  throw new Error(`Not found in time: ${description}`);
}

function callCount(path) {
  return apiMock.mock.calls.filter(([called]) => called === path).length;
}

async function comeBackToTab() {
  const before = callCount("/auth/me");
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => callCount("/auth/me") > before, "second /auth/me call");
  await new Promise((resolve) => setTimeout(resolve, 50));
}

describe("coming back to the browser tab", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    apiMock.mockClear();
    state.organizationName = "Forest Kindergarten";
    state.today = "2026-06-15";
    Object.defineProperty(document, "hidden", {
      configurable: true,
      get: () => false,
    });
    state.me = {
      id: 1,
      first_name: "Ada",
      last_name: "Admin",
      role: "admin",
      home: "/dashboard",
      start_date: "2020-01-01",
      weekly_hours: 0,
      tracks_time: false,
      nav: [],
      permissions: { is_admin: true, can_manage_settings: true },
      csrf_token: "token",
    };
    go("/settings/general", false);
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    delete document.hidden;
    currentUser.set(null);
    go("/", false);
    target.remove();
  });

  async function openGeneralSettings() {
    component = mount(App, { target });
    return waitFor(() => {
      const field = target.querySelector("#settings-org-name");
      return field?.value === "Forest Kindergarten" ? field : null;
    }, "organization name field");
  }

  it("keeps what was typed into a settings page", async () => {
    const field = await openGeneralSettings();
    field.value = "New name";
    field.dispatchEvent(new Event("input", { bubbles: true }));

    await comeBackToTab();

    // The very same field, not a new one that was filled again.
    expect(target.querySelector("#settings-org-name")).toBe(field);
    expect(field.value).toBe("New name");
    expect(callCount("/settings")).toBe(1);
  });

  it("shows a colleague's change on a settings page nobody has touched", async () => {
    // Saving sends the whole form, so an outdated page would undo the change.
    await openGeneralSettings();
    state.organizationName = "River Kindergarten";

    await comeBackToTab();

    await waitFor(
      () =>
        target.querySelector("#settings-org-name")?.value ===
        "River Kindergarten",
      "the colleague's organization name",
    );
  });

  it("starts over when somebody else has signed in in another tab", async () => {
    const field = await openGeneralSettings();
    field.value = "Typed by Ada";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    const categoryLoads = callCount("/categories");

    state.me = { ...state.me, id: 2, first_name: "Grace" };
    await comeBackToTab();

    await waitFor(() => {
      const current = target.querySelector("#settings-org-name");
      return current && current !== field && current.value !== "";
    }, "a new settings page");
    expect(target.querySelector("#settings-org-name").value).toBe(
      "Forest Kindergarten",
    );
    // The categories of the person before are not kept either.
    expect(callCount("/categories")).toBe(categoryLoads + 1);
  });

  it("builds a page anew only on a later day than it was opened", async () => {
    await openGeneralSettings();
    // The next day another page is opened. It knows the new day, so coming
    // back on that same day must not replace it.
    state.today = "2026-06-16";
    go("/account");
    const field = await waitFor(
      () => target.querySelector("#account-new-password"),
      "password field",
    );
    field.value = "half a password";
    field.dispatchEvent(new Event("input", { bubbles: true }));

    await comeBackToTab();
    expect(target.querySelector("#account-new-password")).toBe(field);
    expect(field.value).toBe("half a password");

    state.today = "2026-06-17";
    await comeBackToTab();
    await waitFor(() => {
      const current = target.querySelector("#account-new-password");
      return current && current !== field;
    }, "a new account page");
  });

  it("closes a page the person may no longer open", async () => {
    await openGeneralSettings();

    state.me = {
      ...state.me,
      home: "/account",
      permissions: {},
    };
    await comeBackToTab();

    await waitFor(
      () => !target.querySelector("#settings-org-name"),
      "settings page to close",
    );
    await waitFor(
      () => window.location.pathname === "/account",
      "address of the start page",
    );
  });
});
