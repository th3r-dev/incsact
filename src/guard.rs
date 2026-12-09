//! URL guard (FR-6): incsact only talks to public internet addresses.
//!
//! The check lives in the DNS resolver that reqwest uses at connect time, so it also holds
//! for every redirect hop and for DNS rebinding. IP-literal hosts never reach a resolver, so
//! `check_url` covers them before a request and in the redirect policy.

use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::{Host, Url};

/// Async name lookup. Injectable so tests can map a public-looking name to a private IP.
pub type Lookup = Arc<
    dyn Fn(String) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<SocketAddr>>> + Send>>
        + Send
        + Sync,
>;

pub fn system_lookup() -> Lookup {
    Arc::new(|host: String| {
        Box::pin(async move { Ok(tokio::net::lookup_host((host.as_str(), 0)).await?.collect()) })
    })
}

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local() // includes 169.254.169.254 (cloud metadata)
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // CGNAT 100.64/10
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0/24
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // benchmarking 198.18/15
        || o[0] >= 240)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0] {
        // NAT64 64:ff9b::/96 embeds an IPv4 address.
        let v4 = Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
        return is_public_v4(v4);
    }
    !(s[0..6] == [0, 0, 0, 0, 0, 0] // ::/96: unspecified, loopback, IPv4-compatible
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00 // unique-local fc00::/7
        || (s[0] & 0xffc0) == 0xfe80 // link-local fe80::/10
        || (s[0] & 0xffc0) == 0xfec0 // site-local (deprecated)
        || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || (s[0] == 0x2001 && s[1] < 0x0200) // 2001::/23 incl. Teredo
        || s[0] == 0x2002) // 6to4 embeds IPv4
}

/// Scheme and literal-host check, run before every request and on every redirect hop.
pub fn check_url(url: &Url, allow_private: bool) -> Result<(), String> {
    match url.scheme() {
        "http" | "https" => {}
        s => {
            return Err(format!(
                "blocked: scheme '{s}' is not allowed (http/https only)"
            ));
        }
    }
    if allow_private {
        return Ok(());
    }
    match url.host() {
        None => Err("blocked: URL has no host".into()),
        Some(Host::Ipv4(ip)) if !is_public(IpAddr::V4(ip)) => {
            Err(format!("blocked: {ip} is not a public address"))
        }
        Some(Host::Ipv6(ip)) if !is_public(IpAddr::V6(ip)) => {
            Err(format!("blocked: {ip} is not a public address"))
        }
        Some(Host::Domain(d)) if d == "localhost" || d.ends_with(".localhost") => {
            Err(format!("blocked: {d} is not a public host"))
        }
        _ => Ok(()),
    }
}

/// Full check for URLs handed to the browser, which resolves names itself:
/// every address the name resolves to must be public.
pub async fn check_url_resolved(
    url: &str,
    lookup: &Lookup,
    allow_private: bool,
) -> Result<Url, String> {
    let parsed = Url::parse(url).map_err(|e| format!("invalid URL: {e}"))?;
    check_url(&parsed, allow_private)?;
    if allow_private {
        return Ok(parsed);
    }
    if let Some(Host::Domain(d)) = parsed.host() {
        let addrs = lookup(d.to_string())
            .await
            .map_err(|e| format!("cannot resolve {d}: {e}"))?;
        if addrs.is_empty() {
            return Err(format!("cannot resolve {d}"));
        }
        if let Some(bad) = addrs.iter().find(|a| !is_public(a.ip())) {
            return Err(format!("blocked: {d} resolves to non-public {}", bad.ip()));
        }
    }
    Ok(parsed)
}

/// reqwest resolver that drops non-public addresses; a name with only non-public
/// addresses fails to connect.
pub struct GuardResolver {
    pub lookup: Lookup,
    pub allow_private: bool,
}

impl Resolve for GuardResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        let lookup = self.lookup.clone();
        let allow = self.allow_private;
        Box::pin(async move {
            let addrs = lookup(host.clone()).await?;
            let ok: Vec<SocketAddr> = addrs
                .into_iter()
                .filter(|a| allow || is_public(a.ip()))
                .collect();
            if ok.is_empty() {
                return Err(
                    format!("blocked: {host} resolves only to non-public addresses").into(),
                );
            }
            Ok(Box::new(ok.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t16_address_table() {
        for bad in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "198.18.0.1",
            "240.0.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
            "2001:db8::1",
            "2002:7f00:1::",
            "ff02::1",
        ] {
            assert!(!is_public(bad.parse().unwrap()), "{bad} should be blocked");
        }
        for good in [
            "1.1.1.1",
            "8.8.8.8",
            "93.184.216.34",
            "2606:4700:4700::1111",
            "64:ff9b::808:808",
        ] {
            assert!(is_public(good.parse().unwrap()), "{good} should be allowed");
        }
    }

    #[test]
    fn t18_schemes_and_literals() {
        for bad in [
            "file:///etc/passwd",
            "ftp://example.com/",
            "http://[::1]/",
            "http://2130706433/",
            "http://0x7f.0.0.1/",
            "http://localhost:8080/",
            "http://a.localhost/",
            "gopher://x/",
        ] {
            let u = Url::parse(bad).unwrap();
            assert!(check_url(&u, false).is_err(), "{bad} should be blocked");
        }
        assert!(check_url(&Url::parse("https://example.com/a").unwrap(), false).is_ok());
    }

    fn fake(ip: &'static str) -> Lookup {
        Arc::new(move |_h: String| {
            Box::pin(async move { Ok(vec![SocketAddr::new(ip.parse().unwrap(), 0)]) })
        })
    }

    #[tokio::test]
    async fn t17_injected_resolver_blocks_private() {
        let r = GuardResolver {
            lookup: fake("127.0.0.1"),
            allow_private: false,
        };
        let name: Name = "evil.test".parse().unwrap();
        assert!(r.resolve(name).await.is_err());
        let r = GuardResolver {
            lookup: fake("1.1.1.1"),
            allow_private: false,
        };
        assert!(r.resolve("ok.test".parse().unwrap()).await.is_ok());
        assert!(
            check_url_resolved("http://evil.test/", &fake("10.0.0.5"), false)
                .await
                .is_err()
        );
        assert!(
            check_url_resolved("http://ok.test/", &fake("1.1.1.1"), false)
                .await
                .is_ok()
        );
    }
}
