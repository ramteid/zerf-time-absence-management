<script>
  import { api } from "../api.js";
  import { currentUser, settings as appSettings, toast } from "../stores.js";
  import {
    LANGUAGES,
    setLanguage,
    t,
    fmtDecimal,
    parseDecimal,
  } from "../i18n.js";
  import FormSection from "../lib/ui/FormSection.svelte";
  import FormField from "../lib/ui/FormField.svelte";

  // "General" page of the settings: who the organization is, where it is, and
  // how the app talks to people. It is also the page a new installation's
  // first admin has to fill in before anything else opens, which is why the
  // country and the default weekly hours live here and not on a later page.
  //
  // The rules about working time (breaks, deadline, sick notes) are stored in
  // the same settings object but edited on the "Rules" page. Saving here sends
  // only this page's own fields; the server leaves everything else as it is.
  let settingsForm = {};
  // Locale-formatted string so the decimal separator matches the current UI
  // language (comma for German, period for English).
  let defaultWeeklyHoursStr = "";

  // Sync the string from a plain settings object (after load or save).
  function syncFloatStrings(s) {
    defaultWeeklyHoursStr =
      s.default_weekly_hours != null
        ? fmtDecimal(Number(s.default_weekly_hours), 2)
        : "";
  }
  // False until the stored settings are on the page. Saving before that would
  // write the empty form over them.
  let loaded = false;
  let saving = false;
  let adminFirstName = "";
  let adminLastName = "";
  $: isFirstSetup = !!$currentUser?.must_configure_settings;
  $: needsName =
    isFirstSetup &&
    (!$currentUser?.first_name?.trim() || !$currentUser?.last_name?.trim());

  let countries = [];
  let countryRegions = [];
  let regionsCountry = null;
  let regionLoadId = 0;
  let regionLoading = false;
  let regionsLoadFailed = false;
  const languageOptions = Object.entries(LANGUAGES);
  const timezoneOptions =
    typeof Intl !== "undefined" && typeof Intl.supportedValuesOf === "function"
      ? Intl.supportedValuesOf("timeZone")
      : [
          "Europe/Berlin",
          "UTC",
          "Europe/London",
          "America/New_York",
          "America/Los_Angeles",
          "Asia/Tokyo",
        ];

  // The stored country and timezone are always on offer, also when the lists do
  // not hold them: the countries come from an outside service that may be down,
  // and browsers leave out some timezones, such as "UTC". Without its option a
  // field looks empty although a value is stored.
  let storedCountry = "";
  let storedTimezone = "";
  $: countryOptions =
    !storedCountry ||
    countries.some((option) => option.countryCode === storedCountry)
      ? countries
      : [{ countryCode: storedCountry, name: storedCountry }, ...countries];
  $: timezoneChoices =
    !storedTimezone || timezoneOptions.includes(storedTimezone)
      ? timezoneOptions
      : [storedTimezone, ...timezoneOptions];

  function sortCountriesByName(items) {
    return [...items].sort((a, b) => a.name.localeCompare(b.name));
  }

  async function loadRegionsFor(country) {
    if (!country) return [];
    return await api(`/holidays/regions/${country}`);
  }

  async function syncRegionsFor(country) {
    const normalizedCountry = country || "";
    const loadId = ++regionLoadId;
    if (!normalizedCountry) {
      countryRegions = [];
      regionLoading = false;
      regionsLoadFailed = false;
      return;
    }
    regionLoading = true;
    regionsLoadFailed = false;
    try {
      const regions = await loadRegionsFor(normalizedCountry);
      if (
        loadId !== regionLoadId ||
        normalizedCountry !== (settingsForm.country || "")
      ) {
        return;
      }
      countryRegions = regions;
      const currentRegion = settingsForm.region || "";
      if (currentRegion && !regions.includes(currentRegion)) {
        settingsForm = { ...settingsForm, region: "" };
      }
    } catch {
      if (
        loadId !== regionLoadId ||
        normalizedCountry !== (settingsForm.country || "")
      ) {
        return;
      }
      countryRegions = [];
      regionsLoadFailed = true;
    } finally {
      if (
        loadId === regionLoadId &&
        normalizedCountry === (settingsForm.country || "")
      ) {
        regionLoading = false;
      }
    }
  }

  $: selectedCountry = settingsForm.country || "";
  $: if (selectedCountry !== regionsCountry) {
    // eslint-disable-next-line no-useless-assignment
    regionsCountry = selectedCountry;
    void syncRegionsFor(selectedCountry);
  }

  // Puts settings the server returned into the form and into the app.
  function showStored(storedSettings) {
    storedCountry = storedSettings.country || "";
    storedTimezone = storedSettings.timezone || "";
    settingsForm = storedSettings;
    // Apply the language before formatting the hours, so that their decimal
    // separator matches it from the first render.
    if (storedSettings.ui_language) setLanguage(storedSettings.ui_language);
    syncFloatStrings(storedSettings);
    // A copy: the form writes into its own object while the admin types, and
    // the rest of the app must only see what is stored.
    appSettings.set({ ...storedSettings });
  }

  async function load() {
    try {
      const loadedSettings = await api("/settings");
      if (!loadedSettings.timezone) {
        loadedSettings.timezone = "Europe/Berlin";
      }
      showStored(loadedSettings);
      loaded = true;
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
    }
  }

  // Loaded on its own: the list comes from an outside service, and a failure
  // there must not keep the rest of the page empty.
  async function loadCountries() {
    try {
      countries = sortCountriesByName(await api("/holidays/countries"));
    } catch {
      toast($t("Could not load the list of countries."), "error");
    }
  }
  load();
  loadCountries();

  // What is wrong with the form, as a translation key, or null when it can be
  // saved.
  function validationError() {
    if (needsName && (!adminFirstName.trim() || !adminLastName.trim())) {
      return "Please enter your first name and last name.";
    }
    if (!settingsForm.country) return "Please select a country.";
    if (!settingsForm.timezone) return "Please select a timezone.";
    if (regionLoading) return "Please wait for regions to load.";
    if (defaultWeeklyHoursStr == null || defaultWeeklyHoursStr === "") {
      return "Please enter default weekly hours.";
    }
    // Text that is no number would reach the server as "no value" and quietly
    // clear the stored hours.
    const defaultWeeklyHours = parseDecimal(defaultWeeklyHoursStr);
    if (!(defaultWeeklyHours >= 0 && defaultWeeklyHours <= 168)) {
      return "Default weekly hours must be between 0 and 168.";
    }
    return null;
  }

  // The first admin gives their name on this page. It is saved before the
  // settings: those end the first setup, and with it this field goes away, so
  // a name that failed afterwards could not have been entered again here.
  async function saveOwnName() {
    const name = {
      first_name: adminFirstName.trim(),
      last_name: adminLastName.trim(),
    };
    await api(`/users/${$currentUser.id}`, { method: "PUT", body: name });
    currentUser.update((userState) => ({ ...userState, ...name }));
  }

  async function save() {
    const problem = validationError();
    if (problem) {
      toast($t(problem), "error");
      return;
    }
    saving = true;
    try {
      if (needsName) await saveOwnName();
      // Only what this page shows. Every other setting is left out on purpose:
      // the server keeps what it has stored for a field it is not sent.
      const body = {
        organization_name: settingsForm.organization_name || "",
        country: settingsForm.country,
        region: settingsForm.region || "",
        ui_language: settingsForm.ui_language,
        time_format: settingsForm.time_format,
        timezone: settingsForm.timezone,
        // Parse the locale-formatted string back to a number before sending.
        default_weekly_hours: parseDecimal(defaultWeeklyHoursStr),
      };
      showStored(await api("/settings", { method: "PUT", body }));
      if (isFirstSetup) {
        currentUser.update((userState) => ({
          ...userState,
          must_configure_settings: false,
        }));
      }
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
    <h1>{$t("General")}</h1>
    <div class="top-bar-subtitle">
      {$t("Name, location and language of the organization.")}
    </div>
  </div>
</div>

<div class="content-area page-medium">
  {#if isFirstSetup}
    <div class="zf-card zf-card-warning">
      <strong class="text-warning">{$t("Initial setup required.")}</strong>
      <p class="fs-14 text-tertiary mt-4">
        {$t(
          needsName
            ? "Please enter your name and configure the country and default weekly hours before using the application."
            : "Please configure the country and default weekly hours before using the application.",
        )}
      </p>
    </div>
  {/if}

  {#if needsName}
    <FormSection title={$t("Your Name")}>
      <div class="zf-form-grid">
        <FormField label={$t("First name")} forId="admin-first-name">
          <input
            id="admin-first-name"
            class="zf-input"
            type="text"
            maxlength="200"
            bind:value={adminFirstName}
            required
          />
        </FormField>
        <FormField label={$t("Last name")} forId="admin-last-name">
          <input
            id="admin-last-name"
            class="zf-input"
            type="text"
            maxlength="200"
            bind:value={adminLastName}
            required
          />
        </FormField>
      </div>
    </FormSection>
  {/if}

  <FormSection title={$t("Organization")}>
    <div class="zf-form-grid">
      <FormField
        label={$t("Organization name")}
        forId="settings-org-name"
        info={$t("info_organization_name")}
        wide
      >
        <input
          id="settings-org-name"
          class="zf-input"
          type="text"
          maxlength="200"
          bind:value={settingsForm.organization_name}
          placeholder={$t("e.g. My Company")}
        />
      </FormField>
    </div>
  </FormSection>

  <FormSection title={$t("Location")} info={$t("info_location")}>
    <div class="zf-form-grid">
      <FormField label={$t("Country")} forId="settings-country">
        <select
          id="settings-country"
          class="zf-select"
          bind:value={settingsForm.country}
          on:change={() => {
            settingsForm = { ...settingsForm, region: "" };
          }}
        >
          <option value="">{$t("- Please select -")}</option>
          {#each countryOptions as countryOption (countryOption.countryCode)}
            <option value={countryOption.countryCode}>
              {countryOption.name}
            </option>
          {/each}
        </select>
      </FormField>
      <FormField label={$t("Region")} forId="settings-region">
        <select
          id="settings-region"
          class="zf-select"
          bind:value={settingsForm.region}
          disabled={!settingsForm.country ||
            regionLoading ||
            regionsLoadFailed ||
            countryRegions.length === 0}
        >
          {#if !settingsForm.country}
            <option value="">{$t("- Please select -")}</option>
          {:else if regionLoading}
            <option value="">{$t("Loading...")}</option>
          {:else if regionsLoadFailed}
            <option value="">{$t("Could not load regions.")}</option>
          {:else if countryRegions.length === 0}
            <option value="">{$t("No regions available.")}</option>
          {:else}
            <option value="">{$t("- Please select -")}</option>
          {/if}
          {#each countryRegions as regionOption (regionOption)}
            <option value={regionOption}>{regionOption}</option>
          {/each}
        </select>
      </FormField>
    </div>
  </FormSection>

  <FormSection title={$t("Language and time")}>
    <div class="zf-form-grid">
      <FormField
        label={$t("Language")}
        forId="settings-language"
        info={$t("info_language")}
      >
        <select
          id="settings-language"
          class="zf-select"
          bind:value={settingsForm.ui_language}
        >
          {#each languageOptions as [code, language] (code)}
            <option value={code}>{language.label}</option>
          {/each}
        </select>
      </FormField>
      <FormField label={$t("Time format")} forId="settings-time-format">
        <select
          id="settings-time-format"
          class="zf-select"
          bind:value={settingsForm.time_format}
        >
          <option value="24h">24h (14:30)</option>
          <option value="12h">12h (2:30 PM)</option>
        </select>
      </FormField>
      <FormField
        label={$t("Timezone")}
        forId="settings-timezone"
        info={$t("info_timezone")}
      >
        <select
          id="settings-timezone"
          class="zf-select"
          bind:value={settingsForm.timezone}
        >
          {#each timezoneChoices as tz (tz)}
            <option value={tz}>{tz}</option>
          {/each}
        </select>
      </FormField>
    </div>
  </FormSection>

  <FormSection title={$t("New users")}>
    <div class="zf-form-grid">
      <FormField
        label={$t("Default weekly hours")}
        forId="settings-default-hours"
        info={$t("info_default_weekly_hours")}
      >
        <input
          id="settings-default-hours"
          class="zf-input zf-input-short"
          type="text"
          inputmode="decimal"
          bind:value={defaultWeeklyHoursStr}
        />
      </FormField>
    </div>
  </FormSection>

  <div class="zf-form-actions">
    <button
      class="zf-btn zf-btn-primary"
      on:click={save}
      disabled={saving || regionLoading || !loaded}
    >
      {saving ? $t("Saving...") : $t("Save")}
    </button>
  </div>
</div>
