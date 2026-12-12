import type {
  AgentBackgroundTask,
  AgentConfigChoice,
  AgentChange,
  AgentCommand,
  AgentCommit,
  AgentConfigOption,
  AgentEntry,
  AgentQueued,
  AgentTask,
  SendKey,
  SessionSchedule_Serialize as SessionSchedule,
} from "@/bindings";
import { executeAction } from "@/platform/actions";
import { tx, useTx } from "@/platform/i18n";
import { isMacHost } from "@/platform/keymap";
import { isErrorKind } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import { Button, Icon, IconButton, Select, T, type IconName, type MenuItem, type SelectOption } from "@/ui";
import { notifications, useEditorShown } from "@/workbench/contributions";
import clsx from "clsx";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from "react";
import { Composer } from "../Composer";
import { ConfigPickers } from "../ConfigPickers";
import { HermesProfilePicker } from "../HermesProfilePicker";
import { McpPicker } from "../McpPicker";
import { MemoryPicker } from "../MemoryPicker";
import { SkillsPicker } from "../SkillsPicker";
import styles from "../Session.module.css";
import autoStyles from "../Automations.module.css";
import { SessionAssets } from "../SessionAssets";
import { SubmitButton } from "../SubmitButton";
import { useAgentSettings } from "../agentSettings";
import {
  defaultAutomationsBackend,
  formatLoopInterval,
  formatShortTimestamp,
  openAutomationDialog,
  parseScheduleSlashCommand,
  refreshAutomations,
  useAutomations,
  useAutomationsSync,
} from "../automationsModel";
import {
  canSend,
  emptyDraft,
  isPerModelOption,
  queuedPromptText,
  retryParts,
  type ComposerDraft,
} from "../composerModel";
import { formatDuration } from "../conversation";
import { useEffortFocus } from "../effortFocus";
import { age, interruptionBannerText, isBusy, isInterrupted, isWaitingForNetwork, providerIcon } from "../model";
import { asksInCard, type PermissionEntry } from "../permission";
import {
  cancelQueuedEdit,
  clearQueuedEdit,
  dismissInterruptedTask,
  stopTask,
  editQueued,
  refreshTaskModels,
  replySettings,
  promptOf,
  NO_COMMANDS,
  draftConfig,
  refreshModelsForProvider,
  removeQueued,
  resumeTask,
  sendMessage,
  sendQueuedNow,
  setTaskConfig,
  setTaskMcpOverrides,
  setTaskMemoryOverrides,
  setTaskRecoveryWindow,
  setTaskSkillOverrides,
  stopBackgroundTask,
  updateComposer,
  useAgentCommands,
  useAgents,
} from "../store";
import { ContextMeter } from "./ContextMeter";
import { PermissionLine } from "./QuestionForm";
import { SessionStatus } from "./SessionStatus";
import { Elapsed } from "./WorkingRow";
import { useNow } from "./shared";
import { useSwarmMentions } from "../swarmMentions";
import { PlanList, WorkingSubagents } from "./toolEntries";

const STOP_PENDING_MAX_MS = 10_000;
/** Ignore stray clicks on the button that replaces Stop right after cancellation lands. */
const STOP_LANDED_CLICK_GUARD_MS = 500;

type StopPhase = "pending" | "timedOut" | "landed" | null;

function useStopPhase(taskId: string, canStop: boolean) {
  const [phase, setPhase] = useState<{ taskId: string; value: StopPhase }>({ taskId, value: null });
  const stopPhase = phase.taskId === taskId ? phase.value : null;
  if ((stopPhase === "pending" || stopPhase === "timedOut") && !canStop) {
    setPhase({ taskId, value: "landed" });
  } else if (stopPhase === "landed" && canStop) {
    setPhase({ taskId, value: null });
  }
  const setStopPhase = (value: StopPhase) => setPhase({ taskId, value });

  useEffect(() => {
    if (stopPhase === "pending") {
      const timer = window.setTimeout(
        () => setPhase((p) => (p.taskId === taskId && p.value === "pending" ? { taskId, value: "timedOut" } : p)),
        STOP_PENDING_MAX_MS,
      );
      return () => window.clearTimeout(timer);
    }
    if (stopPhase === "landed") {
      const timer = window.setTimeout(
        () => setPhase((p) => (p.taskId === taskId && p.value === "landed" ? { taskId, value: null } : p)),
        STOP_LANDED_CLICK_GUARD_MS,
      );
      return () => window.clearTimeout(timer);
    }
  }, [taskId, stopPhase]);

  return [stopPhase, setStopPhase] as const;
}

/** Tracks whether the alternate-send modifier (⌘/Ctrl in Enter mode, or ⌘⇧/Ctrl+Shift in Mod+Enter mode) is held. */
function useAlternateModifier(active: boolean, sendWith: SendKey): boolean {
  const [held, setHeld] = useState(false);
  const [prevActive, setPrevActive] = useState(active);
  if (prevActive !== active) {
    setPrevActive(active);
    if (!active && held) setHeld(false);
  }
  useEffect(() => {
    if (!active) return;
    const matches = (e: KeyboardEvent) => {
      const mod = isMacHost() ? e.metaKey : e.ctrlKey;
      return sendWith === "enter" ? mod : mod && e.shiftKey;
    };
    const onKey = (e: KeyboardEvent) => setHeld(matches(e));
    const reset = () => setHeld(false);
    window.addEventListener("keydown", onKey);
    window.addEventListener("keyup", onKey);
    window.addEventListener("blur", reset);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keyup", onKey);
      window.removeEventListener("blur", reset);
    };
  }, [active, sendWith]);
  return active && held;
}

const SESSION_WINDOW_OPTIONS: readonly SelectOption<string>[] = [
  { value: "default", label: "Default window" },
  { value: "0", label: "Off (ask)" },
  { value: "15", label: "15m window" },
  { value: "60", label: "1h window" },
  { value: "240", label: "4h window" },
  { value: "1440", label: "24h window" },
];

function RecoveryWindowPicker({ task }: { task: AgentTask }) {
  const tx = useTx();
  const value = task.recoveryWindowMins == null ? "default" : String(task.recoveryWindowMins);
  return (
    <Select
      variant="chip"
      aria-label={tx("Session recovery window")}
      title="Auto-retry window on network drop"
      value={value}
      options={SESSION_WINDOW_OPTIONS}
      onChange={(next) => {
        const mins = next === "default" ? null : Number(next);
        void setTaskRecoveryWindow(task.id, mins).catch((e: unknown) =>
          notifications().notify({
            level: "error",
            title: tx("Couldn't change the setting"),
            body: String(e),
          }),
        );
      }}
    />
  );
}

function InterruptedBanner({ task }: { task: AgentTask }) {
  const tx = useTx();
  const [resuming, setResuming] = useState(false);
  const intr = task.interrupted!;
  return (
    <div className={styles.banner} role="status">
      <Icon name="pause" size={14} className={styles.bannerIcon} />
      <span className={styles.bannerText}>
        {tx(interruptionBannerText(intr.reason, intr.wasWaitingForInput))}{" "}
        <span className={styles.bannerMeta}>{age(intr.atMs ?? 0)}</span>
      </span>
      <div className={styles.bannerActions}>
        {intr.reason !== "cursorCapacity" && <RecoveryWindowPicker task={task} />}
        <Button
          size="small"
          variant="primary"
          icon="agent-resume"
          disabled={resuming}
          onClick={() => {
            setResuming(true);
            void resumeTask(task.id)
              .catch((e: unknown) =>
                notifications().notify({
                  level: "error",
                  title: tx("Couldn't resume agent tasks"),
                  body: String(e),
                }),
              )
              .finally(() => setResuming(false));
          }}
        >
          {intr.reason === "cursorCapacity" ? <T>Retry</T> : <T>Resume</T>}
        </Button>
        <IconButton
          icon="close"
          size="small"
          title="Dismiss"
          onClick={() => void dismissInterruptedTask(task.id).catch(() => {})}
        />
      </div>
    </div>
  );
}

function WaitingForNetworkBanner({ task }: { task: AgentTask }) {
  const tx = useTx();
  const now = useNow(1000);
  const retry = task.retry!;
  const { wait } = retryParts(retry, now);
  const remaining = formatDuration(Math.max(0, (retry.deadlineMs ?? now) - now));
  return (
    <div className={styles.banner} role="status">
      <Icon name="clock" size={14} className={styles.bannerIcon} />
      <span className={styles.bannerText} title={retry.error ?? undefined}>
        {wait > 0
          ? tx`Connection lost — probing in ${wait}s (auto-retry window: ${remaining})`
          : tx`Connection lost — checking connectivity (auto-retry window: ${remaining})`}
      </span>
      <div className={styles.bannerActions}>
        <RecoveryWindowPicker task={task} />
        <Button
          size="small"
          variant="primary"
          icon="agent-resume"
          onClick={() =>
            void resumeTask(task.id).catch((e: unknown) =>
              notifications().notify({
                level: "error",
                title: tx("Couldn't resume agent tasks"),
                body: String(e),
              }),
            )
          }
        >
          <T>Resume Now</T>
        </Button>
        <Button size="small" icon="stop" onClick={() => void stopTask(task.id).catch(() => {})}>
          <T>Stop</T>
        </Button>
      </div>
    </div>
  );
}

/**
 * What needs the user or tells where the agent is, above the composer: an approval it
 * waits for (answered with 1, 2, 3… when the focus isn't in a text field), the plan,
 * then what runs and what is queued, and a line saying what it does now.
 */
function Tray({ task, entries, children }: { task: AgentTask; entries: AgentEntry[] | null; children: ReactNode }) {
  const tx = useTx();
  const pending = entries?.find((e): e is PermissionEntry => e.type === "permission" && !e.chosen && !asksInCard(e));
  const plan = entries?.findLast((e): e is Extract<AgentEntry, { type: "plan" }> => e.type === "plan");
  const [planOpen, setPlanOpen] = useState(false);
  const done = plan?.items.filter((i) => i.status === "completed").length ?? 0;
  const planShown = plan && plan.items.length > 0 && done < plan.items.length;
  return (
    <div className={styles.tray}>
      {pending && <PendingPermission task={task} entry={pending} />}
      {planShown && (
        <div className={styles.trayStrip}>
          <button
            type="button"
            className={styles.trayChip}
            aria-expanded={planOpen}
            onClick={() => setPlanOpen(!planOpen)}
          >
            <Icon name="todo" size={13} />
            {tx`Plan ${done}/${plan.items.length}`}
          </button>
        </div>
      )}
      {planShown && planOpen && (
        <div className={styles.trayPlan}>
          <PlanList items={plan.items} />
        </div>
      )}
      {children}
    </div>
  );
}

/** The approval the agent waits for, with its answers on 1, 2, 3… */
function PendingPermission({ task, entry }: { task: AgentTask; entry: PermissionEntry }) {
  const ref = useRef<HTMLDivElement>(null);
  const shown = useEditorShown();
  useEffect(() => {
    if (!shown) return;
    const onKey = (e: KeyboardEvent) => {
      const el = ref.current;
      if (!el || e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      // Only while this session holds the focus: keys typed elsewhere never answer for it.
      if (!target || !el.closest(`.${styles.session}`)?.contains(target)) return;
      if (target.closest("input, textarea, [contenteditable='true'], .cm-editor")) return;
      const n = Number(e.key);
      if (!Number.isInteger(n) || n < 1) return;
      const button = el.querySelectorAll<HTMLButtonElement>(`.${styles.permissionOption}`)[n - 1];
      if (!button || button.disabled) return;
      e.preventDefault();
      button.click();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [shown]);
  // Answered, the card goes: the focus it had moves on to the composer.
  useLayoutEffect(() => {
    const el = ref.current;
    const area = el?.closest(`.${styles.composerArea}`);
    return () => {
      if (!el?.contains(document.activeElement) && document.activeElement !== document.body) return;
      requestAnimationFrame(() => {
        if (document.activeElement === document.body || !document.activeElement?.isConnected)
          area?.querySelector<HTMLElement>(".cm-content")?.focus({ preventScroll: true });
      });
    };
  }, []);
  return (
    <div ref={ref} className={styles.trayAsk}>
      <PermissionLine task={task} entry={entry} />
    </div>
  );
}

export function SessionComposer({
  task,
  focusRequest,
  focusRoot,
  entries,
  head,
  changes,
  commits,
  onOpenChanges,
  onOpenSubagent,
}: {
  task: AgentTask;
  focusRequest: number;
  focusRoot: RefObject<HTMLDivElement | null>;
  entries: AgentEntry[] | null;
  head: string | null;
  changes: AgentChange[] | null;
  commits: readonly AgentCommit[];
  onOpenChanges: () => void;
  onOpenSubagent: (id: string) => void;
}) {
  const { sendWith, whileRunning } = useAgentSettings();
  const project = useProject((s) => s.project);
  const composer = useAgents((s) => s.composers.get(task.id)) ?? emptyDraft();
  const providers = useAgents((s) => s.providers);
  const coordinates = task.swarm?.member === "coordinator";
  const mentions = useSwarmMentions(coordinates, task.swarm?.swarmId);
  const { recipient: replyProvider, handoff: changingAgent, choices } = replySettings(task, composer);
  const provider = providers.find((p) => p.id === replyProvider);
  const agentOptions = providers
    .filter((p) => p.installed || p.id === task.provider)
    .map((p) => ({
      value: p.id,
      label: p.name,
      icon: providerIcon(p.id, p.base),
      verbatim: true,
      disabled: !p.installed,
    }));
  const catalog = useAgents((s) => s.modelCatalogs.get(replyProvider));
  const requestingModels = useAgents((s) => s.modelRequests.has(replyProvider));
  const model = task.config.find((o) => o.category === "model");
  const catalogModel = (catalog?.config ?? provider?.config)?.find((o) => o.category === "model");
  const canRefreshModels =
    !changingAgent &&
    task.status !== "archived" &&
    (!!model || !!task.model || !!catalogModel) &&
    !!provider?.installed &&
    project?.trusted !== false;
  const pickerConfig = useMemo(() => {
    if (!canRefreshModels) return task.config;
    if (!model) {
      const recovered: AgentConfigOption =
        catalogModel === undefined
          ? {
              id: "model",
              name: "Model",
              description: null,
              category: "model",
              current: task.model,
              values: [],
              via: "option",
            }
          : { ...catalogModel, current: task.model ?? catalogModel.current };
      return [...task.config, recovered];
    }
    // The agent's current catalog is what a chat can switch to. The session's own list only
    // keeps the model it runs selectable when the catalog no longer offers it.
    const offered = catalogModel?.values;
    if (!offered?.length) return task.config;
    const kept = model.values.filter(
      (v) => (v.value === model.current || v.value === task.model) && !offered.some((o) => o.value === v.value),
    );
    return task.config.map((o) => (o === model ? { ...model, values: [...offered, ...kept] } : o));
  }, [task.config, task.model, model, model?.current, catalogModel, canRefreshModels]);
  const config = changingAgent ? draftConfig(provider, choices) : pickerConfig;
  const handoffModel = changingAgent ? config.find((o) => o.category === "model") : undefined;
  const selectedModel = handoffModel?.current ?? null;
  const unavailableModel =
    !!handoffModel &&
    choices.some(
      (c: AgentConfigChoice) => c.id === handoffModel.id && !handoffModel.values.some((v) => v.value === c.value),
    );
  const canDiscoverRecipient =
    changingAgent && provider?.installed && task.status !== "archived" && project?.trusted !== false;
  useEffect(() => {
    if (canDiscoverRecipient) void refreshModelsForProvider(replyProvider, false, selectedModel);
  }, [canDiscoverRecipient, replyProvider, selectedModel, project?.root]);
  const [sending, setSending] = useState(false);
  const configChange = useRef<{ loadingModel: boolean } | null>(null);
  const [configuring, setConfiguring] = useState<typeof configChange.current>(null);
  const [mcpOpenRequest, setMcpOpenRequest] = useState(0);
  const [skillsOpenRequest, setSkillsOpenRequest] = useState(0);
  const [memoryOpenRequest, setMemoryOpenRequest] = useState(0);
  const [assetFocus, setAssetFocus] = useState(0);
  useAutomationsSync();
  const sessionSchedules = useAutomations((s) => s.snapshot.sessionSchedules);
  const taskSchedules = useMemo(
    () => sessionSchedules.filter((sc) => sc.taskId === task.id),
    [sessionSchedules, task.id],
  );
  const rawAgentCommands = useAgentCommands(
    replyProvider,
    changingAgent ? null : task.id,
    changingAgent ? (provider?.commands ?? NO_COMMANDS) : task.commands,
  );
  const agentCommands = useMemo<AgentCommand[]>(() => {
    const builtins: AgentCommand[] = [
      {
        name: "loop",
        description: tx("Repeat a prompt in this session on an interval"),
        hint: "<10m|1h> <prompt>",
      },
      {
        name: "after",
        description: tx("Send a prompt later after a delay"),
        hint: "<15m|2h> <prompt>",
      },
      {
        name: "automate",
        description: tx("Create a persistent scheduled automation from this session"),
        hint: "<prompt>",
      },
    ];
    const existing = new Set(rawAgentCommands.map((c) => c.name));
    return [...rawAgentCommands, ...builtins.filter((b) => !existing.has(b.name))];
  }, [rawAgentCommands]);
  const busy = isBusy(task.status);
  const shellRunning = useAgents((s) => s.shellRunning.has(task.id));
  const queuedEdit = useAgents((s) => s.queuedEdits.get(task.id) ?? null);
  const canStop = busy || shellRunning;
  const [stopPhase, setStopPhase] = useStopPhase(task.id, canStop);
  const hasDraft = canSend(composer);
  const submitDisabled = !hasDraft || unavailableModel || sending || configuring !== null || task.status === "archived";
  const showStopButton = canStop || stopPhase === "pending" || stopPhase === "timedOut";
  const showSubmitButton = !showStopButton || hasDraft;
  // ↑ recalls this conversation's messages, newest first (excluding synthetic recovery turns).
  const history = useMemo(
    () => (entries ?? []).flatMap((e) => (e.type === "user" && !e.recovery && e.text ? [e.text] : [])).reverse(),
    [entries],
  );
  // Only a running turn of an agent that takes messages mid-turn can be steered: otherwise
  // "now" would cancel the turn, so the message waits for it instead.
  const steers =
    !changingAgent &&
    whileRunning === "steer" &&
    !!task.capabilities?.steer &&
    task.status === "running" &&
    (composer.images.length === 0 || !!task.capabilities.images);
  const canAlternate = busy && !changingAgent && (whileRunning === "queue" || steers);
  const altHeld = useAlternateModifier(canAlternate && hasDraft, sendWith);
  const defaultNow = steers;
  const effectiveNow = busy && canAlternate ? defaultNow !== altHeld : false;
  const submitLabel = !busy ? "Send" : effectiveNow ? (steers ? "Steer" : "Send now") : "Queue";
  const primaryKey = sendWith === "enter" ? "↵" : isMacHost() ? "⌘↵" : "Ctrl+↵";
  const alternateKey = sendWith === "enter" ? (isMacHost() ? "⌘↵" : "Ctrl+↵") : isMacHost() ? "⌘⇧↵" : "Ctrl+Shift+↵";
  // When holding the alternate modifier, the other action is triggered by releasing back to the primary shortcut.
  const altShortcut = altHeld ? primaryKey : alternateKey;
  const submitTooltip = !busy
    ? tx("Send")
    : !canAlternate
      ? tx("Queue")
      : effectiveNow
        ? steers
          ? tx`Steer (${altShortcut} to queue)`
          : tx`Send now (${altShortcut} to queue)`
        : steers
          ? tx`Queue (${altShortcut} to steer)`
          : tx`Queue (${altShortcut} to send now)`;
  const onStop = () => {
    if (stopPhase === "pending") return;
    setStopPhase("pending");
    void stopTask(task.id);
  };
  const onEditLastQueued = () => {
    const last = task.queue.at(-1);
    if (!last) return;
    void editQueued(task.id, last.id).catch((e: unknown) => {
      if (!isErrorKind(e, "outOfSync"))
        notifications().notify({ level: "error", title: "Couldn't update the queue", body: String(e) });
    });
  };
  const send = (now: boolean) => {
    if (!canSend(composer) || unavailableModel || sending || configChange.current || task.status === "archived") return;
    const rawSlashName = /^\/([a-z0-9_-]+)/i.exec(composer.text.trim())?.[1]?.toLowerCase();
    const providerOwnsSlash = !!rawSlashName && rawAgentCommands.some((c) => c.name.toLowerCase() === rawSlashName);
    const parsedSchedule =
      composer.images.length === 0 && !providerOwnsSlash ? parseScheduleSlashCommand(composer.text) : null;
    if (parsedSchedule) {
      if (parsedSchedule.kind === "automate") {
        clearQueuedEdit(task.id);
        updateComposer(task.id, emptyDraft());
        openAutomationDialog({ prefillPrompt: parsedSchedule.prompt, prefillSettings: task });
        return;
      }
      setSending(true);
      const kind =
        parsedSchedule.kind === "loop"
          ? ({ kind: "loop", intervalSecs: parsedSchedule.intervalSecs } as const)
          : ({ kind: "sendLater", runAtMs: Date.now() + parsedSchedule.delaySecs * 1000 } as const);
      void defaultAutomationsBackend
        .createSessionSchedule({
          taskId: task.id,
          prompt: scheduledPrompt(task, composer, parsedSchedule.prompt),
          kind,
        })
        .then(async () => {
          clearQueuedEdit(task.id);
          updateComposer(task.id, emptyDraft());
          await refreshAutomations();
        })
        .catch((e: unknown) =>
          notifications().notify({
            level: "error",
            title: "Couldn't schedule message",
            body: String(e),
          }),
        )
        .finally(() => setSending(false));
      return;
    }
    setSending(true);
    sendMessage(task.id, !changingAgent && now && (whileRunning !== "steer" || steers))
      .catch((e: unknown) =>
        notifications().notify({
          level: "error",
          title: "Couldn't send the message",
          body: String(e),
        }),
      )
      .finally(() => setSending(false));
  };
  const setOption = (id: string, value: string) => {
    if (changingAgent) {
      const changingModel = id === handoffModel?.id && value !== selectedModel;
      const retained = choices.filter(
        (c: AgentConfigChoice) =>
          c.id !== id && !(changingModel && config.some((o) => o.id === c.id && isPerModelOption(o))),
      );
      updateComposer(task.id, { targetProvider: replyProvider, targetConfig: [...retained, { id, value }] });
      return;
    }
    const pickerModel = pickerConfig.find((o) => o.category === "model");
    const changingModel = id === pickerModel?.id;
    const loadingModel = changingModel && !model?.values.some((v) => v.value === value);
    const pendingModel = model?.current != null && model.current !== task.model;
    const change = loadingModel || (changingModel && configChange.current) || pendingModel ? { loadingModel } : null;
    if (change) {
      configChange.current = change;
      setConfiguring(change);
    }
    void setTaskConfig(task.id, id, value)
      .catch((e: unknown) =>
        notifications().notify({
          level: "error",
          title: "Couldn't change the setting",
          body: String(e),
        }),
      )
      .finally(() => {
        if (change && configChange.current === change) {
          configChange.current = null;
          setConfiguring(null);
        }
      });
  };
  const openMcp = () => setMcpOpenRequest((n) => n + 1);
  const openSkills = () => setSkillsOpenRequest((n) => n + 1);
  const openMemory = () => setMemoryOpenRequest((n) => n + 1);
  const shown = useEditorShown();
  const effortAnnouncement = useEffortFocus(
    focusRoot,
    shown && task.status !== "archived",
    changingAgent ? config : task.config,
    setOption,
  );
  const background = (task.background ?? []).filter((b) => b.kind !== "local_agent");
  const hasBanners = task.status === "archived" || isWaitingForNetwork(task) || isInterrupted(task) || !!queuedEdit;
  return (
    <div className={styles.composerArea}>
      <Tray task={task} entries={entries}>
        <WorkingSubagents entries={entries} onOpen={onOpenSubagent} />
        {background.length > 0 && <BackgroundTasks key={task.id} task={task} running={background} />}
        {task.queue.length > 0 && <Queue task={task} />}
      </Tray>
      <SessionAssets task={task} entries={entries} head={head} onFocusComposer={() => setAssetFocus((n) => n + 1)} />
      {taskSchedules.length > 0 && <SessionScheduleStrip schedules={taskSchedules} />}
      {hasBanners && (
        <div className={styles.bannerStack} data-composer-banner-stack="">
          {task.status === "archived" && (
            <div className={clsx(styles.banner, styles.bannerNeutral)}>
              <span className={styles.bannerText}>
                <T>This task is archived. Unarchive it to continue the conversation.</T>
              </span>
              <IconButton
                icon="undo"
                title="Unarchive"
                onClick={() => void executeAction("agents.unarchiveTasks", [task.id])}
              />
            </div>
          )}
          {isWaitingForNetwork(task) && <WaitingForNetworkBanner task={task} />}
          {isInterrupted(task) && <InterruptedBanner task={task} />}
          {queuedEdit && <QueuedEditBanner taskId={task.id} hasStashed={!!queuedEdit.stashed} />}
        </div>
      )}
      <Composer
        id={task.id}
        mentions={mentions}
        focusRequest={focusRequest + assetFocus}
        placeholder={
          queuedEdit
            ? "Edit queued message"
            : !busy
              ? "Reply to the agent"
              : steers
                ? "Send into the agent's turn"
                : whileRunning === "steer"
                  ? "Queue a message for when the agent is done"
                  : sendWith === "enter"
                    ? "Queue a message for when the agent is done (⌘↵ sends it now)"
                    : "Queue a message for when the agent is done (⌘⇧↵ sends it now)"
        }
        root={task.cwd}
        projectRoot={task.projectRoot ?? project?.root ?? task.cwd}
        commands={agentCommands}
        history={history}
        config={changingAgent ? config : task.config}
        onConfig={setOption}
        onSubmit={send}
        onEditLastQueued={task.queue.length > 0 ? onEditLastQueued : undefined}
        onOpenMcp={openMcp}
        onOpenSkills={openSkills}
        onOpenMemory={openMemory}
        suggestions={!busy && !queuedEdit && task.status !== "archived" ? task.promptSuggestions : undefined}
        disabled={task.status === "archived"}
        addMenu={[
          { id: "mcp", label: "MCP Servers…", icon: "plugin", disabled: task.status === "archived", run: openMcp },
          { id: "skills", label: "Skills…", icon: "skills", disabled: task.status === "archived", run: openSkills },
          { id: "memory", label: "Memory…", icon: "memory", disabled: task.status === "archived", run: openMemory },
          { kind: "separator" },
          {
            id: "schedule",
            label: "Schedule or Loop Message",
            icon: "clock",
            disabled: task.status === "archived",
            submenu: scheduleMenuItems(task, composer),
          },
        ]}
        toolbar={
          <>
            {agentOptions.length > 1 && (
              <Select
                variant="ghost"
                aria-label="Choose Agent for Next Message"
                title="Choose Agent for Next Message"
                value={replyProvider}
                options={agentOptions}
                disabled={task.status === "archived" || sending}
                renderValue={
                  changingAgent ? undefined : (option) => option?.icon && <Icon name={option.icon} size={14} />
                }
                onChange={(id) => void executeAction("agents.chooseReplyAgent", { task: task.id, provider: id })}
              />
            )}
            <HermesProfilePicker provider={replyProvider} />
            <ConfigPickers
              key={replyProvider}
              config={config}
              onChange={setOption}
              modelRefresh={
                changingAgent && provider?.installed
                  ? {
                      draft: true,
                      refreshing: requestingModels || !!catalog?.refreshing,
                      loadingSettings:
                        !!selectedModel &&
                        !(catalog ?? provider).thoughtLevels?.[selectedModel] &&
                        (requestingModels || !!catalog?.refreshing),
                      retryAtMs: catalog?.retryAtMs ?? null,
                      error: requestingModels ? null : (catalog?.error ?? null),
                      onRefresh: () => void refreshModelsForProvider(replyProvider, true, selectedModel),
                    }
                  : canRefreshModels
                    ? {
                        refreshing: requestingModels || (catalog?.refreshing ?? false),
                        loadingSettings: configuring?.loadingModel,
                        retryAtMs: catalog?.retryAtMs ?? null,
                        error: requestingModels ? null : (catalog?.error ?? null),
                        onOpen: () => void refreshTaskModels(task.id, false),
                        onRefresh: () => void executeAction("agents.refreshModels", task.id),
                      }
                    : undefined
              }
            />
            <McpPicker
              swarm={!!task.swarm}
              provider={task.provider}
              overrides={task.mcpOverrides}
              disabled={task.status === "archived"}
              busy={busy}
              openRequest={mcpOpenRequest}
              hideTrigger
              onChange={(next) =>
                void setTaskMcpOverrides(task.id, next).catch((e: unknown) =>
                  notifications().notify({
                    level: "error",
                    title: "Couldn't change the setting",
                    body: String(e),
                  }),
                )
              }
            />
            <SkillsPicker
              provider={task.provider}
              overrides={task.skillOverrides}
              disabled={task.status === "archived"}
              busy={busy}
              openRequest={skillsOpenRequest}
              hideTrigger
              onChange={(next) =>
                void setTaskSkillOverrides(task.id, next).catch((e: unknown) =>
                  notifications().notify({
                    level: "error",
                    title: "Couldn't change the setting",
                    body: String(e),
                  }),
                )
              }
            />
            <MemoryPicker
              provider={task.provider}
              overrides={task.memoryOverrides}
              disabled={task.status === "archived"}
              busy={busy}
              openRequest={memoryOpenRequest}
              hideTrigger
              onChange={(next) =>
                void setTaskMemoryOverrides(task.id, next).catch((e: unknown) =>
                  notifications().notify({
                    level: "error",
                    title: "Couldn't change the setting",
                    body: String(e),
                  }),
                )
              }
            />
          </>
        }
        actions={
          <>
            <ComposerContextMeter task={task} onOpenMemory={task.status === "archived" ? undefined : openMemory} />
            {showSubmitButton && (
              <SubmitButton
                label={submitLabel}
                tooltip={submitTooltip}
                pending={sending}
                variant={submitLabel === "Queue" ? "ghost" : "primary"}
                disabled={submitDisabled}
                onClick={() => {
                  if (stopPhase === "landed") return;
                  send(effectiveNow);
                }}
              />
            )}
            {showStopButton && (
              <SubmitButton
                label={stopPhase === "pending" ? "Stopping…" : "Stop"}
                pending={stopPhase === "pending"}
                variant="secondary"
                disabled={stopPhase === "pending"}
                onClick={onStop}
              />
            )}
          </>
        }
      />
      <SessionStatus
        task={task}
        head={head}
        changes={changes}
        commits={commits}
        onOpenChanges={onOpenChanges}
        effortAnnouncement={effortAnnouncement}
      />
    </div>
  );
}

/** Messages waiting for the turn to end: send now, edit, or drop. */
const BACKGROUND_ICON: Record<string, IconName> = {
  local_bash: "terminal",
  monitor: "eye",
};

/** What the agent runs in the background; its subagents show as chips of their own. */
function BackgroundTasks({ task, running }: { task: AgentTask; running: AgentBackgroundTask[] }) {
  const tx = useTx();
  const [expanded, setExpanded] = useState(false);
  const grouped = running.length > 1;
  const fail = (e: unknown) =>
    notifications().notify({
      level: "error",
      title: "Couldn't stop the background task",
      body: String(e),
    });
  const rows =
    (!grouped || expanded) &&
    running.map((background) => (
      <div key={background.id} className={styles.backgroundTask}>
        <Icon name={BACKGROUND_ICON[background.kind] ?? "clock"} size={12} className={styles.muted} />
        <span className={styles.backgroundText} title={background.description}>
          {background.description || background.kind}
        </span>
        {background.startedMs != null && <Elapsed since={background.startedMs} />}
        {task.capabilities?.backgroundTasks && (
          <IconButton
            icon="stop"
            title="Stop"
            size="small"
            onClick={() => void stopBackgroundTask(task.id, background.id).catch(fail)}
          />
        )}
      </div>
    ));
  if (!grouped) return <div aria-label={tx("Running in the background")}>{rows}</div>;

  const label = tx("Background tasks · {count} running").replace("{count}", String(running.length));
  return (
    <div className={styles.background}>
      <div className={styles.activityStrip}>
        <button
          type="button"
          className={styles.activityChip}
          aria-expanded={expanded}
          title={label}
          onClick={() => setExpanded(!expanded)}
        >
          <Icon
            name="chevron-right"
            size={11}
            className={clsx(styles.activityChevron, expanded && styles.activityChevronOpen)}
          />
          <Icon name="terminal" size={12} />
          <span className={styles.activityChipText}>{label}</span>
        </button>
      </div>
      {expanded && <div className={styles.activityDrawer}>{rows}</div>}
    </div>
  );
}

function Queue({ task }: { task: AgentTask }) {
  const project = useProject((s) => s.project);
  const roots = {
    root: task.cwd,
    projectRoot: task.projectRoot ?? project?.root ?? task.cwd,
    members: project?.workspace?.projects,
  };
  return (
    <div className={styles.queue} aria-label={tx("Queued messages")}>
      {task.queue.map((q) => (
        <QueueRow key={q.id} task={task.id} item={q} text={queuedPromptText(q.prompt, roots)} />
      ))}
    </div>
  );
}

function QueuedEditBanner({ taskId, hasStashed }: { taskId: string; hasStashed: boolean }) {
  const [pending, setPending] = useState(false);
  return (
    <div className={styles.queuedEditBanner} role="status">
      <Icon name="edit" size={12} className={styles.muted} />
      <span className={styles.queuedEditLabel}>
        <T>Editing queued message</T>
        {hasStashed && (
          <span className={styles.queuedEditHint}>
            {" · "}
            <T>Draft preserved</T>
          </span>
        )}
      </span>
      <Button
        size="small"
        variant="ghost"
        disabled={pending}
        onClick={() => {
          setPending(true);
          void cancelQueuedEdit(taskId)
            .catch((e: unknown) =>
              notifications().notify({ level: "error", title: "Couldn't restore the queued message", body: String(e) }),
            )
            .finally(() => setPending(false));
        }}
      >
        <T>Cancel</T>
      </Button>
    </div>
  );
}

function QueueRow({ task, item, text }: { task: string; item: AgentQueued; text: string }) {
  const [pending, setPending] = useState(false);
  const target = useAgents(
    (s) => s.providers.find((p) => p.id === item.prompt.targetProvider)?.name ?? item.prompt.targetProvider,
  );
  async function run(action: (task: string, queued: string) => Promise<unknown>) {
    if (pending) return;
    setPending(true);
    try {
      await action(task, item.id);
    } catch (e) {
      // The backend already published the current queue when it found the item gone.
      if (!isErrorKind(e, "outOfSync"))
        notifications().notify({ level: "error", title: "Couldn't update the queue", body: String(e) });
    } finally {
      setPending(false);
    }
  }
  return (
    <div className={styles.queued}>
      <Icon name="pause" size={12} className={clsx(styles.muted, styles.queuedIcon)} />
      <span className={styles.queuedText} title={text || undefined}>
        {target && <strong>{text ? `${target} · ` : target}</strong>}
        {text || (!target && <T>Queued</T>)}
      </span>
      <span className={styles.queuedActions}>
        <IconButton icon="arrow-up" title="Send now" disabled={pending} onClick={() => void run(sendQueuedNow)} />
        <IconButton icon="edit" title="Edit" disabled={pending} onClick={() => void run(editQueued)} />
        <IconButton icon="close" title="Remove" disabled={pending} onClick={() => void run(removeQueued)} />
      </span>
    </div>
  );
}

/**
 * Compact context-window meter tucked into the composer's right rail; clicking it opens
 * the unified Session Info popover with cost, context breakdown, turn tokens and limits.
 */
function ComposerContextMeter({ task, onOpenMemory }: { task: AgentTask; onOpenMemory?: () => void }) {
  const show = useProject((s) => s.settings?.agents);
  const busy = isBusy(task.status);
  const now = useNow(60_000);
  const usage = show?.showContextUsage !== false ? task.usage : null;
  const reported = useAgents((s) => s.limits.get(task.provider));
  const limits = show?.showUsageLimits !== false ? (reported ?? []) : [];
  const cost = show?.showCost === true ? (task.usage?.cost ?? null) : null;
  const turnTokens = show?.showContextUsage !== false && !busy ? (task.stats?.tokens ?? null) : null;

  if (!usage && limits.length === 0 && !cost && !turnTokens) return null;

  return (
    <span className={styles.meters} data-composer-meters="">
      <ContextMeter
        key={task.id}
        task={task}
        usage={usage}
        limits={limits}
        cost={cost}
        turnTokens={turnTokens}
        now={now}
        onOpenMemory={onOpenMemory}
      />
    </span>
  );
}

function scheduledPrompt(task: AgentTask, composer: ComposerDraft, text: string) {
  return { targetProvider: task.provider, ...promptOf(task.id, { ...composer, text }) };
}

function scheduleMenuItems(task: AgentTask, composer: ComposerDraft): MenuItem[] {
  const draftText = composer.text;
  const hasDraft = !!draftText.trim();

  const scheduleDelayed = async (delaySecs: number) => {
    const text = draftText.trim();
    if (!text) return;
    try {
      await defaultAutomationsBackend.createSessionSchedule({
        taskId: task.id,
        prompt: scheduledPrompt(task, composer, text),
        kind: { kind: "sendLater", runAtMs: Date.now() + delaySecs * 1000 },
      });
      updateComposer(task.id, emptyDraft());
      await refreshAutomations();
    } catch (e: unknown) {
      notifications().notify({
        level: "error",
        title: "Couldn't schedule message",
        body: String(e),
      });
    }
  };

  const scheduleLoop = async (intervalSecs: number) => {
    const text = draftText.trim();
    if (!text) return;
    try {
      await defaultAutomationsBackend.createSessionSchedule({
        taskId: task.id,
        prompt: scheduledPrompt(task, composer, text),
        kind: { kind: "loop", intervalSecs },
      });
      updateComposer(task.id, emptyDraft());
      await refreshAutomations();
    } catch (e: unknown) {
      notifications().notify({
        level: "error",
        title: "Couldn't schedule message",
        body: String(e),
      });
    }
  };

  return [
    {
      kind: "item",
      id: "later-15m",
      label: "Send in 15 minutes",
      icon: "clock",
      disabled: !hasDraft,
      run: () => void scheduleDelayed(15 * 60),
    },
    {
      kind: "item",
      id: "later-1h",
      label: "Send in 1 hour",
      icon: "clock",
      disabled: !hasDraft,
      run: () => void scheduleDelayed(60 * 60),
    },
    {
      kind: "item",
      id: "later-tomorrow",
      label: "Send tomorrow at 09:00",
      icon: "clock",
      disabled: !hasDraft,
      run: () => {
        const next = new Date();
        next.setDate(next.getDate() + 1);
        next.setHours(9, 0, 0, 0);
        const delaySecs = Math.max(10, Math.round((next.getTime() - Date.now()) / 1000));
        void scheduleDelayed(delaySecs);
      },
    },
    { kind: "separator" },
    {
      kind: "item",
      id: "loop-10m",
      label: "Loop every 10 minutes (/loop 10m)",
      icon: "refresh",
      disabled: !hasDraft,
      run: () => void scheduleLoop(10 * 60),
    },
    {
      kind: "item",
      id: "loop-1h",
      label: "Loop every 1 hour (/loop 1h)",
      icon: "refresh",
      disabled: !hasDraft,
      run: () => void scheduleLoop(60 * 60),
    },
    { kind: "separator" },
    {
      kind: "item",
      id: "save-automation",
      label: "Save as Persistent Automation…",
      icon: "plus",
      run: () => {
        const prefill = draftText.trim();
        if (prefill) updateComposer(task.id, emptyDraft());
        openAutomationDialog({ prefillPrompt: prefill, prefillSettings: task });
      },
    },
  ];
}

function SessionScheduleStrip({ schedules }: { schedules: readonly SessionSchedule[] }) {
  return (
    <div className={autoStyles.sessionSchedules} data-testid="session-schedule-strip">
      {schedules.map((sc) => (
        <div key={sc.id} className={autoStyles.sessionScheduleRow} data-testid={`session-schedule-${sc.id}`}>
          <div className={autoStyles.sessionScheduleInfo}>
            <Icon name={sc.kind.kind === "loop" ? "refresh" : "clock"} size={12} />
            <strong>
              {sc.kind.kind === "loop" ? (
                <>
                  <T>Every</T> {formatLoopInterval(sc.kind.intervalSecs)}
                </>
              ) : (
                <>
                  <T>Send at</T> {formatShortTimestamp(sc.kind.runAtMs)}
                </>
              )}
            </strong>
            {sc.paused && (
              <span className={autoStyles.tag} title={sc.pausedReason ?? undefined}>
                <T>Paused</T>
              </span>
            )}
            <span className={autoStyles.sessionSchedulePrompt} title={sc.prompt.text}>
              {sc.prompt.text}
            </span>
            {sc.pausedReason && (
              <span className={autoStyles.fieldHint} style={{ color: "var(--warning)" }}>
                {sc.pausedReason}
              </span>
            )}
          </div>
          <div className={autoStyles.rowActions}>
            <IconButton
              icon="arrow-up"
              size="small"
              title="Send Now"
              onClick={() =>
                void defaultAutomationsBackend
                  .runSessionScheduleNow(sc.id)
                  .then(() => refreshAutomations())
                  .catch((e: unknown) =>
                    notifications().notify({
                      level: "error",
                      title: "Couldn't schedule message",
                      body: String(e),
                    }),
                  )
              }
            />
            <IconButton
              icon={sc.paused ? "resume" : "pause"}
              size="small"
              title={sc.paused ? "Resume" : "Pause"}
              onClick={() =>
                void defaultAutomationsBackend
                  .setSessionSchedulePaused(sc.id, !sc.paused)
                  .then(() => refreshAutomations())
                  .catch((e: unknown) =>
                    notifications().notify({
                      level: "error",
                      title: "Couldn't schedule message",
                      body: String(e),
                    }),
                  )
              }
            />
            <IconButton
              icon="close"
              size="small"
              title="Cancel Schedule"
              onClick={() =>
                void defaultAutomationsBackend
                  .deleteSessionSchedule(sc.id)
                  .then(() => refreshAutomations())
                  .catch((e: unknown) =>
                    notifications().notify({
                      level: "error",
                      title: "Couldn't schedule message",
                      body: String(e),
                    }),
                  )
              }
            />
          </div>
        </div>
      ))}
    </div>
  );
}
