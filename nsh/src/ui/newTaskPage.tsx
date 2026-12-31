/**
 * The New Task page, from the reference's `agents/HomeEditor.tsx`: an editor
 * tab titled `New Agent Task` holding the composer, not a tool window.
 *
 * Measured on the reference's web build at 1440x900: heading `What should the
 * agent do?`, a 680x61 message box whose placeholder reads `Describe a task. @
 * for files, / for commands`, then `Add Context`, `Agent`, `Model` and a `Start`
 * button, and `Isolation` (`Local`) with `Branch` (`main`) below.
 *
 * The Add Context menu carries the reference's `Attach File…` and
 * `Compare Models…` (the popup's checkbox list becomes one pick per attempt:
 * agent, then model), a compare row of two or more attempts runs through
 * `agent_create_batch` with the reference's `Run N Attempts` label, and the row
 * below picks where the session runs: `Isolation` (`Local` / `Worktree`, the
 * reference's rendered values) and the branch, over the same `vcs_branches` the
 * Git panel lists. A local pick switches the checkout as the reference's
 * checkout mode does; a worktree pick only names the base it starts from.
 */
import { effect, signal, Text, View, Scroll } from "nsh";
import { Button, Input, Menu, MenuItem, MenuSeparator } from "nsh/base";
import { pickOne } from "../ui/pickOne";
import { agentChoices, startTask } from "../panels/agents";
import { call, invoke } from "../platform/ipc";
import { projectRoot } from "../panels/projectRoot";

/** What the reference's composer placeholder reads, and its task heading. */
const HEADING = "What should the agent do?";
const PLACEHOLDER = "Describe a task. @ for files, / for commands";

/** A Git branch, `vcs_branches`' answer (the fields the picker reads). */
type Branch = { name: string; remote: boolean; current: boolean };

/** The branch the checkout is on, and whether the folder is one; null otherwise. */
const head = signal<string | null>(null);

/** Reads the checkout's branch, as the reference's where row does on load. */
async function refreshHead(): Promise<void> {
  try {
    const info = await call(invoke<{ head: string | null }>("vcs_branch_info", { repo: null }));
    head.set(info.head);
  } catch {
    head.set(null);
  }
}

/** A row's label, as the reference's `Agent` / `Model` / `Isolation` chips draw it. */
function Chip(props: { label: string; text: string; onPress?: () => void }) {
  return (
    <Button
      accessibilityLabel={props.label}
      onPress={props.onPress ?? (() => {})}
      class="flex-row items-center gap-1 px-2 rounded-md bg-bg-control"
      style={{ height: 24 }}
    >
      <Text class="text-[11px] text-fg">{props.text}</Text>
    </Button>
  );
}

/** The project's own name, as the reference's where row shows it. */
function projectLabel(): string {
  const root = projectRoot();
  return root ? root.slice(root.lastIndexOf("/") + 1) : "";
}

export function NewTaskPage() {
  effect(() => void refreshHead());
  const installed = () => agentChoices.providers().filter((p) => p.installed);
  const provider = () =>
    installed().find((p) => p.id === agentChoices.selected()) ?? installed()[0] ?? agentChoices.providers()[0];
  // The reference prints the provider's own reason when its CLI is missing.
  const refusal = () => (provider() && !provider()!.installed ? `${provider()!.name} was not found on PATH` : "");
  const chooseAgent = async () => {
    const picked = await pickOne<string>({
      title: "Choose Agent",
      items: installed().map((p) => ({ key: p.id, label: p.name, detail: p.id, value: p.id })),
      empty: "No agent provider is installed",
    });
    if (picked) agentChoices.choose(picked);
  };
  // The reference's Isolation options: `Local checkout` / `New worktree`,
  // drawn by its select as `Local` / `Worktree`.
  const chooseIsolation = async () => {
    const picked = await pickOne<string>({
      title: "Isolation",
      items: [
        { key: "local", label: "Local checkout", detail: "edits your files directly", value: "local" },
        { key: "worktree", label: "New worktree", detail: "away from your changes", value: "worktree" },
      ],
      empty: "",
    });
    if (picked) agentChoices.isolation.set(picked === "worktree" ? "worktree" : "local");
  };
  /**
   * The branch row: local isolation switches the checkout (the reference's
   * checkout mode, `vcs_checkout` as the Git panel sends it), a worktree picks
   * the branch it starts from (its base mode, drawn with `from`).
   */
  const chooseBranch = async () => {
    const title = agentChoices.isolation() === "worktree" ? "Base branch" : "Branch";
    let list: Branch[] = [];
    try {
      list = await call(invoke<Branch[]>("vcs_branches", { repo: null }));
    } catch {
      // Not a checkout: the picker reports there is nothing to pick.
    }
    const local = list.filter((b) => !b.remote);
    const remote = list.filter((b) => b.remote && !b.name.endsWith("/HEAD"));
    const picked = await pickOne<string>({
      title,
      items: [...local, ...remote].map((b) => ({
        key: b.name,
        label: b.name,
        detail: b.remote ? "remote" : undefined,
        value: b.name,
      })),
      empty: "No branches",
    });
    if (!picked) return;
    if (agentChoices.isolation() === "worktree") {
      agentChoices.baseBranch.set(picked);
      return;
    }
    try {
      await call(
        invoke<{ kind: string }>("vcs_checkout", {
          repo: null,
          branch: picked,
          create: false,
          options: null,
          shelfBatch: null,
        }),
      );
      await refreshHead();
    } catch {
      // A failed switch leaves the checkout as it was; the row still shows it.
    }
  };
  const compares = () => agentChoices.compareTargets();
  const branchText = () => (agentChoices.isolation() === "worktree" ? (agentChoices.baseBranch() ?? head()) : head());
  const start = () => {
    const text = agentChoices.draft().trim();
    if (text) void startTask(text);
  };
  return (
    <Scroll class="flex-1">
      <View class="flex-1 items-center gap-3 px-3 py-6">
        <Text class="text-[19px] font-semibold text-fg">{HEADING}</Text>
        <View class="gap-2" style={{ width: 680 }}>
          <View class="rounded-md border border-border bg-bg-field px-2 py-2" style={{ height: 61 }}>
            <Input
              value={agentChoices.draft()}
              placeholder={PLACEHOLDER}
              accessibilityLabel="Message"
              onChange={(e: { value: string }) => agentChoices.setDraft(e.value)}
              onSubmit={() => start()}
              class="flex-1 text-[12px] text-fg"
            />
          </View>
          <View class="flex-row items-center gap-1">
            <Menu
              placement="bottom"
              align="start"
              popupClass="rounded-md bg-bg-tooltip border border-border-tooltip py-1"
              popupStyle={{ minWidth: 160 }}
              trigger={<Chip label="Add Context" text="+" />}
            >
              <MenuItem onSelect={() => void agentChoices.attachFiles()} class="rounded-sm px-2 hover:bg-bg-tree-hover">
                <Text class="text-[12px] text-fg">Attach File…</Text>
              </MenuItem>
              <MenuItem
                onSelect={() => void agentChoices.pickCompareTarget()}
                class="rounded-sm px-2 hover:bg-bg-tree-hover"
              >
                <Text class="text-[12px] text-fg">Compare Models…</Text>
              </MenuItem>
              <If when={compares().length > 0}>
                <MenuSeparator class="my-1 h-px bg-border" />
                <MenuItem
                  onSelect={() => agentChoices.clearCompareTargets()}
                  class="rounded-sm px-2 hover:bg-bg-tree-hover"
                >
                  <Text class="text-[12px] text-fg">Exit model comparison</Text>
                </MenuItem>
              </If>
            </Menu>
            <Chip label="Agent" text={provider()?.name ?? "Agent"} onPress={() => void chooseAgent()} />
            <Chip label="Model" text={agentChoices.model() ?? "Model"} />
            <If when={compares().length >= 2}>
              <Chip
                label="Compare Models"
                text={`${compares().length} models`}
                onPress={() => void agentChoices.pickCompareTarget()}
              />
            </If>
            <View class="flex-1" />
            <Button accessibilityLabel="Start" onPress={start} class="px-2 rounded-md bg-accent" style={{ height: 24 }}>
              <Text class="text-[11px] text-fg-on-accent">
                {compares().length >= 2 ? `Run ${compares().length} Attempts` : "Start"}
              </Text>
            </Button>
          </View>
          {/* The reference's where row: the project, then where the session runs. */}
          <View class="flex-row items-center gap-1">
            <Text class="text-[11px] text-fg-secondary">{projectLabel()}</Text>
            <If when={!!head()}>
              <Chip
                label="Isolation"
                text={agentChoices.isolation() === "worktree" ? "Worktree" : "Local"}
                onPress={() => void chooseIsolation()}
              />
              <If when={agentChoices.isolation() === "worktree"}>
                <Text class="text-[11px] text-fg-secondary">from</Text>
              </If>
              <Chip
                label={agentChoices.isolation() === "worktree" ? "Base branch" : "Branch"}
                text={branchText() ?? "Branch"}
                onPress={() => void chooseBranch()}
              />
            </If>
          </View>
          <If when={!!refusal()}>
            <Text class="text-[11px] text-destructive">{refusal()}</Text>
          </If>
        </View>
      </View>
    </Scroll>
  );
}
