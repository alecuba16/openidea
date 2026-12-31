/**
 * The New Task page, from the reference's `agents/HomeEditor.tsx`: an editor
 * tab titled `New Agent Task` holding the composer, not a tool window.
 *
 * The geometry is the reference's own (`Home.module.css`, `Composer.module.css`):
 * a 680 wide column centred in the editor area with `padding: 24px 24px 12vh`,
 * an 18px heading with `margin: 0 0 10px`, then the composer box whose field
 * is `min(4.5em + 12px)` tall with the bar inside the box (padding
 * `4px 8px 8px`, gap 4). The bar's chips are the reference's ghost `Select`
 * shape: 24 tall, `padding: 0 4px 0 6px`, a 14px chevron and a 13px branch
 * glyph in the where row; Start is the `SubmitButton`'s 24x24 square with a
 * 14px arrow-up. Chip widths stay the nsh font's own: the reference's
 * 60.6/125.5 are its font's advance widths, not a rule to copy.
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
import { effect, signal, Text, View, Scroll, windowSize, token, Image, type JSX } from "nsh";
import { Button, Input, Menu, MenuItem, MenuSeparator, Tooltip } from "nsh/base";
import { pickOne } from "../ui/pickOne";
import { agentChoices, providerModelValues, startTask } from "../panels/agents";
import { call, invoke } from "../platform/ipc";
import { projectRoot } from "../panels/projectRoot";
import { iconFor } from "../workbench/icons";

/** What the reference's composer placeholder reads, and its task heading. */
const HEADING = "What should the agent do?";
const PLACEHOLDER = "Describe a task. @ for files, / for commands";

/** The reference's column width (`Home.module.css` `.inner`: `min(680px, 100%)`). */
const COLUMN_WIDTH = 680;
/** The composer's field floor: `calc(4.5em + 12px)` at the reference's 13px UI font. */
const FIELD_MIN_HEIGHT = 70.5;
/** The text's own floor inside the field: the wrap's 70.5 less the field's 10px top padding. */
const MESSAGE_HEIGHT = 60.5;
/** The reference's `.home` padding: `24px 24px 12vh`, the 12vh that lifts the block off centre. */
const HOME_PADDING_BOTTOM_VH = 12;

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

/** A small tooltip, the reference's `title` attributes on the bar's controls. */
function Hint(props: { text: string }) {
  return (
    <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
      <Text class="text-[11px] text-fg-secondary">{props.text}</Text>
    </Tooltip>
  );
}

/**
 * A chip in the reference's ghost `Select` shape: 24 tall, padded `0 4px 0 6px`,
 * its children `--space-1-5` apart, with the 14px chevron on the right
 * (`Select.module.css` `.ghost`). What it draws before the chevron is the
 * caller's: the Agent chip the provider's own 14px glyph, the Model chip its
 * placeholder grey text.
 */
function Chip(props: { label: string; hint?: string; onPress?: () => void; children?: JSX.Element; ghost?: boolean }) {
  return (
    <Button
      accessibilityLabel={props.label}
      onPress={props.onPress ?? (() => {})}
      class="flex-row items-center rounded-md hover:bg-bg-hover"
      style={{ height: 24, paddingLeft: 6, paddingRight: 4, gap: 6 }}
      tooltip={props.hint ? <Hint text={props.hint} /> : undefined}
    >
      {props.children}
      <Image
        src={iconFor("chevronDown")}
        style={{ width: 14, height: 14, tintColor: token(props.ghost ? "fg-muted" : "fg-secondary") }}
      />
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
  const chooseModel = async () => {
    const providerId = provider()?.id ?? null;
    const items = providerId ? await providerModelValues(providerId) : [];
    const picked = await pickOne<string>({
      title: "Start on which model?",
      items: items.map((m) => ({ key: m.value, label: m.label, detail: m.detail, value: m.value })),
      empty: "No models reported",
    });
    if (picked) agentChoices.model.set(picked);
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
  // The reference's `.home` padding: the block sits 12vh off true centre.
  const bottomPad = () => Math.round((windowSize().height * HOME_PADDING_BOTTOM_VH) / 100);
  return (
    <Scroll class="flex-1">
      <View
        class="flex-1 items-center"
        style={{
          paddingTop: 24,
          paddingLeft: 24,
          paddingRight: 24,
          paddingBottom: bottomPad(),
          justifyContent: "center",
        }}
      >
        {/* The reference's `.hero`: the heading alone, `margin: 0 0 10px`, 18px/500, 1.4 line height. */}
        <Text
          class="text-center"
          style={{ fontSize: 18, fontWeight: 500, lineHeight: 25.2, height: 25.2, marginBottom: 10 }}
        >
          {HEADING}
        </Text>
        <View
          style={{
            display: "flex",
            flexDirection: "column",
            width: COLUMN_WIDTH,
            gap: 8,
            paddingTop: 8,
            paddingBottom: 8,
            position: "relative",
          }}
        >
          {/* The reference's composer box: the field and, inside the box, the bar. */}
          <View class="rounded-lg bg-bg-field" style={{ minWidth: 0 }}>
            <View style={{ minHeight: FIELD_MIN_HEIGHT, paddingTop: 10 }}>
              <Input
                value={agentChoices.draft()}
                placeholder={PLACEHOLDER}
                accessibilityLabel="Message"
                onChange={(e: { value: string }) => agentChoices.setDraft(e.value)}
                onSubmit={() => start()}
                class="flex-1 text-fg"
                style={{ fontSize: 13, minHeight: MESSAGE_HEIGHT }}
              />
            </View>
            {/* The reference's `.bar`: `padding: 4px 8px 8px`, gap 4, one row of controls. */}
            <View
              class="flex-row items-center"
              style={{ paddingTop: 4, paddingLeft: 8, paddingRight: 8, paddingBottom: 8, gap: 4 }}
            >
              <Menu
                placement="bottom"
                align="start"
                popupClass="rounded-md bg-bg-tooltip border border-border-tooltip py-1"
                popupStyle={{ minWidth: 160 }}
                trigger={
                  <Button
                    accessibilityLabel="Add Context"
                    class="items-center justify-center rounded-md hover:bg-bg-hover"
                    style={{ width: 24, height: 24 }}
                    tooltip={<Hint text="Add Context" />}
                  >
                    <Image src={iconFor("plus")} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} />
                  </Button>
                }
              >
                <MenuItem
                  onSelect={() => void agentChoices.attachFiles()}
                  class="rounded-sm px-2 hover:bg-bg-tree-hover"
                >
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
              {/* The reference's `.toolbar` starts 4px past the leading group's end. */}
              <View class="flex-row items-center" style={{ marginLeft: 7, gap: 2 }}>
                <Chip label="Agent" hint={provider()?.name} onPress={() => void chooseAgent()}>
                  <Image src={iconFor("agents")} style={{ width: 14, height: 14 }} />
                </Chip>
                <Chip label="Model" hint="Model" onPress={() => void chooseModel()}>
                  <If when={!!agentChoices.model()} else={<Text class="text-[12px] text-fg-faint">Model</Text>}>
                    <Text class="text-[12px] text-fg-secondary">{agentChoices.model()}</Text>
                  </If>
                </Chip>
                <If when={compares().length >= 2}>
                  <Chip
                    label="Compare Models"
                    hint="Configure model comparison"
                    onPress={() => void agentChoices.pickCompareTarget()}
                  >
                    <Text class="text-[12px] text-fg-secondary">{compares().length} models</Text>
                  </Chip>
                </If>
              </View>
              <View class="flex-1" />
              <If
                when={compares().length >= 2}
                else={
                  <Button
                    accessibilityLabel="Start"
                    onPress={start}
                    class="items-center justify-center rounded-md bg-accent"
                    style={{ width: 24, height: 24 }}
                    tooltip={<Hint text="Start" />}
                  >
                    <Image
                      src={iconFor("arrow-up")}
                      style={{ width: 14, height: 14, tintColor: token("fg-on-accent") }}
                    />
                  </Button>
                }
              >
                <Button
                  accessibilityLabel="Start"
                  onPress={start}
                  class="flex-row items-center rounded-md bg-accent px-2"
                  style={{ height: 24, gap: 6 }}
                  tooltip={<Hint text="Start" />}
                >
                  <Image
                    src={iconFor("arrow-up")}
                    style={{ width: 14, height: 14, tintColor: token("fg-on-accent") }}
                  />
                  <Text class="text-[12px] text-fg-on-accent">Run {compares().length} Attempts</Text>
                </Button>
              </If>
            </View>
          </View>
          {/* The reference's where row: `padding: 0 8px`, gap 4, its 14px project glyph. */}
          <View class="flex-row items-center" style={{ paddingLeft: 8, paddingRight: 8, gap: 4 }}>
            <View class="flex-row items-center" style={{ height: 24, paddingLeft: 4, paddingRight: 4, gap: 6 }}>
              <Image src={iconFor("folder")} style={{ width: 14, height: 14, tintColor: token("fg-muted") }} />
              <Text class="text-[12px] text-fg-secondary truncate">{projectLabel()}</Text>
            </View>
            <If when={!!head()}>
              <Chip label="Isolation" hint="Isolation" onPress={() => void chooseIsolation()} ghost>
                <Text class="text-[12px] text-fg-secondary">
                  {agentChoices.isolation() === "worktree" ? "Worktree" : "Local"}
                </Text>
              </Chip>
              <Chip
                label={agentChoices.isolation() === "worktree" ? "Base branch" : "Branch"}
                hint={branchText() ?? undefined}
                onPress={() => void chooseBranch()}
                ghost
              >
                {/* The reference's `.branchTrigger`: its glyph, `from`, the name, `--space-1` apart. */}
                <View class="flex-row items-center" style={{ gap: 4 }}>
                  <Image src={iconFor("branch")} style={{ width: 13, height: 13, tintColor: token("fg-secondary") }} />
                  <If when={agentChoices.isolation() === "worktree"}>
                    <Text class="text-[12px] text-fg-faint">from</Text>
                  </If>
                  <Text class="text-[12px] text-fg-secondary truncate">{branchText() ?? "Branch"}</Text>
                </View>
              </Chip>
            </If>
          </View>
          <If when={!!refusal()}>
            {/* The reference's notes take no part in centring (HomeEditor.tsx:807): a
                0-height slot under the box, so the block stays put as notes come and go. */}
            <View style={{ position: "absolute", top: "100%", left: 4, right: 4 }}>
              <Text class="text-[12px] text-destructive">{refusal()}</Text>
            </View>
          </If>
        </View>
      </View>
    </Scroll>
  );
}
