<script>
  import { api } from "../api.js";
  import { t } from "../i18n.js";
  import Icon from "../Icons.svelte";
  import CategoryDialog from "../dialogs/CategoryDialog.svelte";
  import AbsenceCategoryDialog from "../dialogs/AbsenceCategoryDialog.svelte";
  import FormSection from "../lib/ui/FormSection.svelte";

  let showDialog = null;
  let showAbsenceDialog = null;
  let adminCategories = [];
  let adminAbsenceCategories = [];

  async function load() {
    adminCategories = await api("/categories/all");
  }
  async function loadAbsence() {
    adminAbsenceCategories = await api("/absence-categories/all");
  }
  load();
  loadAbsence();

  // A brand-new category defaulting to sort_order 0 would jump ahead of
  // every seeded category (Vacation is 1, Core Duties is 1, etc.) and
  // silently become the pre-selected option everywhere the category
  // appears in a dropdown. Default new categories to the end of the
  // existing order instead; the admin can still override it in the dialog.
  const nextSortOrder = (categories) =>
    categories.reduce((max, cat) => Math.max(max, cat.sort_order ?? 0), 0) + 1;
</script>

<div class="top-bar page-medium">
  <div class="top-bar-title">
    <h1>{$t("Categories")}</h1>
    <div class="top-bar-subtitle">
      {$t("What working time and absences can be booked as.")}
    </div>
  </div>
</div>

<div class="content-area page-medium">
  <!--
    Both lists show only the color, the name, an "Inactive" badge and the edit
    button. An absence category carries up to four behavior flags; as chips
    they would push the row past a phone's width, so they stay in the edit
    dialog. Long names are cut with an ellipsis for the same reason.
  -->
  <FormSection
    title={$t("Time Categories")}
    info={$t("info_time_categories")}
    flush
  >
    <svelte:fragment slot="actions">
      <button
        class="zf-btn zf-btn-sm"
        on:click={() =>
          (showDialog = { sort_order: nextSortOrder(adminCategories) })}
      >
        <Icon name="Plus" size={13} />{$t("Add")}
      </button>
    </svelte:fragment>
    {#each adminCategories as cat (cat.id)}
      <div class="zf-list-row cat-row" class:inactive={!cat.active}>
        <span class="cat-dot" style:background={cat.color}></span>
        <span class="cat-name">{$t(cat.name)}</span>
        {#if !cat.active}
          <span class="zf-chip">{$t("Inactive")}</span>
        {/if}
        <button
          class="zf-btn zf-btn-ghost zf-btn-sm"
          aria-label={$t("Edit")}
          on:click={() => (showDialog = cat)}
        >
          <Icon name="Edit" size={13} />
        </button>
      </div>
    {/each}
  </FormSection>

  <FormSection
    title={$t("Absence Categories")}
    info={$t("info_absence_categories")}
    flush
  >
    <svelte:fragment slot="actions">
      <button
        class="zf-btn zf-btn-sm"
        on:click={() =>
          (showAbsenceDialog = {
            sort_order: nextSortOrder(adminAbsenceCategories),
          })}
      >
        <Icon name="Plus" size={13} />{$t("Add")}
      </button>
    </svelte:fragment>
    {#each adminAbsenceCategories as cat (cat.id)}
      <div class="zf-list-row cat-row" class:inactive={!cat.active}>
        <span class="cat-dot" style:background={cat.color}></span>
        <span class="cat-name">{$t(cat.name)}</span>
        {#if !cat.active}
          <span class="zf-chip">{$t("Inactive")}</span>
        {/if}
        <button
          class="zf-btn zf-btn-ghost zf-btn-sm"
          aria-label={$t("Edit")}
          on:click={() => (showAbsenceDialog = cat)}
        >
          <Icon name="Edit" size={13} />
        </button>
      </div>
    {/each}
  </FormSection>
</div>

{#if showDialog}
  <CategoryDialog
    template={showDialog}
    onClose={(changed) => {
      showDialog = null;
      if (changed) load();
    }}
  />
{/if}

{#if showAbsenceDialog}
  <AbsenceCategoryDialog
    template={showAbsenceDialog}
    onClose={(changed) => {
      showAbsenceDialog = null;
      if (changed) loadAbsence();
    }}
  />
{/if}

<style>
  .cat-row {
    gap: 10px;
  }

  /* Deactivated categories stay listed but visually recede. */
  .cat-row.inactive {
    opacity: 0.55;
  }

  /* Slightly larger dot than the global 6px .cat-dot used in tables. */
  .cat-row .cat-dot {
    width: 10px;
    height: 10px;
  }

  .cat-name {
    font-size: 0.875rem;
    font-weight: 500;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
