/**
 * Whether a number field holds a whole number from `min` to `max`.
 *
 * An emptied field, a fraction and a value outside the range are all refused,
 * so a form can say what is wrong. Falling back to a default instead saved a
 * number nobody had entered and still reported success.
 */
export function isWholeNumberBetween(value, min, max) {
  return Number.isInteger(value) && value >= min && value <= max;
}
