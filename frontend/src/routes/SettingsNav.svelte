<script>
  /**
   * Menu of the settings area.
   *
   * Wide screens show it as a column of grouped links beside the page.
   * Narrower screens (tablets, phones) have no room for a second column next
   * to the main menu, so the same groups appear as one dropdown above the page.
   *
   * What is listed depends on the person: see lib/app/settingsNav.js.
   */
  import { path, currentUser, go } from "../stores.js";
  import { t } from "../i18n.js";
  import { settingsNavFor } from "../lib/app/settingsNav.js";

  $: pathname = (() => {
    const queryIndex = $path.indexOf("?");
    return queryIndex >= 0 ? $path.slice(0, queryIndex) : $path;
  })();

  $: groups = settingsNavFor($currentUser);
  $: pageCount = groups.reduce((count, group) => count + group.pages.length, 0);
  // A menu with a single entry leads nowhere, and during the first setup every
  // other page sends the admin straight back to "General".
  $: showMenu = pageCount > 1 && !$currentUser?.must_configure_settings;

  function onSelectChange(event) {
    const href = event.target.value;
    if (href) go(href);
  }
</script>

{#if showMenu}
  <nav class="settings-nav" aria-label={$t("Settings")}>
    <div class="settings-nav-list">
      {#each groups as group (group.key)}
        <div class="settings-nav-group">
          <div class="settings-nav-heading">{$t(group.key)}</div>
          {#each group.pages as page (page.href)}
            <a
              href={page.href}
              data-link="1"
              class="settings-nav-link"
              class:active={pathname === page.href}
              aria-current={pathname === page.href ? "page" : undefined}
            >
              {$t(page.key)}
            </a>
          {/each}
        </div>
      {/each}
    </div>

    <div class="settings-nav-select">
      <select aria-label={$t("Settings")} on:change={onSelectChange}>
        {#each groups as group (group.key)}
          <optgroup label={$t(group.key)}>
            {#each group.pages as page (page.href)}
              <option value={page.href} selected={pathname === page.href}>
                {$t(page.key)}
              </option>
            {/each}
          </optgroup>
        {/each}
      </select>
    </div>
  </nav>
{/if}

<!-- Styles live in styles/components.css ("Settings area"), next to the
     layout rules of the shell this menu sits in. -->
