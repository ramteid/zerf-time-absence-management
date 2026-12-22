<script>
  /**
   * Small "i" button that shows an explanation in a popup.
   *
   * Explanations on settings pages and in their dialogs stay out of the way
   * until somebody asks for them: a click (or Enter/Space) opens the popup, and
   * a second click, a click anywhere else, Escape, scrolling or resizing closes
   * it again.
   *
   * The popup is positioned with `position: fixed` from the button's place on
   * screen, so a scrolling card, table wrapper or dialog body around the button
   * cannot cut it off.
   */
  import { tick } from "svelte";
  import Icon from "../../Icons.svelte";
  import { t } from "../../i18n.js";
  import { uniqueId } from "./uniqueId.js";

  // The explanation. Line breaks in the text are kept.
  export let text = "";
  // What the explanation is about (usually the field's label). Only read out
  // by screen readers, so two buttons on one page can be told apart.
  export let label = "";

  // Distance kept between the popup and the edge of the screen, and between
  // the popup and its button.
  const SCREEN_MARGIN = 12;
  const BUTTON_GAP = 6;
  // Scrolling right after opening is ignored for this long (milliseconds).
  const SCROLL_GRACE_MS = 250;

  const popupId = uniqueId("info-tip");

  let open = false;
  let openedAt = 0;
  let button;
  let popup;
  let top = 0;
  let left = 0;

  $: buttonLabel = label
    ? `${$t("Show explanation")}: ${label}`
    : $t("Show explanation");

  // Puts the popup under its button, centered on it, and moves it back inside
  // the screen where it would stick out. Above the button when there is no
  // room below.
  function place() {
    if (!button || !popup) return;
    const anchor = button.getBoundingClientRect();
    const width = popup.offsetWidth;
    const height = popup.offsetHeight;
    const screenWidth = document.documentElement.clientWidth;
    const screenHeight = document.documentElement.clientHeight;

    const centered = anchor.left + anchor.width / 2 - width / 2;
    const furthestLeft = Math.max(
      SCREEN_MARGIN,
      screenWidth - width - SCREEN_MARGIN,
    );
    left = Math.min(Math.max(centered, SCREEN_MARGIN), furthestLeft);

    const below = anchor.bottom + BUTTON_GAP;
    const above = anchor.top - BUTTON_GAP - height;
    const fitsBelow = below + height <= screenHeight - SCREEN_MARGIN;
    top = fitsBelow || above < SCREEN_MARGIN ? below : above;
  }

  async function toggle() {
    open = !open;
    if (open) {
      openedAt = performance.now();
      await tick();
      place();
    }
  }

  function close() {
    open = false;
  }

  // The popup is placed once, from where its button is on screen, so it is
  // closed as soon as the page moves under it. The browser reports a scroll a
  // moment after it happened: a page still coming to rest from a swipe, or
  // moved to bring the tapped button fully into view, would otherwise close
  // the popup in the instant it opens.
  function onWindowScroll() {
    if (!open || performance.now() - openedAt < SCROLL_GRACE_MS) return;
    close();
  }

  function onWindowClick(event) {
    if (!open) return;
    if (button?.contains(event.target) || popup?.contains(event.target)) return;
    close();
  }

  function onWindowKeydown(event) {
    if (!open || event.key !== "Escape") return;
    // Inside a dialog, Escape would otherwise close the whole dialog and throw
    // away what was typed. The first Escape only closes the popup.
    event.preventDefault();
    event.stopPropagation();
    close();
    button?.focus();
  }
</script>

<!-- Scroll is listened for in the capture phase: scroll events do not bubble,
     and the page scrolls inside .content-area, not on the window. -->
<svelte:window
  on:click|capture={onWindowClick}
  on:keydown|capture={onWindowKeydown}
  on:scroll|capture={onWindowScroll}
  on:resize={close}
/>

<span class="info-tip">
  <button
    type="button"
    class="info-tip-button"
    class:open
    aria-label={buttonLabel}
    aria-expanded={open}
    aria-controls={open ? popupId : undefined}
    bind:this={button}
    on:click|preventDefault|stopPropagation={toggle}
  >
    <Icon name="Info" size={15} />
  </button>
  {#if open}
    <span
      id={popupId}
      class="info-tip-popup"
      role="note"
      bind:this={popup}
      style:top="{top}px"
      style:left="{left}px"
    >
      {text}
    </span>
  {/if}
</span>

<style>
  /* In a line of text the button follows the last word, centered on the
     line. The negative margin keeps a 24px button from making that line (or a
     row of fields) taller than one without a button. */
  .info-tip {
    display: inline-flex;
    flex: 0 0 auto;
    vertical-align: middle;
    margin: -4px 0;
  }

  /* 24px hit area around a 15px icon: easy to tap, small enough to sit in a
     label row without making it taller. */
  .info-tip-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--text-tertiary);
    cursor: pointer;
    transition:
      color 0.12s,
      background 0.12s;
  }

  .info-tip-button:hover,
  .info-tip-button.open {
    color: var(--accent-text);
    background: var(--accent-soft);
  }

  .info-tip-button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .info-tip-popup {
    position: fixed;
    /* Above the mobile bars and the notification panel. Inside a dialog the
       popup already sits in the dialog's own top layer. */
    z-index: 900;
    width: max-content;
    max-width: min(20rem, calc(100vw - 24px));
    padding: 10px 12px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    box-shadow: var(--shadow-lg);
    color: var(--text-secondary);
    font-size: 0.8125rem;
    font-weight: 400;
    line-height: 1.45;
    letter-spacing: normal;
    text-align: left;
    text-transform: none;
    white-space: pre-line;
    cursor: default;
  }
</style>
