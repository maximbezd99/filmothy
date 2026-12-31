//! Filmothy: a local mood board, kept as a folder on disk, shown in the
//! browser, and open to assistants over MCP.
//!
//! The modules are in layers; each uses only those below it
//! (`tests/architecture.rs` checks this):
//!
//! 0. `error`, `media`, `packs`: what can go wrong; reading and rendering images, videos and sound; the asset packs built in
//! 1. `board`, `config`, `openrouter`, `takes`: a board on disk; the app's settings; OpenRouter's API; reading what's sent by its schema
//! 2. `app`, `auth`: the boards and everything around them, as one `AppState`; the username and passcode, and who's signed in
//! 3. `http`, `mcp`: the ways in (REST and the UI; MCP)
//! 4. `run`, `window`: starting it all; the window of the apps for macOS and Windows

pub mod app;
pub mod auth;
pub mod takes;
pub mod board;
pub mod config;
pub mod error;
pub mod http;
pub mod mcp;
pub mod media;
pub mod openrouter;
pub mod packs;
pub mod run;
#[cfg(windowed)]
pub mod window;
