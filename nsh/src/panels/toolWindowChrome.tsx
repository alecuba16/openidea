/** Shared tool window icon button and text-size helpers, so every panel draws the
 * reference's own chrome: `IconButton size="small"` is 20x20 with a 16px glyph
 * in `--fg-muted` (src/ui/Button.module.css:76-82,113-115; tokens.css:428),
 * labels that are not a size token keep `--fs-ui` 13px (tokens.css:390), and
 * the EmptyState the tool windows draw is a 13px `--fg-muted` title
 * (src/ui/Feedback.module.css:79-93). */
import { Image, Text, View, token, type JSX } from "nsh";
import { Tooltip } from "nsh/base";
import type { ImageAsset } from "nsh";

export const fs = {
  /** `--fs-ui` (tokens.css:390). */
  ui: 13,
  /** `--fs-small` (tokens.css:391). */
  small: 12,
  /** `--fs-tiny` (tokens.css:392). */
  tiny: 11,
} as const;

/** The reference's `IconButton size="small"`: 20x20, 16px glyph, `--fg-muted`
 * ink, the toolbar hover and pressed looks (Button.module.css:76-118). The
 * base `Button` drops the press position, so this is a View button, the shape
 * the panels' menu-anchoring buttons already use. */
export function ToolWindowIconButton(props: {
  label: string;
  icon: ImageAsset;
  onPress: (at: { x: number; y: number }) => void;
  pressed?: boolean;
  disabled?: boolean;
}) {
  return (
    <View
      role="button"
      accessibilityLabel={props.label}
      accessibilityState={{
        disabled: props.disabled,
        ...(props.pressed === undefined ? {} : { pressed: props.pressed }),
      }}
      onPress={(e: { pagePosition: { x: number; y: number } }) => {
        if (!props.disabled) props.onPress(e.pagePosition);
      }}
      tooltip={
        <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
          <Text class="text-[11px] text-fg-tooltip">{props.label}</Text>
        </Tooltip>
      }
      class={`items-center justify-center rounded-md ${
        props.pressed ? "bg-bg-tree-selected hover:bg-bg-hover" : "hover:bg-bg-hover"
      } ${props.disabled ? "opacity-40" : ""}`}
      style={{ width: 20, height: 20 }}
    >
      <Image src={props.icon} style={{ width: 16, height: 16, tintColor: token("fg-muted") }} />
    </View>
  );
}

/** The reference's `toolWindowRail` (Toolbar.module.css:11-24): the 32px
 * vertical rail of small icon buttons on a panel's leading edge, `--space-1`
 * padding and `--space-0-5` gap, its right edge a border. */
export function ToolWindowRail(props: { label: string; children?: JSX.Element }) {
  return (
    <View
      class="flex-col items-center gap-0.5 py-1 border-r border-border"
      style={{ width: 32 }}
      accessibilityLabel={props.label}
    >
      {props.children}
    </View>
  );
}

/** The rail's horizontal separator (GraphQL.module.css:14-18): 16px wide. */
export function ToolWindowRailSep() {
  return <View class="bg-border" style={{ width: 16, height: 1, margin: 3 }} />;
}
