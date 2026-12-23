//! Moodboard: a local mood board, kept as a folder on disk, shown in the
//! browser, and open to assistants over MCP.
//!
//! The modules are in layers; each uses only those below it
//! (`evals/architecture.rs` checks this):
//!
//! 0. `error`, `media`, `packs`: what can go wrong; reading and rendering images, videos and sound; the asset packs built in
//! 1. `board`, `config`, `openrouter`: a board on disk; the app's settings; OpenRouter's API
//! 2. `app`: the open board and everything around it, as one `AppState`
//! 3. `http`, `mcp`: the ways in (REST and the UI; MCP)
//! 4. `run`, `window`: starting it all; the macOS app's window

pub mod app;
pub mod board;
pub mod config;
pub mod error;
pub mod http;
pub mod mcp;
pub mod media;
pub mod openrouter;
pub mod packs;
pub mod run;
#[cfg(all(feature = "app", target_os = "macos"))]
pub mod window;
