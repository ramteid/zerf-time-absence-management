// Ids for elements that refer to each other (aria-controls, aria-labelledby)
// when the same component is on a page many times.
let lastNumber = 0;

// Returns an id nobody else on the page has, e.g. "info-tip-7".
export function uniqueId(prefix) {
  lastNumber += 1;
  return `${prefix}-${lastNumber}`;
}
