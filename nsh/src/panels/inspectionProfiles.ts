/**
 * Inspection profiles over the settings wire, the reference's `platform/inspections.ts`: every
 * diagnostic producer is an inspection (a language server `lsp:<server>`, refined per code
 * `lsp:<server>:<code>`, or a built-in check), the profile in effect disables inspections and
 * remaps their severity, and Inspection Results filters its problems through it. Profiles
 * live in `settings_get` / `settings_set` under `inspections.*`, so no panel keeps its own copy.
 *
 * Left out, deliberately rather than faked: the settings page that edits profiles (no Settings
 * › Editor › Inspections page in this shell), profile copy/rename/delete and the suppressed-rule
 * submenus of the context menu (Add rule… needs the workbench prompt).
 */
import { signal } from "nsh";
import { call, invoke } from "../platform/ipc";

export type InspectionLevel = "error" | "warning" | "weakWarning" | "serverProblem" | "typo" | "none";
/** `default`, `project`, `ide:<key>` or `project:<key>`. */
export type ProfileId = string;
export type ProfileLevel = "ide" | "project";

export interface InspectionOverride {
  enabled?: boolean;
  severity?: InspectionLevel;
}

export type ProfileOverrides = Readonly<Record<string, InspectionOverride>>;

export interface CustomProfile {
  name: string;
  description?: string;
  overrides: ProfileOverrides;
}

export type CustomProfiles = Readonly<Record<string, CustomProfile>>;

export interface InspectionSettingsValid {
  profile: ProfileId;
  default: ProfileOverrides;
  project: ProfileOverrides;
  defaultDescription: string;
  projectDescription: string;
  ideProfiles: CustomProfiles;
  projectProfiles: CustomProfiles;
}

export const DEFAULT_INSPECTIONS: InspectionSettingsValid = {
  profile: "default",
  default: {},
  project: {},
  defaultDescription: "",
  projectDescription: "",
  ideProfiles: {},
  projectProfiles: {},
};

/** IDEA's highlighting levels, as the reference's `INSPECTION_LEVELS` carries them. */
export const INSPECTION_LEVELS: readonly { value: InspectionLevel; label: string }[] = [
  { value: "error", label: "Error" },
  { value: "warning", label: "Warning" },
  { value: "weakWarning", label: "Weak Warning" },
  { value: "serverProblem", label: "Server Problem" },
  { value: "typo", label: "Typo" },
  { value: "none", label: "No highlighting" },
];

export const PROFILE_LABELS: Record<"default" | "project", string> = {
  default: "Default",
  project: "Project Default",
};

/** The built-in checks, the reference's `BUILTIN_INSPECTIONS` with the fields this port reads. */
export interface BuiltinInspection {
  id: string;
  /** The `# noinspection` id, when the check can be suppressed that way. */
  suppressId?: string;
  producer: string;
  name: string;
  /** Highlighting level when the profile sets none (else as reported). */
  defaultLevel?: InspectionLevel;
  /** `false`: off until a profile turns it on. */
  defaultEnabled?: boolean;
  /** The producer reports each code as an inspection of its own. */
  byCode?: boolean;
}

export const BUILTIN_INSPECTIONS: readonly BuiltinInspection[] = [
  {
    id: "builtin:merge-conflict-markers",
    producer: "merge-conflict-markers",
    name: "Unresolved merge conflict markers",
    defaultLevel: "error",
  },
  {
    id: "builtin:dependency-versions",
    producer: "dependency-versions",
    name: "Newer dependency version available",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-requirements",
    producer: "python-requirements",
    name: "Unsatisfied package requirements",
    defaultLevel: "warning",
  },
  {
    id: "builtin:cpp-unimplemented",
    producer: "cpp-unimplemented",
    name: "Function declared but never defined",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:csharp-unused-types",
    producer: "csharp-unused-types",
    name: "Type is never used",
    defaultLevel: "weakWarning",
  },
  { id: "builtin:syntax", producer: "syntax", name: "Syntax errors", defaultLevel: "error" },
  { id: "builtin:file-references", producer: "file-references", name: "Unresolved file references" },
  {
    id: "builtin:thymeleaf-references",
    producer: "thymeleaf-references",
    name: "Unresolved template and fragment references",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-missing-template",
    producer: "django-missing-template",
    name: "Unresolved Django template reference",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-unresolved-url",
    producer: "django-unresolved-url",
    name: "Unresolved Django URL reference",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-unresolved-partial",
    producer: "django-unresolved-partial",
    name: "Unresolved Django partial name",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-unloaded-tag",
    suppressId: "DjangoUnresolvedTag",
    producer: "django-unloaded-tag",
    name: "Unresolved Django template tag",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-unloaded-filter",
    suppressId: "DjangoUnresolvedFilter",
    producer: "django-unloaded-filter",
    name: "Unresolved Django template filter",
    defaultLevel: "warning",
  },
  { id: "builtin:build", producer: "build", name: "Build problems" },
  {
    id: "java:missing-serial-version",
    producer: "jdt-serial-version",
    name: "Serializable class without 'serialVersionUID'",
    defaultEnabled: false,
    defaultLevel: "warning",
  },
  {
    id: "builtin:java-unnecessary-label-on-break-statement",
    suppressId: "UnnecessaryLabelOnBreakStatement",
    producer: "java-unnecessary-label-on-break-statement",
    name: "Unnecessary label on 'break' statement",
    defaultLevel: "warning",
  },
  {
    id: "builtin:java-for-loop-replaceable-by-while",
    suppressId: "ForLoopReplaceableByWhile",
    producer: "java-for-loop-replaceable-by-while",
    name: "'for' loop may be replaced by 'while' loop",
    defaultLevel: "warning",
  },
  {
    id: "builtin:java-unnecessary-block-statement",
    suppressId: "UnnecessaryCodeBlock",
    producer: "java-unnecessary-block-statement",
    name: "Unnecessary code block",
    defaultLevel: "none",
  },
  { id: "builtin:phpstan", producer: "phpstan", name: "PHPStan", defaultLevel: "warning", byCode: true },
  {
    id: "builtin:php-unnecessary-stop-statement",
    suppressId: "PhpUnnecessaryStopStatement",
    producer: "php-unnecessary-stop-statement",
    name: "Unnecessary 'return/continue' statement",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-traditional-array-literal",
    suppressId: "PhpTraditionalSyntaxArrayLiteralInspection",
    producer: "php-traditional-array-literal",
    name: "Traditional syntax array literal detected",
    defaultEnabled: false,
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-unnecessary-double-quotes",
    suppressId: "PhpUnnecessaryDoubleQuotesInspection",
    producer: "php-unnecessary-double-quotes",
    name: "Double quotes are unnecessary",
    defaultEnabled: false,
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:cucumber-undefined-step",
    producer: "cucumber-undefined-step",
    name: "Undefined step",
    defaultLevel: "warning",
  },
  {
    id: "builtin:github-workflow-undefined-needs",
    producer: "github-workflow-undefined-needs",
    name: "Undefined job dependency",
    defaultLevel: "error",
  },
  {
    id: "builtin:github-workflow-cyclic-needs",
    producer: "github-workflow-cyclic-needs",
    name: "Cyclic job dependency",
    defaultLevel: "error",
  },
  {
    id: "builtin:python-circular-bases",
    suppressId: "PyCircularInheritance",
    producer: "python-circular-bases",
    name: "Circular inheritance",
    defaultLevel: "error",
  },
  {
    id: "builtin:python-override",
    suppressId: "PyOverrideDecorator",
    producer: "python-override",
    name: "Inconsistent '@override'",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-abstract-method",
    suppressId: "PyAbstractClass",
    producer: "python-abstract-method",
    name: "Abstract method not implemented",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-redundant-override",
    suppressId: "PyRedundantOverride",
    producer: "python-redundant-override",
    name: "Redundant override",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-method-may-be-static",
    suppressId: "PyMethodMayBeStatic",
    producer: "python-method-may-be-static",
    name: "Method may be static",
    defaultLevel: "weakWarning",
  },
  { id: "builtin:sql", producer: "sql-inspections", name: "Unresolved database references" },
  {
    id: "builtin:html-required-alt-attribute",
    suppressId: "HtmlRequiredAltAttribute",
    producer: "html-required-alt-attribute",
    name: "Missing required 'alt' attribute",
    defaultLevel: "warning",
  },
  {
    id: "builtin:html-extra-closing-tag",
    suppressId: "HtmlExtraClosingTag",
    producer: "html-extra-closing-tag",
    name: "Redundant closing tag",
    defaultLevel: "warning",
  },
  {
    id: "builtin:html-required-title-element",
    suppressId: "HtmlRequiredTitleElement",
    producer: "html-required-title-element",
    name: "Missing required 'title' element",
    defaultLevel: "warning",
  },
  {
    id: "builtin:http-json-body",
    producer: "http-json-body",
    name: "Invalid JSON request body",
    defaultLevel: "error",
  },
  {
    id: "builtin:gradle-catalog-unresolved-reference",
    producer: "gradle-catalog-unresolved-reference",
    name: "Unresolved reference in version catalog",
    defaultLevel: "warning",
  },
  {
    id: "builtin:maven-duplicate-dependencies",
    producer: "maven-duplicate-dependencies",
    name: "Duplicate dependencies",
    defaultLevel: "warning",
  },
  {
    id: "builtin:maven-undefined-property",
    producer: "maven-undefined-property",
    name: "Undefined Maven property",
    defaultLevel: "warning",
  },
  {
    id: "builtin:maven-missing-coordinate",
    producer: "maven-missing-coordinate",
    name: "Missing Maven coordinate",
    defaultLevel: "error",
  },
  {
    id: "builtin:maven-missing-version",
    producer: "maven-missing-version",
    name: "Missing dependency version",
    defaultLevel: "error",
  },
  {
    id: "builtin:maven-invalid-model-value",
    producer: "maven-invalid-model-value",
    name: "Invalid Maven model value",
    defaultLevel: "warning",
  },
  {
    id: "builtin:maven-duplicate-definition",
    producer: "maven-duplicate-definition",
    name: "Duplicate Maven definition",
    defaultLevel: "warning",
  },
  {
    id: "builtin:maven-unknown-element",
    producer: "maven-unknown-element",
    name: "Unknown Maven element",
    defaultLevel: "error",
  },
  {
    id: "builtin:editorconfig-invalid-value",
    producer: "editorconfig-invalid-value",
    name: "Invalid property value",
    defaultLevel: "warning",
  },
  {
    id: "builtin:editorconfig-duplicate-property",
    producer: "editorconfig-duplicate-property",
    name: "Duplicate property",
    defaultLevel: "warning",
  },
  {
    id: "builtin:editorconfig-misplaced-root",
    producer: "editorconfig-misplaced-root",
    name: "'root' inside a section",
    defaultLevel: "warning",
  },
  {
    id: "builtin:editorconfig-duplicate-section",
    producer: "editorconfig-duplicate-section",
    name: "Duplicate section",
    defaultLevel: "warning",
  },
  {
    id: "builtin:editorconfig-space-in-pattern",
    producer: "editorconfig-space-in-pattern",
    name: "Space in file pattern",
    defaultLevel: "warning",
  },
  {
    id: "builtin:editorconfig-overridden-property",
    producer: "editorconfig-overridden-property",
    name: "Overridden property",
    defaultLevel: "warning",
  },
  {
    id: "builtin:editorconfig-redundant-property",
    producer: "editorconfig-redundant-property",
    name: "Redundant property",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:markdown-outdated-toc",
    producer: "markdown-outdated-toc",
    name: "Outdated table of contents",
    defaultLevel: "warning",
  },
  {
    id: "builtin:markdown-header-space",
    producer: "markdown-header-space",
    name: "Missing space after header marker",
    defaultLevel: "warning",
  },
  {
    id: "builtin:markdown-pipe-in-code-span",
    producer: "markdown-pipe-in-code-span",
    name: "Unescaped pipe in code span",
    defaultLevel: "warning",
  },
  {
    id: "builtin:markdown-link-spaces",
    producer: "markdown-link-spaces",
    name: "Links should not contain spaces",
    defaultLevel: "warning",
  },
  {
    id: "builtin:markdown-unused-link-definition",
    producer: "markdown-unused-link-definition",
    name: "Unused link definition",
    defaultLevel: "warning",
  },
  {
    id: "builtin:markdown-duplicate-link-definition",
    producer: "markdown-duplicate-link-definition",
    name: "Duplicate link definition",
    defaultLevel: "warning",
  },
  {
    id: "builtin:markdown-unresolved-link-label",
    producer: "markdown-unresolved-link-label",
    name: "Unresolved link label",
    defaultLevel: "warning",
  },
  { id: "builtin:spelling", producer: "spelling", name: "Typo", defaultLevel: "typo" },
  {
    id: "builtin:js-shorthand-object-property",
    suppressId: "ES6ShorthandObjectProperty",
    producer: "js-shorthand-object-property",
    name: "Property can be replaced with shorthand",
    defaultLevel: "none",
  },
  {
    id: "builtin:python-simplify-boolean-check",
    suppressId: "PySimplifyBooleanCheck",
    producer: "python-simplify-boolean-check",
    name: "Redundant boolean variable check",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-assignment-to-loop-or-with-parameter",
    suppressId: "PyAssignmentToLoopOrWithParameter",
    producer: "python-assignment-to-loop-or-with-parameter",
    name: "Assignments to 'for' loop or 'with' statement parameter",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-single-quoted-docstring",
    suppressId: "PySingleQuotedDocstring",
    producer: "python-single-quoted-docstring",
    name: "Single quoted docstring",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-shadowing-names",
    suppressId: "PyShadowingNames",
    producer: "python-shadowing-names",
    name: "Shadowing names from outer scopes",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:jinja-missing-template",
    producer: "jinja-missing-template",
    name: "Unresolved Jinja2 template reference",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-unnecessary-backslash",
    suppressId: "PyUnnecessaryBackslash",
    producer: "python-unnecessary-backslash",
    name: "Redundant backslash",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-method-first-arg-assignment",
    suppressId: "PyMethodFirstArgAssignment",
    producer: "python-method-first-arg-assignment",
    name: "Reassigning the first argument of a method",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-chained-comparisons",
    suppressId: "PyChainedComparisons",
    producer: "python-chained-comparisons",
    name: "Too complex chained comparisons",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-redundant-parentheses",
    suppressId: "PyRedundantParentheses",
    producer: "python-redundant-parentheses",
    name: "Redundant parentheses",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:django-url-arguments",
    suppressId: "DjangoUrlArguments",
    producer: "django-url-arguments",
    name: "Incorrect arguments in the {% url %} tag",
    defaultLevel: "warning",
  },
  {
    id: "builtin:js-operator-assignment",
    suppressId: "AssignmentReplaceableWithOperatorAssignmentJS",
    producer: "js-operator-assignment",
    name: "Assignment can be replaced with operator assignment",
    defaultEnabled: false,
    defaultLevel: "warning",
  },
  {
    id: "builtin:js-arrow-function-braces",
    suppressId: "JSArrowFunctionBracesCanBeRemoved",
    producer: "js-arrow-function-braces",
    name: "Redundant braces around arrow function body",
    defaultLevel: "none",
  },
  {
    id: "builtin:js-string-concatenation-template",
    suppressId: "JSStringConcatenationToES6Template",
    producer: "js-string-concatenation-template",
    name: "String concatenation is used instead of template literal",
    defaultLevel: "none",
  },
  {
    id: "builtin:regexp-duplicate-alternation-branch",
    suppressId: "RegExpDuplicateAlternationBranch",
    producer: "regexp-duplicate-alternation-branch",
    name: "Duplicate branch in alternation",
    defaultLevel: "warning",
  },
  {
    id: "builtin:regexp-empty-alternation-branch",
    suppressId: "RegExpEmptyAlternationBranch",
    producer: "regexp-empty-alternation-branch",
    name: "Empty branch in alternation",
    defaultLevel: "warning",
  },
  {
    id: "builtin:regexp-repeated-space",
    suppressId: "RegExpRepeatedSpace",
    producer: "regexp-repeated-space",
    name: "Consecutive spaces",
    defaultLevel: "warning",
  },
  {
    id: "builtin:regexp-duplicate-character-in-class",
    suppressId: "RegExpDuplicateCharacterInClass",
    producer: "regexp-duplicate-character-in-class",
    name: "Duplicate character in character class",
    defaultLevel: "warning",
  },
  {
    id: "builtin:regexp-suspicious-back-reference",
    suppressId: "RegExpSuspiciousBackref",
    producer: "regexp-suspicious-back-reference",
    name: "Suspicious back reference",
    defaultLevel: "warning",
  },
  {
    id: "builtin:regexp-single-char-alternation",
    suppressId: "RegExpSingleCharAlternation",
    producer: "regexp-single-char-alternation",
    name: "Single character alternation",
    defaultLevel: "warning",
  },
  {
    id: "builtin:regexp-unnecessary-non-capturing-group",
    suppressId: "RegExpUnnecessaryNonCapturingGroup",
    producer: "regexp-unnecessary-non-capturing-group",
    name: "Unnecessary non-capturing group",
    defaultLevel: "warning",
  },
  {
    id: "builtin:regexp-redundant-escape",
    suppressId: "RegExpRedundantEscape",
    producer: "regexp-redundant-escape",
    name: "Redundant character escape",
    defaultLevel: "warning",
  },
  {
    id: "builtin:regexp-unexpected-anchor",
    suppressId: "RegExpUnexpectedAnchor",
    producer: "regexp-unexpected-anchor",
    name: "Begin or end anchor in unexpected position",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-close-tag",
    suppressId: "DjangoCloseTag",
    producer: "django-close-tag",
    name: "Mismatched opening and closing tags",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-broken-line-comment",
    suppressId: "DjangoBrokenLineComment",
    producer: "django-broken-line-comment",
    name: "Broken line comment",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-duplicated-block-names",
    suppressId: "DuplicatedBlockNames",
    producer: "django-duplicated-block-names",
    name: "Duplicated block names",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-end-block-names",
    suppressId: "EndBlockNames",
    producer: "django-end-block-names",
    name: "Django endblock name doesn't match the block name",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-unresolved-static-reference",
    suppressId: "DjangoUnresolvedStaticReference",
    producer: "django-unresolved-static-reference",
    name: "Unresolved static reference",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-comparison-with-none",
    suppressId: "PyComparisonWithNone",
    producer: "python-comparison-with-none",
    name: "Using equality operators to compare with None",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-list-creation",
    suppressId: "PyListCreation",
    producer: "python-list-creation",
    name: "List initialization can be replaced with a literal",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-incorrect-docstring",
    suppressId: "PyIncorrectDocstring",
    producer: "python-incorrect-docstring",
    name: "Incorrect docstring",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-nested-decorators",
    suppressId: "PyNestedDecorators",
    producer: "python-nested-decorators",
    name: "Problematic nesting of decorators",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-dict-creation",
    suppressId: "PyDictCreation",
    producer: "python-dict-creation",
    name: "Dictionary initialization can be replaced with a literal",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-shadowing-builtins",
    suppressId: "PyShadowingBuiltins",
    producer: "python-shadowing-builtins",
    name: "Shadowing built-in names",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-augment-assignment",
    suppressId: "PyAugmentAssignment",
    producer: "python-augment-assignment",
    name: "Assignment can be replaced with augmented assignment",
    defaultEnabled: false,
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-decorator-outside-class",
    suppressId: "PyDecorator",
    producer: "python-decorator-outside-class",
    name: "Class-specific decorator is used outside the class",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-default-argument",
    suppressId: "PyDefaultArgument",
    producer: "python-default-argument",
    name: "The default argument is mutable",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-division-by-zero",
    suppressId: "PyDivisionByZero",
    producer: "python-division-by-zero",
    name: "Division by zero",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-set-function-to-literal",
    suppressId: "PySetFunctionToLiteral",
    producer: "python-set-function-to-literal",
    name: "Function call can be replaced with set literal",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-broad-exception",
    suppressId: "PyBroadException",
    producer: "python-broad-exception",
    name: "Overly broad 'except' clause",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:python-property-definition",
    suppressId: "PyPropertyDefinition",
    producer: "python-property-definition",
    name: "Incorrect property definition",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-duplicate-dict-keys",
    suppressId: "PyDictDuplicateKeys",
    producer: "python-duplicate-dict-keys",
    name: "Dictionary contains duplicate keys",
    defaultLevel: "warning",
  },
  {
    id: "builtin:python-trailing-semicolon",
    suppressId: "PyTrailingSemicolon",
    producer: "python-trailing-semicolon",
    name: "Redundant semicolon",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-extends-tag-position",
    suppressId: "ExtendsTagPosition",
    producer: "django-extends-tag-position",
    name: "Misplaced {% extends %} tag",
    defaultLevel: "warning",
  },
  {
    id: "builtin:django-comparison-whitespace",
    suppressId: "DjangoRelation",
    producer: "django-comparison-whitespace",
    name: "Invalid comparison expression in Django template",
    defaultLevel: "warning",
  },
  {
    id: "builtin:yaml-recursive-alias",
    suppressId: "YAMLRecursiveAlias",
    producer: "yaml-recursive-alias",
    name: "Recursive alias",
    defaultLevel: "error",
  },
  {
    id: "builtin:properties-trailing-spaces",
    suppressId: "TrailingSpacesInProperty",
    producer: "properties-trailing-spaces",
    name: "Trailing spaces in property",
    defaultLevel: "warning",
  },
  {
    id: "builtin:xml-empty-tag-body",
    suppressId: "CheckTagEmptyBody",
    producer: "xml-empty-tag-body",
    name: "Empty element content",
    defaultLevel: "warning",
  },
  {
    id: "builtin:php-isset-nested-access",
    suppressId: "PhpIssetCanCheckNestedAccessDirectlyInspection",
    producer: "php-isset-nested-access",
    name: "'isset' can check nested array access and sub properties directly",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:java-multiple-variables-in-declaration",
    suppressId: "MultipleVariablesInDeclaration",
    producer: "java-multiple-variables-in-declaration",
    name: "Multiple variables in one declaration",
    defaultLevel: "none",
  },
  {
    id: "builtin:java-default-not-last-case-in-switch",
    suppressId: "DefaultNotLastCaseInSwitch",
    producer: "java-default-not-last-case-in-switch",
    name: "'default' not last case in 'switch'",
    defaultLevel: "warning",
  },
  {
    id: "builtin:php-void-return-value",
    producer: "php-void-return-value",
    name: "Value returned from a 'void' function",
    defaultEnabled: false,
    defaultLevel: "error",
  },
  {
    id: "builtin:php-array-push-single-element",
    suppressId: "PhpArrayPushWithOneElementInspection",
    producer: "php-array-push-single-element",
    name: "'array_push()' with single element",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-str-functions",
    producer: "php-str-functions",
    name: "'strpos()' or 'substr()' can be replaced with 'str_*()'",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-dirname-file",
    producer: "php-dirname-file",
    name: "'dirname(__FILE__)' can be replaced with '__DIR__'",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-isset-coalesce",
    producer: "php-isset-coalesce",
    name: "'isset' can be replaced with '??'",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-is-null",
    producer: "php-is-null",
    name: "'is_null()' can be replaced with a comparison",
    defaultEnabled: false,
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-get-class",
    producer: "php-get-class",
    name: "'get_class()' can be replaced with '::class'",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-type-cast",
    producer: "php-type-cast",
    name: "Function call can be replaced with a type cast",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-combined-assignment",
    producer: "php-combined-assignment",
    name: "Assignment can be replaced with a combined assignment",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-alias-function",
    producer: "php-alias-function",
    name: "Function alias usage",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-short-ternary",
    producer: "php-short-ternary",
    name: "Ternary can be replaced with '?:'",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-redundant-cast",
    producer: "php-redundant-cast",
    name: "Redundant cast",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-static-closure",
    producer: "php-static-closure",
    name: "Closure can be static",
    defaultEnabled: false,
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-nullsafe",
    producer: "php-nullsafe",
    name: "Ternary can be replaced with '?->'",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-first-class-callable",
    producer: "php-first-class-callable",
    name: "'Closure::fromCallable()' can be replaced with a first-class callable",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:php-implode-order",
    producer: "php-implode-order",
    name: "Legacy 'implode()' argument order",
    defaultLevel: "weakWarning",
  },
  {
    id: "builtin:yaml-incompatible-types",
    suppressId: "YAMLIncompatibleTypes",
    producer: "yaml-incompatible-types",
    name: "Suspicious type mismatch",
    defaultLevel: "warning",
  },
  {
    id: "builtin:java-missorted-modifiers",
    suppressId: "MissortedModifiers",
    producer: "java-missorted-modifiers",
    name: "Missorted modifiers",
    defaultLevel: "none",
  },
  {
    id: "builtin:java-text-label-in-switch-statement",
    suppressId: "TextLabelInSwitchStatement",
    producer: "java-text-label-in-switch-statement",
    name: "Text label in 'switch' statement",
    defaultLevel: "warning",
  },
  {
    id: "builtin:html-empty-self-closing-tag",
    suppressId: "CheckEmptyScriptTag",
    producer: "html-empty-self-closing-tag",
    name: "Empty tag",
    defaultLevel: "warning",
  },
  {
    id: "builtin:css-overwritten-property",
    suppressId: "CssOverwrittenProperties",
    producer: "css-overwritten-property",
    name: "Overwritten property",
    defaultLevel: "warning",
  },
  {
    id: "builtin:css-redundant-unit",
    suppressId: "CssRedundantUnit",
    producer: "css-redundant-unit",
    name: "Redundant measure unit",
    defaultLevel: "warning",
  },
  {
    id: "builtin:html-duplicate-id",
    suppressId: "XmlDuplicatedId",
    producer: "html-duplicate-id",
    name: "Duplicate 'id' attribute",
    defaultLevel: "error",
  },
  {
    id: "builtin:html-deprecated-tag",
    suppressId: "HtmlDeprecatedTag",
    producer: "html-deprecated-tag",
    name: "Obsolete tag",
    defaultLevel: "warning",
  },
  {
    id: "builtin:html-missing-closing-tag",
    suppressId: "HtmlMissingClosingTag",
    producer: "html-missing-closing-tag",
    name: "Missing closing tag",
    defaultLevel: "none",
  },
  {
    id: "builtin:php-unnecessary-else-branch",
    suppressId: "PhpUnnecessaryElseBranchInspection",
    producer: "php-unnecessary-else-branch",
    name: "Unnecessary 'else'",
    defaultLevel: "none",
  },
  {
    id: "builtin:php-switch-match",
    producer: "php-switch-match",
    name: "'switch' can be replaced with 'match' expression",
    defaultLevel: "weakWarning",
  },
];

const BUILTIN_BY_ID = new Map(BUILTIN_INSPECTIONS.map((b) => [b.id, b]));
const BUILTIN_BY_PRODUCER = new Map(BUILTIN_INSPECTIONS.map((b) => [b.producer, b]));

export const producerInspectionId = (producer: string) => BUILTIN_BY_PRODUCER.get(producer)?.id ?? `lsp:${producer}`;

export const codeInspectionId = (base: string, code: string) => `${base}:${code}`;

export interface InspectionRef {
  id: string;
  name: string;
}

/** The inspection a diagnostic belongs to, the reference's `diagnosticInspection`. */
export function diagnosticInspection(producer: string, d: { code: string | null }): InspectionRef | null {
  if (!producer) return null;
  const own = d.code ? BUILTIN_BY_ID.get(d.code) : undefined;
  if (own) return { id: own.id, name: own.name };
  const builtin = BUILTIN_BY_PRODUCER.get(producer);
  if (builtin && !(builtin.byCode && d.code)) return { id: builtin.id, name: builtin.name };
  const base = producerInspectionId(producer);
  const name = builtin?.name ?? producer;
  return d.code ? { id: codeInspectionId(base, d.code), name: `${name} ${d.code}` } : { id: base, name };
}

export interface ProfileEntry {
  id: ProfileId;
  label: string;
  level: ProfileLevel;
}

const CUSTOM_ID = /^(ide|project):(.+)$/;

export const customProfileId = (level: ProfileLevel, key: string): ProfileId => `${level}:${key}`;

/** Where a profile is stored: its level, and its key among that level's copies. */
export function profileLocation(id: ProfileId): { level: ProfileLevel; key: string | null } {
  if (id === "project") return { level: "project", key: null };
  const m = CUSTOM_ID.exec(id);
  if (!m) return { level: "ide", key: null };
  return { level: m[1] as ProfileLevel, key: m[2] };
}

const obj = (v: unknown): Record<string, unknown> =>
  v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
const LEVELS = new Set<string>(INSPECTION_LEVELS.map((l) => l.value));

function validateOverrides(raw: unknown): Record<string, InspectionOverride> {
  const out: Record<string, InspectionOverride> = {};
  for (const [id, v] of Object.entries(obj(raw))) {
    const o = obj(v);
    const entry: InspectionOverride = {};
    if (typeof o.enabled === "boolean") entry.enabled = o.enabled;
    if (typeof o.severity === "string" && LEVELS.has(o.severity)) entry.severity = o.severity as InspectionLevel;
    if (id && Object.keys(entry).length) out[id] = entry;
  }
  return out;
}

function validateCustom(raw: unknown): Record<string, CustomProfile> {
  const out: Record<string, CustomProfile> = {};
  for (const [key, v] of Object.entries(obj(raw))) {
    const o = obj(v);
    if (!key.trim()) continue;
    const name = typeof o.name === "string" && o.name.trim() ? o.name.trim() : key;
    const description = typeof o.description === "string" ? o.description.trim() : "";
    out[key] = { name, ...(description ? { description } : {}), overrides: validateOverrides(o.overrides) };
  }
  return out;
}

/** Validated inspection settings, as the reference's `validateInspections` reads them. */
export function validateInspections(raw: unknown): InspectionSettingsValid {
  const r = obj(raw);
  const profile =
    typeof r.profile === "string" && (r.profile === "project" || CUSTOM_ID.test(r.profile)) ? r.profile : "default";
  return {
    profile,
    default: validateOverrides(r.default),
    project: validateOverrides(r.project),
    defaultDescription: typeof r.defaultDescription === "string" ? r.defaultDescription.trim() : "",
    projectDescription: typeof r.projectDescription === "string" ? r.projectDescription.trim() : "",
    ideProfiles: validateCustom(r.ideProfiles),
    projectProfiles: validateCustom(r.projectProfiles),
  };
}

/** Profiles to choose from: project level first, then IDE level; copies by name. */
export function listProfiles(s: InspectionSettingsValid, hasProject: boolean): ProfileEntry[] {
  const copies = (level: ProfileLevel, map: CustomProfiles): ProfileEntry[] =>
    Object.entries(map)
      .map(([key, p]) => ({ id: customProfileId(level, key), label: p.name, level }))
      .sort((a, b) => a.label.localeCompare(b.label));
  const project: ProfileEntry[] = hasProject
    ? [{ id: "project", label: PROFILE_LABELS.project, level: "project" }, ...copies("project", s.projectProfiles)]
    : [];
  return [...project, { id: "default", label: PROFILE_LABELS.default, level: "ide" }, ...copies("ide", s.ideProfiles)];
}

function customOf(s: InspectionSettingsValid, id: ProfileId): CustomProfile | undefined {
  const { level, key } = profileLocation(id);
  if (key === null) return undefined;
  return (level === "ide" ? s.ideProfiles : s.projectProfiles)[key];
}

/** Overrides of a named profile. */
export function overridesOf(s: InspectionSettingsValid, id: ProfileId): ProfileOverrides {
  if (id === "default") return s.default;
  if (id === "project") return s.project;
  return customOf(s, id)?.overrides ?? {};
}

/** Whether profile `id` exists (project-level ones only with a project open). */
export function profileExists(s: InspectionSettingsValid, id: ProfileId, hasProject: boolean): boolean {
  if (id === "default") return true;
  if (profileLocation(id).level === "project" && !hasProject) return false;
  return id === "project" || !!customOf(s, id);
}

/** The profile that applies: the chosen one when it exists, else `default`. */
export function effectiveProfileId(s: InspectionSettingsValid, hasProject: boolean): ProfileId {
  return profileExists(s, s.profile, hasProject) ? s.profile : "default";
}

export function profileLabel(s: InspectionSettingsValid, id: ProfileId): string {
  if (id === "default" || id === "project") return PROFILE_LABELS[id];
  return customOf(s, id)?.name ?? id;
}

/** The editor severity a highlighting level shows as, the reference's `levelSeverity`. */
export function levelSeverity(level: InspectionLevel): "error" | "warning" | "info" | "hint" {
  const map: Record<InspectionLevel, "error" | "warning" | "info" | "hint"> = {
    error: "error",
    warning: "warning",
    weakWarning: "info",
    serverProblem: "warning",
    typo: "info",
    none: "hint",
  };
  return map[level];
}

/** Validated inspections of the effective settings, read from the wire. */
export async function readInspections(): Promise<InspectionSettingsValid> {
  const tree = await call(invoke<Record<string, unknown>>("settings_get", { scope: "project" }));
  return validateInspections(tree.inspections);
}

const inspectionSettings = signal<InspectionSettingsValid | null>(null);

/** The settings as of the last read, or the defaults before one arrived. */
export function inspectionSettingsOf(): InspectionSettingsValid {
  return inspectionSettings() ?? validateInspections({});
}

/** Re-reads the settings; a panel calls this on connect and on `settingsChanged`. */
export async function refreshInspectionSettings(): Promise<void> {
  try {
    inspectionSettings.set(await readInspections());
  } catch {
    // Unreadable settings leave the last good ones in place.
  }
}

/** The profile in effect and its overrides, the reference's `inspectionProfile()`. */
export function activeProfile(): { id: ProfileId; overrides: ProfileOverrides } {
  const s = inspectionSettingsOf();
  const id = effectiveProfileId(s, true);
  return { id, overrides: overridesOf(s, id) };
}

export function activeProfileLabel(): string {
  const s = inspectionSettingsOf();
  return profileLabel(s, effectiveProfileId(s, true));
}

/** The profiles to pick from, the settings page's list. */
export function profileChoices(): { id: ProfileId; label: string }[] {
  const s = inspectionSettingsOf();
  return listProfiles(s, true).map((p) => ({ id: p.id, label: p.label }));
}

/** Sets which profile is in effect, the settings page's `inspections.profile` write. */
export async function setActiveProfile(id: ProfileId): Promise<void> {
  const scope = profileLocation(id).level === "project" ? "project" : "global";
  await call(invoke("settings_set", { scope, key: "inspections.profile", value: JSON.stringify(id) }));
  await refreshInspectionSettings();
}

/** `overrides` with `patch` applied to inspection `id` (empty entries removed). */
export function patchOverride(
  overrides: ProfileOverrides,
  id: string,
  patch: (o: InspectionOverride) => InspectionOverride,
): Record<string, InspectionOverride> {
  const next: Record<string, InspectionOverride> = { ...overrides };
  const entry: Record<string, unknown> = { ...patch({ ...overrides[id] }) };
  for (const k of Object.keys(entry)) if (entry[k] === undefined) delete entry[k];
  if (Object.keys(entry).length) next[id] = entry as InspectionOverride;
  else delete next[id];
  return next;
}

/**
 * Changes inspection `id` in the profile in effect and stores it, the reference's
 * `updateInspection`: the level a profile lives at decides both the settings key
 * (`inspections.project`, `inspections.default`, `inspections.ideProfiles` /
 * `inspections.projectProfiles`) and the scope the write goes to.
 */
export async function updateInspection(
  s: InspectionSettingsValid,
  id: string,
  patch: (o: InspectionOverride) => InspectionOverride,
): Promise<void> {
  const { level, key } = profileLocation(effectiveProfileId(s, true));
  const scope = level === "project" ? "project" : "global";
  let settingKey: string;
  let value: unknown;
  if (key === null) {
    settingKey = level === "project" ? "inspections.project" : "inspections.default";
    value = patchOverride(level === "project" ? s.project : s.default, id, patch);
  } else {
    const field = level === "project" ? "projectProfiles" : "ideProfiles";
    const profile = s[field][key];
    if (!profile) return;
    settingKey = `inspections.${field}`;
    value = { ...s[field], [key]: { ...profile, overrides: patchOverride(profile.overrides, id, patch) } };
  }
  await call(invoke("settings_set", { scope, key: settingKey, value: JSON.stringify(value) }));
}

export const disableInspection = (s: InspectionSettingsValid, id: string) =>
  updateInspection(s, id, (o) => ({ ...o, enabled: false }));

/** Sets or clears an inspection's severity, `undefined` back to its default. */
export const setInspectionSeverity = (s: InspectionSettingsValid, id: string, severity: InspectionLevel | undefined) =>
  updateInspection(s, id, (o) => ({ ...o, severity }));

/**
 * The problems of one producer with the profile applied, the reference's
 * `applyProfile`: an inspection the profile turns off disappears, its code's
 * own override wins over the producer's, and a level remaps the severity.
 */
/** Whether inspection `id` is on without a profile turning it on. */
export function enabledByDefault(id: string): boolean {
  return BUILTIN_BY_ID.get(id)?.defaultEnabled ?? true;
}

/** The level an inspection without a profile override reports at. */
function defaultLevelOf(id: string): InspectionLevel | undefined {
  return BUILTIN_BY_ID.get(id)?.defaultLevel;
}

export function applyProfile<D extends { severity: "error" | "warning" | "info" | "hint"; code?: string | null }>(
  profile: ProfileOverrides,
  producer: string,
  items: readonly D[],
): readonly D[] {
  const base = producerInspectionId(producer);
  const own = profile[base];
  if (!(own?.enabled ?? enabledByDefault(base))) return [];
  const fallback = BUILTIN_BY_PRODUCER.get(producer)?.defaultLevel;
  let changed = false;
  const out: D[] = [];
  for (const d of items) {
    const codeId = d.code ? codeInspectionId(base, d.code) : undefined;
    const code = codeId ? profile[codeId] : undefined;
    if (code?.enabled === false) {
      changed = true;
      continue;
    }
    const level = code?.severity ?? own?.severity ?? (codeId ? defaultLevelOf(codeId) : undefined) ?? fallback;
    const severity = level ? levelSeverity(level) : d.severity;
    if (severity !== d.severity) {
      changed = true;
      out.push({ ...d, severity });
    } else {
      out.push(d);
    }
  }
  return changed ? out : items;
}

/** Applies `profile` to diagnostics of mixed producers (Inspect Code results). */
export function applyProfileMixed<
  D extends { severity: "error" | "warning" | "info" | "hint"; source: string | null; code?: string | null },
>(profile: ProfileOverrides, items: readonly D[]): D[] {
  const byProducer = new Map<string, D[]>();
  for (const d of items) {
    const p = d.source ?? "";
    let list = byProducer.get(p);
    if (!list) byProducer.set(p, (list = []));
    list.push(d);
  }
  return [...byProducer].flatMap(([p, list]) => applyProfile(profile, p, list));
}
