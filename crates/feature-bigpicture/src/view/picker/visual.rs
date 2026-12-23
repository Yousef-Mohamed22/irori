//! Ludic visual card pickers for Big Picture Appearance (`Looks`, `Layout`,
//! `CoverShape`, `Theme`, and `Accent` swatches) rendered in a compact
//! bottom-right translucent drawer so the live Home screen stays visible behind.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, div, rems,
};
use irori_ui::components::{
    bp_accent_swatch, bp_cover_shape_card, bp_layout_card, bp_look_card, bp_theme_card,
};
use irori_ui::i18n::t;

use super::super::editor::{EditorRow, accent_options, cover_shape_label};
use super::super::row_helpers::{bp_muted, bp_title};
use super::super::tab_rail::bp_modal_surface;
use super::super::{BigPictureView, Colors};
use crate::layout::{HomeLayout, Metrics};
use crate::theme::looks::LookPreset;
use crate::theme::store::ThemeRef;
use crate::theme::{CoverShape, gallery};

use super::PickerKind;

/// Whether `kind` uses the ludic visual card drawer instead of a plain text list.
pub(super) fn is_visual_editor_picker(kind: &PickerKind) -> bool {
    matches!(
        kind,
        PickerKind::EditorChoice {
            row: EditorRow::Looks
                | EditorRow::Layout
                | EditorRow::CoverShape
                | EditorRow::Theme
                | EditorRow::Accent,
        }
    )
}

impl BigPictureView {
    pub(super) fn try_render_visual_picker(
        &self,
        state: &super::PickerState,
        c: Colors,
        m: Metrics,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let PickerKind::EditorChoice { row } = state.kind else {
            return None;
        };
        is_visual_editor_picker(&state.kind)
            .then(|| self.render_visual_editor_picker(row, state.ix, c, m, cx))
    }

    /// Render the ludic visual card drawer for Appearance choices so the user
    /// sees miniature wireframes, silhouettes, theme cards, and tactile accent
    /// swatches while Home live-previews behind it.
    pub(super) fn render_visual_editor_picker(
        &self,
        row: EditorRow,
        active_ix: usize,
        c: Colors,
        m: Metrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = row.label();
        let subtitle = match row {
            EditorRow::Looks => Some(t("bigpicture.editor.looks_desc")),
            EditorRow::Layout => Some(t("bigpicture.editor.layout_visual_desc")),
            EditorRow::CoverShape => Some(t("bigpicture.editor.cover_shape_desc")),
            EditorRow::Accent => Some(t("bigpicture.editor.accent_visual_desc")),
            _ => None,
        };
        let kind = PickerKind::EditorChoice { row };
        let cards: Vec<AnyElement> = match row {
            EditorRow::Looks => LookPreset::ALL
                .into_iter()
                .enumerate()
                .map(|(ix, preset)| {
                    let k = kind.clone();
                    bp_look_card(
                        ("bp-vpick-look", ix),
                        preset.layout.id(),
                        preset.label(),
                        preset.description(),
                        (preset.tint_hsla(), preset.accent_hsla()),
                        ix == active_ix,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_picker_selection(k.clone(), ix, window, cx);
                        this.focus.focus(window, cx);
                    }))
                    .into_any_element()
                })
                .collect(),
            EditorRow::Layout => HomeLayout::VISIBLE
                .into_iter()
                .enumerate()
                .map(|(ix, layout)| {
                    let k = kind.clone();
                    bp_layout_card(
                        ("bp-vpick-layout", ix),
                        layout.id(),
                        layout.label(),
                        ix == active_ix,
                        m.compact,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_picker_selection(k.clone(), ix, window, cx);
                        this.focus.focus(window, cx);
                    }))
                    .into_any_element()
                })
                .collect(),
            EditorRow::CoverShape => CoverShape::ALL
                .into_iter()
                .enumerate()
                .map(|(ix, shape)| {
                    let k = kind.clone();
                    bp_cover_shape_card(
                        ("bp-vpick-shape", ix),
                        shape.id(),
                        cover_shape_label(shape),
                        ix == active_ix,
                        m.compact,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_picker_selection(k.clone(), ix, window, cx);
                        this.focus.focus(window, cx);
                    }))
                    .into_any_element()
                })
                .collect(),
            EditorRow::Theme => self
                .look
                .choices()
                .into_iter()
                .enumerate()
                .map(|(ix, choice)| {
                    let k = kind.clone();
                    let theme = self.look.find(&choice);
                    let label = match &choice {
                        ThemeRef::BuiltIn(id) if id == gallery::DEFAULT_ID => {
                            t("bigpicture.editor.scheme_follow_app")
                        }
                        _ => theme
                            .as_ref()
                            .map(|th| SharedString::from(th.name.clone()))
                            .unwrap_or_else(|| SharedString::from(choice.setting())),
                    };
                    let bg = theme
                        .as_ref()
                        .and_then(|th| th.palette.background)
                        .map(|r| r.hsla());
                    let surf = theme
                        .as_ref()
                        .and_then(|th| th.palette.surface)
                        .map(|r| r.hsla());
                    let acc = theme
                        .as_ref()
                        .and_then(|th| th.palette.accent)
                        .map(|r| r.hsla());
                    bp_theme_card(
                        ("bp-vpick-theme", ix),
                        label,
                        bg,
                        surf,
                        acc,
                        ix == active_ix,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_picker_selection(k.clone(), ix, window, cx);
                        this.focus.focus(window, cx);
                    }))
                    .into_any_element()
                })
                .collect(),
            EditorRow::Accent => {
                let mut swatches = Vec::with_capacity(14);
                let k0 = kind.clone();
                swatches.push(
                    bp_accent_swatch("bp-vpick-acc-auto", None, true, active_ix == 0, cx)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.apply_picker_selection(k0.clone(), 0, window, cx);
                            this.focus.focus(window, cx);
                        }))
                        .into_any_element(),
                );
                for (i, rgb_opt) in accent_options().into_iter().enumerate() {
                    let ix = i + 1;
                    let k = kind.clone();
                    swatches.push(
                        bp_accent_swatch(
                            ("bp-vpick-acc", ix),
                            rgb_opt.map(|r| r.hsla()),
                            false,
                            active_ix == ix,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.apply_picker_selection(k.clone(), ix, window, cx);
                            this.focus.focus(window, cx);
                        }))
                        .into_any_element(),
                    );
                }
                swatches
            }
            _ => Vec::new(),
        };

        let bg = bp_modal_surface(c, 0.86, 0.94, cx);
        let drawer = v_flex()
            .id("bp-visual-picker")
            .role(Role::Dialog)
            .aria_label(title.clone())
            .max_w(rems((m.width - 2.0 * m.gutter).min(56.0)))
            .p_5()
            .gap_3p5()
            .rounded_2xl()
            .bg(bg)
            .border_1()
            .border_color(c.border.opacity(0.85))
            .shadow_2xl()
            .child(
                v_flex()
                    .gap_1()
                    .child(bp_title(title, c))
                    .children(subtitle.map(|s| bp_muted(s, c))),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2p5()
                    .flex_wrap()
                    .items_center()
                    .children(cards),
            );

        div()
            .id("bp-visual-picker-wrap")
            .absolute()
            .left_0()
            .right_0()
            .bottom(rems(m.hints + 1.0))
            .px(rems(m.gutter))
            .flex()
            .justify_center()
            .child(drawer)
            .into_any_element()
    }
}
