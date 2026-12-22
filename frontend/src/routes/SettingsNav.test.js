import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import SettingsNav from "./SettingsNav.svelte";
import { path, currentUser } from "../stores.js";
import { setLanguage } from "../i18n.js";
import {
  canOpenSettings,
  firstSettingsPage,
  settingsNavFor,
  settingsRouteAccess,
} from "../lib/app/settingsNav.js";

vi.mock("svelte", async () => {
  return await import("../../node_modules/svelte/src/index-client.js");
});

async function settle() {
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
  await Promise.resolve();
}

// The permissions the server hands out per role (handlers/auth.rs).
const adminUser = {
  id: 1,
  role: "admin",
  permissions: {
    is_admin: true,
    can_manage_settings: true,
    can_manage_users: true,
    can_manage_categories: true,
    can_manage_holidays: true,
    can_view_audit_log: true,
    can_view_logs: true,
    can_manage_team_settings: true,
    can_manage_team_users: false,
  },
};

const leadUser = {
  id: 2,
  role: "team_lead",
  permissions: {
    is_admin: false,
    can_manage_settings: false,
    can_manage_team_settings: true,
  },
};

const leadUserWithAssistantManagement = {
  id: 3,
  role: "team_lead",
  permissions: {
    is_admin: false,
    can_manage_settings: false,
    can_manage_team_settings: true,
    can_manage_team_users: true,
  },
};

const employeeUser = { id: 4, role: "employee", permissions: {} };

describe("settings menu structure", () => {
  it("gives an admin all five groups and twelve pages", () => {
    const groups = settingsNavFor(adminUser);
    expect(groups.map((group) => group.key)).toEqual([
      "Organization",
      "Working time",
      "Team",
      "Monthly reports",
      "System",
    ]);
    const hrefs = groups.flatMap((group) =>
      group.pages.map((page) => page.href),
    );
    expect(hrefs).toEqual([
      "/settings/general",
      "/settings/holidays",
      "/settings/work-rules",
      "/settings/categories",
      "/settings/users",
      "/settings/team",
      "/settings/payroll-report",
      "/settings/timesheets",
      "/settings/email",
      "/settings/backups",
      "/settings/audit-log",
      "/settings/system-log",
    ]);
  });

  it("gives a team lead only the Team group", () => {
    const groups = settingsNavFor(leadUser);
    expect(groups.map((group) => group.key)).toEqual(["Team"]);
    expect(groups[0].pages.map((page) => page.href)).toEqual([
      "/settings/team",
    ]);
  });

  it("adds the scoped Users page for a lead who may manage assistants", () => {
    const groups = settingsNavFor(leadUserWithAssistantManagement);
    expect(groups[0].pages.map((page) => page.href)).toEqual([
      "/settings/team-users",
      "/settings/team",
    ]);
  });

  it("opens the settings on the first page a person may see", () => {
    expect(firstSettingsPage(adminUser)).toBe("/settings/general");
    expect(firstSettingsPage(leadUser)).toBe("/settings/team");
    expect(firstSettingsPage(leadUserWithAssistantManagement)).toBe(
      "/settings/team-users",
    );
    expect(firstSettingsPage(employeeUser)).toBeNull();
  });

  it("knows who has any settings page at all", () => {
    expect(canOpenSettings(adminUser)).toBe(true);
    expect(canOpenSettings(leadUser)).toBe(true);
    expect(canOpenSettings(employeeUser)).toBe(false);
    expect(canOpenSettings(null)).toBe(false);
  });

  it("guards every page with the permission the menu lists it under", () => {
    const access = settingsRouteAccess();
    // Every page an admin sees is open to the admin and closed to an employee.
    for (const group of settingsNavFor(adminUser)) {
      for (const page of group.pages) {
        expect(access[page.href](adminUser)).toBe(true);
        expect(access[page.href](employeeUser)).toBe(false);
      }
    }
    // A team lead gets through to the team pages only.
    expect(access["/settings/team"](leadUser)).toBe(true);
    expect(access["/settings/general"](leadUser)).toBe(false);
    expect(access["/settings/users"](leadUser)).toBe(false);
    expect(access["/settings/team-users"](leadUser)).toBe(false);
    expect(
      access["/settings/team-users"](leadUserWithAssistantManagement),
    ).toBe(true);
  });
});

describe("SettingsNav", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
    path.set("/settings/general");
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  function linkFor(href) {
    return [...target.querySelectorAll("a[data-link]")].find(
      (link) => link.getAttribute("href") === href,
    );
  }

  it("lists every page in its group for an admin", async () => {
    currentUser.set(adminUser);
    component = mount(SettingsNav, { target });
    await settle();

    expect(target.querySelectorAll("a[data-link]").length).toBe(12);
    const headings = [...target.querySelectorAll(".settings-nav-heading")].map(
      (heading) => heading.textContent.trim(),
    );
    expect(headings).toEqual([
      "Organization",
      "Working time",
      "Team",
      "Monthly reports",
      "System",
    ]);
    expect(linkFor("/settings/work-rules").textContent.trim()).toBe("Rules");
    expect(linkFor("/settings/team").textContent.trim()).toBe("Auto-approval");
    expect(linkFor("/settings/backups").textContent.trim()).toBe("Backups");
    expect(linkFor("/settings/timesheets").textContent.trim()).toBe(
      "Timesheets",
    );
  });

  it("offers the same pages in the dropdown for narrow screens", async () => {
    currentUser.set(adminUser);
    path.set("/settings/email");
    component = mount(SettingsNav, { target });
    await settle();

    const select = target.querySelector(".settings-nav-select select");
    expect(select.querySelectorAll("optgroup").length).toBe(5);
    expect(select.querySelectorAll("option").length).toBe(12);
    expect(select.value).toBe("/settings/email");
  });

  it("opens the chosen page from the dropdown", async () => {
    currentUser.set(adminUser);
    component = mount(SettingsNav, { target });
    await settle();

    const select = target.querySelector(".settings-nav-select select");
    select.value = "/settings/holidays";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();

    expect(window.location.pathname).toBe("/settings/holidays");
  });

  it("shows no menu to a team lead with a single page", async () => {
    currentUser.set(leadUser);
    component = mount(SettingsNav, { target });
    await settle();

    expect(target.querySelector("nav")).toBeNull();
  });

  it("shows a lead who may manage assistants both team pages", async () => {
    currentUser.set(leadUserWithAssistantManagement);
    path.set("/settings/team");
    component = mount(SettingsNav, { target });
    await settle();

    const links = target.querySelectorAll("a[data-link]");
    expect(links.length).toBe(2);
    expect(linkFor("/settings/team-users").textContent.trim()).toBe("Users");
    expect(linkFor("/settings/team").textContent.trim()).toBe("Auto-approval");
    expect(target.textContent).not.toContain("Categories");
  });

  it("hides the menu while the first setup is not finished", async () => {
    currentUser.set({ ...adminUser, must_configure_settings: true });
    component = mount(SettingsNav, { target });
    await settle();

    expect(target.querySelector("nav")).toBeNull();
  });

  it("marks the open page", async () => {
    currentUser.set(adminUser);
    path.set("/settings/users");
    component = mount(SettingsNav, { target });
    await settle();

    const usersLink = linkFor("/settings/users");
    expect(usersLink.classList.contains("active")).toBe(true);
    expect(usersLink.getAttribute("aria-current")).toBe("page");
    expect(linkFor("/settings/general").classList.contains("active")).toBe(
      false,
    );
  });

  it("ignores the query string when marking the open page", async () => {
    currentUser.set(adminUser);
    path.set("/settings/audit-log?page=2");
    component = mount(SettingsNav, { target });
    await settle();

    expect(linkFor("/settings/audit-log").classList.contains("active")).toBe(
      true,
    );
  });
});
