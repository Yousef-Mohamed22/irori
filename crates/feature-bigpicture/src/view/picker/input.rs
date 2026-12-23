//! Controller input handling and selection application for `Overlay::Picker`.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{Context, Window};
use irori_core::controller_prefs::{DEFAULT_GAME_PROFILE_ID, GAME_PROFILE_OFF, GameRemapPreset};
use irori_core::{GameId, HudVsync};
use irori_services::PlayStatus;
use irori_ui::i18n::{t, t_args};

use super::super::perf_studio::fps_cap_options;
use super::super::{BigPictureView, Colors, PageView};
use crate::gamepad::GamepadInput;

use super::*;

impl BigPictureView {
    pub(crate) fn picker_input(
        &mut self,
        input: GamepadInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = self.picker.as_ref().map(|p| p.kind.clone()) else {
            self.close_picker(cx);
            return;
        };
        if let PickerKind::Slider { row } = kind {
            let (min, max) = row.bounds();
            let cur = self
                .picker
                .as_ref()
                .and_then(|p| p.slider.as_ref())
                .map_or(min, |s| s.value);
            match input {
                GamepadInput::Left
                | GamepadInput::Right
                | GamepadInput::PrevPage
                | GamepadInput::NextPage => {
                    let delta: i32 = match input {
                        GamepadInput::Left => -5,
                        GamepadInput::Right => 5,
                        GamepadInput::PrevPage => -1,
                        _ => 1,
                    };
                    let next = (cur as i32 + delta).clamp(min as i32, max as i32) as u32;
                    self.set_slider_value(next, window, cx);
                }
                GamepadInput::Confirm | GamepadInput::Alt => self.close_picker(cx),
                GamepadInput::Back | GamepadInput::Menu => self.cancel_slider_picker(cx),
                _ => {}
            }
            cx.notify();
            return;
        }
        if let PickerKind::RestoreConfirm { id, backup_ix } = kind {
            let choice = self.picker.as_ref().map_or(0, |p| p.ix).min(1);
            match input {
                GamepadInput::Left
                | GamepadInput::Right
                | GamepadInput::Up
                | GamepadInput::Down => {
                    if let Some(p) = self.picker.as_mut() {
                        p.ix = 1 - choice;
                    }
                }
                GamepadInput::Confirm | GamepadInput::Alt if choice == 1 => {
                    self.confirm_ludusavi_restore(id, backup_ix, window, cx);
                }
                GamepadInput::Confirm
                | GamepadInput::Alt
                | GamepadInput::Back
                | GamepadInput::Menu => self.return_to_restore_list(id, backup_ix, cx),
                _ => {}
            }
            cx.notify();
            return;
        }

        let len = match &kind {
            PickerKind::SwitchRunningGame { .. } => 3,
            _ => self.picker_options(&kind, Colors::base(cx), cx).len(),
        };
        let last = len.saturating_sub(1);
        let visual_row = match kind {
            PickerKind::EditorChoice { row } if super::visual::is_visual_editor_picker(&kind) => {
                Some(row)
            }
            _ => None,
        };
        if visual_row == Some(crate::view::editor::EditorRow::Accent) {
            self.handle_accent_picker_input(input, last, window, cx);
            cx.notify();
            return;
        }
        match input {
            GamepadInput::Up | GamepadInput::Down | GamepadInput::Left | GamepadInput::Right
                if visual_row.is_some()
                    || matches!(input, GamepadInput::Up | GamepadInput::Down) =>
            {
                let cols = visual_row
                    .map(|row| super::visual::visual_picker_cols(row, self.metrics(window)))
                    .unwrap_or(1)
                    .max(1);
                let mut next_ix = None;
                if let Some(p) = self.picker.as_mut() {
                    let prev = p.ix;
                    p.ix = if visual_row.is_some() {
                        match input {
                            GamepadInput::Left => prev.saturating_sub(1),
                            GamepadInput::Right => (prev + 1).min(last),
                            GamepadInput::Up => prev.checked_sub(cols).unwrap_or(prev),
                            GamepadInput::Down => {
                                if prev + cols <= last {
                                    prev + cols
                                } else if prev / cols < last / cols {
                                    last
                                } else {
                                    prev
                                }
                            }
                            _ => prev,
                        }
                    } else if matches!(input, GamepadInput::Up | GamepadInput::Left) {
                        prev.saturating_sub(1)
                    } else {
                        (prev + 1).min(last)
                    };
                    p.scroll.scroll_to_item(p.ix);
                    if p.ix != prev {
                        next_ix = Some(p.ix);
                    }
                }
                if let (Some(row), Some(ix)) = (visual_row, next_ix) {
                    self.editor_preview_choice(row, ix, cx);
                }
            }
            GamepadInput::Confirm | GamepadInput::Alt => {
                let ix = self.picker.as_ref().map_or(0, |p| p.ix).min(last);
                self.apply_picker_selection(kind, ix, window, cx);
            }
            GamepadInput::Back | GamepadInput::Menu => {
                if visual_row.is_some() {
                    self.cancel_visual_picker(cx);
                } else {
                    self.close_picker(cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn cancel_visual_picker(&mut self, cx: &mut Context<Self>) {
        let snap = self
            .picker
            .as_mut()
            .and_then(|p| p.editor_snapshot.take().map(|s| (s, p.editor_history_len)));
        if let Some((snap, base_len)) = snap
            && let Some(ed) = &mut self.look.editor
        {
            ed.history.truncate(base_len);
            ed.apply_snapshot(snap);
            self.refresh(cx);
        }
        self.close_picker(cx);
    }

    pub(super) fn commit_visual_picker_history(&mut self) {
        let Some((snap, base_len)) = self
            .picker
            .as_mut()
            .and_then(|p| p.editor_snapshot.take().map(|s| (s, p.editor_history_len)))
        else {
            return;
        };
        if let Some(ed) = &mut self.look.editor {
            ed.history.truncate(base_len);
            if ed.snapshot() != snap {
                ed.history.push(snap);
                ed.undone.clear();
            }
        }
    }

    fn handle_accent_picker_input(
        &mut self,
        input: GamepadInput,
        last: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on_hue = self.picker.as_ref().is_some_and(|p| p.accent_hue_focus);
        if on_hue {
            let deg = self.picker.as_ref().map_or(24, |p| p.accent_hue_deg);
            match input {
                GamepadInput::Up => {
                    if let Some(p) = self.picker.as_mut() {
                        p.accent_hue_focus = false;
                    }
                }
                GamepadInput::Left
                | GamepadInput::Right
                | GamepadInput::PrevPage
                | GamepadInput::NextPage => {
                    let delta: i32 = match input {
                        GamepadInput::Left => -5,
                        GamepadInput::Right => 5,
                        GamepadInput::PrevPage => -1,
                        _ => 1,
                    };
                    let next = (deg as i32 + delta).rem_euclid(360) as u16;
                    self.editor_apply_accent_hue(next, cx);
                }
                GamepadInput::Confirm | GamepadInput::Alt => {
                    self.editor_apply_accent_hue(deg, cx);
                    self.commit_visual_picker_history();
                    self.emit_cue(crate::nav_sound::Cue::Toggle, cx);
                    self.close_picker(cx);
                }
                GamepadInput::Back | GamepadInput::Menu => self.cancel_visual_picker(cx),
                _ => {}
            }
            return;
        }
        match input {
            GamepadInput::Left | GamepadInput::Right => {
                let mut next_ix = None;
                if let Some(p) = self.picker.as_mut() {
                    let prev = p.ix;
                    p.ix = if input == GamepadInput::Left {
                        prev.saturating_sub(1)
                    } else {
                        (prev + 1).min(last)
                    };
                    if p.ix != prev {
                        next_ix = Some(p.ix);
                    }
                }
                if let Some(ix) = next_ix {
                    if let Some(Some(rgb)) = ix
                        .checked_sub(1)
                        .and_then(|i| crate::view::editor::accent_options().get(i).copied())
                        && let Some(p) = self.picker.as_mut()
                    {
                        p.accent_hue_deg = crate::view::editor::hue_from_rgb(rgb);
                    }
                    self.editor_preview_choice(crate::view::editor::EditorRow::Accent, ix, cx);
                }
            }
            GamepadInput::Down => {
                let deg = self.picker.as_ref().map_or(24, |p| p.accent_hue_deg);
                if let Some(p) = self.picker.as_mut() {
                    p.accent_hue_focus = true;
                }
                self.editor_apply_accent_hue(deg, cx);
            }
            GamepadInput::Confirm | GamepadInput::Alt => {
                let ix = self.picker.as_ref().map_or(0, |p| p.ix).min(last);
                self.apply_picker_selection(
                    PickerKind::EditorChoice {
                        row: crate::view::editor::EditorRow::Accent,
                    },
                    ix,
                    window,
                    cx,
                );
            }
            GamepadInput::Back | GamepadInput::Menu => self.cancel_visual_picker(cx),
            _ => {}
        }
    }

    pub(super) fn return_to_restore_list(
        &mut self,
        id: GameId,
        backup_ix: usize,
        cx: &mut Context<Self>,
    ) {
        self.replace_picker(PickerKind::RestoreList { id }, backup_ix, false, cx);
    }

    pub(crate) fn apply_picker_selection(
        &mut self,
        kind: PickerKind,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.emit_cue(crate::nav_sound::Cue::Toggle, cx);
        match kind {
            PickerKind::PlayStatus { id } => {
                let next = ix
                    .checked_sub(1)
                    .and_then(|i| PlayStatus::ALL.get(i).copied());
                irori_ui::play_status::set(&id, next, cx);
            }
            PickerKind::CompatTool { id } => {
                let chosen = ix
                    .checked_sub(1)
                    .and_then(|i| self.picker_wine_builds(&id).get(i).cloned())
                    .unwrap_or_default();
                self.mutate_page_game_settings(id, move |gs| gs.wine_version = chosen, cx);
            }
            PickerKind::SyncMethod { id } => {
                if let Some(&method) = SyncMethod::ALL.get(ix) {
                    self.mutate_page_game_settings(id, move |gs| method.apply(gs), cx);
                }
            }
            PickerKind::FpsLimit { .. } => {
                let cur = self.perf_snapshot(cx).hud_profile.fps_limit;
                if let Some(&cap) = fps_cap_options(cur).get(ix) {
                    self.set_unified_fps_limit(cap, cx);
                }
            }
            PickerKind::Vsync { .. } => {
                if let Some(&vsync) = HudVsync::ALL.get(ix) {
                    self.mutate_hud_profile(false, None, move |p| p.vsync = vsync, false, cx);
                }
            }
            PickerKind::SaveInterval { id } => {
                if let Some(&mins) = SAVE_INTERVALS.get(ix) {
                    self.mutate_page_game_settings(id, move |gs| gs.ludusavi_interval = mins, cx);
                }
            }
            PickerKind::GameControllerProfile { id } => {
                let next = match ix {
                    0 => String::new(),
                    1 => GAME_PROFILE_OFF.to_owned(),
                    2 => DEFAULT_GAME_PROFILE_ID.to_owned(),
                    other => {
                        let profiles = &irori_ui::models(cx)
                            .settings
                            .read(cx)
                            .app
                            .controller
                            .game_profiles;
                        let Some(p) = profiles.get(other.saturating_sub(3)) else {
                            self.close_picker(cx);
                            return;
                        };
                        p.id.clone()
                    }
                };
                self.mutate_page_game_settings(id, move |gs| gs.controller_profile = next, cx);
            }
            PickerKind::ControllerPreset { id } => {
                if let Some(&preset) = GameRemapPreset::ALL.get(ix) {
                    self.create_and_assign_controller_preset(id, preset, cx);
                }
            }
            PickerKind::VirtualXboxPad { id } => {
                let next = match ix {
                    1 => Some(true),
                    2 => Some(false),
                    _ => None,
                };
                self.mutate_page_game_settings(id, move |gs| gs.virtual_xbox_pad = next, cx);
            }
            PickerKind::ScControllerProfile { id } => {
                let next = ix.checked_sub(1).and_then(|i| {
                    self.page
                        .as_ref()
                        .filter(|p| p.id == id)
                        .and_then(|p| p.extras.sc_controller.profiles.get(i).cloned())
                });
                self.mutate_page_game_settings(id, move |gs| gs.sc_controller_profile = next, cx);
            }
            PickerKind::RestoreList { id } => {
                if self.picker_backups(&id).get(ix).is_some() {
                    self.replace_picker(
                        PickerKind::RestoreConfirm { id, backup_ix: ix },
                        0,
                        false,
                        cx,
                    );
                    return;
                }
            }
            PickerKind::RestoreConfirm { .. } | PickerKind::Slider { .. } => return,
            PickerKind::PerfChoice { row } => self.perf_studio_set_choice(row, ix, cx),
            PickerKind::QuickChoice { row } => self.apply_quick_choice(row, ix, window, cx),
            PickerKind::EditorChoice { row } => {
                self.editor_apply_choice(row, ix, cx);
                if row == EditorRow::HomeShelves {
                    return;
                }
                self.commit_visual_picker_history();
            }
            PickerKind::InstallChoice { row } => self.apply_install_choice(row, ix, cx),
            PickerKind::ShaderPackAction { pack } => {
                self.close_picker(cx);
                if ix == 1 {
                    self.uninstall_perf_shader_pack(pack, cx);
                } else {
                    self.install_perf_shader_pack(pack, cx);
                }
                return;
            }
            PickerKind::OptiscalerAction => {
                let enabled = self
                    .perf_studio
                    .as_ref()
                    .is_some_and(|s| s.optiscaler_enabled == Some(true));
                self.close_picker(cx);
                match ix {
                    0 => self.toggle_perf_optiscaler_enabled(!enabled, cx),
                    1 => self.install_perf_optiscaler(true, cx),
                    2 => self.remove_perf_optiscaler(cx),
                    _ => {}
                }
                return;
            }
            PickerKind::OptiscalerOverwrite { .. } => {
                self.close_picker(cx);
                if ix == 1 {
                    self.install_perf_optiscaler(true, cx);
                }
                return;
            }
            PickerKind::SteamApplyConfirm { exit_after } => {
                self.close_picker(cx);
                if exit_after {
                    if ix == 0 {
                        self.trigger_perf_steam_apply(true, cx);
                    }
                    if matches!(ix, 0 | 1)
                        && let Some(page) = self.page.as_mut()
                    {
                        page.view = PageView::Hero;
                    }
                } else if ix == 1 {
                    self.trigger_perf_steam_apply(true, cx);
                }
                return;
            }
            PickerKind::SwitchRunningGame {
                running,
                next,
                platform,
                vanilla,
                with_log,
            } => {
                self.close_picker(cx);
                match ix {
                    1 => self.switch_running_game_and_launch(
                        running, next, platform, vanilla, with_log, window, cx,
                    ),
                    2 => self.resume_running_game(running, window, cx),
                    _ => {}
                }
                return;
            }
        }
        self.close_picker(cx);
    }

    fn create_and_assign_controller_preset(
        &mut self,
        id: GameId,
        preset: GameRemapPreset,
        cx: &mut Context<Self>,
    ) {
        let pads: Vec<(String, irori_core::controller_prefs::SdlControllerProfile)> =
            crate::gamepad::model(cx)
                .map(|m| {
                    m.read(cx)
                        .controllers()
                        .iter()
                        .map(|pad| (pad.identity().profile_key(), pad.sdl_profile()))
                        .collect()
                })
                .unwrap_or_default();
        let keys: Vec<String> = pads.iter().map(|(k, _)| k.clone()).collect();
        let name = preset.default_name().to_owned();

        let mut preview = irori_ui::models(cx)
            .settings
            .read(cx)
            .app
            .controller
            .clone();
        for (k, sdl) in &pads {
            preview
                .sdl_profiles
                .entry(k.clone())
                .or_insert_with(|| sdl.clone());
        }
        let created_id = preview.create_game_profile_with_preset(&name, &keys, preset);

        let mut effective = self.effective_game_settings(&id, cx);
        effective.controller_profile = created_id;
        if let Some(st) = self.perf_studio.as_mut()
            && st.scope.game_id() == Some(&id)
        {
            st.game_settings = Some(effective.clone());
        }

        let b = irori_ui::backend(cx);
        let save_id = id;
        irori_ui::run(cx, async move {
            let mut synced = None;
            b.settings.update_app(|app| {
                let prev_active = app.controller.active_game_profile.clone();
                for (k, sdl) in pads {
                    app.controller.sdl_profiles.entry(k).or_insert(sdl);
                }
                let actual_id = app
                    .controller
                    .create_game_profile_with_preset(&name, &keys, preset);
                app.controller.active_game_profile = prev_active;
                effective.controller_profile = actual_id;
                synced = Some(app.controller.clone());
            });
            if let Some(prefs) = synced {
                b.sync_controller_profiles(&prefs);
            }
            b.settings.set_game(&save_id, &effective);
            Ok::<_, anyhow::Error>(())
        })
        .detach();
        self.recompute_steam_sync_status(cx);
        cx.notify();
    }

    pub(super) fn confirm_ludusavi_restore(
        &mut self,
        id: GameId,
        backup_ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(backup) = self.picker_backups(&id).get(backup_ix).cloned() else {
            self.close_picker(cx);
            return;
        };
        let title = self.game_title_or_id(&id);
        self.close_picker(cx);
        if let Some(page) = self.page.as_mut() {
            page.ludusavi_busy = true;
        }
        window.push_notification(
            Notification::info(t("bigpicture.options.restore_started")).title(title.clone()),
            cx,
        );
        let b = irori_ui::backend(cx);
        let (target_id, backup_id) = (id.clone(), backup.id.clone());
        let task = irori_ui::run(cx, async move {
            let res = b.restore_saves(&target_id, &backup_id, false).await;
            let refreshed = b.ludusavi_backups(&target_id).await.ok();
            Ok::<_, anyhow::Error>((res, refreshed))
        });
        let ui_task = cx.spawn_in(window, async move |this, cx| {
            let Ok((res, refreshed)) = task.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(page) = this.page.as_mut()
                    && page.id == id
                {
                    page.ludusavi_busy = false;
                    if let Some(backups) = refreshed {
                        page.extras.ludusavi_backups = Some(backups);
                    }
                }
                let notif = match res {
                    Ok(done) => {
                        let size = irori_core::util::format_bytes(done.bytes);
                        Notification::success(t_args(
                            "bigpicture.options.restore_done",
                            &[("files", &done.files.to_string()), ("size", &size)],
                        ))
                    }
                    Err(err) => Notification::warning(t_args(
                        "bigpicture.options.restore_failed",
                        &[("error", &format!("{err:#}"))],
                    )),
                };
                window.push_notification(notif.title(title), cx);
                cx.notify();
            });
        });
        if let Some(page) = self.page.as_mut() {
            page._ludusavi_task = Some(ui_task);
        }
    }
}
