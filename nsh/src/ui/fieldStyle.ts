/**
 * A field input's height, the reference's `--h-field` (tokens.css:441, 28px),
 * which `src/ui/Input.module.css:3` puts on every input: `height:
 * var(--h-field, 28px)`. nsh's Input draws at its text's own height (17px at
 * 12px text), so each call site that means a form field states the height,
 * the shape cloneDialog already uses (`View style={{ height: metrics.field }}`
 * around its Input). A multiline input is not a field row: the reference's
 * env textarea expands (ExpandableTextarea, minHeight 160), so it keeps its
 * own height and never takes this one.
 */
import type { InputProps } from "nsh/base";
import { metrics } from "./metrics";

/** The style a single-line field Input takes, 28 tall as the reference's. */
export const fieldStyle: InputProps["style"] = { height: metrics.field };
