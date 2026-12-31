//! Where a request was sent to, and from.

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::{HeaderMap, HeaderName, header, request::Parts},
};
use std::{convert::Infallible, net::{IpAddr, SocketAddr}};

pub(super) struct Visit {
    /// Where the browser or assistant sees the app: `https://boards.example.com`.
    pub origin: String,
    /// The address it comes from; for IPv6 the network, as one computer has all of it.
    pub from: String,
    /// It was sent by a page of another site.
    pub elsewhere: bool,
}

pub(super) fn header_of(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// The last in the list: that one the proxy itself added.
fn last(headers: &HeaderMap, name: &'static str) -> Option<String> {
    let all = headers.get_all(name).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(','));
    all.last().map(|v| v.trim().to_string())
}

fn network(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => format!("{:x?}", &ip.segments()[..4]),
    }
}

impl<S: Sync> FromRequestParts<S> for Visit {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Visit, Infallible> {
        let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip().to_canonical());
        let h = &parts.headers;
        // Only a proxy on this computer is believed about whom it speaks for.
        let proxied = peer.is_some_and(|p| p.is_loopback());
        let told = |name| if proxied { last(h, name) } else { None };
        let from = told("x-forwarded-for").and_then(|v| v.parse().ok()).or(peer).map_or(String::new(), network);
        let host = header_of(h, header::HOST).or_else(|| parts.uri.authority().map(|a| a.as_str()))
            .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b)))
            .unwrap_or("localhost").to_ascii_lowercase();
        let scheme = if told("x-forwarded-proto").as_deref() == Some("https") { "https" } else { "http" };
        let elsewhere = h.get(header::ORIGIN).is_some_and(|o| {
            // By host only: a proxy may not say that it's https.
            o.to_str().ok().and_then(|o| o.split_once("://")).is_none_or(|(_, sender)| !sender.eq_ignore_ascii_case(&host))
        });
        Ok(Visit { origin: format!("{scheme}://{host}"), from, elsewhere })
    }
}
