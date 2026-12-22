import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import AdminWorkRules from "./AdminWorkRules.svelte";
import { settings as appSettings } from "../stores.js";
import { setLanguage } from "../i18n.js";

const mockState = vi.hoisted(() => ({
  settings: {
    ui_language: "en",
    time_format: "24h",
    timezone: "Europe/Berlin",
    country: "DE",
    region: "DE-BW",
    organization_name: "Forest Kindergarten",
    default_weekly_hours: 40,
    submission_deadline_day: 5,
    medical_certificate_threshold_days: 4,
    auto_break_enabled: false,
  },
}));

const apiMock = vi.hoisted(() =>
  vi.fn(async (path, opts = {}) => {
    if (path === "/settings" && (!opts.method || opts.method === "GET")) {
      return structuredClone(mockState.settings);
    }
    if (path === "/settings" && opts.method === "PUT") {
      // Like the server: a field that is not sent keeps its stored value.
      const sent = Object.fromEntries(
        Object.entries(opts.body).filter(([, value]) => value !== undefined),
      );
      mockState.settings = { ...mockState.settings, ...sent };
      return structuredClone(mockState.settings);
    }
    throw new Error(`Unhandled API path: ${path}`);
  }),
);

vi.mock("svelte", async () => {
  return await import("../../node_modules/svelte/src/index-client.js");
});

vi.mock("../api.js", () => ({
  api: apiMock,
}));

async function settle() {
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
  await Promise.resolve();
}

describe("AdminWorkRules", () => {
  const breakDeductionLabel = "Deduct breaks automatically";
  const forbidLabel = "Refuse too much work in a row";

  let target;
  let component;
  let originalSettings;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    originalSettings = structuredClone(mockState.settings);
    appSettings.set({
      ui_language: "en",
      time_format: "24h",
      timezone: "Europe/Berlin",
    });
    setLanguage("en");
    apiMock.mockClear();
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    mockState.settings = originalSettings;
    target.remove();
  });

  function withBreakDeduction(overrides = {}) {
    mockState.settings = {
      ...mockState.settings,
      auto_break_enabled: true,
      auto_break_threshold_hours: 6,
      auto_break_deduction_minutes: 30,
      auto_break_threshold_hours_2: null,
      auto_break_deduction_minutes_2: null,
      auto_break_forbid_long_stretch: false,
      auto_break_min_rest_minutes: 15,
      ...overrides,
    };
  }

  function minimumBreakInput() {
    return target.querySelector("#settings-break-min-rest");
  }

  function enter(input, value) {
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  }

  function saveWasSent() {
    return apiMock.mock.calls.some(
      ([path, opts]) => path === "/settings" && opts?.method === "PUT",
    );
  }

  function checkboxLabelled(text) {
    const label = [...target.querySelectorAll("label")].find((element) =>
      element.textContent.includes(text),
    );
    return label?.querySelector("input[type='checkbox']") ?? null;
  }

  function toggle(checkbox) {
    checkbox.checked = !checkbox.checked;
    checkbox.dispatchEvent(new Event("change", { bubbles: true }));
  }

  function savedBody() {
    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings" && opts?.method === "PUT",
    );
    expect(saveCall).toBeTruthy();
    return saveCall[1].body;
  }

  async function mountPage() {
    component = mount(AdminWorkRules, { target });
    await settle();
    await settle();
  }

  async function mountAndSave(change) {
    await mountPage();
    change();
    await settle();
    target.querySelector(".zf-btn-primary").click();
    await settle();
    return savedBody();
  }

  it("shows the stored deadline and certificate threshold", async () => {
    await mountPage();

    expect(target.querySelector("#settings-submission-deadline").value).toBe(
      "5",
    );
    expect(
      target.querySelector("#settings-medical-certificate-threshold").value,
    ).toBe("4");
  });

  it("sends the general settings back unchanged with every save", async () => {
    // The endpoint insists on language, time format, country and region. They
    // are edited on the "General" page, so this page must not alter them.
    const body = await mountAndSave(() => {});

    expect(body.ui_language).toBe("en");
    expect(body.time_format).toBe("24h");
    expect(body.timezone).toBe("Europe/Berlin");
    expect(body.country).toBe("DE");
    expect(body.region).toBe("DE-BW");
    // Fields of other pages are left out, so the server keeps them.
    expect(body).not.toHaveProperty("organization_name");
    expect(body).not.toHaveProperty("default_weekly_hours");
    expect(body).not.toHaveProperty("allow_team_lead_manage_assistants");
  });

  it("does not put back general settings that changed while the page was open", async () => {
    // Somebody else (or another tab) switches the language and the region on
    // the "General" page after this page has loaded. Saving the rules must
    // send what is stored now, not what this page saw when it opened.
    const body = await mountAndSave(() => {
      mockState.settings = {
        ...mockState.settings,
        ui_language: "de",
        region: "DE-BY",
      };
    });

    expect(body.ui_language).toBe("de");
    expect(body.region).toBe("DE-BY");
    // This page's own field still comes from its form.
    expect(body.submission_deadline_day).toBe(5);
  });

  it("saves a changed deadline and certificate threshold", async () => {
    const body = await mountAndSave(() => {
      enter(target.querySelector("#settings-submission-deadline"), "10");
      enter(
        target.querySelector("#settings-medical-certificate-threshold"),
        "3",
      );
    });

    expect(body.submission_deadline_day).toBe(10);
    expect(body.medical_certificate_threshold_days).toBe(3);
  });

  it("clears the deadline when its field is emptied", async () => {
    // null clears the stored day; leaving the field out would keep it.
    const body = await mountAndSave(() =>
      enter(target.querySelector("#settings-submission-deadline"), ""),
    );

    expect(body.submission_deadline_day).toBeNull();
  });

  it("hands the saved rules to the rest of the app", async () => {
    withBreakDeduction();
    await mountAndSave(() => {});

    let stored;
    const unsubscribe = appSettings.subscribe((value) => (stored = value));
    unsubscribe();
    expect(stored.auto_break_enabled).toBe(true);
    expect(stored.auto_break_threshold_hours).toBe(6);
  });

  it("does not save break rules without a limit", async () => {
    await mountPage();

    toggle(checkboxLabelled(breakDeductionLabel));
    await settle();
    target.querySelector(".zf-btn-primary").click();
    await settle();

    expect(saveWasSent()).toBe(false);
  });

  it("does not save half a second break rule", async () => {
    withBreakDeduction();
    await mountPage();

    enter(target.querySelector("#settings-break-threshold-2"), "9");
    await settle();
    target.querySelector(".zf-btn-primary").click();
    await settle();

    expect(saveWasSent()).toBe(false);
  });

  it("saves both break rules", async () => {
    withBreakDeduction();
    const body = await mountAndSave(() => {
      enter(target.querySelector("#settings-break-threshold-2"), "9");
      enter(target.querySelector("#settings-break-deduction-2"), "45");
    });

    expect(body.auto_break_threshold_hours).toBe(6);
    expect(body.auto_break_deduction_minutes).toBe(30);
    expect(body.auto_break_threshold_hours_2).toBe(9);
    expect(body.auto_break_deduction_minutes_2).toBe(45);
  });

  describe("forbidding too much work in a row", () => {
    it("offers the option only while the automatic break deduction is on", async () => {
      await mountPage();
      expect(checkboxLabelled(forbidLabel)).toBeNull();

      toggle(checkboxLabelled(breakDeductionLabel));
      await settle();
      expect(checkboxLabelled(forbidLabel)).not.toBeNull();
    });

    it("saves the option as chosen", async () => {
      withBreakDeduction();
      const body = await mountAndSave(() =>
        toggle(checkboxLabelled(forbidLabel)),
      );

      expect(body.auto_break_enabled).toBe(true);
      expect(body.auto_break_forbid_long_stretch).toBe(true);
    });

    it("shows the stored choice", async () => {
      withBreakDeduction({ auto_break_forbid_long_stretch: true });
      await mountPage();

      expect(checkboxLabelled(forbidLabel).checked).toBe(true);
    });

    it("clears the option when the automatic break deduction is switched off", async () => {
      withBreakDeduction({ auto_break_forbid_long_stretch: true });
      const body = await mountAndSave(() =>
        toggle(checkboxLabelled(breakDeductionLabel)),
      );

      expect(body.auto_break_enabled).toBe(false);
      expect(body.auto_break_forbid_long_stretch).toBe(false);
      expect(body.auto_break_threshold_hours).toBeNull();
      expect(body.auto_break_deduction_minutes).toBeNull();
    });

    it("does not bring the option back when the deduction is switched off and on again", async () => {
      withBreakDeduction({ auto_break_forbid_long_stretch: true });
      await mountPage();

      toggle(checkboxLabelled(breakDeductionLabel));
      await settle();
      toggle(checkboxLabelled(breakDeductionLabel));
      await settle();

      expect(checkboxLabelled(forbidLabel).checked).toBe(false);
    });

    it("asks for the minimum break length only while the option is on", async () => {
      withBreakDeduction({ auto_break_forbid_long_stretch: false });
      await mountPage();
      expect(minimumBreakInput()).toBeNull();

      toggle(checkboxLabelled(forbidLabel));
      await settle();
      expect(minimumBreakInput()).not.toBeNull();
    });

    it("shows the stored minimum break length", async () => {
      withBreakDeduction({
        auto_break_forbid_long_stretch: true,
        auto_break_min_rest_minutes: 20,
      });
      await mountPage();

      expect(minimumBreakInput().value).toBe("20");
    });

    it("saves the minimum break length as entered", async () => {
      withBreakDeduction({ auto_break_forbid_long_stretch: true });
      const body = await mountAndSave(() => enter(minimumBreakInput(), "10"));

      expect(body.auto_break_forbid_long_stretch).toBe(true);
      expect(body.auto_break_min_rest_minutes).toBe(10);
    });

    it("does not save an empty or unusable minimum break length", async () => {
      withBreakDeduction({ auto_break_forbid_long_stretch: true });
      await mountPage();

      for (const unusable of ["", "0", "481", "12.5"]) {
        enter(minimumBreakInput(), unusable);
        await settle();
        target.querySelector(".zf-btn-primary").click();
        await settle();
        expect(saveWasSent(), `"${unusable}" must not be sent`).toBe(false);
      }
    });

    it("leaves the minimum break length out of a save while the option is off", async () => {
      withBreakDeduction({
        auto_break_forbid_long_stretch: false,
        auto_break_min_rest_minutes: 20,
      });
      const body = await mountAndSave(() => {});

      expect(body.auto_break_forbid_long_stretch).toBe(false);
      expect(body.auto_break_min_rest_minutes).toBeUndefined();
    });
  });
});
