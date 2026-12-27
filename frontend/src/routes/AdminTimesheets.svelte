<script>
  // "Timesheets" page of the settings: the monthly upload of everybody's
  // timesheet PDF to a Nextcloud share.
  //
  // The upload is saved through the same endpoint as the backups, which
  // changes only the fields it is sent. This page sends the timesheet fields
  // alone; the backups have a page of their own.
  import { api } from "../api.js";
  import { toast } from "../stores.js";
  import { t } from "../i18n.js";
  import { passwordPayload } from "../lib/api/settingsApi.js";
  import { isWholeNumberBetween } from "../lib/domain/numbers.js";
  import FormSection from "../lib/ui/FormSection.svelte";
  import FormField from "../lib/ui/FormField.svelte";
  import CheckField from "../lib/ui/CheckField.svelte";
  import StoredPasswordField from "../lib/ui/StoredPasswordField.svelte";
  import InfoTip from "../lib/ui/InfoTip.svelte";

  let uploadSettings = {};
  // False until the stored settings are on the page. Saving before that would
  // write the empty form over them.
  let loaded = false;
  let saving = false;
  let uploading = false;

  // The password is write-only; a new value is tracked separately.
  let uploadPassword = "";
  let clearPassword = false;

  // What saving the form would send.
  function requestBody(form, typedPassword, clearStored) {
    const enabled = !!form.report_upload_enabled;
    const url = (form.report_upload_url || "").trim();
    return {
      report_upload_enabled: enabled,
      // The fields below the box are locked while it is off, so nobody can
      // correct them there. What they still hold is left out, and the server
      // keeps what it has; only an emptied link is sent, to remove it.
      report_upload_url: enabled || !url ? url : undefined,
      report_upload_password: passwordPayload(
        enabled ? typedPassword : "",
        clearStored,
      ),
      report_upload_day_of_month: enabled
        ? form.report_upload_day_of_month
        : undefined,
    };
  }

  // The form as it was last loaded or saved. "Upload now" works with the
  // stored settings, so it is only offered while the form shows just those:
  // after a change it would upload to the old address, or not at all.
  let storedForm = "";
  $: formNow = JSON.stringify(
    requestBody(uploadSettings, uploadPassword, clearPassword),
  );
  $: canUploadNow =
    loaded && !!uploadSettings.report_upload_enabled && formNow === storedForm;

  function showStored(storedSettings) {
    uploadSettings = storedSettings;
    uploadPassword = "";
    clearPassword = false;
    storedForm = JSON.stringify(requestBody(storedSettings, "", false));
  }

  async function load() {
    try {
      showStored(await api("/settings"));
      loaded = true;
    } catch (e) {
      toast(e?.message || $t("Error"), "error");
    }
  }
  load();

  async function save() {
    const body = requestBody(uploadSettings, uploadPassword, clearPassword);
    if (body.report_upload_enabled && !body.report_upload_url) {
      toast(
        $t("A Nextcloud share URL is required to enable report PDF upload."),
        "error",
      );
      return;
    }
    if (
      body.report_upload_enabled &&
      !isWholeNumberBetween(body.report_upload_day_of_month, 1, 28)
    ) {
      toast(
        $t("{field}: enter a whole number from {min} to {max}.", {
          field: $t("Upload day (1-28)"),
          min: 1,
          max: 28,
        }),
        "error",
      );
      return;
    }
    saving = true;
    try {
      showStored(await api("/settings/uploads", { method: "PUT", body }));
      toast($t("Settings saved."), "ok");
    } catch (e) {
      toast(e?.message || $t("Error"), "error");
    } finally {
      saving = false;
    }
  }

  async function runNow() {
    uploading = true;
    try {
      await api("/settings/uploads/report/run-now", { method: "POST" });
      toast($t("Upload started."), "ok");
    } catch (e) {
      toast(e?.message || $t("Upload failed."), "error");
    } finally {
      uploading = false;
    }
  }
</script>

<div class="top-bar page-medium">
  <div class="top-bar-title">
    <h1>{$t("Timesheets")}</h1>
    <div class="top-bar-subtitle">
      {$t("Every month, everybody's timesheet as a PDF in Nextcloud.")}
    </div>
  </div>
</div>

<div class="content-area page-medium">
  <FormSection title={$t("Monthly upload")}>
    <CheckField
      label={$t("Upload timesheets")}
      info={$t("info_timesheet_upload")}
      bind:checked={uploadSettings.report_upload_enabled}
    />
    <div class="zf-form-grid">
      <FormField
        label={$t("Nextcloud share link")}
        forId="report-upload-url"
        info={$t("info_share_link_timesheets")}
      >
        <input
          id="report-upload-url"
          class="zf-input"
          type="url"
          bind:value={uploadSettings.report_upload_url}
          placeholder="https://nextcloud.example.com/s/xyz456"
          disabled={!uploadSettings.report_upload_enabled}
        />
      </FormField>
      <StoredPasswordField
        id="report-upload-password"
        label={$t("Password")}
        optional
        stored={!!uploadSettings.report_upload_password_set}
        bind:value={uploadPassword}
        bind:clear={clearPassword}
        disabled={!uploadSettings.report_upload_enabled}
      />
      <FormField
        label={$t("Upload day (1-28)")}
        forId="report-upload-day"
        info={$t("info_timesheet_day")}
      >
        <input
          id="report-upload-day"
          class="zf-input zf-input-short"
          type="number"
          min="1"
          max="28"
          bind:value={uploadSettings.report_upload_day_of_month}
          placeholder="5"
          disabled={!uploadSettings.report_upload_enabled}
        />
      </FormField>
    </div>
  </FormSection>

  <div class="zf-form-actions">
    <span class="zf-action-with-info">
      <button
        class="zf-btn zf-btn-accent-soft"
        on:click={runNow}
        disabled={uploading || saving || !canUploadNow}
      >
        {uploading ? $t("Uploading...") : $t("Upload now")}
      </button>
      <InfoTip text={$t("info_timesheet_now")} label={$t("Upload now")} />
    </span>
    <button
      class="zf-btn zf-btn-primary"
      on:click={save}
      disabled={saving || uploading || !loaded}
    >
      {saving ? $t("Saving...") : $t("Save")}
    </button>
  </div>
</div>
