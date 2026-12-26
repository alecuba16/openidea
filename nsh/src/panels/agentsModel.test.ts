/** The pure half of the agents panel: option mapping and reply shaping. */
import { expect, test } from "nsh/test";
import {
  answersComplete,
  formComplete,
  formReply,
  modelConfig,
  modelOptionOf,
  permissionDetails,
  permissionOption,
  permissionResult,
  questionReply,
  type ConfigOption,
  type PermissionEntry,
} from "./agentsModel";

const option = (id: string, name: string, kind: string) => ({ id, name, kind });

const entry = (over: Partial<PermissionEntry> = {}): PermissionEntry => ({
  type: "permission",
  id: 1,
  title: "Run command",
  command: null,
  options: [],
  questions: [],
  form: null,
  urlElicitation: null,
  chosen: null,
  ...over,
});

test("permissionOption renames only the kinds the backend defines, keeping the id", () => {
  expect(permissionOption(option("proceed", "Allow", "allow_once"), true)).toEqual({
    label: "Allow Once",
    variant: "primary",
  });
  expect(permissionOption(option("always", "Approve forever", "allow_always"), true).label).toBe("Always Allow");
  expect(permissionOption(option("always", "Allow for this session", "allow_always"), true).label).toBe(
    "Allow for This Session",
  );
  expect(permissionOption(option("no", "Deny", "reject_once"), true).label).toBe("Decline");
  expect(permissionOption(option("stop", "Decline and Stop", "reject_once"), false).label).toBe("Decline and Stop");
  expect(permissionOption(option("cancel", "Cancel", "reject_once"), false).variant).toBe("ghost");
  // An option the naming rules do not know keeps the agent's own words.
  expect(permissionOption(option("trust", "Trust this project", "allow_once"), false).label).toBe("Trust this project");
});

test("permissionDetails names a command from the structured input only", () => {
  const command = entry({ command: "cargo test", title: "May I run the tests?" });
  expect(permissionDetails(command, "Codex")).toEqual({
    title: "Codex wants to run a command",
    command: "cargo test",
    detail: "cargo test",
  });
  const titled = entry({ title: "Read ~/.ssh/config" });
  expect(permissionDetails(titled, "Codex").title).toBe("Allow tool call?");
  expect(permissionDetails(titled, "Codex").detail).toBe("Read ~/.ssh/config");
  const trust = entry({ options: [option("codex-trust-project", "Yes", "allow_once")] });
  expect(permissionDetails(trust, "Codex").title).toBe("Trust Project in Codex");
});

test("permissionResult records the chosen kind, and cancelled or skipped requests", () => {
  const opts = [option("once", "Allow", "allow_once"), option("never", "Deny", "reject_always")];
  expect(permissionResult(entry({ options: opts, chosen: "Allow" }))).toEqual({
    label: "Allowed once",
    allowed: true,
  });
  expect(permissionResult(entry({ options: opts, chosen: "Deny" }))).toEqual({
    label: "Always declined",
    allowed: false,
  });
  expect(permissionResult(entry({ chosen: "Cancelled" }))).toEqual({ label: "Cancelled", allowed: false });
  expect(permissionResult(entry({ chosen: "Skipped" }))).toEqual({ label: "Skipped", allowed: false });
  // A request with no options records whatever the backend wrote.
  expect(permissionResult(entry({ chosen: "Denied by policy" })).label).toBe("Denied by policy");
});

test("questionReply keys the answers by answer key or wording", () => {
  const questions = [
    { question: "Which database?", answerKey: "q1", multiSelect: false, options: [{ label: "Postgres" }] },
    { question: "Anything else?", multiSelect: false, options: [] },
  ];
  const reply = JSON.parse(
    questionReply(questions, [
      { picked: ["Postgres"], other: null },
      { picked: [], other: "nothing" },
    ]),
  ) as Record<string, string[]>;
  expect(reply).toEqual({ q1: ["Postgres"], "Anything else?": ["nothing"] });
  expect(
    questionReply(questions, [
      { picked: [], other: null },
      { picked: [], other: null },
    ]),
  ).toBe('{"q1":[],"Anything else?":[]}');
});

test("answersComplete wants every question answered with nothing half-typed", () => {
  const questions = [
    { question: "Pick one", multiSelect: false, options: [{ label: "A" }, { label: "B" }] },
    { question: "Say something", multiSelect: false, options: [] },
  ];
  expect(
    answersComplete(questions, [
      { picked: ["A"], other: null },
      { picked: [], other: "hi" },
    ]),
  ).toBe(true);
  expect(
    answersComplete(questions, [
      { picked: [], other: null },
      { picked: [], other: "hi" },
    ]),
  ).toBe(false);
  // A typed "other" left half-typed on an option question does not complete it.
  expect(
    answersComplete(questions, [
      { picked: [], other: "" },
      { picked: [], other: "hi" },
    ]),
  ).toBe(false);
});

test("formComplete follows each field's kind and bounds", () => {
  const fields = [
    { name: "name", title: "Name", kind: "text" as const, options: [], required: true },
    { name: "count", title: "Count", kind: "integer" as const, options: [], min: 1, max: 5 },
    { name: "tags", title: "Tags", kind: "choices" as const, options: [], max: 2 },
    { name: "note", title: "Note", kind: "text" as const, options: [] },
  ];
  expect(formComplete(fields, { name: ["x"], count: ["3"], tags: ["a"], note: [] })).toBe(true);
  expect(formComplete(fields, { name: [], count: ["3"], tags: [], note: [] })).toBe(false);
  expect(formComplete(fields, { name: ["x"], count: ["0"], tags: [], note: [] })).toBe(false);
  expect(formComplete(fields, { name: ["x"], count: ["2.5"], tags: [], note: [] })).toBe(false);
  expect(formComplete(fields, { name: ["x"], count: ["3"], tags: ["a", "b", "c"], note: [] })).toBe(false);
  expect(formReply({ name: ["x"] })).toBe('{"name":["x"]}');
});

test("modelConfig sends the picked model in the model option's place and drops unknown values", () => {
  const options: ConfigOption[] = [
    {
      id: "model",
      name: "Model",
      category: "model",
      current: "gpt-5",
      values: [
        { value: "gpt-5", name: "GPT-5" },
        { value: "o4-mini", name: "o4-mini" },
      ],
    },
    { id: "mode", name: "Mode", category: "mode", current: "default", values: [{ value: "default", name: "Default" }] },
    { id: "gone", name: "Removed", category: "other", current: "ghost", values: [] },
  ];
  expect(modelOptionOf(options)?.id).toBe("model");
  expect(modelConfig(options, "o4-mini")).toEqual([
    { id: "model", value: "o4-mini" },
    { id: "mode", value: "default" },
  ]);
  expect(modelConfig(options, null)).toEqual([
    { id: "model", value: "gpt-5" },
    { id: "mode", value: "default" },
  ]);
  // A picked value the agent does not offer is not sent.
  expect(modelConfig(options, "not-a-model")).toEqual([
    { id: "model", value: "gpt-5" },
    { id: "mode", value: "default" },
  ]);
});
