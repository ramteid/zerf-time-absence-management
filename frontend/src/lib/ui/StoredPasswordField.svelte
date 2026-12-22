<script>
  /**
   * Password field for a password that is kept on the server and never sent
   * back to the browser (mail server, Nextcloud share).
   *
   * The field therefore starts empty. Typing sets a new password; leaving it
   * empty keeps the stored one; ticking "Clear stored password" removes it.
   * `passwordPayload` turns that into the value the endpoints expect.
   */
  import FormField from "./FormField.svelte";
  import { t } from "../../i18n.js";

  export let id;
  export let label = "";
  // Explanation shown in a popup behind the "i" button.
  export let info = "";
  // Marks the label as optional while no password is stored.
  export let optional = false;
  // Whether the server holds a password.
  export let stored = false;
  // The newly typed password.
  export let value = "";
  // Ticked to remove the stored password with the next save.
  export let clear = false;
  export let disabled = false;

  $: hint = stored ? $t("stored") : optional ? $t("optional") : "";
</script>

<FormField {label} forId={id} {info} {hint}>
  <input
    {id}
    class="zf-input"
    type="password"
    bind:value
    on:input={() => (clear = false)}
    placeholder={stored ? "********" : ""}
    autocomplete="new-password"
    {disabled}
  />
  {#if stored}
    <label class="zf-check-label mt-8">
      <input type="checkbox" bind:checked={clear} disabled={!!value} />
      <span>{$t("Clear stored password")}</span>
    </label>
  {/if}
</FormField>
