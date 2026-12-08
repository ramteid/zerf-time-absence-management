<script>
  import { onMount } from "svelte";
  import { api } from "../api.js";
  import Icon from "../Icons.svelte";
  import { currentUser, theme, toast } from "../stores.js";
  import { loadPostAuthData } from "../appData.js";
  import { t, roleLabel, formatHours } from "../i18n.js";
  import { fmtDate } from "../format.js";
  import { isAssistantUser } from "../rolePolicy.js";
  import { userAvatarClass, userInitials } from "../lib/domain/users.js";

  const WEEKDAY_NAMES_BY_ISO = {
    1: "Monday",
    2: "Tuesday",
    3: "Wednesday",
    4: "Thursday",
    5: "Friday",
  };
  // The weekdays this contract works, named rather than counted. Which days
  // they are is what decides the day's target hours, whether a day off costs a
  // leave day, and whether time booked on it counts as overtime — none of
  // which a bare number answers.
  $: workingDayNames = ($currentUser?.work_weekdays || [])
    .map((iso) => $t(WEEKDAY_NAMES_BY_ISO[iso]))
    .filter(Boolean)
    .join(", ");

  let cur = "",
    nw = "",
    nw2 = "",
    error = "";
  let savingTheme = false;
  let appInfo = { version: "unknown", git_commit: "unknown" };
  // Rows of the notification table, one per type the user's role can receive.
  let notificationPreferences = [];
  let savingNotifications = false;
  const NOTIFICATION_TYPE_LABELS = {
    my_absences: "Decisions on my absences",
    my_weeks: "Decisions on my weeks",
    my_reopen_requests: "Decisions on my edit requests",
    submission_reminders: "Submission reminders",
    team_absence_requests: "Absence requests from my team",
    team_auto_approved_absences: "Auto-approved absences of my team",
    team_submitted_weeks: "Weeks submitted by my team",
    team_reopen_requests: "Edit requests from my team",
    approval_reminders: "Approval reminders",
    payroll_report_blocked: "Payroll report held back",
  };
  $: isAssistantCurrentUser = isAssistantUser($currentUser);
  $: shortCommit = appInfo.git_commit.slice(0, 7);

  onMount(async () => {
    try {
      const info = await api("/app-info");
      if (info?.version && info?.git_commit) appInfo = info;
    } catch {
      // Build details are supplementary; the account page remains usable when
      // the deployment does not expose them.
    }
  });

  // A temporary password blocks every other endpoint until it is changed, so
  // the table loads once that is done — also when it happens on this page.
  let notificationPreferencesRequested = false;
  $: if (
    !$currentUser.must_change_password &&
    !notificationPreferencesRequested
  ) {
    // eslint-disable-next-line no-useless-assignment
    notificationPreferencesRequested = true;
    loadNotificationPreferences();
  }

  async function loadNotificationPreferences() {
    try {
      const rows = await api("/auth/notification-preferences");
      notificationPreferences = Array.isArray(rows) ? rows : [];
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
    }
  }

  async function setNotificationChannel(type, channel, checkbox) {
    const enabled = checkbox.checked;
    if (savingNotifications) {
      checkbox.checked = !enabled;
      return;
    }
    savingNotifications = true;
    const changedRow = notificationPreferences.find((row) => row.type === type);
    try {
      notificationPreferences = await api("/auth/notification-preferences", {
        method: "PUT",
        body: [{ ...changedRow, [channel]: enabled }],
      });
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
      // The stored value did not change, so Svelte would leave the box as
      // clicked; put it back by hand.
      checkbox.checked = !enabled;
    } finally {
      savingNotifications = false;
    }
  }

  async function toggleDarkMode() {
    if (savingTheme) return;
    savingTheme = true;
    const next = $theme === "dark" ? false : true;
    try {
      await api("/auth/preferences", {
        method: "PUT",
        body: { dark_mode: next },
      });
      theme.set(next ? "dark" : "light");
      currentUser.update((u) => ({ ...u, dark_mode: next }));
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
    } finally {
      savingTheme = false;
    }
  }

  async function changePassword() {
    error = "";
    if (nw !== nw2) {
      error = $t("Passwords do not match.");
      return;
    }
    try {
      await api("/auth/password", {
        method: "PUT",
        body: {
          current_password: $currentUser.must_change_password ? undefined : cur,
          new_password: nw,
        },
      });
      currentUser.update((u) => ({ ...u, must_change_password: false }));
      // A first-login password change lifts the must_change_password gate that
      // made boot skip the per-user data loads. Run the same shared loader now
      // so the session is fully populated (notably the absence-request
      // dropdown) without requiring a manual page reload. Fire-and-forget: the
      // confirmation toast must not wait on these background fetches.
      loadPostAuthData();
      toast($t("Password changed."), "ok");
      cur = "";
      nw = "";
      nw2 = "";
    } catch (e) {
      error = $t(e?.message || "Error");
    }
  }
</script>

<div class="top-bar page-narrow">
  <div class="top-bar-title">
    <h1>{$t("Account")}</h1>
    <div class="top-bar-subtitle">{$t("Your profile & preferences")}</div>
  </div>
</div>

<div class="content-area page-narrow">
  {#if $currentUser.must_change_password}
    <div class="zf-card zf-card-warning">
      <strong class="text-warning">{$t("Please change your password.")}</strong>
      <p class="fs-14 text-tertiary mt-4">
        {$t("You are using a temporary password.")}
      </p>
    </div>
  {/if}

  <!-- Profile card -->
  <div class="zf-card zf-card-section">
    <div class="profile-head">
      <div class="avatar avatar-lg {userAvatarClass($currentUser)}">
        {userInitials($currentUser)}
      </div>
      <div>
        <div class="profile-name">
          {$currentUser.first_name}
          {$currentUser.last_name}
        </div>
        <div class="fs-14 text-tertiary">
          {roleLabel($currentUser.role)}
        </div>
      </div>
    </div>
    <div class="field-row">
      <div>
        <label class="zf-label" for="account-email">{$t("Email")}</label>
        <input
          id="account-email"
          class="zf-input text-secondary"
          value={$currentUser.email}
          readonly
        />
      </div>
      {#if !isAssistantCurrentUser}
        <div>
          <label class="zf-label" for="account-weekly-hours">
            {$t("Weekly hours")}
          </label>
          <input
            id="account-weekly-hours"
            class="zf-input text-secondary"
            value={$t("{hours} / week", {
              hours: formatHours($currentUser.weekly_hours),
            })}
            readonly
          />
        </div>
        <div>
          <label class="zf-label" for="account-working-days">
            {$t("Working days")}
          </label>
          <input
            id="account-working-days"
            class="zf-input text-secondary"
            value={workingDayNames}
            readonly
          />
        </div>
      {/if}
      <div>
        <label class="zf-label" for="account-start-date">
          {$t("Start date")}
        </label>
        <input
          id="account-start-date"
          class="zf-input text-secondary"
          value={fmtDate($currentUser.start_date)}
          readonly
        />
      </div>
      {#if $currentUser.approvers && $currentUser.approvers.length > 0}
        <div>
          <div class="zf-label">{$t("Approvers")}</div>
          <div class="text-note value-line">
            {$currentUser.approvers
              .map((a) => `${a.first_name} ${a.last_name}`)
              .join(", ")}
          </div>
        </div>
      {/if}
    </div>
  </div>

  <!-- Password -->
  <div class="zf-card zf-card-section">
    <div class="field-card-title">{$t("Change password")}</div>
    <div class="field-group">
      {#if !$currentUser.must_change_password}
        <div>
          <label class="zf-label" for="account-current-password">
            {$t("Current password")}
          </label>
          <input
            id="account-current-password"
            class="zf-input"
            type="password"
            bind:value={cur}
            autocomplete="current-password"
          />
        </div>
      {/if}
      <div class="field-row">
        <div>
          <label class="zf-label" for="account-new-password">
            {$t("New password (min 12 chars)")}
          </label>
          <input
            id="account-new-password"
            class="zf-input"
            type="password"
            bind:value={nw}
            minlength="12"
            autocomplete="new-password"
          />
        </div>
        <div>
          <label class="zf-label" for="account-confirm-password">
            {$t("Confirm new password")}
          </label>
          <input
            id="account-confirm-password"
            class="zf-input"
            type="password"
            bind:value={nw2}
            minlength="12"
            autocomplete="new-password"
          />
        </div>
      </div>
      <div class="error-text">{error}</div>
      <div class="form-actions">
        <button class="zf-btn zf-btn-primary" on:click={changePassword}>
          {$t("Save")}
        </button>
      </div>
    </div>
  </div>

  <!-- Appearance -->
  <div class="zf-card zf-card-section">
    <div class="field-card-title">{$t("Appearance")}</div>
    <div class="field-toggle-row">
      <div>
        <div class="field-toggle-row-title">{$t("Dark mode")}</div>
        <div class="field-toggle-row-hint">{$t("Use dark colour scheme")}</div>
      </div>
      <button
        class="zf-btn"
        on:click={toggleDarkMode}
        aria-pressed={$theme === "dark"}
        disabled={savingTheme}
      >
        {$theme === "dark" ? $t("Enabled") : $t("Disabled")}
      </button>
    </div>
  </div>

  {#if notificationPreferences.length > 0}
    <div class="zf-card zf-card-section">
      <div class="field-card-title">{$t("Notifications")}</div>
      <div class="field-toggle-row-hint mb-12">
        {$t("Choose which notifications you receive in the app and by email.")}
      </div>
      <table class="zf-table notification-table">
        <thead>
          <tr>
            <th>{$t("Notification type")}</th>
            <th class="channel-col">{$t("App")}</th>
            <th class="channel-col">{$t("Email")}</th>
          </tr>
        </thead>
        <tbody>
          {#each notificationPreferences as row (row.type)}
            {@const label = $t(NOTIFICATION_TYPE_LABELS[row.type] || row.type)}
            <tr>
              <td>{label}</td>
              <td class="channel-col">
                <input
                  type="checkbox"
                  checked={row.in_app}
                  disabled={savingNotifications}
                  aria-label="{label}: {$t('App')}"
                  on:change={(e) =>
                    setNotificationChannel(row.type, "in_app", e.target)}
                />
              </td>
              <td class="channel-col">
                <input
                  type="checkbox"
                  checked={row.email}
                  disabled={savingNotifications}
                  aria-label="{label}: {$t('Email')}"
                  on:change={(e) =>
                    setNotificationChannel(row.type, "email", e.target)}
                />
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}

  <section class="about" aria-label="About">
    <span>ZERF {appInfo.version} ({shortCommit})</span>
    <a
      href="https://github.com/ramteid/zerf-time-absence-management"
      target="_blank"
      rel="noopener noreferrer"
    >
      <Icon name="GitHub" size={16} />
      GitHub
    </a>
  </section>
</div>

<style>
  .profile-head {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-bottom: 20px;
  }

  .profile-name {
    font-size: 1.1875rem;
    font-weight: 400;
  }

  /* Read-only preference value aligned with the input rows around it. */
  .value-line {
    padding: 6px 0;
  }

  .form-actions {
    display: flex;
    justify-content: flex-end;
  }

  .notification-table {
    width: 100%;
  }

  .notification-table .channel-col {
    width: 4.5rem;
    text-align: center;
  }

  .about {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin: 32px 0 8px;
    color: var(--text-tertiary);
    font-size: 0.8125rem;
  }

  .about a {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: inherit;
    text-decoration: none;
  }

  .about a:hover {
    color: var(--text-primary);
    text-decoration: underline;
  }
</style>
