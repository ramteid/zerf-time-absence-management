// Tests for the Team tab: a per-person month table, a category matrix, and
// team absences, all driven by the shared toolbar period (no per-section
// "Show" button — everything loads automatically when the period changes).
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import { createClassComponent } from "svelte/legacy";
import { get } from "svelte/store";
import TeamReport from "./TeamReport.svelte";
import { currentUser, settings, toasts } from "../../stores.js";
import { setLanguage, setAbsenceCategoryCache } from "../../i18n.js";
import { announceTabReturn } from "../../lib/app/tabReturn.js";

vi.mock("svelte", async () => {
  return await import("../../../node_modules/svelte/src/index-client.js");
});

vi.mock("../../lib/api/reportsApi.js", () => ({
  getTeamReport: vi.fn(),
  getTeamCategoryReport: vi.fn(),
  getAbsenceReport: vi.fn(),
  getUserAbsencesInRange: vi.fn(),
  getHolidaysByYear: vi.fn(),
}));

import {
  getTeamReport,
  getTeamCategoryReport,
  getAbsenceReport,
  getUserAbsencesInRange,
  getHolidaysByYear,
} from "../../lib/api/reportsApi.js";

const users = [
  { id: 1, first_name: "Alice", last_name: "Smith", workdays_per_week: 5 },
  { id: 2, first_name: "Bob", last_name: "Jones", workdays_per_week: 5 },
];

async function settle() {
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
  await Promise.resolve();
}

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function waitForText(target, text, timeout = 5000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    if (target.textContent?.includes(text)) return;
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error(`Text not found: "${text}"`);
}

// Absence rows are the only ones carrying a status chip, and they name the
// person from the roster prop. Scoping assertions to that row keeps them off
// the team table's static "Sick days" column header and off the category
// matrix, which labels its own rows with the same person.
function absenceRowFor(target, name) {
  return [...target.querySelectorAll("tbody tr")].find(
    (row) => row.querySelector(".zf-chip") && row.textContent.includes(name),
  );
}

async function waitFor(check, timeout = 5000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    const result = check();
    if (result) return result;
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  throw new Error("Condition not met within timeout");
}

describe("TeamReport", () => {
  let target;
  let component;
  let mutableComponent;

  function mountWithMutableProps(props) {
    mutableComponent = createClassComponent({
      component: TeamReport,
      target,
      props,
    });
    return mutableComponent;
  }

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
    // Absence rows label themselves from this cache. Without it every kind
    // renders as its raw slug, which would make label assertions below match
    // the static "Sick days" column header instead of the row.
    setAbsenceCategoryCache([
      { slug: "vacation", name: "Vacation" },
      { slug: "sick", name: "Sick" },
    ]);
    settings.set({ ui_language: "en", time_format: "24h", timezone: "UTC" });
    currentUser.set({
      id: 7,
      role: "team_lead",
      tracks_time: false, // keep the "own absences" merge branch inert by default
      permissions: { can_view_team_reports: true },
    });
    toasts.set([]);
    vi.clearAllMocks();
    getTeamReport.mockResolvedValue({ rows: [], leave_account_categories: [] });
    getTeamCategoryReport.mockResolvedValue([]);
    getAbsenceReport.mockResolvedValue([]);
    getUserAbsencesInRange.mockResolvedValue([]);
    getHolidaysByYear.mockResolvedValue([]);
  });

  afterEach(() => {
    setAbsenceCategoryCache([]);
    if (mutableComponent) {
      mutableComponent.$destroy();
      mutableComponent = null;
    }
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  it("loads the month table automatically for the given month, without a Show button", async () => {
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    await settle();

    expect(getTeamReport).toHaveBeenCalledWith({ month: "2026-05" });
    expect(
      [...target.querySelectorAll("button")].some((b) =>
        b.textContent.includes("Show"),
      ),
    ).toBe(false);
  });

  it("renders the month table with wrapping-optimized headers", async () => {
    getTeamReport.mockResolvedValueOnce({
      leave_account_categories: [],
      rows: [
        {
          user_id: 1,
          name: "Alice Smith",
          flextime_balance_min: 120,
          diff_min: 30,
          sick_days: 0,
          leave_account_usage: [],
          weeks_all_submitted: true,
        },
      ],
    });
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    await waitForText(target, "Alice Smith");

    expect(target.querySelector(".team-report-table")).not.toBeNull();
    expect(target.querySelectorAll(".team-report-header")).not.toHaveLength(0);
  });

  it("prints the date each flextime balance is stated as of", async () => {
    // Every balance stops at that person's last fully approved week, which is
    // usually not the month's last day — without the date the column would
    // invite comparing numbers that refer to different points in time.
    getTeamReport.mockResolvedValueOnce({
      leave_account_categories: [],
      rows: [
        {
          user_id: 1,
          name: "Alice Smith",
          flextime_balance_min: 120,
          flextime_balance_as_of: "2026-05-10",
          diff_min: 30,
          sick_days: 0,
          leave_account_usage: [],
          weeks_all_submitted: true,
        },
      ],
    });
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    await waitForText(target, "Alice Smith");

    expect(target.querySelector(".balance-as-of")?.textContent).toContain("05");
    // The column header no longer claims the balance is an end-of-month value.
    expect(target.textContent).not.toContain("Flextime balance (end of month)");
  });

  it("renders employee rows once the month table resolves", async () => {
    getTeamReport.mockResolvedValueOnce({
      leave_account_categories: [],
      rows: [
        {
          user_id: 1,
          name: "Alice Smith",
          flextime_balance_min: 120,
          diff_min: 30,
          sick_days: 0,
          leave_account_usage: [],
          weeks_all_submitted: true,
        },
        {
          user_id: 2,
          name: "Bob Jones",
          flextime_balance_min: -60,
          diff_min: -60,
          sick_days: 1,
          leave_account_usage: [],
          weeks_all_submitted: false,
        },
      ],
    });
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    await waitForText(target, "Alice Smith");
    expect(target.textContent).toContain("Bob Jones");
    expect(target.textContent).toContain("Yes"); // Alice: all weeks submitted
  });

  it("lists people in the same order in the team table and the category table", async () => {
    // Employees and team leads first, then assistants, then admins; each
    // group by last name. The server sends both lists in other orders.
    const roster = [
      { id: 1, role: "admin", first_name: "Anna", last_name: "Admin" },
      { id: 2, role: "assistant", first_name: "Bert", last_name: "Aushilfe" },
      { id: 3, role: "team_lead", first_name: "Zoe", last_name: "Zander" },
      { id: 4, role: "employee", first_name: "Alma", last_name: "Berg" },
    ];
    const teamRow = (user_id, name) => ({
      user_id,
      name,
      flextime_balance_min: 0,
      diff_min: 0,
      sick_days: 0,
      leave_account_usage: [],
      weeks_all_submitted: true,
    });
    getTeamReport.mockResolvedValueOnce({
      leave_account_categories: [],
      rows: [
        teamRow(1, "Anna Admin"),
        teamRow(3, "Zoe Zander"),
        teamRow(2, "Bert Aushilfe"),
        teamRow(4, "Alma Berg"),
      ],
    });
    getTeamCategoryReport.mockResolvedValueOnce(
      roster.map((user) => ({
        user_id: user.id,
        name: `${user.first_name} ${user.last_name}`,
        categories: [{ category: "Work", color: "#111", minutes: 60 }],
      })),
    );
    component = mount(TeamReport, {
      target,
      props: {
        users: roster,
        periodMode: "month",
        month: "2026-05",
        from: "",
        to: "",
      },
    });
    const tables = await waitFor(() => {
      const found = target.querySelectorAll("table");
      return found.length >= 2 ? found : null;
    });
    const firstColumn = (table) =>
      [...table.querySelectorAll("tbody tr")].map((row) =>
        row.querySelector("td").textContent.trim(),
      );

    const expected = ["Alma Berg", "Zoe Zander", "Bert Aushilfe", "Anna Admin"];
    expect(firstColumn(tables[0])).toEqual(expected);
    expect(firstColumn(tables[1])).toEqual(expected);
  });

  it("renders one column per independent leave-account category, bound by category_id", async () => {
    getTeamReport.mockResolvedValueOnce({
      leave_account_categories: [
        { category_id: 9, name: "Bildungsurlaub", color: "#5b8def" },
      ],
      rows: [
        {
          user_id: 1,
          name: "Alice Smith",
          flextime_balance_min: 120,
          diff_min: 30,
          sick_days: 0,
          leave_account_usage: [
            { category_id: 9, taken_days: 2, planned_days: 1 },
          ],
          weeks_all_submitted: true,
        },
      ],
    });
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    await waitForText(target, "Alice Smith");

    expect(target.textContent).toContain("Bildungsurlaub");
    const column = target.querySelector(
      '[data-testid="team-leave-account-column-9"]',
    );
    expect(column).not.toBeNull();
    const cell = target.querySelector('[data-testid="team-leave-account-1-9"]');
    expect(cell).not.toBeNull();
    expect(cell.textContent).toContain("2");
    expect(cell.textContent).toContain("1");
  });

  it("clears the table and shows nothing when the API call fails", async () => {
    getTeamReport.mockRejectedValueOnce(new Error("Forbidden"));
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    await settle();
    await settle();

    expect(target.querySelector("table")).toBeNull();
  });

  it("hides the month table and shows a hint when period mode is a custom range", async () => {
    component = mount(TeamReport, {
      target,
      props: {
        users,
        periodMode: "range",
        month: "2026-05",
        from: "2026-04-01",
        to: "2026-06-30",
      },
    });
    await settle();

    expect(getTeamReport).not.toHaveBeenCalled();
    expect(target.textContent).toContain(
      "The team overview table is only available in month view.",
    );
  });

  it("loads the category matrix for the period bounds", async () => {
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    await settle();

    expect(getTeamCategoryReport).toHaveBeenCalledWith({
      from: "2026-05-01",
      to: "2026-05-31",
    });
  });

  it("keeps the row total in step with the columns when no category is ticked", async () => {
    getTeamCategoryReport.mockResolvedValue([
      {
        user_id: 1,
        name: "Alice Smith",
        categories: [
          { category: "Project", color: "#222", minutes: 120 },
          { category: "Admin", color: "#111", minutes: 30 },
        ],
      },
    ]);
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    const cells = () =>
      [
        ...[...target.querySelectorAll("tbody tr")]
          .find((row) => row.textContent.includes("Alice Smith"))
          .querySelectorAll("td"),
      ].map((cell) => cell.textContent.trim());
    await waitForText(target, "Alice Smith");

    [...target.querySelectorAll("button")]
      .find((button) => button.textContent.includes("Filter"))
      .click();
    await settle();
    const boxes = () => [
      ...target.querySelectorAll(".filter-check input[type=checkbox]"),
    ];
    // One box off: its column goes, and the total follows.
    boxes()[1].click();
    await settle();
    expect(cells()).toEqual(["Alice Smith", "2:00", "2:00"]);
    // The last box off means no filter: every column is back, with its total.
    boxes()[0].click();
    await settle();
    expect(cells()).toEqual(["Alice Smith", "2:00", "0:30", "2:30"]);
  });

  it("re-fetches the category matrix when switching to a custom range", async () => {
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    await settle();
    getTeamCategoryReport.mockClear();

    // Re-mount with range props to simulate the toolbar switching mode.
    unmount(component);
    component = mount(TeamReport, {
      target,
      props: {
        users,
        periodMode: "range",
        month: "2026-05",
        from: "2026-04-01",
        to: "2026-04-30",
      },
    });
    await settle();

    expect(getTeamCategoryReport).toHaveBeenCalledWith({
      from: "2026-04-01",
      to: "2026-04-30",
    });
  });

  it("merges team absences with the lead's own absences when the lead tracks time", async () => {
    currentUser.set({
      id: 7,
      role: "team_lead",
      tracks_time: true,
      permissions: { can_view_team_reports: true },
    });
    getAbsenceReport.mockResolvedValueOnce([
      {
        id: 101,
        user_id: 1,
        kind: "vacation",
        start_date: "2026-05-04",
        end_date: "2026-05-04",
        status: "approved",
      },
    ]);
    getUserAbsencesInRange.mockResolvedValueOnce([
      {
        id: 202,
        user_id: 7,
        kind: "sick",
        start_date: "2026-05-05",
        end_date: "2026-05-05",
        status: "approved",
      },
    ]);
    component = mount(TeamReport, {
      target,
      props: {
        users: [...users, { id: 7, first_name: "Ada", last_name: "Lead" }],
        periodMode: "month",
        month: "2026-05",
        from: "",
        to: "",
      },
    });
    await waitForText(target, "Alice Smith");
    expect(target.textContent).toContain("Ada Lead");
  });

  it("caps an absurdly long custom range instead of loading it", async () => {
    // Regression test: an unvalidated custom range used to expand into one
    // request per calendar year, so a multi-century span flooded the API with
    // thousands of them. The per-year fan-out is gone — one window is asked
    // for once — but the cap stays: a span that long is a mistake, and the
    // server refuses it anyway.
    currentUser.set({
      id: 7,
      role: "team_lead",
      tracks_time: true,
      permissions: { can_view_team_reports: true },
    });
    component = mount(TeamReport, {
      target,
      props: {
        users,
        periodMode: "range",
        month: "2026-05",
        from: "1926-01-01",
        to: "2026-06-15",
      },
    });
    await settle();

    expect(getUserAbsencesInRange).not.toHaveBeenCalled();
    expect(getHolidaysByYear).not.toHaveBeenCalled();
  });

  it("does not fetch the lead's own absences when they don't track time", async () => {
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    await settle();

    expect(getUserAbsencesInRange).not.toHaveBeenCalled();
  });

  it("shows the leave days the server counted rather than working them out", async () => {
    // The day count arrives with the row. A three-day contract's week off costs
    // three days, and the page prints that number instead of deriving it from
    // the roster with a second copy of the rule.
    getAbsenceReport.mockResolvedValueOnce([
      {
        id: 81,
        user_id: 8,
        kind: "vacation",
        start_date: "2026-05-04",
        end_date: "2026-05-08",
        status: "approved",
        days: 3,
      },
    ]);
    mountWithMutableProps({
      users: [
        {
          id: 8,
          first_name: "Ben",
          last_name: "Employee",
          workdays_per_week: 3,
        },
      ],
      periodMode: "month",
      month: "2026-05",
      from: "",
      to: "",
    });

    const absenceRow = await waitFor(() =>
      [...target.querySelectorAll("tbody tr")].find((row) =>
        row.textContent.includes("Ben Employee"),
      ),
    );
    expect(absenceRow.querySelectorAll("td")[4].textContent.trim()).toBe("3");
    expect(getAbsenceReport).toHaveBeenCalledTimes(1);
  });

  it("clears completed absence rows while the next period is loading", async () => {
    const mayAbsences = deferred();
    const juneAbsences = deferred();
    getAbsenceReport
      .mockImplementationOnce(() => mayAbsences.promise)
      .mockImplementationOnce(() => juneAbsences.promise);
    const mutable = mountWithMutableProps({
      users: [
        {
          id: 8,
          first_name: "Ben",
          last_name: "Employee",
          workdays_per_week: 5,
        },
      ],
      periodMode: "month",
      month: "2026-05",
      from: "",
      to: "",
    });

    await waitFor(() => getAbsenceReport.mock.calls.length === 1);
    mayAbsences.resolve([
      {
        id: 82,
        user_id: 8,
        kind: "vacation",
        start_date: "2026-05-04",
        end_date: "2026-05-04",
        status: "approved",
      },
    ]);
    await waitFor(() =>
      absenceRowFor(target, "Ben Employee")?.textContent.includes("Vacation"),
    );

    mutable.$set({ month: "2026-06" });
    await waitFor(() => getAbsenceReport.mock.calls.length === 2);
    await settle();

    expect(absenceRowFor(target, "Ben Employee")).toBeUndefined();
    expect(target.textContent).toContain("Loading");

    juneAbsences.resolve([
      {
        id: 83,
        user_id: 8,
        kind: "sick",
        start_date: "2026-06-01",
        end_date: "2026-06-01",
        status: "approved",
      },
    ]);
    const juneRow = await waitFor(() => absenceRowFor(target, "Ben Employee"));
    expect(juneRow.textContent).toContain("Sick");
    expect(juneRow.textContent).not.toContain("Vacation");
  });

  it("ignores stale ABA responses and errors for every team loader", async () => {
    const staleTeam = deferred();
    const staleCategories = deferred();
    const staleAbsences = deferred();
    getTeamReport
      .mockImplementationOnce(() => staleTeam.promise)
      .mockResolvedValueOnce({
        rows: [
          {
            user_id: 8,
            name: "June Team",
            leave_account_usage: [],
          },
        ],
        leave_account_categories: [],
      })
      .mockResolvedValueOnce({
        rows: [
          {
            user_id: 8,
            name: "Fresh May Team",
            leave_account_usage: [],
          },
        ],
        leave_account_categories: [],
      });
    getTeamCategoryReport
      .mockImplementationOnce(() => staleCategories.promise)
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([
        {
          user_id: 8,
          name: "Ben Employee",
          categories: [
            { category: "Fresh May Category", color: "#123", minutes: 60 },
          ],
        },
      ]);
    getAbsenceReport
      .mockImplementationOnce(() => staleAbsences.promise)
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([
        {
          id: 84,
          user_id: 8,
          kind: "sick",
          start_date: "2026-05-04",
          end_date: "2026-05-04",
          status: "approved",
        },
      ]);
    const mutable = mountWithMutableProps({
      users: [
        {
          id: 8,
          first_name: "Ben",
          last_name: "Employee",
          workdays_per_week: 5,
        },
      ],
      periodMode: "month",
      month: "2026-05",
      from: "",
      to: "",
    });

    await waitFor(
      () =>
        getTeamReport.mock.calls.length === 1 &&
        getTeamCategoryReport.mock.calls.length === 1 &&
        getAbsenceReport.mock.calls.length === 1,
    );

    mutable.$set({ month: "2026-06" });
    await waitFor(
      () =>
        getTeamReport.mock.calls.length === 2 &&
        getTeamCategoryReport.mock.calls.length === 2 &&
        getAbsenceReport.mock.calls.length === 2,
    );

    mutable.$set({ month: "2026-05" });
    await waitFor(
      () =>
        getTeamReport.mock.calls.length === 3 &&
        getTeamCategoryReport.mock.calls.length === 3 &&
        getAbsenceReport.mock.calls.length === 3,
    );
    await waitForText(target, "Fresh May Team");
    await waitForText(target, "Fresh May Category");
    await waitFor(() =>
      absenceRowFor(target, "Ben Employee")?.textContent.includes("Sick"),
    );

    toasts.set([]);
    staleTeam.reject(new Error("Stale team failure"));
    staleCategories.reject(new Error("Stale category failure"));
    staleAbsences.reject(new Error("Stale absence failure"));
    await settle();

    expect(target.textContent).toContain("Fresh May Team");
    expect(target.textContent).toContain("Fresh May Category");
    expect(absenceRowFor(target, "Ben Employee").textContent).toContain("Sick");
    expect(target.textContent).not.toContain("June Team");
    expect(get(toasts)).toEqual([]);
  });

  it("does not surface delayed loader failures after unmount", async () => {
    const delayedTeam = deferred();
    const delayedCategories = deferred();
    const delayedAbsences = deferred();
    getTeamReport.mockImplementationOnce(() => delayedTeam.promise);
    getTeamCategoryReport.mockImplementationOnce(
      () => delayedCategories.promise,
    );
    getAbsenceReport.mockImplementationOnce(() => delayedAbsences.promise);
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });

    await waitFor(
      () =>
        getTeamReport.mock.calls.length === 1 &&
        getTeamCategoryReport.mock.calls.length === 1 &&
        getAbsenceReport.mock.calls.length === 1,
    );
    toasts.set([]);
    unmount(component);
    component = null;

    delayedTeam.reject(new Error("Late team failure"));
    delayedCategories.reject(new Error("Late category failure"));
    delayedAbsences.reject(new Error("Late absence failure"));
    await settle();

    expect(get(toasts)).toEqual([]);
  });

  it("reads all three tables again when the reader comes back to the tab", async () => {
    const categories = (projectMinutes) => [
      {
        user_id: 1,
        name: "Alice Smith",
        categories: [
          { category: "Project", color: "#222", minutes: projectMinutes },
          { category: "Admin", color: "#111", minutes: 30 },
        ],
      },
    ];
    getTeamCategoryReport.mockResolvedValue(categories(120));
    component = mount(TeamReport, {
      target,
      props: { users, periodMode: "month", month: "2026-05", from: "", to: "" },
    });
    const cells = () =>
      [
        ...[...target.querySelectorAll("tbody tr")]
          .find((row) => row.textContent.includes("Alice Smith"))
          .querySelectorAll("td"),
      ].map((cell) => cell.textContent.trim());
    await waitForText(target, "Alice Smith");
    [...target.querySelectorAll("button")]
      .find((button) => button.textContent.includes("Filter"))
      .click();
    await settle();
    target.querySelectorAll(".filter-check input[type=checkbox]")[1].click();
    await settle();
    expect(cells()).toEqual(["Alice Smith", "2:00", "2:00"]);

    const newCategories = deferred();
    getTeamCategoryReport.mockReturnValue(newCategories.promise);
    announceTabReturn();
    await settle();
    // The table stays on screen until the new numbers are there.
    expect(cells()).toEqual(["Alice Smith", "2:00", "2:00"]);
    newCategories.resolve(categories(180));
    await settle();

    // New numbers, and the category that was unticked is still left out.
    expect(cells()).toEqual(["Alice Smith", "3:00", "3:00"]);
    expect(getTeamReport).toHaveBeenCalledTimes(2);
    expect(getTeamCategoryReport).toHaveBeenCalledTimes(2);
    expect(getAbsenceReport).toHaveBeenCalledTimes(2);
  });
});
