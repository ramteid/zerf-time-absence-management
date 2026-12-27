<script>
  import { api } from "../api.js";
  import { settings, toast } from "../stores.js";
  import { t } from "../i18n.js";
  import { fmtDate, appTodayDate, parseDate } from "../format.js";
  import Icon from "../Icons.svelte";
  import { confirmDialog } from "../confirm.js";
  import DatePicker from "../DatePicker.svelte";
  import FormSection from "../lib/ui/FormSection.svelte";
  import FormField from "../lib/ui/FormField.svelte";
  import CheckField from "../lib/ui/CheckField.svelte";

  let holidays = [];
  // The year the rows above belong to. While another year is still loading, or
  // could not be loaded, neither its rows nor "no holidays" would be true.
  let loadedYear = null;
  let latestRequest = 0;
  $: shownHolidays = loadedYear === year ? holidays : [];
  let year = appTodayDate($settings?.timezone).getFullYear();
  let yearTouched = false;
  $: baseYear = appTodayDate($settings?.timezone).getFullYear();
  $: if (!yearTouched && year !== baseYear) {
    year = baseYear;
  }
  // Covers the arrows as well as the year changing by itself once the
  // organisation's time zone is known.
  $: load(year);
  let newDate = "";
  let newName = "";
  let recurring = false;
  let hasEnd = false;
  let recurrenceEndYear = null;

  // The end-year dropdown only offers years after the holiday's own year (a
  // recurring holiday whose end year equals its start year would never
  // actually recur, which the backend permits but is confusing to offer).
  $: selectedYear = newDate ? parseDate(newDate).getFullYear() : year;
  $: endYearOptions = Array.from(
    { length: 30 },
    (_, i) => selectedYear + 1 + i,
  );

  // Unchecking "repeats every year" clears the now-meaningless end option.
  $: if (!recurring && (hasEnd || recurrenceEndYear !== null)) {
    hasEnd = false;
    recurrenceEndYear = null;
  }
  // Pick a sensible default once "End" is checked, and re-clamp it if the
  // chosen date's year later moves past the previously picked end year.
  $: if (
    hasEnd &&
    (recurrenceEndYear === null || recurrenceEndYear < selectedYear + 1)
  ) {
    recurrenceEndYear = selectedYear + 10;
  }

  async function load(requestedYear) {
    // Only the newest request may fill the list. Clicking through the years
    // quickly can let an earlier year's answer arrive last.
    const request = ++latestRequest;
    try {
      const rows = await api(`/holidays?year=${requestedYear}`);
      if (request !== latestRequest) return;
      holidays = rows;
      loadedYear = requestedYear;
    } catch (e) {
      if (request !== latestRequest) return;
      loadedYear = null;
      toast($t(e?.message || "Error"), "error");
    }
  }

  // The app imports the public holidays of this and the coming year again and
  // again, so a deleted one would soon be back. Earlier years are never
  // imported again; there, deleting lasts.
  $: canDelete = (holiday) => !holiday.is_auto || loadedYear < baseYear;

  let adding = false;
  async function add() {
    if (adding) return;
    if (!newDate || !newName.trim()) {
      toast($t("Date and name required"), "error");
      return;
    }
    adding = true;
    try {
      await api("/holidays", {
        method: "POST",
        body: {
          holiday_date: newDate,
          name: newName,
          recurring,
          recurrence_end_year: recurring && hasEnd ? recurrenceEndYear : null,
        },
      });
      newDate = "";
      newName = "";
      recurring = false;
      hasEnd = false;
      recurrenceEndYear = null;
      toast($t("Holiday added."), "ok");
      load(year);
    } catch (e) {
      // The input stays, so the admin can correct the date and try again.
      toast($t(e?.message || "Error"), "error");
    } finally {
      adding = false;
    }
  }

  async function del(holiday) {
    const message = holiday.recurring
      ? $t("Delete this holiday?") +
        " " +
        $t(
          "This holiday repeats every year. Deleting it removes it for every year, not only {year}.",
          { year },
        )
      : $t("Delete this holiday?");
    if (
      !(await confirmDialog($t("Delete?"), message, {
        danger: true,
        confirm: $t("Delete"),
      }))
    )
      return;
    try {
      await api("/holidays/" + holiday.id, { method: "DELETE" });
    } catch (e) {
      toast($t(e?.message || "Error"), "error");
    }
    load(year);
  }
</script>

<div class="top-bar page-medium">
  <div class="top-bar-title">
    <h1>{$t("Holidays")}</h1>
    <div class="top-bar-subtitle">
      {$t("Days on which nobody has to work.")}
    </div>
  </div>
  <div class="top-bar-actions">
    <div class="zf-nav-slider">
      <button
        class="zf-btn zf-btn-ghost"
        aria-label={$t("Previous year")}
        on:click={() => {
          yearTouched = true;
          year--;
        }}
      >
        <Icon name="ChevLeft" size={16} />
      </button>
      <span class="nav-label tab-num year-label">{year}</span>
      <button
        class="zf-btn zf-btn-ghost"
        aria-label={$t("Next year")}
        on:click={() => {
          yearTouched = true;
          year++;
        }}
      >
        <Icon name="ChevRight" size={16} />
      </button>
    </div>
  </div>
</div>

<div class="content-area page-medium">
  <FormSection title={$t("Add a holiday")} info={$t("info_holiday_add")}>
    <div class="zf-form-grid">
      <FormField label={$t("Date")} forId="holiday-date">
        <DatePicker id="holiday-date" bind:value={newDate} />
      </FormField>
      <FormField label={$t("Name")} forId="holiday-name">
        <input
          id="holiday-name"
          class="zf-input"
          bind:value={newName}
          placeholder={$t("Holiday name")}
        />
      </FormField>
    </div>
    <CheckField label={$t("Repeats every year")} bind:checked={recurring} />
    {#if recurring}
      <div class="zf-form-sub">
        <div class="end-row">
          <CheckField label={$t("Ends in year")} bind:checked={hasEnd} />
          {#if hasEnd}
            <select
              class="zf-select end-year-select"
              aria-label={$t("Ends in year")}
              bind:value={recurrenceEndYear}
            >
              {#each endYearOptions as optionYear (optionYear)}
                <option value={optionYear}>{optionYear}</option>
              {/each}
            </select>
          {/if}
        </div>
      </div>
    {/if}
    <div class="zf-form-actions section-actions">
      <button class="zf-btn zf-btn-primary" disabled={adding} on:click={add}>
        <Icon name="Plus" size={13} />{$t("Add")}
      </button>
    </div>
  </FormSection>

  <FormSection
    title={$t("Holidays in {year}", { year })}
    info={$t("info_holiday_list")}
    flush
  >
    {#each shownHolidays as h (h.id)}
      <div class="zf-list-row">
        <span class="tab-num holiday-date">{fmtDate(h.holiday_date)}</span>
        <span class="holiday-name">{h.name}</span>
        {#if h.is_auto}
          <span class="holiday-source">API</span>
        {/if}
        {#if h.recurring}
          <span
            class="holiday-source"
            title={h.recurrence_end_year
              ? $t("Recurs until {year}.", { year: h.recurrence_end_year })
              : $t("Recurs every year.")}
          >
            {$t("Recurring")}
          </span>
        {/if}
        {#if canDelete(h)}
          <button
            class="zf-btn zf-btn-ghost zf-btn-sm zf-btn-danger"
            aria-label={$t("Delete")}
            title={$t("Delete")}
            on:click={() => del(h)}
          >
            <Icon name="Trash" size={13} />
          </button>
        {/if}
      </div>
    {/each}
    {#if loadedYear === year && holidays.length === 0}
      <div class="zf-empty fs-14">
        {$t("No holidays for {year}.", { year })}
      </div>
    {/if}
  </FormSection>
</div>

<style>
  /* Fixed width so the year does not shift the arrow buttons around. */
  .year-label {
    min-width: 60px;
  }

  /* "Ends in year" and its year on one line. */
  .end-row {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }

  .end-year-select {
    width: auto;
  }

  /* The button belongs to this section's fields, not to the page. */
  .section-actions {
    margin-bottom: 0;
  }

  .holiday-date {
    font-size: 0.875rem;
    min-width: 100px;
  }

  .holiday-name {
    font-size: 0.875rem;
    font-weight: 500;
    flex: 1;
    min-width: 0;
  }

  /* Small "API" pill marking holidays imported from the holiday service. */
  .holiday-source {
    font-size: 0.6875rem;
    padding: 1px 6px;
    border-radius: 8px;
    background: var(--bg-muted);
    color: var(--text-tertiary);
  }
</style>
