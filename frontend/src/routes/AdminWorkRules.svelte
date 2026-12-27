<script>
  // "Rules" page of the settings: the rules about working time that apply to
  // everybody — breaks, the monthly deadline for handing in times, and when a
  // sick note needs a medical certificate.
  //
  // These values are stored in the same settings object as the "General" page's
  // and saved through the same endpoint. Saving here sends only this page's own
  // fields; the server leaves everything else as it is.
  import { api } from "../api.js";
  import { settings as appSettings, toast } from "../stores.js";
  import { t, fmtDecimal, parseDecimal } from "../i18n.js";
  import { isWholeNumberBetween } from "../lib/domain/numbers.js";
  import FormSection from "../lib/ui/FormSection.svelte";
  import FormField from "../lib/ui/FormField.svelte";
  import CheckField from "../lib/ui/CheckField.svelte";

  let settingsForm = {};
  let loaded = false;
  let saving = false;
  // Locale-formatted strings for the two hour limits, so the decimal separator
  // matches the current UI language (comma for German, period for English).
  let breakThresholdStr = "";
  let breakThresholdStr2 = "";

  // Sync the strings from a plain settings object (after load or save).
  function syncFloatStrings(s) {
    breakThresholdStr =
      s.auto_break_threshold_hours != null
        ? fmtDecimal(Number(s.auto_break_threshold_hours), 2)
        : "";
    breakThresholdStr2 =
      s.auto_break_threshold_hours_2 != null
        ? fmtDecimal(Number(s.auto_break_threshold_hours_2), 2)
        : "";
  }

  async function load() {
    try {
      settingsForm = await api("/settings");
      syncFloatStrings(settingsForm);
      loaded = true;
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
    }
  }
  load();

  // Switching the break deduction off empties everything that depends on it,
  // so switching it back on starts from a clean form instead of bringing back
  // values the admin can no longer see.
  function onAutoBreakChange() {
    if (settingsForm.auto_break_enabled) return;
    settingsForm = {
      ...settingsForm,
      auto_break_threshold_hours: null,
      auto_break_deduction_minutes: null,
      auto_break_threshold_hours_2: null,
      auto_break_deduction_minutes_2: null,
      auto_break_forbid_long_stretch: false,
    };
    breakThresholdStr = "";
    breakThresholdStr2 = "";
  }

  function isEmpty(value) {
    return value == null || value === "";
  }

  // The message for a number field whose value cannot be used, or "" when it
  // is a whole number in range.
  function wholeNumberProblem(value, field, min, max) {
    if (isWholeNumberBetween(value, min, max)) return "";
    return $t("{field}: enter a whole number from {min} to {max}.", {
      field: $t(field),
      min,
      max,
    });
  }

  // What is wrong with the break rules, or "" when they can be saved.
  function breakRulesProblem() {
    if (!settingsForm.auto_break_enabled) return "";
    if (isEmpty(breakThresholdStr)) {
      return $t("Please enter the break threshold.");
    }
    if (isEmpty(settingsForm.auto_break_deduction_minutes)) {
      return $t("Please enter the break deduction minutes.");
    }
    const deductionProblem = wholeNumberProblem(
      settingsForm.auto_break_deduction_minutes,
      "Break length (minutes)",
      1,
      480,
    );
    if (deductionProblem) return deductionProblem;

    const hasSecondThreshold = !isEmpty(breakThresholdStr2);
    const hasSecondDeduction = !isEmpty(
      settingsForm.auto_break_deduction_minutes_2,
    );
    if (hasSecondThreshold !== hasSecondDeduction) {
      return $t(
        "Please enter both second threshold and second deduction, or leave both empty.",
      );
    }
    if (hasSecondDeduction) {
      const secondDeductionProblem = wholeNumberProblem(
        settingsForm.auto_break_deduction_minutes_2,
        "Longer break (minutes)",
        1,
        480,
      );
      if (secondDeductionProblem) return secondDeductionProblem;
    }
    if (
      settingsForm.auto_break_forbid_long_stretch &&
      !isWholeNumberBetween(settingsForm.auto_break_min_rest_minutes, 1, 480)
    ) {
      return $t(
        "Please enter the minimum break length as a whole number of minutes between 1 and 480.",
      );
    }
    return "";
  }

  // What is wrong with the form, or "" when it can be saved. Mirrors the
  // server's own checks so the admin gets a direct message instead of a round
  // trip.
  function formProblem() {
    const deadlineProblem = isEmpty(settingsForm.submission_deadline_day)
      ? ""
      : wholeNumberProblem(
          settingsForm.submission_deadline_day,
          "Deadline (day of the month)",
          1,
          28,
        );
    return (
      breakRulesProblem() ||
      deadlineProblem ||
      // An emptied field used to be skipped by the server, which kept the old
      // number while the page reported the save as successful.
      wholeNumberProblem(
        settingsForm.medical_certificate_threshold_days,
        "Sick days in a row before a certificate is needed",
        1,
        30,
      )
    );
  }

  async function save() {
    const problem = formProblem();
    if (problem) {
      toast(problem, "error");
      return;
    }
    saving = true;
    try {
      const breaksOn = !!settingsForm.auto_break_enabled;
      const body = {
        // An emptied field is sent as null, which clears the stored deadline.
        // Leaving it out would keep the old one.
        submission_deadline_day: isEmpty(settingsForm.submission_deadline_day)
          ? null
          : settingsForm.submission_deadline_day,
        medical_certificate_threshold_days:
          settingsForm.medical_certificate_threshold_days,
        auto_break_enabled: breaksOn,
        // All break values are cleared when the deduction is switched off.
        auto_break_threshold_hours: breaksOn
          ? parseDecimal(breakThresholdStr)
          : null,
        auto_break_deduction_minutes: breaksOn
          ? settingsForm.auto_break_deduction_minutes
          : null,
        auto_break_threshold_hours_2: breaksOn
          ? parseDecimal(breakThresholdStr2) || null
          : null,
        auto_break_deduction_minutes_2: breaksOn
          ? settingsForm.auto_break_deduction_minutes_2 || null
          : null,
        auto_break_forbid_long_stretch:
          breaksOn && !!settingsForm.auto_break_forbid_long_stretch,
        // Sent only while its input is shown; left out, the stored value stays.
        auto_break_min_rest_minutes:
          breaksOn && settingsForm.auto_break_forbid_long_stretch
            ? settingsForm.auto_break_min_rest_minutes
            : undefined,
      };
      const saved = await api("/settings", { method: "PUT", body });
      settingsForm = saved;
      syncFloatStrings(saved);
      // The time page reads the break rules from this store. It gets a copy:
      // the form writes into its own object while the admin types, and the rest
      // of the app must only see what is stored.
      appSettings.set({ ...saved });
      toast($t("Settings saved."), "ok");
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
    } finally {
      saving = false;
    }
  }
</script>

<div class="top-bar page-medium">
  <div class="top-bar-title">
    <h1>{$t("Working time rules")}</h1>
    <div class="top-bar-subtitle">
      {$t("Breaks, deadline and sick notes. These apply to everybody.")}
    </div>
  </div>
</div>

<div class="content-area page-medium">
  <FormSection title={$t("Breaks")}>
    <CheckField
      label={$t("Deduct breaks automatically")}
      info={$t("info_auto_break")}
      bind:checked={settingsForm.auto_break_enabled}
      on:change={onAutoBreakChange}
    />
    {#if settingsForm.auto_break_enabled}
      <div class="zf-form-sub">
        <div class="zf-form-grid zf-form-grid-pair">
          <FormField
            label={$t("Break after more than (hours)")}
            forId="settings-break-threshold"
            info={$t("info_break_threshold")}
          >
            <input
              id="settings-break-threshold"
              class="zf-input zf-input-short"
              type="text"
              inputmode="decimal"
              bind:value={breakThresholdStr}
              placeholder={$t("e.g. 6")}
            />
          </FormField>
          <FormField
            label={$t("Break length (minutes)")}
            forId="settings-break-deduction"
            info={$t("info_break_deduction")}
          >
            <input
              id="settings-break-deduction"
              class="zf-input zf-input-short"
              type="number"
              step="1"
              min="1"
              max="480"
              bind:value={settingsForm.auto_break_deduction_minutes}
              placeholder={$t("e.g. 30")}
            />
          </FormField>
        </div>
        <div class="zf-form-grid zf-form-grid-pair">
          <FormField
            label={$t("Longer break after more than (hours)")}
            forId="settings-break-threshold-2"
            hint={$t("optional")}
            info={$t("info_break_threshold_2")}
          >
            <input
              id="settings-break-threshold-2"
              class="zf-input zf-input-short"
              type="text"
              inputmode="decimal"
              bind:value={breakThresholdStr2}
              placeholder={$t("e.g. 9")}
            />
          </FormField>
          <FormField
            label={$t("Longer break (minutes)")}
            forId="settings-break-deduction-2"
            hint={$t("optional")}
            info={$t("info_break_deduction_2")}
          >
            <input
              id="settings-break-deduction-2"
              class="zf-input zf-input-short"
              type="number"
              step="1"
              min="1"
              max="480"
              bind:value={settingsForm.auto_break_deduction_minutes_2}
              placeholder={$t("e.g. 45")}
            />
          </FormField>
        </div>
        <CheckField
          label={$t("Refuse too much work in a row")}
          info={$t("info_long_stretch")}
          bind:checked={settingsForm.auto_break_forbid_long_stretch}
        />
        {#if settingsForm.auto_break_forbid_long_stretch}
          <div class="zf-form-sub">
            <FormField
              label={$t("Shortest pause that counts as a break (minutes)")}
              forId="settings-break-min-rest"
              info={$t("info_min_rest")}
            >
              <input
                id="settings-break-min-rest"
                class="zf-input zf-input-short"
                type="number"
                step="1"
                min="1"
                max="480"
                bind:value={settingsForm.auto_break_min_rest_minutes}
                placeholder={$t("e.g. 15")}
              />
            </FormField>
          </div>
        {/if}
      </div>
    {/if}
  </FormSection>

  <FormSection title={$t("Handing in times")}>
    <div class="zf-form-grid">
      <FormField
        label={$t("Deadline (day of the month)")}
        forId="settings-submission-deadline"
        hint={$t("optional")}
        info={$t("info_submission_deadline")}
        wide
      >
        <input
          id="settings-submission-deadline"
          class="zf-input zf-input-short"
          type="number"
          min="1"
          max="28"
          bind:value={settingsForm.submission_deadline_day}
          placeholder={$t("e.g. 5")}
        />
      </FormField>
    </div>
  </FormSection>

  <FormSection title={$t("Sick notes")}>
    <div class="zf-form-grid">
      <FormField
        label={$t("Sick days in a row before a certificate is needed")}
        forId="settings-medical-certificate-threshold"
        info={$t("info_medical_certificate")}
        wide
      >
        <input
          id="settings-medical-certificate-threshold"
          class="zf-input zf-input-short"
          type="number"
          min="1"
          max="30"
          bind:value={settingsForm.medical_certificate_threshold_days}
          placeholder={$t("e.g. 4")}
        />
      </FormField>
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
