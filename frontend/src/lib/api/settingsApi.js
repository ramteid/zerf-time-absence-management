import { api } from "../../api.js";

export function getPublicSettings() {
  return api("/settings/public");
}

export function getSettings() {
  return api("/settings");
}

export function updateUploadSettings(body) {
  return api("/settings/uploads", { method: "PUT", body });
}

export function runReportUploadNow() {
  return api("/settings/uploads/report/run-now", { method: "POST" });
}

// What to send for a password that is stored on the server and never shown:
// an empty string removes it, a typed value replaces it, and `undefined`
// (left out of the request) keeps it.
export function passwordPayload(typedPassword, clearStored) {
  if (clearStored) return "";
  return typedPassword || undefined;
}
