use crate::limits::{Limits, Plans};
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
    pub plans: Plans,
    pub discovery_enabled: bool,
    gateway: String,
    pub(crate) webapp: String,
    /// Where community icons and user avatars are served, if announced.
    media: Option<String>,
    /// Where badge images are, if announced.
    pub(crate) static_cdn: Option<String>,
}

/// A media asset served from the instance's media CDN.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Asset {
    Gif(String),
    /// The whole address of a profile badge.
    Badge(String),
    CommunityBanner {
        community: String,
        hash: String,
    },
    Banner {
        user: String,
        community: Option<String>,
        hash: String,
    },
    Icon {
        community: String,
        hash: String,
    },
    Avatar {
        user: String,
        hash: String,
    },
    MemberAvatar {
        community: String,
        user: String,
        hash: String,
    },
    Emoji {
        id: String,
        animated: bool,
    },
    Sticker {
        id: String,
        format: u64,
    },
}

const MAX_ASSET: u64 = 2 * 1024 * 1024;
const ASSET_SIZE: u32 = 128;

#[derive(Deserialize)]
struct Discovery {
    endpoints: Endpoints,
    #[serde(default)]
    features: Features,
    #[serde(default)]
    community: CommunityOptions,
    #[serde(default)]
    limits: Limits,
    #[serde(default)]
    policy: Policy,
}

#[derive(Default, Deserialize)]
struct Policy {
    premium_mode: Option<String>,
}

#[derive(Default, Deserialize)]
struct Features {
    discovery_enabled: Option<bool>,
    #[serde(default)]
    self_hosted: bool,
}

#[derive(Default, Deserialize)]
struct CommunityOptions {
    #[serde(default)]
    single_community: bool,
}

#[derive(Deserialize)]
struct Endpoints {
    api_public: String,
    gateway: String,
    webapp: String,
    #[serde(default)]
    media: Option<String>,
    #[serde(default)]
    static_cdn: Option<String>,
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
        let Discovery {
            endpoints,
            features,
            community,
            limits,
            policy,
        } = http.json(
            Method::GET,
            &format!("{address}/.well-known/fluxer"),
            None,
            None,
        )?;
        let media = endpoints
            .media
            .as_deref()
            .filter(|m| !m.is_empty())
            .map(|m| checked(m, "https", local))
            .transpose()?;
        Ok(Self {
            plans: Plans {
                limits,
                premium_sold: !features.self_hosted
                    || policy.premium_mode.as_deref() == Some("mirror"),
                self_hosted: features.self_hosted,
            },
            discovery_enabled: features.discovery_enabled != Some(false)
                && !community.single_community,
            api: format!("{}/v1", checked(&endpoints.api_public, "https", local)?),
            gateway: checked(&endpoints.gateway, "wss", local)?,
            webapp: checked(&endpoints.webapp, "https", local)?,
            media,
            static_cdn: endpoints
                .static_cdn
                .as_deref()
                .filter(|m| !m.is_empty())
                .map(|m| checked(m, "https", local))
                .transpose()?,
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

    /// The CDN address of a media asset, or `None` when none can be built.
    pub fn asset_url(&self, asset: &Asset) -> Option<String> {
        if let Asset::Gif(url) | Asset::Badge(url) = asset {
            return url.starts_with("https://").then(|| url.clone());
        }
        let base = self.media.as_deref()?;
        match asset {
            Asset::CommunityBanner { community, hash }
                if !community.is_empty() && !hash.is_empty() =>
            {
                Some(format!("{base}/banners/{community}/{hash}.png?size=512"))
            }
            Asset::Banner {
                user,
                community,
                hash,
            } if !user.is_empty() && !hash.is_empty() => {
                let path = match community {
                    Some(id) if id.is_empty() => return None,
                    Some(id) => format!("guilds/{id}/users/{user}/banners"),
                    None => format!("banners/{user}"),
                };
                let hash = hash.strip_prefix("a_").unwrap_or(hash);
                Some(format!("{base}/{path}/{hash}.png?size=512"))
            }
            Asset::Icon { community, hash } if !community.is_empty() && !hash.is_empty() => Some(
                format!("{base}/icons/{community}/{hash}.png?size={ASSET_SIZE}"),
            ),
            Asset::Avatar { user, hash } if !user.is_empty() && !hash.is_empty() => {
                let ext = if hash.starts_with("a_") { "gif" } else { "png" };
                Some(format!(
                    "{base}/avatars/{user}/{hash}.{ext}?size={ASSET_SIZE}"
                ))
            }
            Asset::MemberAvatar {
                community,
                user,
                hash,
            } if !community.is_empty() && !user.is_empty() && !hash.is_empty() => {
                let ext = if hash.starts_with("a_") { "gif" } else { "png" };
                Some(format!(
                    "{base}/guilds/{community}/users/{user}/avatars/{hash}.{ext}?size={ASSET_SIZE}"
                ))
            }
            Asset::Emoji { id, animated } if !id.is_empty() => {
                let ext = if *animated { "gif" } else { "png" };
                Some(format!("{base}/emojis/{id}.{ext}?size={ASSET_SIZE}"))
            }
            Asset::Sticker { id, format } if !id.is_empty() => {
                let ext = match format {
                    1 => "png",
                    2 => "webp?size=320&animated=true",
                    4 => "gif",
                    _ => return None,
                };
                Some(format!("{base}/stickers/{id}.{ext}"))
            }
            _ => None,
        }
    }

    /// Downloads a community icon or user avatar from the media CDN, without sending any token.
    pub fn asset(&self, asset: &Asset) -> Result<Vec<u8>, NetError> {
        let url = self
            .asset_url(asset)
            .ok_or_else(|| NetError::BadAnswer("no media endpoint for asset".into()))?;
        self.http.file(&url, None, MAX_ASSET)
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

    #[test]
    fn asset_urls_follow_the_media_cdn_layout() {
        let instance = Instance {
            plans: Default::default(),
            discovery_enabled: true,
            http: Http::new(true),
            address: "https://fluxer.com".into(),
            api: "https://fluxer.com/api/v1".into(),
            gateway: "wss://gateway.fluxer.com".into(),
            webapp: "https://fluxer.com".into(),
            media: Some("https://fluxerusercontent.com".into()),
            static_cdn: None,
        };
        assert_eq!(
            instance.asset_url(&Asset::Icon {
                community: "10".into(),
                hash: "abc".into(),
            }),
            Some("https://fluxerusercontent.com/icons/10/abc.png?size=128".into())
        );
        assert_eq!(
            instance.asset_url(&Asset::Avatar {
                user: "2".into(),
                hash: "a_anim".into(),
            }),
            Some("https://fluxerusercontent.com/avatars/2/a_anim.gif?size=128".into())
        );
        assert_eq!(
            instance.asset_url(&Asset::Banner {
                community: Some("10".into()),
                user: "2".into(),
                hash: "xyz".into(),
            }),
            Some("https://fluxerusercontent.com/guilds/10/users/2/banners/xyz.png?size=512".into())
        );
        assert_eq!(
            instance.asset_url(&Asset::Banner {
                community: None,
                user: "2".into(),
                hash: "a_xyz".into(),
            }),
            Some("https://fluxerusercontent.com/banners/2/xyz.png?size=512".into())
        );
        assert_eq!(
            instance.asset_url(&Asset::MemberAvatar {
                community: "10".into(),
                user: "2".into(),
                hash: "xyz".into(),
            }),
            Some("https://fluxerusercontent.com/guilds/10/users/2/avatars/xyz.png?size=128".into())
        );
        assert_eq!(
            instance.asset_url(&Asset::Avatar {
                user: "2".into(),
                hash: String::new(),
            }),
            None
        );
        assert_eq!(
            instance.asset_url(&Asset::Emoji {
                id: "9".into(),
                animated: false,
            }),
            Some("https://fluxerusercontent.com/emojis/9.png?size=128".into())
        );
        assert_eq!(
            instance.asset_url(&Asset::Emoji {
                id: "9".into(),
                animated: true,
            }),
            Some("https://fluxerusercontent.com/emojis/9.gif?size=128".into())
        );
        assert_eq!(
            instance.asset_url(&Asset::Emoji {
                id: String::new(),
                animated: false,
            }),
            None
        );
        assert_eq!(
            instance.asset_url(&Asset::Sticker {
                id: "89".into(),
                format: 2
            }),
            Some("https://fluxerusercontent.com/stickers/89.webp?size=320&animated=true".into())
        );
        assert_eq!(
            instance.asset_url(&Asset::Sticker {
                id: "90".into(),
                format: 1,
            }),
            Some("https://fluxerusercontent.com/stickers/90.png".into())
        );
        assert_eq!(
            instance.asset_url(&Asset::Sticker {
                id: "91".into(),
                format: 4,
            }),
            Some("https://fluxerusercontent.com/stickers/91.gif".into())
        );
        assert_eq!(
            instance.asset_url(&Asset::Sticker {
                id: "92".into(),
                format: 3,
            }),
            None
        );
    }
}
