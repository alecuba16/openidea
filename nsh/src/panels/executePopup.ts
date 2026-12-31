/**
 * "Execute Maven Goal" / "Execute Gradle Task", the reference's
 * `src/features/build-tools/ExecutePopup.tsx` and the pure half of its
 * `model.ts`: a command line with completion of phases and plugin goals
 * (Maven) or task names and `:project:task` paths (Gradle), plus the recent
 * command lines, run as the tool's own run configuration.
 *
 * The popup itself is each panel's `Overlay` (nsh has no centred popup
 * primitive); this module is the shared pure part: parsing a typed line
 * (the reference's `splitArgs` / `parseGoalLine` / `parseTaskLine`), the
 * completions (`goalCompletions` / `taskCompletions`) and the history
 * (`loadHistory` / `pushHistory`, kept under the reference's
 * `openidea.buildTools.history:<tool>:<root>` key, capped at 20). The
 * reference reads its history from synchronous localStorage; nsh's `Storage`
 * is async, so the panels seed a signal from `loadHistory` once and the
 * empty list holds until it lands.
 */
import { signal, Storage } from "nsh";
import { projectRoot } from "./projectRoot";

export interface Completion {
  /** The whole line after accepting. */
  line: string;
  /** The completed word. */
  label: string;
  detail?: string;
}

/** The reference's `LIFECYCLE`: IDEA's basic phase list the view shows by default. */
export const LIFECYCLE = ["clean", "validate", "compile", "test", "package", "verify", "install", "site", "deploy"];

export const ALL_PHASES = [
  "pre-clean",
  "clean",
  "post-clean",
  "validate",
  "initialize",
  "generate-sources",
  "process-sources",
  "generate-resources",
  "process-resources",
  "compile",
  "process-classes",
  "generate-test-sources",
  "process-test-sources",
  "generate-test-resources",
  "process-test-resources",
  "test-compile",
  "process-test-classes",
  "test",
  "prepare-package",
  "package",
  "pre-integration-test",
  "integration-test",
  "post-integration-test",
  "verify",
  "install",
  "deploy",
  "pre-site",
  "site",
  "post-site",
  "site-deploy",
];

export const MAVEN_COMMAND = /^(?:(?:\.[/\\])?mvnw?(?:\.cmd)?|mvnd(?:\.(?:cmd|exe|sh))?)(?=\s|$)/i;

/** The reference's `splitArgs`: whitespace-separated words with quotes. */
export function splitArgs(line: string): string[] {
  const out: string[] = [];
  let cur = "";
  let quote: string | null = null;
  let has = false;
  for (const c of line) {
    if (quote) {
      if (c === quote) quote = null;
      else cur += c;
    } else if (c === '"' || c === "'") {
      quote = c;
      has = true;
    } else if (/\s/.test(c)) {
      if (has || cur) out.push(cur);
      cur = "";
      has = false;
    } else cur += c;
  }
  if (has || cur) out.push(cur);
  return out;
}

/** A Maven line's goals: a leading `mvn` / `mvnw` / `mvnd` is ignored. */
export function parseGoalLine(line: string): string[] {
  const args = splitArgs(line.trim());
  if (args[0] && !args[0].replace(MAVEN_COMMAND, "")) args.shift();
  return args;
}

/** A Gradle line's tasks: a leading `gradle` / `gradlew` is ignored. */
export function parseTaskLine(line: string): string[] {
  const args = splitArgs(line.trim());
  if (args[0] && /^(\.[/\\])?gradlew?(\.bat)?$/i.test(args[0])) args.shift();
  return args;
}

/** The reference's `historyKey`, per tool per project. */
export const historyKey = (tool: "maven" | "gradle") => `openidea.buildTools.history:${tool}:${projectRoot() ?? ""}`;

/** The recent command lines of each tool, seeded by `loadHistory`, newest first. */
const history = signal<Record<"maven" | "gradle", readonly string[]>>({ maven: [], gradle: [] });

/** The recent command lines, as the reference's `readHistory` answers them. */
export function readHistory(tool: "maven" | "gradle"): readonly string[] {
  return history()[tool];
}

/** Reads the tool's history from storage, as the panel mounts it once per project. */
export async function loadHistory(tool: "maven" | "gradle"): Promise<void> {
  try {
    const raw = await Storage.getItem(historyKey(tool));
    const parsed = JSON.parse(raw ?? "[]") as unknown;
    const list = Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
    history.update((all) => ({ ...all, [tool]: list }));
  } catch {
    history.update((all) => ({ ...all, [tool]: [] }));
  }
}

/** Records `line` as run, as `pushHistory`: deduplicated, newest first, capped at 20. */
export async function pushHistory(tool: "maven" | "gradle", line: string) {
  const root = projectRoot();
  if (!root) return;
  const next = [line, ...history()[tool].filter((h) => h !== line)].slice(0, 20);
  history.update((all) => ({ ...all, [tool]: next }));
  try {
    await Storage.setItem(historyKey(tool), JSON.stringify(next));
  } catch {
    /* storage unavailable */
  }
}

export type GoalPlugin = { prefix: string; artifactId: string; goals: string[] };

/** Completes the last word of `line` with phases and `prefix:goal`s of `plugins`, the reference's `goalCompletions`. */
export function goalCompletions(
  line: string,
  plugins: readonly GoalPlugin[],
  history: readonly string[] = [],
): Completion[] {
  const at = /\S*$/.exec(line)![0] ? line.length - /\S*$/.exec(line)![0].length : line.length;
  const head = line.slice(0, at);
  const word = line.slice(at).toLowerCase();
  const out: Completion[] = [];
  // Already-typed goals are not offered again.
  const seen = new Set<string>(parseGoalLine(head));
  const push = (label: string, detail?: string) => {
    if (seen.has(label) || !label.toLowerCase().startsWith(word)) return;
    seen.add(label);
    out.push({ line: head + label, label, detail });
  };
  if (!head.trim())
    for (const h of history)
      if (h.toLowerCase().startsWith(line.toLowerCase()) && h !== line)
        out.push({ line: h, label: h, detail: "recent" });
  if (word.startsWith("-")) return out;
  for (const phase of [...LIFECYCLE, ...ALL_PHASES]) push(phase, "phase");
  const goals = plugins.flatMap((p) => p.goals.map((g) => ({ label: `${p.prefix}:${g}`, detail: p.artifactId })));
  goals.sort((a, b) => a.label.localeCompare(b.label));
  for (const g of goals) push(g.label, g.detail);
  return out;
}

/** The bits of the Gradle model `taskCompletions` reads. */
export type GradleCompletionModel = {
  projects: { path: string; tasks: { name: string; group: string }[] }[];
};

/** Completes the last word of `line` with tasks (names and `:project:task` paths), the reference's `taskCompletions`. */
export function taskCompletions(
  line: string,
  model: GradleCompletionModel,
  history: readonly string[] = [],
): Completion[] {
  const tail = /\S*$/.exec(line)![0];
  const at = line.length - tail.length;
  const head = line.slice(0, at);
  const word = tail.toLowerCase();
  const out: Completion[] = [];
  // Already-typed tasks are not offered again.
  const seen = new Set<string>(parseTaskLine(head));
  if (!head.trim())
    for (const h of history)
      if (h.toLowerCase().startsWith(line.toLowerCase()) && h !== line)
        out.push({ line: h, label: h, detail: "recent" });
  for (const p of model.projects) {
    for (const t of p.tasks) {
      const label = p.path === ":" ? t.name : `${p.path}:${t.name}`;
      if (seen.has(label) || !(label.toLowerCase().startsWith(word) || t.name.toLowerCase().startsWith(word))) continue;
      seen.add(label);
      out.push({ line: head + label, label, detail: t.group });
    }
  }
  return out.sort((a, b) =>
    a.detail === "recent"
      ? -1
      : b.detail === "recent"
        ? 1
        : a.label.length - b.label.length || a.label.localeCompare(b.label),
  );
}

/**
 * The popup's rows: the reference's sections, "Recent" and "Maven Goals" /
 * "Gradle Tasks", each holding its completions, `detail === "recent"` first
 * in its own section.
 */
export interface PopupRow {
  kind: "section" | "completion";
  key: string;
  label: string;
  detail?: string;
  line?: string;
}

export function popupRows(tool: "maven" | "gradle", completions: readonly Completion[]): PopupRow[] {
  const sections = [
    { key: "recent", label: "Recent", items: completions.filter((item) => item.detail === "recent") },
    {
      key: "commands",
      label: tool === "maven" ? "Maven Goals" : "Gradle Tasks",
      items: completions.filter((item) => item.detail !== "recent"),
    },
  ];
  const out: PopupRow[] = [];
  for (const section of sections) {
    if (!section.items.length) continue;
    out.push({ kind: "section", key: section.key, label: section.label });
    for (const completion of section.items)
      out.push({
        kind: "completion",
        key: `${section.key}:${completion.line}`,
        label: completion.label,
        detail: completion.detail,
        line: completion.line,
      });
  }
  return out;
}
