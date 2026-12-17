use crate::clients::{ClientSpec, DEFAULT_EMBED_URL, build_client_context, get_client_spec};
use crate::config::{OAuthClientKind, YtConfig};
use crate::remote::{RemoteCipherConfig, generate_remote_po_token, get_remote_sts};
use serde_json::{Value, json};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

const VISITOR_TTL: Duration = Duration::from_secs(600);
const STS_TTL: Duration = Duration::from_hours(6);

struct OAuthClientSpec {
    client_id: &'static str,
    client_secret: &'static str,
    scopes: &'static str,
    device_model: &'static str,
}

const OAUTH_TV: OAuthClientSpec = OAuthClientSpec {
    client_id: "861556708454-d6dlm3lh05idd8npek18k6be8ba3oc68.apps.googleusercontent.com",
    client_secret: "SboVhoG9s0rNafixCSGGKXAT",
    scopes: "http://gdata.youtube.com https://www.googleapis.com/auth/youtube",
    device_model: "ytlr::",
};

const OAUTH_VR: OAuthClientSpec = OAuthClientSpec {
    client_id: "652469312169-4lvs9bnhr9lpns9v451j5oivd81vjvu1.apps.googleusercontent.com",
    client_secret: "3fTWrBJI5Uojm1TK7_iJCW5Z",
    scopes: "https://www.googleapis.com/auth/youtube",
    device_model: "PICO4",
};

const fn oauth_spec(kind: OAuthClientKind) -> &'static OAuthClientSpec {
    match kind {
        OAuthClientKind::Tv => &OAUTH_TV,
        OAuthClientKind::Vr => &OAUTH_VR,
    }
}

#[derive(Default)]
pub struct YtState {
    visitor_data: RwLock<Option<(String, Instant)>>,
    sts: RwLock<Option<(String, Instant)>>,
    web_version: RwLock<Option<(String, Instant)>>,
    music_version: RwLock<Option<(String, Instant)>>,
    tv_oauth_token: RwLock<Option<(String, Instant)>>,
    vr_oauth_token: RwLock<Option<(String, Instant)>>,
    generated_tv_refresh_token: RwLock<Option<String>>,
    generated_vr_refresh_token: RwLock<Option<String>>,
}

impl YtState {
    pub async fn get_visitor_data(&self, http: &reqwest::Client) -> Option<String> {
        {
            let guard = self.visitor_data.read().await;
            if let Some((val, fetched_at)) = guard.as_ref()
                && fetched_at.elapsed() < VISITOR_TTL
            {
                return Some(val.clone());
            }
        }

        let spec = get_client_spec("ANDROID");
        let body = json!({
            "context": {
                "client": build_client_context("ANDROID", spec, None, None)
            }
        });

        let resp = http
            .post("https://youtubei.googleapis.com/youtubei/v1/visitor_id")
            .header(reqwest::header::USER_AGENT, spec.user_agent)
            .json(&body)
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }

        let json_val: Value = resp.json().await.ok()?;
        let vd = json_val
            .pointer("/responseContext/visitorData")
            .and_then(|v| v.as_str())?
            .to_string();

        {
            let mut guard = self.visitor_data.write().await;
            *guard = Some((vd.clone(), Instant::now()));
        }
        Some(vd)
    }

    pub async fn get_signature_timestamp(
        &self,
        http: &reqwest::Client,
        remote_cipher: Option<&RemoteCipherConfig>,
    ) -> Option<String> {
        {
            let guard = self.sts.read().await;
            if let Some((val, fetched_at)) = guard.as_ref()
                && fetched_at.elapsed() < STS_TTL
            {
                return Some(val.clone());
            }
        }

        let player_url = fetch_player_script_url(http).await?;
        let sts = if let Some(rc) = remote_cipher.filter(|c| c.is_configured())
            && let Ok(remote_sts) = get_remote_sts(http, rc, &player_url).await
        {
            remote_sts
        } else {
            let script = http.get(&player_url).send().await.ok()?.text().await.ok()?;
            parse_sts_timestamp(&script)?
        };

        {
            let mut guard = self.sts.write().await;
            *guard = Some((sts.clone(), Instant::now()));
        }
        Some(sts)
    }

    pub async fn get_web_version(&self, http: &reqwest::Client) -> Option<String> {
        {
            let guard = self.web_version.read().await;
            if let Some((val, fetched_at)) = guard.as_ref()
                && fetched_at.elapsed() < STS_TTL
            {
                return Some(val.clone());
            }
        }

        let html = http
            .get("https://www.youtube.com")
            .header(
                reqwest::header::USER_AGENT,
                get_client_spec("WEB").user_agent,
            )
            .send()
            .await
            .ok()?
            .text()
            .await
            .ok()?;

        let ver = extract_web_client_version(&html)?;
        {
            let mut guard = self.web_version.write().await;
            *guard = Some((ver.clone(), Instant::now()));
        }
        Some(ver)
    }

    pub async fn get_music_version(&self, http: &reqwest::Client) -> Option<String> {
        {
            let guard = self.music_version.read().await;
            if let Some((val, fetched_at)) = guard.as_ref()
                && fetched_at.elapsed() < STS_TTL
            {
                return Some(val.clone());
            }
        }

        let html = http
            .get("https://music.youtube.com")
            .header(
                reqwest::header::USER_AGENT,
                get_client_spec("MUSIC").user_agent,
            )
            .send()
            .await
            .ok()?
            .text()
            .await
            .ok()?;

        let ver = extract_web_client_version(&html)?;
        {
            let mut guard = self.music_version.write().await;
            *guard = Some((ver.clone(), Instant::now()));
        }
        Some(ver)
    }

    pub async fn get_dynamic_version(
        &self,
        http: &reqwest::Client,
        client_name: &str,
    ) -> Option<String> {
        match client_name {
            "MUSIC" => self.get_music_version(http).await,
            "WEB" | "WEB_SAFARI" | "MWEB" | "WEBEMBEDDED" => self.get_web_version(http).await,
            _ => None,
        }
    }

    const fn oauth_token_cache(&self, kind: OAuthClientKind) -> &RwLock<Option<(String, Instant)>> {
        match kind {
            OAuthClientKind::Tv => &self.tv_oauth_token,
            OAuthClientKind::Vr => &self.vr_oauth_token,
        }
    }

    const fn generated_refresh_token_cache(
        &self,
        kind: OAuthClientKind,
    ) -> &RwLock<Option<String>> {
        match kind {
            OAuthClientKind::Tv => &self.generated_tv_refresh_token,
            OAuthClientKind::Vr => &self.generated_vr_refresh_token,
        }
    }

    pub async fn get_oauth_token(
        &self,
        http: &reqwest::Client,
        kind: OAuthClientKind,
        refresh_token: &str,
    ) -> Option<String> {
        {
            let guard = self.oauth_token_cache(kind).read().await;
            if let Some((tok, expires_at)) = guard.as_ref()
                && Instant::now() < *expires_at
            {
                return Some(tok.clone());
            }
        }

        let spec = oauth_spec(kind);
        let effective_rt = if refresh_token.is_empty() {
            self.generated_refresh_token_cache(kind)
                .read()
                .await
                .clone()?
        } else {
            refresh_token.to_string()
        };

        let body = json!({
            "client_id": spec.client_id,
            "client_secret": spec.client_secret,
            "refresh_token": effective_rt,
            "grant_type": "refresh_token"
        });

        let resp = http
            .post("https://www.youtube.com/o/oauth2/token")
            .json(&body)
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            eprintln!(
                "WARN cantus-yt: {kind:?} oauth refresh failed: HTTP {}",
                resp.status()
            );
            return None;
        }

        let json_val: Value = resp.json().await.ok()?;
        let access_token = json_val.get("access_token")?.as_str()?.to_string();
        let expires_in = json_val
            .get("expires_in")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(3600);
        let refresh_at = Instant::now() + Duration::from_secs(expires_in.saturating_sub(60));

        {
            let mut guard = self.oauth_token_cache(kind).write().await;
            *guard = Some((access_token.clone(), refresh_at));
        }
        Some(access_token)
    }

    pub async fn init_oauth_device_flow(&self, http: &reqwest::Client, kind: OAuthClientKind) {
        let spec = oauth_spec(kind);
        let label = match kind {
            OAuthClientKind::Tv => "tv",
            OAuthClientKind::Vr => "vr",
        };
        let Ok(resp) = http
            .post("https://www.youtube.com/o/oauth2/device/code")
            .json(&json!({
                "client_id": spec.client_id,
                "scope": spec.scopes,
                "device_id": random_device_id(),
                "device_model": spec.device_model
            }))
            .send()
            .await
        else {
            eprintln!("ERROR cantus-yt: OAUTH({label}): failed to request device code");
            return;
        };
        let Ok(val) = resp.json::<Value>().await else {
            eprintln!("ERROR cantus-yt: OAUTH({label}): invalid device code response");
            return;
        };
        let Some(device_code) = val.get("device_code").and_then(Value::as_str) else {
            eprintln!("ERROR cantus-yt: OAUTH({label}): missing device_code: {val}");
            return;
        };
        let user_code = val.get("user_code").and_then(Value::as_str).unwrap_or("");
        let verify_url = val
            .get("verification_url")
            .and_then(Value::as_str)
            .unwrap_or("https://www.google.com/device");
        let interval = val
            .get("interval")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .max(5);
        let expires_in = val
            .get("expires_in")
            .and_then(Value::as_u64)
            .unwrap_or(1800);

        eprintln!(
            "INFO cantus-yt: OAUTH({label}) INTEGRATION: To give cantus-yt access to your account, go to {verify_url} and enter code {user_code}"
        );

        let deadline = Instant::now() + Duration::from_secs(expires_in);
        while Instant::now() < deadline {
            tokio::time::sleep(Duration::from_secs(interval)).await;
            let Ok(poll) = http
                .post("https://www.youtube.com/o/oauth2/token")
                .json(&json!({
                    "client_id": spec.client_id,
                    "client_secret": spec.client_secret,
                    "code": device_code,
                    "grant_type": "http://oauth.net/grant_type/device/1.0"
                }))
                .send()
                .await
            else {
                continue;
            };
            let Ok(tok) = poll.json::<Value>().await else {
                continue;
            };
            if let Some(access_token) = tok.get("access_token").and_then(Value::as_str)
                && let Some(rt) = tok.get("refresh_token").and_then(Value::as_str)
            {
                let exp = tok
                    .get("expires_in")
                    .and_then(Value::as_u64)
                    .unwrap_or(3600);
                let refresh_at = Instant::now() + Duration::from_secs(exp.saturating_sub(60));
                *self.oauth_token_cache(kind).write().await =
                    Some((access_token.to_string(), refresh_at));
                *self.generated_refresh_token_cache(kind).write().await = Some(rt.to_string());
                eprintln!(
                    "INFO cantus-yt: OAUTH({label}) INTEGRATION: Token retrieved successfully. Store your refreshToken in cantus.toml (oauth.vr for vr, oauth.refreshToken for tv): {rt}"
                );
                return;
            }
            let err = tok.get("error").and_then(Value::as_str).unwrap_or("");
            if err != "authorization_pending" && err != "slow_down" && !err.is_empty() {
                eprintln!("ERROR cantus-yt: OAUTH({label}) INTEGRATION failed: {err}");
                return;
            }
        }
    }
}

fn random_device_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let mut value = nanos ^ (u128::from(std::process::id()) << 64) ^ 0x9e37_79b9_7f4a_7c15;
    let mut out = String::with_capacity(32);
    for _ in 0..32 {
        value = value
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let nibble = ((value >> 60) & 0xf) as u32;
        out.push(char::from_digit(nibble, 16).unwrap_or('0'));
    }
    out
}

async fn fetch_player_script_url(http: &reqwest::Client) -> Option<String> {
    if let Ok(resp) = http.get("https://www.youtube.com/iframe_api").send().await
        && resp.status().is_success()
        && let Ok(text) = resp.text().await
        && let Some(url) = extract_player_url_from_iframe_api(&text)
    {
        return Some(url);
    }

    if let Ok(resp) = http.get("https://www.youtube.com/").send().await
        && resp.status().is_success()
        && let Ok(text) = resp.text().await
        && let Some(url) = extract_player_url_from_watch_html(&text)
    {
        return Some(url);
    }

    None
}

async fn fetch_encrypted_host_flags(
    http: &reqwest::Client,
    video_id: &str,
    visitor_data: Option<&str>,
) -> Option<String> {
    let url = format!("https://www.youtube.com/embed/{video_id}?html5=1");
    let mut req = http
        .get(&url)
        .header(
            reqwest::header::USER_AGENT,
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .header(reqwest::header::REFERER, DEFAULT_EMBED_URL);

    if let Some(vd) = visitor_data {
        req = req.header("X-Goog-Visitor-Id", vd);
    }

    let html = req.send().await.ok()?.text().await.ok()?;
    extract_json_string_field(&html, "encryptedHostFlags")
}

pub async fn fetch_oembed_metadata(
    http: &reqwest::Client,
    video_id: &str,
) -> Option<(String, String)> {
    let url = format!(
        "https://www.youtube.com/oembed?url=https://www.youtube.com/watch?v={video_id}&format=json"
    );
    let resp = http.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().await.ok()?;
    let title = val.get("title").and_then(|v| v.as_str())?.to_string();
    let author = val
        .get("author_name")
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown")
        .to_string();
    Some((title, author))
}

pub async fn fetch_player(
    http: &reqwest::Client,
    state: &YtState,
    client_name: &str,
    video_id: &str,
    cfg: &YtConfig,
) -> Result<(Value, Option<String>), String> {
    let spec = get_client_spec(client_name);
    let mut visitor_data = state.get_visitor_data(http).await;
    let mut po_token: Option<String> = None;

    if let Some(rp) = cfg.remote_pot.as_ref().filter(|c| c.is_configured()) {
        let uses_pot = matches!(
            client_name,
            "MUSIC" | "WEB" | "WEB_SAFARI" | "WEBEMBEDDED" | "TVHTML5_SIMPLY" | "TV_TCL"
        );
        if uses_pot {
            let binding = visitor_data.as_deref().unwrap_or(video_id);
            if let Ok(res) = generate_remote_po_token(http, rp, Some(binding)).await {
                po_token = Some(res.po_token);
                visitor_data = Some(res.content_binding);
            }
        }
    }

    let inputs = PlayerInputs {
        visitor_data: visitor_data.as_deref(),
        po_token: po_token.as_deref(),
        remote_cipher: cfg.remote_cipher.as_ref(),
    };
    let (body, dynamic_ver) =
        build_player_body(http, state, spec, client_name, video_id, &inputs).await;

    let client_version_hdr = dynamic_ver.as_deref().unwrap_or(spec.client_version);

    let mut req = http
        .post("https://youtubei.googleapis.com/youtubei/v1/player?prettyPrint=false")
        .header(reqwest::header::USER_AGENT, spec.user_agent)
        .header("X-YouTube-Client-Name", spec.client_name_id)
        .header("X-YouTube-Client-Version", client_version_hdr);

    if let Some(vd) = &visitor_data {
        req = req.header("X-Goog-Visitor-Id", vd.as_str());
    }
    if spec.is_web_origin.0 {
        req = req
            .header("Origin", "https://www.youtube.com")
            .header("Referer", "https://www.youtube.com/");
    }
    if spec.supports_oauth.0 {
        let kind = if client_name == "ANDROID_VR" {
            OAuthClientKind::Vr
        } else {
            OAuthClientKind::Tv
        };
        let refresh_token = cfg.oauth_refresh_token(kind);
        if let Some(rt) = refresh_token
            && let Some(access_token) = state.get_oauth_token(http, kind, rt).await
        {
            req = req.bearer_auth(access_token);
        }
    }

    let resp = req.json(&body).send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let snippet: String = body.chars().take(240).collect();
        return Err(format!("HTTP {status} body={snippet}"));
    }
    let json = resp.json::<Value>().await.map_err(|e| e.to_string())?;
    Ok((json, po_token))
}

struct PlayerInputs<'a> {
    visitor_data: Option<&'a str>,
    po_token: Option<&'a str>,
    remote_cipher: Option<&'a RemoteCipherConfig>,
}

async fn build_player_body(
    http: &reqwest::Client,
    state: &YtState,
    spec: ClientSpec,
    client_name: &str,
    video_id: &str,
    inputs: &PlayerInputs<'_>,
) -> (Value, Option<String>) {
    let visitor_data = inputs.visitor_data;
    let po_token = inputs.po_token;
    let remote_cipher = inputs.remote_cipher;
    let dynamic_ver = state.get_dynamic_version(http, client_name).await;

    let mut client_obj =
        build_client_context(client_name, spec, visitor_data, dynamic_ver.as_deref());

    let use_embed_workaround = !spec.supports_oauth.0;
    if use_embed_workaround && let Some(obj) = client_obj.as_object_mut() {
        obj.insert("clientScreen".into(), Value::String("EMBED".into()));
    }

    let mut context = json!({ "client": client_obj });
    if use_embed_workaround && let Some(ctx_obj) = context.as_object_mut() {
        ctx_obj.insert(
            "thirdParty".into(),
            json!({ "embedUrl": DEFAULT_EMBED_URL }),
        );
    }

    let mut body = json!({
        "context": context,
        "videoId": video_id,
        "racyCheckOk": true,
        "contentCheckOk": true
    });
    if !spec.player_params.is_empty()
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert(
            "params".into(),
            Value::String(spec.player_params.to_string()),
        );
    }

    if let Some(pot) = po_token
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert(
            "serviceIntegrityDimensions".into(),
            json!({ "poToken": pot }),
        );
    }

    if client_name == "TVHTML5_SIMPLY"
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert(
            "attestationRequest".into(),
            json!({ "omitBotguardData": true }),
        );
    }

    if !spec.supports_oauth.0
        && let Some(obj) = context_user_mut(&mut body)
    {
        obj.insert("lockedSafetyMode".into(), Value::Bool(false));
    }

    let mut content_playback = serde_json::Map::new();
    if spec.is_embedded.0
        && let Some(flags) = fetch_encrypted_host_flags(http, video_id, visitor_data).await
    {
        content_playback.insert("encryptedHostFlags".into(), Value::String(flags));
    }
    if spec.require_player_script.0
        && let Some(sts) = state.get_signature_timestamp(http, remote_cipher).await
    {
        content_playback.insert("signatureTimestamp".into(), Value::String(sts));
    }
    if !content_playback.is_empty()
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert(
            "playbackContext".into(),
            json!({ "contentPlaybackContext": Value::Object(content_playback) }),
        );
    }

    (body, dynamic_ver)
}

fn context_user_mut(body: &mut Value) -> Option<&mut serde_json::Map<String, Value>> {
    let ctx = body.get_mut("context")?.as_object_mut()?;
    let user = ctx
        .entry("user")
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    user.as_object_mut()
}

pub fn extract_player_url_from_iframe_api(text: &str) -> Option<String> {
    let unescaped = text.replace('\\', "");
    let marker = "/s/player/";
    let start = unescaped.find(marker)? + marker.len();
    let rest = &unescaped[start..];
    let end = rest.find('/')?;
    let hash = &rest[..end];
    if hash.is_empty()
        || !hash
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    Some(format!(
        "https://www.youtube.com/s/player/{hash}/player_ias.vflset/en_US/base.js"
    ))
}

pub fn extract_player_url_from_watch_html(html: &str) -> Option<String> {
    let marker = "/s/player/";
    let mut offset = 0;
    while let Some(pos) = html[offset..].find(marker) {
        let abs = offset + pos;
        let rest = &html[abs..];
        if let Some(end) = rest.find("base.js") {
            let candidate = &rest[..end + "base.js".len()];
            if !candidate.contains('"') && !candidate.contains('\'') && !candidate.contains(' ') {
                return Some(format!("https://www.youtube.com{candidate}"));
            }
        }
        offset = abs + marker.len();
    }
    None
}

pub fn parse_sts_timestamp(script: &str) -> Option<String> {
    for key in ["signatureTimestamp", "sts"] {
        let mut search_from = 0;
        while let Some(pos) = script[search_from..].find(key) {
            let after_key = &script[search_from + pos + key.len()..];
            let trimmed = after_key.trim_start();
            if let Some(after_colon) = trimmed.strip_prefix(':') {
                let digits: String = after_colon
                    .trim_start()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if digits.len() >= 4 {
                    return Some(digits);
                }
            }
            search_from += pos + key.len();
        }
    }
    None
}

pub fn extract_json_string_field(text: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\":\"");
    let start = text.find(&needle)? + needle.len();
    let rest = &text[start..];
    let end = rest.find('"')?;
    let val = &rest[..end];
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

pub fn extract_web_client_version(html: &str) -> Option<String> {
    if let Some(ver) = extract_json_string_field(html, "INNERTUBE_CLIENT_VERSION") {
        return Some(ver);
    }
    let needle = "\"clientName\":\"WEB\",\"clientVersion\":\"";
    if let Some(start) = html.find(needle) {
        let rest = &html[start + needle.len()..];
        if let Some(end) = rest.find('"') {
            let ver = &rest[..end];
            if !ver.is_empty() {
                return Some(ver.to_string());
            }
        }
    }
    extract_json_string_field(html, "clientVersion")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_player_url_from_iframe_api() {
        let sample = r"var ytUrl = 'https:\/\/www.youtube.com\/s\/player\/abcd1234\/www-widgetapi.vflset\/www-widgetapi.js';";
        assert_eq!(
            extract_player_url_from_iframe_api(sample).as_deref(),
            Some("https://www.youtube.com/s/player/abcd1234/player_ias.vflset/en_US/base.js")
        );
    }

    #[test]
    fn test_extract_player_url_from_watch_html() {
        let html = r#"<script src="/s/player/xyz987/player_ias.vflset/en_US/base.js"></script>"#;
        assert_eq!(
            extract_player_url_from_watch_html(html).as_deref(),
            Some("https://www.youtube.com/s/player/xyz987/player_ias.vflset/en_US/base.js")
        );
    }

    #[test]
    fn test_parse_sts_timestamp() {
        assert_eq!(
            parse_sts_timestamp(r"var a={signatureTimestamp:20760};").as_deref(),
            Some("20760")
        );
        assert_eq!(
            parse_sts_timestamp(r"sts: 19800,").as_deref(),
            Some("19800")
        );
        assert_eq!(parse_sts_timestamp("no timestamp here"), None);
    }

    #[test]
    fn test_extract_json_string_field() {
        let html = r#"{"encryptedHostFlags":"ABC123==","other":"val"}"#;
        assert_eq!(
            extract_json_string_field(html, "encryptedHostFlags").as_deref(),
            Some("ABC123==")
        );
    }

    #[test]
    fn test_oauth_clients_use_their_own_tokens() {
        assert!(get_client_spec("TVHTML5").supports_oauth.0);
        assert!(get_client_spec("ANDROID_VR").supports_oauth.0);
        assert!(!get_client_spec("WEB").supports_oauth.0);
        assert_eq!(oauth_spec(OAuthClientKind::Vr).device_model, "PICO4");
        assert_ne!(
            oauth_spec(OAuthClientKind::Tv).client_id,
            oauth_spec(OAuthClientKind::Vr).client_id
        );
    }

    #[test]
    fn test_extract_web_client_version_prefers_innertube_version() {
        let html =
            r#"{"INNERTUBE_CLIENT_VERSION":"2.20261214.11.00","clientVersion":"1.20261213.16.00"}"#;
        assert_eq!(
            extract_web_client_version(html).as_deref(),
            Some("2.20261214.11.00")
        );
        let music = r#"{"INNERTUBE_CLIENT_VERSION":"1.20261213.16.00"}"#;
        assert_eq!(
            extract_web_client_version(music).as_deref(),
            Some("1.20261213.16.00")
        );
    }
}
