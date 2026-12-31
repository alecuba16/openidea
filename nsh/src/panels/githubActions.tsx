/**
 * The GitHub Actions tool window: the connected repository's workflow runs and
 * their jobs, with the selected job's log.
 *
 * Same data path as the reference (`src/features/github/actions`): the REST
 * calls go through `gh_api` (which runs `gh api` in the project's repository),
 * after `gh_availability` has said the project is on GitHub and signed in.
 *
 * Ported with this wave: the per-job re-run (`github.actions.rerunJob`, POST
 * `actions/jobs/<id>/rerun`, the reference's `store.ts:119`), and the failed-jobs
 * re-run's own gate (the reference's `canRerunFailed`: a finished run whose
 * conclusion failed, not merely a finished one).
 *
 * A claim this header used to carry, that the reference shows "the run's
 * annotation list", was false: `src/features/github/actions/` at the
 * reference commit has no annotation surface at all, so nothing was ported
 * for it.
 */
import { cleanup, computed, effect, openUrl, signal, List, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type GhAvailability =
  | {
      kind: "ready";
      login: string | null;
      repo: { nameWithOwner: string; defaultBranch: string | null; url: string; viewerPermission: string };
    }
  | { kind: "notInstalled" }
  | { kind: "notLoggedIn"; message: string }
  | { kind: "notGitHub"; message: string }
  | { kind: "error"; message: string };

type WorkflowRun = {
  id: number;
  name: string | null;
  display_title: string;
  run_number: number;
  event: string;
  status: string | null;
  conclusion: string | null;
  head_branch: string | null;
  head_sha: string;
  html_url: string;
  created_at: string;
};

type WorkflowJob = {
  id: number;
  name: string;
  status: string;
  conclusion: string | null;
  started_at: string | null;
  completed_at: string | null;
  html_url: string;
};

const availability = signal<GhAvailability | null>(null);
const branchFilter = signal("");
const runs = signal<readonly WorkflowRun[]>([]);
const jobs = signal<readonly WorkflowJob[]>([]);
const selectedRunId = signal<number | null>(null);
const selectedJobId = signal<number | null>(null);
const loadingRuns = signal(false);
const loadingJobs = signal(false);
const jobLogText = signal("");
const loadingLog = signal(false);
const failure = signal("");
const logFailure = signal("");

/** Keeps the youngest refresh: a slower older answer must not overwrite it. */
let runsSeq = 0;
let jobsSeq = 0;
let logSeq = 0;

const DEFAULT_BRANCH = "__default__";
const branchChoice = signal<string>(DEFAULT_BRANCH);

/** A reason the runs cannot be shown, or `""` when they can. */
const blocker = computed((): string => {
  const a = availability();
  if (!a) return "";
  switch (a.kind) {
    case "ready":
      return "";
    case "notInstalled":
      return "GitHub CLI (gh) is not installed";
    case "notLoggedIn":
      return "Not signed in to GitHub: run `gh auth login`";
    case "notGitHub":
      return "This project has no GitHub remote";
    default:
      return a.message;
  }
});

const ready = computed(() => availability()?.kind === "ready");

const repoPath = computed((): string => {
  const a = availability();
  const fullName = a?.kind === "ready" ? a.repo.nameWithOwner : "";
  const [owner, name] = fullName.split("/");
  return `repos/${owner}/${name ?? ""}`;
});

const selectedRun = computed(() => runs().find((r) => r.id === selectedRunId()) ?? null);
const selectedJob = computed(() => jobs().find((j) => j.id === selectedJobId()) ?? null);

/** Branches the runs themselves mention, plus every branch when the filter is empty. */
const branchNames = computed(() => {
  const out = new Set<string>();
  for (const run of runs()) if (run.head_branch) out.add(run.head_branch);
  return [...out].sort((a, b) => a.localeCompare(b));
});

type GhApiRequest = {
  method: "GET" | "POST";
  endpoint: string;
  body: string | null;
  paginate: boolean;
  host: string | null;
};

async function rest<T>(method: "GET" | "POST", endpoint: string): Promise<T> {
  const request: GhApiRequest = { method, endpoint, body: null, paginate: false, host: null };
  const text = await call(invoke<string>("gh_api", { request }));
  return JSON.parse(text) as T;
}

function selectedBranch(): string | null {
  if (!ready()) return null;
  const b = branchFilter().trim();
  if (b) return b;
  const choice = branchChoice();
  return choice === DEFAULT_BRANCH ? null : choice;
}

/** The endpoint branch argument, as the reference's `runsEndpoint` builds it. */
async function runsBranch(): Promise<string | null> {
  const choice = branchChoice();
  if (choice !== DEFAULT_BRANCH) return selectedBranch();
  if (!branchOnly()) return null;
  // The current branch, the reference's `info.head` from `vcs_branch_info`.
  try {
    const info = await call(invoke<{ head: string | null }>("vcs_branch_info", { repo: null }));
    return info.head;
  } catch {
    return null;
  }
}

async function checkAvailability() {
  try {
    availability.set(await call(invoke<GhAvailability>("gh_availability", { repo: null })));
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
    availability.set({ kind: "error", message: failure() });
  }
}

async function refreshRuns() {
  if (!ready()) return;
  const n = ++runsSeq;
  loadingRuns.set(true);
  failure.set("");
  try {
    const b = await runsBranch();
    const q = b ? `&branch=${encodeURIComponent(b)}` : "";
    const r = await rest<{ total_count: number; workflow_runs: WorkflowRun[] }>(
      "GET",
      `${repoPath()}/actions/runs?per_page=30${q}`,
    );
    if (n !== runsSeq) return;
    runs.set(r.workflow_runs);
    if (selectedRunId() !== null && !r.workflow_runs.some((run) => run.id === selectedRunId())) {
      selectedRunId.set(null);
      selectedJobId.set(null);
      jobs.set([]);
      jobLogText.set("");
    }
  } catch (e) {
    if (n !== runsSeq) return;
    runs.set([]);
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (n === runsSeq) loadingRuns.set(false);
  }
}

async function loadJobs(runId: number) {
  const n = ++jobsSeq;
  loadingJobs.set(true);
  selectedJobId.set(null);
  jobLogText.set("");
  logFailure.set("");
  try {
    const r = await rest<{ jobs: WorkflowJob[] }>("GET", `${repoPath()}/actions/runs/${runId}/jobs?per_page=100`);
    if (n !== jobsSeq) return;
    jobs.set(r.jobs);
  } catch (e) {
    if (n !== jobsSeq) return;
    jobs.set([]);
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (n === jobsSeq) loadingJobs.set(false);
  }
}

/**
 * The job's log as plain text: `gh api` follows the redirect to the log file
 * and returns its body, so this is not JSON (parse defensively, show as-is).
 */
async function loadJobLog(jobId: number) {
  const n = ++logSeq;
  loadingLog.set(true);
  logFailure.set("");
  jobLogText.set("");
  try {
    const request: GhApiRequest = {
      method: "GET",
      endpoint: `${repoPath()}/actions/jobs/${jobId}/logs`,
      body: null,
      paginate: false,
      host: null,
    };
    const text = await call(invoke<string>("gh_api", { request }));
    if (n !== logSeq) return;
    jobLogText.set(text.trim());
  } catch (e) {
    if (n !== logSeq) return;
    logFailure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (n === logSeq) loadingLog.set(false);
  }
}

const isActive = (s: { status: string | null }) => s.status !== null && s.status !== "completed";
const FAILED = new Set(["failure", "cancelled", "timed_out", "startup_failure"]);
/** GitHub offers "Re-run failed jobs" for a finished run that failed or was cancelled, the reference's `canRerunFailed`. */
const canRerunFailed = (run: WorkflowRun) => !isActive(run) && FAILED.has(run.conclusion ?? "");

/** The mark and colour of a run or job's state, like the reference's `statusIcon`. */
function statusMark(s: { status: string | null; conclusion: string | null }): { mark: string; color: string } {
  if (isActive(s)) return { mark: "…", color: "text-fg-secondary" };
  if (s.conclusion === "success") return { mark: "✔", color: "text-success" };
  if (s.conclusion && FAILED.has(s.conclusion)) return { mark: "✖", color: "text-danger" };
  if (s.conclusion === "action_required") return { mark: "!", color: "text-warning" };
  return { mark: "–", color: "text-fg-secondary" };
}

/** `5m 03s`, `1h 02m`, `12s` between two timestamps. */
function duration(from: string | null, to: string | null): string {
  if (!from) return "";
  const s = Math.max(0, Math.round(((to ? Date.parse(to) : Date.now()) - Date.parse(from)) / 1000));
  const pad = (x: number) => String(x).padStart(2, "0");
  if (s >= 3600) return `${Math.floor(s / 3600)}h ${pad(Math.floor(s / 60) % 60)}m`;
  if (s >= 60) return `${Math.floor(s / 60)}m ${pad(s % 60)}s`;
  return `${s}s`;
}

/** GitHub-style relative dates, as the reference's `prettyDate` (plain pretty mode). */
function prettyDate(date: string, now = Date.now()): string {
  const ms = Date.parse(date);
  if (Number.isNaN(ms)) return "";
  const delta = Math.max(0, now - ms);
  if (delta < 60_000) return "just now";
  if (delta < 3_600_000) return `${Math.floor(delta / 60_000)}m ago`;
  if (delta < 86_400_000) return `${Math.floor(delta / 3_600_000)}h ago`;
  const days = Math.floor(delta / 86_400_000);
  return days === 1 ? "yesterday" : `${days}d ago`;
}

/** A job log without the runner's per-line timestamps and `##[group]` markers. */
function logLines(text: string): string[] {
  const timestamp = /^\uFEFF?\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z ?/;
  const out: string[] = [];
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.replace(timestamp, "");
    if (line.startsWith("##[endgroup]")) continue;
    out.push(line.startsWith("##[group]") ? `▾ ${line.slice(9)}` : line);
  }
  while (out.length && !out[out.length - 1]) out.pop();
  return out;
}

const rerunning = signal(false);
const rerunNote = signal("");
/** The reference's branch-only filter, on by default as its store has it. */
const branchOnly = signal(true);

/** Re-runs all jobs of the selected run (`rerun`); needs a WRITE token, so its failure is shown. */
async function rerunRun() {
  const run = selectedRun();
  if (!run || isActive(run) || rerunning()) return;
  rerunning.set(true);
  rerunNote.set("");
  try {
    await rest<unknown>("POST", `${repoPath()}/actions/runs/${run.id}/rerun`);
    rerunNote.set(`Re-run of #${run.run_number} requested`);
    await refreshRuns();
  } catch (e) {
    rerunNote.set(e instanceof Error ? e.message : String(e));
  } finally {
    rerunning.set(false);
  }
}

/** Re-runs only the failed jobs, the reference's `github.actions.rerunFailedJobs`. */
async function rerunFailed() {
  const run = selectedRun();
  if (!run || !canRerunFailed(run) || rerunning()) return;
  rerunning.set(true);
  rerunNote.set("");
  try {
    await rest<unknown>("POST", `${repoPath()}/actions/runs/${run.id}/rerun-failed-jobs`);
    rerunNote.set(`Re-run of #${run.run_number}'s failed jobs requested`);
    await refreshRuns();
  } catch (e) {
    rerunNote.set(e instanceof Error ? e.message : String(e));
  } finally {
    rerunning.set(false);
  }
}

/** Re-runs the selected job, the reference's `github.actions.rerunJob` (`store.ts:119`). */
async function rerunOneJob() {
  const job = selectedJob();
  if (!job || isActive(job) || rerunning()) return;
  rerunning.set(true);
  rerunNote.set("");
  try {
    await rest<unknown>("POST", `${repoPath()}/actions/jobs/${job.id}/rerun`);
    rerunNote.set(`Re-run of ${job.name} requested`);
    const run = selectedRun();
    if (run) await loadJobs(run.id);
    await refreshRuns();
  } catch (e) {
    rerunNote.set(e instanceof Error ? e.message : String(e));
  } finally {
    rerunning.set(false);
  }
}

/** Opens the selected job's or run's page, the reference's `openSelectedInBrowser` (`store.ts:124`). */
function openSelectedInBrowser() {
  const run = selectedRun();
  const url = selectedJob()?.html_url ?? run?.html_url;
  if (url) void openUrl(url);
}

/*
 * The reference polls every 15 s while any listed run is active, and stops
 * when none is (`ActionsToolWindow.tsx:100-103`). Only runs the branch filter
 * currently shows count, the same list the user is watching.
 */
const POLL_MS = 15_000;

function RunRow(props: { run: WorkflowRun }) {
  const run = props.run;
  const mark = () => statusMark(run);
  const selected = () => selectedRunId() === run.id;
  return (
    <View
      class={`rounded-sm hover:bg-bg-tree-hover ${selected() ? "bg-bg-selected" : ""}`}
      style={{ paddingLeft: 8 }}
      onPress={() => {
        selectedRunId.set(run.id);
        void loadJobs(run.id);
      }}
    >
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class={`text-[11px] ${mark().color}`} style={{ width: 14 }}>
          {mark().mark}
        </Text>
        <Text class="text-[12px] text-fg truncate">{run.display_title}</Text>
      </View>
      <View class="flex-row items-center gap-2 px-2 pb-1" style={{ paddingLeft: 24 }}>
        <Text class="text-[10px] text-fg-secondary truncate" style={{ width: 110 }}>
          {run.name ?? ""}
        </Text>
        <Text class="text-[10px] text-fg-secondary" style={{ width: 44 }}>{`#${run.run_number}`}</Text>
        <Text class="text-[10px] text-fg-secondary truncate" style={{ width: 120 }}>
          {run.head_branch ?? ""}
        </Text>
        <Text class="text-[10px] text-fg-secondary">{run.event}</Text>
        <Text class="text-[10px] text-fg-secondary" style={{ width: 80 }}>
          {prettyDate(run.created_at)}
        </Text>
      </View>
    </View>
  );
}

function JobRow(props: { job: WorkflowJob }) {
  const job = props.job;
  const mark = () => statusMark(job);
  const selected = () => selectedJobId() === job.id;
  return (
    <View
      class={`flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover ${selected() ? "bg-bg-selected" : ""}`}
      style={{ height: metrics.row, paddingLeft: 24 }}
      onPress={() => {
        selectedJobId.set(job.id);
        void loadJobLog(job.id);
      }}
    >
      <Text class={`text-[11px] ${mark().color}`} style={{ width: 14 }}>
        {mark().mark}
      </Text>
      <Text class="flex-1 text-[12px] text-fg truncate">{job.name}</Text>
      <Text class="text-[10px] text-fg-secondary" style={{ width: 70 }}>
        {duration(job.started_at, job.completed_at)}
      </Text>
    </View>
  );
}

function EmptyRuns() {
  const text = () => {
    if (loadingRuns()) return "Loading workflow runs…";
    if (blocker()) return blocker();
    const b = selectedBranch();
    return b ? `No workflow runs for ${b}` : "No workflow runs";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function LogView() {
  const lines = () => logLines(jobLogText());
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Text class="text-[11px] text-fg-secondary truncate flex-1">
          {selectedJob()?.name ? `Log of ${selectedJob()?.name}` : ""}
        </Text>
        <If when={loadingLog()}>
          <Text class="text-[11px] text-fg-secondary">Loading log…</Text>
        </If>
      </View>
      <If when={!!logFailure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{logFailure()}</Text>
        </View>
      </If>
      <List
        class="flex-1 bg-bg-editor"
        contentClass="p-1"
        each={lines()}
        keyExtractor={(line, index) => `${index}:${line}`}
        estimatedItemSize={metrics.row}
        accessibilityLabel="Job log"
        empty={
          <View class="flex-1 items-center justify-center px-4">
            <Text class="text-[12px] text-fg-secondary text-center">
              {loadingLog() ? "" : "The log is available once the job finishes"}
            </Text>
          </View>
        }
      >
        {(line) => (
          <View class="px-1" style={{ minHeight: metrics.row }}>
            <Text class="text-[12px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
              {line() || " "}
            </Text>
          </View>
        )}
      </List>
    </View>
  );
}

function JobsView() {
  return (
    <View class="flex-1" style={{ maxHeight: 160 }}>
      <If
        when={selectedRun()}
        else={
          <View class="flex-1 items-center justify-center px-4">
            <Text class="text-[12px] text-fg-secondary text-center">Select a run to see its jobs</Text>
          </View>
        }
      >
        {(run) => (
          <View class="flex-1">
            <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
              <Text class="text-[11px] text-fg-secondary truncate flex-1">{`Jobs of #${run().run_number}`}</Text>
              <If when={loadingJobs()}>
                <Text class="text-[11px] text-fg-secondary">Loading jobs…</Text>
              </If>
            </View>
            <List
              class="flex-1"
              each={jobs()}
              keyExtractor={(job) => String(job.id)}
              estimatedItemSize={metrics.row}
              accessibilityLabel="Jobs of the selected run"
              empty={
                <View class="items-center px-4" style={{ height: metrics.row * 2, justifyContent: "center" }}>
                  <Text class="text-[11px] text-fg-secondary">{loadingJobs() ? "Loading jobs…" : "No jobs"}</Text>
                </View>
              }
            >
              {(job) => <JobRow job={job()} />}
            </List>
          </View>
        )}
      </If>
    </View>
  );
}

function BranchPicker() {
  return (
    <View class="flex-row items-center gap-1">
      <Each of={branchNames()} key={(branch) => branch}>
        {(branch) => (
          <Button
            accessibilityLabel={`Filter runs of ${branch()}`}
            selected={branchChoice() === branch()}
            onPress={() => {
              branchChoice.set(branchChoice() === branch() ? DEFAULT_BRANCH : branch());
              void refreshRuns();
            }}
            class="px-2 rounded-md hover:bg-bg-hover"
          >
            <Text class={branchChoice() === branch() ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>
              {branch()}
            </Text>
          </Button>
        )}
      </Each>
    </View>
  );
}

function GithubActionsPanel() {
  effect(() => {
    void checkAvailability().then(() => refreshRuns());
    // A late answer after the panel closed must not write anywhere: bump the
    // sequences the fetches check before every `set`.
    cleanup(() => {
      runsSeq++;
      jobsSeq++;
      logSeq++;
    });
  });
  effect(() => {
    // The 15 s poll lives and dies with the panel, as the reference's does:
    // a module effect would keep calling `gh_api` after the window closed.
    if (!runs().some(isActive)) return;
    const timer = setInterval(() => void refreshRuns(), POLL_MS);
    cleanup(() => clearInterval(timer));
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Input
          value={branchFilter()}
          placeholder="Branch filter"
          onChange={(e) => branchFilter.set(e.value)}
          onSubmit={() => void refreshRuns()}
          accessibilityLabel="Filter runs by branch"
          class="w-36 bg-bg-field border border-border rounded-md px-2 py-1 text-[11px] text-fg"
        />
        <Button
          accessibilityLabel="Refresh workflow runs"
          disabled={loadingRuns() || !ready()}
          onPress={() => void refreshRuns()}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Refresh</Text>
        </Button>
        {/*
         * The reference's toolbar toggles: Current Branch Only, Re-run Failed
         * Jobs, per-job re-run and Open in Browser (the last two as its
         * `github.actions.rerunJob` and `github.actions.openInBrowser`).
         */}
        <Button
          accessibilityLabel="Current Branch Only"
          selected={branchOnly()}
          disabled={!ready()}
          onPress={() => {
            branchOnly.set(!branchOnly());
            void refreshRuns();
          }}
          class="px-2 rounded-md hover:bg-bg-hover selected:bg-bg-selected"
        >
          <Text class="text-[11px] text-fg-secondary">This branch</Text>
        </Button>
        <Button
          accessibilityLabel="Re-run Failed Jobs"
          disabled={!selectedRun() || (selectedRun() !== null && !canRerunFailed(selectedRun()!)) || rerunning()}
          onPress={() => void rerunFailed()}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Re-run failed</Text>
        </Button>
        <Button
          accessibilityLabel="Re-run All Jobs"
          disabled={!selectedRun() || (selectedRun() !== null && isActive(selectedRun()!)) || rerunning()}
          onPress={() => void rerunRun()}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Re-run</Text>
        </Button>
        <Button
          accessibilityLabel="Re-run Job"
          disabled={!selectedJob() || (selectedJob() !== null && isActive(selectedJob()!)) || rerunning()}
          onPress={() => void rerunOneJob()}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Re-run job</Text>
        </Button>
        <Button
          accessibilityLabel="Open Workflow Run in Browser"
          disabled={!selectedRun()}
          onPress={() => openSelectedInBrowser()}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Open in browser</Text>
        </Button>
        <View class="flex-1" />
        <If when={!!rerunNote()}>
          <Text class="text-[11px] text-fg-secondary truncate">{rerunNote()}</Text>
        </If>
      </View>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <BranchPicker />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <View class="flex-1">
        <List
          class="flex-1"
          each={runs()}
          keyExtractor={(run) => String(run.id)}
          estimatedItemSize={metrics.row * 2}
          accessibilityLabel="Workflow runs"
          empty={<EmptyRuns />}
        >
          {(run) => <RunRow run={run()} />}
        </List>
        <JobsView />
        <LogView />
      </View>
    </View>
  );
}

export const panel: Panel = {
  id: "githubActions",
  render: () => <GithubActionsPanel />,
};
