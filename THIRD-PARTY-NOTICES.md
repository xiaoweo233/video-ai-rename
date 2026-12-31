# Third-Party Notices

## TinyASR (vendored)

- Upstream: <https://github.com/dkaraush/tinyasr>
- Pinned commit: `c2e03f26442ab2e4b9e14c3919a85eede2f86d84` (API version 10)
- Location: `ext/vendor/tinyasr/` (source, headers, `LICENSE`, `README.md` copied from the pinned commit; local changes are limited to Cargo/build integration; no audio is uploaded).
- License: **Apache License 2.0** — per `Cargo.toml` (`license = "Apache-2.0"`), `LICENSE`, and the README's License section of this commit.
- Model files (`*.tzf.gz`, `silero_vad.onnx.gz`, `tinylid.bin.gz`) are **not bundled**. They are downloaded at runtime from the same pinned commit under `models/` when the user chooses to install a language pack in Settings. Per upstream README:
  - TinyASR models are licensed under Apache License 2.0;
  - Models were trained primarily on YODAS v3 (ESPnet, CC BY 3.0), a corpus of Creative-Commons-licensed YouTube audio; see the dataset card for per-source attribution;
  - Voice activity detection uses Silero VAD (MIT), <https://github.com/snakers4/silero-vad>.
- When upgrading the vendored copy, re-check the upstream license and attribution text before shipping.

## NSH and nsh-ui

- Native Shell (`nsh`) runtime/CLI: <https://nsh.dev> / <https://github.com/longbridge/nsh> (used as the app platform, not vendored in this repository).
- `nsh-ui` 0.2.1 (official component library, declared in `nsh.json` / `nsh.lock` from crates.io): <https://github.com/native-shell/nsh-ui>, Apache License 2.0.

## External tools (not bundled)

- **FFmpeg / ffprobe**: invoked from PATH or a user-configured path for media probing, frame extraction and audio decoding. Not distributed with this app; governed by the FFmpeg license of the installed build.
- **Whisper**: `whisper-cli` (whisper.cpp) and `openai-whisper` (Python) are optional external tools, not bundled; Whisper model files are downloaded only when the user requests them in Settings. Governed by their own licenses.

## Rust crates

`ext/videoairename-native/Cargo.toml` depends on NSH crates matching the NSH 0.12.0 release line, plus `serde`, `serde_json`, `chrono`, `base64`, `tokio`, `reqwest` (rustls), `flate2`, `zip`, `futures-util`. Their license texts are shipped by their respective crates in the Cargo registry; see `Cargo.lock` for resolved versions.
