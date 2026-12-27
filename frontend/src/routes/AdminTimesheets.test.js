import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import AdminTimesheets from "./AdminTimesheets.svelte";
import { setLanguage } from "../i18n.js";

const mockState = vi.hoisted(() => ({
  settings: {},
  failLoad: false,
}));

const toastMock = vi.hoisted(() => vi.fn());

const apiMock = vi.hoisted(() =>
  vi.fn(async (path, opts = {}) => {
    if (path === "/settings" && (!opts.method || opts.method === "GET")) {
      if (mockState.failLoad) throw new Error("Error");
      return { ...mockState.settings };
    }
    if (path === "/settings/uploads" && opts.method === "PUT") {
      // Like the server: a field that is not sent keeps its stored value.
      const sent = Object.fromEntries(
        Object.entries(opts.body).filter(([, value]) => value !== undefined),
      );
      mockState.settings = { ...mockState.settings, ...sent };
      return { ...mockState.settings };
    }
    if (path === "/settings/uploads/report/run-now" && opts.method === "POST") {
      return {};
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

vi.mock("../stores.js", async () => {
  const actual = await vi.importActual("../stores.js");
  return { ...actual, toast: toastMock };
});

async function settle() {
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
  await Promise.resolve();
}

describe("AdminTimesheets", () => {
  let component;
  let target;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
    apiMock.mockClear();
    toastMock.mockClear();
    mockState.failLoad = false;
    mockState.settings = {
      // The backups live on their own page but in the same object.
      backup_interval_days: 1,
      backup_upload_enabled: false,
      backup_upload_url: "",
      backup_upload_password_set: false,
      report_upload_enabled: true,
      report_upload_url: "https://cloud.example.com/s/tok123",
      report_upload_password_set: true,
      report_upload_day_of_month: 5,
    };
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  function checkboxLabelled(text) {
    const label = [...target.querySelectorAll("label")].find((element) =>
      element.textContent.includes(text),
    );
    return label?.querySelector('input[type="checkbox"]') ?? null;
  }

  function buttonLabelled(text) {
    return [...target.querySelectorAll("button")].find(
      (button) => button.textContent.trim() === text,
    );
  }

  function enter(input, value) {
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  }

  function saveWasSent() {
    return apiMock.mock.calls.some(
      ([path, opts]) => path === "/settings/uploads" && opts?.method === "PUT",
    );
  }

  function savedBody() {
    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings/uploads" && opts?.method === "PUT",
    );
    expect(saveCall).toBeTruthy();
    return saveCall[1].body;
  }

  it("shows the stored upload settings", async () => {
    component = mount(AdminTimesheets, { target });
    await settle();

    expect(checkboxLabelled("Upload timesheets").checked).toBe(true);
    expect(target.querySelector("#report-upload-url").value).toBe(
      "https://cloud.example.com/s/tok123",
    );
    expect(target.querySelector("#report-upload-day").value).toBe("5");
    // A stored password is never sent to the browser, only that there is one.
    expect(target.querySelector("#report-upload-password").value).toBe("");
    expect(
      target.querySelector('label[for="report-upload-password"]').textContent,
    ).toContain("stored");
  });

  it("marks the password as optional while none is stored", async () => {
    mockState.settings = {
      ...mockState.settings,
      report_upload_password_set: false,
    };
    component = mount(AdminTimesheets, { target });
    await settle();

    expect(
      target.querySelector('label[for="report-upload-password"]').textContent,
    ).toContain("optional");
    // With nothing stored there is nothing to clear.
    expect(checkboxLabelled("Clear stored password")).toBeNull();
  });

  it("shows concise German settings text", async () => {
    setLanguage("de");
    component = mount(AdminTimesheets, { target });
    await settle();

    expect(target.textContent).toContain("Stundenzettel hochladen");
    expect(target.textContent).toContain("Tag für den Upload (1-28)");
    // The backups have their own page.
    expect(target.textContent).not.toContain("Tage zwischen zwei Sicherungen");
  });

  it("saves the upload fields and leaves the backups alone", async () => {
    component = mount(AdminTimesheets, { target });
    await settle();

    enter(target.querySelector("#report-upload-day"), "10");
    await settle();
    buttonLabelled("Save").click();
    await settle();

    // Only what this page shows is sent. A field that is left out keeps its
    // stored value on the server, so the backups cannot be changed from here
    // by accident.
    expect(savedBody()).toEqual({
      report_upload_enabled: true,
      report_upload_url: "https://cloud.example.com/s/tok123",
      report_upload_password: undefined,
      report_upload_day_of_month: 10,
    });
    expect(toastMock).toHaveBeenCalledWith("Settings saved.", "ok");
  });

  it("can clear the stored share password", async () => {
    component = mount(AdminTimesheets, { target });
    await settle();

    checkboxLabelled("Clear stored password").click();
    await settle();
    buttonLabelled("Save").click();
    await settle();

    expect(savedBody().report_upload_password).toBe("");
  });

  it("does not switch the upload on without a share link", async () => {
    mockState.settings = { ...mockState.settings, report_upload_url: "  " };
    component = mount(AdminTimesheets, { target });
    await settle();

    buttonLabelled("Save").click();
    await settle();

    expect(saveWasSent()).toBe(false);
    expect(toastMock).toHaveBeenCalledWith(
      "A Nextcloud share URL is required to enable report PDF upload.",
      "error",
    );
  });

  it("locks the upload fields while the upload is switched off", async () => {
    mockState.settings = {
      ...mockState.settings,
      report_upload_enabled: false,
    };
    component = mount(AdminTimesheets, { target });
    await settle();

    for (const id of [
      "report-upload-url",
      "report-upload-password",
      "report-upload-day",
    ]) {
      expect(target.querySelector(`#${id}`).disabled, id).toBe(true);
    }
    // Uploading right away makes no sense while the upload is off.
    expect(buttonLabelled("Upload now").disabled).toBe(true);
  });

  it("calls run-now endpoint when Upload now is clicked", async () => {
    component = mount(AdminTimesheets, { target });
    await settle();

    const uploadButton = buttonLabelled("Upload now");
    expect(uploadButton).toBeTruthy();
    uploadButton.click();
    await settle();

    expect(
      apiMock.mock.calls.some(
        ([path, opts]) =>
          path === "/settings/uploads/report/run-now" &&
          opts?.method === "POST",
      ),
    ).toBe(true);
    expect(toastMock).toHaveBeenCalledWith("Upload started.", "ok");
  });

  it("offers Upload now only for what is saved", async () => {
    // The upload works with the stored settings. After typing another address
    // it would still go to the old one.
    component = mount(AdminTimesheets, { target });
    await settle();
    expect(buttonLabelled("Upload now").disabled).toBe(false);

    enter(
      target.querySelector("#report-upload-url"),
      "https://cloud.example.com/s/other",
    );
    await settle();
    expect(buttonLabelled("Upload now").disabled).toBe(true);

    buttonLabelled("Save").click();
    await settle();
    expect(buttonLabelled("Upload now").disabled).toBe(false);
  });

  it("does not offer Upload now before switching the upload on is saved", async () => {
    mockState.settings = {
      ...mockState.settings,
      report_upload_enabled: false,
    };
    component = mount(AdminTimesheets, { target });
    await settle();

    checkboxLabelled("Upload timesheets").click();
    await settle();
    expect(buttonLabelled("Upload now").disabled).toBe(true);

    buttonLabelled("Save").click();
    await settle();
    expect(buttonLabelled("Upload now").disabled).toBe(false);
  });

  it("sends nothing it cannot save while the upload is switched off", async () => {
    // These fields are locked while the box is off, so a bad value in one of
    // them must not keep the upload from being switched off.
    mockState.settings = {
      ...mockState.settings,
      report_upload_url: "not a share link",
      report_upload_day_of_month: 31,
    };
    component = mount(AdminTimesheets, { target });
    await settle();

    checkboxLabelled("Upload timesheets").click();
    await settle();
    buttonLabelled("Save").click();
    await settle();

    expect(savedBody()).toEqual({
      report_upload_enabled: false,
      report_upload_url: undefined,
      report_upload_password: undefined,
      report_upload_day_of_month: undefined,
    });
  });

  it("refuses an unusable upload day instead of saving another one", async () => {
    // Anything that was no number used to be saved as the 5th.
    component = mount(AdminTimesheets, { target });
    await settle();

    for (const unusable of ["", "0", "29", "2.5"]) {
      toastMock.mockClear();
      enter(target.querySelector("#report-upload-day"), unusable);
      await settle();
      buttonLabelled("Save").click();
      await settle();

      expect(toastMock, `"${unusable}"`).toHaveBeenCalledWith(
        "Upload day (1-28): enter a whole number from 1 to 28.",
        "error",
      );
    }
    expect(saveWasSent()).toBe(false);
  });

  it("cannot be saved when the stored settings did not load", async () => {
    // The empty form would otherwise replace what is stored.
    mockState.failLoad = true;
    component = mount(AdminTimesheets, { target });
    await settle();

    expect(buttonLabelled("Save").disabled).toBe(true);
    expect(buttonLabelled("Upload now").disabled).toBe(true);
    expect(toastMock).toHaveBeenCalledWith("Error", "error");
  });

  it("explains its fields behind info buttons", async () => {
    component = mount(AdminTimesheets, { target });
    await settle();

    const labels = [
      ...target.querySelectorAll('button[aria-label^="Show explanation"]'),
    ].map((button) => button.getAttribute("aria-label"));
    expect(labels).toEqual([
      "Show explanation: Upload timesheets",
      "Show explanation: Nextcloud share link",
      "Show explanation: Upload day (1-28)",
      "Show explanation: Upload now",
    ]);

    expect(target.textContent).not.toContain("follows later by itself");
    target
      .querySelector('button[aria-label="Show explanation: Upload timesheets"]')
      .click();
    await settle();
    expect(target.querySelector('[role="note"]').textContent).toContain(
      "Until then it follows later by itself.",
    );
  });
});
