/**
 * The New Task page, from the reference's `agents/HomeEditor.tsx`: an editor
 * tab titled `New Agent Task` holding the composer, not a tool window.
 *
 * Measured on the reference's web build at 1440x900: heading `What should the
 * agent do?`, a 680x61 message box whose placeholder reads `Describe a task. @
 * for files, / for commands`, then `Add Context`, `Agent`, `Model` and a `Start`
 * button, and `Isolation` (`Local`) with `Branch` (`main`) below.
 *
 * Not ported: the context picker, model comparison, the worktree and branch
 * pickers, and the `@`/`/` completion, which need the reference's pickers. The
 * page starts the session through the same `agent_create` the Agents panel uses.
 */
import { Text, View, Scroll } from "nsh";
import { Button, Input } from "nsh/base";
import { pickOne } from "../ui/pickOne";
import { agentChoices, startTask } from "../panels/agents";

/** What the reference's composer placeholder reads, and its task heading. */
const HEADING = "What should the agent do?";
const PLACEHOLDER = "Describe a task. @ for files, / for commands";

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

export function NewTaskPage() {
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
            <Chip label="Add Context" text="+" />
            <Chip label="Agent" text={provider()?.name ?? "Agent"} onPress={() => void chooseAgent()} />
            <Chip label="Model" text={agentChoices.model() ?? "Model"} />
            <View class="flex-1" />
            <Button accessibilityLabel="Start" onPress={start} class="px-2 rounded-md bg-accent" style={{ height: 24 }}>
              <Text class="text-[11px] text-fg-on-accent">Start</Text>
            </Button>
          </View>
          <If when={!!refusal()}>
            <Text class="text-[11px] text-destructive">{refusal()}</Text>
          </If>
        </View>
      </View>
    </Scroll>
  );
}
