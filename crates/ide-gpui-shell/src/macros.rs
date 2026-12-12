//! Edit › Macros (IDEA's ActionMacroManager, macros/model.ts): a macro is
//! the list of actions the user ran plus the text they typed in the editor.
//! The last recording and the named macros persist in the host's data dir
//! (`macros.json`, the TS localStorage entry `openidea.macros.v1`).
//!
//! Port scope (model.ts's shape kept, honestly narrowed): actions record
//! without their argument (port action runs carry no payload — RunFn has no
//! args, actions/mod.rs:5), typed text records per edit batch, editor
//! caret/editing keys do not record (the kit editor consumes them before
//! any shell-visible surface; TS's EDITOR_KEY_COMMANDS has no GPUI seam
//! yet). Playback replays actions through the registry and text through
//! the focused editor's `insert`.

use ide_host::Host;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

/// One recorded step (model.ts MacroStep's action/text kinds; `key` stays
/// unused until an editor-key seam exists).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MacroStep {
    Action {
        id: String,
    },
    Text {
        text: String,
    },
    #[serde(skip)]
    Key {
        key: String,
    },
}

/// A named macro (model.ts Macro).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Macro {
    pub name: String,
    pub steps: Vec<MacroStep>,
}

/// The persisted document (model.ts read/persist, STORAGE_KEY shape).
#[derive(Default, Serialize, Deserialize)]
struct Persisted {
    last: Option<Vec<MacroStep>>,
    saved: Vec<Macro>,
}

/// The process-wide store (SHELL_ACTIONS' pattern: a plain Mutex the
/// registry's RunFn handlers and the editor pane reach without cx).
#[derive(Default)]
pub struct MacroStore {
    recording: Option<Vec<MacroStep>>,
    playing: bool,
    last: Option<Vec<MacroStep>>,
    saved: Vec<Macro>,
}

static STORE: Mutex<MacroStore> =
    Mutex::new(MacroStore { recording: None, playing: false, last: None, saved: Vec::new() });

fn with_store<T>(f: impl FnOnce(&mut MacroStore) -> T) -> Option<T> {
    STORE.lock().ok().map(|mut s| f(&mut s))
}

/// model.ts startRecording.
pub fn start_recording() {
    with_store(|s| s.recording = Some(Vec::new()));
}

/// model.ts stopRecording: the steps end the recording, a non-empty one
/// also becomes the "last macro".
pub fn stop_recording() -> Vec<MacroStep> {
    with_store(|s| {
        let rec = s.recording.take().unwrap_or_default();
        if !rec.is_empty() {
            s.last = Some(rec.clone());
        }
        rec
    })
    .unwrap_or_default()
}

/// model.ts recordStep: appends while recording (and not playing);
/// consecutive text merges into one step.
pub fn record_step(step: MacroStep) {
    with_store(|s| {
        let Some(rec) = &mut s.recording else { return };
        if s.playing {
            return;
        }
        if let MacroStep::Text { text } = &step
            && let Some(MacroStep::Text { text: prev }) = rec.last_mut()
        {
            prev.push_str(text);
            return;
        }
        rec.push(step);
    });
}

/// Records an action id (index.ts onActionExecuted): the macro's own ids
/// never record, a playback's actions neither (record_step checks the
/// recording state).
pub fn record_action(id: &str) {
    if id.starts_with("macro.") || id.starts_with("macros.") {
        return;
    }
    record_step(MacroStep::Action { id: id.to_string() });
}

/// Whether a recording is open (the `macroRecording` context key,
/// index.ts publish).
pub fn is_recording() -> bool {
    with_store(|s| s.recording.is_some()).unwrap_or(false)
}

/// Whether the last macro exists (`macroLastAvailable`).
pub fn last_available() -> bool {
    with_store(|s| s.last.as_ref().is_some_and(|l| !l.is_empty())).unwrap_or(false)
}

/// Whether any macro is saved (`macrosSaved`).
pub fn saved_exist() -> bool {
    with_store(|s| !s.saved.is_empty()).unwrap_or(false)
}

/// The saved macros' names (the Play Saved picker's rows).
pub fn saved_names() -> Vec<String> {
    with_store(|s| s.saved.iter().map(|m| m.name.clone()).collect()).unwrap_or_default()
}

/// model.ts saveMacro: trims the name, false on a clash that is not the
/// confirmed replace.
pub fn save_macro(name: &str, steps: Vec<MacroStep>, replace: Option<&str>) -> bool {
    let n = name.trim();
    if n.is_empty() {
        return false;
    }
    with_store(|s| {
        let entry = Macro { name: n.to_string(), steps };
        match s.saved.iter().position(|m| m.name == n) {
            Some(i) if Some(s.saved[i].name.as_str()) != replace => false,
            Some(i) => {
                s.saved[i] = entry;
                true
            }
            None => {
                s.saved.push(entry);
                true
            }
        }
    })
    .unwrap_or(false)
}

/// model.ts renameMacro.
pub fn rename_macro(from: &str, to: &str) -> bool {
    let n = to.trim();
    with_store(|s| {
        if n.is_empty() || (n != from && s.saved.iter().any(|m| m.name == n)) {
            return false;
        }
        if let Some(m) = s.saved.iter_mut().find(|m| m.name == from) {
            m.name = n.to_string();
            true
        } else {
            false
        }
    })
    .unwrap_or(false)
}

/// model.ts deleteMacro.
pub fn delete_macro(name: &str) {
    with_store(|s| s.saved.retain(|m| m.name != name));
}

/// model.ts playSteps: takes the steps, marks playing for the whole run
/// (the shell replays and clears); false while another playback runs.
pub fn begin_playback(steps: Vec<MacroStep>) -> Option<Vec<MacroStep>> {
    with_store(|s| {
        if s.playing {
            return None;
        }
        s.playing = true;
        Some(steps)
    })
    .flatten()
}

/// Clears the playing flag when a playback ends.
pub fn end_playback() {
    with_store(|s| s.playing = false);
}

/// The last macro's steps for Play Back Last Macro.
pub fn last_steps() -> Option<Vec<MacroStep>> {
    with_store(|s| s.last.clone()).flatten()
}

/// A saved macro's steps by name.
pub fn saved_steps(name: &str) -> Option<Vec<MacroStep>> {
    with_store(|s| s.saved.iter().find(|m| m.name == name).map(|m| m.steps.clone())).flatten()
}

/// model.ts describeStep: one line per step, for the Edit Macros list.
pub fn describe_step(step: &MacroStep, title: impl Fn(&str) -> String) -> String {
    match step {
        MacroStep::Action { id } => title(id),
        MacroStep::Text { text } => format!("Type \"{}\"", text.replace('\n', "↵")),
        MacroStep::Key { key } => format!("Press {key}"),
    }
}

/// The persistence file, `<data>/macros.json` (model.ts STORAGE_KEY's
/// localStorage slot; the port keeps it in the host data dir like
/// fs_scratches_dir's scratches).
fn persist_file(host: &Host) -> PathBuf {
    host.data_dir.join("macros.json")
}

/// Reads the persisted document (model.ts read); a corrupt file reads as
/// empty like the TS try/catch.
pub fn load(host: &Host) {
    let Ok(text) = std::fs::read_to_string(persist_file(host)) else { return };
    let Ok(doc) = serde_json::from_str::<Persisted>(&text) else { return };
    with_store(|s| {
        s.last = doc.last;
        s.saved = doc.saved.into_iter().filter(|m| !m.name.trim().is_empty()).collect();
    });
}

/// Writes the persisted document (model.ts persist).
pub fn persist(host: &Host) {
    let file = persist_file(host);
    let doc = with_store(|s| Persisted { last: s.last.clone(), saved: s.saved.clone() });
    let Some(doc) = doc else { return };
    let Ok(text) = serde_json::to_string_pretty(&doc) else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, text);
}
