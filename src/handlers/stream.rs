use crate::cipher::{CipherManager, parse_signature_cipher};
use crate::clients::{ClientSpec, get_client_spec};
use crate::config::YtConfig;
use crate::innertube::{YtState, fetch_player};
use crate::remote::resolve_url_remote;
use serde_json::{Value, json};

async fn probe_stream_url(
    http: &reqwest::Client,
    url: &str,
    spec: ClientSpec,
) -> Result<(), String> {
    let mut req = http
        .get(url)
        .header(reqwest::header::USER_AGENT, spec.user_agent);
    if spec.is_web_origin {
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
        Err(format!("HTTP {status}"))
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
    if spec.is_web_origin {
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
    if spec.is_web_origin {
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

pub async fn handle_open_stream(
    http: &reqwest::Client,
    state: &YtState,
    cipher: &CipherManager,
    cfg: &YtConfig,
    video_id: &str,
) -> Result<Value, String> {
    let oauth_rt = cfg.oauth_refresh_token();
    let mut failures = Vec::new();
    for client_name in &cfg.clients {
        if !cfg.client_allows_playback(client_name) {
            continue;
        }
        let spec = get_client_spec(client_name);
        let (json_val, po_token) = match fetch_player(
            http,
            state,
            client_name,
            video_id,
            oauth_rt,
            cfg.remote_cipher.as_ref(),
            cfg.remote_pot.as_ref(),
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                failures.push(format!("{client_name}: fetch_player={e}"));
                if cfg.debug {
                    eprintln!(
                        "[cantus-yt] open_stream client={client_name} video={video_id} fetch_player_err={e}"
                    );
                }
                continue;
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
            failures.push(format!("{client_name}: {status} ({reason})"));
            if cfg.debug {
                eprintln!(
                    "[cantus-yt] open_stream client={client_name} video={video_id} status={status} reason={reason}"
                );
            }
            continue;
        }

        if json_val
            .pointer("/videoDetails/isLive")
            .and_then(Value::as_bool)
            == Some(true)
        {
            let Some(hls_url) = json_val
                .pointer("/streamingData/hlsManifestUrl")
                .and_then(Value::as_str)
            else {
                failures.push(format!("{client_name}: live stream missing hlsManifestUrl"));
                continue;
            };
            match probe_hls_url(http, hls_url, spec).await {
                Ok(()) => {
                    let mut headers = serde_json::Map::new();
                    headers.insert(
                        "User-Agent".into(),
                        Value::String(spec.user_agent.to_string()),
                    );
                    if spec.is_web_origin {
                        headers.insert(
                            "Origin".into(),
                            Value::String("https://www.youtube.com".into()),
                        );
                        headers.insert(
                            "Referer".into(),
                            Value::String("https://www.youtube.com/".into()),
                        );
                    }
                    return Ok(json!({
                        "url": hls_url,
                        "hint_ext": "ts",
                        "is_hls": true,
                        "headers": Value::Object(headers)
                    }));
                }
                Err(e) => {
                    failures.push(format!("{client_name}: hls probe {e}"));
                    continue;
                }
            }
        }

        struct StreamCandidate {
            bitrate: u64,
            url: String,
            enc_sig: Option<String>,
            sig_key: Option<String>,
            ext: String,
        }
        let mut best_webm: Option<StreamCandidate> = None;
        let mut best_mp4: Option<StreamCandidate> = None;
        for path in ["/streamingData/adaptiveFormats", "/streamingData/formats"] {
            let Some(formats) = json_val.pointer(path).and_then(|v| v.as_array()) else {
                continue;
            };
            for f in formats {
                let mime = f.get("mimeType").and_then(|v| v.as_str()).unwrap_or("");
                if !mime.starts_with("audio/") && path == "/streamingData/adaptiveFormats" {
                    continue;
                }
                let (raw_url, enc_sig, sig_key) =
                    if let Some(u) = f.get("url").and_then(|v| v.as_str()) {
                        (u.to_string(), None, None)
                    } else if let Some(sc) = f
                        .get("signatureCipher")
                        .or_else(|| f.get("cipher"))
                        .and_then(|v| v.as_str())
                    {
                        let Ok(parsed) = parse_signature_cipher(sc) else {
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
                let bitrate = f
                    .get("bitrate")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                let is_webm = mime.contains("webm");
                let ext = if is_webm { "webm" } else { "mp4" };
                let target = if is_webm {
                    &mut best_webm
                } else {
                    &mut best_mp4
                };
                if target.as_ref().is_none_or(|c| bitrate > c.bitrate) {
                    *target = Some(StreamCandidate {
                        bitrate,
                        url: raw_url,
                        enc_sig,
                        sig_key,
                        ext: ext.to_string(),
                    });
                }
            }
            if best_webm.is_some() || best_mp4.is_some() {
                break;
            }
        }
        let Some(StreamCandidate {
            url: raw_url,
            enc_sig,
            sig_key,
            ext,
            ..
        }) = best_webm.or(best_mp4)
        else {
            failures.push(format!("{client_name}: no audio formats"));
            continue;
        };
        let url = if spec.require_player_script || enc_sig.is_some() {
            match cipher
                .get_or_resolve_player_url("https://www.youtube.com")
                .await
            {
                Ok(player_url) => {
                    let remote_res = if let Some(rc) =
                        cfg.remote_cipher.as_ref().filter(|c| c.is_configured())
                    {
                        match resolve_url_remote(
                            http,
                            rc,
                            &raw_url,
                            &player_url,
                            enc_sig.as_deref(),
                            sig_key.as_deref(),
                        )
                        .await
                        {
                            Ok(u) => Some(u),
                            Err(e) => {
                                if cfg.debug {
                                    eprintln!(
                                        "[cantus-yt] remoteCipher client={client_name} err={e}, falling back to local QuickJS"
                                    );
                                }
                                None
                            }
                        }
                    } else {
                        None
                    };
                    match remote_res {
                        Some(u) => u,
                        None => match cipher
                            .resolve_stream_url(&player_url, &raw_url, enc_sig, sig_key, None)
                            .await
                        {
                            Ok(u) => u,
                            Err(e) => {
                                if cfg.debug {
                                    eprintln!(
                                        "[cantus-yt] local QuickJS cipher client={client_name} err={e}"
                                    );
                                }
                                raw_url
                            }
                        },
                    }
                }
                Err(e) => {
                    if cfg.debug {
                        eprintln!("[cantus-yt] player script resolve err={e}");
                    }
                    raw_url
                }
            }
        } else {
            raw_url
        };
        let playback_url = if spec.is_web_origin {
            po_token.as_deref().map_or_else(
                || url.clone(),
                |pot| {
                    url::Url::parse(&url).map_or_else(
                        |_| url.clone(),
                        |mut u| {
                            u.query_pairs_mut().append_pair("pot", pot);
                            u.to_string()
                        },
                    )
                },
            )
        } else {
            url.clone()
        };
        match probe_stream_url(http, &playback_url, spec).await {
            Ok(()) => {
                if cfg.debug {
                    eprintln!(
                        "[cantus-yt] open_stream selected client={client_name} video={video_id} ext={ext}"
                    );
                }
                let mut headers = serde_json::Map::new();
                headers.insert(
                    "User-Agent".into(),
                    Value::String(spec.user_agent.to_string()),
                );
                if spec.is_web_origin {
                    headers.insert(
                        "Origin".into(),
                        Value::String("https://www.youtube.com".into()),
                    );
                    headers.insert(
                        "Referer".into(),
                        Value::String("https://www.youtube.com/".into()),
                    );
                }
                return Ok(json!({
                    "url": playback_url,
                    "hint_ext": ext,
                    "headers": Value::Object(headers)
                }));
            }
            Err(e) => {
                failures.push(format!("{client_name}: probe {e}"));
                if cfg.debug {
                    eprintln!(
                        "[cantus-yt] open_stream client={client_name} video={video_id} probe failed ({e}), trying next client"
                    );
                }
            }
        }
    }
    let joined = failures.join("; ");
    let bot_check = failures.iter().any(|f| {
        let l = f.to_lowercase();
        l.contains("sign in to confirm") || l.contains("not a bot") || l.contains("login_required")
    });
    let all_403 = !failures.is_empty() && failures.iter().all(|f| f.contains("403"));
    if bot_check {
        return Err(format!(
            "YouTube blocked this server IP for {video_id} (bot check / login required). Use a clean residential egress IP or proxy, and verify YouTube OAuth/poToken config. Clients tried: {joined}"
        ));
    }
    if all_403 {
        return Err(format!(
            "YouTube returned 403 for all clients on {video_id} (likely IP/rate block). Use a different egress IP or proxy. Clients tried: {joined}"
        ));
    }
    Err(format!(
        "No playable YouTube stream found for {video_id}. Clients tried: {joined}"
    ))
}
