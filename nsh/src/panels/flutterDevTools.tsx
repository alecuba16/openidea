/**
 * The four Flutter DevTools tool windows the reference registers while the
 * project is a Flutter one (`src/features/debugger/flutter/devTools.ts`'s
 * `DEVTOOLS_WINDOWS`): Deep Links, DevTools, DevTools Extensions and
 * Inspector. One page of the project's DevTools server each, embedded the way
 * the reference embeds them (`ide=OpenIDEA`, `embedMode`, `hide`, the shell's
 * theme), over the `flutter_devtools_url` command that starts the server.
 *
 * The same rule as the Widget Preview window: the pubspec's `sdk: flutter`
 * decides whether the window has something to show, a failed or exited server
 * only starts again on the next request (Refresh re-asks for the URL rather
 * than reloading a dead page), and a loaded page keeps its own look.
 *
 * Not ported, deliberately rather than faked: the per-app tab strip the
 * Inspector's `each` mode needs (no VM Service events reach this shell), the
 * background-colour look parameter (this shell reads no computed style), and
 * the stripe-only-on-first-open rule (the stripe shows every window).
 */
import { colorScheme, effect, signal, Text, View, WebView } from "nsh";
import { Button } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { projectRoot } from "./project";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

/** The reference's `isFlutterPubspec`: the run and debug backends' rule too. */
const isFlutterPubspec = (text: string) => text.includes("sdk: flutter");

const flutter = signal<boolean | null>(null);
const starting = signal(false);
const failure = signal("");

/** One window's live state, keyed by the tool window id. */
type WindowState = { url: string };
const urls = signal<Record<string, WindowState>>({});

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Reads the root `pubspec.yaml`, as the reference's registration check does. */
async function checkProject() {
  const root = projectRoot();
  if (!root) {
    flutter.set(null);
    return;
  }
  try {
    const text = await call(invoke<string>("fs_read_text", { path: `${root}/pubspec.yaml` }));
    flutter.set(isFlutterPubspec(text));
  } catch {
    flutter.set(false);
  }
}

/** The reference's `devToolsUrl`, one window's page on the DevTools server. */
export function devToolsUrl(server: string, window: { page: string; hide?: string }): string {
  const query = new URLSearchParams({ ide: "OpenIDEA", embedMode: window.hide ? "many" : "one", theme: colorScheme() });
  if (window.hide) query.set("hide", window.hide);
  return `${server}/${window.page}?${query}`;
}

/** Asks the backend for the DevTools server; Refresh re-asks it. */
async function loadUrl(id: string) {
  failure.set("");
  starting.set(true);
  try {
    const server = await call(invoke<string>("flutter_devtools_url", {}));
    urls.update((all) => ({ ...all, [id]: { url: devToolsUrl(server, WINDOWS[id] ?? { page: "" }) } }));
  } catch (e) {
    urls.update((all) => ({ ...all, [id]: { url: "" } }));
    failure.set(msg(e));
  } finally {
    starting.set(false);
  }
}

/** The reference's `DEVTOOLS_WINDOWS`, its id, title and page parameters. */
const WINDOWS: Record<string, { page: string; hide?: string }> = {
  "flutter-deep-links": { page: "deep-links" },
  "flutter-devtools": { page: "", hide: "home,inspector,deep-links,extensions,debugger" },
  "flutter-devtools-extensions": { page: "", hide: "all-except-extensions" },
  "flutter-inspector": { page: "inspector" },
};

function EmptyDevTools(props: { id: string }) {
  const text = () =>
    failure()
      ? `Flutter DevTools start-up failed: ${failure()}`
      : starting()
        ? "Starting Flutter DevTools…"
        : flutter() === false
          ? "Not a Flutter project"
          : "";
  void props;
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function DevToolsPanel(props: { id: string }) {
  const url = () => urls()[props.id]?.url ?? "";
  effect(() => {
    void projectRoot();
    void checkProject();
  });
  effect(() => {
    if (flutter() === true && !url() && !failure()) void loadUrl(props.id);
  });
  return (
    <View class="flex-1" accessibilityLabel={props.id}>
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button
          accessibilityLabel={`Refresh ${props.id}`}
          disabled={flutter() !== true || starting()}
          onPress={() => void loadUrl(props.id)}
          class="px-2 rounded-md bg-bg-field"
        >
          <Text class="text-[11px] text-fg-secondary">Refresh</Text>
        </Button>
      </View>
      <If when={flutter() === true && !!url()} else={<EmptyDevTools id={props.id} />}>
        <View class="flex-1 rounded-md border border-border bg-bg-editor">
          <WebView src={url()} style={{ flex: 1 }} accessibilityLabel={props.id} />
        </View>
      </If>
    </View>
  );
}

/** The four panels, one per reference window id. */
export function devToolsPanel(id: string): Panel {
  return {
    id,
    render: () => <DevToolsPanel id={id} />,
  };
}
