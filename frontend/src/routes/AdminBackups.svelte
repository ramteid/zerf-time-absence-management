<script>
  // "Backups" page of the settings: how often the data is backed up, whether a
  // copy goes to Nextcloud, and a button to back up right away.
  //
  // Backups and the monthly timesheet upload are saved through the same
  // endpoint, which changes only the fields it is sent. This page sends the
  // backup fields alone; the timesheet upload has a page of its own.
  import { onDestroy } from "svelte";
  import { api } from "../api.js";
  import { toast } from "../stores.js";
  import { t } from "../i18n.js";
  import { fmtDateTime } from "../format.js";
  import { passwordPayload } from "../lib/api/settingsApi.js";
  import { isWholeNumberBetween } from "../lib/domain/numbers.js";
  import FormSection from "../lib/ui/FormSection.svelte";
  import FormField from "../lib/ui/FormField.svelte";
  import CheckField from "../lib/ui/CheckField.svelte";
  import StoredPasswordField from "../lib/ui/StoredPasswordField.svelte";
  import InfoTip from "../lib/ui/InfoTip.svelte";

  let backupSettings = {};
  // False until the stored settings are on the page. Saving before that would
  // write the empty form over them.
  let loaded = false;
  let saving = false;
  let requestingBackup = false;
  let backupPollTimer = null;

  // The password is write-only; a new value is tracked separately.
  let uploadPassword = "";
  let clearPassword = false;

  async function load() {
    try {
      backupSettings = await api("/settings");
      loaded = true;
    } catch (e) {
      toast(e?.message || $t("Error"), "error");
    }
  }
  load();

  // The more recent of the two backup timestamps -- a scheduled run
  // (backup_last_success_at) and a manual "Back up now" run
  // (backup_last_manual_at) are tracked separately on the backend (see
  // AGENTS.md) so a manual click never postpones the schedule, but the admin
  // just wants to know when a backup last actually happened.
  function lastBackupFrom(settings) {
    return laterOf(
      settings?.backup_last_success_at,
      settings?.backup_last_manual_at,
    );
  }

  $: lastBackupAt = lastBackupFrom(backupSettings);

  function laterOf(a, b) {
    if (!a) return b || null;
    if (!b) return a;
    // Both are UTC timestamps in the same zero-padded ISO 8601 shape written
    // by backup.sh (YYYY-MM-DDTHH:MM:SSZ), so lexicographic string comparison
    // is also chronological order -- no need to parse them into Dates.
    return a > b ? a : b;
  }

  function stopBackupPoll() {
    if (backupPollTimer) {
      clearInterval(backupPollTimer);
      backupPollTimer = null;
    }
  }
  onDestroy(stopBackupPoll);

  // The backup itself happens in a separate, network-isolated container
  // (see AGENTS.md's Deployment section, `backup_net`) that polls for the
  // request rather than being called directly, so it is not done by the time
  // this request returns. Poll briefly afterward so "Last backup" updates on
  // its own once it lands, instead of requiring a manual page reload.
  function pollForBackupCompletion(previousLastBackup) {
    stopBackupPoll();
    let attempts = 0;
    backupPollTimer = setInterval(async () => {
      attempts += 1;
      // Only the two timestamps are taken from the refreshed settings: the
      // fields on this page are bound straight into `backupSettings`, so
      // replacing the whole object would throw away what the admin typed
      // while waiting.
      let fresh = previousLastBackup;
      try {
        const refreshed = await api("/settings");
        fresh = lastBackupFrom(refreshed);
        backupSettings = {
          ...backupSettings,
          backup_last_success_at: refreshed.backup_last_success_at,
          backup_last_manual_at: refreshed.backup_last_manual_at,
        };
      } catch {
        // A failed refresh must still fall through to the attempt cap below,
        // otherwise the rejection would skip the stop check and leave this
        // interval running until the component is destroyed.
      }
      if (fresh !== previousLastBackup || attempts >= 6) {
        stopBackupPoll();
      }
    }, 10000);
  }

  async function save() {
    const uploadEnabled = !!backupSettings.backup_upload_enabled;
    const uploadUrl = (backupSettings.backup_upload_url || "").trim();
    if (!isWholeNumberBetween(backupSettings.backup_interval_days, 1, 365)) {
      toast(
        $t("{field}: enter a whole number from {min} to {max}.", {
          field: $t("Days between backups"),
          min: 1,
          max: 365,
        }),
        "error",
      );
      return;
    }
    if (uploadEnabled && !uploadUrl) {
      toast(
        $t(
          "A Nextcloud share URL is required to enable database backup upload.",
        ),
        "error",
      );
      return;
    }
    saving = true;
    try {
      const body = {
        backup_interval_days: backupSettings.backup_interval_days,
        backup_upload_enabled: uploadEnabled,
        // The fields below the box are locked while it is off, so nobody can
        // correct them there. What they still hold is left out, and the server
        // keeps what it has; only an emptied link is sent, to remove it.
        backup_upload_url: uploadEnabled || !uploadUrl ? uploadUrl : undefined,
        backup_upload_password: passwordPayload(
          uploadEnabled ? uploadPassword : "",
          clearPassword,
        ),
      };
      backupSettings = await api("/settings/uploads", { method: "PUT", body });
      uploadPassword = "";
      clearPassword = false;
      toast($t("Settings saved."), "ok");
    } catch (e) {
      toast(e?.message || $t("Error"), "error");
    } finally {
      saving = false;
    }
  }

  async function backupNow() {
    requestingBackup = true;
    const previousLastBackup = lastBackupFrom(backupSettings);
    try {
      await api("/settings/uploads/backup/run-now", { method: "POST" });
      toast($t("Backup requested."), "ok");
      pollForBackupCompletion(previousLastBackup);
    } catch (e) {
      toast(e?.message || $t("Backup request failed."), "error");
    } finally {
      requestingBackup = false;
    }
  }
</script>

<div class="top-bar page-medium">
  <div class="top-bar-title">
    <h1>{$t("Backups")}</h1>
    <div class="top-bar-subtitle">
      {$t("Copies of all data, in case something goes wrong.")}
    </div>
  </div>
</div>

<div class="content-area page-medium">
  <FormSection title={$t("On this server")}>
    <div class="zf-form-grid">
      <FormField
        label={$t("Days between backups")}
        forId="backup-interval"
        info={$t("info_backup_interval")}
      >
        <input
          id="backup-interval"
          class="zf-input zf-input-short"
          type="number"
          min="1"
          max="365"
          bind:value={backupSettings.backup_interval_days}
          placeholder="1"
        />
      </FormField>
    </div>
    <div class="backup-now">
      <span class="zf-action-with-info">
        <button
          class="zf-btn zf-btn-accent-soft"
          on:click={backupNow}
          disabled={requestingBackup || saving || !loaded}
        >
          {requestingBackup ? $t("Requesting...") : $t("Back up now")}
        </button>
        <InfoTip text={$t("info_backup_now")} label={$t("Back up now")} />
      </span>
      <span class="zf-form-note">
        {#if lastBackupAt}
          {$t("Last backup: {time}", { time: fmtDateTime(lastBackupAt) })}
        {:else}
          {$t("No backup has run yet.")}
        {/if}
      </span>
    </div>
  </FormSection>

  <FormSection title={$t("Copy in Nextcloud")}>
    <CheckField
      label={$t("Upload database backups")}
      info={$t("info_backup_upload")}
      bind:checked={backupSettings.backup_upload_enabled}
    />
    <div class="zf-form-grid">
      <FormField
        label={$t("Nextcloud share link")}
        forId="backup-upload-url"
        info={$t("info_share_link")}
      >
        <input
          id="backup-upload-url"
          class="zf-input"
          type="url"
          bind:value={backupSettings.backup_upload_url}
          placeholder="https://nextcloud.example.com/s/abc123"
          disabled={!backupSettings.backup_upload_enabled}
        />
      </FormField>
      <StoredPasswordField
        id="backup-upload-password"
        label={$t("Password")}
        optional
        stored={!!backupSettings.backup_upload_password_set}
        bind:value={uploadPassword}
        bind:clear={clearPassword}
        disabled={!backupSettings.backup_upload_enabled}
      />
    </div>
  </FormSection>

  <div class="zf-form-actions">
    <button
      class="zf-btn zf-btn-primary"
      on:click={save}
      disabled={saving || !loaded}
    >
      {saving ? $t("Saving...") : $t("Save")}
    </button>
  </div>
</div>

<style>
  /* The button and, beside it, when the last backup ran. */
  .backup-now {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 14px;
  }
</style>
