import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import AdminSettings from "./AdminSettings.svelte";
import { currentUser, settings as appSettings } from "../stores.js";
import { setLanguage } from "../i18n.js";

const mockState = vi.hoisted(() => ({
  settings: {
    ui_language: "en",
    time_format: "24h",
    timezone: "Europe/Berlin",
    country: "DE",
    region: "",
    default_weekly_hours: 40,
    submission_deadline_day: null,
  },
  countries: [
    { countryCode: "DE", name: "Germany" },
    { countryCode: "US", name: "United States" },
  ],
  regionsByCountry: {
    DE: ["DE-BW", "DE-BY"],
    US: ["US-CA"],
  },
  failSettingsLoad: false,
  failCountries: false,
  failNameSave: false,
}));

const apiMock = vi.hoisted(() =>
  vi.fn(async (path, opts = {}) => {
    if (path === "/settings" && (!opts.method || opts.method === "GET")) {
      if (mockState.failSettingsLoad) throw new Error("Error");
      return mockState.settings;
    }
    if (path === "/settings" && opts.method === "PUT") {
      mockState.settings = structuredClone(opts.body);
      return mockState.settings;
    }
    if (path === "/users/1" && opts.method === "PUT") {
      if (mockState.failNameSave) throw new Error("Error");
      return {};
    }
    if (path === "/holidays/countries") {
      if (mockState.failCountries) throw new Error("boom");
      return mockState.countries;
    }
    if (path.startsWith("/holidays/regions/")) {
      const country = path.split("/").at(-1);
      const result = mockState.regionsByCountry[country];
      if (result instanceof Error) {
        throw result;
      }
      return result || [];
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

describe("AdminSettings", () => {
  let target;
  let component;
  let originalSettings;
  let originalRegionsByCountry;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    originalSettings = structuredClone(mockState.settings);
    originalRegionsByCountry = structuredClone(mockState.regionsByCountry);
    currentUser.set({
      id: 1,
      first_name: "Admin",
      last_name: "User",
      must_configure_settings: true,
    });
    appSettings.set({
      ui_language: "en",
      time_format: "24h",
      timezone: "Europe/Berlin",
    });
    setLanguage("en");
    mockState.failSettingsLoad = false;
    mockState.failCountries = false;
    mockState.failNameSave = false;
    apiMock.mockClear();
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    mockState.settings = originalSettings;
    mockState.regionsByCountry = originalRegionsByCountry;
    target.remove();
  });

  it("loads region options on initial render when the country is already set", async () => {
    component = mount(AdminSettings, { target });
    await settle();
    await settle();

    expect(apiMock).toHaveBeenCalledWith("/holidays/regions/DE");

    const regionSelect = target.querySelector("#settings-region");
    expect(regionSelect).not.toBeNull();
    expect(regionSelect.tagName).toBe("SELECT");

    const optionValues = [...regionSelect.querySelectorAll("option")].map(
      (option) => option.value,
    );
    expect(optionValues).toContain("DE-BW");
    expect(optionValues).toContain("DE-BY");
  });

  it("keeps the region field API-driven when no regions are returned", async () => {
    mockState.regionsByCountry = { ...mockState.regionsByCountry, DE: [] };

    component = mount(AdminSettings, { target });
    await settle();
    await settle();

    const regionField = target.querySelector("#settings-region");
    expect(regionField).not.toBeNull();
    expect(regionField.tagName).toBe("SELECT");
    expect(regionField.disabled).toBe(true);
    expect(target.querySelector("input#settings-region")).toBeNull();
  });

  it("allows saving without selecting a region", async () => {
    component = mount(AdminSettings, { target });
    await settle();
    await settle();

    target.querySelector(".zf-btn-primary").click();
    await settle();

    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings" && opts?.method === "PUT",
    );
    expect(saveCall).toBeTruthy();
    expect(saveCall[1].body.region).toBe("");
    expect(saveCall[1].body).not.toHaveProperty("default_annual_leave_days");
    expect(saveCall[1].body).not.toHaveProperty("carryover_expiry_date");
  });

  it("allows saving even when region loading fails", async () => {
    mockState.regionsByCountry = {
      ...mockState.regionsByCountry,
      DE: new Error("boom"),
    };

    component = mount(AdminSettings, { target });
    await settle();
    await settle();

    target.querySelector(".zf-btn-primary").click();
    await settle();

    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings" && opts?.method === "PUT",
    );
    expect(saveCall).toBeTruthy();
  });

  it("sends only the fields of this page", async () => {
    // Breaks, deadline and sick notes belong to the "Rules" page. Leaving them
    // out is what keeps a save here from overwriting them: the server only
    // touches the fields it is sent.
    mockState.settings = {
      ...mockState.settings,
      organization_name: "Forest Kindergarten",
      auto_break_enabled: true,
      auto_break_threshold_hours: 6,
      auto_break_deduction_minutes: 30,
      medical_certificate_threshold_days: 4,
      submission_deadline_day: 5,
      allow_team_lead_manage_assistants: true,
    };

    component = mount(AdminSettings, { target });
    await settle();
    await settle();

    target.querySelector(".zf-btn-primary").click();
    await settle();

    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings" && opts?.method === "PUT",
    );
    expect(saveCall).toBeTruthy();
    expect(Object.keys(saveCall[1].body).sort()).toEqual([
      "country",
      "default_weekly_hours",
      "organization_name",
      "region",
      "time_format",
      "timezone",
      "ui_language",
    ]);
    expect(saveCall[1].body.organization_name).toBe("Forest Kindergarten");
    expect(saveCall[1].body.default_weekly_hours).toBe(40);
  });

  function putPaths() {
    return apiMock.mock.calls
      .filter(([, opts]) => opts?.method === "PUT")
      .map(([path]) => path);
  }

  function enter(input, value) {
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  }

  it("still shows the stored settings when the list of countries fails", async () => {
    // The countries come from an outside service. While it was down, the whole
    // page stayed empty, and saving it would have failed on the empty country.
    mockState.failCountries = true;
    mockState.settings = {
      ...mockState.settings,
      organization_name: "Forest Kindergarten",
    };
    component = mount(AdminSettings, { target });
    await settle();
    await settle();

    expect(target.querySelector("#settings-org-name").value).toBe(
      "Forest Kindergarten",
    );
    expect(target.querySelector("#settings-country").value).toBe("DE");

    target.querySelector(".zf-btn-primary").click();
    await settle();
    expect(putPaths()).toEqual(["/settings"]);
  });

  it("cannot be saved when the stored settings did not load", async () => {
    mockState.failSettingsLoad = true;
    component = mount(AdminSettings, { target });
    await settle();
    await settle();

    expect(target.querySelector(".zf-btn-primary").disabled).toBe(true);
  });

  it("refuses default weekly hours that are no usable number", async () => {
    // Text used to reach the server as "no value" and cleared the stored hours.
    component = mount(AdminSettings, { target });
    await settle();
    await settle();

    for (const unusable of ["abc", "-1", "169"]) {
      enter(target.querySelector("#settings-default-hours"), unusable);
      await settle();
      target.querySelector(".zf-btn-primary").click();
      await settle();
      expect(putPaths(), `"${unusable}" must not be sent`).toEqual([]);
    }
  });

  it("does not show unsaved input to the rest of the app", async () => {
    mockState.settings = {
      ...mockState.settings,
      organization_name: "Forest Kindergarten",
    };
    component = mount(AdminSettings, { target });
    await settle();
    await settle();

    enter(target.querySelector("#settings-org-name"), "Something else");
    await settle();

    let shared;
    const unsubscribe = appSettings.subscribe((value) => (shared = value));
    unsubscribe();
    expect(shared.organization_name).toBe("Forest Kindergarten");
  });

  describe("naming the first admin", () => {
    beforeEach(() => {
      currentUser.set({
        id: 1,
        first_name: "",
        last_name: "",
        must_configure_settings: true,
      });
    });

    async function saveWithName() {
      component = mount(AdminSettings, { target });
      await settle();
      await settle();
      enter(target.querySelector("#admin-first-name"), "Ada");
      enter(target.querySelector("#admin-last-name"), "Admin");
      await settle();
      target.querySelector(".zf-btn-primary").click();
      await settle();
      await settle();
    }

    it("saves the name before the settings", async () => {
      await saveWithName();
      expect(putPaths()).toEqual(["/users/1", "/settings"]);
    });

    it("keeps the setup open when the name could not be saved", async () => {
      // Storing the settings ends the setup, and the name fields go away with
      // it. The name would then be missing for good.
      mockState.failNameSave = true;
      await saveWithName();

      expect(putPaths()).toEqual(["/users/1"]);
      expect(target.querySelector("#admin-first-name").value).toBe("Ada");
    });
  });

  it("shows every field with its label", async () => {
    component = mount(AdminSettings, { target });
    await settle();
    await settle();

    for (const id of [
      "settings-org-name",
      "settings-country",
      "settings-region",
      "settings-language",
      "settings-time-format",
      "settings-timezone",
      "settings-default-hours",
    ]) {
      expect(target.querySelector(`#${id}`), id).not.toBeNull();
      expect(target.querySelector(`label[for="${id}"]`), id).not.toBeNull();
    }
    // The working time rules moved to their own page.
    expect(target.querySelector("#settings-submission-deadline")).toBeNull();
    expect(target.textContent).not.toContain("Deduct breaks automatically");
  });
});
