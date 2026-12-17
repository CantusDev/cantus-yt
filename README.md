<div align="center">

# cantus-yt

**youtube & yt music for cantus, minus the bloat.**

[![Rust](https://img.shields.io/badge/Rust-2024-000000?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Cantus](https://img.shields.io/badge/Cantus-Plugin-5865F2)](https://github.com/CantusDev/Cantus)
[![License](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE)

[Cipher & PoToken](#cipher--potoken) · [OAuth](#oauth-device-flow) · [Configuration](#configuration) · [Build](#build)

</div>

---

`cantus-yt` provides YouTube and YouTube Music search, track/playlist loading, and stream resolution across multiple InnerTube clients (`MUSIC`, `ANDROID_VR`, `VISIONOS`, `IOS`, `TVHTML5_SIMPLY`, `TV_SAMSUNG`, `WEBEMBEDDED`, `TV`, and more).

## Cipher & PoToken

Choose either a local JS sidecar or remote cipher/PoToken servers:

| Mode | Setup |
| --- | --- |
| **Local (`cantus-js-utils`)** | Place [`cantus-js-utils`](https://github.com/CantusDev/cantus-js-utils) next to the plugin binary (`./cantus-js-utils`) or set `CANTUS_JS_UTILS_CMD` — keeps `cantus-yt` free of embedded V8/QuickJS/C toolchains |
| **Remote** | Configure `[plugins."cantus-yt".remoteCipher]` ([yt-cipher](https://github.com/kikkia/yt-cipher) / LavaTools) and `[plugins."cantus-yt".remotePot]` ([webpo-generator](https://github.com/ashton045/webpo-generator) / LavaTools) |

## OAuth (Device Flow)

`oauth.enabled = true` is enough to enable OAuth. TV and Android VR are configured independently, exactly like Lavalink `youtube-source`: use `oauth.tv` for TV and `oauth.vr` for Android VR. Configure only the client(s) you actually use.

- If a client has a valid `refreshToken`, it is used directly and device flow is skipped.
- If a token is empty and `skipInitialization` is not `true`, `cantus-yt` prints a Google device-flow URL (`https://www.google.com/device`) and code to `stderr` for that client. After authorizing, save the printed `refreshToken` into that client's block so restarts reuse it automatically.
- If only TV is configured, Android VR simply runs without OAuth (and falls back to other clients if it fails), and vice versa.
- With `enabled = true` and neither `tv` nor `vr` configured, the TV device flow runs (same as `youtube-source`).
- The legacy top-level `oauth.refreshToken` is still accepted as the TV token for backward compatibility.

## Configuration

Add under `[plugins."cantus-yt"]` in `cantus.toml` and place the plugin folder in `plugins/cantus-yt/`.

<details>
<summary>View example cantus.toml configuration</summary>

```toml
[plugins."cantus-yt"]
enabled = true
allowSearch = true
allowDirectVideoIds = true
allowDirectPlaylistIds = true
clients = [
    "MUSIC",
    "ANDROID_VR",
    "VISIONOS",
    "IOS",
    "TVHTML5_SIMPLY",
    "TV_SAMSUNG",
    "WEBEMBEDDED",
    "TV",
    # Also supported: "ANDROID_MUSIC", "MWEB", "ANDROID", "TVHTML5", "TV_TCL", "WEB_SAFARI", "WEB"
]

[plugins."cantus-yt".oauth]
enabled = true

# TV and Android VR use different OAuth clients and refresh tokens
# (same as Lavalink youtube-source). Uncomment only the client(s) you use.
# Leave skipInitialization unset/false the first time to run device flow;
# after authorizing, paste the printed refreshToken and set
# skipInitialization = true (or omit it; a non-empty token skips
# initialization automatically).
#
# [plugins."cantus-yt".oauth.tv]
# refreshToken = "paste your TV refresh token here if applicable"
# skipInitialization = true
#
# [plugins."cantus-yt".oauth.vr]
# refreshToken = "paste your Android VR refresh token here if applicable"
# skipInitialization = true

[plugins."cantus-yt".remoteCipher]
url = "https://your-cipher-server.example.com"
password = "your-password"
userAgent = "Cantus"

[plugins."cantus-yt".remotePot]
url = "https://your-pot-server.example.com"
pass = "your-password"

# Optional per-client capability overrides:
# [plugins."cantus-yt".clientOptions.MUSIC]
# playback = true
# playlistLoading = true
# videoLoading = true
# searching = true
```

</details>

`enabled = false` makes `load_item` return empty; it does not stop the plugin
process or disable `open_stream`. `remotePot.pass` also accepts the key
`password`.

Log verbosity is not configured here. `cantus-yt` writes leveled lines to stderr
(`DEBUG`, `INFO`, `WARN`, `ERROR`) and the node forwards them to `logs/cantus.log`
under the `cantus::plugin` target. Control them with `pluginLevel` in `[logging]`
or `plugin = "..."` in `[logging.level]`.

## Build

```bash
cargo build --release
```

## Credits

Based on **[youtube-source](https://github.com/lavalink-devs/youtube-source)**.

## License

Licensed under **AGPL-3.0** — see [`LICENSE`](LICENSE).
