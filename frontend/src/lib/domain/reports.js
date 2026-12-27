import { compareUsersByName } from "./users.js";

// Rank of a role on the team tab: employees and team leads share one group at
// the top, then assistants, then admins; unknown roles sort last. Unlike the
// app's usual role order, team leads are not split off from the people they
// work beside here.
function teamReportRoleRank(role) {
  if (role === "employee" || role === "team_lead") return 0;
  if (role === "assistant") return 1;
  if (role === "admin") return 2;
  return 3;
}

// Orders the rows of the team tab's tables (each carrying `user_id` and
// `name`) the same way, so a person sits in the same place in every table: by
// role group, then by last and first name like every other list of people.
// `users` is the roster the rows are looked up in. A row missing from it sorts
// last, by its display name.
export function sortTeamReportRows(rows, users) {
  const usersById = new Map((users || []).map((user) => [user.id, user]));
  return [...(rows || [])].sort((a, b) => {
    const userA = usersById.get(a.user_id);
    const userB = usersById.get(b.user_id);
    return (
      teamReportRoleRank(userA?.role) - teamReportRoleRank(userB?.role) ||
      compareUsersByName(userA, userB) ||
      String(a.name || "").localeCompare(String(b.name || ""))
    );
  });
}

// The weekly hours a report period was worked under, as the server sends them
// (`weekly_hours`): one span per stretch with the same hours. Null when no
// span carries any hours, so people without a work target get no such line.
export function weeklyHoursSpansToShow(spans) {
  const list = Array.isArray(spans) ? spans : [];
  return list.some((span) => (span?.weekly_hours ?? 0) > 0) ? list : null;
}

export function categoryColumnsFromTeamReport(rows) {
  const totals = new Map();
  for (const row of rows || []) {
    for (const categoryEntry of row.categories || []) {
      if (!categoryEntry?.category) continue;
      const entryTotals = totals.get(categoryEntry.category) || {
        color: categoryEntry.color,
        total: 0,
      };
      entryTotals.total += categoryEntry.minutes || 0;
      totals.set(categoryEntry.category, entryTotals);
    }
  }
  return [...totals.entries()]
    .sort((a, b) => b[1].total - a[1].total || a[0].localeCompare(b[0]))
    .map(([category, { color }]) => ({ category, color }));
}

export function filterTeamCategoryColumns(columns, selectedCategories) {
  if (!Array.isArray(selectedCategories)) return columns || [];
  if (selectedCategories.length === 0) return columns || [];
  return (columns || []).filter((column) =>
    selectedCategories.includes(column.category),
  );
}

export function teamCategoryMinutes(row, category) {
  return (
    (row?.categories || []).find((item) => item.category === category)
      ?.minutes || 0
  );
}

// Total of the columns on screen. No selection means "no filter", exactly as in
// `filterTeamCategoryColumns`: with every box unticked the table shows all
// columns, and a total that took the empty selection literally printed "-" next
// to a row full of hours.
export function teamCategoryRowTotal(row, selectedCategories = null) {
  const filterIsActive = selectedCategories?.length > 0;
  return (row?.categories || []).reduce(
    (total, category) =>
      filterIsActive && !selectedCategories.includes(category.category)
        ? total
        : total + (category.minutes || 0),
    0,
  );
}

// Leave-account report data is keyed solely by category_id. Names are display
// metadata and are deliberately not used to join a row to its account column:
// two categories may legitimately have the same visible name.
export function leaveAccountUsage(row, categoryId) {
  return (
    (row?.leave_account_usage || []).find(
      (usage) => usage.category_id === categoryId,
    ) || { taken_days: 0, planned_days: 0 }
  );
}

export function dedupeAbsences(absences) {
  const seen = new Set();
  return (absences || []).filter((absence) => {
    if (seen.has(absence.id)) return false;
    seen.add(absence.id);
    return true;
  });
}

// Oldest absence first, newest last. Used wherever lists are merged in the
// browser (e.g. team + own absences), so the order never depends on which
// list was appended first. ISO dates compare correctly as strings.
export function sortAbsencesOldestFirst(absences) {
  return [...(absences || [])].sort(
    (a, b) =>
      String(a.start_date).localeCompare(String(b.start_date)) ||
      String(a.end_date).localeCompare(String(b.end_date)) ||
      a.id - b.id,
  );
}

// Days per absence kind, for the stat cards above the absence table. Every
// kind the table lists gets its card, time off against flextime included:
// each kind is counted on its own, so no kind inflates another, and leaving
// one out made the cards disagree with the table right below them.
export function absenceKindTotals(absences) {
  const totals = {};
  for (const absence of absences || []) {
    const kind = absence.kind || "unknown";
    totals[kind] = (totals[kind] || 0) + (absence.days || 0);
  }
  // Exclude kinds whose total is zero so stat cards don't display "Sick: 0".
  return Object.fromEntries(
    Object.entries(totals).filter(([, days]) => days > 0),
  );
}

// The date the closing balance of a flextime ledger describes. The balance
// stops at the end of the last fully approved week (`balanceAsOf`), but a ledger
// over a past period ends before that: its last value is the balance of its own
// last day. Printing `balanceAsOf` regardless put today's date on an old curve,
// for example "As of 20 December" above October.
export function balanceDateFor(days, balanceAsOf) {
  const lastShownDay = days?.[days.length - 1]?.date;
  if (!balanceAsOf || !lastShownDay) return balanceAsOf ?? null;
  return lastShownDay < balanceAsOf ? lastShownDay : balanceAsOf;
}

// The flextime and overtime endpoints return their rows together with the date
// the closing balance is stated as of (the end of the user's last fully
// approved week). Both shapes are normalized in one place so no call site has
// to know the wire format, and a failed request that fell back to `[]` still
// yields a usable object instead of crashing the chart.
export function normalizeFlextimeResponse(raw) {
  return {
    days: Array.isArray(raw) ? raw : Array.isArray(raw?.days) ? raw.days : [],
    balanceAsOf: (!Array.isArray(raw) && raw?.balance_as_of) || null,
  };
}

export function normalizeOvertimeResponse(raw) {
  return {
    rows: Array.isArray(raw) ? raw : Array.isArray(raw?.rows) ? raw.rows : [],
    balanceAsOf: (!Array.isArray(raw) && raw?.balance_as_of) || null,
  };
}
