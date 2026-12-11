// The overlay's render (included from dialogs.rs): the centred card
// (merge.rs geometry) with one dialog body per view. Fields-only
// dialogs follow remote.rs's form pattern.

impl Render for SvnOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - super::core::PANEL_WIDTH) / 2.0).max(0.0);
        let (height, title, body) = self.view_body(window, cx);
        div()
            .id("svn-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" && this._op.is_none() {
                    cx.stop_propagation();
                    // The Ask and Choose Revision views go back to their
                    // parent view; the others close the overlay.
                    match this.view {
                        SvnView::LocationAsk => this.cancel_location(cx),
                        SvnView::ChooseRevision => this.cancel_choose_revision(cx),
                        _ => cx.emit(SvnEvent::Closed),
                    }
                }
            }))
            .size_full()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div().id("svn-anchor").absolute().left(px(left)).top(px(140.0)).child(
                    div()
                        .id("svn-panel")
                        .w(px(super::core::PANEL_WIDTH))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .rounded(px(IslandsTheme::RADIUS.popup))
                        .bg(theme.island())
                        .border_1()
                        .border_color(theme.hairline())
                        .shadow_sm()
                        .overflow_hidden()
                        .when(!title.is_empty(), |this| {
                            this.child(
                                div()
                                    .id("svn-panel-title")
                                    .flex()
                                    .items_center()
                                    .px(px(IslandsTheme::SPACING.one_half))
                                    .h(px(36.))
                                    .border_b_1()
                                    .border_color(theme.hairline())
                                    .child(dialog_heading(&theme, title)),
                            )
                        })
                        .child(body),
                ),
            )
    }
}

impl SvnOverlay {
    /// The card's height, title and body per view.
    fn view_body(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> (f32, String, AnyElement) {
        match self.view {
            SvnView::UpdateOptions => {
                (380.0, i18n_catalog(cx, "Update Directory…"), self.update_options_view(cx).into_any_element())
            }
            SvnView::Cleanup => (300.0, i18n_catalog(cx, "Cleanup"), self.cleanup_view(cx).into_any_element()),
            SvnView::Lock => (260.0, i18n_catalog(cx, "Lock Files"), self.lock_view(cx).into_any_element()),
            SvnView::Unlock => (240.0, i18n_catalog(cx, "Unlock"), self.unlock_view(cx).into_any_element()),
            SvnView::Relocate => {
                (240.0, i18n_catalog(cx, "Relocate Working Copy"), self.relocate_view(cx).into_any_element())
            }
            SvnView::Properties => {
                (420.0, i18n_catalog(cx, "Subversion Properties"), self.properties_view(cx).into_any_element())
            }
            SvnView::Merge => (520.0, i18n_catalog(cx, "Merge From"), self.merge_view(cx).into_any_element()),
            SvnView::Browser => {
                (560.0, i18n_catalog(cx, "Browse Subversion Repository"), self.browser_view(cx).into_any_element())
            }
            SvnView::LocationAsk => {
                let title = if self.location_ask_initial.is_empty() {
                    i18n_catalog(cx, "New Repository Location")
                } else {
                    i18n_catalog(cx, "Edit Location URL")
                };
                (220.0, title, self.location_ask_view(cx).into_any_element())
            }
            SvnView::ChooseRevision => {
                (420.0, i18n_catalog(cx, "Choose Revision"), self.choose_revision_view(cx).into_any_element())
            }
            SvnView::Export => {
                (420.0, i18n_catalog(cx, "Export from Subversion"), self.export_view(cx).into_any_element())
            }
            SvnView::Switch => {
                (360.0, i18n_catalog(cx, "Switch Working Copy URL"), self.switch_view(cx).into_any_element())
            }
            SvnView::Compare => {
                (420.0, i18n_catalog(cx, "Compare with Branch"), self.compare_view(cx).into_any_element())
            }
            SvnView::ConfigureBranches => {
                (360.0, i18n_catalog(cx, "Configure Subversion Branches"), self.branches_view(cx).into_any_element())
            }
            SvnView::Checkout => {
                (520.0, i18n_catalog(cx, "SVN Checkout Options"), self.checkout_view(cx).into_any_element())
            }
        }
    }

    /// A form field row (label above input), remote.rs's pattern.
    fn field(
        &self,
        id: &str,
        label: &str,
        input: &gpui_kit::Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        div()
            .id(SharedString::from(id))
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.half))
            .child(field_label(&theme, i18n_catalog(cx, label)))
            .child(Input::new(input).h(px(28.)).w_full().aria_label(i18n_catalog(cx, label)))
    }

    /// A checkbox row (remote.rs's check pair).
    fn check(
        &self,
        id: &str,
        label: &str,
        checked: bool,
        cx: &mut Context<Self>,
        toggle: fn(&mut Self),
    ) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        div()
            .id(SharedString::from(id))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.half))
            .child(
                Checkbox::new(SharedString::from(id))
                    .checked(checked)
                    .accessibility_label(i18n_catalog(cx, label))
                    .on_click(cx.listener(move |this, on: &bool, _, cx| {
                        if *on != checked {
                            toggle(this);
                            cx.notify();
                        }
                    })),
            )
            .child(check_label_text(&theme, i18n_catalog(cx, label)))
    }

    /// The dialog's footer buttons (Cancel + the submit label).
    fn buttons(
        &self,
        submit_id: &str,
        submit_label: &str,
        cx: &mut Context<Self>,
        submit: fn(&mut Self, &mut Context<Self>),
    ) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let busy = self.busy;
        let enabled = !busy;
        div()
            .id(SharedString::from(format!("{}-buttons", submit_id)))
            .flex()
            .gap(px(IslandsTheme::SPACING.one))
            .pt(px(IslandsTheme::SPACING.one))
            .child(
                div()
                    .id(SharedString::from(format!("{submit_id}-cancel")))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(i18n_catalog(cx, "Cancel"))
                    .h(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(IslandsTheme::SPACING.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .text_color(theme.ink())
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(SvnEvent::Closed);
                    })),
            )
            .child(
                div()
                    .id(SharedString::from(submit_id))
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(i18n_catalog(cx, submit_label))
                    .h(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(IslandsTheme::SPACING.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(enabled, |s| s.hover(|s| s.bg(theme.palette.bg_stripe_hover)).text_color(theme.ink()))
                    .when(!enabled, |s| s.text_color(theme.ink_faint()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if !this.busy {
                            submit(this, cx);
                        }
                    })),
            )
    }

    /// The inline error row (commonStyles.error).
    fn error_row(&self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme.clone();
        self.error.as_ref().map(|message| {
            div()
                .id("svn-error")
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                .text_color(theme.danger())
                .child(message.clone())
                .into_any_element()
        })
    }

    /// The Update Directory form (svnWcOps.tsx SvnUpdateOptionsDialog).
    fn update_options_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let revision = self.revision_input.clone();
        let depth = self.depth_select.clone();
        let set_depth = self.set_depth;
        let ignore_externals = self.ignore_externals;
        let theme = self.theme.clone();
        div()
            .id("svn-update-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(self.field("svn-update-revision", "Revision", &revision, cx))
            .child(
                div()
                    .id("svn-update-depth")
                    .flex()
                    .flex_col()
                    .gap(px(IslandsTheme::SPACING.half))
                    .child(field_label(&theme, i18n_catalog(cx, "Depth")))
                    .child(Select::new(&depth).line_height(px(IslandsTheme::TYPOGRAPHY.fs_ui * 1.5))),
            )
            .child(self.check(
                "svn-update-set-depth",
                "Update depth permanently (--set-depth)",
                set_depth,
                cx,
                |this| {
                    this.set_depth = !this.set_depth;
                },
            ))
            .child(self.check("svn-update-ignore-externals", "Ignore externals", ignore_externals, cx, |this| {
                this.ignore_externals = !this.ignore_externals;
            }))
            .children(self.error_row(cx))
            .child(self.buttons("svn-update-submit", "Update", cx, Self::submit_update))
    }

    /// The Cleanup form (svnWcOps.tsx SvnCleanupDialog).
    fn cleanup_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("svn-cleanup-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(self.check(
                "svn-cleanup-unversioned",
                "Delete unversioned files and directories",
                self.remove_unversioned,
                cx,
                |this| this.remove_unversioned = !this.remove_unversioned,
            ))
            .child(self.check(
                "svn-cleanup-ignored",
                "Delete ignored files and directories",
                self.remove_ignored,
                cx,
                |this| this.remove_ignored = !this.remove_ignored,
            ))
            .child(self.check("svn-cleanup-externals", "Include externals", self.include_externals, cx, |this| {
                this.include_externals = !this.include_externals
            }))
            .child(self.check("svn-cleanup-pristines", "Vacuum pristines", self.vacuum_pristines, cx, |this| {
                this.vacuum_pristines = !this.vacuum_pristines
            }))
            .children(self.error_row(cx))
            .child(self.buttons("svn-cleanup-submit", "Cleanup", cx, Self::submit_cleanup))
    }

    /// The Lock form (svn.tsx svnLock's prompt: comment + steal).
    fn lock_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let comment = self.lock_comment.clone();
        div()
            .id("svn-lock-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(self.field("svn-lock-comment", "Lock comment:", &comment, cx))
            .child(self.check("svn-lock-steal", "Steal existing locks", self.lock_steal, cx, |this| {
                this.lock_steal = !this.lock_steal;
            }))
            .children(self.error_row(cx))
            .child(self.buttons("svn-lock-submit", "Lock", cx, Self::submit_lock))
    }

    /// The Unlock form (svnWcOps.tsx SvnUnlockDialog).
    fn unlock_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("svn-unlock-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(self.check(
                "svn-unlock-force",
                "Break existing locks owned by other users (--force)",
                self.unlock_force,
                cx,
                |this| this.unlock_force = !this.unlock_force,
            ))
            .children(self.error_row(cx))
            .child(self.buttons("svn-unlock-submit", "Unlock", cx, Self::submit_unlock))
    }

    /// The Relocate form (svn.tsx svnRelocate's prompt).
    fn relocate_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let url = self.url_input.clone();
        div()
            .id("svn-relocate-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(self.field("svn-relocate-url", "New URL of the working copy:", &url, cx))
            .children(self.error_row(cx))
            .child(self.buttons("svn-relocate-submit", "Relocate", cx, Self::submit_relocate))
    }

    /// The Properties form (svnWcOps.tsx SvnPropertiesDiffDialog):
    /// one name/value pair per row with its status badge.
    fn properties_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let rows = self.prop_rows.clone();
        let recursive = self.prop_recursive;
        let mut body = div().id("svn-properties-rows").flex().flex_col().gap(px(IslandsTheme::SPACING.one));
        for (index, row) in rows.iter().enumerate() {
            body = body.child(
                div()
                    .id(SharedString::from(format!("svn-prop-{index}")))
                    .flex()
                    .flex_col()
                    .gap(px(IslandsTheme::SPACING.half))
                    .when(row.deleted, |s| s.opacity(0.5))
                    .child(
                        Label::new(SharedString::from(row.name.clone()))
                            .font_family(IslandsTheme::TYPOGRAPHY.font_mono)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(if row.deleted { theme.ink_faint() } else { theme.ink() }),
                    )
                    .child(
                        Label::new(SharedString::from(row.value.clone()))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink()),
                    )
                    .when(row.status().is_some(), |s| {
                        s.child(
                            Label::new(SharedString::from(row.status().unwrap_or_default()))
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                .text_color(theme.accent()),
                        )
                    }),
            );
        }
        div()
            .id("svn-properties-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .max_h(px(320.0))
            .overflow_y_scroll()
            .child(body)
            .child(self.check("svn-properties-recursive", "Set recursively (-R)", recursive, cx, |this| {
                this.prop_recursive = !this.prop_recursive;
            }))
            .children(self.error_row(cx))
            .child(self.buttons("svn-properties-submit", "Save", cx, Self::submit_properties))
    }

    /// The Merge form (svnMerge.tsx SvnMergeDialog): source, mode,
    /// revision range, options.
    fn merge_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let source = self.merge_source.clone();
        let revisions = self.merge_revisions.clone();
        let whitespace = self.whitespace_select.clone();
        let theme = self.theme.clone();
        let mode = self.merge_mode;
        div()
            .id("svn-merge-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(self.field("svn-merge-source", "Source URL", &source, cx))
            .child(
                div()
                    .id("svn-merge-modes")
                    .flex()
                    .gap(px(IslandsTheme::SPACING.one_half))
                    .child(self.mode_button("svn-merge-all", "Merge All", mode == 0, 0, cx))
                    .child(self.mode_button("svn-merge-select", "Select Revisions", mode == 1, 1, cx))
                    .child(self.mode_button("svn-merge-reintegrate", "Reintegrate Branch", mode == 2, 2, cx)),
            )
            .when(mode == 1, |this| {
                this.child(self.field("svn-merge-revisions", "Or enter revision / range", &revisions, cx))
            })
            .child(self.check(
                "svn-merge-record-only",
                "Only record merge in svn:mergeinfo (--record-only)",
                self.merge_record_only,
                cx,
                |this| this.merge_record_only = !this.merge_record_only,
            ))
            .child(self.check("svn-merge-ignore-ancestry", "Ignore ancestry", self.ignore_ancestry, cx, |this| {
                this.ignore_ancestry = !this.ignore_ancestry;
            }))
            .child(self.check("svn-merge-force", "Force merge", self.merge_force, cx, |this| {
                this.merge_force = !this.merge_force;
            }))
            .child(self.check(
                "svn-merge-dry-run",
                "Dry run (test merge without modifying files)",
                self.merge_dry_run,
                cx,
                |this| this.merge_dry_run = !this.merge_dry_run,
            ))
            .child(
                div()
                    .id("svn-merge-whitespace")
                    .flex()
                    .flex_col()
                    .gap(px(IslandsTheme::SPACING.half))
                    .child(field_label(&theme, i18n_catalog(cx, "Whitespace handling")))
                    .child(Select::new(&whitespace).line_height(px(IslandsTheme::TYPOGRAPHY.fs_ui * 1.5))),
            )
            .children(self.error_row(cx))
            .child(self.buttons("svn-merge-submit", "Merge", cx, Self::submit_merge))
    }

    /// One merge-mode tab (svnMerge.tsx's mode buttons).
    fn mode_button(
        &self,
        id: &str,
        label: &str,
        active: bool,
        mode: u8,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        div()
            .id(SharedString::from(id))
            .role(Role::Button)
            .tab_index(0)
            .aria_label(i18n_catalog(cx, label))
            .h(px(super::super::ROW_HEIGHT))
            .flex()
            .items_center()
            .px(px(IslandsTheme::SPACING.one))
            .rounded(px(IslandsTheme::RADIUS.small))
            .when(active, |s| s.bg(theme.selection_wash()).text_color(theme.ink()))
            .when(!active, |s| s.hover(|s| s.bg(theme.palette.bg_stripe_hover)).text_color(theme.ink()))
            .child(Label::new(SharedString::from(i18n_catalog(cx, label))))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.merge_mode = mode;
                if mode == 1 {
                    this.load_eligible(cx);
                }
                cx.notify();
            }))
    }

    /// The repository browser (svnBrowser.tsx): the flat expanded tree
    /// on the left, history/preview on the right.
    fn browser_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let mut rows = Vec::new();
        for root in self.browser_roots.clone() {
            rows.push((root.clone(), 0usize, String::new()));
            super::core::walk_tree(&root, self, &mut rows, 1);
        }
        // A root is a dir by definition (svnCheckout.tsx isRoot).
        let roots: std::collections::HashSet<String> = self.browser_roots.iter().cloned().collect();
        let mut tree = div().id("svn-browser-tree").flex().flex_col();
        // The toolbar (svnCheckout.tsx:413): Repositories label, Add / Edit /
        // Discard, details toggle placeholder (the browser keeps its own
        // History/Preview bar), Refresh and Collapse All.
        let selected_root = self
            .browser_selected
            .as_ref()
            .and_then(|(url, is_root)| is_root.then(|| url.clone()))
            .filter(|url| roots.contains(url));
        let toolbar = div()
            .id("svn-browser-toolbar")
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.half))
            .child(Label::new(SharedString::from(i18n_catalog(cx, "Repositories:"))).text_color(theme.ink()))
            .child(
                div()
                    .id("svn-browser-add")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(i18n_catalog(cx, "Add Repository Location"))
                    .h(px(super::super::ROW_HEIGHT))
                    .w(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .child(Label::new(SharedString::from("+")))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.ask_new_location(window, cx);
                    })),
            )
            .child(
                div()
                    .id("svn-browser-edit")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(i18n_catalog(cx, "Edit Location URL…"))
                    .h(px(super::super::ROW_HEIGHT))
                    .w(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(selected_root.is_none(), |s| s.opacity(0.4))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .child(Label::new(SharedString::from("…")))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.ask_edit_location(window, cx);
                    })),
            )
            .child(
                div()
                    .id("svn-browser-discard")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(i18n_catalog(cx, "Discard Location"))
                    .h(px(super::super::ROW_HEIGHT))
                    .w(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(selected_root.is_none(), |s| s.opacity(0.4))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .child(Label::new(SharedString::from("−")))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        let Some(url) = this.browser_selected.clone().and_then(|(u, is_root)| is_root.then_some(u))
                        else {
                            return;
                        };
                        // The Discard confirm (svnCheckout.tsx discard,
                        // confirmDialog 'Would you like to discard...'):
                        // the shell's prompt overlay answers on the event.
                        cx.emit(SvnEvent::ConfirmDiscard { url });
                    })),
            )
            .child(
                div()
                    .id("svn-browser-refresh")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(i18n_catalog(cx, "Refresh"))
                    .h(px(super::super::ROW_HEIGHT))
                    .w(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .child(Label::new(SharedString::from("↻")))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.refresh_roots(cx);
                    })),
            )
            .child(
                div()
                    .id("svn-browser-collapse")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(i18n_catalog(cx, "Collapse All"))
                    .h(px(super::super::ROW_HEIGHT))
                    .w(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .child(Label::new(SharedString::from("⤒")))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.collapse_all(cx);
                    })),
            );
        // The empty state (svnCheckout.tsx:480): no locations yet, the
        // link adds the first one.
        if self.browser_roots.is_empty() {
            let empty = div()
                .id("svn-browser-empty")
                .flex()
                .flex_col()
                .gap(px(IslandsTheme::SPACING.one))
                .p(px(IslandsTheme::SPACING.two))
                .child(Label::new(SharedString::from(i18n_catalog(cx, "No repository locations added."))))
                .child(
                    div()
                        .id("svn-browser-empty-add")
                        .role(Role::Button)
                        .tab_index(0)
                        .aria_label(i18n_catalog(cx, "Add repository location"))
                        .h(px(super::super::ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .px(px(IslandsTheme::SPACING.one))
                        .rounded(px(IslandsTheme::RADIUS.small))
                        .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                        .child(Label::new(SharedString::from(i18n_catalog(cx, "Add repository location"))))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.ask_new_location(window, cx);
                        })),
                );
            return div()
                .id("svn-browser")
                .flex()
                .flex_col()
                .gap(px(IslandsTheme::SPACING.one))
                .p(px(IslandsTheme::SPACING.one_half))
                .child(toolbar)
                .child(empty)
                .children(self.error_row(cx));
        }
        for row in rows.clone() {
            let (url, depth, meta) = row;
            let url: String = url;
            let selected = self.browser_selected.as_ref().map(|(u, _)| *u == url).unwrap_or(false);
            // The TS's Checkout… takes folders only (svnBrowser.tsx:245:
            // `disabled: entry.kind !== "dir"`); the root and every node
            // with loaded children is a dir, a leaf without children a file.
            let is_dir = roots.contains(&url)
                || self.browser_children.iter().any(|(u, _)| *u == url)
                || self.browser_expanded.contains(&url);
            let click_url = url.clone();
            let menu_url = url.clone();
            tree = tree.child(
                div()
                    .id(SharedString::from(format!("svn-browser-row-{}", url.replace('/', "_"))))
                    .h(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.half))
                    .pl(px(depth as f32 * 16.0))
                    .when(selected, |s| s.bg(theme.palette.bg_stripe_hover))
                    .when(!selected, |s| s.hover(|s| s.bg(theme.palette.bg_stripe_hover)))
                    .child(Label::new(SharedString::from(url_label(&url))))
                    .when(!meta.is_empty(), |s| {
                        s.child(
                            Label::new(SharedString::from(meta.clone()))
                                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                    })
                    // Roots expand/collapse on click (svnCheckout.tsx:352
                    // toggleExpanded); children load their listing first.
                    .when(roots.contains(&url), |s| {
                        let toggle_url = url.clone();
                        s.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            if this.browser_expanded.contains(&toggle_url) {
                                this.browser_expanded.remove(&toggle_url);
                            } else {
                                this.browser_expanded.insert(toggle_url.clone());
                                this.load_dir(toggle_url.clone(), cx);
                            }
                            cx.notify();
                        }))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.browser_selected = Some((click_url.clone(), is_dir));
                        this.load_detail(cx);
                        cx.notify();
                    }))
                    // The TS's row menu (svnBrowser.tsx openEntryContextMenu:245:
                    // Checkout… on folders, Export… on anything).
                    .context_menu({
                        let weak = cx.entity().downgrade();
                        let menu_is_dir = is_dir;
                        move |menu, _window, cx| {
                            let tx = i18n::text_catalogs(cx);
                            let checkout_url = menu_url.clone();
                            let checkout_weak = weak.clone();
                            let export_url = menu_url.clone();
                            let export_weak = weak.clone();
                            menu.item(PopupMenuItem::new(tx.tx("Checkout…", &[])).disabled(!menu_is_dir).on_click(
                                move |_, window, cx| {
                                    checkout_weak
                                        .update(cx, |this: &mut SvnOverlay, cx| {
                                            this.run_action(SvnAction::Checkout(checkout_url.clone()), window, cx);
                                        })
                                        .ok();
                                },
                            ))
                            .item(PopupMenuItem::new(tx.tx("Export…", &[])).on_click(
                                move |_, window, cx| {
                                    export_weak
                                        .update(cx, |this: &mut SvnOverlay, cx| {
                                            this.run_action(SvnAction::Export(Some(export_url.clone())), window, cx);
                                        })
                                        .ok();
                                },
                            ))
                        }
                    }),
            );
        }
        let detail_label = if self.browser_detail == 1 { "Preview" } else { "History" };
        div()
            .id("svn-browser")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(toolbar)
            .child(
                div()
                    .id("svn-browser-bar")
                    .flex()
                    .gap(px(IslandsTheme::SPACING.one_half))
                    .child(
                        div()
                            .id("svn-browser-detail-history")
                            .role(Role::Button)
                            .tab_index(0)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink())
                            .child(Label::new(SharedString::from(i18n_catalog(cx, "History"))))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.browser_detail = 0;
                                this.load_detail(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("svn-browser-detail-preview")
                            .role(Role::Button)
                            .tab_index(0)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink())
                            .child(Label::new(SharedString::from(i18n_catalog(cx, "Preview"))))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.browser_detail = 1;
                                this.load_detail(cx);
                                cx.notify();
                            })),
                    )
                    .child(Label::new(SharedString::from(detail_label.to_string())).text_color(theme.ink_faint())),
            )
            .child(
                div()
                    .id("svn-browser-panes")
                    .flex()
                    .flex_row()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(div().id("svn-browser-left").w(px(240.0)).overflow_y_scroll().child(tree))
                    .child(
                        div().id("svn-browser-right").flex_1().overflow_y_scroll().child(self.browser_detail_view(cx)),
                    ),
            )
            .children(self.error_row(cx))
    }

    /// The browser's detail pane body (history rows or file preview).
    fn browser_detail_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        if self.browser_detail == 1 {
            return match &self.browser_preview {
                Some(content) => div()
                    .id("svn-browser-preview")
                    .child(Label::new(SharedString::from(content.clone())))
                    .into_any_element(),
                None => {
                    empty_note(&theme, i18n_catalog(cx, "Select a file in the repository tree to preview its contents"))
                }
            };
        }
        if self.browser_history.is_empty() {
            return empty_note(&theme, i18n_catalog(cx, "No revision history loaded"));
        }
        let mut list = div().id("svn-browser-history").flex().flex_col();
        for commit in &self.browser_history {
            list = list.child(
                div()
                    .id(SharedString::from(format!("svn-history-{}", commit.id)))
                    .h(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(
                        Label::new(SharedString::from(format!("r{}", commit.id)))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.accent()),
                    )
                    .child(
                        Label::new(SharedString::from(commit.summary.clone()))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(SharedString::from(commit.author.clone()))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            );
        }
        list.into_any_element()
    }

    /// New/Edit Repository Location (svnCheckout.tsx:126
    /// RepositoryLocationDialog): URL field, the typed history menu,
    /// `Could not parse url` validation, OK/Cancel.
    fn location_ask_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let url = self.url_input.clone();
        let value = self.input_text(&self.url_input, cx);
        let invalid = !super::checkout::valid_repository_url(&value);
        let typed = self.typed_urls.clone();
        div()
            .id("svn-location-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(field_label(&theme, i18n_catalog(cx, "Repository URL:")))
            .child(
                div()
                    .id("svn-location-row")
                    .flex()
                    .flex_row()
                    .gap(px(IslandsTheme::SPACING.half))
                    .child(Input::new(&url).h(px(28.)).flex_1().aria_label(i18n_catalog(cx, "Repository URL:")))
                    // Recent repository URLs (svnCheckout.tsx:152
                    // showHistory): the typed list as a popup menu.
                    .when(!typed.is_empty(), |row| {
                        let overlay = cx.entity().downgrade();
                        row.child(
                            div()
                                .id("svn-location-history")
                                .role(Role::Button)
                                .tab_index(0)
                                .aria_label(i18n_catalog(cx, "Recent repository URLs"))
                                .h(px(28.))
                                .w(px(28.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(IslandsTheme::RADIUS.small))
                                .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                .context_menu(move |menu, _window, _cx| {
                                    let items = {
                                        let mut s = typed.clone();
                                        s.sort();
                                        s
                                    };
                                    let mut built = menu;
                                    for entry in items {
                                        let pick = entry.clone();
                                        let overlay = overlay.clone();
                                        built =
                                            built.item(PopupMenuItem::new(SharedString::from(entry.clone())).on_click(
                                                move |_, window, cx| {
                                                    overlay
                                                        .update(cx, |this: &mut SvnOverlay, cx| {
                                                            this.url_input.update(cx, |state, cx| {
                                                                state.set_value(pick.clone(), window, cx)
                                                            });
                                                            cx.notify();
                                                        })
                                                        .ok();
                                                },
                                            ));
                                    }
                                    built
                                }),
                        )
                    }),
            )
            .when(invalid && !value.trim().is_empty(), |form| {
                form.child(
                    Label::new(SharedString::from(i18n_catalog(cx, "Could not parse url")))
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                        .text_color(theme.danger()),
                )
            })
            .child(
                div()
                    .id("svn-location-buttons")
                    .flex()
                    .justify_end()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(
                        div()
                            .id("svn-location-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(i18n_catalog(cx, "Cancel"))
                            .h(px(super::super::ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(IslandsTheme::SPACING.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.cancel_location(cx);
                            }))
                            .child(Label::new(SharedString::from(i18n_catalog(cx, "Cancel")))),
                    )
                    .child(
                        div()
                            .id("svn-location-ok")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(i18n_catalog(cx, "OK"))
                            .h(px(super::super::ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(IslandsTheme::SPACING.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(invalid, |s| s.opacity(0.4))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.submit_location(window, cx);
                            }))
                            .child(Label::new(SharedString::from(i18n_catalog(cx, "OK")))),
                    ),
            )
    }

    /// Choose Revision (svnCheckout.tsx:569 RevisionChooser): the URL's
    /// recent commits, r-id badge + summary + author + time, OK/Cancel;
    /// a row click picks, OK submits (the TS double-click rides the
    /// row-click + OK pair here, the kit rows are single-click).
    fn choose_revision_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let picked = self.revision_picked.clone();
        let mut list = div()
            .id("svn-revisions")
            .role(Role::ListBox)
            .aria_label(i18n_catalog(cx, "Revisions"))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .p(px(IslandsTheme::SPACING.one_half));
        for commit in self.revision_rows.clone() {
            let id = commit.id.clone();
            let selected = picked.as_ref() == Some(&id);
            let summary =
                if commit.summary.is_empty() { i18n_catalog(cx, "(no comment)") } else { commit.summary.clone() };
            let row_id = id.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("svn-revision-{}", row_id)))
                    .role(Role::ListBoxOption)
                    .aria_selected(selected)
                    .tab_index(0)
                    .h(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .when(selected, |s| s.bg(theme.palette.bg_stripe_hover))
                    .when(!selected, |s| s.hover(|s| s.bg(theme.palette.bg_stripe_hover)))
                    .child(
                        Label::new(SharedString::from(format!("r{}", row_id)))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.accent()),
                    )
                    .child(
                        Label::new(SharedString::from(summary))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(SharedString::from(commit.author.clone()))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.pick_revision(row_id.clone(), false, _window, cx);
                    })),
            );
        }
        div()
            .id("svn-choose-revision")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(
                div()
                    .id("svn-choose-buttons")
                    .flex()
                    .justify_end()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(
                        div()
                            .id("svn-choose-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(i18n_catalog(cx, "Cancel"))
                            .h(px(super::super::ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(IslandsTheme::SPACING.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.cancel_choose_revision(cx);
                            }))
                            .child(Label::new(SharedString::from(i18n_catalog(cx, "Cancel")))),
                    )
                    .child(
                        div()
                            .id("svn-choose-ok")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(i18n_catalog(cx, "OK"))
                            .h(px(super::super::ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(IslandsTheme::SPACING.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(picked.is_none(), |s| s.opacity(0.4))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                if let Some(id) = this.revision_picked.clone() {
                                    this.pick_revision(id, true, window, cx);
                                }
                            }))
                            .child(Label::new(SharedString::from(i18n_catalog(cx, "OK")))),
                    ),
            )
            .child(list)
            .children(self.error_row(cx))
    }

    /// The Export form (svnBrowser.tsx SvnExportDialog).
    fn export_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let source = self.url_input.clone();
        let dest = self.export_dest.clone();
        let revision = self.revision_input.clone();
        let depth = self.depth_select.clone();
        let theme = self.theme.clone();
        div()
            .id("svn-export-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(self.field("svn-export-source", "From URL / Path", &source, cx))
            .child(self.field("svn-export-dest", "To directory", &dest, cx))
            .child(self.field("svn-export-revision", "Revision", &revision, cx))
            .child(
                div()
                    .id("svn-export-depth")
                    .flex()
                    .flex_col()
                    .gap(px(IslandsTheme::SPACING.half))
                    .child(field_label(&theme, i18n_catalog(cx, "Depth")))
                    .child(Select::new(&depth).line_height(px(IslandsTheme::TYPOGRAPHY.fs_ui * 1.5))),
            )
            .child(self.check("svn-export-externals", "Ignore externals", self.ignore_externals, cx, |this| {
                this.ignore_externals = !this.ignore_externals;
            }))
            .child(self.check("svn-export-overwrite", "Overwrite existing files", self.export_overwrite, cx, |this| {
                this.export_overwrite = !this.export_overwrite;
            }))
            .children(self.error_row(cx))
            .child(self.buttons("svn-export-submit", "Export", cx, Self::submit_export))
    }

    /// The SVN Checkout Options form (svnCheckout.tsx
    /// SvnCheckoutOptionsDialog: Checkout:, Destination: targets, the
    /// revision radios, Depth and Include externals locations).
    fn checkout_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let revision = self.revision_input.clone();
        let depth = self.checkout_depth.clone();
        let url = self.checkout_url.clone();
        let targets = self.checkout_targets.clone();
        let picked = self.checkout_target.clone();
        let specified = self.checkout_specified;
        let tip_depth = i18n_catalog(
            cx,
            "Replaces old \"recursive\" option. \"Recursive\"=false is equivalent to \"immediates\", \"recursive\"=true is equivalent to \"infinity\"",
        );
        let mut form = div()
            .id("svn-checkout-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(field_label(&theme, i18n_catalog(cx, "Checkout:")))
            .child(
                div()
                    .id("svn-checkout-url")
                    .child(Label::new(SharedString::from(url)).text_color(theme.ink_secondary())),
            )
            .child(field_label(&theme, i18n_catalog(cx, "Destination:")));
        let mut list = div().id("svn-checkout-targets").flex().flex_col().gap(px(IslandsTheme::SPACING.half));
        for target in targets {
            let selected = picked.as_ref() == Some(&target);
            let row = target.clone();
            let row_id = row.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("svn-checkout-target-{}", row_id.replace('/', "_"))))
                    .role(Role::ListBoxOption)
                    .aria_selected(selected)
                    .tab_index(0)
                    .h(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(selected, |s| s.bg(theme.palette.bg_stripe_hover))
                    .when(!selected, |s| s.hover(|s| s.bg(theme.palette.bg_stripe_hover)))
                    .child(Label::new(SharedString::from(row.clone())))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.checkout_target = Some(row.clone());
                        cx.notify();
                    })),
            );
        }
        form = form
            .child(
                div()
                    .id("svn-checkout-destination")
                    .flex()
                    .flex_row()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(div().id("svn-checkout-target-list").flex_1().child(list))
                    .child(
                        div()
                            .id("svn-checkout-browse")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(i18n_catalog(cx, "Checkout Directory"))
                            .h(px(super::super::ROW_HEIGHT))
                            .px(px(IslandsTheme::SPACING.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .child(Label::new(SharedString::from("…")))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.checkout_choose_dir(window, cx);
                            })),
                    ),
            )
            .child(field_label(&theme, i18n_catalog(cx, "Update/Switch to revision:")))
            .child(
                div()
                    .id("svn-checkout-revision-head")
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.half))
                    .child(
                        div()
                            .id("svn-checkout-revision-head-radio")
                            .role(Role::RadioButton)
                            .aria_selected(!specified)
                            .tab_index(0)
                            .flex()
                            .items_center()
                            .gap(px(IslandsTheme::SPACING.half))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(!specified, |s| s.bg(theme.palette.bg_stripe_hover))
                            .child(Label::new(SharedString::from("HEAD")))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.checkout_specified = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("svn-checkout-revision-specified")
                            .role(Role::RadioButton)
                            .aria_selected(specified)
                            .tab_index(0)
                            .flex()
                            .items_center()
                            .gap(px(IslandsTheme::SPACING.half))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(specified, |s| s.bg(theme.palette.bg_stripe_hover))
                            .child(Label::new(SharedString::from(i18n_catalog(cx, "Specified"))))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.checkout_specified = true;
                                cx.notify();
                            })),
                    )
                    .child(Input::new(&revision).h(px(28.)).w(px(160.)).aria_label(i18n_catalog(cx, "Revision")))
                    // Choose Revision (svnCheckout.tsx:757-762): the
                    // history button opens the chooser on the checkout URL.
                    .child(
                        div()
                            .id("svn-checkout-choose-revision")
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(i18n_catalog(cx, "Choose Revision"))
                            .h(px(28.))
                            .w(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(!specified, |s| s.opacity(0.4))
                            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                if this.checkout_specified {
                                    this.open_choose_revision(cx);
                                }
                            }))
                            .child(Label::new(SharedString::from("≡"))),
                    ),
            );
        form.child(
            div()
                .id("svn-checkout-depth")
                .flex()
                .flex_col()
                .gap(px(IslandsTheme::SPACING.half))
                // The label's title tooltip (svnCheckout.tsx:772-781): what
                // the old "recursive" checkbox mapped to.
                .tooltip(move |_, cx| cx.new(|_| gpui_kit::component::tooltip::Tooltip::new(tip_depth.clone())).into())
                .child(field_label(&theme, i18n_catalog(cx, "Depth:")))
                .child(Select::new(&depth).line_height(px(IslandsTheme::TYPOGRAPHY.fs_ui * 1.5))),
        )
        .child(self.check(
            "svn-checkout-externals",
            "Include externals locations",
            self.checkout_externals,
            cx,
            |this| {
                this.checkout_externals = !this.checkout_externals;
            },
        ))
        .children(self.error_row(cx))
        .child(self.buttons("svn-checkout-submit", "Check Out", cx, Self::submit_checkout))
    }

    /// The Switch form (svnPanels.tsx SvnSwitchUrlDialog).
    fn switch_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let url = self.url_input.clone();
        let revision = self.revision_input.clone();
        let depth = self.depth_select.clone();
        let theme = self.theme.clone();
        div()
            .id("svn-switch-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(self.field("svn-switch-url", "To URL", &url, cx))
            .child(self.field("svn-switch-revision", "Revision", &revision, cx))
            .child(
                div()
                    .id("svn-switch-depth")
                    .flex()
                    .flex_col()
                    .gap(px(IslandsTheme::SPACING.half))
                    .child(field_label(&theme, i18n_catalog(cx, "Depth")))
                    .child(Select::new(&depth).line_height(px(IslandsTheme::TYPOGRAPHY.fs_ui * 1.5))),
            )
            .child(self.check("svn-switch-ancestry", "Ignore ancestry", self.ignore_ancestry, cx, |this| {
                this.ignore_ancestry = !this.ignore_ancestry;
            }))
            .children(self.error_row(cx))
            .child(self.buttons("svn-switch-submit", "Switch", cx, Self::submit_switch))
    }

    /// The Compare form (svnPanels.tsx SvnCompareWithBranchDialog) with
    /// its results list.
    fn compare_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let url = self.url_input.clone();
        let results = self.compare_results.clone();
        let mut list = div().id("svn-compare-results").flex().flex_col();
        for entry in &results {
            list = list.child(
                div()
                    .id(SharedString::from(format!("svn-compare-{}", entry.path.replace('/', "_"))))
                    .h(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(
                        Label::new(SharedString::from(status_badge(&entry.item, &entry.props)))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.accent()),
                    )
                    .child(
                        Label::new(SharedString::from(entry.path.clone()))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink()),
                    ),
            );
        }
        div()
            .id("svn-compare-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(self.field("svn-compare-url", "Target URL", &url, cx))
            .when(!results.is_empty(), |this| this.child(list))
            .children(self.error_row(cx))
            .child(self.buttons("svn-compare-submit", "Compare", cx, Self::submit_compare))
    }

    /// The Configure Branches form (svnPanels.tsx
    /// SvnConfigureBranchesDialog).
    fn branches_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.theme.clone();
        let trunk = self.branches_trunk.clone();
        let new_location = self.branches_new.clone();
        let locations = self.branches_locations.clone();
        let mut list = div().id("svn-branches-locations").flex().flex_col().gap(px(IslandsTheme::SPACING.half));
        for (index, location) in locations.iter().enumerate() {
            list = list.child(
                div()
                    .id(SharedString::from(format!("svn-branch-location-{index}")))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.half))
                    .child(
                        Label::new(SharedString::from(location.clone()))
                            .font_family(IslandsTheme::TYPOGRAPHY.font_mono)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("svn-branch-remove-{index}")))
                            .role(Role::Button)
                            .tab_index(0)
                            .aria_label(i18n_catalog(cx, "Remove Location"))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink_faint())
                            .hover(|s| s.text_color(theme.ink()))
                            .child(Label::new(SharedString::from(i18n_catalog(cx, "Remove Location"))))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.branches_locations.remove(index);
                                cx.notify();
                            })),
                    ),
            );
        }
        div()
            .id("svn-branches-form")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.one_half))
            .child(self.field("svn-branches-trunk", "Trunk URL", &trunk, cx))
            .child(field_label(&theme, i18n_catalog(cx, "Branch Locations")))
            .child(list)
            .child(self.field("svn-branches-new", "New branch location URL", &new_location, cx))
            .child(
                div()
                    .id("svn-branches-add")
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(i18n_catalog(cx, "Add"))
                    .h(px(super::super::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(IslandsTheme::SPACING.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                    .text_color(theme.ink())
                    .child(Label::new(SharedString::from(i18n_catalog(cx, "Add"))))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let location = this.input_text(&this.branches_new, cx);
                        let clean = normalize_url(&location);
                        if !clean.is_empty() && !this.branches_locations.contains(&clean) {
                            this.branches_locations.push(clean);
                        }
                        cx.notify();
                    })),
            )
            .children(self.error_row(cx))
            .child(self.buttons("svn-branches-submit", "Save", cx, Self::submit_configure_branches))
    }
}

/// The last path segment of a repository URL (the tree row's label).
fn url_label(url: &str) -> String {
    url.rsplit('/').next().unwrap_or(url).to_string()
}

/// The compare list's status letter (statusBadge, svnPanels.tsx:120-133).
fn status_badge(item: &str, props: &str) -> String {
    match item {
        "added" => "A".into(),
        "deleted" => "D".into(),
        "modified" => "M".into(),
        "replaced" => "R".into(),
        _ => {
            if props != "none" && props != "normal" {
                "P".into()
            } else {
                "•".into()
            }
        }
    }
}

fn empty_note(theme: &IslandsTheme, text: String) -> AnyElement {
    div()
        .id("svn-browser-empty")
        .p(px(IslandsTheme::SPACING.one))
        .child(
            Label::new(SharedString::from(text))
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                .text_color(theme.ink_faint()),
        )
        .into_any_element()
}

fn check_label_text(theme: &IslandsTheme, text: String) -> Label {
    Label::new(text)
        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
        .text_color(theme.ink())
}
