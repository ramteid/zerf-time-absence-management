import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount, unmount } from "svelte";
import EmptyState from "./EmptyState.svelte";
import LoadingState from "./LoadingState.svelte";
import FormField from "./FormField.svelte";
import PageHeader from "./PageHeader.svelte";
import InfoTip from "./InfoTip.svelte";
import CheckField from "./CheckField.svelte";
import FormSection from "./FormSection.svelte";
import StoredPasswordField from "./StoredPasswordField.svelte";
import { setLanguage } from "../../i18n.js";
import { passwordPayload } from "../api/settingsApi.js";

vi.mock("svelte", async () => {
  return await import("../../../node_modules/svelte/src/index-client.js");
});

async function settle() {
  await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
  await Promise.resolve();
}

describe("EmptyState", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  it("renders the text prop", async () => {
    component = mount(EmptyState, {
      target,
      props: { text: "No items found" },
    });
    await settle();
    expect(target.textContent).toContain("No items found");
  });

  it("renders slot content", async () => {
    component = mount(EmptyState, { target, props: { text: "" } });
    await settle();
    expect(target.querySelector(".empty-state")).not.toBeNull();
  });

  it("renders without icon when icon prop omitted", async () => {
    component = mount(EmptyState, { target, props: { text: "Empty" } });
    await settle();
    expect(target.textContent).toContain("Empty");
  });
});

describe("LoadingState", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  it("renders default text", async () => {
    component = mount(LoadingState, { target });
    await settle();
    expect(target.textContent).toContain("Loading...");
  });

  it("renders custom text", async () => {
    component = mount(LoadingState, {
      target,
      props: { text: "Please wait..." },
    });
    await settle();
    expect(target.textContent).toContain("Please wait...");
  });
});

describe("FormField", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  it("renders label when provided", async () => {
    component = mount(FormField, {
      target,
      props: { label: "Email", forId: "email" },
    });
    await settle();
    const label = target.querySelector("label");
    expect(label).not.toBeNull();
    expect(label.textContent).toContain("Email");
    expect(label.getAttribute("for")).toBe("email");
  });

  it("omits label element when label is empty", async () => {
    component = mount(FormField, { target, props: { label: "" } });
    await settle();
    expect(target.querySelector("label")).toBeNull();
  });

  it("adds a muted hint to the label", async () => {
    component = mount(FormField, {
      target,
      props: { label: "Password", forId: "pw", hint: "optional" },
    });
    await settle();
    expect(target.querySelector("label").textContent).toContain("(optional)");
  });

  it("puts the explanation behind an info button named after the field", async () => {
    setLanguage("en");
    component = mount(FormField, {
      target,
      props: { label: "Send day", forId: "day", info: "When it goes out." },
    });
    await settle();
    const button = target.querySelector("button");
    expect(button.getAttribute("aria-label")).toBe(
      "Show explanation: Send day",
    );
    // Not inside the label: asking for the explanation must not focus or
    // toggle the field.
    expect(target.querySelector("label").contains(button)).toBe(false);
    expect(target.textContent).not.toContain("When it goes out.");
  });

  it("names a group of controls when no single control is given", async () => {
    component = mount(FormField, { target, props: { label: "Content" } });
    await settle();
    const group = target.querySelector('[role="group"]');
    expect(group).not.toBeNull();
    const caption = document.getElementById(
      group.getAttribute("aria-labelledby"),
    );
    expect(caption.textContent.trim()).toBe("Content");
    expect(target.querySelector("label")).toBeNull();
  });

  it("is no group when its label points at one control", async () => {
    component = mount(FormField, {
      target,
      props: { label: "Email", forId: "email" },
    });
    await settle();
    expect(target.querySelector('[role="group"]')).toBeNull();
  });
});

describe("InfoTip", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  function popup() {
    return target.querySelector('[role="note"]');
  }

  it("keeps the explanation hidden until its button is clicked", async () => {
    component = mount(InfoTip, {
      target,
      props: { text: "Counts every day.", label: "Deadline" },
    });
    await settle();

    const button = target.querySelector("button");
    expect(button.getAttribute("type")).toBe("button");
    expect(button.getAttribute("aria-expanded")).toBe("false");
    expect(popup()).toBeNull();

    button.click();
    await settle();

    expect(popup().textContent.trim()).toBe("Counts every day.");
    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(button.getAttribute("aria-controls")).toBe(popup().id);
  });

  it("closes on a second click", async () => {
    component = mount(InfoTip, { target, props: { text: "Hello" } });
    await settle();
    const button = target.querySelector("button");

    button.click();
    await settle();
    button.click();
    await settle();

    expect(popup()).toBeNull();
  });

  it("closes on a click anywhere else, but not on a click inside", async () => {
    component = mount(InfoTip, { target, props: { text: "Hello" } });
    await settle();
    target.querySelector("button").click();
    await settle();

    // Selecting the text of the explanation must not close it.
    popup().click();
    await settle();
    expect(popup()).not.toBeNull();

    document.body.click();
    await settle();
    expect(popup()).toBeNull();
  });

  it("closes on Escape and keeps the key from reaching a dialog", async () => {
    component = mount(InfoTip, { target, props: { text: "Hello" } });
    await settle();
    const button = target.querySelector("button");
    button.click();
    await settle();

    // A dialog around the button would close on this key and lose what was
    // typed. The first Escape only closes the explanation.
    const reachedThePage = vi.fn();
    document.body.addEventListener("keydown", reachedThePage);
    const escape = new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    });
    button.dispatchEvent(escape);
    await settle();
    document.body.removeEventListener("keydown", reachedThePage);

    expect(popup()).toBeNull();
    expect(escape.defaultPrevented).toBe(true);
    expect(reachedThePage).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(button);
  });

  it("leaves Escape alone while it is closed", async () => {
    component = mount(InfoTip, { target, props: { text: "Hello" } });
    await settle();

    const escape = new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    });
    target.querySelector("button").dispatchEvent(escape);
    await settle();

    expect(escape.defaultPrevented).toBe(false);
  });

  it("closes when the page is scrolled", async () => {
    component = mount(InfoTip, { target, props: { text: "Hello" } });
    await settle();
    target.querySelector("button").click();
    await settle();

    // A scroll reported in the instant of opening is the page coming to rest
    // (or moving the tapped button into view) and must not close it again.
    target.dispatchEvent(new Event("scroll"));
    await settle();
    expect(popup()).not.toBeNull();

    // The popup is placed once from where its button is on screen; a later
    // scroll would leave it hanging in the wrong place.
    await new Promise((resolve) => setTimeout(resolve, 300));
    target.dispatchEvent(new Event("scroll"));
    await settle();
    expect(popup()).toBeNull();
  });

  it("names its button without a label too", async () => {
    component = mount(InfoTip, { target, props: { text: "Hello" } });
    await settle();
    expect(target.querySelector("button").getAttribute("aria-label")).toBe(
      "Show explanation",
    );
  });
});

describe("CheckField", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  it("ties the caption to its checkbox", async () => {
    component = mount(CheckField, {
      target,
      props: { label: "Send emails", checked: true },
    });
    await settle();

    const label = target.querySelector("label");
    const box = label.querySelector('input[type="checkbox"]');
    expect(label.textContent.trim()).toBe("Send emails");
    expect(box.checked).toBe(true);
  });

  it("shows an unset value as not ticked", async () => {
    // While a page is still loading its data the bound value is undefined.
    component = mount(CheckField, { target, props: { label: "Send emails" } });
    await settle();
    expect(target.querySelector("input").checked).toBe(false);
  });

  it("announces the new state when the box is clicked", async () => {
    const onChange = vi.fn();
    component = mount(CheckField, {
      target,
      props: { label: "Send emails", checked: false },
      events: { change: (event) => onChange(event.detail) },
    });
    await settle();

    target.querySelector("input").click();
    await settle();
    target.querySelector("input").click();
    await settle();

    expect(onChange.mock.calls).toEqual([[true], [false]]);
  });

  it("can be switched off", async () => {
    component = mount(CheckField, {
      target,
      props: { label: "Send emails", disabled: true },
    });
    await settle();
    expect(target.querySelector("input").disabled).toBe(true);
  });

  it("keeps the info button out of the label, so it never ticks the box", async () => {
    component = mount(CheckField, {
      target,
      props: { label: "Send emails", info: "What it does.", checked: false },
    });
    await settle();

    const button = target.querySelector("button");
    expect(button.getAttribute("aria-label")).toBe(
      "Show explanation: Send emails",
    );
    expect(target.querySelector("label").contains(button)).toBe(false);

    button.click();
    await settle();
    expect(target.querySelector("input").checked).toBe(false);
    expect(target.querySelector('[role="note"]').textContent.trim()).toBe(
      "What it does.",
    );
  });
});

describe("FormSection", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  it("is a section with a second-level heading", async () => {
    component = mount(FormSection, { target, props: { title: "Breaks" } });
    await settle();

    const section = target.querySelector("section");
    expect(section).not.toBeNull();
    expect(section.querySelector("h2").textContent).toBe("Breaks");
    // No explanation given, so no info button either.
    expect(section.querySelector("button")).toBeNull();
  });

  it("names its info button after the heading", async () => {
    component = mount(FormSection, {
      target,
      props: { title: "Mail server", info: "Where mail goes out." },
    });
    await settle();
    expect(target.querySelector("button").getAttribute("aria-label")).toBe(
      "Show explanation: Mail server",
    );
  });

  it("marks a section that holds a list", async () => {
    component = mount(FormSection, {
      target,
      props: { title: "Active users", flush: true },
    });
    await settle();
    expect(
      target.querySelector("section").classList.contains("form-section-flush"),
    ).toBe(true);
  });
});

describe("StoredPasswordField", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
    setLanguage("en");
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  function clearBox() {
    return target.querySelector('input[type="checkbox"]');
  }

  it("never shows a stored password, only that there is one", async () => {
    component = mount(StoredPasswordField, {
      target,
      props: { id: "pw", label: "Password", stored: true },
    });
    await settle();

    const input = target.querySelector("#pw");
    expect(input.type).toBe("password");
    expect(input.value).toBe("");
    expect(target.querySelector('label[for="pw"]').textContent).toContain(
      "(stored)",
    );
    expect(clearBox()).not.toBeNull();
  });

  it("offers nothing to clear while no password is stored", async () => {
    component = mount(StoredPasswordField, {
      target,
      props: { id: "pw", label: "Password", stored: false, optional: true },
    });
    await settle();

    expect(clearBox()).toBeNull();
    expect(target.querySelector('label[for="pw"]').textContent).toContain(
      "(optional)",
    );
  });

  it("does not offer clearing while a new password is typed", async () => {
    component = mount(StoredPasswordField, {
      target,
      props: { id: "pw", label: "Password", stored: true },
    });
    await settle();

    clearBox().click();
    await settle();
    expect(clearBox().checked).toBe(true);

    // Typing a new password means "replace", so "clear" is taken back.
    const input = target.querySelector("#pw");
    input.value = "new-secret";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();

    expect(clearBox().checked).toBe(false);
    expect(clearBox().disabled).toBe(true);
  });
});

describe("passwordPayload", () => {
  it("keeps the stored password when nothing was typed", () => {
    expect(passwordPayload("", false)).toBeUndefined();
  });

  it("replaces it with what was typed", () => {
    expect(passwordPayload("new-secret", false)).toBe("new-secret");
  });

  it("removes it when clearing was ticked", () => {
    expect(passwordPayload("", true)).toBe("");
  });
});

describe("PageHeader", () => {
  let target;
  let component;

  beforeEach(() => {
    target = document.createElement("div");
    document.body.appendChild(target);
  });

  afterEach(() => {
    if (component) {
      unmount(component);
      component = null;
    }
    target.remove();
  });

  it("renders title", async () => {
    component = mount(PageHeader, { target, props: { title: "Dashboard" } });
    await settle();
    expect(target.querySelector("h1").textContent).toContain("Dashboard");
  });

  it("renders subtitle when provided", async () => {
    component = mount(PageHeader, {
      target,
      props: { title: "Test", subtitle: "Sub-title text" },
    });
    await settle();
    expect(target.querySelector(".top-bar-subtitle").textContent).toContain(
      "Sub-title text",
    );
  });

  it("omits subtitle element when subtitle is empty", async () => {
    component = mount(PageHeader, {
      target,
      props: { title: "Test", subtitle: "" },
    });
    await settle();
    expect(target.querySelector(".top-bar-subtitle")).toBeNull();
  });
});
