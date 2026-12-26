//! Downloads the trackers' feeds.

use crate::platform;
use reset_bell_core::feeds::{MAX_FEED_BYTES, SOURCES, Source, parse};
use reset_bell_core::model::Event;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Proxy, ProxyProtocol};

pub type SourceResult = (&'static str, Result<Vec<Event>, String>);

/// Shared HTTPS client honoring environment and system web proxies.
pub(crate) fn http_agent(timeout: Duration) -> ureq::Agent {
    let proxy = Proxy::try_from_env().or_else(|| web_proxy(&platform::proxy()?));
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .https_only(true)
        .proxy(proxy)
        .user_agent(concat!("reset-bell/", env!("CARGO_PKG_VERSION")))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

/// Fetches every source at once. One failing tracker does not affect the others.
pub fn fetch_all() -> Vec<SourceResult> {
    let agent = http_agent(Duration::from_secs(20));
    std::thread::scope(|scope| {
        let running: Vec<_> = SOURCES
            .iter()
            .map(|source| (source.name, scope.spawn(|| fetch(&agent, source))))
            .collect();
        running
            .into_iter()
            .map(|(name, thread)| (name, thread.join().unwrap_or_else(|_| Err("crashed".into()))))
            .collect()
    })
}

/// ureq is built without support for SOCKS and would crash on such an address.
fn web_proxy(address: &str) -> Option<Proxy> {
    let usable =
        |proxy: &Proxy| matches!(proxy.protocol(), ProxyProtocol::Http | ProxyProtocol::Https);
    Proxy::new(address).ok().filter(usable)
}

fn fetch(agent: &ureq::Agent, source: &Source) -> Result<Vec<Event>, String> {
    let mut response = agent.get(source.url).call().map_err(|e| e.to_string())?;
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_FEED_BYTES)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    parse(&body, source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_proxies_are_used() {
        for address in ["10.0.0.1:8080", "http://10.0.0.1:8080", "proxy.example"] {
            assert!(web_proxy(address).is_some(), "{address}");
        }
        for address in
            ["socks5://127.0.0.1:1080", "socks4://a:1", "socks5h://a:1", "", "a b", "://"]
        {
            assert!(web_proxy(address).is_none(), "{address}");
        }
    }
}
