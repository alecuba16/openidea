/**
 * The Run window's per-session tabs: the port of the reference's run store
 * slice its `runTabs.ts` header strip draws (`closeSessionTab` /
 * `closeSession`), the part a wire-less test can drive. One tab per run
 * session, its console and test reports; closing a live one stops it first,
 * as the reference's does, and the neighbour rule the reference computes picks
 * the next tab. Created per panel instance, as `usagesTabs` is.
 */
import { signal, computed } from "nsh";
import type { OutputLink } from "../ui/outputLinks";
import type { Span } from "../ui/ansi";

/** The backend's `RunInfo`, as `run_start` answers it. */
export type RunInfo = {
  id: number;
  configId: string;
  name: string;
  pid: number | null;
  running: boolean;
  pty: boolean;
};

/** One console line, coloured by the stream it came from and the ANSI styles the process printed. */
export type Line = {
  key: number;
  kind: "stdout" | "stderr" | "system";
  text: string;
  spans: readonly Span[];
  /** Clickable locations found in the text; system lines carry none. */
  links?: readonly OutputLink[];
};

/** The reference's run session, minus what this port's wire answers: config and version history. */
export type RunTab = {
  id: number;
  name: string;
  running: boolean;
  lines: readonly Line[];
  /** The run configuration's `cwd`, which the console's printed relative paths resolve against. */
  cwd: string | null;
  /** The JUnit reports a finished test run left, as `run_test_reports` parsed them. */
  reports: readonly unknown[];
  isTest: boolean;
  pinned?: boolean;
  /** A stack trace pasted into Analyze Stack Trace, shown as this tab's console instead of a run's. */
  trace?: string;
};

const MAX_TABS = 12;

/** The session list's label, as the reference's tab reads the session's own name. */
export function runTabLabel(tab: RunTab): string {
  return tab.name;
}

/**
 * The tab state of one Run window. `openTab` starts from the session the wire
 * answered; `closeTab` is the reference's `closeSession`: the live one is the
 * caller's to stop (the model owns no wire), the neighbour after it is
 * selected, else the one before it. The reference asks before stopping a live
 * one; this shell has no confirm dialog, so the caller stops unconditionally
 * and the reference's question is not faked here.
 */
export function createRunTabs() {
  const tabs = signal<readonly RunTab[]>([]);
  const active = signal<number | null>(null);

  const activeTab = computed<RunTab | null>(() => tabs().find((t) => t.id === active()) ?? null);

  /** Patch one tab in place, as the reference's `patchTab` does. */
  const patchTab = (id: number, patch: Partial<RunTab>) => {
    tabs.update((all) => all.map((t) => (t.id === id ? { ...t, ...patch } : t)));
  };

  return {
    state: (): { tabs: readonly RunTab[]; active: number | null } => ({ tabs: tabs(), active: active() }),
    /** The tab the console shows. */
    activeTab,
    /** Adds the session the wire just answered, and selects it, as the reference appends. */
    openTab: (tab: RunTab) => {
      tabs.update((all) => {
        const next = all.some((t) => t.id === tab.id) ? all : [...all, tab];
        // The reference caps its sessions only by the user's closing; the
        // console's MAX_LINES ring is the port's one real bound, so this
        // keeps a soft cap with the earliest finished tab going first.
        return next.length > MAX_TABS ? next.slice(next.length - MAX_TABS) : next;
      });
      active.set(tab.id);
    },
    patchTab,
    selectTab: (id: number) => {
      if (tabs().some((t) => t.id === id)) active.set(id);
    },
    pinTab: (id: number, pinned: boolean) => patchTab(id, { pinned }),
    /** The live session of tab `id`, for the caller's stop before the drop. */
    liveOf: (id: number): boolean | null => {
      const tab = tabs().find((t) => t.id === id) ?? null;
      return tab ? tab.running : null;
    },
    /**
     * Closes tab `id`. A live one is reported as `running: true` for the
     * caller to stop it; the drop itself is the same, as the reference's
     * `closeSession` forgets the session either way.
     */
    closeTab: (id: number): { running: boolean } => {
      const tab = tabs().find((t) => t.id === id) ?? null;
      const running = !!tab?.running;
      const list = tabs();
      const i = list.findIndex((t) => t.id === id);
      if (i >= 0) {
        const next = list.filter((t) => t.id !== id);
        tabs.set(next);
        if (active() === id) active.set(next[Math.min(i, next.length - 1)]?.id ?? null);
      }
      return { running };
    },
  };
}
