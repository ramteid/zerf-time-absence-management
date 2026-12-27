import { describe, expect, it } from "vitest";
import { isWholeNumberBetween } from "./numbers.js";

describe("isWholeNumberBetween", () => {
  it("accepts whole numbers up to and including both limits", () => {
    for (const value of [1, 14, 28]) {
      expect(isWholeNumberBetween(value, 1, 28), String(value)).toBe(true);
    }
  });

  it("refuses everything a number field can hold besides that", () => {
    // An emptied number field is bound as null (undefined before loading).
    for (const value of [0, 29, -3, 4.5, null, undefined, "", "5", NaN]) {
      expect(isWholeNumberBetween(value, 1, 28), String(value)).toBe(false);
    }
  });
});
