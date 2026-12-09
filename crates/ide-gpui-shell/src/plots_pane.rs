//! The Plots tool window (src/features/plots): matplotlib figures of
//! Python runs arrive as `IdeEvent::PlotAdded` (ops/plots.rs watches the
//! project's plots folder), the newest figure selected beside a column
//! of thumbnails. A figure past MAX_PLOTS drops (and deletes) the
//! oldest; remove and clear delete the files through `plots_delete`.

use crate::diff::image_diff::{PixelImage, decode_pixels, render_image_of};
use crate::notifications;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, FocusHandle, ImageSource, InteractiveElement, KeyDownEvent, ParentElement, Render, Styled,
    Window, div, img, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// store.ts MAX_PLOTS: figures kept; a run showing more drops the oldest.
pub const MAX_PLOTS: usize = 100;

/// PlotsView.tsx PlotsHeaderActions icons, lucide glyphs embedded as SVG
/// data like the tree's chevrons (no asset source is registered).
const SAVE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/></svg>"#;
const COPY_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>"#;
const DELETE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 7 17l-5-5"/><path d="m14 11-6 6"/><path d="m8 5 11 11 5-5"/></svg>"#;
const TRASH_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg>"#;

/// Header button shape, the tree's header_button_static: icon-only with
/// aria label, 0.4 opacity when disabled.
fn header_button(
    id: &'static str,
    label: String,
    icon: &'static [u8],
    disabled: bool,
    on_click: impl Fn(&mut Window, &mut gpui_kit::App) + Clone + 'static,
) -> impl IntoElement {
    let theme = IslandsTheme::light();
    let on_click = std::rc::Rc::new(on_click);
    div()
        .id(gpui_kit::gpui::ElementId::Name(format!("plots-header-{id}").into()))
        .role(gpui_kit::gpui::Role::Button)
        .tab_index(0)
        .aria_label(label.clone())
        .flex()
        .items_center()
        .justify_center()
        .size(px(18.))
        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
        .when(disabled, |el| el.opacity(0.4))
        .hover(|s| s.bg(theme.palette.bg_tree_hover))
        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
        .child(Icon::default().data(icon).with_size(px(16.)).text_color(theme.ink_secondary()))
        .on_click(move |_, window, cx: &mut gpui_kit::App| {
            on_click(window, cx);
        })
}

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

    /// savePlot (store.ts:56): a native save dialog writing the selected
    /// figure's PNG bytes (writeDesktopBase64); failures notify "Cannot
    /// save the plot" like the store's failed(). prompt_for_new_path takes
    /// no filter list port-side, so the .png suffix rides the suggested
    /// name (the dialog's PNG filter) and the write stays on the pane's
    /// spawn, never a Tauri-style host thread.
    pub fn save_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.selected.clone() else { return };
        let at = self.plots.iter().position(|p| p.path == path).map(|at| at + 1).unwrap_or(1);
        let directory = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let suggested = format!("plot-{at}.png");
        let receiver = cx.prompt_for_new_path(&directory, Some(&suggested));
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Some(to)) = receiver.await.map(|r| r.ok().flatten()) else { return };
            let failed = std::fs::read(&path).map(|bytes| std::fs::write(&to, bytes).is_err()).unwrap_or(true);
            if failed {
                let _ = cx.update(|_, cx| {
                    notifications::notify(
                        notifications::NotificationLevel::Error,
                        &i18n::text_catalogs(cx).tx("Cannot save the plot", &[]),
                        None,
                    );
                });
            }
        })
        .detach();
    }

    /// copyPlot (store.ts:69): the selected figure's PNG on the clipboard
    /// (writeClipboardPng); failures notify "Cannot copy the plot".
    pub fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.selected.clone() else { return };
        cx.spawn_in(window, async move |_, cx| {
            let failed = std::fs::read(&path)
                .map(|bytes| {
                    let image = gpui_kit::gpui::Image::from_bytes(gpui_kit::gpui::ImageFormat::Png, bytes);
                    let _ = cx.update(|_, cx| cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_image(&image)));
                    false
                })
                .unwrap_or(true);
            if failed {
                let _ = cx.update(|_, cx| {
                    notifications::notify(
                        notifications::NotificationLevel::Error,
                        &i18n::text_catalogs(cx).tx("Cannot copy the plot", &[]),
                        None,
                    );
                });
            }
        })
        .detach();
    }

    /// The pane's root focus handle (TodoToolWindow's inherent method
    /// shape; the drain's focus routes read it).
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }
    /// PlotsHeaderActions (PlotsView.tsx:63): Save as PNG, Copy to
    /// Clipboard, Delete Plot and Delete All Plots, each disabled without
    /// its target. Rendered as the pane's first row: the shell's island
    /// chrome carries only Hide/Maximize/Options, so per-window header
    /// actions ride the pane (the github issues pane's pattern).
    fn render_header_actions(&mut self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let tx = i18n::text_catalogs(cx);
        let weak = cx.weak_entity();
        let has_selected = self.selected.is_some();
        let any = !self.plots.is_empty();
        let theme = IslandsTheme::light();
        let spacing = IslandsTheme::SPACING;
        let row = div()
            .id("plots-header-actions")
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(px(spacing.half))
            .px(px(spacing.two))
            .h(px(spacing.three))
            .border_b_1()
            .border_color(theme.hairline());
        let weak_save = weak.clone();
        let row = row.child(header_button(
            "save",
            tx.tx("Save as PNG", &[]).to_string(),
            SAVE_SVG,
            !has_selected,
            move |window, cx| {
                weak_save.update(cx, |pane, cx| pane.save_selected(window, cx)).ok();
            },
        ));
        let weak2 = weak.clone();
        let row = row.child(header_button(
            "copy",
            tx.tx("Copy to Clipboard", &[]).to_string(),
            COPY_SVG,
            !has_selected,
            move |window, cx| {
                weak2.update(cx, |pane, cx| pane.copy_selected(window, cx)).ok();
            },
        ));
        let weak3 = weak.clone();
        let row = row.child(header_button(
            "delete",
            tx.tx("Delete Plot", &[]).to_string(),
            DELETE_SVG,
            !has_selected,
            move |_, cx| {
                weak3
                    .update(cx, |pane, cx| {
                        if let Some(path) = pane.selected.clone() {
                            pane.remove(&path, cx);
                        }
                    })
                    .ok();
            },
        ));
        let weak_clear = weak.clone();
        let row = row.child(header_button(
            "delete-all",
            tx.tx("Delete All Plots", &[]).to_string(),
            TRASH_SVG,
            !any,
            move |_, cx| {
                weak_clear.update(cx, |pane, cx| pane.clear(cx)).ok();
            },
        ));
        row.into_any_element()
    }
}

impl Render for PlotsPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = self.render_header_actions(cx);
        let tx = i18n::text_catalogs(cx);
        let empty_text = tx.tx("Figures that Python code shows with plt.show() appear here.", &[]).to_string();
        let cannot_show = tx.tx("Cannot show the image", &[]).to_string();
        let theme = self.theme.clone();
        if self.plots.is_empty() {
            return div()
                .id("plots-empty")
                .flex_1()
                .flex()
                .flex_col()
                .child(header)
                .child(
                    div()
                        .id("plots-empty-body")
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Label::new(empty_text)),
                )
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
        div()
            .id("plots-root")
            .flex_1()
            .flex()
            .flex_col()
            .child(header)
            .child(div().id("plots-body").flex_1().flex().gap_1().child(viewer).child(thumbs))
            .into_any_element()
    }
}
