//! GPUI `ArtStore` scheduling for alpha-trimmed game logos (`-logo-{width}.png`)
//! with cached-only fast-path lookups during focus-settle delays and persisted
//! trimmed aspect ratios for equal-visual-area sizing.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use gpui_kit::{Context, SharedString};
use irori_core::Paths;

use super::cache::BurstGuard;
use super::scheduler::{ArtPriority, ArtScheduler, JobKey};
use super::{Art, ArtStore, DECODES, aspect_of, bucket, digest, original};
use crate::state::backend;

#[derive(Default)]
pub(super) struct LogoCache {
    pub(super) ready: HashMap<(SharedString, u32), Arc<Path>>,
    pub(super) pending: HashSet<(SharedString, u32)>,
    pub(super) failed: HashSet<(SharedString, u32)>,
    pub(super) aspects: HashMap<SharedString, Option<f32>>,
    pub(super) aspect_pending: HashSet<SharedString>,
}

impl LogoCache {
    pub(super) fn clear_volatile(&mut self) {
        self.ready.clear();
        self.ready.shrink_to_fit();
        self.failed.clear();
        self.failed.shrink_to_fit();
        self.aspects.clear();
        self.aspects.shrink_to_fit();
    }

    pub(super) fn forget(&mut self, urls: &HashSet<String>) {
        let known = |url: &SharedString| urls.contains(url.as_ref());
        self.ready.retain(|k, _| !known(&k.0));
        self.failed.retain(|k| !known(&k.0));
        self.aspects.retain(|k, _| !known(k));
    }

    pub(super) fn retry_failed(&mut self) -> bool {
        if self.failed.is_empty() {
            return false;
        }
        self.failed.clear();
        true
    }

    pub(super) fn clear_memory(&mut self) {
        self.ready.clear();
        self.failed.clear();
        self.aspects.clear();
    }
}

pub(crate) fn logo_thumb_path(url: &str, width: u32) -> PathBuf {
    Paths::get()
        .images_dir()
        .join("thumbs")
        .join(format!("{}-logo-{width}.png", digest(url)))
}

pub(super) fn logo_aspect_key(url: &str) -> String {
    format!("logo:{}", digest(url))
}

async fn produce_logo(
    url: &str,
    width: u32,
    out: PathBuf,
    scheduler: ArtScheduler,
    job_id: u64,
) -> Result<(PathBuf, Option<f32>)> {
    let source = original(url, &scheduler, job_id).await?;
    let _decode = DECODES.clone().acquire_owned().await?;
    irori_core::task::spawn_blocking(move || {
        let (w, h) = irori_services::art_cache::physical::write_trimmed_logo(&source, width, &out)?;
        Ok((out, aspect_of(w, h)))
    })
    .await?
}

impl ArtStore {
    /// Resolve an alpha-trimmed game logo at `width` physical pixels.
    ///
    /// When `allow_fetch` is `false` (during `HERO_DELAY` fast scrolling),
    /// returns `Art::Ready` immediately if already cached in memory or on disk,
    /// and `Art::Loading` otherwise without starting a network download.
    pub fn get_logo(
        &mut self,
        url: &str,
        width: u32,
        allow_fetch: bool,
        cx: &mut Context<Self>,
    ) -> Art {
        if url.is_empty() {
            return Art::Missing;
        }
        let width = bucket(width);
        let url_key = SharedString::from(url.to_string());
        let key = (url_key.clone(), width);
        if let Some(p) = self.logo.ready.get(&key) {
            return Art::Ready(p.clone());
        }
        if self.logo.failed.contains(&key) {
            return Art::Missing;
        }
        if self.logo.pending.contains(&key) {
            return Art::Loading;
        }
        let thumb = logo_thumb_path(url, width);
        if thumb.is_file() {
            irori_services::art_cache::note_used(&digest(url));
            let p: Arc<Path> = thumb.into();
            self.logo.ready.insert(key, p.clone());
            self.ensure_logo_aspect(&url_key, &p, cx);
            return Art::Ready(p);
        }
        if !allow_fetch {
            return Art::Loading;
        }
        irori_services::art_cache::note_used(&digest(url));
        self.logo.pending.insert(key.clone());
        let scheduler = self.scheduler.clone();
        let job_id = scheduler.register(JobKey::Ambient, ArtPriority::Visible, 0);
        let url_owned = url.to_string();
        let job = backend(cx).spawn(async move {
            let res = produce_logo(&url_owned, width, thumb, scheduler.clone(), job_id).await;
            scheduler.complete_without_download(job_id);
            res
        });
        let burst = BurstGuard::enter();
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(anyhow::Error::from).and_then(|r| r);
            this.update(cx, |store, cx| {
                store.logo.pending.remove(&key);
                let flush_now = store.pending.is_empty()
                    && store.cover_pending.is_empty()
                    && store.physical_pending.is_empty()
                    && store.logo.pending.is_empty();
                match result {
                    Ok((path, aspect)) => {
                        store.record_logo_aspect(&key.0, aspect, cx);
                        store.logo.ready.insert(key, path.into());
                    }
                    Err(e) => {
                        tracing::debug!("logo {}: {e:#}", key.0);
                        store.logo.failed.insert(key);
                    }
                }
                store.notify_batched(flush_now, cx);
                burst.finish(cx);
            })
            .ok();
        })
        .detach();
        Art::Loading
    }

    /// Non-blocking lookup of a trimmed logo's `height / width` aspect ratio.
    pub fn logo_aspect(&self, url: &str) -> Option<f32> {
        if url.is_empty() {
            return None;
        }
        if let Some(known) = self.logo.aspects.get(url).copied() {
            return known;
        }
        self.aspects_by_digest.get(&logo_aspect_key(url)).copied()
    }

    fn record_logo_aspect(
        &mut self,
        url: &SharedString,
        aspect: Option<f32>,
        cx: &mut Context<Self>,
    ) {
        self.logo.aspects.insert(url.clone(), aspect);
        if let Some(a) = aspect {
            let key = logo_aspect_key(url);
            let changed = self
                .aspects_by_digest
                .get(&key)
                .is_none_or(|prev| (*prev - a).abs() > 1e-4);
            if changed {
                self.aspects_by_digest.insert(key, a);
                self.schedule_aspect_save(cx);
            }
        }
    }

    fn ensure_logo_aspect(
        &mut self,
        url: &SharedString,
        thumb: &Arc<Path>,
        cx: &mut Context<Self>,
    ) {
        if self.logo.aspects.contains_key(url)
            || self.aspects_by_digest.contains_key(&logo_aspect_key(url))
            || !self.logo.aspect_pending.insert(url.clone())
        {
            return;
        }
        let path = thumb.clone();
        let job = backend(cx).spawn_blocking(move || image::image_dimensions(&path).ok());
        let url = url.clone();
        cx.spawn(async move |this, cx| {
            let size = job.await.ok().flatten();
            this.update(cx, |store, cx| {
                store.logo.aspect_pending.remove(&url);
                store.record_logo_aspect(&url, size.and_then(|(w, h)| aspect_of(w, h)), cx);
                store.notify_batched(store.logo.aspect_pending.is_empty(), cx);
            })
            .ok();
        })
        .detach();
    }
}
