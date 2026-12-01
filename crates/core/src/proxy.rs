//! SOCKS5 proxies, one per account.
//!
//! The address is checked here rather than at connect time, so a typo is
//! caught while the user is still looking at the form.

#[derive(Debug, thiserror::Error)]
pub enum ProxyError {
    #[error("only socks5 proxies are supported, this one is {0}")]
    Scheme(String),
    #[error("the address is missing a host")]
    NoHost,
    #[error("the address is missing a port")]
    NoPort,
    #[error("{0} is not a port number")]
    BadPort(String),
}

/// A proxy address that grammers will accept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proxy {
    url: String,
}

impl Proxy {
    /// Accepts `socks5://host:port` with optional `user:password@` in front.
    pub fn parse(input: &str) -> Result<Self, ProxyError> {
        let input = input.trim();
        let (scheme, rest) = input
            .split_once("://")
            .ok_or_else(|| ProxyError::Scheme(String::from("missing")))?;

        if !scheme.eq_ignore_ascii_case("socks5") {
            return Err(ProxyError::Scheme(scheme.to_owned()));
        }

        // Credentials may contain anything, including an @, so the host starts
        // after the last one rather than the first.
        let address = match rest.rsplit_once('@') {
            Some((credentials, address)) if !credentials.is_empty() => address,
            _ => rest,
        };

        check_address(address)?;
        Ok(Self {
            url: format!("socks5://{}", rest),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

/// Splits `host:port`, keeping an IPv6 address inside its brackets together.
fn check_address(address: &str) -> Result<(), ProxyError> {
    let (host, port) = match address.strip_prefix('[') {
        Some(rest) => {
            let (host, tail) = rest.split_once(']').ok_or(ProxyError::NoHost)?;
            (host, tail.strip_prefix(':').ok_or(ProxyError::NoPort)?)
        }
        None => address.rsplit_once(':').ok_or(ProxyError::NoPort)?,
    };

    if host.is_empty() {
        return Err(ProxyError::NoHost);
    }
    match port.parse::<u16>() {
        Ok(0) | Err(_) => Err(ProxyError::BadPort(port.to_owned())),
        Ok(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_address_is_accepted() {
        assert_eq!(
            Proxy::parse("socks5://127.0.0.1:9050").unwrap().url(),
            "socks5://127.0.0.1:9050"
        );
    }

    #[test]
    fn credentials_are_kept() {
        assert_eq!(
            Proxy::parse("socks5://user:secret@example.com:1080")
                .unwrap()
                .url(),
            "socks5://user:secret@example.com:1080"
        );
    }

    #[test]
    fn a_password_with_an_at_sign_still_parses() {
        assert!(Proxy::parse("socks5://user:p@ss@example.com:1080").is_ok());
    }

    #[test]
    fn ipv6_keeps_its_brackets() {
        assert!(Proxy::parse("socks5://[::1]:9050").is_ok());
    }

    #[test]
    fn the_scheme_is_checked() {
        assert!(matches!(
            Proxy::parse("http://127.0.0.1:8080"),
            Err(ProxyError::Scheme(_))
        ));
        assert!(matches!(
            Proxy::parse("127.0.0.1:9050"),
            Err(ProxyError::Scheme(_))
        ));
    }

    #[test]
    fn the_scheme_may_be_written_in_capitals() {
        assert!(Proxy::parse("SOCKS5://127.0.0.1:9050").is_ok());
    }

    #[test]
    fn a_missing_port_is_caught() {
        assert!(matches!(
            Proxy::parse("socks5://127.0.0.1"),
            Err(ProxyError::NoPort)
        ));
    }

    #[test]
    fn a_port_that_is_not_a_port_is_caught() {
        assert!(matches!(
            Proxy::parse("socks5://127.0.0.1:0"),
            Err(ProxyError::BadPort(_))
        ));
        assert!(matches!(
            Proxy::parse("socks5://127.0.0.1:70000"),
            Err(ProxyError::BadPort(_))
        ));
    }

    #[test]
    fn a_missing_host_is_caught() {
        assert!(matches!(
            Proxy::parse("socks5://:9050"),
            Err(ProxyError::NoHost)
        ));
    }
}
