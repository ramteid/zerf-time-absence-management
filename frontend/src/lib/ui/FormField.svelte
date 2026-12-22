<script>
  /**
   * One form field: its label, an optional "i" explanation next to the label,
   * and the control itself in the slot.
   *
   * `wide` lets the field run across the whole width of a `.zf-form-grid`
   * instead of taking one column.
   */
  import InfoTip from "./InfoTip.svelte";
  import { uniqueId } from "./uniqueId.js";

  export let label = "";
  // id of the control the label belongs to. Leave empty for a group of
  // controls (several checkboxes): the label then names the whole group.
  export let forId = "";
  // Explanation shown in a popup behind the "i" button.
  export let info = "";
  // Short muted addition to the label, e.g. "optional" or "stored".
  export let hint = "";
  export let wide = false;

  // A group has no single control a <label> could point at. Its caption is
  // tied to the group itself instead, so a screen reader still announces
  // "Workdays and hours" before the checkboxes inside.
  const groupLabelId = uniqueId("form-field-label");
  $: isGroup = !!label && !forId;
</script>

<div
  class="zf-field"
  class:zf-field-wide={wide}
  role={isGroup ? "group" : undefined}
  aria-labelledby={isGroup ? groupLabelId : undefined}
>
  {#if label}
    <div class="zf-field-label">
      {#if forId}
        <label class="zf-label" for={forId}>
          {label}
          {#if hint}<span class="zf-label-hint">({hint})</span>{/if}
        </label>
      {:else}
        <span class="zf-label" id={groupLabelId}>
          {label}
          {#if hint}<span class="zf-label-hint">({hint})</span>{/if}
        </span>
      {/if}
      {#if info}<InfoTip text={info} {label} />{/if}
    </div>
  {/if}
  <slot />
</div>
