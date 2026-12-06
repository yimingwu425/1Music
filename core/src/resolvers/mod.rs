pub mod client;
pub mod protocol;

use crate::models::{
    Quality, ResolverConfig, ResolverKind, ResolverTestResult, ServerEvent, Track,
};
use crate::resolvers::client::ResolverApiClient;
use crate::resolvers::protocol::make_test_track;
use crate::storage::Storage;
use std::sync::Arc;
use tokio::sync::broadcast;

#[derive(Debug, Clone)]
pub struct ResolvedThirdParty {
    pub url: String,
    pub source_label: String,
    pub quality: Quality,
}

pub struct ResolverManager {
    storage: Arc<Storage>,
    api: ResolverApiClient,
    events: broadcast::Sender<ServerEvent>,
}

impl ResolverManager {
    pub fn new(storage: Arc<Storage>, events: broadcast::Sender<ServerEvent>) -> Arc<Self> {
        Arc::new(Self {
            storage,
            api: ResolverApiClient::new(),
            events,
        })
    }

    pub fn list_configs(&self) -> Vec<ResolverConfig> {
        self.storage.list_resolver_configs()
    }

    pub fn update_config(&self, cfg: ResolverConfig) -> Result<Vec<ResolverConfig>, String> {
        self.storage
            .upsert_resolver_config(&cfg)
            .map_err(|e| e.to_string())?;
        self.api.invalidate_all();
        let _ = self.events.send(ServerEvent::ResolversUpdated);
        Ok(self.list_configs())
    }

    /// Resolve a built-in track through configured HTTP resolvers in MeloX's canonical order:
    /// Meting → CHKSZ → UNM.
    pub async fn resolve(
        &self,
        track: &Track,
        quality: Quality,
        mut on_attempt: impl FnMut(&str),
    ) -> Option<ResolvedThirdParty> {
        let settings = self.storage.get_settings();
        if !settings.third_party_resolvers_enabled || !track.source.is_built_in_online() {
            return None;
        }
        let configs = self.list_configs();
        for kind in ResolverKind::ALL {
            let Some(cfg) = configs.iter().find(|c| c.kind == kind && c.enabled) else {
                continue;
            };
            on_attempt(kind.label());
            if let Some(url) = self.api.resolve(cfg, track, quality).await {
                return Some(ResolvedThirdParty {
                    url,
                    source_label: format!("resolver:{}", kind.label()),
                    quality,
                });
            }
        }
        None
    }

    pub async fn test_config(
        &self,
        cfg: &ResolverConfig,
        song_id: Option<&str>,
        quality: Quality,
    ) -> ResolverTestResult {
        let track = make_test_track(song_id.unwrap_or(""));
        self.api.test(cfg, &track, quality).await
    }
}
