//! The Plots tool window (src/features/plots): matplotlib figures of
//! Python runs arrive as `IdeEvent::PlotAdded` (ops/plots.rs watches the
//! project's plots folder), the newest figure selected beside a column
//! of thumbnails. A figure past MAX_PLOTS drops (and deletes) the
//! oldest; remove and clear delete the files through `plots_delete`.

use crate::diff::image_diff::{PixelImage, decode_pixels, render_image_of};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, FocusHandle, ImageSource, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Window, div, img, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use std::path::PathBuf;
use std::sync::Arc;

/// store.ts MAX_PLOTS: figures kept; a run showing more drops the oldest.
pub const MAX_PLOTS: usize = 100;

/// One figure: the watched PNG's path and its decoded frame, oldest
/// first. Decoding is lazy on first show and cached.
struct Plot {
    path: PathBuf,
    frame: Option<PixelImage>,
    failed: bool,
}

/// The pane's state (store.ts's usePlots).
pub struct PlotsPane {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
    host: Arc<ide_host::Host>,
    plots: Vec<Plot>,
    selected: Option<PathBuf>,
}

impl PlotsPane {
    pub fn new(host: Arc<ide_host::Host>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            focus_handle: cx.focus_handle(),
            host,
            plots: Vec::new(),
            selected: None,
        }
    }

    /// addPlot (store.ts:25): false when already listed (the watcher
    /// reports a file more than once). The oldest figures past
    /// MAX_PLOTS are deleted like the dropped one.
    pub fn add(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        if self.plots.iter().any(|p| p.path == path) {
            return false;
        }
        self.plots.push(Plot { path: path.clone(), frame: None, failed: false });
        let dropped = self.plots.len().saturating_sub(MAX_PLOTS);
        let to_delete: Vec<PathBuf> = self.plots.drain(..dropped).map(|p| p.path).collect();
        if !to_delete.is_empty() {
            self.delete_files(to_delete, cx);
        }
        self.selected = Some(path);
        cx.notify();
        true
    }

    /// deleteFiles (store.ts:17): the files of figures the window no
    /// longer lists; failures only leave a file in the cache. The
    /// op runs on the host runtime, never a GPUI executor thread.
    fn delete_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.forget_paths(&paths);
        let host = Arc::clone(&self.host);
        let runtime = host.runtime.clone();
        cx.spawn(async move |_, _| {
            let _ = runtime
                .spawn(async move { ide_host::ops::plots::plots_delete(&host, WindowRegistry::MAIN, paths).await })
                .await;
        })
        .detach();
    }

    fn forget_paths(&mut self, paths: &[PathBuf]) {
        self.plots.retain(|p| !paths.contains(&p.path));
        if let Some(selected) = self.selected.clone()
            && paths.contains(&selected)
        {
            self.selected = None;
        }
    }

    /// removePlot (store.ts:36): deletes a figure and selects its
    /// neighbour.
    pub fn remove(&mut self, path: &PathBuf, cx: &mut Context<Self>) {
        let at = self.plots.iter().position(|p| &p.path == path);
        let selected_was = self.selected.as_ref() == Some(path);
        if let Some(at) = at {
            let neighbour = self
                .plots
                .get(at + 1)
                .or_else(|| at.checked_sub(1).and_then(|i| self.plots.get(i)))
                .map(|p| p.path.clone());
            if selected_was {
                self.selected = neighbour;
            }
        }
        self.delete_files(vec![path.clone()], cx);
        cx.notify();
    }

    /// clearPlots (store.ts:45): every figure off the list and deleted.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self.plots.iter().map(|p| p.path.clone()).collect();
        self.delete_files(paths, cx);
        self.selected = None;
        cx.notify();
    }

    /// The selected figure's decoded frame, loading it on first use
    /// (Thumbnail's fsReadImage; a decode failure stays failed, the
    /// thumbnail keeps its empty slot).
    fn frame_of(&mut self, path: &PathBuf, cx: &mut Context<Self>) -> Option<PixelImage> {
        let plot = self.plots.iter_mut().find(|p| &p.path == path)?;
        if plot.frame.is_none() && !plot.failed {
            let bytes = std::fs::read(&plot.path).ok();
            plot.frame = bytes.as_deref().and_then(decode_pixels);
            plot.failed = plot.frame.is_none();
            cx.notify();
        }
        plot.frame.clone()
    }

    /// The list of figure paths, oldest first (the store's `plots`).
    pub fn paths(&self) -> Vec<PathBuf> {
        self.plots.iter().map(|p| p.path.clone()).collect()
    }

    /// The pane's root focus handle (TodoToolWindow's inherent method
    /// shape; the drain's focus routes read it).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PlotsPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let empty_text = tx.tx("Figures that Python code shows with plt.show() appear here.", &[]).to_string();
        let cannot_show = tx.tx("Cannot show the image", &[]).to_string();
        let theme = self.theme.clone();
        if self.plots.is_empty() {
            return div()
                .id("plots-empty")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(Label::new(empty_text))
                .into_any_element();
        }
        let selected = self
            .selected
            .clone()
            .or_else(|| self.plots.last().map(|p| p.path.clone()))
            .unwrap_or_else(|| self.plots[0].path.clone());
        self.selected = Some(selected.clone());
        let frame = self.frame_of(&selected, cx);
        let mut viewer = div().id("plots-viewer").flex_1().overflow_hidden().flex().items_center().justify_center();
        if let Some(frame) = frame {
            viewer = viewer.child(img(ImageSource::Render(render_image_of(&frame))).id("plots-figure"));
        } else {
            viewer = viewer.child(Label::new(cannot_show));
        }
        let mut thumbs = div().id("plots-thumbs").flex().flex_col().gap_1().p_1();
        let weak = cx.weak_entity();
        for (index, plot) in self.plots.iter().enumerate() {
            let path = plot.path.clone();
            let is_selected = path == selected;
            let mut thumb = div()
                .id(("plot-thumb", index))
                .w(px(96.0))
                .h(px(72.0))
                .rounded_md()
                .cursor_pointer()
                .when(is_selected, |el| el.border_1().border_color(theme.accent()));
            if let Some(frame) = plot.frame.as_ref() {
                thumb = thumb.child(img(ImageSource::Render(render_image_of(frame))).id(("plot-art", index)));
            }
            let weak2 = weak.clone();
            let weak3 = weak.clone();
            let path2 = path.clone();
            let path3 = path.clone();
            thumbs = thumbs.child(
                div()
                    .id(("plot-thumb-btn", index))
                    .child(thumb)
                    .on_click(move |_: &ClickEvent, _window, cx| {
                        let _ = weak2.update(cx, |pane, cx| {
                            pane.selected = Some(path2.clone());
                            cx.notify();
                        });
                    })
                    .on_key_down(move |event: &KeyDownEvent, _window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            let _ = weak3.update(cx, |pane, cx| {
                                pane.selected = Some(path3.clone());
                                cx.notify();
                            });
                        }
                    }),
            );
        }
        div().id("plots-root").flex_1().flex().gap_1().child(viewer).child(thumbs).into_any_element()
    }
}
