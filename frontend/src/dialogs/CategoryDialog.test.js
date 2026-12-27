import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import CategoryDialog from "./CategoryDialog.svelte";
import { setLanguage } from "../i18n.js";

const mockState = vi.hoisted(() => ({
  requests: [],
  usersGate: Promise.resolve(),
  failUsersPutOnce: false,
  failUsersLoad: false,
  extraUsers: [],
}));

function requestFor(path, method) {
  return mockState.requests.find(
    (r) =>
      r.path === path && (!method || (r.options?.method || "GET") === method),
  );
}

async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 0));
  await Promise.resolve();
  await Promise.resolve();
}

vi.mock("svelte", async () => {
  return await import("../../node_modules/svelte/src/index-client.js");
});

vi.mock("../api.js", () => ({
  api: vi.fn(async (path, options) => {
    mockState.requests.push({ path, options });
    if (path === "/categories/42/users" && options?.method === "PUT") {
      if (mockState.failUsersPutOnce) {
        mockState.failUsersPutOnce = false;
        throw new Error("Network error");
      }
      return { ok: true };
    }
    if (path === "/users") {
      await mockState.usersGate;
      if (mockState.failUsersLoad) throw new Error("Network error");
      return [
        { id: 1, first_name: "Ada", last_name: "Lovelace" },
        { id: 2, first_name: "Grace", last_name: "Hopper" },
        ...mockState.extraUsers,
      ];
    }
    if (path.endsWith("/users")) {
      // Person 99 has access but no row in the list, e.g. because they were
      // archived.
      return [1, 99];
    }
    if (path === "/categories" && options?.method === "POST") {
      return { id: 42, ...options.body };
    }
    return { ok: true };
  }),
}));

describe("CategoryDialog", () => {
  let target;
  let component;
  let originalShowModal;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    originalShowModal = HTMLDialogElement.prototype.showModal;
    HTMLDialogElement.prototype.showModal = function showModal() {
      this.setAttribute("open", "open");
    };
    setLanguage("en");
    mockState.requests = [];
    mockState.usersGate = Promise.resolve();
    mockState.failUsersPutOnce = false;
    mockState.failUsersLoad = false;
    mockState.extraUsers = [];
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    HTMLDialogElement.prototype.showModal = originalShowModal;
    target.remove();
  });

  it("sends counts_as_work when saving an edited category", async () => {
    const onClose = vi.fn();
    component = mount(CategoryDialog, {
      target,
      props: {
        template: {
          id: 17,
          name: "Flextime Reduction",
          counts_as_work: false,
          color: "#6D4C41",
          sort_order: 7,
          description: "",
        },
        onClose,
      },
    });

    await settle();

    const dialog = target.querySelector("dialog");
    expect(dialog).not.toBeNull();
    expect(dialog.hasAttribute("open")).toBe(true);

    target.querySelector("button.zf-btn.zf-btn-primary").click();
    await settle();

    const updateRequest = requestFor("/categories/17");
    expect(updateRequest).toBeDefined();
    expect(updateRequest.options.body).toMatchObject({
      name: "Flextime Reduction",
      color: "#6D4C41",
      sort_order: 7,
      description: null,
      counts_as_work: false,
    });
  });

  it("loads and renders the per-employee access table when editing", async () => {
    const onClose = vi.fn();
    component = mount(CategoryDialog, {
      target,
      props: {
        template: { id: 17, name: "Flextime Reduction", color: "#6D4C41" },
        onClose,
      },
    });

    await settle();

    expect(requestFor("/users")).toBeDefined();
    expect(requestFor("/categories/17/users")).toBeDefined();
    const rows = target.querySelectorAll("table tbody tr");
    expect(rows.length).toBe(2);
  });

  function mountExisting(onClose = vi.fn()) {
    component = mount(CategoryDialog, {
      target,
      props: {
        template: { id: 17, name: "Flextime Reduction", color: "#6D4C41" },
        onClose,
      },
    });
    return onClose;
  }

  function accessCheckbox(userId) {
    return target.querySelector(
      `table tbody input[type=checkbox][value="${userId}"]`,
    );
  }

  it("saves the changed user ids to the category users endpoint", async () => {
    mountExisting();
    await settle();

    expect(accessCheckbox(1).checked).toBe(true);
    expect(accessCheckbox(2).checked).toBe(false);
    accessCheckbox(2).click();
    await settle();
    target.querySelector("button.zf-btn.zf-btn-primary").click();
    await settle();

    const usersRequest = requestFor("/categories/17/users", "PUT");
    expect(usersRequest).toBeDefined();
    expect([...usersRequest.options.body.user_ids].sort()).toEqual([1, 2]);
  });

  it("leaves access alone when nobody was ticked or unticked", async () => {
    // Sending the untouched list back could undo what another admin saved
    // while this dialog was open.
    const onClose = mountExisting();
    await settle();

    target.querySelector("button.zf-btn.zf-btn-primary").click();
    await settle();

    expect(requestFor("/categories/17", "PUT")).toBeDefined();
    expect(requestFor("/categories/17/users", "PUT")).toBeUndefined();
    expect(onClose).toHaveBeenCalledWith(true);
  });

  it("keeps everybody's access when the employee list cannot be loaded", async () => {
    // The list used to count as empty, so saving took the category away from
    // every employee.
    mockState.failUsersLoad = true;
    const onClose = mountExisting();
    await settle();

    expect(target.textContent).toContain(
      "Could not load the list of employees.",
    );
    target.querySelector("button.zf-btn.zf-btn-primary").click();
    await settle();

    expect(requestFor("/categories/17", "PUT")).toBeDefined();
    expect(requestFor("/categories/17/users", "PUT")).toBeUndefined();
    expect(onClose).toHaveBeenCalledWith(true);
  });

  it("keeps everybody's access when Save is clicked before the list arrived", async () => {
    let releaseUsers;
    mockState.usersGate = new Promise((resolve) => {
      releaseUsers = resolve;
    });
    mountExisting();

    target.querySelector("button.zf-btn.zf-btn-primary").click();
    await settle();
    releaseUsers();
    await settle();

    expect(requestFor("/categories/17", "PUT")).toBeDefined();
    expect(requestFor("/categories/17/users", "PUT")).toBeUndefined();
  });

  it("loads and renders the per-employee access table when creating a new category, pre-selecting everyone", async () => {
    const onClose = vi.fn();
    component = mount(CategoryDialog, {
      target,
      props: { template: {}, onClose },
    });

    await settle();

    expect(requestFor("/users")).toBeDefined();
    const rows = target.querySelectorAll("table tbody tr");
    expect(rows.length).toBe(2);
    const checkboxes = target.querySelectorAll(
      "table tbody input[type=checkbox]",
    );
    expect([...checkboxes].every((cb) => cb.checked)).toBe(true);
  });

  it("saves the selected user ids to the newly created category's users endpoint", async () => {
    const onClose = vi.fn();
    component = mount(CategoryDialog, {
      target,
      props: { template: {}, onClose },
    });

    await settle();

    const checkboxes = target.querySelectorAll(
      "table tbody input[type=checkbox]",
    );
    checkboxes[0].click();
    await settle();

    target.querySelector("button.zf-btn.zf-btn-primary").click();
    await settle();

    const createRequest = requestFor("/categories", "POST");
    expect(createRequest).toBeDefined();

    const usersRequest = requestFor("/categories/42/users", "PUT");
    expect(usersRequest).toBeDefined();
    expect(usersRequest.options.body).toEqual({ user_ids: [1] });
  });

  it("does not call the users endpoint when creating a category with everyone left selected", async () => {
    const onClose = vi.fn();
    component = mount(CategoryDialog, {
      target,
      props: { template: {}, onClose },
    });

    await settle();

    target.querySelector("button.zf-btn.zf-btn-primary").click();
    await settle();

    expect(requestFor("/categories", "POST")).toBeDefined();
    expect(requestFor("/categories/42/users", "PUT")).toBeUndefined();
  });

  it("does not wipe access when Save is clicked before the employee list finishes loading", async () => {
    let releaseUsers;
    mockState.usersGate = new Promise((resolve) => {
      releaseUsers = resolve;
    });
    const onClose = vi.fn();
    component = mount(CategoryDialog, {
      target,
      props: { template: {}, onClose },
    });

    // Click Save immediately, before onMount's /users fetch resolves.
    target.querySelector("button.zf-btn.zf-btn-primary").click();
    await settle();

    releaseUsers();
    await settle();

    expect(requestFor("/categories", "POST")).toBeDefined();
    expect(requestFor("/categories/42/users", "PUT")).toBeUndefined();
  });

  it("does not create a duplicate category when retrying save after the users endpoint fails", async () => {
    const onClose = vi.fn();
    component = mount(CategoryDialog, {
      target,
      props: { template: {}, onClose },
    });

    await settle();

    const checkboxes = target.querySelectorAll(
      "table tbody input[type=checkbox]",
    );
    checkboxes[0].click();
    await settle();

    mockState.failUsersPutOnce = true;
    const saveButton = target.querySelector("button.zf-btn.zf-btn-primary");

    saveButton.click();
    await settle();

    expect(onClose).not.toHaveBeenCalled();
    expect(
      mockState.requests.filter(
        (r) => r.path === "/categories" && r.options?.method === "POST",
      ),
    ).toHaveLength(1);

    saveButton.click();
    await settle();

    expect(
      mockState.requests.filter(
        (r) => r.path === "/categories" && r.options?.method === "POST",
      ),
    ).toHaveLength(1);
    expect(
      mockState.requests.filter(
        (r) => r.path === "/categories/42/users" && r.options?.method === "PUT",
      ),
    ).toHaveLength(2);
  });

  it("persists field edits made between a failed users-PUT and the retry", async () => {
    const onClose = vi.fn();
    component = mount(CategoryDialog, {
      target,
      props: { template: {}, onClose },
    });

    await settle();

    mockState.failUsersPutOnce = true;
    const saveButton = target.querySelector("button.zf-btn.zf-btn-primary");
    const checkboxes = target.querySelectorAll(
      "table tbody input[type=checkbox]",
    );
    checkboxes[0].click();
    await settle();

    saveButton.click();
    await settle();

    // Edit the name after the first (failed) attempt already created the
    // category server-side.
    const nameInput = target.querySelector("#cat-name");
    nameInput.value = "Renamed after failure";
    nameInput.dispatchEvent(new Event("input"));
    await settle();

    saveButton.click();
    await settle();

    const fieldUpdate = requestFor("/categories/42");
    expect(fieldUpdate).toBeDefined();
    expect(fieldUpdate.options.body).toMatchObject({
      name: "Renamed after failure",
    });
  });

  it("does not create a duplicate category when Save is double-clicked before the first request resolves", async () => {
    const onClose = vi.fn();
    component = mount(CategoryDialog, {
      target,
      props: { template: {}, onClose },
    });

    await settle();

    const saveButton = target.querySelector("button.zf-btn.zf-btn-primary");
    saveButton.click();
    saveButton.click();
    await settle();

    expect(
      mockState.requests.filter(
        (r) => r.path === "/categories" && r.options?.method === "POST",
      ),
    ).toHaveLength(1);
  });

  it("ticks for a new category only the people the server gives it to", async () => {
    // The server leaves out people who track no time. A ticked box for one of
    // them promised access that was never granted, because an untouched list is
    // not sent.
    mockState.extraUsers = [
      { id: 3, first_name: "Alan", last_name: "Admin", tracks_time: false },
    ];
    component = mount(CategoryDialog, {
      target,
      props: { template: {}, onClose: vi.fn() },
    });
    await settle();

    expect(accessCheckbox(1).checked).toBe(true);
    expect(accessCheckbox(3).checked).toBe(false);
    accessCheckbox(3).click();
    await settle();
    target.querySelector("button.zf-btn.zf-btn-primary").click();
    await settle();

    const usersRequest = requestFor("/categories/42/users", "PUT");
    expect([...usersRequest.options.body.user_ids].sort()).toEqual([1, 2, 3]);
  });

  it("reports the created category when the dialog is cancelled after half a save", async () => {
    // The category exists by then, so the list behind the dialog must show it.
    mockState.failUsersPutOnce = true;
    const onClose = vi.fn();
    component = mount(CategoryDialog, {
      target,
      props: { template: {}, onClose },
    });
    await settle();
    accessCheckbox(2).click();
    await settle();
    target.querySelector("button.zf-btn.zf-btn-primary").click();
    await settle();
    expect(onClose).not.toHaveBeenCalled();

    [...target.querySelectorAll("button")]
      .find((button) => button.textContent.trim() === "Cancel")
      .click();
    await settle();

    expect(onClose).toHaveBeenCalledWith(true);
  });
});
