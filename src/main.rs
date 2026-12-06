#![allow(
    clippy::too_many_lines,
    clippy::struct_excessive_bools,
    clippy::significant_drop_tightening,
    clippy::similar_names,
    clippy::items_after_statements,
    clippy::match_same_arms,
    clippy::unused_self
)]
mod cipher;
mod clients;
mod config;
mod handlers;
mod innertube;
mod js_utils;
mod remote;

use cipher::CipherManager;
use config::YtConfig;
use handlers::{handle_load_item, handle_open_stream};
use innertube::YtState;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Debug, Serialize)]
struct RpcResponse {
    result: Option<Value>,
    error: Option<String>,
}

#[tokio::main]
async fn main() {
    let mut cfg = YtConfig::default();
    let http = reqwest::Client::new();
    let state = std::sync::Arc::new(YtState::default());
    let cipher = CipherManager::new().expect("failed to initialize CipherManager");

    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut lines = BufReader::new(stdin).lines();

    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = json!({ "result": null, "error": e.to_string() });
                let _ = stdout.write_all(format!("{err_resp}\n").as_bytes()).await;
                let _ = stdout.flush().await;
                continue;
            }
        };

        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let resp = match method {
            "handshake" => {
                if let Some(c) = req.pointer("/params/config")
                    && !c.is_null()
                    && let Ok(parsed) = serde_json::from_value::<YtConfig>(c.clone())
                {
                    cfg = parsed;
                }
                if cfg.oauth.enabled
                    && cfg.oauth.refresh_token.is_empty()
                    && !cfg.oauth.skip_initialization
                {
                    let st = std::sync::Arc::clone(&state);
                    let cl = http.clone();
                    tokio::spawn(async move {
                        st.init_oauth_device_flow(&cl).await;
                    });
                }
                RpcResponse {
                    result: Some(json!({
                        "name": "cantus-yt",
                        "version": "0.1.0",
                        "source_names": ["youtube"]
                    })),
                    error: None,
                }
            }
            "load_item" => {
                let id = req
                    .pointer("/params/identifier")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match handle_load_item(&http, &state, &cfg, id).await {
                    Ok(v) => RpcResponse {
                        result: Some(v),
                        error: None,
                    },
                    Err(e) => RpcResponse {
                        result: None,
                        error: Some(e),
                    },
                }
            }
            "open_stream" => {
                let id = req
                    .pointer("/params/identifier")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match handle_open_stream(&http, &state, &cipher, &cfg, id).await {
                    Ok(v) => RpcResponse {
                        result: Some(v),
                        error: None,
                    },
                    Err(e) => RpcResponse {
                        result: None,
                        error: Some(e),
                    },
                }
            }
            "on_event" => RpcResponse {
                result: Some(Value::Null),
                error: None,
            },
            "handle_http" => RpcResponse {
                result: Some(json!({ "status": 404, "headers": {}, "body": [] })),
                error: None,
            },
            _ => RpcResponse {
                result: None,
                error: Some(format!("unknown method: {method}")),
            },
        };

        let out = serde_json::to_string(&resp).unwrap_or_else(|_| "{}".into());
        let _ = stdout.write_all(format!("{out}\n").as_bytes()).await;
        let _ = stdout.flush().await;
    }
}
