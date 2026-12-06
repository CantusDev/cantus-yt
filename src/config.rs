use crate::remote::{RemoteCipherConfig, RemotePoTokenConfig};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClientOptions {
    pub playback: bool,
    pub playlist_loading: bool,
    pub video_loading: bool,
    pub searching: bool,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            playback: true,
            playlist_loading: true,
            video_loading: true,
            searching: true,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OAuthConfig {
    pub enabled: bool,
    #[serde(alias = "refresh_token")]
    pub refresh_token: String,
    #[serde(alias = "skip_initialization")]
    pub skip_initialization: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct YtConfig {
    pub enabled: bool,
    pub debug: bool,
    #[serde(alias = "allow_search")]
    pub allow_search: bool,
    #[serde(alias = "allow_direct_video_ids")]
    pub allow_direct_video_ids: bool,
    #[serde(alias = "allow_direct_playlist_ids")]
    pub allow_direct_playlist_ids: bool,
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
            enabled: true,
            debug: false,
            allow_search: true,
            allow_direct_video_ids: true,
            allow_direct_playlist_ids: true,
            clients: vec![
                "MUSIC".into(),
                "ANDROID_VR".into(),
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
            .is_none_or(|o| o.searching)
    }

    pub fn client_allows_video(&self, client: &str) -> bool {
        self.client_options
            .get(client)
            .is_none_or(|o| o.video_loading)
    }

    pub fn client_allows_playlist(&self, client: &str) -> bool {
        self.client_options
            .get(client)
            .is_none_or(|o| o.playlist_loading)
    }

    pub fn client_allows_playback(&self, client: &str) -> bool {
        self.client_options
            .get(client)
            .is_none_or(|o| o.playback)
    }

    pub const fn oauth_refresh_token(&self) -> Option<&str> {
        if self.oauth.enabled {
            Some(self.oauth.refresh_token.as_str())
        } else {
            None
        }
    }
}
