import { describe, expect, it, vi } from "vitest";
import { announceTabReturn, onTabReturn } from "./tabReturn.js";

describe("tab return", () => {
  it("reloads every page that asked for it", () => {
    const first = vi.fn();
    const second = vi.fn();
    const removeFirst = onTabReturn(first);
    const removeSecond = onTabReturn(second);

    announceTabReturn();

    expect(first).toHaveBeenCalledTimes(1);
    expect(second).toHaveBeenCalledTimes(1);
    removeFirst();
    removeSecond();
  });

  it("leaves a page alone once it was closed", () => {
    const reload = vi.fn();
    const remove = onTabReturn(reload);
    remove();

    announceTabReturn();

    expect(reload).not.toHaveBeenCalled();
  });
});
