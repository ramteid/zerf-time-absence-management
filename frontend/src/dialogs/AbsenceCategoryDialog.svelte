<script>
  import { onMount } from "svelte";
  import { api } from "../api.js";
  import { t } from "../i18n.js";
  import Dialog from "../Dialog.svelte";
  import InfoTip from "../lib/ui/InfoTip.svelte";
  import {
    sameUserIds,
    sortUsersByRoleThenName,
    userIdsGivenNewCategories,
  } from "../lib/domain/users.js";

  export let template;
  export let onClose;
  let dialog;
  $: isNew = !template.id;
  // The seeded categories are stored under English names and shown translated.
  // The stored name is sent back unless the field was edited, so saving never
  // turns "Vacation" into its translation.
  const canonicalName = template.name || "";
  let name = template.id ? $t(canonicalName) : canonicalName;
  // The name as this dialog showed it first. While the field still reads that,
  // the stored name is kept.
  const shownName = name;
  let color = template.color || "#5b8def";
  let sort_order = template.sort_order ?? 0;
  let active = template.active ?? true;
  // cost_type collapses the former counts_as_vacation/keeps_work_target
  // booleans into a single 3-state enum ("none" | "vacation" | "flextime").
  // The two booleans were always mutually exclusive; the enum makes that
  // impossible to violate in either direction.
  let cost_type = template.cost_type ?? "none";
  let leave_account_default_days = template.leave_account_default_days ?? 0;
  let leave_account_carryover_expiry =
    template.leave_account_carryover_expiry ?? "";
  let auto_approve_past = template.auto_approve_past ?? false;
  // Only meaningful when cost_type is "none" — see help_unpaid. The backend
  // rejects unpaid=true paired with any other cost_type, so keep the two in
  // sync client-side too: the checkbox is hidden outside cost_type "none",
  // and its value resets alongside it.
  let unpaid = template.unpaid ?? false;
  $: if (cost_type !== "none") unpaid = false;
  // Independent of cost_type/auto_approve_past: marks this category as
  // "sick-like" for the AU (medical certificate) threshold calculation in
  // services::medical_certificate, so an org can opt a category in/out of
  // that calculation regardless of its other behavior flags.
  let medical_certificate_relevant =
    template.medical_certificate_relevant ?? false;
  $: hasLeaveAccount = cost_type === "vacation";
  // cost_type is immutable once a category exists at all: "none" and
  // "flextime" stay freely interchangeable for an existing category (no
  // data implications), but entering or leaving "vacation" is a one-way
  // door — the backend won't let a leave-account category be un-set once
  // balances may depend on it, nor let one be created retroactively.
  $: existingLeaveAccount = !isNew && template.cost_type === "vacation";
  $: if (hasLeaveAccount) auto_approve_past = false;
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
  // POSTing again — the category's slug is unique, so a second POST would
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
          : api("/absence-categories/" + template.id + "/users"),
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

  function validCarryoverExpiry(value) {
    if (!/^\d{2}-\d{2}$/.test(value)) return false;
    const [month, day] = value.split("-").map(Number);
    const daysInMonth = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    return (
      month >= 1 && month <= 12 && day >= 1 && day <= daysInMonth[month - 1]
    );
  }

  function validateLeaveAccountFields() {
    if (!hasLeaveAccount) return true;
    const defaultDays = Number(leave_account_default_days);
    if (
      leave_account_default_days === "" ||
      !Number.isInteger(defaultDays) ||
      defaultDays < 0 ||
      defaultDays > 366
    ) {
      error = $t("Leave account default days must be between 0 and 366.");
      return false;
    }
    if (!validCarryoverExpiry(leave_account_carryover_expiry.trim())) {
      error = $t("Please enter a valid carryover expiry date (MM-DD).");
      return false;
    }
    return true;
  }

  async function save() {
    if (saving) return;
    error = "";
    if (!validateLeaveAccountFields()) return;
    saving = true;
    try {
      const body = {
        name: !isNew && name === shownName ? canonicalName : name,
        color,
        sort_order: Number(sort_order),
        cost_type,
        auto_approve_past,
        unpaid,
        medical_certificate_relevant,
      };
      if (hasLeaveAccount) {
        body.leave_account_default_days = Number(leave_account_default_days);
        body.leave_account_carryover_expiry =
          leave_account_carryover_expiry.trim();
      }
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
        const created = await api("/absence-categories", {
          method: "POST",
          body,
        });
        categoryId = created.id;
        createdId = categoryId;
      } else {
        await api("/absence-categories/" + categoryId, {
          method: "PUT",
          body,
        });
      }
      partlySaved = true;
      // Only a changed list is sent. An untouched one could overwrite what
      // somebody else saved in the meantime, and one that never arrived would
      // take the category away from everybody.
      if (accessLoaded && !sameUserIds(enabledUserIds, storedUserIds)) {
        // Unknown until the server confirms, so a retry sends the list again
        // even when the boxes were put back in between.
        storedUserIds = null;
        await api("/absence-categories/" + categoryId + "/users", {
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
  title={$t(isNew ? "Add Absence Category" : "Edit Absence Category")}
  onClose={() => onClose(partlySaved)}
>
  <div>
    <label class="zf-label" for="abscat-name">{$t("Name")}</label>
    <input id="abscat-name" class="zf-input" bind:value={name} required />
  </div>
  <div class="field-row">
    <div>
      <label class="zf-label" for="abscat-color">{$t("Color")}</label>
      <input
        id="abscat-color"
        class="zf-input zf-color-input"
        type="color"
        bind:value={color}
      />
    </div>
    <div>
      <label class="zf-label" for="abscat-order">{$t("Order")}</label>
      <input
        id="abscat-order"
        class="zf-input"
        type="number"
        bind:value={sort_order}
      />
    </div>
  </div>
  <div class="mt-10 choice-list">
    <!--
      Each behavior option pairs its control (radio for cost_type, checkbox
      for auto_approve_past) with a small info button that shows the
      explanation in a popup, like every settings page does.
    -->
    <div>
      <div class="zf-check-row">
        <label class="zf-check-label">
          <input
            type="radio"
            name="cost_type"
            value="none"
            bind:group={cost_type}
            disabled={existingLeaveAccount}
          />
          <span>{$t("label_cost_type_none")}</span>
        </label>
        <InfoTip
          text={$t("help_cost_type_none")}
          label={$t("label_cost_type_none")}
        />
      </div>
      {#if cost_type === "none"}
        <div class="zf-check-row abscat-suboption">
          <label class="zf-check-label">
            <input type="checkbox" bind:checked={unpaid} />
            <span>{$t("label_unpaid")}</span>
          </label>
          <InfoTip text={$t("help_unpaid")} label={$t("label_unpaid")} />
        </div>
      {/if}
    </div>
    <div>
      <div class="zf-check-row">
        <label class="zf-check-label">
          <input
            id="abscat-cost-type-vacation"
            type="radio"
            name="cost_type"
            value="vacation"
            bind:group={cost_type}
            disabled={!isNew}
          />
          <span>{$t("label_cost_type_vacation")}</span>
        </label>
        <InfoTip
          text={$t("help_cost_type_vacation")}
          label={$t("label_cost_type_vacation")}
        />
      </div>
      {#if hasLeaveAccount}
        <div class="abscat-leave-account-fields">
          <div>
            <div class="zf-field-label">
              <label class="zf-label" for="abscat-leave-account-default-days">
                {$t("Leave account default days")}
              </label>
              <InfoTip
                text={$t(
                  "Changes to this default apply only to users created in the future. Existing individual values stay unchanged.",
                )}
                label={$t("Leave account default days")}
              />
            </div>
            <input
              id="abscat-leave-account-default-days"
              class="zf-input"
              type="number"
              min="0"
              max="366"
              required
              bind:value={leave_account_default_days}
            />
          </div>
          <div>
            <div class="zf-field-label">
              <label
                class="zf-label"
                for="abscat-leave-account-carryover-expiry"
              >
                {$t("Carryover expiry date (MM-DD)")}
              </label>
              <InfoTip
                text={$t(
                  "Changing this date recalculates carryover balances immediately, including for past years.",
                )}
                label={$t("Carryover expiry date (MM-DD)")}
              />
            </div>
            <input
              id="abscat-leave-account-carryover-expiry"
              class="zf-input"
              type="text"
              maxlength="5"
              placeholder="03-31"
              required
              bind:value={leave_account_carryover_expiry}
            />
          </div>
        </div>
      {/if}
    </div>
    <div>
      <div class="zf-check-row">
        <label class="zf-check-label">
          <input
            type="radio"
            name="cost_type"
            value="flextime"
            bind:group={cost_type}
            disabled={existingLeaveAccount}
          />
          <span>{$t("label_cost_type_flextime")}</span>
        </label>
        <InfoTip
          text={$t("help_cost_type_flextime")}
          label={$t("label_cost_type_flextime")}
        />
      </div>
    </div>
    <div>
      <div class="zf-check-row">
        <label class="zf-check-label">
          <input
            id="abscat-auto-approve-past"
            type="checkbox"
            bind:checked={auto_approve_past}
            disabled={hasLeaveAccount}
          />
          <span>{$t("Auto-approve past dates")}</span>
        </label>
        <InfoTip
          text={$t("help_auto_approve_past")}
          label={$t("Auto-approve past dates")}
        />
      </div>
    </div>
    <div>
      <div class="zf-check-row">
        <label class="zf-check-label">
          <input
            id="abscat-medical-certificate-relevant"
            type="checkbox"
            bind:checked={medical_certificate_relevant}
          />
          <span>{$t("label_medical_certificate_relevant")}</span>
        </label>
        <InfoTip
          text={$t("help_medical_certificate_relevant")}
          label={$t("label_medical_certificate_relevant")}
        />
      </div>
    </div>
    <!--
      "Active" is kept inside the same flex column as the cost_type radios
      and auto_approve_past so the vertical gap between every option is the
      shared `gap:6px` rather than the row-specific `margin-top` that used to
      add an extra ~2px above "Active".
    -->
    {#if !isNew}
      <div>
        <label class="zf-check-label">
          <input type="checkbox" bind:checked={active} />
          <span>{$t("Active")}</span>
        </label>
      </div>
    {/if}
  </div>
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

<style>
  .choice-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  /* "Unpaid" only applies to the "none" cost type, so it's indented to read
     as a sub-option nested under it rather than a sibling choice. */
  .abscat-suboption {
    margin-left: 26px;
  }

  .abscat-leave-account-fields {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
    margin: 8px 0 8px 26px;
  }

  @media (max-width: 560px) {
    .abscat-leave-account-fields {
      grid-template-columns: 1fr;
    }
  }
</style>
