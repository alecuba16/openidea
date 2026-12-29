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
