<script>
  import { onMount, onDestroy, tick } from "svelte";
  import {
    api,
    csrfToken,
    setUnauthorizedHandler,
    setGateResetHandler,
  } from "./api.js";
  import {
    currentUser,
    categories,
    absenceCategories,
    earliestStartDate,
    settings,
    theme,
    path,
    go,
    toast,
    toasts,
    broadcastSession,
    onSessionBroadcast,
  } from "./stores.js";
  import {
    startNotifications,
    stopNotifications,
  } from "./notificationService.js";
  import { setLanguage, t, setAbsenceCategoryCache } from "./i18n.js";
  import { loadPostAuthData } from "./appData.js";
  import Layout from "./Layout.svelte";
  import Login from "./routes/Login.svelte";
  import Setup from "./routes/Setup.svelte";
  import SettingsNav from "./routes/SettingsNav.svelte";
  import { canOpenSettings } from "./lib/app/settingsNav.js";
  import { resolveTargetPath } from "./lib/app/routeTarget.js";
  import { announceTabReturn } from "./lib/app/tabReturn.js";
  import { appTodayIsoDate } from "./format.js";

  let booting = true;
  let bootNetworkError = false;
  let needsSetup = false;
  let setupEmail = "";

  function debugLog(event, data = {}) {
    // Gated behind the debug-build flag so production bundles emit no console
    // output (and never disclose user ids / paths). The whole body is removed
    // by dead-code elimination when __ZERF_DEBUG__ is false.
    if (!__ZERF_DEBUG__) return;
    console.debug("[app-debug]", event, {
      path: $path,
      pathname,
      hasUser: !!$currentUser,
      userId: $currentUser?.id ?? null,
      booting,
      bootNetworkError,
      ...data,
    });
  }

  async function loadSettings() {
    try {
      const publicSettings = await api("/settings/public");
      if (!publicSettings.time_format) publicSettings.time_format = "24h";
      if (!publicSettings.timezone) publicSettings.timezone = "Europe/Berlin";
      settings.set(publicSettings);
      if (publicSettings.ui_language) setLanguage(publicSettings.ui_language);
    } catch {}
  }

  async function loadMe() {
    debugLog("loadMe:start");
    try {
      const currentUserResponse = await api("/auth/me");
      debugLog("loadMe:success", {
        meId: currentUserResponse?.id ?? null,
        meHome: currentUserResponse?.home ?? null,
        mustChangePassword: !!currentUserResponse?.must_change_password,
      });
      currentUser.set(currentUserResponse);
      csrfToken.set(currentUserResponse.csrf_token || null);
      theme.set(currentUserResponse.dark_mode ? "dark" : "light");
      bootNetworkError = false;
      // Skip data endpoints while the user must still change their password —
      // the middleware blocks them with 403, which would trigger a spurious
      // error toast before the password-change screen even appears.
      if (!currentUserResponse.must_change_password) {
        await loadPostAuthData();
      }
    } catch (err) {
      debugLog("loadMe:error", {
        message: err?.message ?? null,
        isNetworkError: !!err?.isNetworkError,
      });
      if (err.isNetworkError) {
        // Don't log out on a network hiccup — keep showing boot screen
        // with a retry option rather than forcing the user to log in again.
        bootNetworkError = true;
      } else {
        currentUser.set(false);
        csrfToken.set(null);
      }
    }
  }

  // Called whenever any API response returns 401/403 outside the auth
  // endpoints. Clears all client state and redirects to login.
  let _sessionExpiredHandling = false;
  function handleSessionExpired() {
    debugLog("sessionExpired:handle", {
      alreadyHandling: _sessionExpiredHandling,
    });
    if (_sessionExpiredHandling) return;
    _sessionExpiredHandling = true;
    stopNotifications();
    csrfToken.set(null);
    categories.set([]);
    absenceCategories.set([]);
    currentUser.set(false);
    go("/", false);
    toast($t("Your session has expired. Please sign in again."), "error");
    // Also call logout to clear the stale cookie, via api wrapper so CSRF header is included.
    api("/auth/logout", { method: "POST" }).catch(() => {});
    // Notify other tabs so they also return to login immediately.
    broadcastSession("session-expired");
    // NOTE: _sessionExpiredHandling is intentionally NOT reset here.
    // resetUnauthorizedGate() (called by Login.svelte after successful re-login)
    // also resets this flag via the onGateReset hook registered below.
  }

  // Keep the i18n label cache in sync with the store so absenceKindLabel
  // always has the latest DB-configured category names without importing
  // the store directly in i18n.js (which causes module isolation issues
  // in Vitest when svelte is mocked).
  $: setAbsenceCategoryCache($absenceCategories);

  $: if (!booting) {
    if ($currentUser) startNotifications();
    else stopNotifications();
  }

  // Listeners registered in onMount and cleaned up in onDestroy.
  let _unsubBroadcast = null;
  let _focusListener = null;

  // Somebody else signed in from another tab of this browser. Nothing of the
  // person before may stay, neither the open page nor the lists behind it, so
  // everything is read again as it is at the start.
  async function startOverAsSomebodyElse() {
    booting = true;
    stopNotifications();
    categories.set([]);
    absenceCategories.set([]);
    earliestStartDate.set(null);
    pageBuild += 1;
    await loadMe();
    booting = false;
  }

  async function onFocus() {
    if (!$currentUser) return;
    const openPage = pageKey;
    try {
      const validatedUser = await api("/auth/me");
      // Signed out while the answer was on its way: do not sign back in.
      if (!$currentUser) return;
      if (validatedUser.id !== $currentUser.id) {
        await startOverAsSomebodyElse();
        return;
      }
      // Refresh the full user object so that permission changes made by an
      // admin while this tab was in the background (e.g. enabling
      // allow_team_lead_manage_assistants) are reflected immediately without
      // requiring a manual page reload.
      currentUser.set(validatedUser);
      // Refresh CSRF token in case it rotated while the tab was hidden.
      csrfToken.set(validatedUser.csrf_token || null);
      // Sync dark mode preference in case it changed on another device.
      theme.set(validatedUser.dark_mode ? "dark" : "light");
    } catch (error) {
      // api("/auth/me") is excluded from the global 401 interceptor to prevent
      // redirect loops during normal boot. So we must handle session expiry
      // explicitly here: if the re-validation call gets a 401/403, treat it
      // as an expired session and trigger the full expiry flow.
      if (!error.isNetworkError) {
        handleSessionExpired();
      }
      // Network errors during tab-focus check are intentionally ignored.
      return;
    }
    // A page this person may no longer open has been replaced by now. The new
    // one is up to date.
    await tick();
    if (pageKey !== openPage) return;
    // A settings page may hold changes that are not saved yet, so it stays as
    // soon as somebody has clicked or typed on it. Untouched, it is built anew:
    // it would otherwise show, and later send back, what a colleague has
    // changed in the meantime. Every other page remembers which day it is and
    // is built anew on a later day.
    const outdated = isSettings
      ? !pageUsed
      : appTodayIsoDate($settings?.timezone) !== pageDay;
    if (outdated) {
      pageBuild += 1;
      return;
    }
    // Otherwise the page stays as it is, and those that show other people's
    // changes reload their data in place.
    announceTabReturn();
  }

  onMount(async () => {
    setUnauthorizedHandler(handleSessionExpired);
    // When Login.svelte calls resetUnauthorizedGate() after re-login,
    // also reset our local gate so the next session expiry is handled.
    setGateResetHandler(() => {
      _sessionExpiredHandling = false;
    });
    await loadSettings();
    try {
      const status = await api("/auth/setup-status");
      needsSetup = !!status?.needs_setup;
    } catch {}
    if (!needsSetup) {
      await loadMe();
    }
    booting = false;

    // Cross-tab: if another tab logs out or expires, mirror that here immediately.
    _unsubBroadcast = onSessionBroadcast((msg) => {
      debugLog("sessionBroadcast:received", {
        type: msg?.type ?? null,
      });
      if (msg.type === "session-expired" || msg.type === "logout") {
        if ($currentUser) {
          stopNotifications();
          csrfToken.set(null);
          categories.set([]);
          currentUser.set(false);
          go("/", false);
          if (msg.type === "session-expired") {
            toast(
              $t("Your session has expired. Please sign in again."),
              "error",
            );
          }
        }
      }
    });

    // Tab-focus re-validation: silently re-check the session whenever the user
    // returns to this tab after it was hidden/suspended. If the cookie has
    // expired the 401 triggers handleSessionExpired before the user interacts.
    _focusListener = () => {
      if (!document.hidden) onFocus();
    };
    document.addEventListener("visibilitychange", _focusListener);
  });

  onDestroy(() => {
    stopNotifications();
    if (_unsubBroadcast) {
      _unsubBroadcast();
      _unsubBroadcast = null;
    }
    if (_focusListener) {
      document.removeEventListener("visibilitychange", _focusListener);
      _focusListener = null;
    }
  });

  $: pathname = (() => {
    const idx = $path.indexOf("?");
    return idx >= 0 ? $path.slice(0, idx) : $path;
  })();

  const routeLoaders = {
    "/time": () => import("./routes/Time.svelte"),
    "/absences": () => import("./routes/Absences.svelte"),
    "/calendar": () => import("./routes/Calendar.svelte"),
    "/account": () => import("./routes/Account.svelte"),
    "/dashboard": () => import("./routes/Dashboard.svelte"),
    "/reports": () => import("./routes/Reports.svelte"),
    // Settings pages, in the order of the settings menu
    // (lib/app/settingsNav.js).
    "/settings/general": () => import("./routes/AdminSettings.svelte"),
    "/settings/holidays": () => import("./routes/AdminHolidays.svelte"),
    "/settings/work-rules": () => import("./routes/AdminWorkRules.svelte"),
    "/settings/categories": () => import("./routes/AdminCategories.svelte"),
    "/settings/users": () => import("./routes/AdminUsers.svelte"),
    "/settings/team-users": () => import("./routes/TeamUsers.svelte"),
    "/settings/team": () => import("./routes/TeamSettings.svelte"),
    "/settings/payroll-report": () =>
      import("./routes/AdminPayrollReport.svelte"),
    "/settings/timesheets": () => import("./routes/AdminTimesheets.svelte"),
    "/settings/email": () => import("./routes/AdminEmail.svelte"),
    "/settings/backups": () => import("./routes/AdminBackups.svelte"),
    "/settings/audit-log": () => import("./routes/AdminAuditLog.svelte"),
    "/settings/system-log": () => import("./routes/AdminSystemLog.svelte"),
  };
  const notFoundLoader = () => import("./routes/NotFound.svelte");

  // The page depends on this path alone, not on the user object. The user is
  // re-read every time the browser tab is shown again; as long as the path
  // stays the same, the open page is kept, including everything typed into it.
  $: targetPath = resolveTargetPath(pathname, $currentUser);
  $: routePromise = targetPath === null ? null : loadRoute(targetPath);
  // Raised to build the open page anew although its path stays the same.
  let pageBuild = 0;
  $: pageKey = `${targetPath} ${pageBuild}`;
  // The day the open page was built on, and whether anybody has clicked or
  // typed on it since; see onFocus.
  let pageDay = null;
  let pageUsed = false;
  $: rememberNewPage(pageKey);
  function rememberNewPage() {
    pageDay = appTodayIsoDate($settings?.timezone);
    pageUsed = false;
  }
  $: if (targetPath !== null && targetPath !== pathname) {
    correctAddress(targetPath);
  }
  $: document.title = $settings?.organization_name
    ? `${$t("Time tracking")} - ${$settings.organization_name}`
    : $t("Time tracking");
  // Show the settings menu whenever the user is in the /settings/* area and
  // may open at least one settings page (admins and team leads).
  $: isSettings =
    !!targetPath?.startsWith("/settings") && canOpenSettings($currentUser);

  function componentFromModule(loader) {
    return loader().then((module) => module.default);
  }

  function loadRoute(path) {
    return componentFromModule(routeLoaders[path] || notFoundLoader);
  }

  // Deferred, so that no store changes while Svelte is still working through
  // the statements that led here.
  function correctAddress(target) {
    debugLog("route:redirect", { target });
    setTimeout(() => go(target, false), 0);
  }

  function noteSettingsPageUse(event) {
    if (event.target.closest?.(".settings-main")) pageUsed = true;
  }

  // Intercept data-link clicks
  function onClick(event) {
    const linkElement = event.target.closest("a[data-link]");
    if (linkElement) {
      event.preventDefault();
      go(linkElement.getAttribute("href"));
    }
  }
</script>

<!-- Noted on the way down, so that no component can keep an event to itself. -->
<svelte:window
  on:click={onClick}
  on:click|capture={noteSettingsPageUse}
  on:input|capture={noteSettingsPageUse}
/>

{#if booting}
  <p class="zf-loading">{$t("Loading...")}</p>
{:else if bootNetworkError}
  <div class="zf-loading text-center">
    <p class="text-danger mb-16">
      {$t("Could not reach the server. Please check your connection.")}
    </p>
    <button
      class="zf-btn zf-btn-primary"
      on:click={async () => {
        booting = true;
        bootNetworkError = false;
        await loadMe();
        booting = false;
      }}
    >
      {$t("Retry")}
    </button>
  </div>
{:else if needsSetup}
  <Setup
    onComplete={(email) => {
      setupEmail = email;
      needsSetup = false;
    }}
  />
{:else if !$currentUser}
  <Login initialEmail={setupEmail} />
{:else if routePromise}
  <Layout>
    {#if isSettings}
      <!-- Settings pages share a frame: their menu and, beside or below it,
           the page. The menu stays in place while the page changes. -->
      <div class="settings-shell">
        <SettingsNav />
        <div class="settings-main">
          {#key pageKey}
            {#await routePromise}
              <p class="zf-loading">{$t("Loading...")}</p>
            {:then route}
              <svelte:component this={route} />
            {/await}
          {/key}
        </div>
      </div>
    {:else}
      {#key pageKey}
        {#await routePromise}
          <p class="zf-loading">{$t("Loading...")}</p>
        {:then route}
          <svelte:component this={route} />
        {/await}
      {/key}
    {/if}
  </Layout>
{:else}
  <p class="zf-loading">{$t("Loading...")}</p>
{/if}

<div class="toast-container">
  {#each $toasts as item (item.id)}
    <div class="toast toast-{item.type}">{item.message}</div>
  {/each}
</div>
