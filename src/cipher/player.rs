use std::sync::OnceLock;

use crate::cipher::types::CipherError;

static STS_REGEX: OnceLock<regex::Regex> = OnceLock::new();
static PLAYER_HASH_REGEX: OnceLock<regex::Regex> = OnceLock::new();
static WATCH_PLAYER_REGEX: OnceLock<regex::Regex> = OnceLock::new();

/// Dynamically resolves the latest active `YouTube` player script URL from `YouTube` endpoints.
pub async fn fetch_active_player_url(
    client: &reqwest::Client,
    base_url: &str,
) -> Result<String, CipherError> {
    let clean_base = base_url.trim_end_matches('/');

    let iframe_api_url = format!("{clean_base}/iframe_api");
    if let Ok(resp) = client.get(&iframe_api_url).send().await
        && resp.status().is_success()
        && let Ok(text) = resp.text().await
    {
        let unescaped = text.replace('\\', "");
        let re = PLAYER_HASH_REGEX
            .get_or_init(|| regex::Regex::new(r"/s/player/([a-zA-Z0-9_-]+)/").unwrap());
        if let Some(caps) = re.captures(&unescaped)
            && let Some(hash) = caps.get(1)
        {
            return Ok(format!(
                "{clean_base}/s/player/{}/player_ias.vflset/en_US/base.js",
                hash.as_str()
            ));
        }
    }

    let home_url = format!("{clean_base}/");
    if let Ok(resp) = client.get(&home_url).send().await
        && resp.status().is_success()
        && let Ok(text) = resp.text().await
    {
        let re = WATCH_PLAYER_REGEX.get_or_init(|| {
            regex::Regex::new(r"(/s/player/[a-zA-Z0-9_-]+/[^/]+\.vflset/[a-zA-Z0-9_]+/base\.js)")
                .unwrap()
        });
        if let Some(caps) = re.captures(&text)
            && let Some(path) = caps.get(1)
        {
            return Ok(format!("{clean_base}{}", path.as_str()));
        }
    }

    Err(CipherError::PlayerError(
        "failed to dynamically discover active player script URL".into(),
    ))
}

/// Normalizes raw player URLs (e.g. `/s/player/...` or `//www.youtube.com/...`).
pub fn normalize_player_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else if trimmed.starts_with('/') {
        format!("https://www.youtube.com{trimmed}")
    } else {
        format!("https://www.youtube.com/{trimmed}")
    }
}

/// Parses the STS (signature timestamp) integer from player script contents.
pub fn parse_sts_timestamp(player_script: &str) -> Result<String, CipherError> {
    let re = STS_REGEX
        .get_or_init(|| regex::Regex::new(r"(?:signatureTimestamp|sts)\s*:\s*(\d+)").unwrap());
    re.captures(player_script)
        .and_then(|caps| caps.get(1))
        .map(|m| m.as_str().to_string())
        .ok_or_else(|| {
            CipherError::PlayerError("could not find sts timestamp in player script".into())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_player_url() {
        assert_eq!(
            normalize_player_url("https://www.youtube.com/s/player/base.js"),
            "https://www.youtube.com/s/player/base.js"
        );
        assert_eq!(
            normalize_player_url("/s/player/base.js"),
            "https://www.youtube.com/s/player/base.js"
        );
        assert_eq!(
            normalize_player_url("//www.youtube.com/s/player/base.js"),
            "https://www.youtube.com/s/player/base.js"
        );
        assert_eq!(
            normalize_player_url("s/player/base.js"),
            "https://www.youtube.com/s/player/base.js"
        );
    }

    #[test]
    fn test_parse_sts_timestamp() {
        let script1 = r#"var a = { signatureTimestamp: 20745 };"#;
        assert_eq!(parse_sts_timestamp(script1).unwrap(), "20745");

        let script2 = r#"sts: 19800,"#;
        assert_eq!(parse_sts_timestamp(script2).unwrap(), "19800");

        let invalid = r#"var desc = "no timestamp here";"#;
        assert!(parse_sts_timestamp(invalid).is_err());
    }
}
