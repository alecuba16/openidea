/**
 * The Flutter Widget Preview tool window: the project's `@Preview` widgets in a
 * web view, ported from `src/features/debugger/ui/FlutterDevTools.tsx`'s
 * `FlutterWidgetPreviewView`.
 *
 * The window exists only while the project is a Flutter one, exactly as the
 * reference's registration does (`devTools.ts` checks the root `pubspec.yaml`
 * for `sdk: flutter`): anything else is not an error to hide, but a state to
 * say. The server itself is the backend's to start (`flutter_widget_preview_url`
 * starts it on first use, with the project's DevTools for its inspector) and a
 * failed or exited one only starts again on the next request, so Refresh asks
 * for the URL again rather than reloading a dead page. The page's `theme`
 * parameter follows this shell's own appearance, and its query carries only
 * that, exactly the reference's `widgetPreviewUrl`.
 *
 * Not ported, deliberately rather than faked: the iframe `sandbox`
 * restriction (this shell's `WebView` has no such prop) and the remote
 * project message (this shell has no remote-session window to ask), plus
 * any state of the preview server's own page beyond its URL, which lives
 * behind the web view.
 */
import { effect, signal, colorScheme, Text, View, WebView } from "nsh";
import { Button } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { projectRoot } from "./project";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

/** The reference's `isFlutterPubspec`: the run and debug backends' rule too. */
const isFlutterPubspec = (text: string) => text.includes("sdk: flutter");

const flutter = signal<boolean | null>(null);
const starting = signal(false);
const url = signal("");
const failure = signal("");

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** The reference's `widgetPreviewUrl`: the page's query carries only the theme. */
export function widgetPreviewUrl(server: string, theme: string): string {
  return `${server}/?${new URLSearchParams({ theme })}`;
}

/** The empty states' message, the reference's `WidgetPreview` texts. */
export function previewText({ failure, starting }: { failure?: string; starting?: boolean }): string {
  if (failure) return `Flutter Widget Preview start-up failed: ${failure}`;
  if (starting) return "Starting Flutter Widget Preview…";
  return "";
}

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

/** Asks the backend for the preview page's server; Refresh re-asks it. */
async function loadUrl() {
  failure.set("");
  starting.set(true);
  try {
    url.set(await call(invoke<string>("flutter_widget_preview_url", {})));
  } catch (e) {
    url.set("");
    failure.set(msg(e));
  } finally {
    starting.set(false);
  }
}

function EmptyPreview() {
  const text = () =>
    previewText({ failure: failure(), starting: starting() }) || (flutter() === false ? "Not a Flutter project" : "");
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function PreviewPanel() {
  effect(() => {
    void projectRoot();
    void checkProject();
  });
  effect(() => {
    if (flutter() === true && !url() && !failure()) void loadUrl();
  });

  return (
    <View class="flex-1" accessibilityLabel="Flutter Widget Preview">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button
          accessibilityLabel="Refresh Flutter Widget Preview"
          disabled={flutter() !== true || starting()}
          onPress={() => void loadUrl()}
          class="px-2 rounded-md bg-bg-field"
        >
          <Text class="text-[11px] text-fg-secondary">Refresh</Text>
        </Button>
      </View>
      <If when={flutter() === true && !!url()} else={<EmptyPreview />}>
        <View class="flex-1 rounded-md border border-border bg-bg-editor">
          <WebView
            src={widgetPreviewUrl(url(), colorScheme())}
            style={{ flex: 1 }}
            accessibilityLabel="Flutter Widget Preview"
          />
        </View>
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "flutter-widget-preview",
  render: () => <PreviewPanel />,
};
