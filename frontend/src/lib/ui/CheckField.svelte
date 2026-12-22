<script>
  /**
   * One checkbox with its caption and an optional "i" explanation.
   *
   * The explanation button sits outside the <label>, so asking for it never
   * ticks the box.
   */
  import { createEventDispatcher } from "svelte";
  import InfoTip from "./InfoTip.svelte";

  // No fallback on purpose: a fallback would be written back into the
  // parent's bound value while its data is still loading.
  export let checked = undefined;
  export let label = "";
  // Explanation shown in a popup behind the "i" button.
  export let info = "";
  export let disabled = false;
  export let id = undefined;

  const dispatch = createEventDispatcher();

  // The bound value is written before `change` is announced, so a parent's
  // handler always reads the new state — whatever order the browser and the
  // framework run their own listeners in.
  function onInputChange(event) {
    checked = event.currentTarget.checked;
    dispatch("change", checked);
  }
</script>

<div class="zf-check-row">
  <label class="zf-check-label">
    <input
      type="checkbox"
      {id}
      checked={!!checked}
      {disabled}
      on:change={onInputChange}
    />
    <span>{label}</span>
    <slot />
  </label>
  {#if info}<InfoTip text={info} {label} />{/if}
</div>
