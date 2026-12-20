use crate::cipher::{CipherManager, parse_signature_cipher};
use crate::clients::{ClientSpec, get_client_spec};
use crate::config::YtConfig;
use crate::innertube::{YtState, fetch_player};
use crate::remote::resolve_url_remote;
use serde_json::{Value, json};

fn probe_range(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|parsed| {
            parsed
                .query_pairs()
                .find(|(key, _)| key == "clen")
                .and_then(|(_, value)| value.parse::<u64>().ok())
        })
        .filter(|length| *length > 0)
        .map_or_else(
            || "bytes=0-1023".to_string(),
            |length| {
                let start = length.saturating_sub(1024);
                let end = length.saturating_sub(1);
                format!("bytes={start}-{end}")
            },
        )
}

async fn probe_stream_url(
    http: &reqwest::Client,
    url: &str,
    spec: ClientSpec,
) -> Result<(), String> {
    let mut req = http
        .get(url)
        .header(reqwest::header::USER_AGENT, spec.user_agent)
        .header(reqwest::header::RANGE, probe_range(url));
    if spec.is_web_origin.0 {
        req = req
            .header("Origin", "https://www.youtube.com")
            .header("Referer", "https://www.youtube.com/");
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("request error: {e}"))?;
    let status = resp.status();
    if status.is_success() {
        Ok(())
    } else {
        let body = resp.text().await.unwrap_or_default();
        let snippet: String = body.chars().take(240).collect();
        Err(format!("HTTP {status} {snippet}"))
    }
}

async fn probe_hls_url(
    http: &reqwest::Client,
    manifest_url: &str,
    spec: ClientSpec,
) -> Result<(), String> {
    let mut req = http
        .get(manifest_url)
        .header(reqwest::header::USER_AGENT, spec.user_agent);
    if spec.is_web_origin.0 {
        req = req
            .header("Origin", "https://www.youtube.com")
            .header("Referer", "https://www.youtube.com/");
    }
    let master = req
        .send()
        .await
        .map_err(|e| format!("hls master error: {e}"))?
        .text()
        .await
        .map_err(|e| format!("hls master body error: {e}"))?;
    let media_url = master
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .ok_or_else(|| "hls master missing media playlist".to_string())?;

    let mut mreq = http
        .get(media_url)
        .header(reqwest::header::USER_AGENT, spec.user_agent);
    if spec.is_web_origin.0 {
        mreq = mreq
            .header("Origin", "https://www.youtube.com")
            .header("Referer", "https://www.youtube.com/");
    }
    let media = mreq
        .send()
        .await
        .map_err(|e| format!("hls media error: {e}"))?
        .text()
        .await
        .map_err(|e| format!("hls media body error: {e}"))?;
    let seg_url = media
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .ok_or_else(|| "hls media missing segment".to_string())?;

    probe_stream_url(http, seg_url, spec).await
}

struct Attempt<'a> {
    http: &'a reqwest::Client,
    state: &'a YtState,
    cipher: &'a CipherManager,
    cfg: &'a YtConfig,
    video_id: &'a str,
}

struct StreamCandidate {
    bitrate: u64,
    url: String,
    enc_sig: Option<String>,
    sig_key: Option<String>,
    ext: String,
    mime: String,
    itag: Option<u64>,
    kind: &'static str,
}

pub async fn handle_open_stream(
    http: &reqwest::Client,
    state: &YtState,
    cipher: &CipherManager,
    cfg: &YtConfig,
    video_id: &str,
) -> Result<Value, String> {
    let attempt = Attempt {
        http,
        state,
        cipher,
        cfg,
        video_id,
    };
    let mut failures = Vec::new();
    for client_name in &cfg.clients {
        if !cfg.client_allows_playback(client_name) {
            continue;
        }
        let spec = get_client_spec(client_name);
        match try_client(&attempt, client_name, spec).await {
            Ok(value) => return Ok(value),
            Err(reason) => failures.push(reason),
        }
    }
    Err(no_stream_error(video_id, &failures))
}

async fn try_client(
    attempt: &Attempt<'_>,
    client_name: &str,
    spec: ClientSpec,
) -> Result<Value, String> {
    let http = attempt.http;
    let cfg = attempt.cfg;
    let video_id = attempt.video_id;
    let (json_val, po_token) = match fetch_player(http, attempt.state, client_name, video_id, cfg)
        .await
    {
        Ok(value) => value,
        Err(error) => {
            eprintln!(
                "TRACE cantus-yt: open_stream client={client_name} video={video_id} fetch_player_err={error}"
            );
            return Err(format!("{client_name}: fetch_player={error}"));
        }
    };
    let status = json_val
        .pointer("/playabilityStatus/status")
        .and_then(|s| s.as_str())
        .unwrap_or("UNKNOWN");
    if status != "OK" {
        let reason = json_val
            .pointer("/playabilityStatus/reason")
            .and_then(|s| s.as_str())
            .unwrap_or("");
        eprintln!(
            "TRACE cantus-yt: open_stream client={client_name} video={video_id} status={status} reason={reason}"
        );
        return Err(format!("{client_name}: {status} ({reason})"));
    }

    if json_val
        .pointer("/videoDetails/isLive")
        .and_then(Value::as_bool)
        == Some(true)
    {
        return hls_descriptor(http, &json_val, spec, client_name).await;
    }

    let Some(candidate) = collect_candidates(&json_val) else {
        let reason = if is_sabr_only(&json_val) {
            "SABR-only response (no direct stream URLs)"
        } else {
            "no audio formats"
        };
        return Err(format!("{client_name}: {reason}"));
    };
    let ext = candidate.ext.clone();
    let mime = candidate.mime.clone();
    let itag = candidate.itag;
    let kind = candidate.kind;
    let bitrate = candidate.bitrate;
    let url = resolve_playback_url(attempt, &candidate, spec, client_name).await;
    let playback_url = with_po_token(url, &spec, po_token.as_deref());
    match probe_stream_url(http, &playback_url, spec).await {
        Ok(()) => {
            eprintln!(
                "DEBUG cantus-yt: open_stream selected client={client_name} video={video_id} ext={ext} mime={mime} itag={} bitrate={bitrate} kind={kind}",
                itag.map_or_else(|| "-".to_string(), |v| v.to_string())
            );
            Ok(json!({
                "url": playback_url,
                "hint_ext": ext,
                "headers": stream_headers(spec)
            }))
        }
        Err(error) => {
            eprintln!(
                "TRACE cantus-yt: open_stream client={client_name} video={video_id} probe failed ({error}), trying next client"
            );
            Err(format!("{client_name}: probe {error}"))
        }
    }
}

async fn hls_descriptor(
    http: &reqwest::Client,
    json_val: &Value,
    spec: ClientSpec,
    client_name: &str,
) -> Result<Value, String> {
    let Some(hls_url) = json_val
        .pointer("/streamingData/hlsManifestUrl")
        .and_then(Value::as_str)
    else {
        return Err(format!("{client_name}: live stream missing hlsManifestUrl"));
    };
    probe_hls_url(http, hls_url, spec)
        .await
        .map_err(|error| format!("{client_name}: hls probe {error}"))?;
    Ok(json!({
        "url": hls_url,
        "hint_ext": "ts",
        "is_hls": true,
        "headers": stream_headers(spec)
    }))
}

fn collect_candidates(json_val: &Value) -> Option<StreamCandidate> {
    let mut best_audio_webm: Option<StreamCandidate> = None;
    let mut best_audio_mp4: Option<StreamCandidate> = None;
    let mut best_muxed: Option<StreamCandidate> = None;
    for path in ["/streamingData/adaptiveFormats", "/streamingData/formats"] {
        let Some(formats) = json_val.pointer(path).and_then(|v| v.as_array()) else {
            continue;
        };
        for format in formats {
            let mime = format
                .get("mimeType")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !mime.starts_with("audio/") && path == "/streamingData/adaptiveFormats" {
                continue;
            }
            let (raw_url, enc_sig, sig_key) =
                if let Some(url) = format.get("url").and_then(|v| v.as_str()) {
                    (url.to_string(), None, None)
                } else if let Some(cipher_str) = format
                    .get("signatureCipher")
                    .or_else(|| format.get("cipher"))
                    .and_then(|v| v.as_str())
                {
                    let Ok(parsed) = parse_signature_cipher(cipher_str) else {
                        continue;
                    };
                    (
                        parsed.stream_url,
                        Some(parsed.encrypted_sig),
                        Some(parsed.sig_key),
                    )
                } else {
                    continue;
                };
            let bitrate = format
                .get("bitrate")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            let itag = format.get("itag").and_then(serde_json::Value::as_u64);
            let mime = mime.to_string();
            let kind = if path.ends_with("adaptiveFormats") {
                "adaptive"
            } else {
                "formats"
            };
            let is_audio = mime.starts_with("audio/");
            let is_webm = mime.contains("webm");
            let target = match (is_audio, is_webm) {
                (true, true) => &mut best_audio_webm,
                (true, false) => &mut best_audio_mp4,
                (false, _) => &mut best_muxed,
            };
            if target.as_ref().is_none_or(|c| bitrate > c.bitrate) {
                *target = Some(StreamCandidate {
                    bitrate,
                    url: raw_url,
                    enc_sig,
                    sig_key,
                    ext: if is_webm { "webm" } else { "mp4" }.to_string(),
                    mime,
                    itag,
                    kind,
                });
            }
        }
        if best_audio_webm.is_some() || best_audio_mp4.is_some() || best_muxed.is_some() {
            break;
        }
    }
    best_audio_webm.or(best_audio_mp4).or(best_muxed)
}

async fn resolve_playback_url(
    attempt: &Attempt<'_>,
    candidate: &StreamCandidate,
    spec: ClientSpec,
    client_name: &str,
) -> String {
    let http = attempt.http;
    let cipher = attempt.cipher;
    let cfg = attempt.cfg;
    let raw_url = candidate.url.clone();
    if !spec.require_player_script.0 && candidate.enc_sig.is_none() {
        return raw_url;
    }
    let Ok(player_url) = cipher
        .get_or_resolve_player_url(http, "https://www.youtube.com")
        .await
    else {
        eprintln!("WARN cantus-yt: player script resolve failed");
        return raw_url;
    };
    if let Some(rc) = cfg.remote_cipher.as_ref().filter(|c| c.is_configured()) {
        match resolve_url_remote(
            http,
            rc,
            &raw_url,
            &player_url,
            candidate.enc_sig.as_deref(),
            candidate.sig_key.as_deref(),
        )
        .await
        {
            Ok(url) => return url,
            Err(error) => {
                eprintln!(
                    "DEBUG cantus-yt: remoteCipher client={client_name} err={error}, falling back to local QuickJS"
                );
            }
        }
    }
    match cipher
        .resolve_stream_url(
            http,
            &player_url,
            &raw_url,
            candidate.enc_sig.clone(),
            candidate.sig_key.clone(),
            None,
        )
        .await
    {
        Ok(url) => url,
        Err(error) => {
            eprintln!("WARN cantus-yt: local QuickJS cipher client={client_name} err={error}");
            raw_url
        }
    }
}

fn with_po_token(url: String, spec: &ClientSpec, po_token: Option<&str>) -> String {
    let Some(pot) = po_token.filter(|_| spec.is_web_origin.0) else {
        return url;
    };
    url::Url::parse(&url).map_or_else(
        |_| url.clone(),
        |mut parsed| {
            parsed.query_pairs_mut().append_pair("pot", pot);
            parsed.to_string()
        },
    )
}

fn stream_headers(spec: ClientSpec) -> Value {
    let mut headers = serde_json::Map::new();
    headers.insert(
        "User-Agent".into(),
        Value::String(spec.user_agent.to_string()),
    );
    if spec.is_web_origin.0 {
        headers.insert(
            "Origin".into(),
            Value::String("https://www.youtube.com".into()),
        );
        headers.insert(
            "Referer".into(),
            Value::String("https://www.youtube.com/".into()),
        );
    }
    Value::Object(headers)
}

fn is_sabr_only(json_val: &Value) -> bool {
    let Some(data) = json_val.get("streamingData") else {
        return false;
    };
    let has_direct = ["adaptiveFormats", "formats"].iter().any(|key| {
        data.get(*key)
            .and_then(Value::as_array)
            .is_some_and(|formats| {
                formats.iter().any(|format| {
                    format.get("url").is_some()
                        || format.get("signatureCipher").is_some()
                        || format.get("cipher").is_some()
                })
            })
    });
    !has_direct
        && data
            .get("serverAbrStreamingUrl")
            .and_then(Value::as_str)
            .is_some_and(|url| !url.is_empty())
}

fn no_stream_error(video_id: &str, failures: &[String]) -> String {
    let joined = failures.join("; ");
    let bot_check = failures.iter().any(|failure| {
        let lowered = failure.to_lowercase();
        lowered.contains("sign in to confirm")
            || lowered.contains("not a bot")
            || lowered.contains("login_required")
    });
    let all_403 = !failures.is_empty() && failures.iter().all(|failure| failure.contains("403"));
    let rejected = failures.iter().any(|failure| {
        let lowered = failure.to_lowercase();
        lowered.contains("precondition check failed")
            || lowered.contains("failed_precondition")
            || lowered.contains("failedprecondition")
            || lowered.contains("invalid argument")
            || lowered.contains("badrequest")
    });
    if bot_check {
        return format!(
            "YouTube blocked this server IP for {video_id} (bot check / login required). Use a clean residential egress IP or proxy, and verify YouTube OAuth/poToken config. Clients tried: {joined}"
        );
    }
    if all_403 {
        return format!(
            "YouTube returned 403 for all clients on {video_id} (likely IP/rate block). Use a different egress IP or proxy. Clients tried: {joined}"
        );
    }
    if rejected {
        return format!(
            "YouTube rejected the request for {video_id} (stale client version or mismatched OAuth credentials). Update the plugin or adjust its client/OAuth config. Clients tried: {joined}"
        );
    }
    format!("No playable YouTube stream found for {video_id}. Clients tried: {joined}")
}

#[cfg(test)]
mod tests {
    use super::{collect_candidates, is_sabr_only, no_stream_error, probe_range};
    use serde_json::json;

    #[test]
    fn detects_sabr_only_player_response() {
        let value = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 130_000 }
                ],
                "serverAbrStreamingUrl": "https://rr1.example/sabr"
            }
        });
        assert!(is_sabr_only(&value));
        assert!(collect_candidates(&value).is_none());

        let direct = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 130_000, "url": "https://example.com/a" }
                ],
                "serverAbrStreamingUrl": "https://rr1.example/sabr"
            }
        });
        assert!(!is_sabr_only(&direct));
    }

    #[test]
    fn reports_rejected_request_hint() {
        let message = no_stream_error(
            "abc",
            &[
                "ANDROID: fetch_player=HTTP 400 Bad Request body={\"error\":{\"message\":\"Precondition check failed.\"}}".into(),
                "ANDROID_VR: fetch_player=HTTP 400 Bad Request body={\"error\":{\"message\":\"Request contains an invalid argument.\",\"reason\":\"badRequest\"}}".into(),
            ],
        );
        assert!(message.contains("stale client version or mismatched OAuth credentials"));
    }

    #[test]
    fn prefers_audio_only_webm_over_muxed_formats() {
        let value = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 128_000, "url": "https://example.com/a" },
                    { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 130_000, "url": "https://example.com/b" }
                ],
                "formats": [
                    { "itag": 18, "mimeType": "video/mp4; codecs=\"avc1.42001E, mp4a.40.2\"", "bitrate": 700_000, "url": "https://example.com/c" }
                ]
            }
        });

        let candidate = collect_candidates(&value).expect("candidate");
        assert_eq!(candidate.itag, Some(251));
        assert!(candidate.mime.starts_with("audio/"));
        assert_eq!(candidate.kind, "adaptive");
    }

    #[test]
    fn prefers_audio_only_mp4_over_muxed_formats() {
        let value = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 128_000, "url": "https://example.com/a" }
                ],
                "formats": [
                    { "itag": 18, "mimeType": "video/mp4; codecs=\"avc1.42001E, mp4a.40.2\"", "bitrate": 700_000, "url": "https://example.com/c" }
                ]
            }
        });

        let candidate = collect_candidates(&value).expect("candidate");
        assert_eq!(candidate.itag, Some(140));
        assert_eq!(candidate.ext, "mp4");
    }

    #[test]
    fn falls_back_to_muxed_formats() {
        let value = json!({
            "streamingData": {
                "formats": [
                    { "itag": 18, "mimeType": "video/mp4; codecs=\"avc1.42001E, mp4a.40.2\"", "bitrate": 700_000, "url": "https://example.com/c" }
                ]
            }
        });

        let candidate = collect_candidates(&value).expect("candidate");
        assert_eq!(candidate.itag, Some(18));
        assert_eq!(candidate.kind, "formats");
    }

    #[test]
    fn probes_bounded_tail_when_length_is_known() {
        assert_eq!(
            probe_range("https://rr.example/videoplayback?clen=2959581&itag=251"),
            "bytes=2958557-2959580"
        );
        assert_eq!(
            probe_range("https://rr.example/videoplayback?clen=512"),
            "bytes=0-511"
        );
    }

    #[test]
    fn probes_start_when_length_is_missing_or_invalid() {
        assert_eq!(
            probe_range("https://rr.example/videoplayback?clen=0"),
            "bytes=0-1023"
        );
        assert_eq!(
            probe_range("https://rr.example/videoplayback"),
            "bytes=0-1023"
        );
    }
}
