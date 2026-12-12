//! The configuration-template form's fields (`TEMPLATE_KEYS`, types.ts:773-791):
//! every template can set the common extras regardless of kind.

use crate::run::config_types::TypeField;

/// `env`: the EnvDialog trigger, matching the config form's placement
/// (`TEMPLATE_KEYS`, types.ts:773-791).
pub const ENV_FIELD: TypeField = TypeField::text("env", "Environment variables").env();

/// `before_launch`: the task rows with their add popup, matching the
/// config form's placement.
pub const BEFORE_LAUNCH_FIELD: TypeField = TypeField::text("before_launch", "Before launch").before_launch();

/// The checkbox-like template extras, in TEMPLATE_KEYS order
/// (types.ts:773-791).
pub const CHECKBOX_FIELDS: &[TypeField] = &[
    TypeField::text("is_test", "Test configuration").checkbox(),
    TypeField::text("allow_parallel", "Allow parallel run").checkbox(),
    TypeField::text("include_system_env", "Include system environment variables").checkbox(),
    TypeField::text("emulate_terminal", "Emulate terminal in output").checkbox(),
    TypeField::text("show_on_stdout", "Show on stdout").checkbox(),
    TypeField::text("show_on_stderr", "Show on stderr").checkbox(),
    TypeField::text("open_tool_window", "Open tool window").checkbox(),
    TypeField::text("focus_tool_window", "Focus tool window").checkbox(),
];

/// The text-like template extras, in TEMPLATE_KEYS order.
pub const TEXT_FIELDS: &[TypeField] = &[
    TypeField::text("cwd", "Working directory"),
    TypeField::text("debug_adapter", "Debug adapter"),
    TypeField::text("env_files", "Environment files"),
    TypeField::text("stdin_file", "Input from file"),
    TypeField::text("output_file", "Output to file"),
    TypeField::text("target", "Target"),
];

/// All template fields, in TEMPLATE_KEYS order: env, before launch, the
/// checkbox extras, then the text extras.
pub fn template_fields() -> Vec<&'static TypeField> {
    let mut fields = vec![&ENV_FIELD, &BEFORE_LAUNCH_FIELD];
    fields.extend(CHECKBOX_FIELDS.iter());
    fields.extend(TEXT_FIELDS.iter());
    fields
}
