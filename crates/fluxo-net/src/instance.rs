use serde::Deserialize;
use ureq::http::{Method, Uri};

use crate::{NetError, http::Http};

/// A Fluxer server, with the addresses it announces.
#[derive(Debug, Clone)]
pub struct Instance {
    pub(crate) http: Http,
    /// Where discovery is.
    pub(crate) address: String,
    /// Has the version, and no slash at the end.
    pub(crate) api: String,
    gateway: String,
    webapp: String,
}

#[derive(Deserialize)]
struct Discovery {
    endpoints: Endpoints,
}

#[derive(Deserialize)]
struct Endpoints {
    api_public: String,
    gateway: String,
    webapp: String,
}

impl Instance {
    /// Asks the instance at `address` where its services are.
    ///
    /// Every address has to be encrypted. An instance on this computer is the exception, so a
    /// local server can be used in development.
    pub fn discover(address: &str) -> Result<Self, NetError> {
        let address = address.trim_end_matches('/');
        let local = is_local(address);
        let http = Http::new(!local);
        let Discovery { endpoints } = http.json(
            Method::GET,
            &format!("{address}/.well-known/fluxer"),
            None,
            None,
        )?;
        Ok(Self {
            api: format!("{}/v1", checked(&endpoints.api_public, "https", local)?),
            gateway: checked(&endpoints.gateway, "wss", local)?,
            webapp: checked(&endpoints.webapp, "https", local)?,
            address: address.to_owned(),
            http,
        })
    }

    /// Asks the same instance again, since its services can move.
    pub(crate) fn rediscover(&self) -> Result<Self, NetError> {
        Self::discover(&self.address)
    }

    pub fn gateway(&self) -> &str {
        &self.gateway
    }

    /// The page where a signed-in person approves the login with this code.
    pub fn approval_page(&self, code: &str) -> String {
        format!("{}/login?desktop_handoff=1&code={code}", self.webapp)
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.api)
    }
}

pub(crate) fn is_local(address: &str) -> bool {
    address
        .parse::<Uri>()
        .is_ok_and(|uri| uri.scheme_str() == Some("http") && is_loopback(&uri))
}

fn is_loopback(uri: &Uri) -> bool {
    matches!(uri.host(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

pub(crate) fn checked(address: &str, scheme: &str, local: bool) -> Result<String, NetError> {
    let uri: Option<Uri> = address.parse().ok();
    let found = uri.as_ref().and_then(Uri::scheme_str);
    let plain = &scheme[..scheme.len() - 1];
    // A local instance can announce other servers, and those have to be encrypted.
    let local = local && uri.as_ref().is_some_and(is_loopback);
    // `wss` and `https` lose their last letter when they aren't encrypted.
    if found == Some(scheme) || (local && found == Some(plain)) {
        Ok(address.trim_end_matches('/').to_owned())
    } else {
        Err(NetError::BadAnswer(format!(
            "the instance announced an address that isn't {scheme}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_instance_can_skip_encryption() {
        assert!(checked("https://a.example/", "https", false).is_ok());
        assert!(checked("http://a.example", "https", false).is_err());
        assert!(checked("ws://a.example", "wss", false).is_err());
        assert!(checked("ws://127.0.0.1:1", "wss", true).is_ok());
        assert!(checked("http://a.example", "https", true).is_err());
        assert!(checked("file:///etc/passwd", "https", true).is_err());
        assert!(is_local("http://127.0.0.1:8080"));
        assert!(!is_local("http://localhost.example"));
        assert!(!is_local("https://fluxer.com"));
    }
}
