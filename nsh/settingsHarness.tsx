/**
 * Test-only entry for `src/ui/settingsWindow.test.tsx`: a button that opens
 * Settings and both surfaces it can land on, so the test sees which one drew.
 */
import { mount, Text, View } from "nsh";
import { Button } from "nsh/base";
import { openSettings, SettingsDialog, forceInPageSettings } from "./src/ui/settingsDialog";

// The window path needs a desktop; the harness drives the fallback.
forceInPageSettings(true);

function Harness() {
  return (
    <View class="flex-1 bg-background gap-2 p-2">
      <Button accessibilityLabel="Open Settings" onPress={() => void openSettings()} class="px-2 py-1 rounded-md">
        <Text class="text-[12px] text-fg">Settings</Text>
      </Button>
      <SettingsDialog />
      <Text testID="settings-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
