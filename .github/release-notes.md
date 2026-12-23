- **macOS** (Apple Silicon): `Filmothy-…-macos-arm64.zip`. Unzip it and move Filmothy into Applications.
- **Windows** (x64): `Filmothy-…-windows-x64.zip`. Unzip it, keep the folder together, and open `Filmothy.exe`. It needs WebView2, which is part of Windows 11.

The apps aren't signed, so they're stopped the first time:

- **macOS:** open it once, then allow it in System Settings → Privacy & Security → Open Anyway.
- **Windows:** choose More info → Run anyway.

The server, for Linux or to use from a browser, is built from source: `cargo build --release`.
