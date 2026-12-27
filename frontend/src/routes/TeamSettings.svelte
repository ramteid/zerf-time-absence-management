<script>
  import { api } from "../api.js";
  import { toast, currentUser } from "../stores.js";
  import { t, roleLabel } from "../i18n.js";
  import { sortUsersByRoleThenName } from "../lib/domain/users.js";
  import FormSection from "../lib/ui/FormSection.svelte";

  // "Auto-approval" page of the settings, for admins and team leads alike:
  // one row per person, with one box for their weeks and one for their edit
  // requests. A box is saved the moment it is ticked.

  let rows = [];
  let loading = true;
  let saving = {};

  async function load() {
    loading = true;
    try {
      const loaded = await api("/team-settings");
      rows = sortUsersByRoleThenName(loaded);
    } catch (e) {
      rows = [];
      toast($t(e?.message || "Error"), "error");
    } finally {
      loading = false;
    }
  }
  load();

  // Sends the one box that was ticked and nothing else. The other one may have
  // been changed by somebody else since this page was opened, and sending the
  // old value along would undo that.
  async function toggle(row, setting) {
    saving = { ...saving, [row.user_id]: true };
    try {
      await api(`/team-settings/${row.user_id}`, {
        method: "PUT",
        body: { [setting]: row[setting] },
      });
      toast($t("Settings saved."), "ok");
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
      // Re-fetch server state to ensure UI is in sync.
      await load();
    } finally {
      saving = { ...saving, [row.user_id]: false };
    }
  }

  function rowDisabled(row) {
    return (
      saving[row.user_id] ||
      (!$currentUser?.permissions?.is_admin && $currentUser?.id === row.user_id)
    );
  }
</script>

<div class="top-bar page-medium">
  <div class="top-bar-title">
    <h1>{$t("Auto-approval")}</h1>
    <div class="top-bar-subtitle">
      {$t(
        "Whose weeks and edit requests are approved without anybody looking.",
      )}
    </div>
  </div>
</div>

<div class="content-area page-medium">
  {#if loading}
    <p>{$t("Loading...")}</p>
  {:else}
    <FormSection
      title={$t("Approve automatically")}
      info={$t("info_auto_approval")}
      flush
    >
      {#each rows as row (row.user_id)}
        <div class="zf-list-row team-setting-row">
          <div class="team-setting-person">
            <div class="zf-item-title">
              {row.first_name}
              {row.last_name}
              {#if $currentUser?.id === row.user_id}
                <span class="text-tertiary fw-400">· {$t("you")}</span>
              {/if}
            </div>
            <div class="text-hint team-setting-contact">
              {roleLabel(row.role)} · {row.email}
            </div>
          </div>
          <div class="team-setting-boxes">
            <label class="zf-check-label">
              <input
                type="checkbox"
                bind:checked={row.allow_submission_without_approval}
                on:change={() =>
                  toggle(row, "allow_submission_without_approval")}
                disabled={rowDisabled(row)}
              />
              <span>{$t("Weeks")}</span>
            </label>
            <label class="zf-check-label">
              <input
                type="checkbox"
                bind:checked={row.allow_reopen_without_approval}
                on:change={() => toggle(row, "allow_reopen_without_approval")}
                disabled={rowDisabled(row)}
              />
              <span>{$t("Edit requests")}</span>
            </label>
          </div>
        </div>
      {/each}
      {#if rows.length === 0}
        <div class="zf-empty">
          {$t("No data.")}
        </div>
      {/if}
    </FormSection>
    <p class="zf-form-note">{$t("Changes are saved right away.")}</p>
  {/if}
</div>

<style>
  /* Name on the left, the two boxes on the right. When the row gets too
     narrow for both, the boxes move under the name. */
  .team-setting-row {
    flex-wrap: wrap;
    gap: 8px 20px;
  }

  .team-setting-person {
    flex: 1 1 220px;
    min-width: 0;
  }

  /* A long e-mail address must not push the boxes out of the card. */
  .team-setting-contact {
    overflow-wrap: anywhere;
  }

  .team-setting-boxes {
    display: flex;
    flex: 0 0 auto;
    flex-wrap: wrap;
    gap: 8px 20px;
  }
</style>
