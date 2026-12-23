//! What Big Picture looks like now: the colours it paints with (the
//! interface theme's, with a Big Picture theme's laid over them and held
//! legible), the theme and layout in use, the user's own themes, and the
//! editor's draft while it is open.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Hsla, Pixels, Rgba, px};
use irori_core::UiPrefs;
use irori_core::big_picture_prefs::BigPicturePrefs;
use irori_ui::style::{ICON_CONTRAST, TEXT_CONTRAST, contrast, legible_towards};

use super::editor::{Editor, apply_appearance_overrides};
use crate::layout::HomeLayout;
use crate::theme::store::{ThemeRef, UserTheme};
use crate::theme::{Corners, CoverShape, Palette, Rgb, ShelfKind, Theme, gallery};

/// Theme colours Big Picture paints with, read once per frame: the
/// interface theme's, with the Big Picture theme's laid over them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Colors {
    pub background: Hsla,
    pub foreground: Hsla,
    pub muted: Hsla,
    pub muted_foreground: Hsla,
    pub ring: Hsla,
    pub border: Hsla,
    pub popover: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub danger: Hsla,
    pub red: Hsla,
    pub green: Hsla,
    pub blue: Hsla,
    pub info: Hsla,
    pub yellow: Hsla,
    pub magenta: Hsla,
    pub radius: Pixels,
    pub radius_lg: Pixels,
}

/// `a` mixed `t` of the way to `b`, opaque.
fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: 1.0,
    }
    .into()
}

/// White on dark colours, black on light ones: where text must move to
/// read on `bg`.
fn away_from(bg: Hsla) -> Hsla {
    if contrast(gpui_kit::white(), bg) >= contrast(gpui_kit::black(), bg) {
        gpui_kit::white()
    } else {
        gpui_kit::black()
    }
}

impl Colors {
    /// The interface theme's colours.
    pub fn base(cx: &App) -> Self {
        let t = cx.theme();
        Self {
            background: t.background,
            foreground: t.foreground,
            muted: t.muted,
            muted_foreground: t.muted_foreground,
            ring: t.ring,
            border: t.border,
            popover: t.popover,
            primary: t.primary,
            primary_foreground: t.primary_foreground,
            danger: t.danger,
            red: t.red,
            green: t.green,
            blue: t.blue,
            info: t.info,
            yellow: t.yellow,
            magenta: t.magenta,
            radius: t.radius,
            radius_lg: t.radius_lg,
        }
    }

    /// Override primary/ring accents from a tinted artwork color,
    /// contrast-clamped against `background` for both dark and light themes.
    pub fn with_auto_accent(mut self, tint: Hsla) -> Self {
        let toward = away_from(self.background);
        let accent = legible_towards(tint, &[self.background], ICON_CONTRAST, toward);
        self.primary = accent;
        self.ring = accent;
        self.primary_foreground = legible_towards(
            away_from(self.primary),
            &[self.primary],
            TEXT_CONTRAST,
            away_from(self.primary),
        );
        self
    }

    /// The interface theme's colours under `theme`.
    pub fn of(cx: &App, theme: &Theme) -> Self {
        Self::base(cx).themed(&theme.palette, theme.covers.corners)
    }

    /// These colours with `palette` laid over them and corners of `corners`.
    /// Text, rings and buttons are held to WCAG contrast on the surfaces
    /// they sit on, so a theme can't make Big Picture unreadable.
    pub fn themed(mut self, palette: &Palette, corners: Corners) -> Self {
        match corners {
            Corners::Sharp => {
                self.radius = px(0.);
                self.radius_lg = px(0.);
            }
            Corners::Rounded => {}
            Corners::Round => {
                self.radius = px(10.);
                self.radius_lg = px(20.);
            }
        }
        if *palette == Palette::default() {
            return self;
        }
        if let Some(bg) = palette.background {
            self.background = bg.hsla();
            let toward = away_from(self.background);
            self.muted = mix(self.background, toward, 0.1);
            self.popover = mix(self.background, toward, 0.06);
            self.border = mix(self.background, toward, 0.2);
        }
        if let Some(surface) = palette.surface {
            self.popover = surface.hsla();
            self.muted = mix(self.popover, away_from(self.popover), 0.06);
        }
        if let Some(fg) = palette.foreground {
            self.foreground = fg.hsla();
        }
        if let Some(accent) = palette.accent {
            self.primary = accent.hsla();
            self.ring = accent.hsla();
        }
        let bg = self.background;
        let surfaces = [self.background, self.popover, self.muted];
        let toward = away_from(bg);
        self.foreground = legible_towards(self.foreground, &surfaces, TEXT_CONTRAST, toward);
        self.muted_foreground = legible_towards(
            mix(self.foreground, bg, 0.35),
            &surfaces,
            TEXT_CONTRAST,
            toward,
        );
        self.ring = legible_towards(self.ring, &[bg], ICON_CONTRAST, toward);
        self.primary_foreground = legible_towards(
            self.primary_foreground,
            &[self.primary],
            TEXT_CONTRAST,
            away_from(self.primary),
        );
        for color in [
            &mut self.danger,
            &mut self.red,
            &mut self.green,
            &mut self.blue,
            &mut self.info,
            &mut self.yellow,
            &mut self.magenta,
        ] {
            *color = legible_towards(*color, &[bg], ICON_CONTRAST, toward);
        }
        self
    }
}

/// The theme and layout in use, the user's own themes, and the editor.
pub(crate) struct Look {
    /// The layout setting.
    pub layout: HomeLayout,
    /// The colour scheme setting.
    pub active: ThemeRef,
    /// Optional accent colour override saved directly in `UiPrefs`.
    pub accent: Option<Rgb>,
    /// Optional background kind override (`"art"`, `"gradient"`, `"solid"`).
    pub backdrop: Option<String>,
    /// Optional enabled Home shelves saved directly in `UiPrefs`.
    pub shelves: Option<Vec<ShelfKind>>,
    /// Optional cover shape override saved in `BigPicturePrefs::cover_shape`.
    pub cover_shape: Option<CoverShape>,
    /// Derive accent color from focused game's artwork (`BigPicturePrefs::auto_accent`).
    pub auto_accent: bool,
    /// Expand focused cover to wide aspect on Shelves (`BigPicturePrefs::expand_focused_cover`).
    pub expand_focused_cover: bool,
    /// Optional custom UI sound pack directory (`BigPicturePrefs::custom_sound_pack`).
    pub custom_sound_pack: Option<String>,
    /// The active theme, resolved with overrides applied.
    pub theme: Theme,
    /// Genuine external `.irori-theme.json` themes read from disk.
    pub user: Vec<UserTheme>,
    pub loaded: bool,
    pub(super) editor: Option<Editor>,
}

fn parse_backdrop_setting(raw: &str) -> Option<String> {
    match raw.trim() {
        "art" | "gradient" | "solid" => Some(raw.trim().to_owned()),
        _ => None,
    }
}

fn parse_shelves_setting(raw: Option<&[String]>) -> Option<Vec<ShelfKind>> {
    let ids = raw?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(kind) = ShelfKind::from_id(id)
            && !out.contains(&kind)
        {
            out.push(kind);
        }
    }
    Some(out)
}

impl Look {
    pub fn from_app(app: &irori_core::AppSettings) -> Self {
        let mut look = Self::new(&app.ui);
        look.follow_big_picture_prefs(&app.big_picture);
        look
    }

    pub fn new(ui: &UiPrefs) -> Self {
        let mut look = Self {
            layout: HomeLayout::default(),
            active: ThemeRef::BuiltIn(gallery::DEFAULT_ID.into()),
            accent: None,
            backdrop: None,
            shelves: None,
            cover_shape: None,
            auto_accent: false,
            expand_focused_cover: false,
            custom_sound_pack: None,
            theme: Theme::default(),
            user: Vec::new(),
            loaded: false,
            editor: None,
        };
        look.follow_settings(ui);
        look
    }

    /// The theme to draw: the editor's draft while it is open.
    pub fn theme(&self) -> &Theme {
        match &self.editor {
            Some(editor) => &editor.draft,
            None => &self.theme,
        }
    }

    /// The layout to draw: the editor's while it is open.
    pub fn layout(&self) -> HomeLayout {
        match &self.editor {
            Some(editor) => editor.layout,
            None => self.layout,
        }
    }

    /// Take up changed settings. Returns whether anything changed.
    pub fn follow_settings(&mut self, ui: &UiPrefs) -> bool {
        let layout = HomeLayout::from_setting(&ui.big_picture_layout);
        let active = ThemeRef::parse(&ui.big_picture_theme);
        let accent = Rgb::parse(&ui.big_picture_accent);
        let backdrop = parse_backdrop_setting(&ui.big_picture_backdrop);
        let shelves = parse_shelves_setting(ui.big_picture_shelves.as_deref());
        if layout == self.layout
            && active == self.active
            && accent == self.accent
            && backdrop == self.backdrop
            && shelves == self.shelves
        {
            return false;
        }
        self.layout = layout;
        self.active = active;
        self.accent = accent;
        self.backdrop = backdrop;
        self.shelves = shelves;
        self.resolve();
        true
    }

    /// Take up changed UI and Big Picture settings. Returns whether anything changed.
    pub fn follow_app(&mut self, app: &irori_core::AppSettings) -> bool {
        let a = self.follow_settings(&app.ui);
        let b = self.follow_big_picture_prefs(&app.big_picture);
        a || b
    }

    /// Whether dynamic artwork accent is currently active.
    pub fn auto_accent(&self) -> bool {
        match &self.editor {
            Some(editor) => editor.auto_accent,
            None => self.auto_accent,
        }
    }

    /// Whether `Expand focused cover` in Shelves is currently active.
    pub fn expand_focused_cover(&self) -> bool {
        match &self.editor {
            Some(editor) => editor.expand_focused_cover,
            None => self.expand_focused_cover,
        }
    }

    /// Take up changed `BigPicturePrefs` appearance overrides.
    pub fn follow_big_picture_prefs(&mut self, bp: &BigPicturePrefs) -> bool {
        let shape = bp.cover_shape.as_deref().and_then(CoverShape::from_id);
        let sound_pack = bp
            .custom_sound_pack
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if shape == self.cover_shape
            && bp.auto_accent == self.auto_accent
            && bp.expand_focused_cover == self.expand_focused_cover
            && sound_pack == self.custom_sound_pack
        {
            return false;
        }
        self.cover_shape = shape;
        self.auto_accent = bp.auto_accent;
        self.expand_focused_cover = bp.expand_focused_cover;
        self.custom_sound_pack = sound_pack;
        self.resolve();
        true
    }

    /// Find the active colour scheme and layer direct `UiPrefs` overrides on
    /// top; falls back to Irori's own while user themes load or if missing.
    pub fn resolve(&mut self) {
        let base = self
            .find(&self.active)
            .unwrap_or_else(|| gallery::all()[0].theme.clone());
        let mut theme = apply_appearance_overrides(
            base,
            self.accent,
            self.backdrop.as_deref(),
            self.shelves.as_deref(),
        );
        if let Some(shape) = self.cover_shape {
            theme.covers.shape = shape;
        }
        self.theme = theme;
    }

    pub fn find(&self, r: &ThemeRef) -> Option<Theme> {
        match r {
            ThemeRef::BuiltIn(id) => gallery::get(id).map(|b| b.theme.clone()),
            ThemeRef::User(id) => self
                .user
                .iter()
                .find(|u| &u.id == id)
                .map(|u| u.theme.clone()),
        }
    }

    /// Every theme to choose from: the gallery, then the user's.
    pub fn choices(&self) -> Vec<ThemeRef> {
        gallery::all()
            .iter()
            .map(|b| ThemeRef::BuiltIn(b.id.into()))
            .chain(self.user.iter().map(|u| ThemeRef::User(u.id.clone())))
            .collect()
    }
}

/// How [`super::BigPictureView::game_info`] draws a game's title block.
#[derive(Debug, Clone, Copy)]
pub(super) struct InfoStyle {
    /// Size of the title's text, in rem.
    pub(crate) title: f32,
    /// Height of the logo in its place, in rem; 0 for none.
    pub(crate) logo: f32,
    /// Lines of description; 0 for none.
    pub(crate) lines: usize,
    pub(crate) centered: bool,
    /// Widest the title may be, in rem.
    pub(crate) max_w: f32,
}

/// Normalize game logo height and max width for consistent perceived visual
/// area across stacked crests (~1.4:1), medium wordmarks (~2.6:1), and
/// ultra-wide banners (~5.0:1).
pub(super) fn logo_box_size(base_h: f32, max_w: f32, aspect: Option<f32>) -> (f32, f32) {
    let w_over_h = aspect
        .filter(|&a| a.is_finite() && a > 0.0)
        .map_or(2.6, |a| (1.0 / a).clamp(0.9, 6.0));
    let target_area = base_h * (base_h * 2.5);
    let h = (target_area / w_over_h)
        .sqrt()
        .clamp(base_h * 0.72, base_h * 1.38);
    let w = max_w.min(base_h * 3.8);
    (h, w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Rgb;

    fn dark() -> Colors {
        let gray = |l: f32| Hsla {
            h: 0.0,
            s: 0.0,
            l,
            a: 1.0,
        };
        Colors {
            background: gray(0.08),
            foreground: gray(0.95),
            muted: gray(0.15),
            muted_foreground: gray(0.7),
            ring: gray(0.8),
            border: gray(0.2),
            popover: gray(0.12),
            primary: gray(0.9),
            primary_foreground: gray(0.1),
            danger: gray(0.6),
            red: gray(0.6),
            green: gray(0.6),
            blue: gray(0.6),
            info: gray(0.6),
            yellow: gray(0.6),
            magenta: gray(0.6),
            radius: px(6.),
            radius_lg: px(10.),
        }
    }

    #[test]
    fn no_palette_keeps_the_interface_colours() {
        assert_eq!(dark().themed(&Palette::default(), Corners::Rounded), dark());
        let sharp = dark().themed(&Palette::default(), Corners::Sharp);
        assert_eq!(sharp.radius_lg, px(0.));
    }

    #[test]
    fn themed_text_stays_legible_whatever_the_palette() {
        let palettes = [
            // Dark text on a dark background.
            Palette {
                background: Some(Rgb([10, 10, 20])),
                foreground: Some(Rgb([40, 40, 50])),
                accent: Some(Rgb([20, 20, 60])),
                surface: None,
            },
            // A light theme over a dark interface theme.
            Palette {
                background: Some(Rgb([243, 237, 226])),
                foreground: None,
                accent: Some(Rgb([255, 230, 0])),
                surface: Some(Rgb([251, 248, 242])),
            },
            Palette {
                accent: Some(Rgb([255, 255, 255])),
                ..Default::default()
            },
        ];
        for palette in palettes {
            let c = dark().themed(&palette, Corners::Rounded);
            for surface in [c.background, c.popover, c.muted] {
                assert!(contrast(c.foreground, surface) >= TEXT_CONTRAST - 0.01);
                assert!(contrast(c.muted_foreground, surface) >= TEXT_CONTRAST - 0.01);
            }
            assert!(contrast(c.ring, c.background) >= ICON_CONTRAST - 0.01);
            assert!(contrast(c.primary_foreground, c.primary) >= TEXT_CONTRAST - 0.01);
            assert!(contrast(c.green, c.background) >= ICON_CONTRAST - 0.01);
        }
    }

    #[test]
    fn auto_accent_clamps_contrast_on_dark_and_light_surfaces() {
        let light_base = dark().themed(
            &Palette {
                background: Some(Rgb([246, 244, 240])),
                foreground: Some(Rgb([24, 24, 28])),
                accent: None,
                surface: Some(Rgb([255, 255, 255])),
            },
            Corners::Rounded,
        );
        for base in [dark(), light_base] {
            for rgb in [[0, 0, 0], [255, 255, 255], [255, 240, 20], [35, 110, 240]] {
                let c = base.with_auto_accent(Rgb(rgb).hsla());
                assert!(contrast(c.ring, c.background) >= ICON_CONTRAST - 0.01);
                assert!(contrast(c.primary_foreground, c.primary) >= TEXT_CONTRAST - 0.01);
            }
        }
    }

    #[test]
    fn logo_box_size_balances_compact_medium_and_wide_logos() {
        let base_h = 5.2;
        let (compact_h, compact_w) = logo_box_size(base_h, 40.0, Some(1.0 / 1.45));
        let (medium_h, _) = logo_box_size(base_h, 40.0, Some(1.0 / 2.8));
        let (wide_h, wide_w) = logo_box_size(base_h, 40.0, Some(1.0 / 5.0));
        assert!(compact_h > medium_h && medium_h > wide_h);
        assert!(compact_h > 6.5 && compact_h <= base_h * 1.38 + 1e-4);
        assert!(wide_h >= base_h * 0.72 - 1e-4 && wide_h < 4.0);
        assert!(wide_w <= base_h * 3.8 + 1e-4 && compact_w <= base_h * 3.8 + 1e-4);
        let (_, narrow_cap) = logo_box_size(base_h, 14.0, Some(1.0 / 5.0));
        assert_eq!(narrow_cap, 14.0);
    }
}
