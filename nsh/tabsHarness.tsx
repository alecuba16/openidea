/**
 * Test-only entry for `src/editor/tabs.test.tsx`: the app-side half of the
 * dirty-close test. `open()` runs a bundle of its own and only the app's own
 * dialogs are driven by `app.onDialog`, so the guarded close must run inside
 * this entry: the button seeds the tab list, runs `closeTabGuarded`, and
 * reports what it resolved with, which the test reads from `close-result`.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { appendAndFocus, focusedIndex, openDocuments, type DocumentInfo } from "./src/editor/tabs";
import { closeTabGuarded } from "./src/editor/EditorArea";

const result = signal("");

const dirty = (id: number, path: string): DocumentInfo => ({
  id,
  path,
  text: "unsaved",
  version: 1,
  language: "rust",
  dirty: true,
  readOnly: false,
});

function Harness() {
  return (
    <View class="flex-1 items-center justify-center gap-2 bg-background">
      <Text testID="harness-ready">ready</Text>
      <Text testID="close-result" class="text-[13px] text-fg-secondary">
        {result()}
      </Text>
      <Button
        accessibilityLabel="Close dirty tab"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => {
          openDocuments.set([]);
          appendAndFocus(dirty(1, "/p/dirty.rs"));
          focusedIndex.set(0);
          void closeTabGuarded(0).then((doc) => {
            result.set(doc ? `closed:${doc.path}` : "closed:null");
          });
        }}
      >
        Close dirty tab
      </Button>
    </View>
  );
}

mount(Harness);
