/**
 * Settings › Run configurations editor, ported from the reference's
 * `features/run/EditConfigsDialog.tsx`, reduced to what this port can save:
 * the list of configurations, a form for the selected one, and Add / Remove /
 * Copy. Saving goes through `run_save_configs`, which writes the user list to
 * `.openidea/run.toml` and records removed detected ids as suppressed.
 *
 * Not ported, said plainly: folders and drag-and-drop ordering, templates,
 * the per-type fields (module, JDK, build policy, coverage, before-launch
 * tasks), env files, and `.vscode/launch.json` import. A field this port does
 * not show is kept as loaded, so editing a detected config round-trips the
 * rest through `extras`. Editing one turns it into a user configuration that
 * overrides the detection, as the reference does; untouched detected configs
 * are never written.
 */
import { computed, signal, type JSX, Text, Scroll, View, Image, token } from "nsh";
import { Button, Dialog, Input, Tooltip } from "nsh/base";
import { centreMargin } from "./dialogPlacement";
import { bindDialogEscape } from "./dialogEscape";
import { fieldStyle } from "./fieldStyle";
import { call, invoke } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { iconFor } from "../workbench/icons";
import { argsText, copyName, envText, newConfig, parseArgs, parseEnv, savePayload } from "../editor/runConfigEdit";
import { configs as runConfigs, reloadConfigs } from "../panels/run";

type RunConfig = ReturnType<typeof runConfigs>[number];

const open = signal(false);
const draft = signal<readonly RunConfig[]>([]);
// Escape: the default keymap binds the key to `toolwindow.focusEditor`, so
// the dialog holds it itself while it is open (dialogEscape.ts says why).
bindDialogEscape(
  () => open(),
  () => open.set(false),
);

const selectedId = signal<string | null>(null);
const argsDraft = signal<string | null>(null);
const envDraft = signal<string | null>(null);
const failure = signal("");
const saving = signal(false);

const selected = computed(() => draft().find((c) => c.id === selectedId()) ?? null);

/** Selects a row, dropping the typed arguments and environment of the last one. */
function select(id: string | null) {
  selectedId.set(id);
  argsDraft.set(null);
  envDraft.set(null);
}

/** Opens the editor on a configuration by id, or on the list's first one. */
export async function openRunConfigEditor(id?: string) {
  await reloadConfigs();
  draft.set([...runConfigs()]);
  select(id ?? runConfigs()[0]?.id ?? null);
  failure.set("");
  open.set(true);
}

/** The configs with `id` replaced by `patch`, keeping the rest. */
function replaceConfig(list: readonly RunConfig[], id: string, patch: Partial<RunConfig>): readonly RunConfig[] {
  return list.map((c) => (c.id === id ? ({ ...c, ...patch } as RunConfig) : c));
}

/** Saves the draft: the user configurations go to the server (detected ones are
 *  regenerated, so only those the user made), which suppresses the detected
 *  ones that were removed. */
async function saveRunConfigs(list: readonly RunConfig[], removedDetected: readonly string[]) {
  await call(invoke("run_save_configs", { configs: list, removedDetectedIds: [...removedDetected] }));
  await reloadConfigs();
}

/** One labelled form row, as the reference's `Field` is. */
function Field(props: { label: string; children: JSX.Element }) {
  return (
    <View class="gap-0.5">
      <Text class="text-[11px] text-fg-secondary">{props.label}</Text>
      {props.children}
    </View>
  );
}

export function RunConfigDialog() {
  const edit = (patch: Partial<RunConfig>) => {
    const current = selected();
    if (!current) return;
    // Edited, a detected configuration becomes the user's own: the backend
    // never writes detections, and one is regenerated from the project.
    draft.set(replaceConfig(draft(), current.id, { ...patch, detected: false }));
  };
  const add = () => {
    const list = draft();
    const kind = "shell";
    const created = newConfig(
      kind,
      "Run",
      list.map((c) => c.id),
    );
    draft.set([...list, created as RunConfig]);
    select(created.id);
  };
  const duplicate = () => {
    const current = selected();
    if (!current) return;
    const list = draft();
    const name = copyName(current, (n) => list.some((c) => c.name === n));
    const copy = {
      ...current,
      id: newConfig(
        current.kind,
        name,
        list.map((c) => c.id),
      ).id,
      name,
      detected: false,
    } as RunConfig;
    draft.set([...list, copy]);
    select(copy.id);
  };
  const remove = () => {
    const current = selected();
    if (!current) return;
    const list = draft().filter((c) => c.id !== current.id);
    draft.set(list);
    select(list[0]?.id ?? null);
  };
  const save = async () => {
    if (saving()) return;
    saving.set(true);
    failure.set("");
    try {
      const payload = savePayload(draft(), runConfigs());
      await saveRunConfigs(payload.configs, payload.removedDetectedIds);
      open.set(false);
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      failure.set(message);
      notify({ kind: "error", text: message });
    } finally {
      saving.set(false);
    }
  };
  return (
    <Dialog
      open={open()}
      onOpenChange={(e) => {
        if (!e.open) open.set(false);
      }}
      accessibilityLabel="Run configurations"
      class="bg-popover rounded-md border border-border"
      style={{ width: 720, height: 520, ...centreMargin(720, 520) }}
    >
      <View class="flex-row gap-3 p-3" style={{ width: 700, height: 500 }}>
        <View class="gap-1" style={{ width: 240 }}>
          <View class="flex-row gap-0.5">
            <View
              role="button"
              accessibilityLabel="Add New Configuration"
              onPress={add}
              tooltip={
                <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
                  <Text class="text-[11px] text-fg-tooltip">Add New Configuration</Text>
                </Tooltip>
              }
              class="flex items-center justify-center rounded-sm hover:bg-bg-hover"
              style={{ width: 20, height: 20 }}
            >
              <Image src={iconFor("plus")} style={{ width: 14, height: 14, tintColor: token("fg-icon") }} />
            </View>
            <View
              role="button"
              accessibilityLabel="Copy Configuration"
              accessibilityState={{ disabled: !selected() }}
              onPress={selected() ? duplicate : undefined}
              tooltip={
                <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
                  <Text class="text-[11px] text-fg-tooltip">Copy Configuration</Text>
                </Tooltip>
              }
              class="flex items-center justify-center rounded-sm hover:bg-bg-hover"
              style={{ width: 20, height: 20 }}
            >
              <Image src={iconFor("copy")} style={{ width: 13, height: 13, tintColor: token("fg-icon") }} />
            </View>
            <View
              role="button"
              accessibilityLabel="Remove Configuration"
              accessibilityState={{ disabled: !selected() }}
              onPress={selected() ? remove : undefined}
              tooltip={
                <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
                  <Text class="text-[11px] text-fg-tooltip">Remove Configuration</Text>
                </Tooltip>
              }
              class="flex items-center justify-center rounded-sm hover:bg-bg-hover"
              style={{ width: 20, height: 20 }}
            >
              <Image src={iconFor("trash")} style={{ width: 14, height: 14, tintColor: token("fg-icon") }} />
            </View>
          </View>
          <Scroll class="flex-1">
            <View class="gap-0.5">
              <Each of={draft()} key={(c: RunConfig) => c.id}>
                {(c: () => RunConfig) => (
                  <Button
                    accessibilityLabel={c().name}
                    onPress={() => select(c().id)}
                    class={c().id === selectedId() ? "rounded-sm bg-accent-soft px-2 py-1" : "rounded-sm px-2 py-1"}
                  >
                    <Text class="text-[12px] text-fg truncate">{`${c().name}${c().detected ? " (detected)" : ""}`}</Text>
                  </Button>
                )}
              </Each>
            </View>
          </Scroll>
        </View>
        <View class="gap-1" style={{ width: 440 }}>
          <If
            when={!!selected()}
            else={<Text class="text-[12px] text-fg-secondary">Select a configuration to edit</Text>}
          >
            <View class="gap-1">
              <Field label="Name">
                <Input
                  value={selected()?.name ?? ""}
                  accessibilityLabel="Configuration name"
                  style={fieldStyle}
                  onChange={(e: { value: string }) => edit({ name: e.value })}
                />
              </Field>
              <Field label="Kind">
                <Input
                  value={selected()?.kind ?? ""}
                  accessibilityLabel="Configuration kind"
                  style={fieldStyle}
                  onChange={(e: { value: string }) => edit({ kind: e.value })}
                />
              </Field>
              <Field label="Command">
                <Input
                  value={selected()?.command ?? ""}
                  accessibilityLabel="Configuration command"
                  style={fieldStyle}
                  onChange={(e: { value: string }) => edit({ command: e.value })}
                />
              </Field>
              <Field label="Arguments">
                <Input
                  value={argsDraft() ?? argsText(selected()?.args ?? [])}
                  accessibilityLabel="Configuration arguments"
                  style={fieldStyle}
                  onChange={(e: { value: string }) => {
                    argsDraft.set(e.value);
                    edit({ args: parseArgs(e.value) });
                  }}
                />
              </Field>
              <Field label="Working directory">
                <Input
                  value={selected()?.cwd ?? ""}
                  placeholder="Project root"
                  accessibilityLabel="Configuration working directory"
                  style={fieldStyle}
                  onChange={(e: { value: string }) => edit({ cwd: e.value.trim() || null })}
                />
              </Field>
              <Field label="Environment (KEY=value per line)">
                <Input
                  multiline
                  value={envDraft() ?? envText(selected()?.env ?? {})}
                  accessibilityLabel="Configuration environment"
                  onChange={(e: { value: string }) => {
                    envDraft.set(e.value);
                    edit({ env: parseEnv(e.value) });
                  }}
                />
              </Field>
              <If when={!!selected()?.detected}>
                <Text class="text-[11px] text-fg-secondary">
                  Detected from the project. Changes are saved as a user configuration that overrides it.
                </Text>
              </If>
            </View>
          </If>
          <If when={!!failure()}>
            <Text class="text-[11px] text-destructive">{failure()}</Text>
          </If>
          <View class="flex-1" />
          <View class="flex-row gap-3 justify-end">
            <Button
              accessibilityLabel="Cancel"
              onPress={() => open.set(false)}
              class="h-7 rounded-md bg-bg-control px-4"
            >
              <Text class="text-[13px] text-fg">Cancel</Text>
            </Button>
            <Button
              accessibilityLabel="Save run configurations"
              disabled={saving()}
              onPress={() => void save()}
              class="h-7 rounded-md bg-accent px-4"
            >
              <Text class="text-[13px] text-fg-on-accent">Save</Text>
            </Button>
          </View>
        </View>
      </View>
    </Dialog>
  );
}
