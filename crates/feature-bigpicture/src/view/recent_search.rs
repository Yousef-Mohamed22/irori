//! Recent search history persistence and 1-click chip strip for Big Picture
//! Home and Library searches.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, StyledExt as _, h_flex};
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use irori_ui::i18n::t;

use super::row_helpers::bp_h_box;
use super::{BigPictureView, Colors};

impl BigPictureView {
    /// Persist a non-empty Big Picture search query into `BigPicturePrefs::recent_searches`.
    pub(super) fn record_recent_search(&self, query: &str, cx: &App) {
        let trimmed = query.trim();
        if trimmed.chars().count() < 2 {
            return;
        }
        let owned = trimmed.to_owned();
        let b = irori_ui::backend(cx);
        irori_ui::state::run_infallible(cx, async move {
            b.settings.update_app(|s| {
                s.big_picture.record_recent_search(&owned);
            });
        })
        .detach();
    }

    pub(super) fn clear_recent_searches(&self, cx: &App) {
        let b = irori_ui::backend(cx);
        irori_ui::state::run_infallible(cx, async move {
            b.settings.update_app(|s| {
                s.big_picture.recent_searches.clear();
            });
        })
        .detach();
    }

    pub(super) fn apply_recent_search_term(
        &mut self,
        for_home: bool,
        term: String,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        if for_home {
            self.home_search
                .input
                .update(cx, |s, cx| s.set_value(term, window, cx));
            self.sync_home_search(cx);
        } else {
            self.library
                .search
                .update(cx, |s, cx| s.set_value(term, window, cx));
            self.refresh(cx);
        }
        self.after_focus_change(cx);
    }

    /// Render 1-click recent search chips + `Clear` when a search field is empty.
    pub(super) fn render_recent_search_chips(
        &self,
        for_home: bool,
        focused_ix: Option<usize>,
        c: Colors,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let recents = irori_ui::models(cx)
            .settings
            .read(cx)
            .app
            .big_picture
            .recent_searches
            .clone();
        if recents.is_empty() {
            return None;
        }
        let clear_ix = recents.len();
        let chip_els = recents.into_iter().enumerate().map(|(ix, term)| {
            let term_click = term.clone();
            let focused = focused_ix == Some(ix);
            let id = SharedString::from(format!(
                "bp-recent-{}-{ix}",
                if for_home { "home" } else { "lib" }
            ));
            let (bg, bd, fg, ic_fg) = if focused {
                (
                    c.primary,
                    c.ring,
                    c.primary_foreground,
                    c.primary_foreground,
                )
            } else {
                (
                    c.foreground.opacity(0.08),
                    c.border.opacity(0.5),
                    c.foreground.opacity(0.88),
                    c.muted_foreground,
                )
            };
            bp_h_box(99.0, bg, bd)
                .id(id)
                .role(Role::Button)
                .aria_selected(focused)
                .px_3()
                .py_1()
                .gap_1p5()
                .text_xs()
                .font_semibold()
                .text_color(fg)
                .cursor_pointer()
                .hover(|s| {
                    s.bg(c.primary.opacity(0.22))
                        .border_color(c.primary.opacity(0.55))
                })
                .child(Icon::new(IconName::Clock).xsmall().text_color(ic_fg))
                .child(SharedString::from(term))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.apply_recent_search_term(for_home, term_click.clone(), window, cx);
                }))
        });
        let clear_focused = focused_ix == Some(clear_ix);
        let (clr_bg, clr_bd, clr_fg) = if clear_focused {
            (c.primary, c.ring, c.primary_foreground)
        } else {
            (
                c.foreground.opacity(0.04),
                c.border.opacity(0.4),
                c.muted_foreground,
            )
        };
        let clear_btn = bp_h_box(99.0, clr_bg, clr_bd)
            .id(SharedString::from(if for_home {
                "bp-recent-clear-home"
            } else {
                "bp-recent-clear-lib"
            }))
            .role(Role::Button)
            .aria_selected(clear_focused)
            .px_2p5()
            .py_1()
            .text_xs()
            .font_semibold()
            .text_color(clr_fg)
            .cursor_pointer()
            .hover(|s| s.bg(c.foreground.opacity(0.12)).text_color(c.foreground))
            .child(t("bigpicture.osk.clear"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.clear_recent_searches(cx);
                cx.notify();
            }));
        Some(
            h_flex()
                .w_full()
                .gap_1p5()
                .items_center()
                .flex_wrap()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(c.muted_foreground)
                        .child(t("bigpicture.search.recent")),
                )
                .children(chip_els)
                .child(clear_btn)
                .into_any_element(),
        )
    }
}
