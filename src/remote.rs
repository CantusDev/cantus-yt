use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemoteCipherConfig {
    pub url: String,
    pub password: String,
    pub user_agent: String,
}

impl RemoteCipherConfig {
    pub fn is_configured(&self) -> bool {
        !self.url.trim().is_empty()
    }

    fn effective_user_agent(&self) -> &str {
        if self.user_agent.trim().is_empty() {
            "yt-source"
        } else {
            self.user_agent.trim()
        }
    }

    fn endpoint(&self, path: &str) -> String {
        let base = self.url.trim().trim_end_matches('/');
        format!("{base}/{path}")
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RemotePoTokenConfig {
    pub url: String,
    #[serde(alias = "password")]
    pub pass: String,
}

impl RemotePoTokenConfig {
    pub fn is_configured(&self) -> bool {
        !self.url.trim().is_empty()
    }

    fn endpoint(&self, path: &str) -> String {
        let base = self.url.trim().trim_end_matches('/');
        format!("{base}/{path}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoTokenResult {
    pub po_token: String,
    pub content_binding: String,
}

pub async fn generate_remote_po_token(
    http: &reqwest::Client,
    cfg: &RemotePoTokenConfig,
    content_binding: Option<&str>,
) -> Result<PoTokenResult, String> {
    let url = cfg.endpoint("generate");
    let body = match content_binding {
        Some(b) if !b.is_empty() => json!({ "content_binding": b }),
        _ => json!({}),
    };

    let mut req = http.post(&url).json(&body);
    if !cfg.pass.is_empty() {
        req = req.header(reqwest::header::AUTHORIZATION, cfg.pass.as_str());
    }

    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("remotePot HTTP {status}: {text}"));
    }

    let val: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let po_token = val
        .get("poToken")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "remotePot response missing poToken".to_string())?
        .to_string();
    let binding = val
        .get("contentBinding")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "remotePot response missing contentBinding".to_string())?
        .to_string();

    Ok(PoTokenResult {
        po_token,
        content_binding: binding,
    })
}

pub async fn get_remote_sts(
    http: &reqwest::Client,
    cfg: &RemoteCipherConfig,
    player_url: &str,
) -> Result<String, String> {
    let url = cfg.endpoint("get_sts");
    let body = json!({ "player_url": player_url });

    let mut req = http
        .post(&url)
        .header(reqwest::header::USER_AGENT, cfg.effective_user_agent())
        .header("Plugin-Version", env!("CARGO_PKG_VERSION"))
        .json(&body);
    if !cfg.password.is_empty() {
        req = req.header(reqwest::header::AUTHORIZATION, cfg.password.as_str());
    }

    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("remoteCipher get_sts HTTP {status}: {text}"));
    }

    let val: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    val.get("sts")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "remoteCipher get_sts missing sts".to_string())
}

pub async fn resolve_url_remote(
    http: &reqwest::Client,
    cfg: &RemoteCipherConfig,
    stream_url: &str,
    player_url: &str,
    encrypted_signature: Option<&str>,
    signature_key: Option<&str>,
) -> Result<String, String> {
    let url = cfg.endpoint("resolve_url");
    let n_param = Url::parse(stream_url).ok().and_then(|u| {
        u.query_pairs()
            .find(|(k, _)| k == "n")
            .map(|(_, v)| v.into_owned())
    });

    let mut body = serde_json::Map::new();
    body.insert("stream_url".into(), Value::String(stream_url.to_string()));
    body.insert("player_url".into(), Value::String(player_url.to_string()));
    if let Some(sig) = encrypted_signature {
        body.insert("encrypted_signature".into(), Value::String(sig.to_string()));
    }
    if let Some(n) = n_param {
        body.insert("n_param".into(), Value::String(n));
    }
    if let Some(sk) = signature_key {
        body.insert("signature_key".into(), Value::String(sk.to_string()));
    }

    let mut req = http
        .post(&url)
        .header(reqwest::header::USER_AGENT, cfg.effective_user_agent())
        .header("Plugin-Version", env!("CARGO_PKG_VERSION"))
        .json(&Value::Object(body));
    if !cfg.password.is_empty() {
        req = req.header(reqwest::header::AUTHORIZATION, cfg.password.as_str());
    }

    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("remoteCipher resolve_url HTTP {status}: {text}"));
    }

    let val: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    val.get("resolved_url")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "remoteCipher resolve_url missing resolved_url".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_remote_configs_endpoints() {
        let rc = RemoteCipherConfig {
            url: "http://localhost:8001/".into(),
            password: "secret".into(),
            user_agent: String::new(),
        };
        assert!(rc.is_configured());
        assert_eq!(rc.effective_user_agent(), "yt-source");
        assert_eq!(
            rc.endpoint("resolve_url"),
            "http://localhost:8001/resolve_url"
        );

        let rp = RemotePoTokenConfig {
            url: "http://localhost:4416".into(),
            pass: "pw".into(),
        };
        assert!(rp.is_configured());
        assert_eq!(rp.endpoint("generate"), "http://localhost:4416/generate");
    }
}
