use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;

/// Plugin name of the JavaScript service in the host broker.
pub const SERVICE_NAME: &str = "cantus-js-utils";
const SERVICE_TIMEOUT: Duration = Duration::from_secs(30);

static SERVICE: OnceLock<Arc<ServiceClient>> = OnceLock::new();

/// Client for the `cantus-js-utils` service exposed by the host broker.
pub struct ServiceClient {
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>,
    stdout: Arc<tokio::sync::Mutex<tokio::io::Stdout>>,
}

impl ServiceClient {
    fn new(stdout: Arc<tokio::sync::Mutex<tokio::io::Stdout>>) -> Self {
        Self {
            next_id: AtomicU64::new(0),
            pending: Mutex::new(HashMap::new()),
            stdout,
        }
    }

    /// Routes a broker reply line back to the waiting caller.
    pub fn route_reply(&self, value: &Value) -> bool {
        let Some(raw) = value.get("id").and_then(Value::as_str) else {
            return false;
        };
        let Some(raw) = raw.strip_prefix("p:") else {
            return false;
        };
        let Ok(id) = raw.parse::<u64>() else {
            return false;
        };
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        let Some(tx) = pending else {
            return false;
        };
        let outcome = value.get("error").map_or_else(
            || Ok(value.get("result").cloned().unwrap_or(Value::Null)),
            |error| Err(error_message(error)),
        );
        let _ = tx.send(outcome);
        true
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, tx);
        let request = json!({
            "id": format!("p:{id}"),
            "method": "call_service",
            "params": {
                "service": SERVICE_NAME,
                "method": method,
                "params": params,
                "timeoutMs": SERVICE_TIMEOUT.as_millis(),
            }
        });
        let mut line = request.to_string();
        line.push('\n');
        let mut stdout = self.stdout.lock().await;
        let write = match stdout.write_all(line.as_bytes()).await {
            Ok(()) => stdout.flush().await,
            Err(error) => Err(error),
        };
        drop(stdout);
        if let Err(error) = write {
            self.pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            return Err(format!("failed to call {SERVICE_NAME}: {error}"));
        }
        match tokio::time::timeout(SERVICE_TIMEOUT + Duration::from_secs(5), rx).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => Err(format!("{SERVICE_NAME} dropped the request")),
            Err(_) => {
                self.pending
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&id);
                Err(format!("{SERVICE_NAME} timed out"))
            }
        }
    }
}

/// Installs the host-broker client used by [`call`].
pub fn install_service(stdout: Arc<tokio::sync::Mutex<tokio::io::Stdout>>) {
    let _ = SERVICE.set(Arc::new(ServiceClient::new(stdout)));
}

/// Routes a broker reply line to a waiting caller, if it is one.
pub fn route_reply(value: &Value) -> bool {
    SERVICE
        .get()
        .is_some_and(|client| client.route_reply(value))
}

fn error_message(error: &Value) -> String {
    if let Some(message) = error.get("message").and_then(Value::as_str) {
        return error
            .get("code")
            .and_then(Value::as_str)
            .map_or_else(|| message.to_string(), |code| format!("{code}: {message}"));
    }
    error
        .as_str()
        .map_or_else(|| error.to_string(), str::to_string)
}

/// Calls a `cantus-js-utils` method through the host broker, falling back to a
/// locally discovered sidecar binary.
pub async fn call(method: &str, params: Value) -> Result<Value, String> {
    let broker_error = if let Some(client) = SERVICE.get() {
        match client.call(method, params.clone()).await {
            Ok(value) => return Ok(value),
            Err(error) => Some(error),
        }
    } else {
        None
    };
    let broker_error = match broker_error {
        Some(error) if !should_fallback(&error) => return Err(error),
        error => error,
    };
    match JsUtilsClient::discover() {
        Some(sidecar) => sidecar.call(method, params).await,
        None => Err(broker_error.unwrap_or_else(|| {
            "cantus-js-utils not found (set CANTUS_JS_UTILS_CMD or configure remote_cipher)".into()
        })),
    }
}

fn should_fallback(error: &str) -> bool {
    error.starts_with("service_unknown:") || error.starts_with("service_unavailable:")
}

/// Lightweight client for the standalone `cantus-js-utils` sidecar.
pub struct JsUtilsClient {
    command: Vec<String>,
}

fn find_in_dir(dir: &Path) -> Option<String> {
    let exact = dir.join("cantus-js-utils");
    if exact.is_file() {
        return Some(exact.to_string_lossy().to_string());
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
            && name.starts_with("cantus-js-utils")
        {
            return Some(path.to_string_lossy().to_string());
        }
    }
    None
}

impl JsUtilsClient {
    /// Resolves the sidecar command from `CANTUS_JS_UTILS_CMD` or `cantus-js-utils*`.
    pub fn discover() -> Option<Self> {
        if let Ok(raw) = std::env::var("CANTUS_JS_UTILS_CMD") {
            let parts: Vec<String> = raw.split_whitespace().map(str::to_string).collect();
            if !parts.is_empty() {
                return Some(Self { command: parts });
            }
        }
        for dir in [Path::new("."), Path::new("./plugins")] {
            if let Some(found) = find_in_dir(dir) {
                return Some(Self {
                    command: vec![found],
                });
            }
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
            && let Some(found) = find_in_dir(dir)
        {
            return Some(Self {
                command: vec![found],
            });
        }
        None
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let (prog, args) = self
            .command
            .split_first()
            .ok_or_else(|| "empty cantus-js-utils command".to_string())?;
        let mut child = Command::new(prog)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("failed to spawn {prog}: {e}"))?;

        let mut stdin = child.stdin.take().ok_or("missing stdin")?;
        let stdout = child.stdout.take().ok_or("missing stdout")?;
        let mut line = serde_json::to_string(&json!({
            "id": 1,
            "method": method,
            "params": params
        }))
        .map_err(|e| e.to_string())?;
        line.push('\n');
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        stdin.flush().await.map_err(|e| e.to_string())?;
        drop(stdin);

        let mut resp_line = String::new();
        BufReader::new(stdout)
            .read_line(&mut resp_line)
            .await
            .map_err(|e| e.to_string())?;
        let _ = child.wait().await;

        let val: Value = serde_json::from_str(&resp_line).map_err(|e| e.to_string())?;
        if let Some(err) = val.get("error") {
            return Err(error_message(err));
        }
        Ok(val.get("result").cloned().unwrap_or(Value::Null))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discover_returns_none_without_env_or_binary() {
        if std::env::var("CANTUS_JS_UTILS_CMD").is_err() && !Path::new("./cantus-js-utils").exists()
        {
            assert!(JsUtilsClient::discover().is_none());
        }
    }

    #[test]
    fn broker_errors_keep_code_and_message() {
        assert_eq!(
            error_message(&json!({ "code": "service_denied", "message": "nope" })),
            "service_denied: nope"
        );
    }

    #[test]
    fn only_missing_services_fall_back_to_the_sidecar() {
        assert!(should_fallback(
            "service_unknown: no service named cantus-js-utils"
        ));
        assert!(should_fallback(
            "service_unavailable: service is not running"
        ));
        assert!(!should_fallback(
            "service_denied: cantus-yt may not call cantus-js-utils"
        ));
        assert!(!should_fallback("service_timeout: js.eval after 30s"));
    }

    #[test]
    fn non_broker_ids_are_ignored() {
        let client = ServiceClient::new(Arc::new(tokio::sync::Mutex::new(tokio::io::stdout())));
        assert!(!client.route_reply(&json!({ "id": 7, "result": "pong" })));
        assert!(!client.route_reply(&json!({ "id": "p:9", "result": 1 })));
    }
}
