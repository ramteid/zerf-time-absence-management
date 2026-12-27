<script>
  import { api } from "../api.js";
  import { toast } from "../stores.js";
  import { t } from "../i18n.js";
  import { passwordPayload as storedPasswordPayload } from "../lib/api/settingsApi.js";
  import { isWholeNumberBetween } from "../lib/domain/numbers.js";
  import FormSection from "../lib/ui/FormSection.svelte";
  import FormField from "../lib/ui/FormField.svelte";
  import CheckField from "../lib/ui/CheckField.svelte";
  import StoredPasswordField from "../lib/ui/StoredPasswordField.svelte";

  let smtpSettings = {};
  // False until the stored settings are on the page. Saving before that would
  // write the empty form over them.
  let loaded = false;
  let saving = false;
  let smtpPassword = "";
  let clearStoredPassword = false;
  let testing = false;
  let testResult = null;

  async function load() {
    try {
      smtpSettings = await api("/settings");
      loaded = true;
    } catch (e) {
      toast(e?.message || $t("Error"), "error");
      return;
    }
    if (smtpSettings.smtp_enabled) {
      testConnection(true);
    }
  }
  load();

  function passwordPayload() {
    return storedPasswordPayload(smtpPassword, clearStoredPassword);
  }

  // Says what is wrong with the port, or nothing when it can be used.
  function portProblem() {
    if (isWholeNumberBetween(smtpSettings.smtp_port, 1, 65535)) return "";
    return $t("{field}: enter a whole number from {min} to {max}.", {
      field: $t("SMTP Port"),
      min: 1,
      max: 65535,
    });
  }

  async function save() {
    const problem = portProblem();
    if (problem) {
      toast(problem, "error");
      return;
    }
    saving = true;
    try {
      const body = {
        smtp_enabled: !!smtpSettings.smtp_enabled,
        smtp_host: smtpSettings.smtp_host || "",
        smtp_port: smtpSettings.smtp_port,
        smtp_username: smtpSettings.smtp_username || "",
        smtp_password: passwordPayload(),
        smtp_from: smtpSettings.smtp_from || "",
        smtp_encryption: smtpSettings.smtp_encryption || "starttls",
        submission_reminders_enabled:
          smtpSettings.submission_reminders_enabled !== false,
        approval_reminders_enabled:
          smtpSettings.approval_reminders_enabled !== false,
      };
      // The payroll report can only be delivered by email, so switching email
      // off switches it off too. That happens server-side, and silently
      // stopping a report the tax office is waiting for is not something the
      // admin should have to discover later — so compare and say it.
      const payrollWasEnabled = !!smtpSettings.payroll_report_enabled;
      const saved = await api("/settings/smtp", { method: "PUT", body });
      // Use assignment (not Object.assign) so Svelte's reactivity detects the change.
      smtpSettings = saved;
      smtpPassword = "";
      clearStoredPassword = false;
      toast($t("SMTP settings saved."), "ok");
      if (payrollWasEnabled && !saved.payroll_report_enabled) {
        toast(
          $t("Automatic sending of the payroll report is now off."),
          "info",
        );
      }
      if (body.smtp_enabled) {
        testConnection(true);
      } else {
        testResult = null;
      }
    } catch (e) {
      testResult = { ok: false, message: e?.message || $t("Error") };
      toast(e?.message || $t("Error"), "error");
    } finally {
      saving = false;
    }
  }

  async function testConnection(silent = false) {
    const problem = portProblem();
    if (problem) {
      if (!silent) toast(problem, "error");
      return;
    }
    testing = true;
    testResult = null;
    try {
      const body = {
        smtp_enabled: true,
        smtp_host: smtpSettings.smtp_host || "",
        smtp_port: smtpSettings.smtp_port,
        smtp_username: smtpSettings.smtp_username || "",
        smtp_password: passwordPayload(),
        smtp_from: smtpSettings.smtp_from || "",
        smtp_encryption: smtpSettings.smtp_encryption || "starttls",
      };
      await api("/settings/smtp/test", { method: "POST", body });
      testResult = { ok: true };
      if (!silent) toast($t("SMTP connection successful."), "ok");
    } catch (e) {
      testResult = { ok: false, message: e?.message || $t("Error") };
      if (!silent) toast(e?.message || $t("Error"), "error");
    } finally {
      testing = false;
    }
  }
</script>

<div class="top-bar page-medium">
  <div class="top-bar-title">
    <h1>{$t("Email")}</h1>
    <div class="top-bar-subtitle">
      {$t("Whether the app sends emails, and through which mail server.")}
    </div>
  </div>
</div>

<div class="content-area page-medium">
  <FormSection title={$t("Sending")}>
    <CheckField
      label={$t("Send emails")}
      info={$t("info_email_enabled")}
      bind:checked={smtpSettings.smtp_enabled}
    />
    <div class="test-status">
      <span
        class="smtp-status-dot"
        style:background={testResult
          ? testResult.ok
            ? "var(--success)"
            : "var(--danger)"
          : "var(--text-tertiary)"}
      ></span>
      <span class="zf-form-note">
        {#if testResult}
          {testResult.ok ? $t("Connection OK") : testResult.message}
        {:else}
          {$t("Not tested")}
        {/if}
      </span>
    </div>
  </FormSection>

  <FormSection title={$t("Mail server")} info={$t("info_mail_server")}>
    <div class="zf-form-grid">
      <FormField label={$t("SMTP Host")} forId="smtp-host">
        <input
          id="smtp-host"
          class="zf-input"
          bind:value={smtpSettings.smtp_host}
          placeholder="smtp.example.com"
        />
      </FormField>
      <FormField label={$t("SMTP Port")} forId="smtp-port">
        <input
          id="smtp-port"
          class="zf-input zf-input-short"
          type="number"
          bind:value={smtpSettings.smtp_port}
          placeholder="587"
        />
      </FormField>
      <FormField label={$t("Username")} forId="smtp-username">
        <input
          id="smtp-username"
          class="zf-input"
          bind:value={smtpSettings.smtp_username}
          autocomplete="off"
        />
      </FormField>
      <StoredPasswordField
        id="smtp-password"
        label={$t("Password")}
        stored={!!smtpSettings.smtp_password_set}
        bind:value={smtpPassword}
        bind:clear={clearStoredPassword}
      />
      <FormField
        label={$t("From address")}
        forId="smtp-from"
        info={$t("info_from_address")}
      >
        <input
          id="smtp-from"
          class="zf-input"
          bind:value={smtpSettings.smtp_from}
          placeholder="Zerf <noreply@example.com>"
        />
      </FormField>
      <FormField label={$t("Encryption")} forId="smtp-encryption">
        <select
          id="smtp-encryption"
          class="zf-select"
          bind:value={smtpSettings.smtp_encryption}
        >
          <option value="starttls">STARTTLS</option>
          <option value="tls">TLS</option>
          <option value="none">{$t("None")}</option>
        </select>
      </FormField>
    </div>
  </FormSection>

  <!-- Not tied to "Send emails": reminders also appear in the app, so they
       can be switched on and off without a mail server. -->
  <FormSection title={$t("Reminders")}>
    <CheckField
      label={$t("Remind people of weeks not handed in")}
      info={$t("info_submission_reminders")}
      bind:checked={smtpSettings.submission_reminders_enabled}
    />
    <CheckField
      label={$t("Remind approvers of open requests")}
      info={$t("info_approval_reminders")}
      bind:checked={smtpSettings.approval_reminders_enabled}
    />
  </FormSection>

  <div class="zf-form-actions">
    <button
      class="zf-btn"
      on:click={() => testConnection()}
      disabled={testing || saving || !loaded}
    >
      {testing ? $t("Testing...") : $t("Test Connection")}
    </button>
    <button
      class="zf-btn zf-btn-primary"
      on:click={save}
      disabled={saving || testing || !loaded}
    >
      {saving ? $t("Saving...") : $t("Save")}
    </button>
  </div>
</div>

<style>
  /* Colored dot and, beside it, what the last connection test said. */
  .test-status {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .smtp-status-dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    flex-shrink: 0;
  }
</style>
