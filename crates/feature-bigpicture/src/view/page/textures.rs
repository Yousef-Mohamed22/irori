//! Big Picture `Game Page -> Options -> Texture packs` tab: controller-first
//! `archive.org` HD texture pack discovery, cancellable downloads with 2x
//! disk-space validation, local folder/archive install, and 1-click removal.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, Context, SharedString, Task, Window};
use irori_core::GameId;
use irori_core::process::CancellationToken;
use irori_services::emu_textures::{
    RemoteTexturePack, TextureInstallProgress, TexturePackStatus, TextureStage,
};
use irori_ui::i18n::{t, t_args};

use super::options::{ControlDisplay, OptionItem, RowView};
use crate::view::BigPictureView;
use crate::view::file_picker::FilePickerTarget;

fn format_mb(bytes: u64) -> SharedString {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * MB;
    if bytes as f64 >= GB {
        format!("{:.2} GB", bytes as f64 / GB).into()
    } else if bytes >= 1024 * 1024 {
        format!("{:.0} MB", bytes as f64 / MB).into()
    } else {
        format!("{} KB", (bytes / 1024).max(1)).into()
    }
}

const PROGRESS_NOTIFY_STEP_BYTES: u64 = 512 * 1024;

fn stage_code(stage: TextureStage) -> u8 {
    match stage {
        TextureStage::CheckingSpace => 0,
        TextureStage::Downloading => 1,
        TextureStage::Verifying => 2,
        TextureStage::Extracting => 3,
        TextureStage::EnablingIni => 4,
    }
}

/// Per-game loaded HD texture pack state cached on [`BigPictureView`].
#[derive(Default)]
pub(crate) struct BpTexturesState {
    pub(crate) game_id: Option<GameId>,
    pub(crate) loading: bool,
    pub(crate) busy_cancel: Option<CancellationToken>,
    pub(crate) progress: Option<TextureInstallProgress>,
    pub(crate) _progress_task: Option<Task<()>>,
    pub(crate) confirm_remove: bool,
    pub(crate) removing: bool,
    pub(crate) data: Option<TexturePackStatus>,
    pub(crate) error: Option<SharedString>,
}

impl BigPictureView {
    pub(crate) fn ensure_bp_textures_loaded(&mut self, id: GameId, cx: &mut Context<Self>) {
        if self.bp_textures.game_id.as_ref() == Some(&id)
            && (self.bp_textures.loading || self.bp_textures.data.is_some())
        {
            return;
        }
        self.reload_bp_textures(id, true, cx);
    }

    pub(crate) fn reload_bp_textures(
        &mut self,
        id: GameId,
        fetch_remote: bool,
        cx: &mut Context<Self>,
    ) {
        self.bp_textures.game_id = Some(id.clone());
        self.bp_textures.loading = true;
        self.bp_textures.confirm_remove = false;
        self.bp_textures.error = None;
        let b = irori_ui::backend(cx);
        let task = irori_ui::run(cx, async move {
            b.list_emu_texture_packs(&id, fetch_remote).await
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            this.update(cx, |this, cx| {
                this.bp_textures.loading = false;
                match res {
                    Ok(st) => {
                        this.bp_textures.data = Some(st);
                        this.bp_textures.error = None;
                    }
                    Err(e) => {
                        this.bp_textures.error = Some(format!("{e:#}").into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn bp_textures_items(&self, id: &GameId, cx: &App) -> Vec<OptionItem> {
        if !irori_ui::backend(cx).supports_emu_textures(id) {
            return Vec::new();
        }
        let mut items = Vec::new();
        if self.bp_textures.busy_cancel.is_some() {
            items.push(OptionItem::TextureCancel);
        }
        items.push(OptionItem::TextureRefresh);
        items.push(OptionItem::TextureInstallLocal);
        if let Some(st) = self
            .bp_textures
            .data
            .as_ref()
            .filter(|_| self.bp_textures.game_id.as_ref() == Some(id))
        {
            if st.installed.is_some() {
                items.push(OptionItem::TextureRemove);
            }
            for pack in &st.available {
                items.push(OptionItem::TextureInstallRemote(pack.id.clone()));
            }
        }
        items
    }

    pub(super) fn describe_texture_item(&self, item: &OptionItem) -> Option<RowView> {
        match item {
            OptionItem::TextureCancel => {
                let sub = self
                    .bp_textures
                    .progress
                    .and_then(|p| p.total.filter(|t| *t > 0).map(|t| (p.downloaded, t)))
                    .map(|(dl, tot)| {
                        SharedString::from(format!("{} / {}", format_mb(dl), format_mb(tot)))
                    });
                Some(RowView::new(
                    IconName::X,
                    t("bigpicture.textures.cancel"),
                    sub,
                    ControlDisplay::Action {
                        danger: true,
                        busy: false,
                        badge: None,
                    },
                ))
            }
            OptionItem::TextureRefresh => {
                let count = self
                    .bp_textures
                    .data
                    .as_ref()
                    .map(|d| d.available.len())
                    .unwrap_or(0);
                let sub = if self.bp_textures.loading {
                    t("bigpicture.textures.loading")
                } else if let Some(err) = self.bp_textures.error.clone() {
                    err
                } else if count == 1 {
                    t("bigpicture.textures.available_count_one")
                } else {
                    t_args(
                        "bigpicture.textures.available_count",
                        &[("count", count.to_string().as_str())],
                    )
                };
                Some(RowView::new(
                    IconName::RefreshCw,
                    t("bigpicture.textures.search_online"),
                    Some(sub),
                    ControlDisplay::Action {
                        danger: false,
                        busy: self.bp_textures.loading,
                        badge: None,
                    },
                ))
            }
            OptionItem::TextureInstallLocal => Some(RowView::new(
                IconName::FolderOpen,
                t("bigpicture.textures.install_local"),
                Some(t("bigpicture.textures.install_local_desc")),
                ControlDisplay::Action {
                    danger: false,
                    busy: self.bp_textures.busy_cancel.is_some(),
                    badge: None,
                },
            )),
            OptionItem::TextureRemove => {
                let inst = self.bp_textures.data.as_ref()?.installed.as_ref()?;
                let size = format_mb(inst.size_bytes);
                let (title, sub, badge) = if self.bp_textures.confirm_remove {
                    (
                        t("bigpicture.textures.confirm_remove"),
                        t_args(
                            "bigpicture.textures.confirm_remove_desc",
                            &[("name", inst.name.as_str()), ("size", size.as_str())],
                        ),
                        (t("bigpicture.textures.confirm_badge"), false),
                    )
                } else {
                    (
                        t("bigpicture.textures.remove"),
                        SharedString::from(format!("{} · {size}", inst.name)),
                        (t("bigpicture.textures.installed_badge"), true),
                    )
                };
                Some(RowView::new(
                    IconName::Trash,
                    title,
                    Some(sub),
                    ControlDisplay::Action {
                        danger: true,
                        busy: self.bp_textures.removing,
                        badge: Some(badge),
                    },
                ))
            }
            OptionItem::TextureInstallRemote(pack_id) => {
                let pack = self
                    .bp_textures
                    .data
                    .as_ref()?
                    .available
                    .iter()
                    .find(|p| p.id == *pack_id)?;
                let sub = if pack.size_bytes > 0 {
                    SharedString::from(format!("{} · {}", format_mb(pack.size_bytes), pack.source))
                } else {
                    SharedString::from(pack.source.clone())
                };
                Some(RowView::new(
                    IconName::Download,
                    SharedString::from(pack.name.clone()),
                    Some(sub),
                    ControlDisplay::Action {
                        danger: false,
                        busy: self.bp_textures.busy_cancel.is_some(),
                        badge: Some((t("bigpicture.textures.install_action"), false)),
                    },
                ))
            }
            _ => None,
        }
    }

    pub(crate) fn activate_texture_item(
        &mut self,
        item: &OptionItem,
        id: GameId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match item {
            OptionItem::TextureCancel => {
                self.bp_textures.confirm_remove = false;
                if let Some(cancel) = self.bp_textures.busy_cancel.as_ref() {
                    cancel.cancel();
                }
                cx.notify();
                true
            }
            OptionItem::TextureRefresh => {
                self.bp_textures.confirm_remove = false;
                self.reload_bp_textures(id, true, cx);
                true
            }
            OptionItem::TextureInstallLocal => {
                self.bp_textures.confirm_remove = false;
                let home = irori_core::paths::expand_home("~");
                self.open_file_picker(
                    t("bigpicture.textures.install_local"),
                    home,
                    FilePickerTarget::TexturePack(id),
                    cx,
                );
                true
            }
            OptionItem::TextureRemove => {
                if !self.bp_textures.confirm_remove {
                    self.bp_textures.confirm_remove = true;
                    self.emit_cue(crate::nav_sound::Cue::Toggle, cx);
                    cx.notify();
                } else {
                    self.bp_textures.confirm_remove = false;
                    self.remove_bp_texture_pack(id, window, cx);
                }
                true
            }
            OptionItem::TextureInstallRemote(pack_id) => {
                self.bp_textures.confirm_remove = false;
                let pack = self
                    .bp_textures
                    .data
                    .as_ref()
                    .and_then(|d| d.available.iter().find(|p| p.id == *pack_id))
                    .cloned();
                if let Some(pack) = pack {
                    self.install_bp_remote_texture_pack(id, pack, window, cx);
                }
                true
            }
            _ => false,
        }
    }

    pub(crate) fn install_bp_local_texture_pack(
        &mut self,
        id: GameId,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.bp_textures.busy_cancel.is_some() {
            return;
        }
        let cancel = CancellationToken::new();
        self.bp_textures.busy_cancel = Some(cancel.clone());
        cx.notify();
        let b = irori_ui::backend(cx);
        let task = irori_ui::run(cx, async move {
            b.install_local_texture_pack(&id, path, cancel).await
        });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            this.update_in(cx, |this, window, cx| {
                this.bp_textures.busy_cancel = None;
                match res {
                    Ok(st) => {
                        this.bp_textures.data = Some(st);
                        window.push_notification(
                            Notification::success(t("bigpicture.textures.installed_ok")),
                            cx,
                        );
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
    }

    fn install_bp_remote_texture_pack(
        &mut self,
        id: GameId,
        pack: RemoteTexturePack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.bp_textures.busy_cancel.is_some() {
            return;
        }
        let cancel = CancellationToken::new();
        self.bp_textures.busy_cancel = Some(cancel.clone());
        let initial = Some(TextureInstallProgress {
            stage: TextureStage::CheckingSpace,
            downloaded: 0,
            total: (pack.size_bytes > 0).then_some(pack.size_bytes),
        });
        self.bp_textures.progress = initial;
        let (tx, mut rx) = tokio::sync::watch::channel(initial);
        let last_stage = AtomicU8::new(stage_code(TextureStage::CheckingSpace));
        let last_bytes = AtomicU64::new(0);
        let on_progress: Arc<dyn Fn(TextureInstallProgress) + Send + Sync> = Arc::new(move |p| {
            let sc = stage_code(p.stage);
            let prev_stage = last_stage.load(Ordering::Relaxed);
            let prev_bytes = last_bytes.load(Ordering::Relaxed);
            let done = p.total.is_some_and(|t| t > 0 && p.downloaded >= t);
            if sc != prev_stage
                || done
                || p.downloaded.saturating_sub(prev_bytes) >= PROGRESS_NOTIFY_STEP_BYTES
            {
                last_stage.store(sc, Ordering::Relaxed);
                last_bytes.store(p.downloaded, Ordering::Relaxed);
                tx.send_modify(|slot| *slot = Some(p));
            }
        });
        self.bp_textures._progress_task = Some(cx.spawn(async move |this, cx| {
            while rx.changed().await.is_ok() {
                let snap = *rx.borrow_and_update();
                if this
                    .update(cx, |this, cx| {
                        this.bp_textures.progress = snap;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        cx.notify();
        let b = irori_ui::backend(cx);
        let task = irori_ui::run(cx, async move {
            b.install_remote_texture_pack(&id, pack, cancel, on_progress)
                .await
        });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            this.update_in(cx, |this, window, cx| {
                this.bp_textures.busy_cancel = None;
                this.bp_textures._progress_task = None;
                this.bp_textures.progress = None;
                match res {
                    Ok(st) => {
                        this.bp_textures.data = Some(st);
                        window.push_notification(
                            Notification::success(t("bigpicture.textures.installed_ok")),
                            cx,
                        );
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
    }

    fn remove_bp_texture_pack(&mut self, id: GameId, window: &mut Window, cx: &mut Context<Self>) {
        if self.bp_textures.removing || self.bp_textures.busy_cancel.is_some() {
            return;
        }
        self.bp_textures.removing = true;
        cx.notify();
        let b = irori_ui::backend(cx);
        let task = irori_ui::run(cx, async move { b.remove_emu_texture_pack(&id).await });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            this.update_in(cx, |this, window, cx| {
                this.bp_textures.removing = false;
                match res {
                    Ok(st) => {
                        this.bp_textures.data = Some(st);
                        window.push_notification(
                            Notification::success(t("bigpicture.textures.removed_ok")),
                            cx,
                        );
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
    }
}
