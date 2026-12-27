<script>
  import { api } from "../api.js";
  import { toast } from "../stores.js";
  import { t } from "../i18n.js";
  import Icon from "../Icons.svelte";
  import {
    compareTeamUserRows,
    userAvatarClass,
    userInitials,
  } from "../lib/domain/users.js";
  import UserDialog from "../dialogs/UserDialog.svelte";
  import ArchiveUserDialog from "../dialogs/ArchiveUserDialog.svelte";
  import RestoreUserDialog from "../dialogs/RestoreUserDialog.svelte";
  import FormSection from "../lib/ui/FormSection.svelte";

  // Active (non-archived) entries shown in the main list.
  let users = [];
  // Archived assistants the lead manages — shown in a separate list below.
  // A lead only ever sees assistants assigned (or formerly assigned) to them,
  // never anyone else. The backend enforces that scope.
  let archivedUsers = [];
  let showDialog = null;
  let archiveTarget = null;
  let restoreTarget = null;

  async function load() {
    let loaded;
    try {
      loaded = await api("/team-users");
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
      return;
    }
    // Groups by manageability (assistants after everyone else, matching every
    // other user list in the app), alphabetical by name within each group —
    // see compareTeamUserRows for why `can_manage` stands in for `role` here.
    const sorted = [...(loaded || [])].sort(compareTeamUserRows);
    // Split active rows from archived. Only manageable assistants ever carry
    // an archived_at; non-manageable colleagues are always active.
    users = sorted.filter((u) => !u.archived_at);
    archivedUsers = sorted.filter((u) => !!u.archived_at);
  }
  load();

  async function editUser(u) {
    try {
      showDialog = await api(`/team-users/${u.id}`);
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
      {$t("You can only manage assistants assigned to you.")}
    </div>
  </div>
  <div class="top-bar-actions">
    <button
      class="zf-btn zf-btn-primary zf-btn-sm"
      on:click={() => (showDialog = { role: "assistant" })}
    >
      <Icon name="Plus" size={13} />{$t("Add User")}
    </button>
  </div>
</div>

<div class="content-area page-medium">
  <FormSection title={$t("Active users")} flush>
    {#each users as u (u.id)}
      <div class="zf-list-row">
        <div
          class="avatar avatar-sm {userAvatarClass(u)}"
          class:dimmed={!u.can_manage}
        >
          {userInitials(u)}
        </div>
        <div class="flex-min0" class:dimmed={!u.can_manage}>
          <div class="zf-item-title">
            {u.first_name}
            {u.last_name}
          </div>
          {#if u.can_manage}
            <div class="text-hint">
              {$t("Assistant")}
            </div>
          {/if}
        </div>
        {#if u.can_manage}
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
              class="zf-btn zf-btn-ghost zf-btn-sm zf-btn-danger"
              title={$t("Archive")}
              aria-label={$t("Archive")}
              on:click={() => (archiveTarget = u)}
            >
              <Icon name="Archive" size={13} />
            </button>
          </div>
        {/if}
      </div>
    {/each}
  </FormSection>

  {#if archivedUsers.length > 0}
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
              {$t("Assistant")}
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

{#if showDialog}
  <UserDialog
    template={showDialog}
    lockedRole="assistant"
    apiBase="/team-users"
    onClose={(changed) => {
      showDialog = null;
      if (changed) load();
    }}
  />
{/if}

{#if archiveTarget}
  <ArchiveUserDialog
    user={archiveTarget}
    archiveApiPath={`/team-users/${archiveTarget.id}/archive`}
    onClose={(changed) => {
      archiveTarget = null;
      if (changed) load();
    }}
  />
{/if}

{#if restoreTarget}
  <RestoreUserDialog
    user={restoreTarget}
    restoreApiPath={`/team-users/${restoreTarget.id}/restore`}
    onClose={(changed) => {
      restoreTarget = null;
      if (changed) load();
    }}
  />
{/if}

<style>
  /* Members this team lead cannot manage stay listed but visually recede. */
  .dimmed {
    opacity: 0.5;
  }
</style>
