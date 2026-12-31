/**
 * Test-only entry for the saved-toolbar case: the workbench over the default
 * toolbar, with a button that applies the layout the reference saved after
 * unticking VCS Widget, so the bar's reaction is measured under one mount.
 */
import { Button } from "nsh/base";
import { mount, Text, View } from "nsh";
import { registerDocumentActions, registerEditorActions } from "./src/platform/actions";
import { registerNavigateActions } from "./src/actions/navigate";
import { registerShellMenuActions } from "./src/actions/shell";
import { registerTaskActions } from "./src/actions/tasks";
import { registerEditorActions2 } from "./src/actions/editor";
import { registerEditorTabActions } from "./src/actions/editorTabs";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { MainToolbarDialog } from "./src/ui/mainToolbarDialog";
import { toolbarLayout } from "./src/workbench/mainToolbar";
import { Workbench } from "./src/workbench/Workbench";
import "./src/panels";

registerDocumentActions();
registerEditorActions();
registerNavigateActions();
registerShellMenuActions();
registerTaskActions();
registerEditorActions2();
registerEditorTabActions();

toolbarLayout.set(null);

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <MainToolbarDialog />
      <Button
        accessibilityLabel="Hide VCS widget"
        onPress={() =>
          toolbarLayout.set({
            left: ["project"],
            center: [],
            right: ["build.project", "run.widget", "agents.newTask"],
            hidden: ["vcs.branch"],
          })
        }
      >
        <Text testID="layout-harness-ready">ready</Text>
      </Button>
    </View>
  );
}

mount(Harness);
