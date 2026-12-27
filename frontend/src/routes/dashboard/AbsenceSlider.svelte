<script>
  import { onDestroy } from "svelte";
  import { fly } from "svelte/transition";
  import { currentUser, settings } from "../../stores.js";
  import { t, absenceKindLabel } from "../../i18n.js";
  import {
    addDays,
    appTodayDate,
    fmtDateShort,
    isoDate,
    monday,
    parseDate,
  } from "../../format.js";
  import Icon from "../../Icons.svelte";
  import { getTeamAbsences } from "../../lib/api/dashboardApi.js";
  import { onTabReturn } from "../../lib/app/tabReturn.js";
  import {
    compareUsersByRoleThenName,
    findUserById,
  } from "../../lib/domain/users.js";

  export let users = [];

  let today = appTodayDate();
  $: today = appTodayDate($settings?.timezone);

  let week = isoDate(monday(appTodayDate()));
  let data = [];
  let direction = 1;
  let isLeadView = false;

  // Guards against out-of-order responses: clicking prev/next fires a new
  // fetch without waiting for the previous one, so two requests can be in
  // flight at once. Without this, a slower response for an *earlier* click
  // can resolve after a faster response for a *later* click and overwrite
  // `data` with the wrong week's absences — the header (bound to `week`)
  // already shows the new range, but the list underneath silently reverts
  // to stale data. Same pattern as `loadSeq` in Calendar.svelte.
  let loadSeq = 0;

  async function loadWeek(weekStartDate) {
    isLeadView = $currentUser?.permissions?.can_approve || false;
    if (!isLeadView) return;
    const seq = ++loadSeq;
    try {
      const weekEnd = isoDate(addDays(parseDate(weekStartDate), 6));
      const params = new URLSearchParams({
        from: weekStartDate,
        to: weekEnd,
        // Approved absences, including those whose cancellation still waits for
        // a decision: until then the person is away.
        status: "in_effect",
      });
      const result = await getTeamAbsences(params);
      if (seq !== loadSeq) return; // a newer request has since superseded this one
      data = result;
    } catch {
      if (seq !== loadSeq) return;
      data = [];
    }
  }

  function prevWeek() {
    direction = -1;
    week = isoDate(addDays(parseDate(week), -7));
    loadWeek(week);
  }

  function nextWeek() {
    direction = 1;
    week = isoDate(addDays(parseDate(week), 7));
    loadWeek(week);
  }

  function toToday() {
    direction = 0;
    week = isoDate(monday(today));
    loadWeek(week);
  }

  loadWeek(week);
  onDestroy(onTabReturn(() => loadWeek(week)));

  // Order absence rows by the same role grouping (team lead, employee,
  // assistant, admin) then name used for every other user list in the app.
  $: sortedData = [...data].sort((a, b) =>
    compareUsersByRoleThenName(
      findUserById(users, a.user_id),
      findUserById(users, b.user_id),
    ),
  );
</script>

<div class="zf-card slider-card">
  <div class="card-header">
    <Icon name="Users" size={15} sw={1.5} />
    <span class="card-header-title">{$t("Who is absent")}</span>
    <div class="absence-date-controls">
      <div class="absence-week-picker">
        <button
          class="zf-btn zf-btn-icon-sm zf-btn-ghost"
          on:click={prevWeek}
          aria-label={$t("Previous week")}
        >
          <Icon name="ChevLeft" size={16} />
        </button>
        <button
          class="zf-btn zf-btn-ghost absence-week-range"
          on:click={toToday}
          title={$t("Today")}
        >
          {fmtDateShort(week)} -
          {fmtDateShort(isoDate(addDays(parseDate(week), 6)))}
        </button>
        <button
          class="zf-btn zf-btn-icon-sm zf-btn-ghost"
          on:click={nextWeek}
          aria-label={$t("Next week")}
        >
          <Icon name="ChevRight" size={16} />
        </button>
      </div>
    </div>
  </div>

  {#key week}
    <div class="dropdown-slider" in:fly={{ x: direction * 80, duration: 200 }}>
      {#if data.length === 0}
        <div class="zf-card-empty">
          {$t("No absences this week.")}
        </div>
      {:else}
        {#each sortedData as absence (absence.id)}
          {@const absentUser = users.find((u) => u.id === absence.user_id)}
          <div class="dropdown-slider-item">
            <div>
              <div class="zf-item-title">
                {absentUser
                  ? `${absentUser.first_name} ${absentUser.last_name}`
                  : `#${absence.user_id}`}
              </div>
              <div class="text-hint">
                {absenceKindLabel(absence.kind)} · {fmtDateShort(
                  absence.start_date,
                )}{#if absence.start_date !== absence.end_date}
                  - {fmtDateShort(absence.end_date)}{/if}
              </div>
            </div>
          </div>
        {/each}
      {/if}
    </div>
  {/key}
</div>

<style>
  .absence-date-controls {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }

  .absence-week-picker {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .absence-week-range {
    color: var(--text-tertiary);
    font-size: 0.8125rem;
    min-width: 108px;
    justify-content: center;
    padding: 2px 6px;
    height: auto;
  }

  .absence-week-range:hover {
    color: var(--text-primary);
  }
</style>
