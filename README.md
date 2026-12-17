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

When `oauth.enabled = true`, `refreshToken = ""`, and `skipInitialization = false`, `cantus-yt` prints a Google device-flow URL (`https://www.google.com/device`) and code to `stderr`. After authorizing, save the printed `refreshToken` into `cantus.toml` so restarts reuse it automatically.

TV and Android VR use different OAuth clients and refresh tokens (same as Lavalink `youtube-source`). The legacy top-level `oauth.refreshToken` is still used for TV. To give `ANDROID_VR` its own token, add an `oauth.vr` block with `refreshToken = ""` and `skipInitialization = false`; after the device flow completes, save the printed VR token under `oauth.vr.refreshToken`.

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
enabled = false
refreshToken = ""
skipInitialization = false

# Optional Android VR OAuth client (PICO4). Different refresh token from TV.
# [plugins."cantus-yt".oauth.vr]
# refreshToken = ""
# skipInitialization = false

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
