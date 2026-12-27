import { describe, expect, it } from "vitest";
import { preferredHome, resolveTargetPath } from "./routeTarget.js";

const admin = {
  id: 1,
  tracks_time: true,
  home: "/dashboard",
  permissions: {
    can_view_dashboard: true,
    can_view_reports: true,
    can_manage_settings: true,
  },
};
const employee = { id: 2, tracks_time: true, home: "/time", permissions: {} };

describe("resolveTargetPath", () => {
  it("shows no page while nobody is signed in", () => {
    expect(resolveTargetPath("/time", null)).toBeNull();
    expect(resolveTargetPath("/time", false)).toBeNull();
  });

  it("keeps an address the person may open", () => {
    expect(resolveTargetPath("/settings/general", admin)).toBe(
      "/settings/general",
    );
    expect(resolveTargetPath("/time", employee)).toBe("/time");
  });

  it("sends somebody without the right to a page home", () => {
    expect(resolveTargetPath("/settings/general", employee)).toBe("/time");
    expect(resolveTargetPath("/dashboard", employee)).toBe("/time");
    expect(resolveTargetPath("/time", { ...admin, tracks_time: false })).toBe(
      "/dashboard",
    );
  });

  it("opens the first settings page for /settings", () => {
    expect(resolveTargetPath("/settings", admin)).toBe("/settings/general");
    expect(resolveTargetPath("/settings", employee)).toBe("/time");
  });

  it("follows a page that moved", () => {
    expect(resolveTargetPath("/settings/upload", admin)).toBe(
      "/settings/backups",
    );
  });

  it("asks for the password first and for the settings second", () => {
    const newAdmin = {
      ...admin,
      must_change_password: true,
      must_configure_settings: true,
    };
    expect(resolveTargetPath("/time", newAdmin)).toBe("/account");
    expect(
      resolveTargetPath("/time", { ...newAdmin, must_change_password: false }),
    ).toBe("/settings/general");
  });

  it("leaves an unknown address to the not-found page", () => {
    expect(resolveTargetPath("/nowhere", employee)).toBe("/nowhere");
  });

  it("opens the person's own start page for /", () => {
    expect(resolveTargetPath("/", admin)).toBe("/dashboard");
    expect(resolveTargetPath("/", employee)).toBe("/time");
  });
});

describe("preferredHome", () => {
  it("falls back to the dashboard only when it is in the menu", () => {
    expect(preferredHome({ nav: [{ href: "/dashboard" }] })).toBe("/dashboard");
    expect(preferredHome({ nav: [] })).toBe("/time");
  });
});
