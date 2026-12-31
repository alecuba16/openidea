/**
 * The Flutter Property Editor tool window: the arguments of the widget call at
 * the caret in the open Dart file, editable in place, ported from
 * `src/features/debugger/ui/FlutterPropertyEditor.tsx` +
 * `src/features/debugger/flutter/propertyEditor.ts`.
 *
 * The arguments are real server data (`lsp_editable_arguments`, the Dart
 * server's `dart/textDocument/editableArguments`); a change goes back with
 * `lsp_edit_argument`, and the server's `workspace/applyEdit` reaches the
 * open document's text as the editor's `docPatched` subscription applies the
 * patch in place, so the buffer stays undoable like any other edit. The caret
 * is the reactive `caret` signal the editor feeds, subscribed as the
 * structure view does and debounced as the reference does
 * (`FlutterPropertyEditor.tsx:20` `DEBOUNCE_MS`, DevTools waits 600 ms);
 * the panel asks only once the server has every edit this shell made (the
 * editor view runs ahead of the backend buffer while the user types). A
 * workspace edit that moves files takes the open tabs with it, as the
 * reference's `workspaceEditApplied` handling does (nsh/src/editor/EditorArea.tsx
 * installWorkspaceEditMoves).
 *
 * Not ported, deliberately rather than faked: the full OT pipeline of the
 * reference's DocSync (a patch over a base the view has left behind re-reads
 * the server's buffer instead of transforming local edits over it, so typing
 * during a server edit can be dropped by the re-read).
 */
import { cleanup, effect, signal, Text, View } from "nsh";
import { Input, Select } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { openDocument } from "../editor/EditorArea";
import { caret as caretSignal } from "../workbench/statusBar";
import type { Panel } from "./types";

let loadSeq = 0;

type Pos = { line: number; col: number };

/** `bindings.ts`' `ArgumentValue`. */
type ArgumentValue = boolean | number | null | string;

/** `bindings.ts`' `EditableArgument`. */
type Argument = {
  name: string;
  documentation: string | null;
  type: string;
  value: ArgumentValue | null;
  hasArgument?: boolean;
  defaultValue: ArgumentValue | null;
  displayValue: string | null;
  isRequired?: boolean;
  isNullable?: boolean;
  isDeprecated?: boolean;
  isEditable?: boolean;
  notEditableReason: string | null;
  options: string[] | null;
};

/** What `lsp_editable_arguments` answers for the call at a position. */
type EditableArguments = { name: string | null; documentation: string | null; arguments: Argument[] };

/** Caret moves settle before the server is asked (DevTools waits 600 ms). */
const DEBOUNCE_MS = 300;

const answer = signal<{ key: string; args: EditableArguments | null } | null>(null);
const loading = signal(false);
const failure = signal("");
const editFailure = signal<{ name: string; error: string } | null>(null);

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** DevTools leaves out deprecated parameters the call doesn't pass. */
const shownArguments = (args: readonly Argument[]) => args.filter((a) => !a.isDeprecated || a.hasArgument);

const enumType = (a: Argument) => a.options?.[0]?.split(".")[0] ?? "enum";

/** The Dart type, as DevTools shows it: `String?`, `TextAlign`. */
const typeLabel = (a: Argument): string => {
  const t = a.type === "enum" ? enumType(a) : a.type === "string" ? "String" : a.type;
  return a.isNullable ? `${t}?` : t;
};

/** `TextAlign.center` as `.center`, the dot shorthand the server writes. */
const short = (a: Argument, v: string) =>
  a.type === "enum" && v.startsWith(`${enumType(a)}.`) ? v.slice(enumType(a).length) : v;

/** What the call passes: the literal, else its expression; `null` for an explicit null, "" when not passed. */
function shownValue(a: Argument): string {
  if (a.displayValue != null) return short(a, a.displayValue);
  if (a.value != null) return short(a, String(a.value));
  return a.hasArgument ? "null" : "";
}

/** The default, shown while the call doesn't pass the argument. */
const defaultText = (a: Argument) => (a.defaultValue == null ? "" : short(a, String(a.defaultValue)));

/** The values a `bool` or enum argument picks from; `null` for the others, which are typed. */
function choices(a: Argument): string[] | null {
  if (a.type !== "bool" && a.type !== "enum") return null;
  const values = a.type === "bool" ? ["true", "false"] : (a.options ?? []).map((o) => short(a, o));
  const current = shownValue(a);
  if (current && current !== "null" && !values.includes(current)) values.push(current);
  if (a.isNullable) values.push("null");
  return values;
}

/** The value to send for the text the user entered; `undefined` when it isn't one of the type. */
function parseInput(a: Argument, input: string): { value: ArgumentValue | null } | undefined {
  const t = input.trim();
  if (a.isNullable && (t === "null" || (t === "" && a.type !== "string"))) return { value: null };
  switch (a.type) {
    case "string":
      return { value: input };
    case "int":
      return /^-?\d+$/.test(t) ? { value: Number(t) } : undefined;
    case "double":
      return t !== "" && Number.isFinite(Number(t)) ? { value: Number(t) } : undefined;
    case "bool":
      return t === "true" || t === "false" ? { value: t === "true" } : undefined;
    case "enum": {
      const value = t.startsWith(".") ? `${enumType(a)}${t}` : t;
      return a.options?.includes(value) ? { value } : undefined;
    }
  }
  return undefined;
}

/** Sends an argument's new value; the server's own edit reaches the document. */
async function editArgument(pos: Pos, a: Argument, value: ArgumentValue | null) {
  const doc = openDocument();
  if (!doc) return;
  try {
    await call(invoke<null>("lsp_edit_argument", { doc: doc.id, pos, name: a.name, value }));
    editFailure.set(null);
  } catch (e) {
    editFailure.set({ name: a.name, error: msg(e) });
  }
}

/** Reads the arguments at the caret, after this shell's edits reached the backend. */
async function load(at: Pos) {
  const doc = openDocument();
  const dart = doc?.language === "dart";
  if (!doc || !dart) {
    answer.set(null);
    return;
  }
  const seq = nextRequestId();
  loadSeq = seq;
  const caret = at;
  const line = caret.line;
  const lineText = doc.text.split("\n")[line] ?? "";
  const key = `${doc.id}:${line}:${caret.col}:${lineText}`;
  if (seq !== loadSeq) return;
  if (answer()?.key === key) return;
  loading.set(true);
  try {
    const args = await call(
      invoke<EditableArguments | null>("lsp_editable_arguments", {
        doc: doc.id,
        pos: { line, col: caret.col },
      }),
    );
    if (seq !== loadSeq) return;
    answer.set({ key, args });
  } catch (e) {
    if (seq !== loadSeq) return;
    answer.set({ key, args: null });
    failure.set(msg(e));
  } finally {
    if (seq === loadSeq) loading.set(false);
  }
}

/** Runs that started later make earlier ones drop their results. */
/** One argument row: a pick list for `bool` and enum, a text field for the rest. */
function Row(props: { pos: Pos; arg: Argument }) {
  const a = () => props.arg;
  const options = () => choices(a());
  const error = () => (editFailure()?.name === a().name ? editFailure()!.error : "");
  return (
    <View class="flex-col gap-1 px-2 py-1">
      <View class="flex-row items-center gap-2">
        <Text class="flex-1 text-[12px] text-fg truncate">
          {a().name}
          {a().isRequired ? "*" : ""}
        </Text>
        <Text class="text-[11px] text-fg-secondary truncate">{typeLabel(a())}</Text>
      </View>
      {options() ? (
        <Select
          items={options()!.map((o) => ({ value: o, title: o }))}
          value={shownValue(a()) || null}
          placeholder={defaultText(a())}
          disabled={!a().isEditable}
          onChange={(e) => {
            const parsed = e.value === shownValue(a()) ? undefined : parseInput(a(), e.value ?? "");
            if (parsed) void editArgument(props.pos, a(), parsed.value);
          }}
          class="bg-bg-field border border-border rounded-md px-2 py-1"
        />
      ) : (
        <Input
          value={shownValue(a())}
          placeholder={defaultText(a())}
          disabled={!a().isEditable}
          onChange={() => void 0}
          onSubmit={(e) => {
            const parsed = e.text === shownValue(a()) ? undefined : parseInput(a(), e.text);
            if (parsed) void editArgument(props.pos, a(), parsed.value);
          }}
          class="bg-bg-field border border-border rounded-md px-2 py-1"
          style={{ fontFamily: "var(--font-mono)" }}
        />
      )}
      {error() ? <Text class="text-[11px] text-danger">{error()}</Text> : null}
    </View>
  );
}

function EmptyPropertyEditor() {
  const text = () =>
    !openDocument()
      ? "Open a Dart file to edit widget arguments"
      : openDocument()?.language !== "dart"
        ? "Open a Dart file to edit widget arguments"
        : loading()
          ? "Reading the widget's arguments…"
          : failure()
            ? `Couldn't get the widget's arguments: ${failure()}`
            : answer()?.args === null
              ? "Place the caret in a widget constructor call to edit its arguments"
              : "";
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function PropertyEditorPanel() {
  effect(() => {
    void openDocument();
    failure.set("");
    const at = caretSignal();
    void load(at ?? { line: 0, col: 0 });
  });
  // Caret moves settle before the server is asked, as the reference's effect
  // does; an edit or a move replaces the pending ask.
  effect(() => {
    const at = caretSignal();
    const doc = openDocument();
    void doc;
    if (!at) return;
    const timer = setTimeout(() => void load({ line: at.line, col: at.col }), DEBOUNCE_MS);
    cleanup(() => clearTimeout(timer));
  });

  const args = () => answer()?.args ?? null;
  const pos = () => {
    const key = answer()?.key ?? "";
    const [doc, line, col] = key.split(":");
    return { line: Number(line), col: Number(col), doc: Number(doc) };
  };

  return (
    <View class="flex-1" accessibilityLabel="Flutter Property Editor">
      <If when={!!args()} else={<EmptyPropertyEditor />}>
        <View class="flex-1 gap-1 py-1">
          {args()!.name ? <Text class="px-2 text-[12px] font-semibold text-fg">{args()!.name}</Text> : null}
          {args()!.documentation ? (
            <Text class="px-2 text-[11px] text-fg-secondary">{(args()!.documentation ?? "").split("\n\n")[0]}</Text>
          ) : null}
          {shownArguments(args()!.arguments).length === 0 ? (
            <Text class="px-2 text-[11px] text-fg-secondary">No editable arguments</Text>
          ) : (
            <View class="flex-col gap-1">
              <Each of={shownArguments(args()!.arguments)}>
                {(a) => <Row pos={{ line: pos().line, col: pos().col }} arg={a()} />}
              </Each>
            </View>
          )}
        </View>
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "flutter-property-editor",
  render: () => <PropertyEditorPanel />,
};
