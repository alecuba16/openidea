use std::path::{Path, PathBuf};

/// A tab strip entry's content kind. Files stay `PathBuf`-keyed (the
/// entry's key is its path, the reference's input key); the two editor
/// kinds that are not files encode their input in a synthetic path
/// (`agents://session/<task>`, `github://timeline/<number>`) so the strip's
/// dedupe/close/cycle logic keeps working over one key type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabKind {
    /// A file in the editor.
    File,
    /// An agent session tab (`agent-session`, agents/index.ts:195): the
    /// task id is the tab's data.
    AgentSession { task: String },
    /// A PR timeline tab (`github.timeline`, github/index.ts:349): the
    /// PR number is the tab's data.
    PrTimeline { number: u32 },
    /// A Local History tab (`localHistory`, localHistoryKind.ts:11): the
    /// path whose history it shows is the tab's data.
    LocalHistory { path: PathBuf },
    /// A branch comparison tab (`git-branch-comparison`, CompareBranches.tsx):
    /// the two revs plus names, URL-encoded, are the tab's data
    /// (`kind:JSON[rev,currentRev,repos]`, CompareBranches.tsx:52).
    BranchComparison { branch_name: String, branch_rev: String, current_name: String, current_rev: String },
    /// An agent task's Changes tab (`agent-changes`, AgentsView.tsx's
    /// Changes toolbar entry): the task id is the tab's data.
    AgentChanges { task: String },
    /// The New Task tab (`agent-home`, model.ts:10): the home editor kind
    /// port; its key is fixed (`agent:new`, model.ts:11), so the kind carries
    /// no data.
    AgentHome,
    /// A terminal moved to the editor (terminal.moveToEditor,
    /// index.ts:192): the session id is the tab's data.
    Terminal { id: String },
    /// A Docker container's log (`dockerLog`, logEditor.tsx:33): the
    /// connection id, container id and name are the tab's data (the TS
    /// editor input's `key` and `data` folded into one key).
    DockerLog { conn: String, container: String, name: String },
    /// A swarm's board tab (`agent-swarm`, agents/model.ts:50): the
    /// swarm id is the tab's data (index.ts:242's `data.swarmId`).
    AgentSwarm { swarm: String },
}

impl TabKind {
    /// The synthetic-path scheme prefix of each kind.
    pub const AGENTS_SCHEME: &'static str = "agents://session/";
    pub const GITHUB_SCHEME: &'static str = "github://timeline/";
    pub const LOCAL_HISTORY_SCHEME: &'static str = "localhistory://";
    pub const BRANCH_COMPARISON_SCHEME: &'static str = "branchcomparison://";
    pub const AGENT_CHANGES_SCHEME: &'static str = "agentchanges://";
    pub const AGENT_HOME_SCHEME: &'static str = "agenthome://new";
    pub const TERMINAL_SCHEME: &'static str = "terminal:";
    pub const DOCKER_LOG_SCHEME: &'static str = "dockerlog://";
    pub const AGENT_SWARM_SCHEME: &'static str = "agentswarm://";

    /// The kind a tab key encodes. `sessionKey` is `agent:{task}`
    /// (agents/model.ts:36) but that collides with the tab-key grammar
    /// colon usage on some platforms' path handling, so the strip encodes
    /// the same data in an unambiguous scheme path.
    pub fn from_path(path: &Path) -> Option<TabKind> {
        let s = path.to_string_lossy();
        if let Some(task) = s.strip_prefix(Self::AGENTS_SCHEME)
            && !task.is_empty()
        {
            return Some(TabKind::AgentSession { task: task.to_owned() });
        }
        if let Some(number) = s.strip_prefix(Self::GITHUB_SCHEME)
            && let Ok(number) = number.parse::<u32>()
        {
            return Some(TabKind::PrTimeline { number });
        }
        if let Some(path) = s.strip_prefix(Self::LOCAL_HISTORY_SCHEME)
            && !path.is_empty()
        {
            return Some(TabKind::LocalHistory { path: PathBuf::from(path) });
        }
        if let Some(data) = s.strip_prefix(Self::BRANCH_COMPARISON_SCHEME)
            && let Some(kind) = decode_branch_comparison(data)
        {
            return Some(kind);
        }
        if let Some(task) = s.strip_prefix(Self::AGENT_CHANGES_SCHEME)
            && !task.is_empty()
        {
            return Some(TabKind::AgentChanges { task: task.to_owned() });
        }
        if s == Self::AGENT_HOME_SCHEME {
            return Some(TabKind::AgentHome);
        }
        if let Some(id) = s.strip_prefix(Self::TERMINAL_SCHEME)
            && !id.is_empty()
        {
            return Some(TabKind::Terminal { id: id.to_owned() });
        }
        if let Some(data) = s.strip_prefix(Self::DOCKER_LOG_SCHEME)
            && let Some(kind) = decode_docker_log(data)
        {
            return Some(kind);
        }
        if let Some(swarm) = s.strip_prefix(Self::AGENT_SWARM_SCHEME)
            && !swarm.is_empty()
        {
            return Some(TabKind::AgentSwarm { swarm: swarm.to_owned() });
        }
        None
    }

    /// The synthetic path of a kind tab, the strip's key for it. A `File`
    /// has none — its key is its own path.
    pub fn to_path(&self) -> Option<PathBuf> {
        match self {
            TabKind::File => None,
            TabKind::AgentSession { task } => Some(PathBuf::from(format!("{}{task}", Self::AGENTS_SCHEME))),
            TabKind::PrTimeline { number } => Some(PathBuf::from(format!("{}{number}", Self::GITHUB_SCHEME))),
            TabKind::LocalHistory { path } => {
                Some(PathBuf::from(format!("{}{}", Self::LOCAL_HISTORY_SCHEME, path.display())))
            }
            TabKind::BranchComparison { branch_name, branch_rev, current_name, current_rev } => {
                Some(PathBuf::from(format!(
                    "{}{}",
                    Self::BRANCH_COMPARISON_SCHEME,
                    encode_branch_comparison(branch_name, branch_rev, current_name, current_rev)
                )))
            }
            TabKind::AgentChanges { task } => Some(PathBuf::from(format!("{}{task}", Self::AGENT_CHANGES_SCHEME))),
            TabKind::AgentHome => Some(PathBuf::from(Self::AGENT_HOME_SCHEME)),
            TabKind::Terminal { id } => Some(PathBuf::from(format!("{}{id}", Self::TERMINAL_SCHEME))),
            TabKind::DockerLog { conn, container, name } => {
                Some(PathBuf::from(format!("{}{}", Self::DOCKER_LOG_SCHEME, encode_docker_log(conn, container, name))))
            }
            TabKind::AgentSwarm { swarm } => Some(PathBuf::from(format!("{}{swarm}", Self::AGENT_SWARM_SCHEME))),
        }
    }
}

/// The comparison tab's data grammar: the four fields joined with the
/// unit separator, `%`-escaped per field so the separator cannot appear
/// inside a field (a URL-style escape instead of the TS's JSON key).
fn encode_branch_comparison(branch_name: &str, branch_rev: &str, current_name: &str, current_rev: &str) -> String {
    [branch_name, branch_rev, current_name, current_rev]
        .map(|field| field.replace('%', "%25").replace('\u{1f}', "%1F"))
        .join("\u{1f}")
}

/// `encode_branch_comparison`'s inverse; None when the data does not carry
/// all four fields.
fn decode_branch_comparison(data: &str) -> Option<TabKind> {
    let fields: Vec<Option<String>> = data.split('\u{1f}').map(unescape_field).collect();
    let [branch_name, branch_rev, current_name, current_rev] = <[Option<String>; 4]>::try_from(fields).ok()?;
    Some(TabKind::BranchComparison {
        branch_name: branch_name?,
        branch_rev: branch_rev?,
        current_name: current_name?,
        current_rev: current_rev?,
    })
}

/// The docker-log tab's data grammar: connection, container id, name
/// joined with the unit separator, `%`-escaped per field (the branch
/// comparison's escape discipline).
fn encode_docker_log(conn: &str, container: &str, name: &str) -> String {
    [conn, container, name].map(|field| field.replace('%', "%25").replace('\u{1f}', "%1F")).join("\u{1f}")
}

/// `encode_docker_log`'s inverse; None when the data does not carry all
/// three fields.
fn decode_docker_log(data: &str) -> Option<TabKind> {
    let fields: Vec<Option<String>> = data.split('\u{1f}').map(unescape_field).collect();
    let [conn, container, name] = <[Option<String>; 3]>::try_from(fields).ok()?;
    Some(TabKind::DockerLog { conn: conn?, container: container?, name: name? })
}

/// A field's `%25`/`%1F` unescape, one pass left-to-right.
fn unescape_field(field: &str) -> Option<String> {
    let mut out = String::with_capacity(field.len());
    let mut rest = field;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        let (stripped, unescaped) =
            tail.strip_prefix("25").map(|s| (s, '%')).or_else(|| tail.strip_prefix("1F").map(|s| (s, '\u{1f}')))?;
        out.push(unescaped);
        rest = stripped;
    }
    out.push_str(rest);
    Some(out)
}

/// The strip label of a tab. Files keep the reference's file-name rule
/// (EditorArea's tab title is the file name, Tabs.tsx `label`); the two
/// kind tabs carry the TS editor-kind titles verbatim: the session tab
/// is the task's title with the restored-snapshot then "Agent Task"
/// fallback (agents/index.ts:195-196), the timeline tab is `#N` with the
/// unknown-number "?" arm (github/index.ts:351). `agent_title` is the
/// live task title (`data.title` fallback chain resolves there).
pub fn tab_label(entry: &TabEntry) -> String {
    let s = entry.path.to_string_lossy();
    if let Some(id) = s.strip_prefix(TabKind::TERMINAL_SCHEME)
        && !id.is_empty()
    {
        // moveToEditor's tab title: "Terminal {id}" (TerminalEditor's
        // own header names the moved tab by its session).
        return format!("Terminal {id}");
    }
    if let Some(data) = s.strip_prefix(TabKind::DOCKER_LOG_SCHEME)
        && let Some(TabKind::DockerLog { name, .. }) = decode_docker_log(data)
    {
        // dockerLogEditorTitle (logEditor.tsx:41): "{name} (Log)".
        return format!("{name} (Log)");
    }
    if let Some(task) = s.strip_prefix(TabKind::AGENTS_SCHEME) {
        return if task.is_empty() { "Agent Task".to_owned() } else { task.to_owned() };
    }
    if let Some(number) = s.strip_prefix(TabKind::GITHUB_SCHEME)
        && let Ok(number) = number.parse::<u32>()
    {
        return format!("#{number}");
    }
    if let Some(path) = s.strip_prefix(TabKind::LOCAL_HISTORY_SCHEME)
        && !path.is_empty()
    {
        // The editor-kind title verbatim (features/vcs/index.ts:516):
        // "Local History: {baseName}".
        return format!(
            "Local History: {}",
            std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        );
    }
    if let Some(data) = s.strip_prefix(TabKind::BRANCH_COMPARISON_SCHEME)
        && let Some(kind) = decode_branch_comparison(data)
    {
        // branchComparisonTitle (CompareBranches.tsx:31): "Compare
        // {current} with {branch}". The strip has no catalog context here;
        // the source shape is the label, same as the other kind arms.
        return match kind {
            TabKind::BranchComparison { current_name, branch_name, .. } => {
                format!("Compare {} with {}", current_name, branch_name)
            }
            _ => entry.path.to_string_lossy().into_owned(),
        };
    }
    if let Some(task) = s.strip_prefix(TabKind::AGENT_CHANGES_SCHEME) {
        return if task.is_empty() { "Changes".to_owned() } else { format!("Changes: {task}") };
    }
    if s == TabKind::AGENT_HOME_SCHEME {
        // model.ts homeTitle: the tab reads "New Task".
        return "New Task".to_owned();
    }
    if let Some(swarm) = s.strip_prefix(TabKind::AGENT_SWARM_SCHEME) {
        // index.ts:243-247: "Swarm · {title}" when the roster carries a
        // title; the strip knows only the id, so the tab keeps the bare
        // "Swarm" until the pane renders (the label resolves live in
        // the pane's header).
        return if swarm.is_empty() { "Swarm".to_owned() } else { format!("Swarm · {swarm}") };
    }
    entry
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| entry.path.to_string_lossy().into_owned())
}

/// One open file in the tab strip. Plain data, the Rust mirror of the
/// reference's Tab (src/editor/core/model/tabs.ts:18) minus split: one flat
/// ordered list with a single active entry, one optional preview tab and
/// per-tab pin state. The per-group split form (tabs.ts:15-32 Pane.tabs)
/// keeps each pane's list separate; the shell flattens the same model by
/// tagging every entry with its group (tabs.ts:41-47 TabsState.panes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabEntry {
    pub path: PathBuf,
    pub active: bool,
    /// tabs.ts Tab.preview: the transient editor strip tab; a preview is never
    /// pinned (openTab `preview: !!opts.preview && !opts.pinned`, tabs.ts:189).
    pub preview: bool,
    /// ui/Tabs.tsx pin toggle: pinned tabs sit at the front of the list, are
    /// excluded from preview replacement and Close Others/All (tabs.ts:6,19).
    pub pinned: bool,
    /// The entry's editor group (tabs.ts Pane.id). 0 is the pre-split flat
    /// list's marker, never a real GroupId.
    pub group: u64,
}

/// The open-files list. tabs.ts openTab dedupes by input key and activates in
/// place; closeTab's removeTabs picks the left neighbour when the active tab
/// closes (tabOptions.activateOnClose "left", left ?? right fallback,
/// tabs.ts:269-276). Modelled as plain data (like DoubleShift) so the
/// transitions are unit-testable without a window. The per-group split form
/// (tabs.ts:41-60 TabsState.panes) dedupes and activates per group: one file
/// can sit in two groups at once.
#[derive(Debug, Default, Clone)]
pub struct TabsList {
    entries: Vec<TabEntry>,
}

/// The goToTab position argument (actions.ts `tabAt`): a strip index or
/// the last tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabPosition {
    Index(usize),
    Last,
}

impl TabsList {
    pub fn new() -> Self {
        Self { entries: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[TabEntry] {
        &self.entries
    }

    /// The number of pinned tabs at the front (pinnedCount, tabs.ts:155-158:
    /// a prefix run; a hole in the middle stops the count). Group 0 form,
    /// kept for the flat-list callers.
    #[allow(dead_code)]
    fn pinned_count(&self) -> usize {
        self.entries.iter().take_while(|e| e.pinned).count()
    }

    /// Open or activate `path` as a regular tab. A path already in the list
    /// only activates and loses its preview flag (openTab existing branch,
    /// tabs.ts:180-188); a new path lands after the active tab, past the
    /// pinned prefix (openTab index math, tabs.ts:197-204), and any leftover
    /// preview tab is closed first (openTab's preview trim, tabs.ts:209-215).
    /// Single-group callers keep this flat form (group 0, the pre-split list).
    pub fn open(&mut self, path: PathBuf) -> bool {
        self.open_with(OpenOptions { path, activate: true, ..Default::default() })
    }

    /// The same open scoped to one group (openTab's pane argument,
    /// controller.ts:1677 routes the active pane): the dedupe, preview trim
    /// and activation only look at `group`'s entries, so a path open in one
    /// group opens fresh in another (tabs.ts:180-188 per-pane).
    pub fn open_in(&mut self, group: u64, path: PathBuf) -> bool {
        self.open_in_with(group, OpenOptions { path, activate: true, ..Default::default() })
    }

    /// openWith into `group` (openTab's pane, tabs.ts:160-216).
    pub fn open_in_with(&mut self, group: u64, opts: OpenOptions) -> bool {
        let OpenOptions { path, preview, pinned, activate } = opts;
        if let Some(at) = self.entries.iter().position(|e| e.group == group && e.path == path) {
            // Existing in this group: activate in place; a regular open
            // commits a preview (preview: false, tabs.ts:183).
            if !preview && self.entries[at].preview {
                self.entries[at].preview = false;
            }
            if activate {
                self.clear_active_in(group);
                self.entries[at].active = true;
            }
            return false;
        }
        // openTab: a preview is never pinned (tabs.ts:189).
        let preview = preview && !pinned;
        let entry = TabEntry { path: path.clone(), active: false, preview, pinned, group };
        if preview {
            // The preview slot is reused in place (tabs.ts:191-196).
            if let Some(at) = self.entries.iter().position(|e| e.group == group && e.preview) {
                self.entries[at] = entry;
            } else {
                let at = self.insert_index_in(group, pinned, None);
                self.entries.insert(at, entry);
            }
        } else {
            let at = self.insert_index_in(group, pinned, None);
            self.entries.insert(at, entry);
            // A new regular tab closes the group's leftover previews
            // (tabs.ts:209-215); other groups keep theirs.
            self.entries.retain(|e| !(e.group == group && e.preview));
        }
        if activate {
            self.clear_active_in(group);
            // The just-opened path activates (openTab existing/new both end
            // selected), never an entry that happens to share its flags.
            if let Some(e) = self.entries.iter_mut().find(|e| e.group == group && e.path == path) {
                e.active = true;
            }
        }
        true
    }

    /// The full openTab: preview and pin carry the reference's options
    /// (tabs.ts:160-216). Returns true when the entry was newly inserted
    /// (including replacing a preview), false when it only activated.
    pub fn open_with(&mut self, opts: OpenOptions) -> bool {
        let OpenOptions { path, preview, pinned, activate } = opts;
        if let Some(at) = self.entries.iter().position(|e| e.path == path) {
            // Existing: activate in place; a regular open commits a preview
            // (preview: false, tabs.ts:183).
            if !preview && self.entries[at].preview {
                self.entries[at].preview = false;
            }
            if activate {
                self.clear_active();
                self.entries[at].active = true;
            }
            return false;
        }
        // openTab: a preview is never pinned (tabs.ts:189).
        let preview = preview && !pinned;
        let entry = TabEntry { path: path.clone(), active: false, preview, pinned, group: 0 };
        if preview {
            // The preview slot is reused in place (tabs.ts:191-196).
            if let Some(at) = self.entries.iter().position(|e| e.preview) {
                self.entries[at] = entry;
            } else {
                let at = self.insert_index(pinned, None);
                self.entries.insert(at, entry);
            }
        } else {
            let at = self.insert_index(pinned, None);
            self.entries.insert(at, entry);
            // A new regular tab closes leftover previews (IDEA trims them on
            // every open, tabs.ts:209-215). Pinned previews cannot exist
            // (openTab's `preview && !pinned`), so no pin exception here.
            self.entries.retain(|e| !e.preview);
        }
        if activate {
            self.clear_active();
            // The just-opened path activates (openTab existing/new both end
            // selected); never the first entry that happens to share its
            // pin/preview flags.
            if let Some(e) = self.entries.iter_mut().find(|e| e.path == path) {
                e.active = true;
            }
        }
        true
    }

    fn insert_index(&self, pinned: bool, requested: Option<usize>) -> usize {
        self.insert_index_in(0, pinned, requested)
    }

    /// `insert_index` over one group's slice (openTab's index math runs over
    /// the pane's own tabs, tabs.ts:197-204); the result is an index into the
    /// flat list.
    fn insert_index_in(&self, group: u64, pinned: bool, requested: Option<usize>) -> usize {
        // The group's entries, as indices into the flat list, in strip order.
        let own: Vec<usize> =
            self.entries.iter().enumerate().filter(|(_, e)| e.group == group).map(|(ix, _)| ix).collect();
        let pins = own.iter().take_while(|&&ix| self.entries[ix].pinned).count();
        match (pinned, requested) {
            // A pinned tab lands at the end of the pinned group (tabs.ts:199).
            (true, Some(at)) => at.min(pins),
            (true, None) => pins,
            // A regular tab lands past the pins, after the active tab when no
            // index was asked (tabs.ts:200-204).
            (false, Some(at)) => at.clamp(pins, own.len()),
            (false, None) => {
                // After the active tab when one is open, else the list end
                // (openTab pushes to the end with no selection, tabs.ts:200-204).
                let active = own.iter().position(|&ix| self.entries[ix].active).map(|at| at + 1).unwrap_or(own.len());
                let at = active.max(pins).min(own.len());
                // Past the slice's end lands right after the group's last
                // entry, not the flat list's end (other groups sit between);
                // a group with no entries appends (no adjacency to keep).
                own.get(at).copied().or_else(|| own.last().map(|last| last + 1)).unwrap_or(self.entries.len())
            }
        }
    }

    fn clear_active(&mut self) {
        self.clear_active_in(0)
    }

    /// `clear_active` over one group's entries (TabsState keeps one active
    /// per pane, tabs.ts:41-47).
    fn clear_active_in(&mut self, group: u64) {
        for e in &mut self.entries {
            if e.group == group {
                e.active = false;
            }
        }
    }

    /// promoteTab (tabs.ts:231-237): a preview becomes a real tab in place,
    /// order and activity untouched; a non-preview is a no-op.
    pub fn promote(&mut self, path: &PathBuf) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|e| e.path == *path && e.preview) else {
            return false;
        };
        entry.preview = false;
        true
    }

    /// togglePin (tabs.ts:240-249): the pin flips, a pinned preview also stops
    /// being a preview; pinning moves the tab to the end of the pinned group,
    /// unpinning lands right after it.
    pub fn toggle_pin(&mut self, path: &PathBuf) -> bool {
        let Some(at) = self.entries.iter().position(|e| e.path == *path) else {
            return false;
        };
        let mut entry = self.entries.remove(at);
        entry.pinned = !entry.pinned;
        entry.preview = false;
        // Pinning lands at the end of the pinned group, unpinning right
        // after it — the same index either way over the rest (tabs.ts:245-247).
        let group = entry.group;
        let at = {
            let own: Vec<usize> =
                self.entries.iter().enumerate().filter(|(_, e)| e.group == group).map(|(ix, _)| ix).collect();
            own.iter().take_while(|&&ix| self.entries[ix].pinned).count()
        };
        self.entries.insert(at, entry);
        true
    }

    /// moveTab within the strip (tabs.ts:423-437 same-pane branch): the entry
    /// moves from its index to `to` (both sides counted with the entry still
    /// in, drag-drop semantics), the active flag follows the entry.
    pub fn move_entry(&mut self, from: usize, to: usize) -> bool {
        if from >= self.entries.len() || to >= self.entries.len() || from == to {
            return false;
        }
        let entry = self.entries.remove(from);
        // `to` is the index the entry takes in the final list: after the
        // remove, inserting at `to` lands it there for drags in either
        // direction (moveTab same-pane branch, tabs.ts:433-436).
        self.entries.insert(to, entry);
        true
    }

    /// Close the active entry and activate its left neighbour, falling back
    /// to the right one (removeTabs `left ?? right`). Returns the newly
    /// active path, or None when the close emptied the list.
    pub fn close_active(&mut self) -> Option<PathBuf> {
        let at = self.entries.iter().position(|e| e.active)?;
        self.entries.remove(at);
        let next = if at > 0 { at - 1 } else { 0 };
        let entry = self.entries.get_mut(next)?;
        entry.active = true;
        Some(entry.path.clone())
    }

    /// Close `path` wherever it sits, the one close path the reference's X,
    /// middle click, Delete and Alt+click all funnel into (Tabs.tsx:3,
    /// closeTab tabs.ts:285, canCloseTab Tabs.tsx:634). An inactive tab
    /// closes without touching the active one (only the active close moves
    /// the selection, removeTabs `left ?? right`); the last tab closing
    /// empties the list. Pinned tabs stay closable in the editor strip
    /// (protectPinned is false for editor variants, Tabs.tsx:197).
    pub fn close_tab(&mut self, path: &PathBuf) -> Option<Option<PathBuf>> {
        let at = self.entries.iter().position(|e| &e.path == path)?;
        let was_active = self.entries[at].active;
        self.entries.remove(at);
        if !was_active {
            // Some(active) = list still has tabs; None only when it emptied.
            return Some(self.entries.first().map(|e| e.path.clone()));
        }
        let next = if at > 0 { at - 1 } else { 0 };
        match self.entries.get_mut(next) {
            Some(entry) => {
                entry.active = true;
                Some(Some(entry.path.clone()))
            }
            None => Some(None),
        }
    }

    /// The tab cycle's index math, tabs.ts cycleTab: delta steps over the
    /// list wrapping modulo its length; an empty or single-tab list has
    /// nowhere to go (cycleTab's `length < 2` guard).
    pub fn cycle_index(&self, delta: i32) -> Option<usize> {
        let len = self.entries.len();
        if len < 2 {
            return None;
        }
        let idx = self.entries.iter().position(|e| e.active)? as i32;
        Some(((idx + delta).rem_euclid(len as i32)) as usize)
    }

    /// editor.nextTab / editor.prevTab: cycle and activate the neighbour,
    /// wrapping like the reference.
    pub fn cycle(&mut self, delta: i32) -> Option<PathBuf> {
        let idx = self.cycle_index(delta)?;
        self.clear_active();
        self.entries[idx].active = true;
        Some(self.entries[idx].path.clone())
    }

    /// editor.goToTab1-9 / editor.goToLastTab (actions.ts `tabAt`/`goToTab`):
    /// activate the tab at `position`, `None` when out of range. A pinned
    /// or preview tab counts like any other; the position is strip order.
    pub fn activate_at(&mut self, position: TabPosition) -> Option<PathBuf> {
        let at = match position {
            TabPosition::Index(at) => at,
            TabPosition::Last => self.entries.len().checked_sub(1)?,
        };
        self.entries.get_mut(at)?;
        self.clear_active();
        self.entries[at].active = true;
        Some(self.entries[at].path.clone())
    }

    /// closeOthers (tabs.ts:289-293): every unpinned tab except `keep`
    /// closes; the survivor activates. Returns the closed paths in strip
    /// order (the caller records them for reopenClosedTab) and the newly
    /// active path, or None when the close emptied the list.
    pub fn close_others(&mut self, keep: &PathBuf) -> (Vec<PathBuf>, Option<PathBuf>) {
        let targets: Vec<PathBuf> =
            self.entries.iter().filter(|e| !e.pinned && e.path != *keep).map(|e| e.path.clone()).collect();
        for path in &targets {
            self.close_tab(path);
        }
        // close_tab moved the selection already (left-then-right rule); if
        // `keep` itself was never active and no close moved it, activate it
        // now like closeOthers' activateTab.
        if !self.entries.iter().any(|e| e.active)
            && let Some(entry) = self.entries.iter_mut().find(|e| e.path == *keep)
        {
            entry.active = true;
        }
        let active = self.entries.iter().find(|e| e.active).map(|e| e.path.clone());
        (targets, active)
    }

    /// closeAll (tabs.ts:295-298, keepPinned false): every tab closes,
    /// pinned included — the "but Pinned" variant is TS's separate
    /// closeAllButPinned row, not this one (tabs.ts:6's survival list names
    /// Close Others / Left / Right / All but Pinned, not Close All).
    /// Returns the closed paths in strip order and the (empty) active
    /// state.
    pub fn close_all(&mut self) -> Vec<PathBuf> {
        let targets: Vec<PathBuf> = self.entries.iter().map(|e| e.path.clone()).collect();
        for path in &targets {
            self.close_tab(path);
        }
        targets
    }

    /// closeUnmodified (actions.ts:1842): every clean tab goes. The list
    /// carries no dirty flag (dirt lives on the pane), so the honest form
    /// keeps `keep` (the active tab) and every pinned one.
    pub fn close_unmodified(&mut self, keep: Option<&std::path::Path>) -> Vec<PathBuf> {
        let targets: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|e| !e.pinned && keep != Some(e.path.as_path()))
            .map(|e| e.path.clone())
            .collect();
        for path in &targets {
            self.close_tab(path);
        }
        targets
    }

    /// closeAllButPinned (actions.ts:1845): everything except the pinned
    /// prefix (closeAll keepPinned).
    pub fn close_all_but_pinned(&mut self) -> Vec<PathBuf> {
        let targets: Vec<PathBuf> = self.entries.iter().filter(|e| !e.pinned).map(|e| e.path.clone()).collect();
        for path in &targets {
            self.close_tab(path);
        }
        targets
    }

    /// closeToLeft / closeToRight (actions.ts:1851-1863): every unpinned
    /// tab before / after the active one.
    pub fn close_tabs_to_side(&mut self, right: bool) -> Vec<PathBuf> {
        let Some(index) = self.entries.iter().position(|e| e.active) else {
            return Vec::new();
        };
        let targets: Vec<PathBuf> = if right {
            self.entries[index + 1..].iter().filter(|e| !e.pinned).map(|e| e.path.clone()).collect()
        } else {
            self.entries[..index].iter().filter(|e| !e.pinned).map(|e| e.path.clone()).collect()
        };
        for path in &targets {
            self.close_tab(path);
        }
        targets
    }

    /// The editor.closeReadOnlyTabs fallback (actions.ts:1863): the port
    /// carries no read-only tab state, so the honest form is the unpinned
    /// sweep (the pinned filter keeps TS's pinned protection).
    pub fn close_unpinned(&mut self) -> Vec<PathBuf> {
        self.close_all_but_pinned()
    }
}

/// The reference's OpenTabOptions slice the editor strip uses (tabs.ts:160):
/// preview marks a transient open, pinned opens into the pinned group,
/// activate false opens without stealing the selection.
#[derive(Debug, Default, Clone)]
pub struct OpenOptions {
    pub path: PathBuf,
    pub preview: bool,
    pub pinned: bool,
    pub activate: bool,
}

impl OpenOptions {
    pub fn new(path: PathBuf) -> Self {
        Self { path, activate: true, ..Default::default() }
    }

    pub fn preview(mut self) -> Self {
        self.preview = true;
        self
    }

    pub fn pinned(mut self) -> Self {
        self.pinned = true;
        self
    }

    pub fn without_activating(mut self) -> Self {
        self.activate = false;
        self
    }
}

/// Whether a tab's close X renders, Tabs.module.css `.close` opacity rule:
/// hidden until the row hovers, always on for the selected tab.
/// Plain data, unit-testable.
pub fn close_x_visible(active: bool, hovered: bool) -> bool {
    active || hovered
}

/// The closed-tabs ring behind editor.reopenClosedTab (tabs.ts:50 MAX_CLOSED
/// — the shell keeps the reference's 50; the brief's 10 was the IDEA
/// default, the TS code says 50 and the port follows the code). Most
/// recently closed last: `pop` is the reopen order, `removeTabs`'s
/// `closed.reverse()` push order.
#[derive(Debug, Default, Clone)]
pub struct ClosedTabs {
    entries: Vec<PathBuf>,
}

impl ClosedTabs {
    /// MAX_CLOSED (tabs.ts:49).
    pub const MAX: usize = 50;

    /// Record closed tabs, oldest entry first (removeTabs reverses its
    /// batch so the last-closed lands last).
    pub fn record(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            self.entries.retain(|p| *p != path);
            self.entries.push(path);
        }
        let overflow = self.entries.len().saturating_sub(Self::MAX);
        if overflow > 0 {
            self.entries.drain(0..overflow);
        }
    }

    /// reopenClosed (tabs.ts:350-365): pop the most recent entry that is
    /// not already open (the open filter is the caller's; here only the
    /// pop, with already-open entries skipped and dropped like the
    /// reference's while-loop continue).
    pub fn pop_closed_not_open(&mut self, open: &[PathBuf]) -> Option<PathBuf> {
        while let Some(entry) = self.entries.pop() {
            if !open.contains(&entry) {
                return Some(entry);
            }
        }
        None
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The per-entry close-X rule the strip asks for: the CSS visibility plus the
/// reference's pinned rule — the editor strip keeps pinned tabs closable via
/// gestures but hides their X (the pin sits in its place, Tabs.tsx:41-46
/// showCloseButton semantics; protectPinned is false for editor variants,
/// Tabs.tsx:197, so a middle click on a pinned tab still closes).
pub fn close_x_for_entry(entry: &TabEntry, hovered: bool) -> bool {
    !entry.pinned && close_x_visible(entry.active, hovered)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str) -> PathBuf {
        PathBuf::from(name)
    }

    #[test]
    fn open_same_path_twice_is_one_entry() {
        let mut tabs = TabsList::new();
        assert!(tabs.open(p("a.rs")));
        assert!(!tabs.open(p("a.rs")));
        assert_eq!(tabs.entries().len(), 1);
        assert_eq!(tabs.entries()[0].path, p("a.rs"));
    }

    #[test]
    fn open_different_paths_preserves_order() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("a.rs"), p("b.rs"), p("c.rs")]);
    }

    #[test]
    fn activate_keeps_order_and_marks_active() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        tabs.open(p("a.rs"));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("a.rs"), p("b.rs"), p("c.rs")]);
        assert!(!tabs.entries()[1].active);
        assert!(tabs.entries()[0].active);
    }

    #[test]
    fn close_active_picks_left_neighbour() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        assert_eq!(tabs.close_active(), Some(p("b.rs")));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("a.rs"), p("b.rs")]);
        assert!(tabs.entries()[1].active);
    }

    #[test]
    fn close_first_active_falls_back_to_right() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("a.rs"));
        assert_eq!(tabs.close_active(), Some(p("b.rs")));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("b.rs")]);
        assert!(tabs.entries()[0].active);
    }

    #[test]
    fn close_last_clears() {
        let mut tabs = TabsList::new();
        tabs.open(p("only.rs"));
        assert_eq!(tabs.close_active(), None);
        assert!(tabs.is_empty());
    }

    #[test]
    fn close_x_visibility_matches_the_reference_css() {
        // Tabs.module.css: .close is opacity 0 until .tab:hover, .selected
        // (active) always shows it; a pinned tab shows the pin instead.
        assert!(!close_x_visible(false, false), "idle inactive tab hides the X");
        assert!(close_x_visible(false, true), "hover reveals the X");
        assert!(close_x_visible(true, false), "active tab always shows the X");
        assert!(
            !close_x_for_entry(
                &TabEntry { path: p("a.rs"), active: true, preview: false, pinned: true, group: 0 },
                true
            ),
            "pinned tab hides the X"
        );
        assert!(
            close_x_for_entry(
                &TabEntry { path: p("a.rs"), active: false, preview: false, pinned: false, group: 0 },
                true
            ),
            "unpinned hovered shows the X"
        );
    }

    #[test]
    fn closing_an_inactive_tab_leaves_the_active_one_alone() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        // b is not active; closing it must not move the selection.
        assert_eq!(tabs.close_tab(&p("b.rs")), Some(Some(p("a.rs"))));
        assert!(tabs.entries().iter().all(|e| e.active == (e.path == p("c.rs"))));
    }

    #[test]
    fn closing_the_active_tab_by_path_picks_left_neighbour() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        // c is active (opened last); closing it activates b.
        assert_eq!(tabs.close_tab(&p("c.rs")), Some(Some(p("b.rs"))));
        assert!(tabs.entries()[1].active);
    }

    #[test]
    fn closing_the_last_tab_by_path_empties_the_list() {
        let mut tabs = TabsList::new();
        tabs.open(p("only.rs"));
        assert_eq!(tabs.close_tab(&p("only.rs")), Some(None));
        assert!(tabs.is_empty());
        assert_eq!(tabs.close_tab(&p("gone.rs")), None, "unknown path is a no-op");
    }

    #[test]
    fn per_group_open_dedupes_and_activates_independently() {
        // TabsState.panes (tabs.ts:41-47): each group owns its dedupe and its
        // active marker; one path can sit in two groups at once.
        let mut tabs = TabsList::new();
        assert!(tabs.open_in(1, p("a.rs")));
        assert!(tabs.open_in(2, p("a.rs")), "the same path opens fresh in another group");
        assert!(!tabs.open_in(1, p("a.rs")), "the group's own dedupe holds");
        assert_eq!(tabs.entries().len(), 2);
        assert!(tabs.entries().iter().all(|e| e.active), "one active per group, both groups have theirs");
        // Closing in one group leaves the other group's copy alone: it is a
        // separate entry (tabs.ts per-pane tabs), so the list still holds it.
        assert_eq!(tabs.close_tab(&p("a.rs")), Some(Some(p("a.rs"))));
        assert_eq!(tabs.entries().len(), 1);
        assert_eq!(tabs.entries()[0].group, 2);
        assert!(tabs.entries()[0].active);
    }

    #[test]
    fn per_group_open_keeps_insertion_within_the_group_slice() {
        let mut tabs = TabsList::new();
        assert!(tabs.open_in(1, p("a.rs")));
        assert!(tabs.open_in(1, p("b.rs")));
        assert!(tabs.open_in(2, p("c.rs")));
        assert!(tabs.open_in(1, p("d.rs")), "after the active tab inside group 1");
        let order: Vec<(u64, PathBuf)> = tabs.entries().iter().map(|e| (e.group, e.path.clone())).collect();
        assert_eq!(order, vec![(1, p("a.rs")), (1, p("b.rs")), (1, p("d.rs")), (2, p("c.rs"))]);
        assert!(tabs.entries()[2].active);
        assert!(tabs.entries()[3].active);
    }

    #[test]
    fn per_group_preview_trim_stays_scoped() {
        // openTab's preview trim (tabs.ts:209-215) only touches the pane's own
        // previews.
        let mut tabs = TabsList::new();
        tabs.open_with(OpenOptions::new(p("x.rs")).preview());
        assert!(tabs.open_in(2, p("b.rs")));
        assert!(tabs.entries().iter().any(|e| e.preview && e.group == 0), "group 0 keeps its preview");
        assert!(tabs.entries().iter().any(|e| e.group == 2));
    }

    #[test]
    fn cycle_wraps_like_the_reference_cycle_tab() {
        // tabs.ts cycleTab: (idx + delta + len) % len, so cmd+shift+] on the
        // last tab wraps to the first.
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        assert_eq!(tabs.cycle(1), Some(p("a.rs")));
        assert_eq!(tabs.cycle(1), Some(p("b.rs")));
        assert_eq!(tabs.cycle(1), Some(p("c.rs")));
        assert_eq!(tabs.cycle(1), Some(p("a.rs")), "wraps at the end");
        assert_eq!(tabs.cycle(-1), Some(p("c.rs")), "prev wraps back too");
        assert_eq!(tabs.cycle(-3), Some(p("c.rs")), "a full loop is identity");
    }

    #[test]
    fn cycle_on_zero_or_one_tabs_is_a_no_op() {
        // cycleTab's length < 2 guard: nothing to cycle.
        let mut empty = TabsList::new();
        assert_eq!(empty.cycle(1), None);
        let mut single = TabsList::new();
        single.open(p("only.rs"));
        assert_eq!(single.cycle(1), None);
        assert!(single.entries()[0].active, "selection untouched");
    }

    #[test]
    fn activate_at_selects_strip_position_and_last() {
        // goToTab (actions.ts:971-976): the strip position activates, out of
        // range stays quiet.
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        assert_eq!(tabs.activate_at(TabPosition::Index(2)), Some(p("c.rs")));
        assert!(tabs.entries()[2].active);
        assert!(!tabs.entries()[0].active, "the previous active one clears");
        assert_eq!(tabs.activate_at(TabPosition::Last), Some(p("c.rs")));
        assert_eq!(tabs.activate_at(TabPosition::Index(9)), None);
        let mut empty = TabsList::new();
        assert_eq!(empty.activate_at(TabPosition::Last), None);
        assert_eq!(empty.activate_at(TabPosition::Index(0)), None);
    }

    // --- preview -----------------------------------------------------------

    #[test]
    fn a_preview_opens_transient_and_is_replaced_in_place() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open_with(OpenOptions::new(p("x.rs")).preview());
        assert_eq!(tabs.entries().len(), 3, "a preview adds an entry");
        assert!(tabs.entries()[2].preview);
        assert!(tabs.entries()[2].active, "the preview activates");
        // The next preview replaces the slot, order and count unchanged
        // (openTab tabs.ts:191-196).
        tabs.open_with(OpenOptions::new(p("y.rs")).preview());
        assert_eq!(tabs.entries().len(), 3);
        assert_eq!(tabs.entries()[2].path, p("y.rs"));
        assert!(tabs.entries()[2].preview && tabs.entries()[2].active);
    }

    #[test]
    fn a_regular_open_commits_the_preview_in_place() {
        // openTab existing branch: opening a previewed path as a regular tab
        // flips preview off, order preserved (tabs.ts:180-188).
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open_with(OpenOptions::new(p("x.rs")).preview());
        assert!(tabs.entries()[1].preview);
        tabs.open(p("x.rs"));
        assert_eq!(tabs.entries().len(), 2);
        assert!(!tabs.entries()[1].preview, "committed to a real tab");
        assert!(tabs.entries()[1].active);
    }

    #[test]
    fn a_new_regular_tab_closes_leftover_previews() {
        // openTab's preview trim: every open of a new regular tab closes the
        // preview (IDEA trims previews on every open, tabs.ts:209-215).
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open_with(OpenOptions::new(p("x.rs")).preview());
        tabs.open(p("b.rs"));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("a.rs"), p("b.rs")]);
        assert!(!tabs.entries().iter().any(|e| e.preview));
    }

    #[test]
    fn a_regular_open_of_the_same_path_keeps_it() {
        // Existing path opened regularly: activate, no trim of anything.
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open_with(OpenOptions::new(p("x.rs")).preview());
        tabs.open(p("a.rs"));
        assert_eq!(tabs.entries().len(), 2, "no duplicate");
        assert!(tabs.entries()[1].preview, "preview kept; a.rs was no new tab");
        assert!(tabs.entries()[0].active);
    }

    #[test]
    fn promote_turns_the_preview_real_in_place() {
        // promoteTab (tabs.ts:231-237): only a preview promotes; a real tab
        // or unknown path is a no-op.
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open_with(OpenOptions::new(p("x.rs")).preview());
        assert!(tabs.promote(&p("x.rs")));
        assert!(!tabs.entries()[1].preview);
        assert_eq!(tabs.entries()[1].path, p("x.rs"), "stays in place");
        assert!(!tabs.promote(&p("x.rs")), "already real");
        assert!(!tabs.promote(&p("a.rs")), "was never a preview");
        assert!(!tabs.promote(&p("gone.rs")));
    }

    // --- pin ---------------------------------------------------------------

    #[test]
    fn pinning_moves_the_tab_to_the_end_of_the_pinned_group() {
        // togglePin (tabs.ts:240-249).
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        assert!(tabs.toggle_pin(&p("b.rs")));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("b.rs"), p("a.rs"), p("c.rs")], "b leads the list");
        assert!(tabs.entries()[0].pinned && !tabs.entries()[0].preview);
        // A second pin lands after b, the group grows in pin order.
        assert!(tabs.toggle_pin(&p("a.rs")));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("b.rs"), p("a.rs"), p("c.rs")]);
        assert!(tabs.entries()[0].pinned && tabs.entries()[1].pinned);
    }

    #[test]
    fn unpinning_lands_right_after_the_pinned_group() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        tabs.toggle_pin(&p("a.rs"));
        tabs.toggle_pin(&p("b.rs"));
        // pins: a, b; c real. Unpin a: it lands right after the pins (b).
        assert!(tabs.toggle_pin(&p("a.rs")));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("b.rs"), p("a.rs"), p("c.rs")]);
        assert!(tabs.entries()[0].pinned && tabs.entries()[0].path == p("b.rs"));
        assert!(!tabs.entries()[1].pinned);
    }

    #[test]
    fn pinning_a_preview_drops_the_preview_flag() {
        // togglePin sets preview: false (tabs.ts:244).
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open_with(OpenOptions::new(p("x.rs")).preview());
        assert!(tabs.toggle_pin(&p("x.rs")));
        assert!(tabs.entries()[0].pinned);
        assert!(!tabs.entries()[0].preview);
    }

    #[test]
    fn a_pinned_open_lands_in_the_pinned_group() {
        // openTab: a pinned tab inserts at pinnedCount (tabs.ts:198-200).
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open_with(OpenOptions::new(p("pin.rs")).pinned());
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("pin.rs"), p("a.rs"), p("b.rs")]);
        assert!(tabs.entries()[0].pinned);
        assert!(tabs.entries()[0].active);
    }

    #[test]
    fn pinned_and_preview_options_are_exclusive() {
        // openTab: preview is false when pinned (tabs.ts:189).
        let mut tabs = TabsList::new();
        tabs.open_with(OpenOptions::new(p("p.rs")).pinned().preview());
        assert!(tabs.entries()[0].pinned);
        assert!(!tabs.entries()[0].preview);
    }

    // --- drag reorder ------------------------------------------------------

    #[test]
    fn move_entry_reorders_and_the_active_flag_follows_the_entry() {
        // moveTab's same-pane branch (tabs.ts:433-436): live reorder, the
        // active flag rides the entry, not the index.
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        assert!(tabs.move_entry(2, 0), "drag c to the front");
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("c.rs"), p("a.rs"), p("b.rs")]);
        assert!(tabs.entries()[0].active, "activity follows the moved entry");
        // Backwards drag, indices counted with the entry still in.
        assert!(tabs.move_entry(0, 2));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![p("a.rs"), p("b.rs"), p("c.rs")]);
        assert!(tabs.entries()[2].active);
    }

    #[test]
    fn move_entry_rejects_out_of_range_and_identity() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        assert!(!tabs.move_entry(0, 0));
        assert!(!tabs.move_entry(0, 2), "out of range");
        assert!(!tabs.move_entry(2, 0), "out of range");
    }

    // --- open without activating -------------------------------------------

    #[test]
    fn open_without_activating_keeps_the_current_selection() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open_with(OpenOptions::new(p("b.rs")).without_activating());
        assert!(tabs.entries()[0].active, "a stays active");
        assert!(!tabs.entries()[1].active);
    }

    // --- kind tabs ---------------------------------------------------------

    #[test]
    fn kind_paths_round_trip_through_from_path() {
        let session = TabKind::AgentSession { task: "task-7".into() };
        let timeline = TabKind::PrTimeline { number: 42 };
        let sp = session.to_path().unwrap();
        let tp = timeline.to_path().unwrap();
        assert_eq!(sp, p("agents://session/task-7"));
        assert_eq!(tp, p("github://timeline/42"));
        assert_eq!(TabKind::from_path(&sp), Some(session));
        assert_eq!(TabKind::from_path(&tp), Some(timeline));
        // A file never matches a scheme (github/index.ts:351's `#?` arm is
        // the unknown-number case, not a file).
        assert_eq!(TabKind::from_path(&p("src/agents.rs")), None);
    }

    #[test]
    fn from_path_rejects_malformed_schemes() {
        // No task id, non-numeric number, trailing junk: none is a kind tab.
        assert_eq!(TabKind::from_path(&p("agents://session/")), None);
        assert_eq!(TabKind::from_path(&p("github://timeline/x")), None);
        assert_eq!(TabKind::from_path(&p("github://timeline/12a")), None);
    }

    #[test]
    fn agent_home_round_trips_and_titles() {
        let home = TabKind::AgentHome;
        let path = home.to_path().unwrap();
        assert_eq!(TabKind::from_path(&path), Some(home));
        assert_eq!(tab_label(&TabEntry { path, active: true, preview: false, pinned: false, group: 0 }), "New Task");
        // Only the fixed key matches; anything else is not the home tab.
        assert_eq!(TabKind::from_path(&p("agenthome://other")), None);
    }

    #[test]
    fn kind_tabs_dedupe_by_their_synthetic_path() {
        // The strip's key is the path: opening the same task twice is one
        // entry, the openTab dedupe (tabs.ts:180-188).
        let mut tabs = TabsList::new();
        let key = TabKind::AgentSession { task: "t1".into() }.to_path().unwrap();
        assert!(tabs.open(key.clone()));
        assert!(!tabs.open(key));
        assert_eq!(tabs.entries().len(), 1);
    }

    // --- close others / close all / reopen ----------------------------------

    #[test]
    fn close_others_keeps_the_survivor_and_the_pinned() {
        // closeOthers (tabs.ts:289-293): everything unpinned except `keep`.
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        tabs.toggle_pin(&p("a.rs"));
        tabs.toggle_pin(&p("c.rs"));
        tabs.open(p("b.rs"));
        let (closed, active) = tabs.close_others(&p("b.rs"));
        assert_eq!(closed, Vec::<PathBuf>::new(), "b is the only unpinned tab");
        assert_eq!(active, Some(p("b.rs")));
        // Unpin one so closeOthers has work: a and c pinned, b kept, d goes.
        tabs.open(p("d.rs"));
        let (closed, active) = tabs.close_others(&p("b.rs"));
        assert_eq!(closed, vec![p("d.rs")]);
        assert_eq!(active, Some(p("b.rs")));
        let paths: Vec<_> = tabs.entries().iter().map(|e| e.path.clone()).collect();
        assert!(paths.contains(&p("a.rs")) && paths.contains(&p("c.rs")), "pinned survive");
    }

    #[test]
    fn close_others_activates_the_survivor() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.open(p("c.rs"));
        // c active; close others keeping a (an inactive tab).
        let (closed, active) = tabs.close_others(&p("a.rs"));
        assert_eq!(closed, vec![p("b.rs"), p("c.rs")]);
        assert_eq!(active, Some(p("a.rs")), "the survivor activates");
        assert!(tabs.entries()[0].active);
    }

    #[test]
    fn close_all_empties_the_strip_pinned_included() {
        let mut tabs = TabsList::new();
        tabs.open(p("a.rs"));
        tabs.open(p("b.rs"));
        tabs.toggle_pin(&p("a.rs"));
        let closed = tabs.close_all();
        assert_eq!(closed, vec![p("a.rs"), p("b.rs")], "pinned included");
        assert!(tabs.is_empty());
    }

    #[test]
    fn the_closed_ring_pops_most_recent_first_and_skips_open_ones() {
        let mut closed = ClosedTabs::default();
        closed.record([p("a.rs"), p("b.rs"), p("c.rs")]);
        assert_eq!(closed.pop_closed_not_open(&[]), Some(p("c.rs")));
        assert_eq!(closed.pop_closed_not_open(&[]), Some(p("b.rs")));
        assert_eq!(closed.pop_closed_not_open(&[]), Some(p("a.rs")));
        assert_eq!(closed.pop_closed_not_open(&[]), None);
        // Already-open entries are skipped (and dropped) like reopenClosed's
        // while-loop.
        closed.record([p("a.rs"), p("b.rs")]);
        assert_eq!(closed.pop_closed_not_open(&[p("b.rs")]), Some(p("a.rs")));
        assert_eq!(closed.pop_closed_not_open(&[p("b.rs")]), None);
    }

    #[test]
    fn the_closed_ring_caps_at_max_and_dedupe_re_closes() {
        let mut closed = ClosedTabs::default();
        for i in 0..(ClosedTabs::MAX + 5) {
            closed.record([p(&format!("f{i}.rs"))]);
        }
        assert_eq!(closed.len(), ClosedTabs::MAX);
        assert_eq!(closed.pop_closed_not_open(&[]), Some(p(&format!("f{}.rs", ClosedTabs::MAX + 4))));
        // Re-closing a file moves it to the end (no duplicate entry).
        closed.record([p("f0.rs"), p("f1.rs")]);
        closed.record([p("f0.rs")]);
        let top = closed.pop_closed_not_open(&[]).unwrap();
        assert_eq!(top, p("f0.rs"));
    }

    #[test]
    fn tab_label_matches_the_reference_titles() {
        // File: the file name (EditorArea's tab label).
        let file = TabEntry { path: p("src/main.rs"), active: true, preview: false, pinned: false, group: 0 };
        assert_eq!(tab_label(&file), "main.rs");
        // Session: the live task title via the shell's input resolution —
        // here the synthetic path carries the task id; the store-backed
        // title chain (index.ts:195-196) resolves at the strip, plain data
        // here shows the fallbacks.
        let session =
            TabEntry { path: p("agents://session/task-7"), active: true, preview: false, pinned: false, group: 0 };
        assert_eq!(tab_label(&session), "task-7");
        let unnamed = TabEntry { path: p("agents://session/"), active: true, preview: false, pinned: false, group: 0 };
        assert_eq!(tab_label(&unnamed), "Agent Task");
        // Timeline: `#N` (github/index.ts:351).
        let timeline =
            TabEntry { path: p("github://timeline/42"), active: true, preview: false, pinned: false, group: 0 };
        assert_eq!(tab_label(&timeline), "#42");
    }
}
