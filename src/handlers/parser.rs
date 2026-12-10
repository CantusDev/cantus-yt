use super::parse_duration_ms;
use serde_json::{Value, json};

pub(super) fn extract_artwork_url(val: &Value) -> Option<String> {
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

pub(super) fn build_track_json(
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

pub(super) fn collect_music_renderers(val: &Value, out: &mut Vec<Value>) {
    match val {
        Value::Object(map) => {
            if let Some(mr) = map.get("musicResponsiveListItemRenderer")
                && let Some(cols) = mr.get("flexColumns").and_then(|v| v.as_array())
                && let Some(meta) = cols.first().and_then(|c| {
                    c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs/0")
                })
                && let Some(vid) = meta
                    .pointer("/navigationEndpoint/watchEndpoint/videoId")
                    .and_then(|v| v.as_str())
            {
                let title = meta
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown");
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
                out.push(build_track_json(
                    vid, title, author, length_ms, false, artwork,
                ));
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

pub(super) fn collect_video_renderers(val: &Value, out: &mut Vec<Value>) {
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

pub(super) fn extract_continuation_token(val: &Value) -> Option<String> {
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
