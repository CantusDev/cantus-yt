# cantus-yt

YouTube source plugin for **Cantus** (`ipc_stdio`). Handles InnerTube clients, OAuth2, `remoteCipher`, `remotePot`, and local QuickJS cipher solving out of the box.

> [!WARNING]
> Still in **alpha**, so expect rough edges here and there. Found a bug? Open an issue at [github.com/CantusDev/cantus-yt/issues](https://github.com/CantusDev/cantus-yt/issues).

## Install

1. Put the `cantus-yt` binary and `plugin.toml` inside `plugins/cantus-yt/`.
2. Add the config below to your `cantus.toml`.

## Example Config (`cantus.toml`)

```toml
[plugins.cantus-yt]
enabled = true
debug = false
allowSearch = true
allowDirectVideoIds = true
allowDirectPlaylistIds = true
clients = [
    "MUSIC",
    "TVHTML5_SIMPLY",
    "TV_SAMSUNG",
    "TV_TCL",
    "VISIONOS",
    "WEBEMBEDDED",
    "WEB_SAFARI",
    "WEB",
    "IOS",
    "TV",
]

[plugins.cantus-yt.oauth]
enabled = false
refreshToken = ""
skipInitialization = false

# Optional remote cipher & PO token servers:
# [plugins.cantus-yt.remoteCipher]
# url = "http://localhost:8001"
# password = ""
# userAgent = "yt-source"
#
# [plugins.cantus-yt.remotePot]
# url = "http://localhost:4416"
# pass = ""

# Optional per-client capability overrides:
# [plugins.cantus-yt.clientOptions.WEB]
# playback = true
# playlistLoading = true
# videoLoading = true
# searching = true
```

## Credits

`cantus-yt` is primarily based on:

- **[youtube-source](https://github.com/lavalink-devs/youtube-source)** — InnerTube client configurations, OAuth2 flow, `remoteCipher`, `remotePot`, and YouTube loading/playback behavior

## License

Licensed under the **GNU Affero General Public License v3.0 (AGPL-3.0)** — see [`LICENSE`](LICENSE) for details.
