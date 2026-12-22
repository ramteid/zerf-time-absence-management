// The settings menu: which pages exist, how they are grouped, and who may open
// them. The menu (routes/SettingsNav.svelte) and the router (App.svelte) both
// read this list, so a page can never be offered to somebody who is then
// turned away from it, or be reachable without being listed.
//
// `key` is the translation key of the label. `permission` names the flag in
// `currentUser.permissions` a person needs for the page.
//
// Admins hold every permission and see all five groups. A team lead only
// holds `can_manage_team_settings` (plus `can_manage_team_users` when an admin
// switched that on) and sees the "Team" group alone.
const SETTINGS_GROUPS = Object.freeze([
  {
    key: "Organization",
    pages: [
      {
        href: "/settings/general",
        key: "General",
        permission: "can_manage_settings",
      },
      {
        href: "/settings/holidays",
        key: "Holidays",
        permission: "can_manage_holidays",
      },
    ],
  },
  {
    key: "Working time",
    pages: [
      {
        href: "/settings/work-rules",
        key: "Rules",
        permission: "can_manage_settings",
      },
      {
        href: "/settings/categories",
        key: "Categories",
        permission: "can_manage_categories",
      },
    ],
  },
  {
    key: "Team",
    pages: [
      // Admins manage everybody; a team lead may be allowed to manage their
      // own assistants on a page of the same name. Nobody holds both
      // permissions, so the menu never shows two "Users" entries.
      {
        href: "/settings/users",
        key: "Users",
        permission: "can_manage_users",
      },
      {
        href: "/settings/team-users",
        key: "Users",
        permission: "can_manage_team_users",
      },
      {
        href: "/settings/team",
        key: "Auto-approval",
        permission: "can_manage_team_settings",
      },
    ],
  },
  {
    key: "Monthly reports",
    pages: [
      {
        href: "/settings/payroll-report",
        key: "Payroll Report",
        permission: "can_manage_settings",
      },
      {
        href: "/settings/timesheets",
        key: "Timesheets",
        permission: "can_manage_settings",
      },
    ],
  },
  {
    key: "System",
    pages: [
      {
        href: "/settings/email",
        key: "Email",
        permission: "can_manage_settings",
      },
      {
        href: "/settings/backups",
        key: "Backups",
        permission: "can_manage_settings",
      },
      {
        href: "/settings/audit-log",
        key: "Audit Log",
        permission: "can_view_audit_log",
      },
      {
        href: "/settings/system-log",
        key: "System Log",
        permission: "can_view_logs",
      },
    ],
  },
]);

const SETTINGS_PAGES = SETTINGS_GROUPS.flatMap((group) => group.pages);

function holdsPermission(user, permission) {
  return !!user?.permissions?.[permission];
}

// The groups and pages this person may open, in menu order. Groups left
// without a page are dropped.
export function settingsNavFor(user) {
  return SETTINGS_GROUPS.map((group) => ({
    key: group.key,
    pages: group.pages.filter((page) => holdsPermission(user, page.permission)),
  })).filter((group) => group.pages.length > 0);
}

// Where "/settings" without a page leads: the first page this person may open.
export function firstSettingsPage(user) {
  return settingsNavFor(user)[0]?.pages[0]?.href ?? null;
}

// Route guards for App.svelte: one check per settings page.
export function settingsRouteAccess() {
  return Object.fromEntries(
    SETTINGS_PAGES.map((page) => [
      page.href,
      (user) => holdsPermission(user, page.permission),
    ]),
  );
}

// Whether this person sees any settings page at all.
export function canOpenSettings(user) {
  return firstSettingsPage(user) !== null;
}
