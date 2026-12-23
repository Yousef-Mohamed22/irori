//! Service facade for per-game emulation cheats, 60 FPS patches, and
//! widescreen patches across PCSX2, RPCS3, Dolphin, DuckStation, PPSSPP, and
//! RetroArch. Runs filesystem and network work off the UI thread and blocks
//! mutations while the game is actively running.

use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use irori_core::{GameId, Runner};
use irori_engines::cheats::{self, GameCheatContext, is_supported_engine};
use irori_engines::cheevos::Roots;
use irori_engines::{Installation, Origin};

pub use irori_engines::cheats::{
    CheatCategory, CheatEntry, CheatListResult, PatchUpdateReport, RaCompatibility,
};

use crate::Backend;

/// Resolved emulator engine and installation for an emulated game.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedEmuGame {
    pub(crate) engine_id: String,
    pub(crate) install: Installation,
    pub(crate) rom_path: Option<PathBuf>,
    pub(crate) title: String,
    pub(crate) system: Option<String>,
}

impl Backend {
    /// Resolve the effective emulator id (`pcsx2`, `dolphin`, `retroarch`, ...)
    /// for an emulated game without performing I/O.
    pub fn resolved_emu_engine_id(&self, id: &GameId) -> Option<String> {
        if id.runner != Runner::Emulation {
            return None;
        }
        let game = self.game(id)?;
        let gs = self.settings.game(id);
        if !gs.engine.trim().is_empty() {
            return gs
                .engine
                .trim()
                .split(':')
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_lowercase());
        }
        let sys = game.system.as_deref()?;
        let app = self.settings.app();
        if let Some(configured) = app.system_engines.get(sys)
            && !configured.trim().is_empty()
        {
            return configured
                .trim()
                .split(':')
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_lowercase());
        }
        irori_engines::systems::get(sys)
            .and_then(|s| s.engines.first())
            .and_then(|r| r.split(':').next())
            .map(|s| s.to_ascii_lowercase())
    }

    /// True when `id` is an emulated game backed by an emulator supported by
    /// Irori's native cheats & patches manager.
    pub fn supports_emu_cheats(&self, id: &GameId) -> bool {
        self.resolved_emu_engine_id(id)
            .is_some_and(|e| is_supported_engine(&e))
    }

    /// Resolve emulator installation, ROM path, and metadata for `id`.
    pub(crate) async fn resolve_emu_game(&self, id: &GameId) -> Result<ResolvedEmuGame> {
        if id.runner != Runner::Emulation {
            bail!("enhancements are only available for emulated games");
        }
        let game = self.game(id).context("game not found in library")?;
        let gs = self.settings.game(id);
        let statuses = self.engine_statuses().await;
        let engine_id = self
            .resolved_emu_engine_id(id)
            .or_else(|| {
                game.system
                    .as_deref()
                    .and_then(|s| self.system_engine(s, &statuses))
                    .map(|r| r.engine.to_ascii_lowercase())
            })
            .context("could not determine which emulator plays this game")?;

        let status = statuses
            .iter()
            .find(|s| s.manifest.id.eq_ignore_ascii_case(&engine_id));
        let install = status
            .and_then(|s| {
                if !gs.engine_version.trim().is_empty() {
                    s.installations
                        .iter()
                        .find(|i| i.id() == gs.engine_version.trim())
                        .cloned()
                } else {
                    None
                }
                .or_else(|| s.default_installation().cloned())
            })
            .unwrap_or_else(|| Installation {
                engine: engine_id.clone(),
                origin: Origin::System,
                program: PathBuf::from(&engine_id),
                dir: None,
                version: None,
                flatpak: None,
                size: 0,
            });

        let rom_path = game
            .install
            .as_ref()
            .map(|i| PathBuf::from(&i.executable))
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| game.install_path());

        Ok(ResolvedEmuGame {
            engine_id,
            install,
            rom_path,
            title: game.title.clone(),
            system: game.system.clone(),
        })
    }

    pub(crate) fn ensure_emu_not_running(&self, id: &GameId) -> Result<()> {
        if self.playing_for(id).is_some() {
            bail!("close the running game before changing cheats, patches, or texture packs");
        }
        Ok(())
    }

    fn cheat_ctx(resolved: &ResolvedEmuGame) -> GameCheatContext {
        let serial =
            cheats::detect_serial(resolved.rom_path.as_deref(), resolved.system.as_deref());
        GameCheatContext {
            engine_id: resolved.engine_id.clone(),
            rom_path: resolved.rom_path.clone(),
            serial,
            title: resolved.title.clone(),
            system: resolved.system.clone(),
            ra_hardcore: true,
        }
    }

    /// List native cheats and patches for an emulated game.
    pub async fn list_emu_cheats(&self, id: &GameId) -> Result<CheatListResult> {
        let resolved = self.resolve_emu_game(id).await?;
        let ctx = Self::cheat_ctx(&resolved);
        let install = resolved.install;
        tokio::task::spawn_blocking(move || {
            let roots = Roots::current();
            cheats::list_cheats(&ctx, &install, &roots)
        })
        .await
        .context("cheat lookup worker stopped")?
    }

    /// Toggle a single cheat or patch in the emulator's native config file.
    pub async fn toggle_emu_cheat(
        &self,
        id: &GameId,
        cheat_id: String,
        enabled: bool,
    ) -> Result<CheatListResult> {
        self.ensure_emu_not_running(id)?;
        let resolved = self.resolve_emu_game(id).await?;
        let ctx = Self::cheat_ctx(&resolved);
        let install = resolved.install;
        tokio::task::spawn_blocking(move || {
            let roots = Roots::current();
            cheats::toggle_cheat(&ctx, &install, &roots, &cheat_id, enabled)
        })
        .await
        .context("cheat toggle worker stopped")?
    }

    /// Add and enable a custom Gecko code for a Dolphin game.
    pub async fn add_custom_gecko(
        &self,
        id: &GameId,
        name: String,
        code: String,
    ) -> Result<CheatListResult> {
        self.ensure_emu_not_running(id)?;
        let resolved = self.resolve_emu_game(id).await?;
        let ctx = Self::cheat_ctx(&resolved);
        let install = resolved.install;
        tokio::task::spawn_blocking(move || {
            let roots = Roots::current();
            cheats::add_custom_gecko(&ctx, &install, &roots, &name, &code)
        })
        .await
        .context("gecko add worker stopped")?
    }

    /// Update the official patch database for PCSX2 (`patches.zip`) or RPCS3
    /// (`patch.yml`) on demand.
    pub async fn update_official_emu_patches(&self, id: &GameId) -> Result<PatchUpdateReport> {
        self.ensure_emu_not_running(id)?;
        let resolved = self.resolve_emu_game(id).await?;
        let roots = Roots::current();
        let client = irori_core::http::client();
        cheats::update_official_patches(&resolved.engine_id, &resolved.install, &roots, &client)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_engine_check_matches_expected_emulators() {
        for ok in [
            "pcsx2",
            "rpcs3",
            "dolphin",
            "duckstation",
            "ppsspp",
            "retroarch",
        ] {
            assert!(is_supported_engine(ok), "{ok}");
        }
        assert!(!is_supported_engine("scummvm"));
    }
}
