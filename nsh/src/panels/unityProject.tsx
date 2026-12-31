/**
 * The Unity Project tool window: editor version, installed packages, assembly
 * definitions and diagnostics of the opened Unity project, ported from the
 * desktop `unity` feature's project-model view.
 *
 * The project decides its own relevance: `project_current`'s `unity` field is
 * set only for a Unity project, and without it the window shows its honest
 * "No Unity project" state instead of inventing one. The model itself comes
 * from `unity_project_model`, a cancellable read (`RequestId` +
 * `cancel_request`), exactly as the desktop view calls it. The pipeline line
 * under the header comes from `unity_pipeline_state`, whose `notConnected`
 * kind is the normal state when no Unity Editor has the project open.
 *
 * The Model / JSON tab pair is the reference's own (`UnityProjectModelView`
 * keeps it in the toolbar): the same two tabs over the same model, the JSON
 * one printing it pretty with the reference's two-space indent.
 *
 * Not ported yet, deliberately rather than faked:
 * `unity_editor_state`'s transport commands (`unity_editor_command`,
 * `unity_recompile_scripts`, `unity_capture_screenshot`, `unity_add_package`,
 * `debug_unity_processes`): they belong to the desktop's toolbar / status-item
 * and debugger surfaces, not to this window.
 */
import { effect, signal, List, Scroll, Text, token, View } from "nsh";
import { call, invoke, nextRequestId, onEvent } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { TabStrip } from "./panelTabs";
import { ToolWindowIconButton } from "./toolWindowChrome";
import refreshIcon from "../../assets/icons/refresh.svg";
import type { Panel } from "./types";

/** The header's two views over one model, the reference's own tab pair. */
type ViewTab = "model" | "json";

type UnityProjectInfo = {
  editorVersion: string | null;
  solutions: string[];
  projects: string[];
  package: string;
};

type ProjectInfo = { root: string; unity?: UnityProjectInfo | null } | null;

type UnityReference = {
  reference: string;
  kind: "guid" | "name";
  resolved: boolean;
  path: string | null;
  assembly: string | null;
  guid: string | null;
};

type UnityAssembly = {
  name: string;
  rootNamespace: string | null;
  path: string;
  guid: string | null;
  references: UnityReference[];
  includePlatforms: string[];
  excludePlatforms: string[];
  autoReferenced: boolean;
};

type UnityAssemblyRef = { path: string; guid: string | null; reference: UnityReference };

type UnityDiagnostic =
  | { kind: "missingMeta"; path: string }
  | { kind: "invalidMeta"; path: string; message: string }
  | { kind: "invalidDefinition"; path: string; message: string }
  | { kind: "unresolvedReference"; path: string; reference: string }
  | { kind: "duplicateAssemblyName"; name: string; paths: string[] };

type UnityPackage = { name: string; version: string; source: string | null; depth: number | null };

type UnityProjectModel = {
  editorVersion: string | null;
  packageSource: "lockfile" | "manifest" | null;
  packages: UnityPackage[];
  assemblies: UnityAssembly[];
  asmrefs: UnityAssemblyRef[];
  diagnostics: UnityDiagnostic[];
};

/** No pipeline service answers, it is restarting, or it reports play mode and compilation. */
type UnityPipelineState =
  | { kind: "notConnected" }
  | { kind: "reconnecting" }
  | { kind: "connected"; playMode: "stopped" | "playing" | "paused"; compiling: boolean; domainReload: boolean };

/** `{ type: "unityPipeline" }` events carry a fresh pipeline state. */
type UnityPipelineEvent = { type: "unityPipeline"; state: UnityPipelineState };

/** What a reference points at, when it resolved (the desktop's `referenceTarget`). */
function referenceTarget(reference: UnityReference): string {
  if (!reference.resolved) return "Unresolved";
  const parts: string[] = [];
  if (reference.assembly) parts.push(reference.assembly);
  if (reference.path) parts.push(reference.path);
  if (reference.guid) parts.push(`GUID:${reference.guid}`);
  return parts.join(" · ") || "Resolved";
}

/** Human-readable label for a model diagnostic (the desktop's `diagnosticText`). */
function diagnosticText(diagnostic: UnityDiagnostic): string {
  switch (diagnostic.kind) {
    case "missingMeta":
      return `Missing .meta file: ${diagnostic.path}`;
    case "invalidMeta":
      return `Invalid .meta file ${diagnostic.path}: ${diagnostic.message}`;
    case "invalidDefinition":
      return `Invalid assembly definition ${diagnostic.path}: ${diagnostic.message}`;
    case "unresolvedReference":
      return `Unresolved reference "${diagnostic.reference}" in ${diagnostic.path}`;
    case "duplicateAssemblyName":
      return `Duplicate assembly name "${diagnostic.name}": ${diagnostic.paths.join(", ")}`;
  }
}

function packageSourceLabel(source: UnityProjectModel["packageSource"]): string {
  if (source === "lockfile") return "Packages/packages-lock.json";
  if (source === "manifest") return "Packages/manifest.json";
  return "None";
}

/** Platform constraints written in an `.asmdef` (the desktop's `platformsText`). */
function platformsText(include: readonly string[], exclude: readonly string[]): string {
  if (!include.length && !exclude.length) return "All platforms";
  const parts: string[] = [];
  if (include.length) parts.push(`Include: ${include.join(", ")}`);
  if (exclude.length) parts.push(`Exclude: ${exclude.join(", ")}`);
  return parts.join("; ");
}

function pipelineLabel(state: UnityPipelineState | null): string {
  if (!state) return "";
  if (state.kind === "notConnected") return "Editor not connected";
  if (state.kind === "reconnecting") return "Editor reconnecting";
  const parts: string[] = [];
  parts.push(state.playMode === "stopped" ? "Stopped" : state.playMode === "playing" ? "Playing" : "Paused");
  if (state.compiling) parts.push("Compiling");
  if (state.domainReload) parts.push("Domain reload");
  return `Editor ${parts.join(", ")}`;
}

type Row =
  | { kind: "header"; key: string; text: string }
  | { kind: "field"; key: string; label: string; value: string; mono?: boolean }
  | { kind: "package"; key: string; name: string; version: string; detail: string | null }
  | { kind: "assembly"; key: string; text: string }
  | { kind: "reference"; key: string; depth: number; text: string; detail: string; resolved: boolean }
  | { kind: "asmref"; key: string; text: string }
  | { kind: "empty"; key: string; text: string }
  | { kind: "diagnostic"; key: string; text: string };

const isUnityProject = signal(false);
const model = signal<UnityProjectModel | null>(null);
const tab = signal<ViewTab>("model");
const pipeline = signal<UnityPipelineState | null>(null);
const failure = signal("");
const loading = signal(false);
let request: number | null = null;

function stop() {
  if (request === null) return;
  const id = request;
  request = null;
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
}

/** Reads the model; `refresh` drops the cached one first. */
async function load(refresh: boolean) {
  stop();
  failure.set("");
  if (refresh) model.set(null);
  loading.set(true);
  const id = nextRequestId();
  request = id;
  try {
    const result = await invoke<UnityProjectModel>("unity_project_model", { request: id });
    if (request !== id) return;
    request = null;
    if (result.status === "error") failure.set(result.error.message);
    else model.set(result.data);
  } catch (e) {
    if (request === id) failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    if (request === id) {
      request = null;
      loading.set(false);
    } else if (request === null) loading.set(false);
  }
}

async function loadPipeline() {
  try {
    pipeline.set(await call(invoke<UnityPipelineState>("unity_pipeline_state")));
  } catch {
    pipeline.set(null);
  }
}

/** The rows the window draws for a model (the desktop view's sections, in order). */
function rows(): Row[] {
  const m = model();
  if (!m) return [];
  const out: Row[] = [];
  out.push({ kind: "header", key: "project", text: "Project" });
  out.push({ kind: "field", key: "project:editor", label: "Editor version", value: m.editorVersion ?? "Unknown" });
  out.push({
    kind: "field",
    key: "project:source",
    label: "Packages from",
    value: packageSourceLabel(m.packageSource),
  });
  out.push({ kind: "header", key: "packages", text: `Packages (${m.packages.length})` });
  for (const pkg of m.packages) {
    const detail = [pkg.source ? `Source ${pkg.source}` : null, pkg.depth != null ? `Depth ${pkg.depth}` : null].filter(
      Boolean,
    );
    out.push({
      kind: "package",
      key: `package:${pkg.name}`,
      name: pkg.name,
      version: pkg.version,
      detail: detail.join(" ") || null,
    });
  }
  if (!m.packages.length)
    out.push({ kind: "empty", key: "packages:empty", text: "No installed packages were resolved." });
  out.push({ kind: "header", key: "assemblies", text: `Assembly definitions (${m.assemblies.length})` });
  for (const assembly of m.assemblies) {
    out.push({ kind: "assembly", key: `assembly:${assembly.path}`, text: assembly.name });
    out.push({ kind: "field", key: `assembly:${assembly.path}:path`, label: "Path", value: assembly.path, mono: true });
    out.push({
      kind: "field",
      key: `assembly:${assembly.path}:namespace`,
      label: "Root namespace",
      value: assembly.rootNamespace ?? "—",
    });
    out.push({
      kind: "field",
      key: `assembly:${assembly.path}:guid`,
      label: "GUID",
      value: assembly.guid ?? "—",
      mono: true,
    });
    out.push({
      kind: "field",
      key: `assembly:${assembly.path}:platforms`,
      label: "Platforms",
      value: platformsText(assembly.includePlatforms, assembly.excludePlatforms),
    });
    out.push({
      kind: "field",
      key: `assembly:${assembly.path}:autoreferenced`,
      label: "Auto referenced",
      value: assembly.autoReferenced ? "Yes" : "No",
    });
    for (const reference of assembly.references)
      out.push({
        kind: "reference",
        key: `assembly:${assembly.path}:${reference.reference}`,
        depth: 2,
        text: reference.reference,
        detail: `→ ${referenceTarget(reference)}`,
        resolved: reference.resolved,
      });
    if (!assembly.references.length)
      out.push({ kind: "empty", key: `assembly:${assembly.path}:norefs`, text: "No references." });
  }
  if (!m.assemblies.length) out.push({ kind: "empty", key: "assemblies:empty", text: "No .asmdef files were found." });
  out.push({ kind: "header", key: "asmrefs", text: ".asmref files" });
  for (const file of m.asmrefs) {
    out.push({ kind: "asmref", key: `asmref:${file.path}`, text: file.path });
    out.push({ kind: "field", key: `asmref:${file.path}:guid`, label: "GUID", value: file.guid ?? "—", mono: true });
    out.push({
      kind: "field",
      key: `asmref:${file.path}:reference`,
      label: "Reference",
      value: `${file.reference.reference} → ${referenceTarget(file.reference)}`,
      mono: true,
    });
  }
  if (!m.asmrefs.length) out.push({ kind: "empty", key: "asmrefs:empty", text: "No .asmref files were found." });
  out.push({ kind: "header", key: "diagnostics", text: `Diagnostics (${m.diagnostics.length})` });
  for (let i = 0; i < m.diagnostics.length; i++)
    out.push({ kind: "diagnostic", key: `diagnostic:${i}`, text: diagnosticText(m.diagnostics[i]) });
  if (!m.diagnostics.length) out.push({ kind: "empty", key: "diagnostics:empty", text: "No diagnostics." });
  return out;
}

function RowView(props: { row: Row }) {
  const row = props.row;
  const indent = row.kind === "reference" ? row.depth : 0;
  if (row.kind === "header")
    return (
      <View class="px-2" style={{ height: metrics.row, marginTop: 8 }}>
        {/* Section headers: `.section h3` inherits the base --fs-ui 13px and takes
            the 600 weight, in --fg-strong (ProjectModel.module.css:55-60). */}
        <Text class="text-[13px] font-semibold text-fg-strong truncate">{row.text}</Text>
      </View>
    );
  if (row.kind === "field")
    return (
      <View class="flex-row items-baseline gap-2 px-2" style={{ paddingLeft: 8 + indent * 12, marginBottom: 2 }}>
        {/* Field rows: fs-small 12px with the base 1.4 leading (16.8pt), dt
             fg-subtle / dd fg-secondary (ProjectModel.module.css:61-69), the
             mono values fs-code (.mono, ProjectModel.module.css:101-104). */}
        <Text class="text-[12px] text-fg-subtle" style={{ lineHeight: 16.8 }}>
          {row.label}
        </Text>
        <Text
          class="text-[12px] text-fg-secondary"
          style={{ lineHeight: 16.8, ...(row.mono ? { fontFamily: token("font-mono") } : {}) }}
        >
          {row.value}
        </Text>
      </View>
    );
  if (row.kind === "diagnostic")
    return (
      <View class="flex-row items-center px-2" style={{ height: metrics.row, paddingLeft: 8 + indent * 12 }}>
        {/* Diagnostics: fs-small 12px warning (ProjectModel.module.css:132-147). */}
        <Text class="text-[12px] text-warning truncate">{row.text}</Text>
      </View>
    );
  if (row.kind === "empty")
    return (
      <View class="flex-row items-center px-2 py-1" style={{ paddingLeft: 8 + indent * 12 }}>
        {/* Empty paragraphs: fs-small 12px fg-subtle (ProjectModel.module.css:150-153). */}
        <Text class="text-[12px] text-fg-subtle truncate">{row.text}</Text>
      </View>
    );
  if (row.kind === "reference")
    return (
      <View class="flex-row items-center gap-1 px-2" style={{ height: metrics.row, paddingLeft: 8 + indent * 12 }}>
        <Text class="text-[12px] truncate text-fg-secondary" style={{ fontFamily: token("font-mono") }}>
          {row.text}
        </Text>
        <Text class={`text-[12px] truncate ${row.resolved ? "text-fg-subtle" : "text-warning"}`}>{row.detail}</Text>
      </View>
    );
  if (row.kind === "package")
    return (
      <View class="flex-col px-2 py-1 border-b border-border">
        {/* Package rows: the name in mono, the version pulled to the row's end
             (`.packageLine`, ProjectModel.module.css:77-93). */}
        <View class="flex-row items-baseline justify-between gap-2">
          <Text class="text-[12px] text-fg truncate" style={{ fontFamily: token("font-mono") }}>
            {row.name}
          </Text>
          <Text class="text-[12px] text-fg">{row.version}</Text>
        </View>
        <If when={row.detail}>
          <Text class="text-[12px] text-fg-subtle truncate">{row.detail}</Text>
        </If>
      </View>
    );
  if (row.kind === "assembly")
    return (
      <View class="px-2 py-1">
        {/* Card titles: `.section h4` / `.card h4.mono`, 13px 600
             (ProjectModel.module.css:61-65, 105-108). */}
        <Text class="text-[13px] font-semibold text-fg truncate">{row.text}</Text>
      </View>
    );
  if (row.kind === "asmref")
    return (
      <View class="px-2 py-1">
        <Text class="text-[13px] font-semibold text-fg truncate" style={{ fontFamily: token("font-mono") }}>
          {row.text}
        </Text>
      </View>
    );
}

function UnityProjectPanel() {
  effect(() => {
    let live = true;
    void call(invoke<ProjectInfo>("project_current"))
      .then((info) => {
        if (!live) return;
        isUnityProject.set(!!info?.unity);
        if (info?.unity) void load(false);
        return undefined;
      })
      .catch((e) => failure.set(e instanceof Error ? e.message : String(e)));
    void loadPipeline();
    const off = onEvent("unityPipeline", (event) => {
      const e = event as UnityPipelineEvent;
      pipeline.set(e.state);
    });
    return () => {
      live = false;
      stop();
      off();
    };
  });
  return (
    <View class="flex-1">
      <If when={isUnityProject()}>
        <View
          style={{ height: metrics.toolwindowHeader }}
          class="flex-row items-center gap-2 px-2 border-b border-border"
        >
          <TabStrip
            items={[
              { id: "model", label: "Model" },
              { id: "json", label: "JSON" },
            ]}
            activeId={tab()}
            onSelect={(id) => tab.set(id as ViewTab)}
            testID="unity-project-model-tabs"
            accessibilityLabel="Unity project model views"
          />
          {/* The reference's toolbar: an `IconButton size="small"` Refresh
               (UnityProjectModelView.tsx:81-87), status at fs-ui 13px
               fg-secondary (global.css:90 base). */}
          <ToolWindowIconButton
            label="Refresh Unity Project Model"
            icon={refreshIcon}
            disabled={loading()}
            onPress={() => void load(true)}
          />
          <Text class="text-[13px] text-fg-secondary truncate flex-1">
            {pipelineLabel(pipeline()) || (loading() ? "Reading Unity project…" : "")}
          </Text>
        </View>
      </If>
      <View class="flex-1">
        <If when={isUnityProject()} else={<Text class="p-2 text-[12px] text-fg-subtle">No Unity project</Text>}>
          <If
            when={!!failure()}
            else={
              <If
                when={!!model()}
                else={<Text class="p-2 text-[12px] text-fg-subtle">{loading() ? "Loading…" : "No model"}</Text>}
              >
                <If
                  when={tab() === "json"}
                  else={
                    <List
                      each={rows()}
                      keyExtractor={(row) => row.key}
                      style={{ flex: 1 }}
                      empty={<Text class="p-2 text-[12px] text-fg-subtle">No Unity project model</Text>}
                    >
                      {(row) => <RowView row={row()} />}
                    </List>
                  }
                >
                  <Scroll
                    class="flex-1"
                    focusable
                    testID="unity-project-model-json"
                    accessibilityLabel="Unity project model JSON"
                    contentClass="p-2"
                  >
                    {/* The JSON view: fs-code 13px mono (ProjectModel.module.css:149-157). */}
                    <Text class="text-[13px] text-fg" style={{ fontFamily: token("font-mono") }}>
                      {JSON.stringify(model(), null, 2)}
                    </Text>
                  </Scroll>
                </If>
              </If>
            }
          >
            <View class="p-2">
              <Text class="text-[12px] text-danger">{failure()}</Text>
            </View>
          </If>
        </If>
      </View>
    </View>
  );
}

export const panel: Panel = {
  id: "unityProject",
  render: () => <UnityProjectPanel />,
};
