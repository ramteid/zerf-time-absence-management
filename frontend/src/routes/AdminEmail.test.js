import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import AdminEmail from "./AdminEmail.svelte";
import { setLanguage } from "../i18n.js";

const mockState = vi.hoisted(() => ({
  settings: {
    smtp_enabled: true,
    smtp_host: "smtp.example.com",
    smtp_port: 587,
    smtp_username: "mailer",
    smtp_from: "noreply@example.com",
    smtp_encryption: "starttls",
    smtp_password_set: true,
    submission_reminders_enabled: true,
    approval_reminders_enabled: true,
    payroll_report_enabled: true,
  },
}));

const toastMock = vi.hoisted(() => vi.fn());

const apiMock = vi.hoisted(() =>
  vi.fn(async (path, opts = {}) => {
    if (path === "/settings" && (!opts.method || opts.method === "GET")) {
      return { ...mockState.settings };
    }
    if (path === "/settings/smtp" && opts.method === "PUT") {
      mockState.settings = {
        ...mockState.settings,
        ...opts.body,
        // Mirrors update_smtp_settings: the payroll report is delivered by
        // email only, so disabling SMTP disables it too.
        payroll_report_enabled: opts.body.smtp_enabled
          ? mockState.settings.payroll_report_enabled
          : false,
        smtp_password_set:
          opts.body.smtp_password !== undefined
            ? opts.body.smtp_password !== ""
            : mockState.settings.smtp_password_set,
      };
      return { ...mockState.settings };
    }
    if (path === "/settings/smtp/test" && opts.method === "POST") {
      return { ok: true };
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

describe("AdminEmail", () => {
  let component;
  let target;
  let originalSettings;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
    originalSettings = { ...mockState.settings };
    apiMock.mockClear();
    toastMock.mockClear();
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    mockState.settings = originalSettings;
    target.remove();
  });

  const submissionRemindersLabel = "Remind people of weeks not handed in";
  const approvalRemindersLabel = "Remind approvers of open requests";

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

  it("renders submission reminders checkbox as checked when setting is true", async () => {
    mockState.settings = {
      ...mockState.settings,
      submission_reminders_enabled: true,
    };
    component = mount(AdminEmail, { target });
    await settle();

    const remindersCheckbox = checkboxLabelled(submissionRemindersLabel);
    expect(remindersCheckbox).not.toBeNull();
    expect(remindersCheckbox.checked).toBe(true);
  });

  it("renders submission reminders checkbox as unchecked when setting is false", async () => {
    mockState.settings = {
      ...mockState.settings,
      submission_reminders_enabled: false,
    };
    component = mount(AdminEmail, { target });
    await settle();

    const remindersCheckbox = checkboxLabelled(submissionRemindersLabel);
    expect(remindersCheckbox).not.toBeNull();
    expect(remindersCheckbox.checked).toBe(false);
  });

  it("includes submission_reminders_enabled in the save body", async () => {
    mockState.settings = {
      ...mockState.settings,
      submission_reminders_enabled: true,
    };
    component = mount(AdminEmail, { target });
    await settle();

    const saveBtn = [...target.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === "Save",
    );
    expect(saveBtn).not.toBeNull();
    saveBtn.click();
    await settle();

    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings/smtp" && opts?.method === "PUT",
    );
    expect(saveCall).toBeTruthy();
    expect(saveCall[1].body.submission_reminders_enabled).toBe(true);
  });

  it("includes approval_reminders_enabled in the save body", async () => {
    mockState.settings = {
      ...mockState.settings,
      approval_reminders_enabled: true,
    };
    component = mount(AdminEmail, { target });
    await settle();

    const saveBtn = [...target.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === "Save",
    );
    expect(saveBtn).not.toBeNull();
    saveBtn.click();
    await settle();

    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings/smtp" && opts?.method === "PUT",
    );
    expect(saveCall).toBeTruthy();
    expect(saveCall[1].body.approval_reminders_enabled).toBe(true);
  });

  it("can clear a stored SMTP password", async () => {
    mockState.settings = { ...mockState.settings, smtp_password_set: true };
    component = mount(AdminEmail, { target });
    await settle();

    const clearCheckbox = [
      ...target.querySelectorAll('input[type="checkbox"]'),
    ].find((cb) =>
      cb.closest("label")?.textContent?.includes("Clear stored password"),
    );
    expect(clearCheckbox).not.toBeNull();
    clearCheckbox.click();

    const saveBtn = [...target.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === "Save",
    );
    saveBtn.click();
    await settle();

    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings/smtp" && opts?.method === "PUT",
    );
    expect(saveCall).toBeTruthy();
    expect(saveCall[1].body.smtp_password).toBe("");
  });

  // Switching email off silently stops the payroll report the tax office is
  // waiting for. The admin has to learn that here, not weeks later.
  it("says when disabling email switches the payroll report off", async () => {
    component = mount(AdminEmail, { target });
    await settle();

    target.querySelector('input[type="checkbox"]').click();
    await settle();

    const save = [...target.querySelectorAll("button")].find(
      (button) => button.textContent.trim() === "Save",
    );
    save.click();
    await settle();

    expect(toastMock).toHaveBeenCalledWith(
      "Automatic sending of the payroll report is now off.",
      "info",
    );
  });

  it("offers the reminders without email as well", async () => {
    // Reminders also appear in the app. Locked with email off, they went on
    // there and nobody could switch them off.
    mockState.settings = {
      ...mockState.settings,
      smtp_enabled: false,
      submission_reminders_enabled: true,
      approval_reminders_enabled: true,
    };
    component = mount(AdminEmail, { target });
    await settle();

    expect(checkboxLabelled(submissionRemindersLabel).disabled).toBe(false);
    expect(checkboxLabelled(approvalRemindersLabel).disabled).toBe(false);

    checkboxLabelled(submissionRemindersLabel).click();
    await settle();
    buttonLabelled("Save").click();
    await settle();

    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings/smtp" && opts?.method === "PUT",
    );
    expect(saveCall[1].body.smtp_enabled).toBe(false);
    expect(saveCall[1].body.submission_reminders_enabled).toBe(false);
    expect(saveCall[1].body.approval_reminders_enabled).toBe(true);
  });

  it("refuses an unusable port instead of saving another one", async () => {
    // Anything that was no number used to be saved as 587.
    component = mount(AdminEmail, { target });
    await settle();

    const port = target.querySelector("#smtp-port");
    for (const unusable of ["", "0", "65536"]) {
      toastMock.mockClear();
      port.value = unusable;
      port.dispatchEvent(new Event("input", { bubbles: true }));
      await settle();
      buttonLabelled("Save").click();
      await settle();

      expect(toastMock, `"${unusable}"`).toHaveBeenCalledWith(
        expect.stringContaining("enter a whole number from 1 to 65535."),
        "error",
      );
    }
    expect(apiMock.mock.calls.some(([, opts]) => opts?.method === "PUT")).toBe(
      false,
    );
  });

  it("cannot be saved when the stored settings did not load", async () => {
    // The empty form would otherwise replace the stored mail server.
    apiMock.mockRejectedValueOnce(new Error("Error"));
    component = mount(AdminEmail, { target });
    await settle();

    expect(buttonLabelled("Save").disabled).toBe(true);
    expect(buttonLabelled("Test Connection").disabled).toBe(true);
    expect(toastMock).toHaveBeenCalledWith("Error", "error");
  });

  it("saves a reminder that was switched off", async () => {
    mockState.settings = {
      ...mockState.settings,
      smtp_enabled: true,
      approval_reminders_enabled: true,
    };
    component = mount(AdminEmail, { target });
    await settle();

    checkboxLabelled(approvalRemindersLabel).click();
    await settle();
    buttonLabelled("Save").click();
    await settle();

    const saveCall = apiMock.mock.calls.find(
      ([path, opts]) => path === "/settings/smtp" && opts?.method === "PUT",
    );
    expect(saveCall[1].body.approval_reminders_enabled).toBe(false);
    expect(saveCall[1].body.submission_reminders_enabled).toBe(true);
  });

  // The connection is also tested quietly when the page opens. A test the
  // admin asked for has to answer out loud.
  it("reports the result of a connection test the admin started", async () => {
    mockState.settings = { ...mockState.settings, smtp_enabled: true };
    component = mount(AdminEmail, { target });
    await settle();
    expect(toastMock).not.toHaveBeenCalled();

    buttonLabelled("Test Connection").click();
    await settle();

    expect(toastMock).toHaveBeenCalledWith("SMTP connection successful.", "ok");
    expect(target.textContent).toContain("Connection OK");
  });

  it("explains the mail server fields behind an info button", async () => {
    component = mount(AdminEmail, { target });
    await settle();

    const infoButton = [...target.querySelectorAll("button")].find(
      (button) =>
        button.getAttribute("aria-label") === "Show explanation: Mail server",
    );
    expect(infoButton).toBeTruthy();
    expect(target.querySelector('[role="note"]')).toBeNull();

    infoButton.click();
    await settle();

    expect(target.querySelector('[role="note"]').textContent).toContain(
      "mailbox the app sends from",
    );
  });
});
