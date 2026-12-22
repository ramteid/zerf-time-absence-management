<script>
  import { api, csrfToken } from "../api.js";
  import { currentUser, settings as appSettings, toast } from "../stores.js";
  import { t, roleLabel } from "../i18n.js";
  import Icon from "../Icons.svelte";
  import UserDialog from "../dialogs/UserDialog.svelte";
  import TempPasswordDialog from "../dialogs/TempPasswordDialog.svelte";
  import ArchiveUserDialog from "../dialogs/ArchiveUserDialog.svelte";
  import RestoreUserDialog from "../dialogs/RestoreUserDialog.svelte";
  import FlextimeAccountDialog from "../dialogs/FlextimeAccountDialog.svelte";
  import { getArchivedUsers } from "../lib/api/usersApi.js";
  import {
    sortUsersByRoleThenName,
    userAvatarClass,
    userInitials,
  } from "../lib/domain/users.js";
  import { confirmDialog } from "../confirm.js";
  import { hasFlextimeAccount, tracksOwnTime } from "../rolePolicy.js";
  import FormSection from "../lib/ui/FormSection.svelte";
  import CheckField from "../lib/ui/CheckField.svelte";

  let users = [];
  // Archived users are shown in a separate list below the active roster.
  // They are never mixed into the main list (no greyed-out rows).
  let archivedUsers = [];
  let showDialog = null;
  let resetPwData = null;
  // The user object selected for archiving — triggers ArchiveUserDialog.
  let archiveTarget = null;
  // The archived user object selected for restoring — triggers RestoreUserDialog.
  let restoreTarget = null;
  // The user whose flextime account is open. Balance corrections live here
  // rather than in the user dialog: they are dated ledger entries, not a
  // profile setting that could be edited into rewriting past reports.
  let flextimeTarget = null;
  // Whether SMTP is configured — controls the warning shown in TempPasswordDialog.
  let smtpEnabled = false;
  // The allow_team_lead_manage_assistants setting, shown above the user list.
  // It is saved the moment the box is ticked, like the per-person boxes on the
  // "Auto-approval" page: a lone checkbox with a Save button of its own is easy
  // to tick and then forget to save.
  let allowTeamLeadManageAssistants = false;
  let savingAssistantSetting = false;
  // The settings the page loaded; the save sends back the fields the endpoint
  // insists on with every request.
  let loadedSettings = null;

  async function load() {
    const loaded = await api("/users");
    users = sortUsersByRoleThenName(loaded);
    try {
      archivedUsers = sortUsersByRoleThenName(await getArchivedUsers());
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
    }
    // Load settings once to populate the toggle and SMTP status.
    try {
      loadedSettings = await api("/settings");
      smtpEnabled = !!loadedSettings.smtp_enabled;
      allowTeamLeadManageAssistants =
        !!loadedSettings.allow_team_lead_manage_assistants;
    } catch {}
  }
  load();

  async function saveAssistantSetting() {
    savingAssistantSetting = true;
    try {
      // Only this one setting changes. The endpoint still asks for language,
      // time format, country and region with every save, so they are read
      // fresh and sent back unchanged; everything left out stays as stored.
      const current = await api("/settings");
      const body = {
        ui_language: current.ui_language,
        time_format: current.time_format,
        timezone: current.timezone || undefined,
        country: current.country || "",
        region: current.region || "",
        allow_team_lead_manage_assistants: allowTeamLeadManageAssistants,
      };
      const saved = await api("/settings", { method: "PUT", body });
      loadedSettings = saved;
      allowTeamLeadManageAssistants = !!saved.allow_team_lead_manage_assistants;
      // Sync the global settings store so other views see the updated value.
      appSettings.set(saved);
      toast($t("Settings saved."), "ok");
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
      // Nothing was stored, so the box goes back to what is stored.
      allowTeamLeadManageAssistants =
        !!loadedSettings?.allow_team_lead_manage_assistants;
    } finally {
      savingAssistantSetting = false;
    }
  }

  async function refreshCurrentUser() {
    const refreshedUser = await api("/auth/me");
    currentUser.set(refreshedUser);
    csrfToken.set(refreshedUser.csrf_token || null);
  }

  async function resetPw(userId) {
    if (
      !(await confirmDialog(
        $t("Reset password?"),
        $t("A temporary password will be generated."),
        { confirm: $t("Reset PW") },
      ))
    )
      return;
    try {
      const resetResponse = await api(`/users/${userId}/reset-password`, {
        method: "POST",
      });
      resetPwData = { password: resetResponse.temporary_password };
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
    }
  }

  async function editUser(u) {
    try {
      showDialog = await api(`/users/${u.id}`);
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
    }
  }

  function fmtDate(isoString) {
    if (!isoString) return "";
    try {
      return new Date(isoString).toLocaleDateString();
    } catch {
      return isoString;
    }
  }
</script>

<div class="top-bar page-medium">
  <div class="top-bar-title">
    <h1>{$t("Users")}</h1>
    <div class="top-bar-subtitle">
      {$t("Everybody who can sign in.")}
    </div>
  </div>
  <div class="top-bar-actions">
    <button
      class="zf-btn zf-btn-primary zf-btn-sm"
      on:click={() => (showDialog = {})}
    >
      <Icon name="Plus" size={13} />{$t("Add User")}
    </button>
  </div>
</div>

<div class="content-area page-medium">
  <FormSection title={$t("Team leads")}>
    <CheckField
      label={$t("Team leads may create their own assistants")}
      info={$t("info_team_lead_assistants")}
      bind:checked={allowTeamLeadManageAssistants}
      disabled={savingAssistantSetting}
      on:change={saveAssistantSetting}
    />
  </FormSection>

  <FormSection title={$t("Active users")} flush>
    <div data-testid="user-roster">
      {#each users as u (u.id)}
        <div class="zf-list-row">
          <div class="avatar {userAvatarClass(u)} avatar-sm">
            {userInitials(u)}
          </div>
          <div class="flex-min0">
            <div class="zf-item-title">
              {u.first_name}
              {u.last_name}
            </div>
            <div class="text-hint">
              {roleLabel(u.role)}
            </div>
          </div>
          <div class="zf-actions">
            <button
              class="zf-btn zf-btn-ghost zf-btn-sm"
              title={$t("Edit")}
              aria-label={$t("Edit")}
              on:click={() => editUser(u)}
            >
              <Icon name="Edit" size={13} />
            </button>
            <button
              class="zf-btn zf-btn-ghost zf-btn-sm"
              title={$t("Reset password")}
              aria-label={$t("Reset password")}
              on:click={() => resetPw(u.id)}
            >
              <Icon name="Shield" size={13} />
            </button>
            <!-- Only people who actually have a flextime ledger: assistants
                 have no flextime account, pure-admins track no time. -->
            {#if hasFlextimeAccount(u) && tracksOwnTime(u)}
              <button
                class="zf-btn zf-btn-ghost zf-btn-sm"
                title={$t("Flextime account")}
                aria-label={$t("Flextime account")}
                on:click={() => (flextimeTarget = u)}
              >
                <Icon name="Clock" size={13} />
              </button>
            {/if}
            <!-- Archive: data is preserved and restorable from the Archived list. -->
            <button
              class="zf-btn zf-btn-ghost zf-btn-sm zf-btn-danger"
              title={$t("Archive")}
              aria-label={$t("Archive")}
              on:click={() => (archiveTarget = u)}
            >
              <Icon name="Archive" size={13} />
            </button>
          </div>
        </div>
      {/each}
    </div>
  </FormSection>

  {#if archivedUsers.length > 0}
    <!-- Archived users live below the active roster, never mixed in. -->
    <FormSection title={$t("Archived Users")} flush>
      {#each archivedUsers as u (u.id)}
        <div class="zf-list-row">
          <div class="avatar {userAvatarClass(u)} avatar-sm">
            {userInitials(u)}
          </div>
          <div class="flex-min0">
            <div class="zf-item-title">
              {u.first_name}
              {u.last_name}
            </div>
            <div class="text-hint">
              {roleLabel(u.role)}
              · {$t("Archived on {date}", { date: fmtDate(u.archived_at) })}
            </div>
          </div>
          <div class="zf-actions">
            <button
              class="zf-btn zf-btn-ghost zf-btn-sm"
              title={$t("Restore")}
              aria-label={$t("Restore")}
              on:click={() => (restoreTarget = u)}
            >
              <Icon name="Check" size={13} />
            </button>
          </div>
        </div>
      {/each}
    </FormSection>
  {/if}
</div>

{#if resetPwData}
  <TempPasswordDialog
    password={resetPwData.password}
    {smtpEnabled}
    mode="reset"
    title={$t("Password reset.")}
    onDismiss={() => (resetPwData = null)}
  />
{/if}

{#if showDialog}
  <UserDialog
    template={showDialog}
    onClose={async (changed) => {
      const editedUserId = showDialog?.id;
      showDialog = null;
      if (changed) {
        if (editedUserId === $currentUser?.id) {
          try {
            await refreshCurrentUser();
          } catch (e) {
            toast($t(e?.message || "Error"), "error");
          }
        }
        load();
      }
    }}
  />
{/if}

{#if flextimeTarget}
  <FlextimeAccountDialog
    userId={flextimeTarget.id}
    canEdit={true}
    onClose={(changed) => {
      flextimeTarget = null;
      if (changed) load();
    }}
  />
{/if}

{#if archiveTarget}
  <ArchiveUserDialog
    user={archiveTarget}
    onClose={(changed) => {
      archiveTarget = null;
      if (changed) load();
    }}
  />
{/if}

{#if restoreTarget}
  <RestoreUserDialog
    user={restoreTarget}
    onClose={(changed) => {
      restoreTarget = null;
      if (changed) load();
    }}
  />
{/if}
