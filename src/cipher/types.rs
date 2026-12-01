#![allow(dead_code)]
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::oneshot;

#[derive(thiserror::Error, Debug)]
pub enum CipherError {
    #[error("Worker thread channel closed: {0}")]
    ChannelClosed(String),

    #[error("Worker response cancelled")]
    Cancelled,

    #[error("QuickJS execution error: {0}")]
    JsError(String),

    #[error("URL parsing error: {0}")]
    UrlError(#[from] url::ParseError),

    #[error("Player script error: {0}")]
    PlayerError(String),

    #[error("Cipher deciphering failed: {0}")]
    SolverFailed(String),

    #[error("Missing signature parameter in stream cipher")]
    MissingSignature,

    #[error("Missing URL parameter in stream cipher")]
    MissingUrl,

    #[error("HTTP client error: {0}")]
    HttpError(#[from] reqwest::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SolveResult {
    pub mode: String,
    pub n: Option<String>,
    pub sig: Option<String>,
    pub resolved_url: Option<String>,
}

#[derive(Debug)]
pub enum WorkerMessage {
    Cipher {
        player_code: Arc<String>,
        n_param: Option<String>,
        sig: Option<String>,
        respond_to: oneshot::Sender<Result<SolveResult, CipherError>>,
    },
    Eval {
        player_code: String,
        stream_url: String,
        respond_to: oneshot::Sender<Result<String, CipherError>>,
    },
}
