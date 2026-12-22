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
  import FormSection from "../lib/ui/FormSection.svelte";
  import FormField from "../lib/ui/FormField.svelte";
  import CheckField from "../lib/ui/CheckField.svelte";
  import StoredPasswordField from "../lib/ui/StoredPasswordField.svelte";
  import InfoTip from "../lib/ui/InfoTip.svelte";

  let uploadSettings = {};
  let saving = false;
  let uploading = false;

  // The password is write-only; a new value is tracked separately.
  let uploadPassword = "";
  let clearPassword = false;

  async function load() {
    uploadSettings = await api("/settings");
  }
  load();

  async function save() {
    if (
      uploadSettings.report_upload_enabled &&
      !(uploadSettings.report_upload_url || "").trim()
    ) {
      toast(
        $t("A Nextcloud share URL is required to enable report PDF upload."),
        "error",
      );
      return;
    }
    saving = true;
    try {
      const body = {
        report_upload_enabled: !!uploadSettings.report_upload_enabled,
        report_upload_url: uploadSettings.report_upload_url || "",
        report_upload_password: passwordPayload(uploadPassword, clearPassword),
        report_upload_day_of_month:
          parseInt(uploadSettings.report_upload_day_of_month) || 5,
      };
      uploadSettings = await api("/settings/uploads", { method: "PUT", body });
      uploadPassword = "";
      clearPassword = false;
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
        disabled={uploading || saving || !uploadSettings.report_upload_enabled}
      >
        {uploading ? $t("Uploading...") : $t("Upload now")}
      </button>
      <InfoTip text={$t("info_timesheet_now")} label={$t("Upload now")} />
    </span>
    <button
      class="zf-btn zf-btn-primary"
      on:click={save}
      disabled={saving || uploading}
    >
      {saving ? $t("Saving...") : $t("Save")}
    </button>
  </div>
</div>
