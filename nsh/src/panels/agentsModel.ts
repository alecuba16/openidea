/**
 * The Agents panel's pure half, ported from the reference's
 * `src/features/agents/permission.ts`, `session/QuestionForm.tsx` and
 * `FormCard.tsx`: what a permission's options are called, what a settled
 * request records, the JSON a questions or form card answers with, and the
 * config choices a new session starts with. No view, no ipc: the panel and
 * its tests share these.
 */

export type PermissionOption = { id: string; name: string; kind: string };

export type AgentQuestion = {
  answerKey?: string | null;
  header?: string;
  question: string;
  multiSelect: boolean;
  options: { label: string; description?: string }[];
};

export type FormField = {
  name: string;
  title: string;
  description?: string;
  required?: boolean;
  kind: "text" | "number" | "integer" | "boolean" | "choice" | "choices";
  options: { value: string; label: string }[];
  default?: string[];
  min?: number | null;
  max?: number | null;
};

export type ConfigValue = { value: string; name: string; description?: string | null };

export type AgentStatus = "starting" | "running" | "needsInput" | "ready" | "failed" | "limited" | "archived";
export type Isolation = "worktree" | "local";

/** An agent session, as `agent_subscribe` reports it (the fields the panel draws). */
export type AgentTask = {
  id: string;
  title: string;
  provider: string;
  model: string | null;
  status: AgentStatus;
  isolation: Isolation;
  branch: string | null;
  error: string | null;
  /** Context window use, when the agent reports it. */
  usage: { used: number; size: number } | null;
  /** The session's settings (model, mode…) as last reported. */
  config: ConfigOption[];
  unread?: boolean;
} & Record<string, unknown>;

/** A session setting the agent reports; the model one is what a picker reads. */
export type ConfigOption = {
  id: string;
  name: string;
  description?: string | null;
  category?: string | null;
  current?: string | null;
  values: ConfigValue[];
};

export type PermissionEntry = {
  type: "permission";
  id: number;
  title: string;
  command?: string | null;
  options: PermissionOption[];
  questions: AgentQuestion[];
  form?: { fields: FormField[] } | null;
  urlElicitation?: { elicitationId: string; url: string } | null;
  chosen: string | null;
};

/** Codex's asynchronous question, answered without stopping the turn. */
export type QuestionEntry = {
  type: "question";
  id: string;
  title: string;
  questions: AgentQuestion[];
  chosen: string | null;
};

/** One question's answer while the user builds it: picked options, or typed text. */
export type QuestionDraft = { picked: string[]; other: string | null };

/** Questions, forms and URL elicitations answer in a card, not with the request's options. */
export function asksInCard(entry: Pick<PermissionEntry, "questions" | "form" | "urlElicitation">): boolean {
  return !!entry.questions?.length || !!entry.form || !!entry.urlElicitation;
}

/** The words and the button style of one option; its id goes back to the backend unchanged. */
export function permissionOption(
  option: PermissionOption,
  command: boolean,
): { label: string; variant: "primary" | "secondary" | "ghost" } {
  const stop = option.id === "cancel" || /decline and stop/i.test(option.name);
  let label = option.name;
  if (option.id === "codex-trust-project") label = "Trust Project in Codex";
  else if (option.id === "codex-keep-untrusted") label = "Keep Untrusted";
  else if (stop) label = "Decline and Stop";
  else if (option.kind === "allow_always") {
    label = /for (this |the )?session/i.test(option.name) ? "Allow for This Session" : "Always Allow";
  } else if (option.kind === "reject_always") label = "Always Decline";
  else if (command || /^(allow( once)?|accept|decline|reject)$/i.test(option.name)) {
    if (option.kind === "allow_once") label = "Allow Once";
    else if (option.kind === "reject_once") label = "Decline";
  }
  return {
    label,
    variant:
      option.kind === "allow_once"
        ? ("primary" as const)
        : stop || option.kind === "reject_always"
          ? ("ghost" as const)
          : ("secondary" as const),
  };
}

/**
 * What a request asks. The backend names the command from the request's
 * structured input; the title is the agent's own words and never makes a
 * request a command.
 */
export function permissionDetails(
  entry: PermissionEntry,
  provider: string,
): { title: string; command: string | null; detail: string } {
  if (entry.options.some((option) => option.id === "codex-trust-project"))
    return { title: "Trust Project in Codex", command: null, detail: entry.title };
  const command = entry.command ?? null;
  return {
    command,
    title: command ? `${provider} wants to run a command` : "Allow tool call?",
    detail: command ?? entry.title,
  };
}

/** What a settled request records: the chosen option's kind, not its wording. */
export function permissionResult(entry: PermissionEntry): { label: string; allowed: boolean } {
  if (!entry.chosen) return { label: "", allowed: false };
  if (entry.chosen === "Cancelled") return { label: "Cancelled", allowed: false };
  if (entry.chosen === "Skipped") return { label: "Skipped", allowed: false };
  if (asksInCard(entry)) {
    if (entry.chosen === "Opened link") return { label: "Opened link", allowed: true };
    const declined = entry.options.some((o) => o.name === entry.chosen && o.kind.startsWith("reject"));
    return declined ? { label: "Declined", allowed: false } : { label: entry.chosen, allowed: true };
  }
  const option = entry.options.find((o) => o.name === entry.chosen);
  const allowed = option?.kind.startsWith("allow") ?? false;
  const labels: Record<string, string> = {
    allow_once: "Allowed once",
    allow_always: /for (this |the )?session/i.test(option?.name ?? "") ? "Allowed for this session" : "Always allowed",
    reject_once: "Declined",
    reject_always: "Always declined",
  };
  return { label: option ? (labels[option.kind] ?? entry.chosen) : entry.chosen, allowed };
}

export function commandPrefix(command: string): string {
  return `${command.trim().split(/\s/)[0] ?? ""} …`;
}

export function answerItems(draft: QuestionDraft): string[] {
  return [...draft.picked, ...(draft.other?.trim() ? [draft.other.trim()] : [])];
}

/** The JSON a questions card submits: answer key to the chosen answers. */
export function questionReply(questions: readonly AgentQuestion[], drafts: readonly QuestionDraft[]): string {
  return JSON.stringify(
    Object.fromEntries(
      questions.map((question, i) => [
        question.answerKey ?? question.question,
        answerItems(drafts[i] ?? { picked: [], other: null }),
      ]),
    ),
  );
}

/** Every question answered: something picked or typed, and nothing half-typed. */
export function answersComplete(questions: readonly AgentQuestion[], drafts: readonly QuestionDraft[]): boolean {
  return questions.every((question, i) => {
    const draft = drafts[i] ?? { picked: [], other: question.options.length ? null : "" };
    return answerItems(draft).length > 0 && (draft.other === null || draft.other.trim() !== "");
  });
}

const within = (field: FormField, n: number) =>
  (field.min == null || n >= field.min) && (field.max == null || n <= field.max);

/** A form can be submitted once every field holds what its kind and bounds accept. */
export function formComplete(fields: readonly FormField[], values: Record<string, string[]>): boolean {
  return fields.every((field) => {
    const given = (values[field.name] ?? []).map((item) => item.trim()).filter(Boolean);
    if (!given.length) return !field.required;
    switch (field.kind) {
      case "number":
      case "integer": {
        const n = Number(given[0]);
        return Number.isFinite(n) && (field.kind === "number" || Number.isInteger(n)) && within(field, n);
      }
      case "text":
        return within(field, given[0].length);
      case "choices":
        return within(field, given.length);
      default:
        return true;
    }
  });
}

/** The JSON a form submits: field name to its values. */
export function formReply(values: Record<string, string[]>): string {
  return JSON.stringify(values);
}

/** The option that picks the model, the only one a picker offers. */
export function modelOptionOf(options: readonly ConfigOption[]): ConfigOption | null {
  return options.find((o) => o.category === "model") ?? null;
}

/**
 * The config a new session starts with: every option's current value, the
 * picked model in the model option's place, and nothing the agent does not
 * offer. Same shape the reference's `sessionChoices` sends.
 */
export function modelConfig(options: readonly ConfigOption[], picked: string | null): { id: string; value: string }[] {
  const model = modelOptionOf(options);
  // A picked model the agent does not offer falls back to its current one.
  const chosen = model && picked && model.values.some((v) => v.value === picked) ? picked : null;
  return options.flatMap((o) => {
    const value = o === model ? (chosen ?? o.current) : o.current;
    return value != null && o.values.some((v) => v.value === value) ? [{ id: o.id, value }] : [];
  });
}

/** An agent slash command, as `agent_commands` reports it (the fields this port completes). */
export type AgentCommand = {
  /** Without the leading `/`. */
  name: string;
  description: string;
  /** What to type after the command, when it takes input. */
  hint: string | null;
  source?: "command" | "skill";
  /** Fixed subcommand/argument choices advertised by the agent. */
  choices?: AgentCommandChoice[];
};

export type AgentCommandChoice = { name: string; description?: string };

/**
 * Where the caret sits against a leading `/command` word or its argument, as
 * the reference's `completionAt` reads a leading slash. `null` when the draft
 * is not one the completions cover: only a first line starting with `/` is a
 * command line, and the query is the word at the caret.
 */
export function commandCompletionAt(
  text: string,
  caret: number,
): { name: string; args: string[]; query: string } | null {
  const upTo = text.slice(0, caret);
  const firstLine = upTo.split("\n", 1)[0] ?? "";
  const offset = firstLine.length - firstLine.trimStart().length;
  if (!firstLine.slice(offset).startsWith("/")) return null;
  const words = firstLine
    .slice(offset + 1)
    .split(/\s+/)
    .filter(Boolean);
  if (!words.length) return { name: "", args: [], query: "" };
  // A space ends the word the caret sits in: the command name is settled, its arguments complete.
  const endsWord = /\s$/.test(upTo);
  if (endsWord) return { name: words[0] ?? "", args: words.slice(1), query: "" };
  const query =
    firstLine
      .slice(offset + 1)
      .split(/\s+/)
      .pop() ?? "";
  return { name: words.length > 1 ? (words[0] ?? "") : "", args: words.length > 1 ? words.slice(1, -1) : [], query };
}

/**
 * Commands matching `query`: prefix matches first (a plugin's "plugin:name" also by its
 * name), then substrings, then names holding its letters in order ("trig" → "triage").
 */
export function matchCommands(commands: readonly AgentCommand[], query: string): AgentCommand[] {
  const q = query.toLowerCase();
  const rank = (name: string) => {
    const n = name.toLowerCase();
    if (n.startsWith(q) || n.slice(n.lastIndexOf(":") + 1).startsWith(q)) return 0;
    if (n.includes(q)) return 1;
    return inOrder(n, q) ? 2 : -1;
  };
  return commands
    .map((command) => ({ command, rank: rank(command.name) }))
    .filter((m) => m.rank >= 0)
    .sort((a, b) => Number(a.command.source === "skill") - Number(b.command.source === "skill") || a.rank - b.rank)
    .map((m) => m.command);
}

function inOrder(text: string, query: string): boolean {
  let i = 0;
  for (const ch of text) if (ch === query[i]) i++;
  return i >= query.length;
}

const LITERAL_CHOICE = /^[a-z][a-z0-9_-]*$/;

/**
 * Fixed first-argument choices for `command`: structured `choices` reported by the agent, or
 * literal pipe-separated options parsed from a leading `[a|b|c]` / `(a|b|c)` hint (skipping
 * `<placeholder>` tokens and prose).
 */
export function commandChoices(command: AgentCommand): readonly AgentCommandChoice[] {
  if (command.choices && command.choices.length > 0) return command.choices;
  const hint = command.hint?.trim();
  if (!hint) return [];
  const group = /^[[(]([^\]()]+)[\])]/.exec(hint);
  if (!group || !group[1]!.includes("|")) return [];
  const seen = new Set<string>();
  const out: AgentCommandChoice[] = [];
  for (const raw of group[1]!.split("|")) {
    const parts = raw.trim().split(/\s+/).filter(Boolean);
    if (parts.length === 0) continue;
    const head = parts[0]!;
    if (!LITERAL_CHOICE.test(head)) continue;
    // Allow a literal subcommand followed by flags/placeholders (`collect --run`, `advance <commit>`),
    // but skip multi-word prose (`pull request`).
    if (parts.length > 1 && !/^[-<[]/.test(parts[1]!)) continue;
    const key = head.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({ name: head, description: "" });
  }
  return out;
}

/** Matches argument choices: prefix first, then segment prefix (`-`, `_`, `:`), then substring (2+ chars). */
export function matchCommandChoices(choices: readonly AgentCommandChoice[], query: string): AgentCommandChoice[] {
  if (!query) return [...choices];
  const q = query.toLowerCase();
  const rank = (name: string) => {
    const n = name.toLowerCase();
    if (n.startsWith(q)) return 0;
    if (n.split(/[-_:]/).some((part) => part.startsWith(q))) return 1;
    if (q.length >= 2 && n.includes(q)) return 2;
    return -1;
  };
  return choices
    .map((choice) => ({ choice, rank: rank(choice.name) }))
    .filter((m) => m.rank >= 0)
    .sort((a, b) => a.rank - b.rank)
    .map((m) => m.choice);
}

function findCommand(commands: readonly AgentCommand[], name: string): AgentCommand | undefined {
  const lower = name.toLowerCase();
  return (
    commands.find((c) => c.source !== "skill" && c.name.toLowerCase() === lower) ??
    commands.find((c) => c.name.toLowerCase() === lower)
  );
}

/**
 * Suggestions for the first or second argument of a leading `/command ...`.
 * First-arg suggestions come from `commandChoices`; second-arg suggestions complete active
 * skills for `/skills info <skill>` and `/skills remove <skill>` when supported by the command.
 */
export function commandArgSuggestions(
  commands: readonly AgentCommand[],
  commandName: string,
  subcommand: string | undefined,
  query: string,
): AgentCommandChoice[] {
  const cmd = findCommand(commands, commandName);
  if (!cmd) return [];
  const choices = commandChoices(cmd);
  if (subcommand === undefined) return matchCommandChoices(choices, query);
  const sub = subcommand.toLowerCase();
  if (!choices.some((c) => c.name.toLowerCase() === sub)) return [];
  if (cmd.name.toLowerCase() === "skills" && (sub === "info" || sub === "remove")) {
    const seen = new Set<string>();
    const skills: AgentCommandChoice[] = [];
    for (const c of commands) {
      if (c.source !== "skill") continue;
      const name = c.name.replace(/^\$/, "");
      const key = name.toLowerCase();
      if (!name || seen.has(key)) continue;
      seen.add(key);
      skills.push({ name, description: c.description });
    }
    return matchCommandChoices(skills, query);
  }
  return [];
}

/** Inline argument hint shown after a leading `/command ` when the caret sits at the end. */
export function commandArgHintAt(text: string, caret: number, commands: readonly AgentCommand[]): string | null {
  if (caret !== text.length || text.includes("\n")) return null;
  const match = /^\s*\/([A-Za-z][\w:.-]*)\s+$/.exec(text);
  if (!match) return null;
  return findCommand(commands, match[1]!)?.hint?.trim() || null;
}

/** A file or folder the composer references: its absolute path and the `@mention` typed for it. */
export type FileRef = { path: string; rel: string; attached?: boolean };

/** The reference of an absolute path: its `rel` under `root` (folders keep a trailing slash). */
export function referenceOf(root: string, abs: string): FileRef | null {
  if (!/^(\/|[A-Za-z]:[\\/])/.test(abs)) return null;
  const norm = abs.replace(/\\/g, "/").replace(/\/+$/, "");
  const base = root.replace(/\/+$/, "");
  if (!norm.startsWith(`${base}/`)) return null;
  const rel = norm.slice(base.length + 1);
  const folder = /[\\/]$/.test(abs) && rel !== ".";
  return { path: norm, rel: folder ? `${rel}/` : rel };
}

/**
 * Adds paths as `@` references (a file or a folder), each once: the `mentionOf`
 * half of the reference's `addPaths`, without its outside-workspace attach,
 * which this composer never offers. Returns the next draft's text and files.
 */
export function addReferences(
  text: string,
  files: readonly FileRef[],
  root: string,
  paths: readonly string[],
): { text: string; files: FileRef[] } {
  const known = new Set(files.map((f) => f.path));
  const refs: FileRef[] = [];
  for (const raw of paths) {
    const ref = referenceOf(root, raw);
    if (!ref || known.has(ref.path)) continue;
    known.add(ref.path);
    refs.push(ref);
  }
  if (!refs.length) return { text, files: [...files] };
  const mentions = refs.map((r) => `@${r.rel}`).join(" ");
  const glue = text && !/\s$/.test(text) ? " " : "";
  return { text: `${text}${glue}${mentions} `, files: [...files, ...refs] };
}
