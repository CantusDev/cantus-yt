mod parser;
mod stream;

pub use stream::handle_open_stream;

use crate::clients::{build_client_context, get_client_spec};
use crate::config::YtConfig;
use crate::innertube::{YtState, fetch_oembed_metadata, fetch_player};
use parser::{
    build_track_json, collect_music_renderers, collect_video_renderers, extract_artwork_url,
    extract_continuation_token,
};
use serde_json::{Value, json};

const SEARCH_PARAMS: &str = "EgIQAfABAQ==";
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
        let search_clients: Vec<String> = if is_music {
            vec!["MUSIC".to_string()]
        } else {
            let mut list: Vec<String> = cfg
                .clients
                .iter()
                .filter(|c| cfg.client_allows_search(c) && get_client_spec(c).supports_search)
                .cloned()
                .collect();
            for fallback in ["WEB", "MWEB", "ANDROID", "ANDROID_MUSIC", "WEB_SAFARI"] {
                if !list.iter().any(|c| c == fallback) {
                    list.push(fallback.to_string());
                }
            }
            if list.is_empty() {
                list.push("WEB".to_string());
            }
            list
        };
        let visitor_data = state.get_visitor_data(http).await;
        for client_name in search_clients {
            let spec = get_client_spec(&client_name);
            let mut body = json!({
                "context": { "client": build_client_context(&client_name, spec, visitor_data.as_deref(), None) },
                "query": query
            });
            if let Some(obj) = body.as_object_mut() {
                let params = if is_music {
                    MUSIC_SEARCH_PARAMS
                } else {
                    SEARCH_PARAMS
                };
                obj.insert("params".into(), Value::String(params.into()));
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
            let Ok(resp) = req.json(&body).send().await else {
                continue;
            };
            let Ok(resp) = resp.json::<Value>().await else {
                continue;
            };

            let mut tracks = Vec::new();
            if is_music {
                collect_music_renderers(&resp, &mut tracks);
            }
            if tracks.is_empty() {
                collect_video_renderers(&resp, &mut tracks);
            }
            if !tracks.is_empty() {
                return Ok(json!({ "loadType": "search", "data": tracks }));
            }
            if cfg.debug {
                eprintln!(
                    "[cantus-yt] search client={client_name} query={query} returned 0 tracks"
                );
            }
        }
        return Ok(json!({ "loadType": "empty", "data": {} }));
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
                Ok((json_val, _po_token)) => {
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
                    eprintln!(
                        "[cantus-yt] load_item client={client_name} video={video_id} err={e}"
                    );
                }
                Err(_) => {}
            }
        }
        return Ok(json!({ "loadType": "empty", "data": {} }));
    }

    Ok(Value::Null)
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
