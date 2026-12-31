/** The inspection profiles' pure rules: validation, profile resolution, and the
 * profile's effect on reported problems, without the panel or the backend. */
import { expect, test } from "nsh/test";
import {
  applyProfile,
  applyProfileMixed,
  diagnosticInspection,
  effectiveProfileId,
  levelSeverity,
  listProfiles,
  patchOverride,
  profileExists,
  profileLocation,
  validateInspections,
  type InspectionSettingsValid,
  type ProfileOverrides,
} from "./inspectionProfiles";

const empty: InspectionSettingsValid = validateInspections({});

test("validateInspections reads the settings shape and drops what does not fit", () => {
  const s = validateInspections({
    profile: "ide:strict",
    default: { "lsp:eslint": { severity: "error" } },
    project: { "builtin:build": { enabled: false } },
    ideProfiles: { strict: { name: "Strict", overrides: { "lsp:ruff": { enabled: false } } } },
  });
  expect(s.profile).toBe("ide:strict");
  expect(s.default["lsp:eslint"]?.severity).toBe("error");
  expect(s.project["builtin:build"]?.enabled).toBe(false);
  expect(s.ideProfiles.strict?.overrides["lsp:ruff"]?.enabled).toBe(false);
  // Unknown keys and wrong shapes fall away.
  const junk = validateInspections({ profile: 7, default: "no", ideProfiles: { x: { name: 1 } } });
  expect(junk.profile).toBe("default");
  expect(junk.default).toEqual({});
  // A profile entry with an invalid name keeps its key with the name defaulted.
  expect(junk.ideProfiles.x?.name).toBe("x");
});

test("profileLocation and effectiveProfileId follow the reference's levels", () => {
  expect(profileLocation("default")).toEqual({ level: "ide", key: null });
  expect(profileLocation("project")).toEqual({ level: "project", key: null });
  expect(profileLocation("ide:strict")).toEqual({ level: "ide", key: "strict" });
  expect(profileLocation("project:mine")).toEqual({ level: "project", key: "mine" });
  expect(effectiveProfileId(empty, true)).toBe("default");
  const strict = validateInspections({ profile: "ide:strict", ideProfiles: { strict: { name: "Strict" } } });
  expect(effectiveProfileId(strict, true)).toBe("ide:strict");
  // A profile that does not exist falls back to default.
  expect(effectiveProfileId(validateInspections({ profile: "ide:gone" }), true)).toBe("default");
  expect(profileExists(empty, "project", false)).toBe(false);
});

test("listProfiles puts the project's profiles first, then default and the ide's", () => {
  const s = validateInspections({
    ideProfiles: { strict: { name: "Strict" } },
    projectProfiles: { mine: { name: "Mine" } },
  });
  const ids = listProfiles(s, true).map((p) => p.id);
  expect(ids).toEqual(["project", "project:mine", "default", "ide:strict"]);
  // Without a project the project-level ones are not offered.
  expect(listProfiles(s, false).map((p) => p.id)).toEqual(["default", "ide:strict"]);
});

test("levelSeverity maps the reference's levels to editor severities", () => {
  expect(levelSeverity("error")).toBe("error");
  expect(levelSeverity("warning")).toBe("warning");
  expect(levelSeverity("weakWarning")).toBe("info");
  expect(levelSeverity("serverProblem")).toBe("warning");
  expect(levelSeverity("typo")).toBe("info");
  expect(levelSeverity("none")).toBe("hint");
});

test("diagnosticInspection keys a builtin producer, and a code refines an lsp one", () => {
  expect(diagnosticInspection("rust-analyzer", { code: null })).toEqual({
    id: "lsp:rust-analyzer",
    name: "rust-analyzer",
  });
  expect(diagnosticInspection("rust-analyzer", { code: "E0432" })).toEqual({
    id: "lsp:rust-analyzer:E0432",
    name: "rust-analyzer E0432",
  });
  const conflict = diagnosticInspection("merge-conflict-markers", { code: null })!;
  expect(conflict.id).toBe("builtin:merge-conflict-markers");
  expect(conflict.name).toBe("Unresolved merge conflict markers");
});

test("patchOverride applies a patch and drops entries it empties", () => {
  const start: ProfileOverrides = { "lsp:eslint": { severity: "warning" } };
  const patched = patchOverride(start, "lsp:eslint", (o) => ({ ...o, severity: "error" }));
  expect(patched["lsp:eslint"]?.severity).toBe("error");
  // Clearing both fields removes the entry.
  const cleared = patchOverride(patched, "lsp:eslint", () => ({ enabled: undefined, severity: undefined }));
  expect(cleared).toEqual({});
});

test("applyProfile hides a disabled inspection and remaps severities", () => {
  const items = [
    { severity: "warning" as const, code: null, message: "a" },
    { severity: "info" as const, code: null, message: "b" },
  ];
  // Off: the producer's problems disappear.
  const off = applyProfile({ "lsp:eslint": { enabled: false } }, "eslint", items);
  expect(off).toEqual([]);
  // A level remaps the severity of what stays.
  const remapped = applyProfile({ "lsp:eslint": { severity: "error" as const } }, "eslint", items);
  expect(remapped.map((d) => d.severity)).toEqual(["error", "error"]);
  // No overrides: everything as reported.
  expect(applyProfile({}, "eslint", items)).toEqual(items);
});

test("applyProfile respects a code's own override over the producer's", () => {
  const items = [
    { severity: "warning" as const, code: "UP045", message: "a" },
    { severity: "warning" as const, code: null, message: "b" },
  ];
  const profile = { "lsp:ruff:UP045": { enabled: false } };
  const out = applyProfile(profile, "ruff", items);
  expect(out.map((d) => d.message)).toEqual(["b"]);
});

test("applyProfile turns off a default-disabled builtin without an override", () => {
  const items = [{ severity: "warning" as const, code: null, message: "a" }];
  // java:missing-serial-version is defaultEnabled: false in the reference.
  expect(applyProfile({}, "jdt-serial-version", items)).toEqual([]);
  const on = applyProfile({ "java:missing-serial-version": { enabled: true } }, "jdt-serial-version", items);
  expect(on.length).toBe(1);
});

test("applyProfileMixed groups by producer before applying the profile", () => {
  const items = [
    { severity: "warning" as const, source: "ruff", code: null, message: "a" },
    { severity: "error" as const, source: "eslint", code: null, message: "b" },
  ];
  const out = applyProfileMixed({ "lsp:eslint": { enabled: false } }, items);
  expect(out.map((d) => d.message)).toEqual(["a"]);
});
