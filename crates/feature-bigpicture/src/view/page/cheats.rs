//! Big Picture `Game Page -> Options -> Cheats & Patches` tab: controller-first
//! 1-click toggles for 60 FPS patches, widescreen patches, and native emulator
//! cheats with RetroAchievements compatibility badges and 1-click official
//! patch updates for PCSX2 / RPCS3.

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, Context, SharedString, Window};
use irori_core::GameId;
use irori_services::emu_cheats::{CheatCategory, CheatListResult, RaCompatibility};
use irori_ui::i18n::{t, t_args};

use super::options::{ControlDisplay, OptionItem, RowView};
use crate::view::BigPictureView;

/// Filter cycled in Big Picture's Cheats & Patches Options tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum BpCheatFilter {
    #[default]
    All,
    Fps60,
    Widescreen,
    Patches,
    Cheats,
}

impl BpCheatFilter {
    const ALL: [Self; 5] = [
        Self::All,
        Self::Fps60,
        Self::Widescreen,
        Self::Patches,
        Self::Cheats,
    ];

    pub(crate) fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&x| x == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub(crate) fn matches(self, cat: CheatCategory) -> bool {
        match self {
            Self::All => true,
            Self::Fps60 => cat == CheatCategory::Fps60,
            Self::Widescreen => cat == CheatCategory::Widescreen,
            Self::Patches => cat == CheatCategory::Patch,
            Self::Cheats => cat == CheatCategory::Cheat,
        }
    }

    pub(crate) fn label(self) -> SharedString {
        t(match self {
            Self::All => "bigpicture.cheats.filter_all",
            Self::Fps60 => "bigpicture.cheats.filter_fps60",
            Self::Widescreen => "bigpicture.cheats.filter_widescreen",
            Self::Patches => "bigpicture.cheats.filter_patches",
            Self::Cheats => "bigpicture.cheats.filter_cheats",
        })
    }
}

/// Per-game loaded cheats state cached on [`BigPictureView`].
#[derive(Default)]
pub(crate) struct BpCheatsState {
    pub(crate) game_id: Option<GameId>,
    pub(crate) loading: bool,
    pub(crate) updating_official: bool,
    pub(crate) toggling: Option<String>,
    pub(crate) filter: BpCheatFilter,
    pub(crate) data: Option<CheatListResult>,
    pub(crate) error: Option<SharedString>,
}

impl BigPictureView {
    pub(crate) fn ensure_bp_cheats_loaded(&mut self, id: GameId, cx: &mut Context<Self>) {
        if self.bp_cheats.game_id.as_ref() == Some(&id)
            && (self.bp_cheats.loading || self.bp_cheats.data.is_some())
        {
            return;
        }
        self.reload_bp_cheats(id, cx);
    }

    pub(crate) fn reload_bp_cheats(&mut self, id: GameId, cx: &mut Context<Self>) {
        self.bp_cheats.game_id = Some(id.clone());
        self.bp_cheats.loading = true;
        self.bp_cheats.error = None;
        let b = irori_ui::backend(cx);
        let task = irori_ui::run(cx, async move { b.list_emu_cheats(&id).await });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            this.update(cx, |this, cx| {
                this.bp_cheats.loading = false;
                match res {
                    Ok(list) => {
                        this.bp_cheats.data = Some(list);
                        this.bp_cheats.error = None;
                    }
                    Err(e) => {
                        this.bp_cheats.error = Some(format!("{e:#}").into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn bp_cheats_items(&self, id: &GameId, cx: &App) -> Vec<OptionItem> {
        if !irori_ui::backend(cx).supports_emu_cheats(id) {
            return Vec::new();
        }
        let mut items = vec![OptionItem::CheatFilter];
        if let Some(list) = self
            .bp_cheats
            .data
            .as_ref()
            .filter(|_| self.bp_cheats.game_id.as_ref() == Some(id))
        {
            if list.can_update_official {
                items.push(OptionItem::CheatUpdateOfficial);
            }
            for entry in &list.entries {
                if self.bp_cheats.filter.matches(entry.category) {
                    items.push(OptionItem::CheatToggle(entry.id.clone()));
                }
            }
        }
        items
    }

    pub(super) fn describe_cheat_item(&self, item: &OptionItem) -> Option<RowView> {
        match item {
            OptionItem::CheatFilter => {
                let total = self
                    .bp_cheats
                    .data
                    .as_ref()
                    .map(|d| d.entries.len())
                    .unwrap_or(0);
                let visible = self
                    .bp_cheats
                    .data
                    .as_ref()
                    .map(|d| {
                        d.entries
                            .iter()
                            .filter(|e| self.bp_cheats.filter.matches(e.category))
                            .count()
                    })
                    .unwrap_or(0);
                let can_update = self
                    .bp_cheats
                    .data
                    .as_ref()
                    .is_some_and(|d| d.can_update_official);
                let sub = if self.bp_cheats.loading {
                    t("bigpicture.cheats.loading")
                } else if let Some(err) = self.bp_cheats.error.clone() {
                    err
                } else if total == 0 {
                    t(if can_update {
                        "bigpicture.cheats.empty_official_hint"
                    } else {
                        "bigpicture.cheats.empty_hint"
                    })
                } else if self.bp_cheats.filter != BpCheatFilter::All {
                    t_args(
                        "bigpicture.cheats.filtered_count_desc",
                        &[
                            ("visible", visible.to_string().as_str()),
                            ("total", total.to_string().as_str()),
                        ],
                    )
                } else if total == 1 {
                    t("bigpicture.cheats.count_desc_one")
                } else {
                    t_args(
                        "bigpicture.cheats.count_desc",
                        &[("count", total.to_string().as_str())],
                    )
                };
                Some(RowView::new(
                    IconName::SlidersHorizontal,
                    t("bigpicture.cheats.filter_row"),
                    Some(sub),
                    ControlDisplay::Picker {
                        label: self.bp_cheats.filter.label(),
                        fill: None,
                    },
                ))
            }
            OptionItem::CheatUpdateOfficial => Some(RowView::new(
                IconName::Download,
                t("bigpicture.cheats.update_official"),
                Some(t("bigpicture.cheats.update_official_desc")),
                ControlDisplay::Action {
                    danger: false,
                    busy: self.bp_cheats.updating_official,
                    badge: None,
                },
            )),
            OptionItem::CheatToggle(cheat_id) => {
                let entry = self
                    .bp_cheats
                    .data
                    .as_ref()?
                    .entries
                    .iter()
                    .find(|e| e.id == *cheat_id)?;
                let mut parts: Vec<SharedString> = Vec::new();
                match entry.category {
                    CheatCategory::Fps60 => parts.push(t("bigpicture.cheats.filter_fps60")),
                    CheatCategory::Widescreen => {
                        parts.push(t("bigpicture.cheats.filter_widescreen"))
                    }
                    CheatCategory::Patch => parts.push(t("bigpicture.cheats.filter_patches")),
                    CheatCategory::Cheat => {}
                }
                match entry.ra_compat {
                    RaCompatibility::Compatible => parts.push(t("bigpicture.cheats.ra_compatible")),
                    RaCompatibility::DisablesHardcore => {
                        parts.push(t("bigpicture.cheats.ra_disables_hardcore"))
                    }
                    RaCompatibility::Unknown => {}
                }
                if let Some(grp) = &entry.group {
                    parts.push(SharedString::from(grp.clone()));
                }
                let subtitle = (!parts.is_empty()).then(|| SharedString::from(parts.join(" · ")));
                Some(RowView::new(
                    match entry.category {
                        CheatCategory::Fps60 => IconName::Zap,
                        CheatCategory::Widescreen => IconName::Maximize2,
                        _ => IconName::Sparkles,
                    },
                    SharedString::from(entry.name.clone()),
                    subtitle,
                    ControlDisplay::Switch(entry.enabled),
                ))
            }
            _ => None,
        }
    }

    pub(crate) fn activate_cheat_item(
        &mut self,
        item: &OptionItem,
        id: GameId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match item {
            OptionItem::CheatFilter => {
                self.bp_cheats.filter = self.bp_cheats.filter.next();
                self.emit_cue(crate::nav_sound::Cue::Toggle, cx);
                cx.notify();
                true
            }
            OptionItem::CheatUpdateOfficial => {
                if self.bp_cheats.updating_official {
                    return true;
                }
                self.bp_cheats.updating_official = true;
                cx.notify();
                let b = irori_ui::backend(cx);
                let reload_id = id.clone();
                let task =
                    irori_ui::run(cx, async move { b.update_official_emu_patches(&id).await });
                cx.spawn_in(window, async move |this, cx| {
                    let res = task.await;
                    this.update_in(cx, |this, window, cx| {
                        this.bp_cheats.updating_official = false;
                        match res {
                            Ok(report) => {
                                let kb = (report.bytes / 1024).max(1).to_string();
                                window.push_notification(
                                    Notification::success(t_args(
                                        "bigpicture.cheats.updated_official",
                                        &[("kb", kb.as_str())],
                                    )),
                                    cx,
                                );
                                this.reload_bp_cheats(reload_id, cx);
                            }
                            Err(e) => {
                                window.push_notification(Notification::error(format!("{e:#}")), cx);
                            }
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
                true
            }
            OptionItem::CheatToggle(cheat_id) => {
                if self.bp_cheats.toggling.is_some() {
                    return true;
                }
                let next_on = self
                    .bp_cheats
                    .data
                    .as_ref()
                    .and_then(|d| d.entries.iter().find(|e| e.id == *cheat_id))
                    .map(|e| !e.enabled)
                    .unwrap_or(true);
                self.bp_cheats.toggling = Some(cheat_id.clone());
                self.emit_cue(crate::nav_sound::Cue::Toggle, cx);
                cx.notify();
                let b = irori_ui::backend(cx);
                let cid = cheat_id.clone();
                let task = irori_ui::run(
                    cx,
                    async move { b.toggle_emu_cheat(&id, cid, next_on).await },
                );
                cx.spawn_in(window, async move |this, cx| {
                    let res = task.await;
                    this.update_in(cx, |this, window, cx| {
                        this.bp_cheats.toggling = None;
                        match res {
                            Ok(list) => this.bp_cheats.data = Some(list),
                            Err(e) => {
                                window.push_notification(Notification::error(format!("{e:#}")), cx);
                            }
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
                true
            }
            _ => false,
        }
    }
}
