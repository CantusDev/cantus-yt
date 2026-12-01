use url::Url;

use crate::cipher::types::{CipherError, SolveResult};

/// Parsed components from a `signatureCipher` query string (e.g. `s=...&sp=sig&url=...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSignatureCipher {
    pub stream_url: String,
    pub encrypted_sig: String,
    pub sig_key: String,
}

/// Parses a `signatureCipher` or `cipher` string into its URL, encrypted signature, and sig parameter key.
pub fn parse_signature_cipher(cipher_str: &str) -> Result<ParsedSignatureCipher, CipherError> {
    let mut url: Option<String> = None;
    let mut s: Option<String> = None;
    let mut sp: Option<String> = None;

    for (k, v) in url::form_urlencoded::parse(cipher_str.as_bytes()) {
        match k.as_ref() {
            "url" => url = Some(v.into_owned()),
            "s" => s = Some(v.into_owned()),
            "sp" => sp = Some(v.into_owned()),
            _ => {}
        }
    }

    let stream_url = url.ok_or(CipherError::MissingUrl)?;
    let encrypted_sig = s.ok_or(CipherError::MissingSignature)?;
    let sig_key = sp.unwrap_or_else(|| "sig".to_string());

    Ok(ParsedSignatureCipher {
        stream_url,
        encrypted_sig,
        sig_key,
    })
}

/// Assembles a final playable stream URL using resolved signature and n-parameters.
pub fn assemble_stream_url(
    stream_url: &str,
    sig_key: Option<&str>,
    solved: &SolveResult,
) -> Result<String, CipherError> {
    let mut parsed_url = Url::parse(stream_url)?;

    let pairs: Vec<(String, String)> = parsed_url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    parsed_url.set_query(None);
    let mut query = parsed_url.query_pairs_mut();
    let sig_param_key = sig_key.unwrap_or("sig");

    for (k, v) in pairs {
        if k == "s" {
            continue;
        }
        if k == "n"
            && let Some(ref resolved_n) = solved.n
        {
            query.append_pair("n", resolved_n);
            continue;
        }
        query.append_pair(&k, &v);
    }

    if let Some(ref resolved_sig) = solved.sig {
        query.append_pair(sig_param_key, resolved_sig);
    }

    drop(query);
    Ok(parsed_url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_signature_cipher_valid() {
        let cipher_str = "s=ENC12345&sp=signature&url=https%3A%2F%2Frr1.googlevideo.com%2Fvideoplayback%3Fexpire%3D123";
        let parsed = parse_signature_cipher(cipher_str).unwrap();

        assert_eq!(
            parsed.stream_url,
            "https://rr1.googlevideo.com/videoplayback?expire=123"
        );
        assert_eq!(parsed.encrypted_sig, "ENC12345");
        assert_eq!(parsed.sig_key, "signature");
    }

    #[test]
    fn test_parse_signature_cipher_default_sp() {
        let cipher_str = "s=ENC999&url=https%3A%2F%2Fexample.com%2Fstream";
        let parsed = parse_signature_cipher(cipher_str).unwrap();

        assert_eq!(parsed.sig_key, "sig");
        assert_eq!(parsed.encrypted_sig, "ENC999");
    }

    #[test]
    fn test_parse_signature_cipher_missing_fields() {
        let missing_s = "url=https%3A%2F%2Fexample.com";
        assert!(matches!(
            parse_signature_cipher(missing_s),
            Err(CipherError::MissingSignature)
        ));

        let missing_url = "s=ENC123";
        assert!(matches!(
            parse_signature_cipher(missing_url),
            Err(CipherError::MissingUrl)
        ));
    }

    #[test]
    fn test_assemble_stream_url() {
        let raw = "https://rr1.googlevideo.com/videoplayback?expire=12345&n=orig_n&s=enc_s";
        let solve_res = SolveResult {
            mode: "ejs".to_string(),
            n: Some("solved_n_param".to_string()),
            sig: Some("deciphered_sig_val".to_string()),
            resolved_url: None,
        };

        let assembled = assemble_stream_url(raw, Some("sig"), &solve_res).unwrap();
        let parsed = Url::parse(&assembled).unwrap();
        let query_map: std::collections::HashMap<_, _> =
            parsed.query_pairs().into_owned().collect();

        assert_eq!(query_map.get("n").unwrap(), "solved_n_param");
        assert_eq!(query_map.get("sig").unwrap(), "deciphered_sig_val");
        assert_eq!(query_map.get("expire").unwrap(), "12345");
        assert!(!query_map.contains_key("s"));
    }
}
