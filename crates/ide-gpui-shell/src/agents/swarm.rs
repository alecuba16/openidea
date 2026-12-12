//! Swarm pure helpers (BL64): the board filters, work-item folds and
//! mention helpers of the TS swarm feature, GPUI-free. React reference:
//! swarmBoard.ts (`departures` :6-17, `recipient` :19-28, `filterPosts`
//! :30-44, `mentionGraph` :46-73), swarmWork.ts (`workLabels` :4-9,
//! `workAt` :11-20, `workThreads` :24-35), swarmMentions.ts's "Every
//! member" label (`swarmMentions.ts` :26), swarm.ts's `swarmNames`
//! (:86-92), `memberState` (:33-50) and `swarmNotice`/`stripSwarmCommand`
//! (:231-240). The Graph/Hive SVG renderers (SwarmGraph.tsx:1-310,
//! SwarmHive.tsx:1-189) are not ported: curved mention arrows and
//! hex-packed avatars are renderer-heavy in GPUI; `mention_graph` below
//! carries the same edge counts a Graph tab would draw.

use ide_agent::AgentStatus;
use ide_agent::swarm::{AgentSwarm, SwarmMember, SwarmPost, SwarmWorkItem, SwarmWorkState};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;

/// `MemberState`, swarm.ts:20: what the Members list says a member is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemberState {
    NeedsInput,
    Failed,
    Limited,
    Working,
    Starting,
    Queued,
    Waiting,
    Removed,
}

/// `MEMBER_GROUPS`, swarm.ts:38-47: the order the Members list groups them in.
pub const MEMBER_GROUPS: [MemberState; 8] = [
    MemberState::NeedsInput,
    MemberState::Failed,
    MemberState::Limited,
    MemberState::Working,
    MemberState::Starting,
    MemberState::Queued,
    MemberState::Waiting,
    MemberState::Removed,
];

/// `GROUP_LABELS`, SwarmPanel.tsx:431-440: raw strings, the render tx()'s them.
pub fn group_label(state: MemberState) -> &'static str {
    match state {
        MemberState::NeedsInput => "Needs Input",
        MemberState::Failed => "Failed",
        MemberState::Limited => "Usage Limit Reached",
        MemberState::Working => "Working",
        MemberState::Starting => "Starting",
        MemberState::Queued => "Waiting for a Place",
        MemberState::Waiting => "Waiting",
        MemberState::Removed => "Removed",
    }
}

/// `memberState`, swarm.ts:31-50.
pub fn member_state(task: Option<&ide_agent::AgentTask>, removed: bool, queued: bool) -> MemberState {
    if removed {
        return MemberState::Removed;
    }
    if queued && task.is_none() {
        return MemberState::Queued;
    }
    let Some(task) = task else { return MemberState::Starting };
    match task.status {
        AgentStatus::Starting | AgentStatus::Running => MemberState::Working,
        AgentStatus::NeedsInput => MemberState::NeedsInput,
        AgentStatus::Ready => MemberState::Waiting,
        AgentStatus::Failed => MemberState::Failed,
        AgentStatus::Limited => MemberState::Limited,
        AgentStatus::Archived => MemberState::Removed,
    }
}

/// `stateOfMember`, swarm.ts:183: a member's state as the views group it.
pub fn state_of_member(member: &SwarmMember, tasks: &BTreeMap<String, ide_agent::AgentTask>) -> MemberState {
    member_state(member.task.as_deref().and_then(|id| tasks.get(id)), member.removed, member.queued)
}

/// `swarmNames`, swarm.ts:86-92: who `@` can call on: members, their
/// groups (`tester` for `tester-2`) and `all`.
pub fn swarm_names(swarm: &AgentSwarm) -> BTreeSet<String> {
    let mut names = BTreeSet::from(["all".to_owned()]);
    for member in &swarm.members {
        names.insert(member.name.clone());
        names.insert(strip_member_suffix(&member.name));
    }
    names
}

/// The `name.replace(/-\d+$/, "")` fold of swarmNames (swarm.ts:91).
fn strip_member_suffix(name: &str) -> String {
    if let Some(pos) = name.rfind('-') {
        let (head, tail) = name.split_at(pos);
        if !tail[1..].is_empty() && tail[1..].chars().all(|c| c.is_ascii_digit()) {
            return head.to_owned();
        }
    }
    name.to_owned()
}

/// `swarmProgress`, swarm.ts:199-210: done members over the workers; a
/// member waiting with no failure counts as done (the header).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwarmProgress {
    pub total: usize,
    pub working: usize,
    pub queued: usize,
    pub needs_input: usize,
    pub failed: usize,
}

pub fn swarm_progress(swarm: &AgentSwarm, tasks: &BTreeMap<String, ide_agent::AgentTask>) -> SwarmProgress {
    let workers = swarm.members.iter().filter(|m| m.name != "coordinator" && !m.removed);
    let mut progress = SwarmProgress::default();
    for member in workers {
        progress.total += 1;
        match state_of_member(member, tasks) {
            MemberState::Working | MemberState::Starting => progress.working += 1,
            MemberState::Queued => progress.queued += 1,
            MemberState::NeedsInput => progress.needs_input += 1,
            MemberState::Failed | MemberState::Limited => progress.failed += 1,
            _ => {}
        }
    }
    progress
}

/// `swarmListTasks`, swarm.ts:214-238: coordinators regrouped by the live
/// team; each task keeps its own status for actions. Returns the
/// coordinator task id and the status a swarm row shows, or `None` to
/// keep the task's own row (TS leaves the map unchanged for those).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwarmListStatus {
    Stopped,
    NeedsInput,
    Running,
    Failed,
    Limited,
}

pub fn swarm_list_status(
    swarm: &AgentSwarm,
    coordinator: &ide_agent::AgentTask,
    tasks: &BTreeMap<String, ide_agent::AgentTask>,
) -> Option<SwarmListStatus> {
    use super::model::is_interrupted;
    let urgent = matches!(coordinator.status, AgentStatus::NeedsInput | AgentStatus::Failed | AgentStatus::Limited);
    if coordinator.status == AgentStatus::Archived || is_interrupted(coordinator) || urgent {
        return None;
    }
    let workers = swarm.members.iter().filter(|m| m.name != "coordinator" && !m.removed);
    let states: Vec<MemberState> = workers.map(|m| state_of_member(m, tasks)).collect();
    if swarm.state == ide_agent::swarm::SwarmState::Stopped {
        Some(SwarmListStatus::Stopped)
    } else if states.contains(&MemberState::NeedsInput) {
        Some(SwarmListStatus::NeedsInput)
    } else if swarm.state == ide_agent::swarm::SwarmState::Done {
        // A worker can still be finishing its turn after the coordinator
        // posts the result (swarm.ts:228).
        states.contains(&MemberState::Working).then_some(SwarmListStatus::Running)
    } else if states.contains(&MemberState::Failed) {
        Some(SwarmListStatus::Failed)
    } else if states.contains(&MemberState::Limited) {
        Some(SwarmListStatus::Limited)
    } else if swarm.members.len() > 1 {
        Some(SwarmListStatus::Running)
    } else {
        None
    }
}

/// `NOTICE_PREFIX`, swarm.ts:242.
const NOTICE_PREFIX: &str = "[Swarm] ";

/// `swarmNotice`, swarm.ts:231-234: the text of a swarm notice the agent
/// was sent, or `None` for an ordinary message.
pub fn swarm_notice(text: &str) -> Option<&str> {
    text.strip_prefix(NOTICE_PREFIX)
}

/// `stripSwarmCommand`, swarm.ts:236-240: the message without a leading
/// `/swarm` (space or end after it), or `None` when it does not start with one.
pub fn strip_swarm_command(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("/swarm")?;
    if rest.is_empty() {
        return Some("");
    }
    // The TS regex `^\/swarm(?:\s+|$)` (swarm.ts:254) slices past the
    // whitespace run too.
    let trimmed = rest.trim_start();
    (trimmed.len() < rest.len()).then_some(trimmed)
}

// ---------------------------
// SwarmAvatar.tsx

/// `colors`, SwarmAvatar.tsx:5: the palette a member's hash picks from.
const AVATAR_COLORS: [&str; 6] = ["blue", "green", "orange", "rose", "violet", "yellow"];

/// `SwarmAvatar`'s hash (:7): `name` folded into a palette slot; the
/// coordinator pins to orange (:8).
pub fn avatar_color(name: &str) -> &'static str {
    if name == "coordinator" {
        "orange"
    } else {
        let hash = name.chars().fold(0u32, |n, c| n.wrapping_mul(31).wrapping_add(c as u32));
        AVATAR_COLORS[(hash as usize) % AVATAR_COLORS.len()]
    }
}

/// `SwarmAvatar`'s initials (:9-10): first letters of the first and last
/// dash part, else the name's first two characters.
pub fn avatar_initials(name: &str) -> String {
    let parts: Vec<&str> = name.split('-').filter(|p| !p.is_empty()).collect();
    let chars: String = if parts.len() > 1 {
        [parts[0].chars().next(), parts[parts.len() - 1].chars().next()].into_iter().flatten().collect()
    } else {
        name.chars().take(2).collect()
    };
    chars.to_uppercase()
}

// ---------------------------------------------------------------------------------------------
// swarmBoard.ts

/// `departures`, swarmBoard.ts:6-17: the roster keeps departures as system
/// posts; helpers named in the notice leave with their member.
fn departures(posts: &[SwarmPost]) -> HashMap<String, u32> {
    let mut removed = HashMap::new();
    for post in posts {
        if post.author != "openidea" {
            continue;
        }
        let Some(rest) = post.text.strip_suffix('.') else { continue };
        // "<name> was removed from the swarm" + optional " with its helpers <a, b>"
        let Some(body) = rest.strip_suffix(" was removed from the swarm") else { continue };
        let (name, helpers) = match body.rsplit_once(" with its helpers ") {
            Some((name, helpers)) => (name, Some(helpers)),
            None => (body, None),
        };
        if name.is_empty() || !valid_board_name(name) {
            continue;
        }
        removed.insert(name.to_owned(), post.seq);
        if let Some(helpers) = helpers {
            for helper in helpers.split(", ") {
                removed.insert(helper.to_owned(), post.seq);
            }
        }
    }
    removed
}

/// The `[\w.-]+` name grammar of the departure regex (swarmBoard.ts:8).
fn valid_board_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// `recipient`, swarmBoard.ts:19-28: whether a post's mention addresses
/// `member` at that point of the board (joined, not yet removed, group or
/// broadcast).
fn recipient(mention: &str, member: &SwarmMember, seq: u32, removed: &HashMap<String, u32>) -> bool {
    if mention == member.name {
        return true;
    }
    let joined = member.brief_seq.unwrap_or(0);
    let left = removed.get(&member.name).copied();
    if seq < joined || left.is_some_and(|left| left >= joined && seq > left) {
        return false;
    }
    if member.removed && left.is_none() {
        return false;
    }
    mention == "all" || strip_member_suffix(&member.name) == mention
}

/// `filterPosts`, swarmBoard.ts:30-44: search text, sender and recipient
/// filters combined; group and broadcast mentions resolve at the post.
pub fn filter_posts(posts: &[SwarmPost], query: &str, from: &str, to: Option<&SwarmMember>) -> Vec<SwarmPost> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() && from.is_empty() && to.is_none() {
        return posts.to_vec();
    }
    let removed = to.map(|_| departures(posts)).unwrap_or_default();
    posts
        .iter()
        .filter(|p| {
            (from.is_empty() || p.author == from)
                && to.is_none_or(|to| p.mentions.iter().any(|m| recipient(m, to, p.seq, &removed)))
                && (needle.is_empty() || needle_reaches(&needle, p))
        })
        .cloned()
        .collect()
}

/// The `[text, author, ...mentions, "#seq"]` needle sweep (swarmBoard.ts:41).
fn needle_reaches(needle: &str, post: &SwarmPost) -> bool {
    if post.text.to_lowercase().contains(needle) || post.author.to_lowercase().contains(needle) {
        return true;
    }
    if post.mentions.iter().any(|m| m.to_lowercase().contains(needle)) {
        return true;
    }
    format!("#{}", post.seq).contains(needle)
}

/// One directed mention edge of `mentionGraph` (swarmBoard.ts:49).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionEdge {
    pub from: String,
    pub to: String,
    pub count: u32,
}

/// `mentionGraph`'s result (swarmBoard.ts:46-73): the edges over the
/// first `count` posts, the members active in that window, and the last
/// post's recipients (its "new" highlight).
#[derive(Clone, Debug, Default)]
pub struct MentionGraph {
    pub edges: Vec<MentionEdge>,
    pub active: BTreeSet<String>,
    pub last_recipients: Vec<String>,
}

/// `mentionGraph`, swarmBoard.ts:46-73: count each post once per directed
/// pair, even when it names someone both directly and through a group.
pub fn mention_graph(members: &[SwarmMember], posts: &[SwarmPost], count: usize, expand_all: bool) -> MentionGraph {
    let mut edges: BTreeMap<(String, String), u32> = BTreeMap::new();
    let mut active: BTreeSet<String> = BTreeSet::new();
    let history = &posts[..count.min(posts.len())];
    let removed = departures(posts);
    let mut last_recipients: Vec<String> = Vec::new();
    for (i, post) in history.iter().enumerate() {
        if post.author == "openidea" {
            continue;
        }
        active.insert(post.author.clone());
        let mut recipients: BTreeSet<String> = BTreeSet::new();
        for mention in &post.mentions {
            if mention == "all" && !expand_all {
                recipients.insert("@all".to_owned());
                continue;
            }
            for member in members {
                if recipient(mention, member, post.seq, &removed) {
                    recipients.insert(member.name.clone());
                }
            }
        }
        recipients.remove(&post.author);
        if i + 1 == history.len() {
            last_recipients = recipients.iter().cloned().collect();
        }
        for to in &recipients {
            active.insert(to.clone());
            *edges.entry((post.author.clone(), to.clone())).or_insert(0) += 1;
        }
    }
    MentionGraph {
        edges: edges.into_iter().map(|((from, to), count)| MentionEdge { from, to, count }).collect(),
        active,
        last_recipients,
    }
}

/// A member's mention counts over the whole board: sent and received
/// posts (the Members list's mention columns; the Graph tab's arrow
/// weights, SwarmGraph.tsx:1-310, carry the same numbers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MentionCounts {
    pub sent: u32,
    pub received: u32,
}

pub fn mention_counts(members: &[SwarmMember], posts: &[SwarmPost]) -> BTreeMap<String, MentionCounts> {
    let graph = mention_graph(members, posts, posts.len(), true);
    let mut counts: BTreeMap<String, MentionCounts> =
        members.iter().map(|m| (m.name.clone(), MentionCounts::default())).collect();
    for edge in &graph.edges {
        if let Some(sent) = counts.get_mut(&edge.from) {
            sent.sent += edge.count;
        }
        if let Some(received) = counts.get_mut(&edge.to) {
            received.received += edge.count;
        }
    }
    counts
}

// ---------------------------------------------------------------------------------------------
// swarmWork.ts

/// `workLabels`, swarmWork.ts:4-9: raw strings, the render tx()'s them.
pub fn work_label(state: SwarmWorkState) -> &'static str {
    match state {
        SwarmWorkState::Planned => "Planned",
        SwarmWorkState::Running => "Running",
        SwarmWorkState::InReview => "In review",
        SwarmWorkState::Blocked => "Blocked",
        SwarmWorkState::Done => "Done",
    }
}

/// `workAt`, swarmWork.ts:11-20: the latest work item per id over the
/// first `count` posts, each carrying the seq it arrived on.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackedItem {
    pub item: SwarmWorkItem,
    pub seq: u32,
}

pub fn work_at(posts: &[SwarmPost], count: usize) -> Vec<TrackedItem> {
    let mut items: BTreeMap<String, TrackedItem> = BTreeMap::new();
    for post in posts.iter().take(count) {
        for item in &post.work_items {
            items.insert(item.id.clone(), TrackedItem { item: item.clone(), seq: post.seq });
        }
    }
    items.into_values().collect()
}

/// `workThreads`, swarmWork.ts:24-35: the work items folded per thread,
/// with the done count, the owners and the latest item.
#[derive(Clone, Debug)]
pub struct WorkThread {
    pub name: String,
    pub work: Vec<TrackedItem>,
    pub done: usize,
    pub owners: Vec<String>,
    pub latest: TrackedItem,
}

pub fn work_threads(items: Vec<TrackedItem>) -> Vec<WorkThread> {
    let mut groups: BTreeMap<String, Vec<TrackedItem>> = BTreeMap::new();
    for item in items {
        groups.entry(item.item.thread.clone()).or_default().push(item);
    }
    groups
        .into_iter()
        .map(|(name, mut work)| {
            let done = work.iter().filter(|i| i.item.state == SwarmWorkState::Done).count();
            let owners: Vec<String> = {
                let mut seen = BTreeSet::new();
                work.iter().filter(|i| seen.insert(i.item.owner.clone())).map(|i| i.item.owner.clone()).collect()
            };
            let latest =
                work.iter().max_by(|a, b| a.seq.cmp(&b.seq)).cloned().expect("workThreads groups are never empty");
            work.sort_by_key(|i| i.seq);
            WorkThread { name, work, done, owners, latest }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// swarm store (swarm.ts's zustand state, as a plain shared model)

/// `SwarmsState`, swarm.ts:9-15: rosters, the boards someone opened, and
/// the machines members may run on.
#[derive(Default)]
pub struct SwarmStore {
    pub swarms: BTreeMap<String, AgentSwarm>,
    pub posts: BTreeMap<String, Vec<SwarmPost>>,
    /// `boardLoads`' pending marker (swarm.ts:56): swarm ids whose board
    /// fetch is in flight, so a second opener waits instead of refetching
    /// (`loadBoard`'s `pending.promise` share, swarm.ts:70-71). Entries
    /// hold the posts that arrived while the fetch was out.
    pub loading: BTreeMap<String, Vec<SwarmPost>>,
}

impl SwarmStore {
    /// `mergePosts`, swarm.ts:84-89: once per seq, in seq order.
    pub fn merge_posts(current: &[SwarmPost], incoming: &[SwarmPost]) -> Vec<SwarmPost> {
        let mut by_seq: BTreeMap<u32, SwarmPost> = current.iter().map(|p| (p.seq, p.clone())).collect();
        for post in incoming {
            by_seq.insert(post.seq, post.clone());
        }
        by_seq.into_values().collect()
    }

    /// `onSwarmEvent`'s `swarm` arm (swarm.ts:97-101): upsert the roster.
    pub fn apply_swarm(&mut self, swarm: AgentSwarm) {
        self.swarms.insert(swarm.id.clone(), swarm);
    }

    /// `onSwarmEvent`'s `swarmPost` arm (swarm.ts:102-108): only boards
    /// someone opened are kept; the rest load when shown (in-flight loads
    /// hold the post for the fetch's merge).
    pub fn apply_post(&mut self, swarm: &str, post: SwarmPost) {
        if let Some(arrivals) = self.loading.get_mut(swarm) {
            arrivals.push(post.clone());
        }
        if let Some(current) = self.posts.get(swarm) {
            let merged = Self::merge_posts(current, std::slice::from_ref(&post));
            self.posts.insert(swarm.to_owned(), merged);
        }
    }

    /// `onSwarmEvent`'s `swarmRemoved` arm (swarm.ts:109-117).
    pub fn apply_removed(&mut self, swarm: &str) {
        self.swarms.remove(swarm);
        self.posts.remove(swarm);
        self.loading.remove(swarm);
    }

    /// `loadBoard`'s resolve (swarm.ts:72-80): the fetched board's roster
    /// replaces the swarm only when nobody else updated it meanwhile;
    /// posts merge with what arrived during the fetch.
    pub fn seed_board(&mut self, id: &str, board: ide_agent::swarm::AgentSwarmBoard) {
        let arrivals = self.loading.remove(id).unwrap_or_default();
        self.swarms.insert(id.to_owned(), board.swarm);
        let merged = Self::merge_posts(&board.posts, &arrivals);
        self.posts.insert(id.to_owned(), merged);
    }

    /// A failed `loadBoard` clears its pending marker so a retry can run.
    pub fn board_load_failed(&mut self, id: &str) {
        self.loading.remove(id);
    }
}

/// The shared store the pane and the event drain fold into
/// (`useSwarms`, swarm.ts:17). The Mutex is the TS store's atomic
/// `setState`; the Agents pane's EventQueue drain owns the folds.
pub fn shared_store() -> &'static Mutex<SwarmStore> {
    static STORE: std::sync::OnceLock<Mutex<SwarmStore>> = std::sync::OnceLock::new();
    STORE.get_or_init(|| Mutex::new(SwarmStore::default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_agent::swarm::{SwarmMember, SwarmWorkspace};

    /// SwarmAvatar.tsx:7-10's pins: the JS hash and initials on the TS
    /// names (its `charCodeAt` is the UTF-16 unit; these names are ASCII).
    #[test]
    fn avatar_color_and_initials_match_ts() {
        assert_eq!(avatar_color("coordinator"), "orange");
        assert_eq!(avatar_initials("coordinator"), "CO");
        // red-team = r + t
        assert_eq!(avatar_initials("red-team"), "RT");
        // One word: the name's first two characters.
        assert_eq!(avatar_initials("writer"), "WR");
        // Same name keeps its color; every color is from the palette.
        assert_eq!(avatar_color("red-team"), avatar_color("red-team"));
        assert!(AVATAR_COLORS.contains(&avatar_color("red-team")));
        assert!(AVATAR_COLORS.contains(&avatar_color("reviewer")));
    }

    fn member(name: &str, brief_seq: u32) -> SwarmMember {
        SwarmMember {
            name: name.to_owned(),
            task: Some(name.to_owned()),
            provider: "codex".to_owned(),
            model: None,
            effort: None,
            workspace: SwarmWorkspace::Own,
            owns: String::new(),
            brief_seq: Some(brief_seq),
            read_seq: 0,
            woken_seq: 0,
            post_seq: 0,
            removed: false,
            parent: None,
            want: None,
            machine: None,
            machine_label: None,
            queued: false,
        }
    }

    fn roster() -> Vec<SwarmMember> {
        vec![member("coordinator", 0), SwarmMember { removed: true, ..member("review-2", 2) }, member("review-3", 3)]
    }

    fn post(seq: u32, author: &str, mentions: &[&str], text: &str) -> SwarmPost {
        SwarmPost {
            seq,
            author: author.to_owned(),
            text: text.to_owned(),
            time_ms: seq as f64,
            mentions: mentions.iter().map(|m| m.to_string()).collect(),
            work_items: Vec::new(),
        }
    }

    fn posts() -> Vec<SwarmPost> {
        vec![
            post(1, "coordinator", &["all"], "Starting"),
            post(2, "coordinator", &["review-2", "review"], "Check the parser"),
            post(3, "coordinator", &["review-3"], "Check the lexer"),
            post(4, "review-2", &["coordinator"], "Parser verified"),
            post(5, "openidea", &[], "review-2 was removed from the swarm."),
            post(6, "coordinator", &["all"], "Final review"),
        ]
    }

    fn task(id: &str, status: AgentStatus) -> ide_agent::AgentTask {
        let mut task = super::super::model::test_task(id, status);
        task.id = id.to_owned();
        task
    }

    // stripSwarmCommand reads /swarm only at the start (swarm.test.ts:38-44).
    #[test]
    fn strip_swarm_command_matches_ts() {
        assert_eq!(strip_swarm_command("/swarm build the lexer"), Some("build the lexer"));
        assert_eq!(strip_swarm_command("/swarm\nbuild it"), Some("build it"));
        assert_eq!(strip_swarm_command("/swarm"), Some(""));
        assert_eq!(strip_swarm_command("/swarmy build"), None);
        assert_eq!(strip_swarm_command("please /swarm"), None);
    }

    // swarmNames knows who a mention can call on (swarm.test.ts:46-57).
    #[test]
    fn swarm_names_match_ts() {
        let swarm = AgentSwarm {
            id: "s1".to_owned(),
            title: "Lexer".to_owned(),
            coordinator: "c".to_owned(),
            project_root: None,
            state: ide_agent::swarm::SwarmState::Running,
            created_ms: 0.0,
            head: 0,
            members: vec![member("coordinator", 0), member("tester-2", 1)],
        };
        let names: Vec<String> = swarm_names(&swarm).into_iter().collect();
        assert_eq!(names, vec!["all".to_owned(), "coordinator".to_owned(), "tester".to_owned(), "tester-2".to_owned()]);
    }

    // swarmNotice tells a swarm notice from the user's own words (swarm.test.ts:59-62).
    #[test]
    fn swarm_notice_matches_ts() {
        assert_eq!(swarm_notice("[Swarm] New posts for you"), Some("New posts for you"));
        assert_eq!(swarm_notice("Swarm the bugs"), None);
    }

    // memberState derives what a member is doing from its task (swarm.test.ts:64-71).
    #[test]
    fn member_state_matches_ts() {
        assert_eq!(member_state(None, false, false), MemberState::Starting);
        assert_eq!(member_state(Some(&task("a", AgentStatus::Running)), false, false), MemberState::Working);
        assert_eq!(member_state(Some(&task("a", AgentStatus::NeedsInput)), false, false), MemberState::NeedsInput);
        assert_eq!(member_state(Some(&task("a", AgentStatus::Ready)), false, false), MemberState::Waiting);
        assert_eq!(member_state(Some(&task("a", AgentStatus::Ready)), true, false), MemberState::Removed);
        assert_eq!(member_state(None, false, true), MemberState::Queued);
        assert_eq!(member_state(Some(&task("a", AgentStatus::Running)), false, true), MemberState::Working);
    }

    // swarmProgress counts the workers, not the coordinator or removed members (swarm.test.ts:73-83).
    #[test]
    fn swarm_progress_counts_workers() {
        let swarm = AgentSwarm {
            id: "s1".to_owned(),
            title: "Lexer".to_owned(),
            coordinator: "c".to_owned(),
            project_root: None,
            state: ide_agent::swarm::SwarmState::Running,
            created_ms: 0.0,
            head: 0,
            members: vec![
                member("coordinator", 0),
                member("api", 1),
                member("web", 1),
                SwarmMember { removed: true, ..member("old", 1) },
            ],
        };
        let tasks: BTreeMap<String, ide_agent::AgentTask> =
            [("c", AgentStatus::Running), ("api", AgentStatus::NeedsInput), ("web", AgentStatus::Failed)]
                .into_iter()
                .map(|(id, status)| (id.to_owned(), task(id, status)))
                .collect();
        assert_eq!(
            swarm_progress(&swarm, &tasks),
            SwarmProgress { total: 2, working: 0, queued: 0, needs_input: 1, failed: 1 }
        );
    }

    // swarmListTasks groups a ready coordinator by the team until the swarm finishes (swarm.test.ts:85-101).
    #[test]
    fn swarm_list_status_matches_ts() {
        let swarm = AgentSwarm {
            id: "s1".to_owned(),
            title: "Lexer".to_owned(),
            coordinator: "c".to_owned(),
            project_root: None,
            state: ide_agent::swarm::SwarmState::Running,
            created_ms: 0.0,
            head: 0,
            members: vec![member("coordinator", 0), member("api", 1)],
        };
        let mut tasks: BTreeMap<String, ide_agent::AgentTask> =
            [("c", AgentStatus::Ready), ("api", AgentStatus::Running)]
                .into_iter()
                .map(|(id, status)| (id.to_owned(), task(id, status)))
                .collect();
        let coordinator = tasks.get("c").cloned().unwrap();
        let group = |state: ide_agent::swarm::SwarmState, tasks: &BTreeMap<String, ide_agent::AgentTask>| {
            swarm_list_status(&AgentSwarm { state, ..swarm.clone() }, &coordinator, tasks)
        };
        assert_eq!(group(ide_agent::swarm::SwarmState::Running, &tasks), Some(SwarmListStatus::Running));
        tasks.insert("api".to_owned(), task("api", AgentStatus::NeedsInput));
        assert_eq!(group(ide_agent::swarm::SwarmState::Running, &tasks), Some(SwarmListStatus::NeedsInput));
        assert_eq!(group(ide_agent::swarm::SwarmState::Done, &tasks), Some(SwarmListStatus::NeedsInput));
        tasks.insert("api".to_owned(), task("api", AgentStatus::Ready));
        assert_eq!(group(ide_agent::swarm::SwarmState::Running, &tasks), Some(SwarmListStatus::Running));
        assert_eq!(group(ide_agent::swarm::SwarmState::Stopped, &tasks), Some(SwarmListStatus::Stopped));
        assert_eq!(group(ide_agent::swarm::SwarmState::Done, &tasks), None);
        let archived = task("c", AgentStatus::Archived);
        assert_eq!(swarm_list_status(&swarm, &archived, &tasks), None);
    }

    // filterPosts combines search, sender and recipient and resolves group and broadcast membership (swarmBoard.test.ts:9-15).
    #[test]
    fn filter_posts_matches_ts() {
        let roster = roster();
        let shown = filter_posts(&posts(), "", "coordinator", Some(&roster[1]));
        assert_eq!(shown.iter().map(|p| p.seq).collect::<Vec<_>>(), vec![2]);
        let shown = filter_posts(&posts(), "LEXER", "coordinator", Some(&roster[2]));
        assert_eq!(shown.iter().map(|p| p.seq).collect::<Vec<_>>(), vec![3]);
        let shown = filter_posts(&posts(), "#6", "", Some(&roster[2]));
        assert_eq!(shown.iter().map(|p| p.seq).collect::<Vec<_>>(), vec![6]);
    }

    // mentionGraph replays only the selected history and counts one edge per post (swarmBoard.test.ts:17-28).
    #[test]
    fn mention_graph_matches_ts() {
        let roster = roster();
        let posts = posts();
        let graph = mention_graph(&roster, &posts, 2, true);
        assert_eq!(
            graph.edges,
            vec![MentionEdge { from: "coordinator".to_owned(), to: "review-2".to_owned(), count: 1 }]
        );
        let graph = mention_graph(&roster, &posts, posts.len(), true);
        assert!(graph.edges.contains(&MentionEdge {
            from: "coordinator".to_owned(),
            to: "review-3".to_owned(),
            count: 2
        }));
        assert!(graph.edges.contains(&MentionEdge {
            from: "coordinator".to_owned(),
            to: "review-2".to_owned(),
            count: 1
        }));
        let collapsed = mention_graph(&roster, &posts, posts.len(), false);
        assert!(collapsed.edges.contains(&MentionEdge {
            from: "coordinator".to_owned(),
            to: "@all".to_owned(),
            count: 2
        }));
    }

    // The store keeps posts of opened boards in order, once each (swarm.test.ts:130-149).
    #[test]
    fn store_keeps_posts_once_in_order() {
        let mut store = SwarmStore::default();
        store.apply_swarm(AgentSwarm {
            id: "s1".to_owned(),
            title: "Lexer".to_owned(),
            coordinator: "c".to_owned(),
            project_root: None,
            state: ide_agent::swarm::SwarmState::Running,
            created_ms: 0.0,
            head: 0,
            members: vec![],
        });
        store.apply_post("s1", post(1, "api", &[], "hi"));
        assert!(!store.posts.contains_key("s1"));
        store.posts.insert("s1".to_owned(), vec![post(1, "api", &[], "hi")]);
        store.apply_post("s1", post(3, "api", &[], "hi"));
        store.apply_post("s1", post(2, "api", &[], "hi"));
        store.apply_post("s1", post(2, "api", &[], "again"));
        let texts: Vec<(u32, &str)> = store.posts.get("s1").unwrap().iter().map(|p| (p.seq, p.text.as_str())).collect();
        assert_eq!(texts, vec![(1, "hi"), (2, "again"), (3, "hi")]);
        store.apply_removed("s1");
        assert!(store.swarms.is_empty());
        assert!(store.posts.is_empty());
    }

    // loadBoard shares the fetch between openers and preserves live updates (swarm.test.ts:121-128).
    #[test]
    fn seed_board_merges_arrivals() {
        let mut store = SwarmStore::default();
        store.loading.insert("s1".to_owned(), vec![post(2, "api", &[], "late")]);
        store.seed_board(
            "s1",
            ide_agent::swarm::AgentSwarmBoard {
                swarm: AgentSwarm {
                    id: "s1".to_owned(),
                    title: "Lexer".to_owned(),
                    coordinator: "c".to_owned(),
                    project_root: None,
                    state: ide_agent::swarm::SwarmState::Done,
                    created_ms: 0.0,
                    head: 0,
                    members: vec![],
                },
                posts: vec![post(1, "api", &[], "hi")],
            },
        );
        let texts: Vec<(u32, &str)> = store.posts.get("s1").unwrap().iter().map(|p| (p.seq, p.text.as_str())).collect();
        assert_eq!(texts, vec![(1, "hi"), (2, "late")]);
        assert_eq!(store.swarms.get("s1").unwrap().state, ide_agent::swarm::SwarmState::Done);
    }

    // workAt/workThreads fold the board's tracked items per thread (swarmWork.ts:11-35).
    #[test]
    fn work_threads_fold_matches_ts() {
        let item = |id: &str, thread: &str, owner: &str, state: SwarmWorkState| SwarmWorkItem {
            id: id.to_owned(),
            title: "T".to_owned(),
            thread: thread.to_owned(),
            owner: owner.to_owned(),
            state,
            summary: String::new(),
            waiting_on: None,
        };
        let posts = vec![
            SwarmPost {
                seq: 1,
                author: "coordinator".to_owned(),
                text: String::new(),
                time_ms: 0.0,
                mentions: Vec::new(),
                work_items: vec![item("a", "parser", "api", SwarmWorkState::Done)],
            },
            SwarmPost {
                seq: 2,
                author: "coordinator".to_owned(),
                text: String::new(),
                time_ms: 0.0,
                mentions: Vec::new(),
                work_items: vec![
                    item("b", "parser", "api", SwarmWorkState::Running),
                    item("a", "parser", "api", SwarmWorkState::Planned),
                ],
            },
        ];
        let items = work_at(&posts, posts.len());
        assert_eq!(items.len(), 2);
        // The latest per id wins: a came back planned at seq 2.
        assert!(items.iter().any(|i| i.item.id == "a" && i.item.state == SwarmWorkState::Planned));
        let threads = work_threads(items);
        assert_eq!(threads.len(), 1);
        assert_eq!(threads[0].done, 0);
        assert_eq!(threads[0].owners, vec!["api".to_owned()]);
        assert_eq!(threads[0].latest.item.id, "b");
    }
}
