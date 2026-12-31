/**
 * Rows for the two settings groups whose tree value is an empty map on a
 * fresh home: `languageServers` and `tools`. The tree alone says nothing
 * there, but the backend has commands that list what those pages are about
 * (`lsp_servers`, `languages`, `tools_list`), so this module turns those
 * answers into rows the dialog draws instead of its empty-page text.
 *
 * Every row that offers an edit goes back through `settings_set` with the
 * dotted key the backend resolves (`languageServers.rust-analyzer.enabled`,
 * keyed by the server name `ide-host/src/project.rs` reads), the same lever
 * the generic leaves pull, and the row's state is read back from the tree
 * through `valueAt`, so it follows a write the way a leaf does. A command
 * that fails or a project that is closed leaves the page as the generic
 * tree drew it: the catch is silent because the error belongs to no setting.
 *
 * The plugins page stays with the dialog's own `No local plugin packages`:
 * the backend's `plugin_list` is an honest empty stub, so nothing here may
 * pretend packages exist. The seven array groups keep the reference's own
 * empty-state sentence (`emptyArrayNote`) rather than a blank pane.
 */
import { signal, Text, View } from "nsh";
import { Checkbox, Input } from "nsh/base";
import { fieldStyle } from "./fieldStyle";
import { call, invoke } from "../platform/ipc";

/** `lsp_servers`: a server the project has needed, running or not. */
export type ServerRow = {
  name: string;
  label: string | null;
  languages: string[];
  status: string;
};

/** `languages`: the id, name and server names of one language definition. */
export type LanguageRow = { id: string; name: string; languageServers: string[] };

/** `tools_list`: one tool entry, the fields the page reads. */
export type ToolRow = { name: string; displayName: string; command: string; languages: string[]; status: string };

/** The servers the project has needed, empty until `lsp_servers` answers. */
export const servers = signal<ServerRow[]>([]);

/** The language definitions, the ones a server could be defined for. */
export const languageDefs = signal<LanguageRow[]>([]);

/** The tools `tools_list` reports, empty until it answers. */
export const tools = signal<ToolRow[]>([]);

/** Whether each command answered, so a page may draw rows at all. */
export const serversKnown = signal(false);
export const languagesKnown = signal(false);
export const toolsKnown = signal(false);

function asArray(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

function asString(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function field(row: unknown, key: string): unknown {
  return (row as Record<string, unknown> | null)?.[key];
}

/** Reads the three commands once; a refusal leaves every signal empty. */
export async function loadPages(): Promise<void> {
  const [serversAnswer, languagesAnswer, toolsAnswer] = await Promise.all([
    call(invoke<unknown>("lsp_servers")).catch(() => null),
    call(invoke<unknown>("languages")).catch(() => null),
    call(invoke<unknown>("tools_list")).catch(() => null),
  ]);
  if (serversAnswer) {
    servers.set(
      asArray(serversAnswer).map((s) => ({
        name: asString(field(s, "name")),
        label: field(s, "label") == null ? null : asString(field(s, "label")),
        languages: asArray(field(s, "languages")).map(asString),
        status: asString(field(s, "status")),
      })),
    );
    serversKnown.set(true);
  }
  if (languagesAnswer) {
    languageDefs.set(
      asArray(languagesAnswer).map((l) => ({
        id: asString(field(l, "id")),
        name: asString(field(l, "name")),
        languageServers: asArray(field(l, "languageServers")).map(asString),
      })),
    );
    languagesKnown.set(true);
  }
  if (toolsAnswer) {
    tools.set(
      asArray(toolsAnswer).map((t) => ({
        name: asString(field(t, "name")),
        displayName: asString(field(t, "displayName")),
        command: asString(field(t, "command")),
        languages: asArray(field(t, "languages")).map(asString),
        status: asString(field(t, "status")),
      })),
    );
    toolsKnown.set(true);
  }
}

/** The server status names, as `ServerStatus` serializes them (camelCase). */
const SERVER_STATUS: Record<string, string> = {
  starting: "Starting",
  ready: "Ready",
  busy: "Busy",
  crashed: "Crashed",
  stopped: "Stopped",
  missing: "Missing",
  misconfigured: "Misconfigured",
};

/** `Ready` and friends, an unknown status verbatim. */
export function serverStatusText(status: string): string {
  return SERVER_STATUS[status] ?? status;
}

/** The name a server row shows: its display label, else the definition name. */
export function serverDisplayName(server: ServerRow): string {
  return server.label || server.name;
}

/**
 * The settings key of a tool: the executable the IDE launches, which is how
 * the backend keys `tools` (`ide-tools` reads settings as command to path).
 */
export function toolKey(tool: ToolRow): string {
  return tool.command;
}

/** The languages a server row lists: its own, else those whose definition names it. */
export function languagesOfServer(server: ServerRow, defs: readonly LanguageRow[]): string[] {
  if (server.languages.length) return server.languages;
  return defs.filter((d) => d.languageServers.includes(server.name)).map((d) => d.id);
}

/** Whether a page name is one this module enriches. */
export function isEnrichedPage(name: string): boolean {
  return name === "languageServers" || name === "tools";
}

/** Whether the page has anything to draw beyond the generic tree. */
export function hasRows(page: string): boolean {
  if (page === "languageServers") return serversKnown() || languagesKnown();
  if (page === "tools") return toolsKnown();
  return false;
}

/**
 * The reference's own empty-state sentence for a group whose value is an
 * empty array, or `null` when the group has something to show. The words
 * come from the reference's settings pages (`JsonSchemasBody.tsx` and
 * friends); `ssh` keeps its configs in an object, so its array is nested.
 */
const ARRAY_EMPTY_TEXT: Record<string, string> = {
  externalTools: "No external tools. Click + to add one.",
  jsonSchemas: "No schema mappings. Click + to add one.",
  quickLists: "No quick lists. Click + to add one.",
  runTargets: "No run targets. Click + to add one.",
  scopes: "No scopes. Click + to add one.",
  toolchains: "Not saved yet: until a toolchain is edited or added, the tools found on PATH are used.",
  ssh: "No SSH configurations. Click + to add one.",
};

/** The sentence for a group with an empty list, or `null` when it has entries. */
export function emptyArrayNote(name: string, value: unknown): string | null {
  if (!(name in ARRAY_EMPTY_TEXT)) return null;
  const list = name === "ssh" ? field(value, "configs") : value;
  return Array.isArray(list) && list.length === 0 ? ARRAY_EMPTY_TEXT[name] : null;
}

/**
 * The page body the enriched groups draw in place of the generic sections.
 * `valueAt` reads the settings tree (so a row follows a write), `write` goes
 * through the dialog's `settings_set` leaf path.
 */
export function PageRows(props: {
  page: string;
  valueAt: (path: string) => unknown;
  write: (path: string, value: string) => Promise<void>;
}) {
  return (
    <View class="gap-1">
      <If when={props.page === "languageServers"}>
        <LanguageServersPage valueAt={props.valueAt} write={props.write} />
      </If>
      <If when={props.page === "tools"}>
        <ToolsPage valueAt={props.valueAt} write={props.write} />
      </If>
    </View>
  );
}

/**
 * One row per server: its name, the languages it serves, its status, and an
 * enabled checkbox. The checkbox reads `languageServers.<name>.enabled`
 * from the tree, defaulting to enabled when the key is absent (the
 * backend's own default), and a flip writes that key back.
 */
function LanguageServersPage(props: {
  valueAt: (path: string) => unknown;
  write: (path: string, value: string) => Promise<void>;
}) {
  return (
    <View class="gap-0.5">
      <Each of={servers()} key={(s: ServerRow) => s.name}>
        {(s: () => ServerRow) => {
          const path = () => `languageServers.${s().name}.enabled`;
          const enabled = () => props.valueAt(path()) !== false;
          return (
            <View class="flex-row items-center gap-2 py-1">
              <View class="flex-1">
                <Text class="text-[12px] text-fg">{serverDisplayName(s())}</Text>
                <Text class="text-[10px] text-fg-secondary">
                  {languagesOfServer(s(), languageDefs()).join(", ") || "no language"}
                </Text>
              </View>
              <Text class="text-[11px] text-fg-secondary">{serverStatusText(s().status)}</Text>
              <Checkbox
                checked={enabled()}
                class="h-4 w-4"
                accessibilityLabel={`Enabled ${serverDisplayName(s())}`}
                onChange={(e: { checked: boolean }) => void props.write(path(), JSON.stringify(e.checked))}
              />
            </View>
          );
        }}
      </Each>
      <If when={serversKnown() && servers().length === 0}>
        <Text class="py-2 text-[11px] text-fg-secondary">No language server has started for this project</Text>
      </If>
      <If when={languagesKnown() && languageDefs().length > 0}>
        <Text class="pt-2 pb-1 text-[11px] font-semibold text-fg-secondary">Languages a server could serve</Text>
        <Text class="text-[11px] text-fg-secondary">
          {languageDefs()
            .map((d) => d.id)
            .join(", ")}
        </Text>
      </If>
    </View>
  );
}

/**
 * One row per tool: its display name, the languages using it, its status,
 * and a path input. The input reads `tools.<command>.path` from the tree
 * (empty means auto-detect) and a submitted path writes it back.
 */
function ToolsPage(props: {
  valueAt: (path: string) => unknown;
  write: (path: string, value: string) => Promise<void>;
}) {
  return (
    <View class="gap-0.5">
      <Each of={tools()} key={(t: ToolRow) => toolKey(t)}>
        {(t: () => ToolRow) => {
          const path = () => `tools.${toolKey(t())}.path`;
          const saved = () => {
            const v = props.valueAt(path());
            return typeof v === "string" ? v : "";
          };
          return (
            <View class="flex-row items-center gap-2 py-1">
              <View class="flex-1">
                <Text class="text-[12px] text-fg">{t().displayName}</Text>
                <Text class="text-[10px] text-fg-secondary">{t().languages.join(", ") || t().command}</Text>
              </View>
              <Text class="text-[11px] text-fg-secondary">{t().command}</Text>
              <Input
                class="w-[160px]"
                style={fieldStyle}
                value={saved()}
                placeholder="auto-detect"
                accessibilityLabel={`Path for ${t().displayName}`}
                onSubmit={(e: { text: string }) => void props.write(path(), JSON.stringify(e.text))}
              />
            </View>
          );
        }}
      </Each>
      <If when={toolsKnown() && tools().length === 0}>
        <Text class="py-2 text-[11px] text-fg-secondary">No tools reported</Text>
      </If>
    </View>
  );
}
