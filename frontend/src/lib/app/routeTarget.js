// Which page a person gets to see for the address in the browser.
//
// The answer is a plain path, and App.svelte loads a page only when that path
// changes. That matters because the signed-in person is re-read whenever the
// browser tab is shown again: tying the page to the person instead would
// rebuild it each time and throw away an open dialog or a half-filled form.
import { firstSettingsPage, settingsRouteAccess } from "./settingsNav.js";

// Addresses that moved. "/settings/upload" held backups and timesheets on one
// page; a bookmark to it now opens the backups page.
const MOVED_ROUTES = Object.freeze({
  "/settings/upload": "/settings/backups",
});

const ROUTE_ACCESS = Object.freeze({
  "/time": (user) => user?.tracks_time !== false,
  "/absences": (user) => user?.tracks_time !== false,
  "/calendar": (user) =>
    user?.tracks_time !== false || !!user?.permissions?.can_view_team_reports,
  "/dashboard": (user) => !!user?.permissions?.can_view_dashboard,
  "/reports": (user) => !!user?.permissions?.can_view_reports,
  // One check per settings page, taken from the same list the settings menu
  // is built from, so the menu and the guard cannot disagree.
  ...settingsRouteAccess(),
});

export function preferredHome(user) {
  const dashboardAvailable = (user?.nav || []).some(
    (item) => item?.key === "Dashboard" || item?.href === "/dashboard",
  );
  return user?.home && user.home !== "/" && user.home !== ""
    ? user.home
    : dashboardAvailable
      ? "/dashboard"
      : "/time";
}

function canAccessRoute(path, user) {
  const check = ROUTE_ACCESS[path];
  return check ? check(user) : true;
}

// Returns the path whose page is to be shown, or null when nobody is signed
// in. A result that differs from `path` means the address has to change too.
// An unknown address is returned as it is and ends on the "not found" page.
export function resolveTargetPath(path, user) {
  if (!user) return null;
  // The password comes first, so an admin who still has to do both finishes
  // the password change before the settings.
  if (user.must_change_password) return "/account";
  if (user.must_configure_settings) return "/settings/general";
  if (path === "/" || path === "") return preferredHome(user);
  // "/settings" without a page leads to the first page of this person's
  // settings menu; somebody without any settings page goes home.
  if (path === "/settings") {
    return firstSettingsPage(user) ?? preferredHome(user);
  }
  const currentPath = MOVED_ROUTES[path] ?? path;
  return canAccessRoute(currentPath, user) ? currentPath : preferredHome(user);
}
