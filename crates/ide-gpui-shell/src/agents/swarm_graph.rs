//! The Swarm Graph tab: SwarmGraph.tsx's port. Replay controls over
//! the board's posts (:51-148), the Hive / Mentions modes (:150-178,
//! SwarmHive.tsx:1-189) and the current post (:277-289). The TS's SVG
//! curves with arrowheads (:170-260) and the hex-packed hive cells
//! (SwarmHive.tsx:12-34) render as flat GPUI rows and grids; the
//! mention adjacency and the thread cells carry the same facts.

use super::swarm::{MentionEdge, work_at, work_threads};
use super::swarm_pane::SwarmPane;
use crate::theme::IslandsTheme;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::Sizable;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{AnyElement, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{ClickEvent, Context, Styled, div, px};
use ide_agent::swarm::{AgentSwarm, SwarmMember, SwarmPost};
use ide_gpui::platform::i18n;
use std::time::Duration;

/// The Graph tab's own state (SwarmGraph.tsx:43-53's `useState`s).
#[derive(Clone, Debug, Default)]
pub struct GraphState {
    /// `cursor`: how many posts show; `None` is live (the TS `null`).
    pub cursor: Option<usize>,
    /// `playUntil`: the index replay stops at; `None` when paused.
    pub play_until: Option<usize>,
    /// `mode`: the Hive view or the mention adjacency.
    pub hive: bool,
    /// `pacing`: "even" (1000ms) or "relative" (SwarmGraph.tsx:80).
    pub relative: bool,
    /// `speed`: the playback multiplier (SwarmGraph.tsx:49).
    pub speed: f64,
    pub hide_inactive: bool,
    pub expand_all: bool,
}

impl GraphState {
    pub fn new() -> Self {
        Self { speed: 1.0, ..Default::default() }
    }

    /// The index of the post replay sits on (SwarmGraph.tsx:63-64):
    /// live is the end, otherwise the cursor clamped to the board.
    pub fn index(&self, end: usize) -> usize {
        self.cursor.unwrap_or(end).min(end)
    }

    /// `interval`, SwarmGraph.tsx:80-81: even pacing is a flat second,
    /// relative pacing the gap between the two posts clamped to
    /// 200ms..10s, divided by the speed.
    pub fn interval_ms(&self, posts: &[SwarmPost]) -> u64 {
        let index = self.index(posts.len());
        if !self.relative {
            return (1000.0 / self.speed).max(1.0) as u64;
        }
        let current = posts[index.saturating_sub(1)].time_ms;
        let next = posts.get(index).map(|p| p.time_ms).unwrap_or(current);
        let gap = (next - current).clamp(200.0, 10_000.0);
        (gap / self.speed).max(1.0) as u64
    }

    /// The members the graph shows (SwarmGraph.tsx:84-93): those with a
    /// brief by the current post, the active set the mentions produced,
    /// minus the inactive when hidden.
    pub fn visible_members<'a>(
        &self,
        members: &[&'a SwarmMember],
        graph: &super::swarm::MentionGraph,
    ) -> Vec<&'a SwarmMember> {
        members
            .iter()
            .copied()
            .filter(|m| {
                if self.hide_inactive && !graph.active.contains(&m.name) {
                    return false;
                }
                true
            })
            .collect()
    }
}

/// One replay step (SwarmGraph.tsx:94-107's timer body): advance the
/// cursor, stop at `play_until`. Returns the next state.
pub fn replay_step(state: &GraphState, end: usize) -> GraphState {
    let index = state.index(end);
    let mut next = state.clone();
    if let Some(until) = state.play_until {
        if index + 1 >= until {
            next.cursor = Some(until);
            next.play_until = None;
        } else {
            next.cursor = Some(index + 1);
        }
    }
    next
}

/// The mention rows the Mentions mode shows (SwarmGraph.tsx:170-260's
/// edges as text; `Expand @all` resolves the group mentions the graph
/// already folded).
pub fn mention_rows(graph: &[MentionEdge], members: &[&SwarmMember]) -> Vec<String> {
    let known: std::collections::BTreeSet<&str> = members.iter().map(|m| m.name.as_str()).collect();
    graph
        .iter()
        .filter(|e| known.contains(e.from.as_str()) || known.contains(e.to.as_str()))
        .map(|e| format!("{} → {} ({})", e.from, e.to, e.count))
        .collect()
}

/// `formatDuration`, conversation.ts:173-180, the same shapes the
/// agents stream uses (not build_window's).
pub fn format_duration(ms: f64) -> String {
    let ms = ms.max(0.0);
    if ms < 1000.0 {
        return format!("{}ms", ms as u64);
    }
    if ms < 60_000.0 {
        return format!("{}s", (ms / 1000.0) as u64);
    }
    if ms < 3_600_000.0 {
        let total = (ms / 1000.0) as u64;
        return format!("{}m {:02}s", total / 60, total % 60);
    }
    let total_minutes = (ms / 60_000.0) as u64;
    format!("{}h {:02}m", total_minutes / 60, total_minutes % 60)
}

impl SwarmPane {
    /// The Graph tab body: the replay bar, the mode bar, the graph and
    /// the current post (SwarmGraph.tsx:51-289). Rendering lives on the
    /// pane; the pure helpers above carry the semantics.
    pub(crate) fn render_graph(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let Some(swarm) = self.model.swarm.clone() else { return div().into_any_element() };
        let posts = self.model.posts.clone();
        if posts.is_empty() {
            return div()
                .id("swarm-graph-empty")
                .p(px(spacing.two))
                .child(
                    Label::new(tx.tx("No posts yet.", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element();
        }
        let end = posts.len();
        let index = self.graph.index(end);
        let current = &posts[index.saturating_sub(1)];
        let members: Vec<&SwarmMember> = swarm.members.iter().filter(|m| m.name != "coordinator").collect();
        let graph = super::swarm::mention_graph(&swarm.members, &posts, index, self.graph.expand_all);
        let rows = mention_rows(&graph.edges, &members);

        let bar_button = |id: &'static str, label: String, disabled: bool, tip: Option<String>| {
            Button::new(id)
                .label(label)
                .small()
                .when(disabled, |b| b.disabled(true))
                .when_some(tip, |b, t| b.tooltip(t))
                .on_click(cx.listener(move |pane, _: &ClickEvent, _, cx| {
                    pane.graph_click(id, cx);
                }))
        };
        let replay_bar = div()
            .id("swarm-graph-bar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .child(bar_button("graph-first", "⏮".into(), index <= 1, Some(tx.tx("First post", &[]))))
            .child(bar_button("graph-prev", "◀".into(), index <= 1, Some(tx.tx("Previous post", &[]))))
            .child(bar_button(
                "graph-play",
                if self.graph.play_until.is_some() { "⏸" } else { "▶" }.into(),
                end <= 1,
                Some(if self.graph.play_until.is_some() {
                    tx.tx("Pause replay", &[])
                } else {
                    tx.tx("Play posts", &[])
                }),
            ))
            .child(bar_button("graph-next", "▶▶".into(), index >= end, Some(tx.tx("Next post", &[]))))
            .child(
                Button::new("graph-timeline")
                    .label(format!("{}: {}/{}", tx.tx("Post timeline", &[]), index, end))
                    .small()
                    .tooltip(tx.tx("Post timeline", &[]))
                    .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| pane.graph_click("graph-timeline", cx))),
            )
            .child(
                Button::new("graph-speed")
                    .label(format!("{}×", self.graph.speed))
                    .small()
                    .tooltip(tx.tx("Playback speed", &[]))
                    .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| pane.graph_click("graph-speed", cx))),
            )
            .child(
                Button::new("graph-live")
                    .label(tx.tx("Live", &[]))
                    .small()
                    .when(self.graph.cursor.is_none(), |b| b.primary())
                    .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| pane.graph_click("graph-live", cx))),
            );

        let mode_bar = div()
            .id("swarm-graph-options")
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .child(
                Label::new(tx.tx(
                    "{count} posts over {duration}",
                    &[
                        ("count", &end.to_string()),
                        ("duration", &format_duration(posts[end - 1].time_ms - posts[0].time_ms)),
                    ],
                ))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint()),
            )
            .child(
                Button::new("graph-hive")
                    .label(tx.tx("Hive", &[]))
                    .small()
                    .when(self.graph.hive, |b| b.primary())
                    .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| pane.graph_click("graph-hive", cx))),
            )
            .child(
                Button::new("graph-mentions")
                    .label(tx.tx("Mentions", &[]))
                    .small()
                    .when(!self.graph.hive, |b| b.primary())
                    .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| pane.graph_click("graph-mentions", cx))),
            )
            .child(
                Button::new("graph-pacing")
                    .label(if self.graph.relative { tx.tx("Relative timing", &[]) } else { tx.tx("Even pacing", &[]) })
                    .small()
                    .tooltip(tx.tx("Replay pacing", &[]))
                    .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| pane.graph_click("graph-pacing", cx))),
            )
            .when(!self.graph.hive, |el| {
                el.child(
                    Button::new("graph-hide-inactive")
                        .label(tx.tx("Hide inactive members", &[]))
                        .small()
                        .when(self.graph.hide_inactive, |b| b.primary())
                        .on_click(
                            cx.listener(|pane, _: &ClickEvent, _, cx| pane.graph_click("graph-hide-inactive", cx)),
                        ),
                )
                .child(
                    Button::new("graph-expand-all")
                        .label(tx.tx("Expand @all", &[]))
                        .small()
                        .when(self.graph.expand_all, |b| b.primary())
                        .on_click(cx.listener(|pane, _: &ClickEvent, _, cx| pane.graph_click("graph-expand-all", cx))),
                )
            });

        let canvas: AnyElement = if self.graph.hive {
            self.render_graph_hive(&swarm, index, &tx, cx)
        } else {
            div()
                .id("swarm-graph-mentions")
                .role(Role::Image)
                .p(px(spacing.two))
                .flex_col()
                .gap(px(spacing.one))
                .child(
                    Label::new(tx.tx("Member mentions", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .children(rows.iter().map(|r| {
                    Label::new(r.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted())
                        .into_any_element()
                }))
                .into_any_element()
        };

        let post = div()
            .id("swarm-graph-post")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.one))
            .border_t_1()
            .border_color(theme.hairline())
            .child(
                Label::new(format!("#{}", current.seq))
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
            .child(
                Label::new(if current.author == "openidea" { "OpenIDEA".to_owned() } else { current.author.clone() })
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink()),
            )
            .child(
                div().flex_1().child(
                    Label::new(current.text.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                ),
            );

        div()
            .id("swarm-graph")
            .flex_col()
            .child(replay_bar)
            .child(mode_bar)
            .child(div().id("swarm-graph-scroll").flex_1().min_h_0().overflow_y_scroll().child(canvas))
            .child(post)
            .into_any_element()
    }

    /// The Hive mode (SwarmHive.tsx:38-189): the coordinator's cell plus
    /// one cell per thread, the waiting-on edges as text, the legend.
    /// The TS's hex packing (:12-34) is a flat grid here.
    fn render_graph_hive(
        &self,
        swarm: &AgentSwarm,
        index: usize,
        tx: &ide_gpui::platform::i18n::TextCatalogs,
        _cx: &Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let items = work_at(&self.model.posts, index);
        let tracked = !items.is_empty();
        let threads = work_threads(items.clone());
        let mut cells: Vec<AnyElement> = Vec::new();
        let done = items.iter().filter(|i| i.item.state == ide_agent::swarm::SwarmWorkState::Done).count();
        cells.push(
            div()
                .id("swarm-hive-coordinator")
                .p(px(spacing.one))
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Label::new(tx.tx("Coordinator", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .child(
                    Label::new(if tracked { format!("{done}/{}", items.len()) } else { String::new() })
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element(),
        );
        for thread in &threads {
            let waiting: Vec<&super::swarm::TrackedItem> = thread
                .work
                .iter()
                .filter(|i| i.item.waiting_on.is_some() && i.item.state != ide_agent::swarm::SwarmWorkState::Done)
                .collect();
            cells.push(
                div()
                    .id(gpui_kit::gpui::SharedString::from(format!("swarm-hive-thread-{}", thread.name)))
                    .p(px(spacing.one))
                    .flex_col()
                    .gap(px(spacing.half))
                    .child(
                        Label::new(format!("{} {}/{}", thread.name, thread.done, thread.work.len()))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(tx.tx("Open thread {name}", &[("name", &thread.name)]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .children(waiting.iter().map(|i| {
                        Label::new(format!("{} {}", i.item.title, tx.tx("Waiting on", &[])))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint())
                            .into_any_element()
                    }))
                    .into_any_element(),
            );
        }
        if threads.is_empty() && !tracked {
            // The member cells the TS shows before work threads exist
            // (SwarmHive.tsx:49-61): one cell per briefed member.
            for member in swarm.members.iter().filter(|m| m.name != "coordinator") {
                if member
                    .brief_seq
                    .is_some_and(|seq| seq <= self.model.posts.get(index.saturating_sub(1)).map(|p| p.seq).unwrap_or(0))
                {
                    cells.push(
                        div()
                            .id(gpui_kit::gpui::SharedString::from(format!("swarm-hive-member-{}", member.name)))
                            .p(px(spacing.one))
                            .child(
                                Label::new(if member.owns.is_empty() {
                                    member.name.clone()
                                } else {
                                    member.owns.clone()
                                })
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        div()
            .id("swarm-hive")
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .child(div().id("swarm-hive-grid").flex().flex_wrap().gap(px(spacing.one)).children(cells))
            .child(
                Label::new(format!(
                    "{} · {} · {}",
                    tx.tx("Tasks done", &[]),
                    tx.tx("Message just sent", &[]),
                    tx.tx("Waiting on", &[])
                ))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint()),
            )
            .into_any_element()
    }

    /// The Graph tab's button dispatch (SwarmGraph.tsx:52-148's
    /// `seek`/`setPlayUntil`/mode setters, one row per control).
    fn graph_click(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let end = self.model.posts.len();
        let index = self.graph.index(end);
        match id {
            "graph-first" => {
                self.graph.play_until = None;
                self.graph.cursor = Some(1);
            }
            "graph-prev" => {
                self.graph.play_until = None;
                self.graph.cursor = Some(index.saturating_sub(1).max(1));
            }
            "graph-play" => {
                if self.graph.play_until.is_some() {
                    self.graph.play_until = None;
                } else {
                    if index >= end {
                        self.graph.cursor = Some(1);
                    }
                    self.graph.play_until = Some(end);
                    self.start_graph_replay(cx);
                }
            }
            "graph-next" => {
                self.graph.play_until = None;
                self.graph.cursor = Some((index + 1).min(end));
            }
            "graph-timeline" => {
                // The slider becomes a cycle button: live, then each
                // post in order (SwarmGraph.tsx:118-127's Slider).
                self.graph.play_until = None;
                self.graph.cursor = if self.graph.cursor.is_none() {
                    Some(1)
                } else if index >= end {
                    None
                } else {
                    Some(index + 1)
                };
            }
            "graph-speed" => {
                self.graph.speed = match self.graph.speed {
                    0.5 => 1.0,
                    1.0 => 2.0,
                    _ => 0.5,
                };
            }
            "graph-live" => {
                self.graph.play_until = None;
                self.graph.cursor = None;
            }
            "graph-hive" => self.graph.hive = true,
            "graph-mentions" => self.graph.hive = false,
            "graph-pacing" => self.graph.relative = !self.graph.relative,
            "graph-hide-inactive" => self.graph.hide_inactive = !self.graph.hide_inactive,
            "graph-expand-all" => self.graph.expand_all = !self.graph.expand_all,
            _ => {}
        }
        cx.notify();
    }

    /// The replay loop (SwarmGraph.tsx:83-107's `setTimeout` chain): one
    /// spawned task stepping while `play_until` is set.
    fn start_graph_replay(&mut self, cx: &mut Context<Self>) {
        self._replay = Some(cx.spawn(async move |this, cx| {
            loop {
                let step = this
                    .update(cx, |pane, _| {
                        let end = pane.model.posts.len();
                        if end <= 1 {
                            pane.graph.play_until = None;
                        }
                        let interval = pane.graph.interval_ms(&pane.model.posts);
                        pane.graph = replay_step(&pane.graph, end);
                        (pane.graph.play_until.is_some(), interval)
                    })
                    .ok();
                let Some((playing, interval)) = step else { break };
                if !playing {
                    this.update(cx, |_, cx| cx.notify()).ok();
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(interval)).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(seq: u32, author: &str, mentions: &[&str], time: f64) -> SwarmPost {
        SwarmPost {
            seq,
            author: author.into(),
            text: format!("post {seq}"),
            time_ms: time,
            mentions: mentions.iter().map(|m| m.to_string()).collect(),
            work_items: vec![],
        }
    }

    #[test]
    fn interval_even_pacing_is_one_second_over_speed() {
        let state = GraphState::new();
        let posts = vec![post(1, "a", &[], 0.0), post(2, "b", &[], 500.0)];
        assert_eq!(state.interval_ms(&posts), 1000);
        let mut fast = state.clone();
        fast.speed = 2.0;
        assert_eq!(fast.interval_ms(&posts), 500);
    }

    #[test]
    fn interval_relative_timing_clamps_the_gap() {
        let mut state = GraphState::new();
        state.relative = true;
        let posts = vec![post(1, "a", &[], 0.0), post(2, "b", &[], 50.0), post(3, "c", &[], 9_999_999.0)];
        assert_eq!(state.interval_ms(&posts), 200);
        state.cursor = Some(2);
        assert_eq!(state.interval_ms(&posts), 10_000);
    }

    #[test]
    fn replay_step_advances_and_stops() {
        let mut state = GraphState::new();
        state.cursor = Some(1);
        state.play_until = Some(3);
        let next = replay_step(&state, 3);
        assert_eq!(next.cursor, Some(2));
        assert_eq!(next.play_until, Some(3));
        let last = replay_step(&next, 3);
        assert_eq!(last.cursor, Some(3));
        assert_eq!(last.play_until, None);
    }

    #[test]
    fn live_cursor_is_the_end() {
        let state = GraphState::new();
        assert_eq!(state.index(4), 4);
        let mut seek = state.clone();
        seek.cursor = Some(2);
        assert_eq!(seek.index(4), 2);
        seek.cursor = Some(9);
        assert_eq!(seek.index(4), 4);
    }

    #[test]
    fn duration_shapes_match_conversation() {
        assert_eq!(format_duration(450.0), "450ms");
        assert_eq!(format_duration(12_000.0), "12s");
        assert_eq!(format_duration(185_000.0), "3m 05s");
        assert_eq!(format_duration(7_620_000.0), "2h 07m");
    }
}
