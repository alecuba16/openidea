/**
 * The tool window header tab strip, the one shape three panels share this
 * wave: the reference draws each with its own `Tabs` (`variant="compact"`)
 * in the tool window header, and `nsh/base`'s `Tabs` is a list of `Tab`
 * children the app styles itself. One module so the strip looks and behaves
 * the same in Build, TODO and Terminal, as the reference's header tabs do.
 *
 * `TabStrip` renders `items` left-aligned in a `Tabs` row (the tabs are
 * keyboard-reachable as WAI-ARIA's tab list pattern: one Tab stop, arrows
 * moving between the tabs, each press reporting `onSelect`); the caller owns
 * the tab set as a signal in its panel module, as the brief has it.
 */
import { Text, View, type JSX } from "nsh";
import { Tabs, Tab } from "nsh/base";

export type HeaderTab = {
  id: string;
  /** What the tab says; the reference's header tabs carry only a label. */
  label: string;
};

/**
 * One header tab: the label, muted until selected, as the reference's compact
 * header tabs read. `onSelect` is the tab's own press, not the strip's, so a
 * tab without a handler still draws but does nothing. The Tab owns the role
 * and the selected state; the classes are computed here because `selected:`
 * variants on the content do not follow the Tab's state.
 */
function StripTab(props: { tab: HeaderTab; selected: boolean; onSelect?: (id: string) => void }) {
  return (
    <Tab selected={props.selected} onPress={() => props.onSelect?.(props.tab.id)} accessibilityLabel={props.tab.label}>
      <Text
        class={`px-2 py-1 rounded-md text-[11px] ${
          props.selected ? "bg-bg-selected text-fg" : "text-fg-secondary hover:bg-bg-hover"
        }`}
      >
        {props.tab.label}
      </Text>
    </Tab>
  );
}

/**
 * The strip: `items` in order, `activeId` selected. Give it a `testID` the
 * layout tests measure the strip's frame by, and an `accessibilityLabel`
 * screen readers hear entering the list.
 */
export function TabStrip(props: {
  items: readonly HeaderTab[];
  activeId: string | null;
  onSelect: (id: string) => void;
  testID?: string;
  accessibilityLabel?: string;
  children?: JSX.Element;
}) {
  return (
    <Tabs orientation="horizontal" testID={props.testID} accessibilityLabel={props.accessibilityLabel}>
      <View class="flex-row items-center gap-1">
        <Each of={props.items} key={(t: HeaderTab) => t.id}>
          {(tab) => <StripTab tab={tab()} selected={tab().id === props.activeId} onSelect={props.onSelect} />}
        </Each>
        {props.children}
      </View>
    </Tabs>
  );
}
