use crate::config::Toggle;
use serde_json::{Value, json};

pub const WEB_PLAYER_PARAMS: &str = "2AMB";
pub const MOBILE_PLAYER_PARAMS: &str = "CgIIAdgDAQ%3D%3D";
pub const DEFAULT_EMBED_URL: &str = "https://google.com";

#[derive(Debug, Clone, Copy)]
pub struct ClientSpec {
    pub client_name: &'static str,
    pub client_name_id: &'static str,
    pub client_version: &'static str,
    pub user_agent: &'static str,
    pub player_params: &'static str,
    pub require_player_script: Toggle,
    pub supports_oauth: Toggle,
    pub is_embedded: Toggle,
    pub supports_video_loading: Toggle,
    pub supports_search: Toggle,
    pub supports_playlist: Toggle,
    pub use_oembed_fallback: Toggle,
    pub is_web_origin: Toggle,
}

pub fn get_client_spec(name: &str) -> ClientSpec {
    match name {
        "MUSIC" | "MWEB" | "WEBEMBEDDED" | "WEB_SAFARI" => web_client_spec(name),
        "ANDROID_MUSIC" | "ANDROID" | "ANDROID_VR" | "IOS" | "VISIONOS" => mobile_client_spec(name),
        _ => tv_client_spec(name),
    }
}

fn web_client_spec(name: &str) -> ClientSpec {
    match name {
        "MUSIC" => ClientSpec {
            client_name: "WEB_REMIX",
            client_name_id: "67",
            client_version: "1.20261016.01.00",
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            player_params: WEB_PLAYER_PARAMS,
            require_player_script: Toggle(true),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(false),
            supports_search: Toggle(false),
            supports_playlist: Toggle(false),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(true),
        },
        "MWEB" => ClientSpec {
            client_name: "MWEB",
            client_name_id: "2",
            client_version: "2.20261016.01.00",
            user_agent: "Mozilla/5.0 (iPad; CPU OS 16_7_10 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/16.6 Mobile/15E148 Safari/604.1,gzip(gfe)",
            player_params: MOBILE_PLAYER_PARAMS,
            require_player_script: Toggle(true),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(true),
            supports_playlist: Toggle(true),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(true),
        },
        "WEBEMBEDDED" => ClientSpec {
            client_name: "WEB_EMBEDDED_PLAYER",
            client_name_id: "56",
            client_version: "2.20261016.01.00",
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            player_params: WEB_PLAYER_PARAMS,
            require_player_script: Toggle(true),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(true),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(false),
            supports_playlist: Toggle(false),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(true),
        },
        "WEB_SAFARI" => ClientSpec {
            client_name: "WEB",
            client_name_id: "1",
            client_version: "2.20261016.01.00",
            user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15,gzip(gfe)",
            player_params: WEB_PLAYER_PARAMS,
            require_player_script: Toggle(true),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(true),
            supports_playlist: Toggle(true),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(true),
        },
        _ => ClientSpec {
            client_name: "WEB",
            client_name_id: "1",
            client_version: "2.20261016.01.00",
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            player_params: WEB_PLAYER_PARAMS,
            require_player_script: Toggle(true),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(true),
            supports_playlist: Toggle(true),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(true),
        },
    }
}

fn mobile_client_spec(name: &str) -> ClientSpec {
    match name {
        "ANDROID_MUSIC" => ClientSpec {
            client_name: "ANDROID_MUSIC",
            client_name_id: "21",
            client_version: "7.27.52",
            user_agent: "com.google.android.apps.youtube.music/7.27.52 (Linux; U; Android 14) gzip",
            player_params: MOBILE_PLAYER_PARAMS,
            require_player_script: Toggle(false),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(true),
            supports_playlist: Toggle(false),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(false),
        },
        "ANDROID" => ClientSpec {
            client_name: "ANDROID",
            client_name_id: "3",
            client_version: "19.29.35",
            user_agent: "com.google.android.youtube/19.29.35 (Linux; U; Android 14) gzip",
            player_params: "",
            require_player_script: Toggle(false),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(true),
            supports_playlist: Toggle(true),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(false),
        },
        "ANDROID_VR" => ClientSpec {
            client_name: "ANDROID_VR",
            client_name_id: "28",
            client_version: "1.64.34",
            user_agent: "com.google.android.apps.youtube.vr.pico/1.64.34 (Linux; U; Android 10; en_US; A8110 Build/5.13.7) gzip",
            player_params: "",
            require_player_script: Toggle(false),
            supports_oauth: Toggle(true),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(true),
            supports_playlist: Toggle(true),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(false),
        },
        "IOS" => ClientSpec {
            client_name: "IOS",
            client_name_id: "5",
            client_version: "21.26.4",
            user_agent: "com.google.ios.youtube/21.26.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
            player_params: WEB_PLAYER_PARAMS,
            require_player_script: Toggle(false),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(true),
            supports_playlist: Toggle(true),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(false),
        },
        "VISIONOS" => ClientSpec {
            client_name: "VISIONOS",
            client_name_id: "85",
            client_version: "1.02",
            user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
            player_params: WEB_PLAYER_PARAMS,
            require_player_script: Toggle(false),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(false),
            supports_playlist: Toggle(false),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(false),
        },
        _ => web_client_spec(name),
    }
}

fn tv_client_spec(name: &str) -> ClientSpec {
    match name {
        "TVHTML5" | "TV" => ClientSpec {
            client_name: "TVHTML5",
            client_name_id: "7",
            client_version: "7.20250319.10.00",
            user_agent: "Mozilla/5.0 (PlayStation; PlayStation 4/12.00) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/16.0 Safari/605.1.15",
            player_params: WEB_PLAYER_PARAMS,
            require_player_script: Toggle(true),
            supports_oauth: Toggle(true),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(false),
            supports_playlist: Toggle(false),
            use_oembed_fallback: Toggle(true),
            is_web_origin: Toggle(true),
        },
        "TVHTML5_SIMPLY" => ClientSpec {
            client_name: "TVHTML5_SIMPLY",
            client_name_id: "75",
            client_version: "1.0",
            user_agent: "Mozilla/5.0 (PlayStation; PlayStation 4/12.00) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/16.0 Safari/605.1.15",
            player_params: WEB_PLAYER_PARAMS,
            require_player_script: Toggle(true),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(true),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(false),
            supports_playlist: Toggle(false),
            use_oembed_fallback: Toggle(false),
            is_web_origin: Toggle(true),
        },
        "TV_SAMSUNG" => ClientSpec {
            client_name: "TVHTML5",
            client_name_id: "7",
            client_version: "5.20260707",
            user_agent: "Mozilla/5.0 (SMART-TV; Linux; Tizen 2.4.0) AppleWebKit/538.1 (KHTML, like Gecko) Version/2.4.0 TV Safari/538.1",
            player_params: WEB_PLAYER_PARAMS,
            require_player_script: Toggle(true),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(true),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(false),
            supports_playlist: Toggle(false),
            use_oembed_fallback: Toggle(true),
            is_web_origin: Toggle(true),
        },
        "TV_TCL" => ClientSpec {
            client_name: "TVHTML5",
            client_name_id: "7",
            client_version: "7.20260707.07.00",
            user_agent: "Mozilla/5.0 (ChromiumStylePlatform) Cobalt/25.lts.30.1034943-gold (unlike Gecko), TCL_BeyondTV_Android_11/Unknown (TCL, BeyondTV)",
            player_params: WEB_PLAYER_PARAMS,
            require_player_script: Toggle(true),
            supports_oauth: Toggle(false),
            is_embedded: Toggle(false),
            supports_video_loading: Toggle(true),
            supports_search: Toggle(false),
            supports_playlist: Toggle(false),
            use_oembed_fallback: Toggle(true),
            is_web_origin: Toggle(true),
        },
        _ => web_client_spec(name),
    }
}

pub fn build_client_context(
    name: &str,
    spec: ClientSpec,
    visitor_data: Option<&str>,
    dynamic_web_version: Option<&str>,
) -> Value {
    let version = if name == "WEB" {
        dynamic_web_version.unwrap_or(spec.client_version)
    } else {
        spec.client_version
    };

    let mut client = match name {
        "ANDROID" | "ANDROID_MUSIC" => json!({
            "clientName": spec.client_name,
            "clientVersion": version,
            "androidSdkVersion": 34,
            "osName": "Android",
            "osVersion": "14",
            "hl": "en",
            "gl": "US"
        }),
        "ANDROID_VR" => json!({
            "clientName": spec.client_name,
            "clientVersion": version,
            "androidSdkVersion": 29,
            "deviceMake": "Pico",
            "deviceModel": "A8110",
            "osName": "Android",
            "osVersion": "10",
            "hl": "en",
            "gl": "US"
        }),
        "VISIONOS" => json!({
            "clientName": spec.client_name,
            "clientVersion": version,
            "deviceMake": "Apple",
            "deviceModel": "RealityDevice17,1",
            "osName": "visionOS",
            "osVersion": "26.5.23O471",
            "hl": "en",
            "gl": "US"
        }),
        "TV_SAMSUNG" => json!({
            "clientName": spec.client_name,
            "clientVersion": version,
            "deviceMake": "Samsung",
            "deviceModel": "UKS9800",
            "osName": "Tizen",
            "osVersion": "2.4.0",
            "hl": "en",
            "gl": "US"
        }),
        "TV_TCL" => json!({
            "clientName": spec.client_name,
            "clientVersion": version,
            "deviceMake": "TCL",
            "deviceModel": "BeyondTV",
            "osName": "Android",
            "osVersion": "11",
            "hl": "en",
            "gl": "US"
        }),
        _ => json!({
            "clientName": spec.client_name,
            "clientVersion": version,
            "hl": "en",
            "gl": "US"
        }),
    };

    if let Some(vd) = visitor_data
        && let Some(obj) = client.as_object_mut()
    {
        obj.insert("visitorData".into(), Value::String(vd.to_string()));
    }

    client
}
