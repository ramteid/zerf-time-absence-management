import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import { get } from "svelte/store";
import AdminCategories from "./AdminCategories.svelte";
import { absenceCategories } from "../stores.js";
import { setLanguage } from "../i18n.js";

const apiMock = vi.hoisted(() => vi.fn());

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

async function waitForText(target, text, timeout = 5000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    if (target.textContent?.includes(text)) return;
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error(`Text not found: "${text}"`);
}

describe("AdminCategories", () => {
  let target;
  let component;
  let originalShowModal;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
    apiMock.mockReset();

    originalShowModal = HTMLDialogElement.prototype.showModal;
    HTMLDialogElement.prototype.showModal = function () {
      this.setAttribute("open", "");
    };
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
    HTMLDialogElement.prototype.showModal = originalShowModal;
  });

  it("renders the Time Categories heading", async () => {
    apiMock.mockResolvedValue([]);
    component = mount(AdminCategories, { target });
    await waitForText(target, "Time Categories");
  });

  it("renders a list of categories", async () => {
    apiMock.mockResolvedValue([
      { id: 1, name: "Core Duties", color: "#4f87c7", active: true },
      { id: 2, name: "Flextime", color: "#a8d8a8", active: true },
    ]);
    component = mount(AdminCategories, { target });
    await waitForText(target, "Core Duties");
    await waitForText(target, "Flextime");
  });

  it("renders inactive badge for inactive categories", async () => {
    apiMock.mockResolvedValue([
      { id: 3, name: "Old Category", color: "#ccc", active: false },
    ]);
    component = mount(AdminCategories, { target });
    await waitForText(target, "Inactive");
  });

  it("opens dialog when the Add button is clicked", async () => {
    // The button label was shortened to just "Add" to keep the row short
    // on mobile; the dialog title still reads "Add Category".
    apiMock.mockResolvedValue([]);
    component = mount(AdminCategories, { target });
    await waitForText(target, "Time Categories");

    // First "Add" button in the page is the Time Categories add button.
    const addBtn = [...target.querySelectorAll("button")].find((b) =>
      b.textContent.trim().includes("Add"),
    );
    expect(addBtn).not.toBeNull();
    addBtn.click();
    await settle();

    const dialog = target.querySelector("dialog");
    expect(dialog?.hasAttribute("open")).toBe(true);
  });

  it("opens dialog with category data when edit button is clicked", async () => {
    apiMock.mockResolvedValue([
      { id: 1, name: "Core Duties", color: "#4f87c7", active: true },
    ]);
    component = mount(AdminCategories, { target });
    await waitForText(target, "Core Duties");

    const editBtn = target.querySelector('button[aria-label="Edit"]');
    expect(editBtn).not.toBeNull();
    editBtn.click();
    await settle();

    const dialog = target.querySelector("dialog");
    expect(dialog?.hasAttribute("open")).toBe(true);
    // It is the dialog for changing this category, not the one for a new one.
    expect(dialog.textContent).toContain("Edit Category");
  });

  it("keeps the explanations of both lists behind info buttons", async () => {
    apiMock.mockResolvedValue([]);
    component = mount(AdminCategories, { target });
    await waitForText(target, "Time Categories");

    const infoButtons = [
      ...target.querySelectorAll('button[aria-label^="Show explanation"]'),
    ];
    expect(infoButtons.map((b) => b.getAttribute("aria-label"))).toEqual([
      "Show explanation: Time Categories",
      "Show explanation: Absence Categories",
    ]);
    expect(target.querySelector('[role="note"]')).toBeNull();

    infoButtons[0].click();
    await settle();
    expect(target.querySelector('[role="note"]').textContent).toContain(
      "working time is booked",
    );

    // Opening the second one closes the first.
    infoButtons[1].click();
    await settle();
    const notes = target.querySelectorAll('[role="note"]');
    expect(notes.length).toBe(1);
    expect(notes[0].textContent).toContain("kinds of absence");
  });

  it("hands a changed category to the pages where it is booked", async () => {
    // Those pages use the lists loaded when the app started. A new category
    // would otherwise be missing there until the browser page is reloaded.
    const bookable = [{ id: 9, name: "Special leave", color: "#0ea5e9" }];
    apiMock.mockImplementation(async (path, options) => {
      if (path === "/absence-categories/all") {
        return [{ ...bookable[0], active: true, cost_type: "none" }];
      }
      if (path === "/absence-categories") return bookable;
      if (path === "/absence-categories/9" && options?.method === "PUT") {
        return {};
      }
      return [];
    });
    absenceCategories.set([]);
    component = mount(AdminCategories, { target });
    await waitForText(target, "Special leave");

    target.querySelector('button[aria-label="Edit"]').click();
    await settle();
    [...target.querySelectorAll("dialog button")]
      .find((button) => button.textContent.trim() === "Save")
      .click();
    await settle();
    await settle();

    expect(get(absenceCategories)).toEqual(bookable);
  });
});
