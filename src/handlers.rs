use crate::cipher::{CipherManager, parse_signature_cipher};
use crate::clients::{ClientSpec, build_client_context, get_client_spec};
use crate::config::YtConfig;
use crate::innertube::{YtState, fetch_oembed_metadata, fetch_player};
use crate::remote::resolve_url_remote;
use serde_json::{Value, json};

const MUSIC_SEARCH_PARAMS: &str = "Eg-KAQwIARAAGAAgACgAMABqChADEAQQCRAFEAo=";

pub fn extract_video_id(input: &str) -> Option<String> {
    if let Some(rest) = input
        .strip_prefix("https://youtu.be/")
        .or_else(|| input.strip_prefix("http://youtu.be/"))
    {
        return rest.split(['?', '&', '/']).next().map(str::to_string);
    }
    if let Ok(parsed) = url::Url::parse(input)
        && parsed.host_str().is_some_and(|h| h.contains("youtube.com"))
    {
        return parsed
            .query_pairs()
            .find(|(k, _)| k == "v")
            .map(|(_, v)| v.into_owned());
    }
    None
}

pub fn extract_playlist_id(input: &str) -> Option<String> {
    if let Ok(parsed) = url::Url::parse(input)
        && parsed.host_str().is_some_and(|h| h.contains("youtube.com"))
    {
        return parsed
            .query_pairs()
            .find(|(k, _)| k == "list")
            .map(|(_, v)| v.into_owned());
    }
    None
}

pub fn parse_duration_ms(text: &str) -> u64 {
    let parts: Vec<u64> = text
        .split(':')
        .filter_map(|p| p.trim().parse::<u64>().ok())
        .collect();
    match parts.as_slice() {
        [s] => s * 1000,
        [m, s] => (m * 60 + s) * 1000,
        [h, m, s] => (h * 3600 + m * 60 + s) * 1000,
        _ => 0,
    }
}

fn extract_artwork_url(val: &Value) -> Option<String> {
    val.pointer("/thumbnail/thumbnails")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.last())
        .and_then(|t| t.get("url"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

fn upgrade_artwork_url(vid: &str, artwork_url: Option<&str>) -> String {
    if let Some(url) = artwork_url {
        if url.contains("googleusercontent.com")
            && let Some(idx) = url.find("=w")
        {
            return format!("{}=w544-h544-l90-rj", &url[..idx]);
        }
        if !url.contains("ytimg.com") {
            return url.to_string();
        }
    }
    format!("https://i.ytimg.com/vi/{vid}/maxresdefault.jpg")
}

fn build_track_json(
    vid: &str,
    title: &str,
    author: &str,
    length_ms: u64,
    is_stream: bool,
    artwork_url: Option<&str>,
) -> Value {
    let high_res_artwork = upgrade_artwork_url(vid, artwork_url);
    json!({
        "encoded": "",
        "info": {
            "identifier": vid,
            "isSeekable": !is_stream,
            "author": author,
            "length": length_ms,
            "isStream": is_stream,
            "position": 0,
            "title": title,
            "uri": format!("https://www.youtube.com/watch?v={vid}"),
            "artworkUrl": high_res_artwork,
            "sourceName": "youtube"
        }
    })
}

fn collect_music_renderers(val: &Value, out: &mut Vec<Value>) {
    match val {
        Value::Object(map) => {
            if let Some(mr) = map.get("musicResponsiveListItemRenderer")
                && let Some(cols) = mr.get("flexColumns").and_then(|v| v.as_array())
                && let Some(meta) = cols
                    .first()
                    .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs/0"))
                && let Some(vid) = meta
                    .pointer("/navigationEndpoint/watchEndpoint/videoId")
                    .and_then(|v| v.as_str())
            {
                let title = meta.get("text").and_then(|v| v.as_str()).unwrap_or("Unknown");
                let runs = cols
                    .get(1)
                    .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
                    .and_then(|v| v.as_array());
                let author = runs
                    .and_then(|r| r.first())
                    .and_then(|r| r.get("text"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown");
                let length_ms = runs
                    .and_then(|r| r.last())
                    .filter(|r| r.get("navigationEndpoint").is_none())
                    .and_then(|r| r.get("text"))
                    .and_then(|v| v.as_str())
                    .map_or(0, parse_duration_ms);
                let artwork = mr
                    .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.last())
                    .and_then(|t| t.get("url"))
                    .and_then(|v| v.as_str());
                out.push(build_track_json(vid, title, author, length_ms, false, artwork));
            }
            for v in map.values() {
                collect_music_renderers(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_music_renderers(v, out);
            }
        }
        _ => {}
    }
}

fn collect_video_renderers(val: &Value, out: &mut Vec<Value>) {
    match val {
        Value::Object(map) => {
            for key in [
                "videoRenderer",
                "playlistVideoRenderer",
                "playlistPanelVideoRenderer",
            ] {
                if let Some(vr) = map.get(key)
                    && let Some(vid) = vr.get("videoId").and_then(|v| v.as_str())
                {
                    let title = vr
                        .pointer("/title/runs/0/text")
                        .or_else(|| vr.pointer("/title/simpleText"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("Unknown");
                    let author = vr
                        .pointer("/ownerText/runs/0/text")
                        .or_else(|| vr.pointer("/shortBylineText/runs/0/text"))
                        .or_else(|| vr.pointer("/longBylineText/runs/0/text"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("Unknown");
                    let length_ms = vr
                        .pointer("/lengthText/simpleText")
                        .or_else(|| vr.pointer("/lengthText/runs/0/text"))
                        .and_then(|v| v.as_str())
                        .map(parse_duration_ms)
                        .or_else(|| {
                            vr.get("lengthSeconds")
                                .and_then(|v| v.as_str())
                                .and_then(|s| s.parse::<u64>().ok())
                                .map(|s| s * 1000)
                        })
                        .unwrap_or(0);
                    let artwork = extract_artwork_url(vr);
                    out.push(build_track_json(
                        vid,
                        title,
                        author,
                        length_ms,
                        length_ms == 0,
                        artwork.as_deref(),
                    ));
                }
            }
            for v in map.values() {
                collect_video_renderers(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_video_renderers(v, out);
            }
        }
        _ => {}
    }
}

fn extract_continuation_token(val: &Value) -> Option<String> {
    match val {
        Value::Object(map) => {
            if let Some(cir) = map.get("continuationItemRenderer") {
                if let Some(tok) = cir
                    .pointer("/continuationEndpoint/continuationCommand/token")
                    .and_then(|v| v.as_str())
                {
                    return Some(tok.to_string());
                }
                if let Some(tok) = cir
                    .pointer("/continuationEndpoint/commandExecutorCommand/commands/1/continuationCommand/token")
                    .and_then(|v| v.as_str())
                {
                    return Some(tok.to_string());
                }
            }
            map.values().find_map(extract_continuation_token)
        }
        Value::Array(arr) => arr.iter().find_map(extract_continuation_token),
        _ => None,
    }
}

pub async fn handle_load_item(
    http: &reqwest::Client,
    state: &YtState,
    cfg: &YtConfig,
    identifier: &str,
) -> Result<Value, String> {
    if !cfg.enabled {
        return Ok(Value::Null);
    }

    if let Some(query) = identifier
        .strip_prefix("ytsearch:")
        .or_else(|| identifier.strip_prefix("ytmsearch:"))
    {
        if !cfg.allow_search {
            return Ok(json!({ "loadType": "empty", "data": {} }));
        }
        let is_music = identifier.starts_with("ytmsearch:");
        let client_name = if is_music {
            "MUSIC"
        } else {
            cfg.clients
                .iter()
                .find(|c| cfg.client_allows_search(c) && get_client_spec(c).supports_search)
                .map_or("WEB", String::as_str)
        };
        let spec = get_client_spec(client_name);
        let visitor_data = state.get_visitor_data(http).await;
        let mut body = json!({
            "context": { "client": build_client_context(client_name, spec, visitor_data.as_deref(), None) },
            "query": query
        });
        if is_music && let Some(obj) = body.as_object_mut() {
            obj.insert("params".into(), Value::String(MUSIC_SEARCH_PARAMS.into()));
        }
        let search_url = if is_music {
            "https://music.youtube.com/youtubei/v1/search?prettyPrint=false"
        } else {
            "https://www.youtube.com/youtubei/v1/search?prettyPrint=false"
        };
        let mut req = http
            .post(search_url)
            .header(reqwest::header::USER_AGENT, spec.user_agent);
        if let Some(vd) = &visitor_data {
            req = req.header("X-Goog-Visitor-Id", vd.as_str());
        }
        if is_music {
            req = req.header(reqwest::header::REFERER, "https://music.youtube.com/");
        }
        let resp: Value = req
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;

        let mut tracks = Vec::new();
        if is_music {
            collect_music_renderers(&resp, &mut tracks);
        }
        if tracks.is_empty() {
            collect_video_renderers(&resp, &mut tracks);
        }
        if tracks.is_empty() {
            return Ok(json!({ "loadType": "empty", "data": {} }));
        }
        return Ok(json!({ "loadType": "search", "data": tracks }));
    }

    if cfg.allow_direct_playlist_ids
        && let Some(list_id) = extract_playlist_id(identifier)
    {
        let client_name = cfg
            .clients
            .iter()
            .find(|c| cfg.client_allows_playlist(c) && get_client_spec(c).supports_playlist)
            .map_or("WEB", String::as_str);
        let spec = get_client_spec(client_name);
        let visitor_data = state.get_visitor_data(http).await;

        if list_id.starts_with("RD") {
            let mut body = json!({
                "context": { "client": build_client_context(client_name, spec, visitor_data.as_deref(), None) },
                "playlistId": list_id
            });
            if let Some(vid) = extract_video_id(identifier)
                && let Some(obj) = body.as_object_mut()
            {
                obj.insert("videoId".into(), Value::String(vid));
            }
            let mut req = http
                .post("https://www.youtube.com/youtubei/v1/next?prettyPrint=false")
                .header(reqwest::header::USER_AGENT, spec.user_agent);
            if let Some(vd) = &visitor_data {
                req = req.header("X-Goog-Visitor-Id", vd.as_str());
            }
            let resp: Value = req
                .json(&body)
                .send()
                .await
                .map_err(|e| e.to_string())?
                .json()
                .await
                .map_err(|e| e.to_string())?;
            let mut tracks = Vec::new();
            collect_video_renderers(&resp, &mut tracks);
            if tracks.is_empty() {
                return Ok(json!({ "loadType": "empty", "data": {} }));
            }
            let name = resp
                .pointer("/contents/twoColumnWatchNextResults/playlist/playlist/title")
                .and_then(|v| v.as_str())
                .unwrap_or("YouTube mix");
            return Ok(json!({
                "loadType": "playlist",
                "data": { "info": { "name": name, "selectedTrack": 0 }, "pluginInfo": {}, "tracks": tracks }
            }));
        }

        let body = json!({
            "context": { "client": build_client_context(client_name, spec, visitor_data.as_deref(), None) },
            "browseId": format!("VL{list_id}")
        });
        let mut req = http
            .post("https://www.youtube.com/youtubei/v1/browse?prettyPrint=false")
            .header(reqwest::header::USER_AGENT, spec.user_agent);
        if let Some(vd) = &visitor_data {
            req = req.header("X-Goog-Visitor-Id", vd.as_str());
        }
        let resp: Value = req
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let mut tracks = Vec::new();
        collect_video_renderers(&resp, &mut tracks);
        let mut continuation = extract_continuation_token(&resp);
        for _ in 0..5 {
            let Some(token) = continuation.take() else {
                break;
            };
            let cont_body = json!({
                "context": { "client": build_client_context(client_name, spec, visitor_data.as_deref(), None) },
                "continuation": token
            });
            let mut cont_req = http
                .post("https://www.youtube.com/youtubei/v1/browse?prettyPrint=false")
                .header(reqwest::header::USER_AGENT, spec.user_agent);
            if let Some(vd) = &visitor_data {
                cont_req = cont_req.header("X-Goog-Visitor-Id", vd.as_str());
            }
            let Ok(cont_res) = cont_req.json(&cont_body).send().await else {
                break;
            };
            let Ok(cont_json) = cont_res.json::<Value>().await else {
                break;
            };
            collect_video_renderers(&cont_json, &mut tracks);
            continuation = extract_continuation_token(&cont_json);
        }
        if tracks.is_empty() {
            return Ok(json!({ "loadType": "empty", "data": {} }));
        }
        let name = resp
            .pointer("/metadata/playlistMetadataRenderer/title")
            .and_then(|v| v.as_str())
            .unwrap_or("YouTube Playlist");
        return Ok(json!({
            "loadType": "playlist",
            "data": { "info": { "name": name, "selectedTrack": 0 }, "pluginInfo": {}, "tracks": tracks }
        }));
    }

    if cfg.allow_direct_video_ids
        && let Some(video_id) = extract_video_id(identifier)
    {
        let oauth_rt = cfg.oauth_refresh_token();
        for client_name in &cfg.clients {
            if !cfg.client_allows_video(client_name) {
                continue;
            }
            let spec = get_client_spec(client_name);
            if !spec.supports_video_loading {
                continue;
            }
            match fetch_player(
                http,
                state,
                client_name,
                &video_id,
                oauth_rt,
                cfg.remote_cipher.as_ref(),
                cfg.remote_pot.as_ref(),
            )
            .await
            {
                Ok(json_val) => {
                    let status = json_val
                        .pointer("/playabilityStatus/status")
                        .and_then(|s| s.as_str())
                        .unwrap_or("UNKNOWN");
                    if status == "OK" {
                        let details = &json_val["videoDetails"];
                        let mut title = details["title"].as_str().unwrap_or("").to_string();
                        let mut author = details["author"].as_str().unwrap_or("").to_string();
                        if spec.use_oembed_fallback
                            && (title.is_empty() || author.is_empty())
                            && let Some((oe_title, oe_author)) =
                                fetch_oembed_metadata(http, &video_id).await
                        {
                            if title.is_empty() {
                                title = oe_title;
                            }
                            if author.is_empty() {
                                author = oe_author;
                            }
                        }
                        if title.is_empty() {
                            title = "Unknown".to_string();
                        }
                        if author.is_empty() {
                            author = "Unknown".to_string();
                        }
                        let length_ms = details["lengthSeconds"]
                            .as_str()
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(0)
                            * 1000;
                        let is_live = details["isLive"].as_bool().unwrap_or(false);
                        let artwork = extract_artwork_url(details);
                        return Ok(json!({
                            "loadType": "track",
                            "data": build_track_json(&video_id, &title, &author, length_ms, is_live, artwork.as_deref())
                        }));
                    } else if cfg.debug {
                        let reason = json_val
                            .pointer("/playabilityStatus/reason")
                            .and_then(|s| s.as_str())
                            .unwrap_or("");
                        eprintln!(
                            "[cantus-yt] load_item client={client_name} video={video_id} status={status} reason={reason}"
                        );
                    }
                }
                Err(e) if cfg.debug => {
                    eprintln!("[cantus-yt] load_item client={client_name} video={video_id} err={e}");
                }
                Err(_) => {}
            }
        }
        return Ok(json!({ "loadType": "empty", "data": {} }));
    }

    Ok(Value::Null)
}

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
    let resp = req.send().await.map_err(|e| format!("request error: {e}"))?;
    let status = resp.status();
    if status.is_success() {
        Ok(())
    } else {
        Err(format!("HTTP {status}"))
    }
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
        let json_val = match fetch_player(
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
                    eprintln!("[cantus-yt] open_stream client={client_name} video={video_id} fetch_player_err={e}");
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

        struct StreamCandidate {
            bitrate: u64,
            url: String,
            enc_sig: Option<String>,
            sig_key: Option<String>,
            ext: String,
        }
        let mut best_mp4: Option<StreamCandidate> = None;
        let mut best_other: Option<StreamCandidate> = None;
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
                let bitrate = f.get("bitrate").and_then(serde_json::Value::as_u64).unwrap_or(0);
                let is_mp4 = mime.contains("mp4");
                let ext = if mime.contains("webm") { "mkv" } else { "mp4" };
                let target = if is_mp4 { &mut best_mp4 } else { &mut best_other };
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
            if best_mp4.is_some() || best_other.is_some() {
                break;
            }
        }
        let Some(StreamCandidate {
            url: raw_url,
            enc_sig,
            sig_key,
            ext,
            ..
        }) = best_mp4.or(best_other)
        else {
            failures.push(format!("{client_name}: no audio formats"));
            continue;
        };
        let url = if spec.require_player_script || enc_sig.is_some() {
            match cipher.get_or_resolve_player_url("https://www.youtube.com").await {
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
                                    eprintln!("[cantus-yt] remoteCipher client={client_name} err={e}, falling back to local QuickJS");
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
                                    eprintln!("[cantus-yt] local QuickJS cipher client={client_name} err={e}");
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
        match probe_stream_url(http, &url, spec).await {
            Ok(()) => {
                if cfg.debug {
                    eprintln!("[cantus-yt] open_stream selected client={client_name} video={video_id} ext={ext}");
                }
                let mut headers = serde_json::Map::new();
                headers.insert("User-Agent".into(), Value::String(spec.user_agent.to_string()));
                if spec.is_web_origin {
                    headers.insert("Origin".into(), Value::String("https://www.youtube.com".into()));
                    headers.insert("Referer".into(), Value::String("https://www.youtube.com/".into()));
                }
                return Ok(json!({
                    "url": url,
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
    Err(format!(
        "no playable audio stream found for {video_id}: {}",
        failures.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_video_id() {
        assert_eq!(
            extract_video_id("https://www.youtube.com/watch?v=WSDBj5M1bL4").as_deref(),
            Some("WSDBj5M1bL4")
        );
        assert_eq!(
            extract_video_id("https://youtu.be/WSDBj5M1bL4?t=10").as_deref(),
            Some("WSDBj5M1bL4")
        );
        assert_eq!(extract_video_id("https://example.com/watch?v=123"), None);
    }

    #[test]
    fn test_extract_playlist_id() {
        assert_eq!(
            extract_playlist_id("https://www.youtube.com/playlist?list=PL12345").as_deref(),
            Some("PL12345")
        );
    }

    #[test]
    fn test_parse_duration_ms() {
        assert_eq!(parse_duration_ms("3:45"), 225_000);
        assert_eq!(parse_duration_ms("1:02:03"), 3_723_000);
    }
}
