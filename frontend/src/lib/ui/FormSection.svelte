<script>
  /**
   * One card of a settings page: a heading, an optional "i" explanation, an
   * optional action on the right, and the fields below.
   *
   * Every settings page is built from these, so headings, spacing and the
   * place of the explanation are the same everywhere.
   */
  import InfoTip from "./InfoTip.svelte";

  export let title = "";
  // Explanation shown in a popup behind the "i" button next to the heading.
  export let info = "";
  // Lists and tables run from edge to edge of the card; forms get padding.
  export let flush = false;
</script>

<section class="zf-card form-section" class:form-section-flush={flush}>
  {#if title || $$slots.actions}
    <header class="form-section-head">
      <h2 class="form-section-title">{title}</h2>
      {#if info}<InfoTip text={info} label={title} />{/if}
      {#if $$slots.actions}
        <div class="form-section-actions"><slot name="actions" /></div>
      {/if}
    </header>
  {/if}
  <div class="form-section-body"><slot /></div>
</section>
