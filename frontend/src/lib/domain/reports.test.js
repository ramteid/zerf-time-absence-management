import { describe, expect, it } from "vitest";
import {
  balanceDateFor,
  categoryColumnsFromTeamReport,
  dedupeAbsences,
  sortAbsencesOldestFirst,
  filterTeamCategoryColumns,
  leaveAccountUsage,
  absenceKindTotals,
  sortTeamReportRows,
  teamCategoryMinutes,
  teamCategoryRowTotal,
  weeklyHoursSpansToShow,
} from "./reports.js";

describe("reports domain helpers", () => {
  it("sums absence days by kind", () => {
    expect(
      absenceKindTotals([
        { kind: "vacation", days: 2 },
        { kind: "sick", days: 1 },
        { kind: "vacation", days: 0.5 },
      ]),
    ).toEqual({ vacation: 2.5, sick: 1 });
  });

  it("deduplicates absences by id", () => {
    expect(dedupeAbsences([{ id: 1 }, { id: 1 }, { id: 2 }])).toEqual([
      { id: 1 },
      { id: 2 },
    ]);
  });

  it("sorts absences oldest first, newest last", () => {
    const sorted = sortAbsencesOldestFirst([
      { id: 3, start_date: "2026-05-10", end_date: "2026-05-12" },
      { id: 1, start_date: "2026-03-02", end_date: "2026-03-06" },
      { id: 4, start_date: "2026-03-02", end_date: "2026-03-03" },
      { id: 2, start_date: "2026-04-01", end_date: "2026-04-01" },
    ]);
    expect(sorted.map((a) => a.id)).toEqual([4, 1, 2, 3]);
  });

  it("matches leave-account report usage by category id, not display name", () => {
    const row = {
      leave_account_usage: [
        { category_id: 1, taken_days: 2, planned_days: 1 },
        { category_id: 8, taken_days: 4, planned_days: 0 },
      ],
    };

    expect(leaveAccountUsage(row, 8)).toEqual({
      category_id: 8,
      taken_days: 4,
      planned_days: 0,
    });
    expect(leaveAccountUsage(row, 99)).toEqual({
      taken_days: 0,
      planned_days: 0,
    });
  });

  it("sorts team category columns by total minutes", () => {
    const columns = categoryColumnsFromTeamReport([
      {
        categories: [
          { category: "Admin", color: "#111", minutes: 30 },
          { category: "Project", color: "#222", minutes: 120 },
        ],
      },
      { categories: [{ category: "Admin", color: "#111", minutes: 100 }] },
    ]);

    expect(columns.map((column) => column.category)).toEqual([
      "Admin",
      "Project",
    ]);
  });

  it("totals only selected categories when requested", () => {
    expect(
      teamCategoryRowTotal(
        {
          categories: [
            { category: "Admin", minutes: 30 },
            { category: "Project", minutes: 120 },
          ],
        },
        ["Project"],
      ),
    ).toBe(120);
  });

  it("shows all when category filter is empty (no filter applied)", () => {
    // Empty filter means "no filtering" – show all rather than empty table
    expect(
      filterTeamCategoryColumns([{ category: "Project", color: "#222" }], []),
    ).toEqual([{ category: "Project", color: "#222" }]);
  });

  it("totals every category when no filter is selected", () => {
    // The table then shows every column (see above), so its total must add up
    // to the same columns.
    const row = {
      categories: [
        { category: "Admin", minutes: 30 },
        { category: "Project", minutes: 120 },
      ],
    };
    expect(teamCategoryRowTotal(row, [])).toBe(150);
    expect(teamCategoryRowTotal(row)).toBe(150);
  });

  it("dates a balance by the end of the ledger or the last approved week, whichever is earlier", () => {
    const october = [{ date: "2026-10-30" }, { date: "2026-10-31" }];
    expect(balanceDateFor(october, "2026-12-20")).toBe("2026-10-31");
    expect(balanceDateFor(october, "2026-10-25")).toBe("2026-10-25");
    expect(balanceDateFor([], "2026-12-20")).toBe("2026-12-20");
    expect(balanceDateFor(october, null)).toBeNull();
    expect(balanceDateFor(null, undefined)).toBeNull();
  });

  it("uses unknown for missing absence kinds", () => {
    expect(absenceKindTotals([{ days: 1 }])).toEqual({ unknown: 1 });
  });

  // Bug 6: categoryColumnsFromTeamReport secondary sort
  it("sorts equal-minute categories alphabetically as secondary sort", () => {
    const columns = categoryColumnsFromTeamReport([
      {
        categories: [
          { category: "Zebra", color: "#z", minutes: 60 },
          { category: "Alpha", color: "#a", minutes: 60 },
          { category: "Mango", color: "#m", minutes: 60 },
        ],
      },
    ]);
    expect(columns.map((c) => c.category)).toEqual(["Alpha", "Mango", "Zebra"]);
  });

  it("primary sort by descending minutes takes precedence over name", () => {
    const columns = categoryColumnsFromTeamReport([
      {
        categories: [
          { category: "Alpha", color: "#a", minutes: 10 },
          { category: "Zebra", color: "#z", minutes: 200 },
        ],
      },
    ]);
    expect(columns.map((c) => c.category)).toEqual(["Zebra", "Alpha"]);
  });

  // Bug 7: absenceKindTotals excludes zero-day kinds
  it("excludes absence kinds whose total is zero", () => {
    expect(
      absenceKindTotals([
        { kind: "vacation", days: 2 },
        { kind: "sick", days: 0 },
      ]),
    ).toEqual({ vacation: 2 });
  });

  it("returns empty object when all absence kinds total zero", () => {
    expect(
      absenceKindTotals([
        { kind: "sick", days: 0 },
        { kind: "vacation", days: 0 },
      ]),
    ).toEqual({});
  });

  it("absenceKindTotals returns an empty object for no absences", () => {
    expect(absenceKindTotals(null)).toEqual({});
  });

  // teamCategoryMinutes returns 0 for missing category
  it("teamCategoryMinutes returns 0 when category is not in row", () => {
    expect(
      teamCategoryMinutes(
        { categories: [{ category: "Admin", minutes: 30 }] },
        "Project",
      ),
    ).toBe(0);
  });

  // The stat cards sit right above the absence table, which lists time off
  // against flextime as well. Each kind has its own card, so counting it
  // inflates no other kind; leaving it out made cards and table disagree.
  it("absenceKindTotals gives time off against flextime its own card", () => {
    expect(
      absenceKindTotals([
        { kind: "vacation", days: 3 },
        { kind: "flextime_reduction", days: 2 },
        { kind: "sick", days: 1 },
      ]),
    ).toEqual({ vacation: 3, flextime_reduction: 2, sick: 1 });
  });

  it("absenceKindTotals still sums partial days before filtering", () => {
    expect(
      absenceKindTotals([
        { kind: "vacation", days: 0.5 },
        { kind: "vacation", days: 0.5 },
        { kind: "sick", days: 0 },
      ]),
    ).toEqual({ vacation: 1 });
  });
});

describe("sortTeamReportRows", () => {
  const users = [
    { id: 1, role: "admin", first_name: "Anna", last_name: "Admin" },
    { id: 2, role: "assistant", first_name: "Bert", last_name: "Aushilfe" },
    { id: 3, role: "team_lead", first_name: "Zoe", last_name: "Zander" },
    { id: 4, role: "employee", first_name: "Ben", last_name: "Berg" },
    { id: 5, role: "employee", first_name: "Alma", last_name: "Berg" },
  ];
  const row = (user_id, name) => ({ user_id, name });

  it("groups employees with team leads, then assistants, then admins", () => {
    const sorted = sortTeamReportRows(
      [row(1, "Anna Admin"), row(2, "Bert Aushilfe"), row(3, "Zoe Zander")],
      users,
    );
    expect(sorted.map((r) => r.user_id)).toEqual([3, 2, 1]);
  });

  it("orders by last name, then first name, like every list of people", () => {
    // By display name ("First Last") Ben Berg would precede Zoe Zander but
    // also Alma Berg would precede Ben Berg; by last name Zander comes last.
    const sorted = sortTeamReportRows(
      [row(3, "Zoe Zander"), row(4, "Ben Berg"), row(5, "Alma Berg")],
      users,
    );
    expect(sorted.map((r) => r.user_id)).toEqual([5, 4, 3]);
  });

  it("puts rows missing from the roster last, by display name", () => {
    const sorted = sortTeamReportRows(
      [
        row(99, "Xaver Unknown"),
        row(98, "Wanda Unknown"),
        row(1, "Anna Admin"),
      ],
      users,
    );
    expect(sorted.map((r) => r.user_id)).toEqual([1, 98, 99]);
  });

  it("leaves the input untouched", () => {
    const rows = [row(1, "Anna Admin"), row(4, "Ben Berg")];
    sortTeamReportRows(rows, users);
    expect(rows.map((r) => r.user_id)).toEqual([1, 4]);
  });
});

describe("weeklyHoursSpansToShow", () => {
  it("returns the spans of a period with a work target", () => {
    const spans = [
      { from: "2026-05-01", weekly_hours: 20 },
      { from: "2026-05-15", weekly_hours: 30 },
    ];
    expect(weeklyHoursSpansToShow(spans)).toEqual(spans);
  });

  it("keeps a stretch without a target beside one with hours", () => {
    const spans = [
      { from: "2026-05-01", weekly_hours: null },
      { from: "2026-05-15", weekly_hours: 30 },
    ];
    expect(weeklyHoursSpansToShow(spans)).toEqual(spans);
  });

  it("returns null when the period carries no hours at all", () => {
    expect(
      weeklyHoursSpansToShow([{ from: "2026-05-01", weekly_hours: null }]),
    ).toBeNull();
    expect(
      weeklyHoursSpansToShow([{ from: "2026-05-01", weekly_hours: 0 }]),
    ).toBeNull();
    expect(weeklyHoursSpansToShow([])).toBeNull();
    expect(weeklyHoursSpansToShow(undefined)).toBeNull();
  });
});
