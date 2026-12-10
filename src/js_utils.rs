use serde_json::{Value, json};
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

/// Lightweight client for the standalone `cantus-js-utils` IPC sidecar.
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
        if let Some(err) = val.get("error").and_then(|e| e.as_str()) {
            return Err(err.to_string());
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
}
