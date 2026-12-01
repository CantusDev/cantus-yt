#![allow(dead_code)]
pub mod player;
pub mod types;
pub mod url_solver;
mod worker;

pub use player::{normalize_player_url, parse_sts_timestamp};
pub use types::{CipherError, SolveResult, WorkerMessage};
pub use url_solver::parse_signature_cipher;
use url_solver::assemble_stream_url;
use worker::start_worker_thread;

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{RwLock, mpsc, oneshot};
use url::Url;

#[derive(Clone)]
pub struct CipherManager {
    http_client: reqwest::Client,
    player_cache: Arc<RwLock<HashMap<String, Arc<String>>>>,
    sts_cache: Arc<RwLock<HashMap<String, String>>>,
    dynamic_player_url: Arc<RwLock<Option<String>>>,
    dynamic_sts: Arc<RwLock<Option<String>>>,
    worker_tx: mpsc::Sender<WorkerMessage>,
}

impl Default for CipherManager {
    fn default() -> Self {
        Self::new().expect("failed to initialize CipherManager")
    }
}

impl CipherManager {
    /// Creates a new `CipherManager` instance and spawns background `QuickJS` worker thread.
    pub fn new() -> Result<Self, CipherError> {
        let (tx, rx) = mpsc::channel::<WorkerMessage>(64);
        start_worker_thread(rx)?;

        let http_client = reqwest::Client::builder()
            .build()
            .map_err(CipherError::HttpError)?;

        Ok(Self {
            http_client,
            player_cache: Arc::new(RwLock::new(HashMap::new())),
            sts_cache: Arc::new(RwLock::new(HashMap::new())),
            dynamic_player_url: Arc::new(RwLock::new(None)),
            dynamic_sts: Arc::new(RwLock::new(None)),
            worker_tx: tx,
        })
    }

    /// Returns dynamically resolved player URL, discovering it via `YouTube` if not yet cached.
    pub async fn get_or_resolve_player_url(&self, base_url: &str) -> Result<String, CipherError> {
        {
            let r = self.dynamic_player_url.read().await;
            if let Some(ref url) = *r {
                return Ok(url.clone());
            }
        }

        let resolved = player::fetch_active_player_url(&self.http_client, base_url).await?;
        let script = self.get_player(&resolved).await?;
        if let Ok(sts) = parse_sts_timestamp(&script) {
            let mut sts_w = self.dynamic_sts.write().await;
            *sts_w = Some(sts);
        }

        let mut w = self.dynamic_player_url.write().await;
        *w = Some(resolved.clone());
        Ok(resolved)
    }

    /// Returns dynamic STS timestamp, resolving it dynamically if not yet cached.
    pub async fn get_or_resolve_sts(&self, base_url: &str) -> Result<String, CipherError> {
        {
            let r = self.dynamic_sts.read().await;
            if let Some(ref sts) = *r {
                return Ok(sts.clone());
            }
        }

        let url = self.get_or_resolve_player_url(base_url).await?;
        self.extract_sts(&url).await
    }

    /// Normalizes player URL.
    pub fn normalize_player_url(&self, raw: &str) -> String {
        normalize_player_url(raw)
    }

    /// Fetches player script from URL (or returns cached script).
    pub async fn get_player(&self, player_url: &str) -> Result<Arc<String>, CipherError> {
        let normalized = normalize_player_url(player_url);

        {
            let cache = self.player_cache.read().await;
            if let Some(cached) = cache.get(&normalized) {
                return Ok(Arc::clone(cached));
            }
        }

        let resp = self
            .http_client
            .get(&normalized)
            .header(
                "user-agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            )
            .send()
            .await?
            .error_for_status()?;

        let body = Arc::new(resp.text().await?);
        self.player_cache
            .write()
            .await
            .insert(normalized, Arc::clone(&body));
        Ok(body)
    }

    /// Helper that returns player code as `Arc<String>`, handling either raw JS code or a player URL.
    async fn resolve_player_code(
        &self,
        player_script_or_url: &str,
    ) -> Result<Arc<String>, CipherError> {
        let trimmed = player_script_or_url.trim();
        if trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
            || trimmed.starts_with("/s/player/")
            || trimmed.starts_with("//")
        {
            if let Ok(p) = self.get_player(trimmed).await { Ok(p) } else {
                // Fall back to dynamic active player discovery
                let dynamic_url = self
                    .get_or_resolve_player_url("https://www.youtube.com")
                    .await?;
                self.get_player(&dynamic_url).await
            }
        } else if trimmed.is_empty() {
            let dynamic_url = self
                .get_or_resolve_player_url("https://www.youtube.com")
                .await?;
            self.get_player(&dynamic_url).await
        } else {
            Ok(Arc::new(trimmed.to_string()))
        }
    }

    /// Extracts STS signature timestamp from player script or player URL.
    pub async fn extract_sts(&self, player_script_or_url: &str) -> Result<String, CipherError> {
        let normalized = normalize_player_url(player_script_or_url);
        {
            let cache = self.sts_cache.read().await;
            if let Some(sts) = cache.get(&normalized) {
                return Ok(sts.clone());
            }
        }

        let player_code = self.resolve_player_code(player_script_or_url).await?;
        let sts = parse_sts_timestamp(&player_code)?;

        self.sts_cache.write().await.insert(normalized, sts.clone());
        Ok(sts)
    }

    /// Dispatches cipher challenge solving (n-parameter and/or signature) to `QuickJS` worker.
    pub async fn solve_cipher(
        &self,
        player_script_or_url: &str,
        n_param: Option<String>,
        sig: Option<String>,
    ) -> Result<SolveResult, CipherError> {
        let player_code = self.resolve_player_code(player_script_or_url).await?;
        let (tx, rx) = oneshot::channel();

        self.worker_tx
            .send(WorkerMessage::Cipher {
                player_code,
                n_param,
                sig,
                respond_to: tx,
            })
            .await
            .map_err(|e| CipherError::ChannelClosed(e.to_string()))?;

        rx.await.map_err(|_| CipherError::Cancelled)?
    }

    /// Solves the n-parameter challenge using AST / EJS solver.
    ///
    /// Matches required interface:
    /// `CipherManager::solve_n(n_val: &str, player_script: &str) -> Result<String, CipherError>`
    pub async fn solve_n(&self, n_val: &str, player_script: &str) -> Result<String, CipherError> {
        let solved = self
            .solve_cipher(player_script, Some(n_val.to_string()), None)
            .await?;

        solved
            .n
            .ok_or_else(|| CipherError::SolverFailed("failed to solve n-parameter".into()))
    }

    /// Solves the signature cipher challenge using AST / EJS solver.
    pub async fn solve_sig(
        &self,
        sig_val: &str,
        player_script: &str,
    ) -> Result<String, CipherError> {
        let solved = self
            .solve_cipher(player_script, None, Some(sig_val.to_string()))
            .await?;

        solved
            .sig
            .ok_or_else(|| CipherError::SolverFailed("failed to decipher signature".into()))
    }

    /// Solves stream URL via `QuickJS` isolate DOM eval fallback if AST solver cannot solve it.
    pub async fn solve_eval(
        &self,
        player_script_or_url: &str,
        stream_url: &str,
    ) -> Result<String, CipherError> {
        let player_code = self.resolve_player_code(player_script_or_url).await?;
        let (tx, rx) = oneshot::channel();

        self.worker_tx
            .send(WorkerMessage::Eval {
                player_code: (*player_code).clone(),
                stream_url: stream_url.to_string(),
                respond_to: tx,
            })
            .await
            .map_err(|e| CipherError::ChannelClosed(e.to_string()))?;

        rx.await.map_err(|_| CipherError::Cancelled)?
    }

    /// Resolves an entire streaming URL by executing cipher transformations.
    ///
    /// If stream URL or parameters contain ciphered signatures or `n` parameters,
    /// it solves them and returns the ready-to-stream playable URL.
    pub async fn resolve_stream_url(
        &self,
        player_script_or_url: &str,
        stream_url: &str,
        enc_sig: Option<String>,
        sig_key: Option<String>,
        n_param: Option<String>,
    ) -> Result<String, CipherError> {
        let parsed_url = Url::parse(stream_url)?;

        let target_n = n_param.or_else(|| {
            parsed_url
                .query_pairs()
                .find(|(k, _)| k == "n")
                .map(|(_, v)| v.into_owned())
        });

        let target_sig = enc_sig.or_else(|| {
            parsed_url
                .query_pairs()
                .find(|(k, _)| k == "s")
                .map(|(_, v)| v.into_owned())
        });

        let solved = self
            .solve_cipher(player_script_or_url, target_n, target_sig)
            .await?;

        if solved.mode == "ejs" {
            return assemble_stream_url(stream_url, sig_key.as_deref(), &solved);
        }

        // Fallback to DOM evaluation if AST couldn't solve it
        self.solve_eval(player_script_or_url, stream_url).await
    }

    /// Resolves stream format URL from either direct `url` or `signature_cipher` / `cipher`.
    pub async fn resolve_format_url(
        &self,
        player_script_or_url: &str,
        direct_url: Option<&str>,
        signature_cipher: Option<&str>,
    ) -> Result<String, CipherError> {
        if let Some(cipher_str) = signature_cipher {
            let parsed = parse_signature_cipher(cipher_str)?;
            self.resolve_stream_url(
                player_script_or_url,
                &parsed.stream_url,
                Some(parsed.encrypted_sig),
                Some(parsed.sig_key),
                None,
            )
            .await
        } else if let Some(url_str) = direct_url {
            self.resolve_stream_url(player_script_or_url, url_str, None, None, None)
                .await
        } else {
            Err(CipherError::MissingUrl)
        }
    }
}
