<script>
  import { onMount } from "svelte";
  import { api } from "../api.js";
  import { t } from "../i18n.js";
  import Dialog from "../Dialog.svelte";
  import {
    sameUserIds,
    sortUsersByRoleThenName,
    userIdsGivenNewCategories,
  } from "../lib/domain/users.js";

  export let template;
  export let onClose;
  let dialog;
  $: isNew = !template.id;
  let canonicalName = template.name || "";
  let name = template.id ? $t(canonicalName) : canonicalName;
  // The name as this dialog showed it first. While the field still reads that,
  // the stored name is kept.
  const shownName = name;
  let color = template.color || "#5b8def";
  let sort_order = template.sort_order || 0;
  let description = template.description || "";
  let counts_as_work = template.counts_as_work ?? true;
  let active = template.active ?? true;
  let error = "";
  let saving = false;

  let allUsers = [];
  let enabledUserIds = [];
  // Who may use the category according to the server. Null while that is not
  // known: before the lists arrived, when they could not be loaded, and once a
  // save was sent whose outcome is unclear.
  let storedUserIds = null;
  let accessLoaded = false;
  let accessLoadFailed = false;
  // Set once a new category's initial POST succeeds. If the follow-up
  // users-PUT then fails, retrying save() must reuse this id instead of
  // POSTing again — the category's name is unique, so a second POST would
  // fail with a confusing "already exists" error for a category that in
  // fact was already created by the first attempt.
  let createdId = null;
  // Whether the server took any part of a save. Cancelling after a save that
  // only partly worked must still refresh the list behind this dialog.
  let partlySaved = false;

  onMount(async () => {
    try {
      const [loadedUsers, loadedEnabled] = await Promise.all([
        api("/users"),
        isNew
          ? Promise.resolve(null)
          : api("/categories/" + template.id + "/users"),
      ]);
      allUsers = sortUsersByRoleThenName(loadedUsers);
      // The boxes of a new category start as the server will set them. Ticking
      // an admin who tracks no time as well would promise access that person
      // does not get. For an existing category only the people listed here
      // count: nobody else has a box that could be ticked or cleared.
      storedUserIds = isNew
        ? userIdsGivenNewCategories(allUsers)
        : allUsers
            .map((user) => user.id)
            .filter((userId) => loadedEnabled.includes(userId));
      enabledUserIds = [...storedUserIds];
      accessLoaded = true;
    } catch {
      // The rest of the category can still be edited; who may use it stays as
      // it is, because an empty list would take it away from everybody.
      accessLoadFailed = true;
    }
  });

  async function save() {
    if (saving) return;
    error = "";
    saving = true;
    try {
      const body = {
        name: !isNew && name === shownName ? canonicalName : name,
        color,
        sort_order: Number(sort_order),
        description: description || null,
        counts_as_work,
      };
      if (!isNew) {
        body.active = active;
      }
      // categoryId is falsy only for a category that has never been
      // POSTed yet. It stays set across a failed retry (via createdId) so
      // a second Save always PUTs the existing row instead of POSTing a
      // duplicate — and that PUT also (re-)persists any field edits made
      // since the first attempt, rather than silently dropping them.
      let categoryId = isNew ? createdId : template.id;
      if (!categoryId) {
        const created = await api("/categories", { method: "POST", body });
        categoryId = created.id;
        createdId = categoryId;
      } else {
        await api("/categories/" + categoryId, { method: "PUT", body });
      }
      partlySaved = true;
      // Only a changed list is sent. An untouched one could overwrite what
      // somebody else saved in the meantime, and one that never arrived would
      // take the category away from everybody.
      if (accessLoaded && !sameUserIds(enabledUserIds, storedUserIds)) {
        // Unknown until the server confirms, so a retry sends the list again
        // even when the boxes were put back in between.
        storedUserIds = null;
        await api("/categories/" + categoryId + "/users", {
          method: "PUT",
          body: { user_ids: enabledUserIds },
        });
      }
      dialog.close(true);
      onClose(true);
    } catch (e) {
      error = $t(e?.message || "Error");
    } finally {
      saving = false;
    }
  }
</script>

<Dialog
  bind:this={dialog}
  title={$t(isNew ? "Add Category" : "Edit Category")}
  onClose={() => onClose(partlySaved)}
>
  <div>
    <label class="zf-label" for="cat-name">{$t("Name")}</label>
    <input id="cat-name" class="zf-input" bind:value={name} required />
  </div>
  <div>
    <label class="zf-label" for="cat-description">{$t("Description")}</label>
    <input id="cat-description" class="zf-input" bind:value={description} />
  </div>
  <div class="field-row">
    <div>
      <label class="zf-label" for="cat-color">{$t("Color")}</label>
      <input
        id="cat-color"
        class="zf-input zf-color-input"
        type="color"
        bind:value={color}
      />
    </div>
    <div>
      <label class="zf-label" for="cat-order">{$t("Order")}</label>
      <input
        id="cat-order"
        class="zf-input"
        type="number"
        bind:value={sort_order}
      />
    </div>
  </div>
  <label class="zf-check-label mt-8">
    <input type="checkbox" bind:checked={counts_as_work} />
    <span>{$t("Counts as work")}</span>
  </label>
  {#if !isNew}
    <label class="zf-check-label mt-8">
      <input type="checkbox" bind:checked={active} />
      <span>{$t("Active")}</span>
    </label>
  {/if}
  {#if accessLoaded && allUsers.length > 0}
    <div class="mt-12">
      <div class="zf-label">{$t("Available to employees")}</div>
      <div class="zf-scroll-box">
        <table class="zf-table">
          <tbody>
            {#each allUsers as employee (employee.id)}
              <tr class="zf-divider-row">
                <td class="zf-td-compact">
                  {employee.first_name}
                  {employee.last_name}
                </td>
                <td class="zf-td-action">
                  <input
                    type="checkbox"
                    value={employee.id}
                    bind:group={enabledUserIds}
                  />
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </div>
  {/if}
  {#if accessLoadFailed}
    <div class="zf-form-note mt-12">
      {$t("Could not load the list of employees.")}
    </div>
  {/if}
  <div class="error-text">{error}</div>
  <svelte:fragment slot="footer">
    <button class="zf-btn" on:click={() => dialog.close()}>
      {$t("Cancel")}
    </button>
    <button class="zf-btn zf-btn-primary" disabled={saving} on:click={save}>
      {saving ? $t("Saving...") : $t("Save")}
    </button>
  </svelte:fragment>
</Dialog>
