// Tells the open page that the reader came back to this browser tab.
//
// Pages that show data which other people change (dashboard, time, absences,
// calendar, reports) reload it then. They do so in place: an open dialog and
// everything typed so far stay as they are. Settings pages do not listen,
// because reloading a form would throw away what has not been saved yet;
// App.svelte builds the ones nobody has touched anew instead.
const reloads = new Set();

// Registers a page's reload and returns the function that removes it again, so
// a component can write `onDestroy(onTabReturn(load))`.
export function onTabReturn(reload) {
  reloads.add(reload);
  return () => reloads.delete(reload);
}

export function announceTabReturn() {
  for (const reload of [...reloads]) reload();
}
