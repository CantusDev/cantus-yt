use crate::remote::{RemoteCipherConfig, RemotePoTokenConfig};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Toggle(pub bool);

#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClientOptions {
    pub playback: Toggle,
    pub playlist_loading: Toggle,
    pub video_loading: Toggle,
    pub searching: Toggle,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            playback: Toggle(true),
            playlist_loading: Toggle(true),
            video_loading: Toggle(true),
            searching: Toggle(true),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthClientKind {
    Tv,
    Vr,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OAuthClientConfig {
    #[serde(alias = "refresh_token")]
    pub refresh_token: String,
    #[serde(alias = "skip_initialization")]
    pub skip_initialization: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OAuthConfig {
    pub enabled: bool,
    #[serde(alias = "refresh_token")]
    pub refresh_token: String,
    #[serde(alias = "skip_initialization")]
    pub skip_initialization: bool,
    pub tv: Option<OAuthClientConfig>,
    pub vr: Option<OAuthClientConfig>,
}

impl OAuthConfig {
    fn client_settings(&self, kind: OAuthClientKind) -> Option<(&str, bool)> {
        if !self.enabled {
            return None;
        }
        match kind {
            OAuthClientKind::Tv => Some(self.tv.as_ref().map_or_else(
                || (self.refresh_token.as_str(), self.skip_initialization),
                |tv| (tv.refresh_token.as_str(), tv.skip_initialization),
            )),
            OAuthClientKind::Vr => self
                .vr
                .as_ref()
                .map(|vr| (vr.refresh_token.as_str(), vr.skip_initialization)),
        }
    }

    pub fn refresh_token(&self, kind: OAuthClientKind) -> Option<&str> {
        self.client_settings(kind).map(|(token, _)| token)
    }

    pub fn needs_device_flow(&self) -> Vec<OAuthClientKind> {
        if !self.enabled {
            return Vec::new();
        }
        let mut flows = Vec::new();
        let tv_flow = self.tv.as_ref().map_or_else(
            || self.vr.is_none() && self.refresh_token.is_empty() && !self.skip_initialization,
            |tv| tv.refresh_token.is_empty() && !tv.skip_initialization,
        );
        if tv_flow {
            flows.push(OAuthClientKind::Tv);
        }
        if self
            .vr
            .as_ref()
            .is_some_and(|vr| vr.refresh_token.is_empty() && !vr.skip_initialization)
        {
            flows.push(OAuthClientKind::Vr);
        }
        flows
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct YtConfig {
    pub enabled: Toggle,
    #[serde(alias = "allow_search")]
    pub allow_search: Toggle,
    #[serde(alias = "allow_direct_video_ids")]
    pub allow_direct_video_ids: Toggle,
    #[serde(alias = "allow_direct_playlist_ids")]
    pub allow_direct_playlist_ids: Toggle,
    pub clients: Vec<String>,
    pub oauth: OAuthConfig,
    #[serde(alias = "remote_cipher")]
    pub remote_cipher: Option<RemoteCipherConfig>,
    #[serde(alias = "remote_pot")]
    pub remote_pot: Option<RemotePoTokenConfig>,
    #[serde(alias = "client_options")]
    pub client_options: HashMap<String, ClientOptions>,
}

impl Default for YtConfig {
    fn default() -> Self {
        Self {
            enabled: Toggle(true),
            allow_search: Toggle(true),
            allow_direct_video_ids: Toggle(true),
            allow_direct_playlist_ids: Toggle(true),
            clients: vec![
                "MUSIC".into(),
                "ANDROID_VR".into(),
                "VISIONOS".into(),
                "IOS".into(),
                "WEB".into(),
                "TVHTML5".into(),
            ],
            oauth: OAuthConfig::default(),
            remote_cipher: None,
            remote_pot: None,
            client_options: HashMap::new(),
        }
    }
}

impl YtConfig {
    pub fn client_allows_search(&self, client: &str) -> bool {
        self.client_options
            .get(client)
            .is_none_or(|o| o.searching.0)
    }

    pub fn client_allows_video(&self, client: &str) -> bool {
        self.client_options
            .get(client)
            .is_none_or(|o| o.video_loading.0)
    }

    pub fn client_allows_playlist(&self, client: &str) -> bool {
        self.client_options
            .get(client)
            .is_none_or(|o| o.playlist_loading.0)
    }

    pub fn client_allows_playback(&self, client: &str) -> bool {
        self.client_options.get(client).is_none_or(|o| o.playback.0)
    }

    pub fn oauth_refresh_token(&self, kind: OAuthClientKind) -> Option<&str> {
        self.oauth.refresh_token(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_oauth_refresh_token() {
        let cfg: YtConfig = serde_json::from_value(serde_json::json!({
            "oauth": { "enabled": true, "refreshToken": "tv-token" }
        }))
        .unwrap();
        assert_eq!(
            cfg.oauth_refresh_token(OAuthClientKind::Tv),
            Some("tv-token")
        );
        assert_eq!(cfg.oauth_refresh_token(OAuthClientKind::Vr), None);
        assert!(cfg.oauth.needs_device_flow().is_empty());
    }

    #[test]
    fn parses_separate_tv_and_vr_oauth_tokens() {
        let cfg: YtConfig = serde_json::from_value(serde_json::json!({
            "oauth": {
                "enabled": true,
                "tv": { "refreshToken": "tv-token" },
                "vr": { "refreshToken": "vr-token", "skipInitialization": true }
            }
        }))
        .unwrap();
        assert_eq!(
            cfg.oauth_refresh_token(OAuthClientKind::Tv),
            Some("tv-token")
        );
        assert_eq!(
            cfg.oauth_refresh_token(OAuthClientKind::Vr),
            Some("vr-token")
        );
        assert!(cfg.oauth.needs_device_flow().is_empty());
    }

    #[test]
    fn keeps_legacy_tv_token_when_vr_is_added() {
        let cfg: YtConfig = serde_json::from_value(serde_json::json!({
            "oauth": {
                "enabled": true,
                "refreshToken": "legacy-tv-token",
                "vr": { "refreshToken": "vr-token" }
            }
        }))
        .unwrap();
        assert_eq!(
            cfg.oauth_refresh_token(OAuthClientKind::Tv),
            Some("legacy-tv-token")
        );
        assert_eq!(
            cfg.oauth_refresh_token(OAuthClientKind::Vr),
            Some("vr-token")
        );
        assert!(cfg.oauth.needs_device_flow().is_empty());
    }

    #[test]
    fn starts_device_flow_only_for_configured_empty_tokens() {
        let cfg: YtConfig = serde_json::from_value(serde_json::json!({
            "oauth": {
                "enabled": true,
                "tv": { "refreshToken": "tv-token" },
                "vr": { "refreshToken": "", "skipInitialization": false }
            }
        }))
        .unwrap();
        assert_eq!(cfg.oauth.needs_device_flow(), vec![OAuthClientKind::Vr]);
    }
}
