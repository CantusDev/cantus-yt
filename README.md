# cantus-yt

YouTube & YouTube Music audio source plugin for **Cantus**.

## JS Runtime Requirement ([CantusDev/cantus-js-utils](https://github.com/CantusDev/cantus-js-utils))

For local YouTube player cipher solving, **[CantusDev/cantus-js-utils](https://github.com/CantusDev/cantus-js-utils)** is required (either `./cantus-js-utils` next to the plugin or `CANTUS_JS_UTILS_CMD`).

**Why:** `cantus-yt` does not embed `rquickjs` or a C-based JS engine, keeping the Rust binary fast to compile and free of C toolchain issues while still supporting full JS/DOM execution via the standalone `cantus-js-utils` sidecar.

## Alternative (Without `cantus-js-utils`)

If you do not want to run `cantus-js-utils` locally, configure remote cipher and PoToken servers in `cantus.toml` under `[plugins."cantus-yt"]`:

- **Remote Cipher:** [kikkia/yt-cipher](https://github.com/kikkia/yt-cipher) (`remote_cipher`) or **LavaTools**
- **Remote PoToken:** [ashton045/webpo-generator](https://github.com/ashton045/webpo-generator) (`remote_pot`) or **LavaTools**

## Configuration (`cantus.toml`)

```toml
[server]
port = 2333
address = "0.0.0.0"

[cantus.server]
password = "youshallnotpass"
playerUpdateInterval = 5
trackStuckThresholdMs = 10000

[cantus.server.sources]
http = true
local = false
soundcloud = true
bandcamp = true

[plugins."cantus-yt"]
clients = ["MUSIC", "TV", "WEB", "IOS"]

[plugins."cantus-yt".remote_cipher]
url = "https://your-cipher-server.example.com"
password = "your-password"

[plugins."cantus-yt".remote_pot]
url = "https://your-pot-server.example.com"
pass = "your-password"
```

## Credits

`cantus-yt` is primarily based on **[youtube-source](https://github.com/lavalink-devs/youtube-source)**.

## License

Licensed under the **GNU Affero General Public License v3.0 (AGPL-3.0)** — see [`LICENSE`](LICENSE) for details.
