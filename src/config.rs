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

    pub const fn oauth_refresh_token(&self) -> Option<&str> {
        if self.oauth.enabled {
            Some(self.oauth.refresh_token.as_str())
        } else {
            None
        }
    }
}
