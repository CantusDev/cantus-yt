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
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{Mutex, RwLock};

const PROTOCOL: u32 = 1;
const MAX_INFLIGHT: u32 = 8;
const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Serialize)]
struct RpcError {
    code: &'static str,
    message: String,
}

#[derive(Debug, Serialize)]
struct RpcResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<Value>,
    result: Option<Value>,
    error: Option<RpcError>,
}

const fn ok(id: Option<Value>, result: Value) -> RpcResponse {
    RpcResponse {
        id,
        result: Some(result),
        error: None,
    }
}

fn failed(id: Option<Value>, code: &'static str, message: impl Into<String>) -> RpcResponse {
    RpcResponse {
        id,
        result: None,
        error: Some(RpcError {
            code,
            message: message.into(),
        }),
    }
}

#[derive(Clone)]
struct HttpPool {
    default: reqwest::Client,
    bound: Arc<Mutex<HashMap<String, reqwest::Client>>>,
}

impl HttpPool {
    fn new() -> Self {
        Self {
            default: reqwest::Client::new(),
            bound: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    async fn client(&self, address: Option<&str>) -> Result<reqwest::Client, String> {
        let Some(address) = address.map(str::trim).filter(|value| !value.is_empty()) else {
            return Ok(self.default.clone());
        };
        if let Some(client) = self.bound.lock().await.get(address) {
            return Ok(client.clone());
        }
        let ip: IpAddr = address
            .parse()
            .map_err(|_| format!("invalid routePlannerAddress: {address}"))?;
        let client = reqwest::Client::builder()
            .local_address(ip)
            .build()
            .map_err(|error| format!("failed to bind routePlannerAddress {address}: {error}"))?;
        self.bound
            .lock()
            .await
            .insert(address.to_string(), client.clone());
        Ok(client)
    }
}

#[tokio::main]
async fn main() {
    let cfg = Arc::new(RwLock::new(YtConfig::default()));
    let http = HttpPool::new();
    let state = Arc::new(YtState::default());
    let cipher = Arc::new(CipherManager::new());
    let stdout = Arc::new(Mutex::new(tokio::io::stdout()));
    js_utils::install_service(Arc::clone(&stdout));

    eprintln!("INFO cantus-yt ready (protocol {PROTOCOL})");

    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();

    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(error) => {
                write_response(&stdout, &failed(None, "invalid_request", error.to_string())).await;
                continue;
            }
        };

        if js_utils::route_reply(&req) {
            continue;
        }

        let id = req.get("id").cloned();
        let method = req
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let params = req.get("params").cloned().unwrap_or(Value::Null);

        if method == "cancel" {
            continue;
        }

        if method == "handshake" {
            let protocol = params.get("protocol").and_then(Value::as_u64);
            if protocol != Some(u64::from(PROTOCOL)) {
                write_response(
                    &stdout,
                    &failed(
                        id,
                        "unsupported",
                        format!("unsupported protocol {protocol:?}, expected {PROTOCOL}"),
                    ),
                )
                .await;
                std::process::exit(1);
            }
            if let Some(config) = params.get("config").filter(|value| !value.is_null())
                && let Ok(parsed) = serde_json::from_value::<YtConfig>(config.clone())
            {
                *cfg.write().await = parsed;
            }
            let oauth = cfg.read().await.oauth.clone();
            if oauth.enabled && oauth.refresh_token.is_empty() && !oauth.skip_initialization {
                let state = Arc::clone(&state);
                let http = http.default.clone();
                tokio::spawn(async move {
                    state.init_oauth_device_flow(&http).await;
                });
            }
            write_response(
                &stdout,
                &ok(
                    id,
                    json!({
                        "name": "cantus-yt",
                        "version": "0.1.0",
                        "source_names": ["youtube"],
                        "protocol": PROTOCOL,
                        "capabilities": { "routeplanner": true },
                        "limits": {
                            "max_inflight": MAX_INFLIGHT,
                            "max_response_bytes": MAX_RESPONSE_BYTES
                        }
                    }),
                ),
            )
            .await;
            continue;
        }

        let http = http.clone();
        let state = Arc::clone(&state);
        let cipher = Arc::clone(&cipher);
        let cfg = Arc::clone(&cfg);
        let stdout = Arc::clone(&stdout);
        tokio::spawn(async move {
            let response =
                dispatch(&method, &params, &http, &state, &cipher, &cfg, id.clone()).await;
            write_response(&stdout, &response).await;
        });
    }
}

async fn dispatch(
    method: &str,
    params: &Value,
    http: &HttpPool,
    state: &Arc<YtState>,
    cipher: &Arc<CipherManager>,
    cfg: &Arc<RwLock<YtConfig>>,
    id: Option<Value>,
) -> RpcResponse {
    match method {
        "ping" => ok(id, json!("pong")),
        "load_item" => {
            let address = route_address(params);
            let client = match http.client(address).await {
                Ok(client) => client,
                Err(error) => return failed(id, "invalid_request", error),
            };
            let identifier = params
                .get("identifier")
                .and_then(Value::as_str)
                .unwrap_or("");
            let cfg = cfg.read().await;
            match handle_load_item(&client, state, &cfg, identifier).await {
                Ok(mut value) => {
                    attach_local_address(&mut value, address);
                    ok(id, value)
                }
                Err(error) => failed(id, "source_error", error),
            }
        }
        "open_stream" => {
            let address = route_address(params);
            let client = match http.client(address).await {
                Ok(client) => client,
                Err(error) => return failed(id, "invalid_request", error),
            };
            let identifier = params
                .get("identifier")
                .and_then(Value::as_str)
                .unwrap_or("");
            let cfg = cfg.read().await;
            match handle_open_stream(&client, state, cipher, &cfg, identifier).await {
                Ok(mut value) => {
                    attach_local_address(&mut value, address);
                    ok(id, value)
                }
                Err(error) => failed(id, "source_error", error),
            }
        }
        "load_lyrics" | "on_event" => ok(id, Value::Null),
        "handle_http" => ok(id, json!({ "status": 404, "headers": {}, "body": [] })),
        other => failed(id, "unknown_method", format!("unknown method: {other}")),
    }
}

fn route_address(params: &Value) -> Option<&str> {
    params
        .get("routePlannerAddress")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|address| !address.is_empty())
}

fn attach_local_address(value: &mut Value, address: Option<&str>) {
    if let (Some(address), Some(object)) = (address, value.as_object_mut()) {
        object.insert("local_address".to_string(), json!(address));
    }
}

async fn write_response(stdout: &Mutex<tokio::io::Stdout>, response: &RpcResponse) {
    let out = serde_json::to_string(response).unwrap_or_else(|_| "{}".into());
    let mut stdout = stdout.lock().await;
    let _ = stdout.write_all(format!("{out}\n").as_bytes()).await;
    let _ = stdout.flush().await;
    drop(stdout);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_address_is_trimmed_and_filtered() {
        assert_eq!(
            route_address(&json!({ "routePlannerAddress": " 127.0.0.1 " })),
            Some("127.0.0.1")
        );
        assert_eq!(route_address(&json!({ "routePlannerAddress": "  " })), None);
        assert_eq!(route_address(&json!({})), None);
    }

    #[test]
    fn local_address_is_attached_to_objects_only() {
        let mut object = json!({ "url": "https://example.invalid" });
        attach_local_address(&mut object, Some("127.0.0.1"));
        assert_eq!(object["local_address"], json!("127.0.0.1"));

        let mut null = Value::Null;
        attach_local_address(&mut null, Some("127.0.0.1"));
        assert!(null.is_null());
    }

    #[tokio::test]
    async fn http_pool_accepts_a_bindable_address() {
        let pool = HttpPool::new();
        assert!(pool.client(Some("127.0.0.1")).await.is_ok());
        assert!(pool.client(Some("not-an-ip")).await.is_err());
        assert!(pool.client(None).await.is_ok());
    }
}
