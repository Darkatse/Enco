//! The relay a member runs for the Space: its HTTPS origin and pinned certificate.
use serde::{Deserialize, Serialize};
use std::{fmt, net::IpAddr, str::FromStr};
use url::{Host, Url};

/// The HTTPS origin where a member's relay listens, in one canonical spelling.
///
/// Only parsing makes one: it is always `https://` at the root path `/`, with a dialable host
/// and non-zero port, and without credentials, query or fragment. An IPv4 address written as an
/// IPv6 one (`[::ffff:203.0.113.7]`) is held as that IPv4 address.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RelayUrl(Url);

/// Text that is not a relay URL; it does not repeat the text, which may hold a credential.
#[derive(Debug, thiserror::Error)]
pub enum InvalidRelayUrl {
    /// The text is not a URL.
    #[error("relay URL is not a URL: {0}")]
    Unparsed(#[from] url::ParseError),
    /// The URL is not a bare `https://` origin at the root path.
    #[error("relay URL must be an https:// origin without path, credentials, query or fragment")]
    Shape,
    /// The host or port cannot be dialed by other members.
    #[error("relay URL must name a dialable host and non-zero port")]
    Undialable,
}

impl RelayUrl {
    /// The parsed URL in canonical form.
    pub fn url(&self) -> &Url {
        &self.0
    }

    /// The canonical URL text, ending with `/`.
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// The host other members dial and verify the TLS certificate against.
    #[expect(clippy::expect_used, reason = "parsing refuses a URL without a host")]
    pub fn host(&self) -> Host<&str> {
        self.0.host().expect("a relay URL has a host")
    }

    /// The TCP port the relay listens on; 443 when the URL names none.
    #[expect(
        clippy::expect_used,
        reason = "parsing accepts only https, whose port is known"
    )]
    pub fn port(&self) -> u16 {
        self.0
            .port_or_known_default()
            .expect("https has a known default port")
    }
}

impl FromStr for RelayUrl {
    type Err = InvalidRelayUrl;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut url = Url::parse(text)?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(InvalidRelayUrl::Shape);
        }
        if url.port() == Some(0) {
            return Err(InvalidRelayUrl::Undialable);
        }
        match url.host() {
            None => return Err(InvalidRelayUrl::Undialable),
            Some(Host::Domain(domain)) => {
                // A fully qualified name is the same host without its final dot.
                let trimmed = domain.strip_suffix('.').unwrap_or(domain).to_owned();
                if trimmed.is_empty() || trimmed.ends_with('.') {
                    return Err(InvalidRelayUrl::Undialable);
                }
                url.set_host(Some(&trimmed))?;
            }
            Some(Host::Ipv4(addr)) => {
                if addr.is_unspecified() {
                    return Err(InvalidRelayUrl::Undialable);
                }
            }
            Some(Host::Ipv6(addr)) => {
                let canonical = IpAddr::V6(addr).to_canonical();
                if canonical.is_unspecified() {
                    return Err(InvalidRelayUrl::Undialable);
                }
                if canonical != IpAddr::V6(addr) {
                    url.set_ip_host(canonical)
                        .map_err(|()| InvalidRelayUrl::Undialable)?;
                }
            }
        }
        Ok(Self(url))
    }
}

impl fmt::Display for RelayUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TryFrom<String> for RelayUrl {
    type Error = InvalidRelayUrl;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<RelayUrl> for String {
    fn from(url: RelayUrl) -> Self {
        url.0.into()
    }
}

/// The self-signed TLS certificate a member's relay proves its sessions with, as text.
///
/// Its format belongs to the link between the nodes, which alone reads and verifies it; here it is
/// carried as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RelayCertificate(String);

impl RelayCertificate {
    /// The certificate written as `text`, which only a link checks.
    pub fn new(text: String) -> Self {
        Self(text)
    }

    /// The certificate as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A relay a member runs for the Space: its HTTPS origin and pinned self-signed certificate.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Relay {
    /// Where other members reach this relay.
    pub url: RelayUrl,
    /// The self-signed certificate other members trust for this relay.
    pub certificate: RelayCertificate,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_dialable_https_origin_is_a_relay_url() {
        let domain: RelayUrl = "https://relay.example.com:8443".parse().unwrap();
        assert_eq!(domain.as_str(), "https://relay.example.com:8443/");
        assert_eq!(domain.port(), 8443);
        assert_eq!(domain.host(), Host::Domain("relay.example.com"));

        // A fully qualified name is spelled without its final dot, and 443 is the default port.
        let default_port: RelayUrl = "https://relay.example.com.".parse().unwrap();
        assert_eq!(default_port.as_str(), "https://relay.example.com/");
        assert_eq!(default_port.port(), 443);

        let v4: RelayUrl = "https://203.0.113.7:8443".parse().unwrap();
        assert_eq!(v4.as_str(), "https://203.0.113.7:8443/");
        assert_eq!(v4.port(), 8443);

        let v6: RelayUrl = "https://[2001:db8::7]:8443".parse().unwrap();
        assert_eq!(v6.as_str(), "https://[2001:db8::7]:8443/");
        assert_eq!(
            v6.host(),
            Host::<&str>::Ipv6("2001:db8::7".parse().unwrap())
        );

        // An IPv4-mapped IPv6 host canonicalizes to IPv4.
        let mapped: RelayUrl = "https://[::ffff:203.0.113.7]:8443".parse().unwrap();
        assert_eq!(mapped, v4);

        for invalid in [
            "",
            "http://203.0.113.7:8443",
            "https://203.0.113.7:8443/prefix",
            "https://user:pass@203.0.113.7:8443",
            "https://203.0.113.7:8443/?a=1",
            "https://203.0.113.7:8443/#frag",
            "https://203.0.113.7:0",
            "https://0.0.0.0:8443",
            "https://[::]:8443",
            "https://[::ffff:0.0.0.0]:8443",
            "https://./",
            "https://relay.example.com../",
        ] {
            assert!(invalid.parse::<RelayUrl>().is_err(), "{invalid}");
        }
        assert!(serde_json::from_str::<RelayUrl>(r#""http://203.0.113.7:8443""#).is_err());
        assert!(serde_json::from_str::<RelayUrl>(r#""https://0.0.0.0:8443""#).is_err());
    }
}
