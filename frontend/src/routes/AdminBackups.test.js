import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import AdminBackups from "./AdminBackups.svelte";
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
    if (path === "/settings/uploads/backup/run-now" && opts.method === "POST") {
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

describe("AdminBackups", () => {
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
      backup_interval_days: 2,
      backup_upload_enabled: true,
      backup_upload_url: "https://cloud.example.com/s/backup1",
      backup_upload_password_set: true,
      backup_last_success_at: null,
      backup_last_manual_at: null,
      // The timesheet upload lives on its own page but in the same object.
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

  function savedBody() {
    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings/uploads" && opts?.method === "PUT",
    );
    expect(saveCall).toBeTruthy();
    return saveCall[1].body;
  }

  it("shows the stored backup settings", async () => {
    component = mount(AdminBackups, { target });
    await settle();

    expect(target.querySelector("#backup-interval").value).toBe("2");
    expect(checkboxLabelled("Upload database backups").checked).toBe(true);
    expect(target.querySelector("#backup-upload-url").value).toBe(
      "https://cloud.example.com/s/backup1",
    );
    // A stored password is never sent to the browser, only that there is one.
    expect(target.querySelector("#backup-upload-password").value).toBe("");
    expect(
      target.querySelector('label[for="backup-upload-password"]').textContent,
    ).toContain("stored");
  });

  it("shows concise German settings text", async () => {
    setLanguage("de");
    component = mount(AdminBackups, { target });
    await settle();

    expect(target.textContent).toContain("Sicherungen in Nextcloud hochladen");
    expect(target.textContent).toContain("Tage zwischen zwei Sicherungen");
    expect(target.textContent).not.toContain("Backup-Container");
    // The timesheet upload has its own page.
    expect(target.textContent).not.toContain("Tag für den Upload (1-28)");
  });

  it("saves the backup fields and leaves the timesheet upload alone", async () => {
    component = mount(AdminBackups, { target });
    await settle();

    enter(target.querySelector("#backup-interval"), "7");
    await settle();
    buttonLabelled("Save").click();
    await settle();

    // Only what this page shows is sent. A field that is left out keeps its
    // stored value on the server, so the timesheet upload cannot be changed
    // from here by accident.
    expect(savedBody()).toEqual({
      backup_interval_days: 7,
      backup_upload_enabled: true,
      backup_upload_url: "https://cloud.example.com/s/backup1",
      backup_upload_password: undefined,
    });
    expect(toastMock).toHaveBeenCalledWith("Settings saved.", "ok");
  });

  it("sends a newly typed share password", async () => {
    component = mount(AdminBackups, { target });
    await settle();

    enter(target.querySelector("#backup-upload-password"), "new-secret");
    await settle();
    buttonLabelled("Save").click();
    await settle();

    expect(savedBody().backup_upload_password).toBe("new-secret");
  });

  it("can clear the stored share password", async () => {
    component = mount(AdminBackups, { target });
    await settle();

    checkboxLabelled("Clear stored password").click();
    await settle();
    buttonLabelled("Save").click();
    await settle();

    expect(savedBody().backup_upload_password).toBe("");
  });

  it("does not switch the upload on without a share link", async () => {
    mockState.settings = {
      ...mockState.settings,
      backup_upload_enabled: true,
      backup_upload_url: "",
    };
    component = mount(AdminBackups, { target });
    await settle();

    buttonLabelled("Save").click();
    await settle();

    expect(
      apiMock.mock.calls.some(
        ([path, opts]) =>
          path === "/settings/uploads" && opts?.method === "PUT",
      ),
    ).toBe(false);
    expect(toastMock).toHaveBeenCalledWith(
      "A Nextcloud share URL is required to enable database backup upload.",
      "error",
    );
  });

  it("locks the share fields while the upload is switched off", async () => {
    mockState.settings = {
      ...mockState.settings,
      backup_upload_enabled: false,
    };
    component = mount(AdminBackups, { target });
    await settle();

    expect(target.querySelector("#backup-upload-url").disabled).toBe(true);
    expect(target.querySelector("#backup-upload-password").disabled).toBe(true);

    checkboxLabelled("Upload database backups").click();
    await settle();

    expect(target.querySelector("#backup-upload-url").disabled).toBe(false);
    expect(target.querySelector("#backup-upload-password").disabled).toBe(
      false,
    );
  });

  it("sends nothing it cannot save while the upload is switched off", async () => {
    // The address is locked while the box is off. Sent along anyway, a bad one
    // would be refused and nothing on the page could be saved any more.
    mockState.settings = {
      ...mockState.settings,
      backup_upload_enabled: false,
      backup_upload_url: "not a share link",
    };
    component = mount(AdminBackups, { target });
    await settle();

    enter(target.querySelector("#backup-interval"), "3");
    await settle();
    buttonLabelled("Save").click();
    await settle();

    expect(savedBody()).toEqual({
      backup_interval_days: 3,
      backup_upload_enabled: false,
      backup_upload_url: undefined,
      backup_upload_password: undefined,
    });
  });

  it("refuses an unusable number of days instead of saving another one", async () => {
    // Anything that was no number used to be saved as 1.
    component = mount(AdminBackups, { target });
    await settle();

    for (const unusable of ["", "0", "366", "1.5"]) {
      toastMock.mockClear();
      enter(target.querySelector("#backup-interval"), unusable);
      await settle();
      buttonLabelled("Save").click();
      await settle();

      expect(toastMock, `"${unusable}"`).toHaveBeenCalledWith(
        "Days between backups: enter a whole number from 1 to 365.",
        "error",
      );
    }
    expect(apiMock.mock.calls.some(([, opts]) => opts?.method === "PUT")).toBe(
      false,
    );
  });

  it("cannot be saved when the stored settings did not load", async () => {
    // The empty form would otherwise replace what is stored.
    mockState.failLoad = true;
    component = mount(AdminBackups, { target });
    await settle();

    expect(buttonLabelled("Save").disabled).toBe(true);
    expect(buttonLabelled("Back up now").disabled).toBe(true);
    expect(toastMock).toHaveBeenCalledWith("Error", "error");
  });

  it("says that no backup has run yet", async () => {
    component = mount(AdminBackups, { target });
    await settle();

    expect(target.textContent).toContain("No backup has run yet.");
  });

  it("shows the more recent of the scheduled and the manual backup", async () => {
    mockState.settings = {
      ...mockState.settings,
      backup_last_success_at: "2026-03-01T02:00:00Z",
      backup_last_manual_at: "2026-03-04T09:30:00Z",
    };
    component = mount(AdminBackups, { target });
    await settle();

    expect(target.textContent).toContain("Last backup:");
    expect(target.textContent).not.toContain("No backup has run yet.");
    // 4 March, not 1 March — whatever the date format of the test machine.
    const note = [...target.querySelectorAll(".zf-form-note")].find((element) =>
      element.textContent.includes("Last backup:"),
    );
    expect(note.textContent).toMatch(/\b0?4\b/);
  });

  it("asks for a backup right away when Back up now is clicked", async () => {
    component = mount(AdminBackups, { target });
    await settle();

    buttonLabelled("Back up now").click();
    await settle();

    expect(
      apiMock.mock.calls.some(
        ([path, opts]) =>
          path === "/settings/uploads/backup/run-now" &&
          opts?.method === "POST",
      ),
    ).toBe(true);
    expect(toastMock).toHaveBeenCalledWith("Backup requested.", "ok");
  });

  it("explains its fields behind info buttons", async () => {
    component = mount(AdminBackups, { target });
    await settle();

    const labels = [
      ...target.querySelectorAll('button[aria-label^="Show explanation"]'),
    ].map((button) => button.getAttribute("aria-label"));
    expect(labels).toEqual([
      "Show explanation: Days between backups",
      "Show explanation: Back up now",
      "Show explanation: Upload database backups",
      "Show explanation: Nextcloud share link",
    ]);

    // How many backups are kept is an explanation, so it is not on the page
    // until somebody opens it.
    expect(target.textContent).not.toContain("10 newest backups");
    target
      .querySelector(
        'button[aria-label="Show explanation: Days between backups"]',
      )
      .click();
    await settle();
    expect(target.querySelector('[role="note"]').textContent).toContain(
      "The 10 newest backups stay on this server",
    );
  });
});
