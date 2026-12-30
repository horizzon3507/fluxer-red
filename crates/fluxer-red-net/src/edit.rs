//! What can change in the global profile and in the profile of one community.

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use ureq::http::Method;

use crate::{Instance, NetError, Secret, own::filled};

/// The community profile shows no avatar at all.
pub const AVATAR_UNSET: u64 = 1;
/// The community profile shows no banner at all.
pub const BANNER_UNSET: u64 = 2;

/// What to change in the global profile. `None` leaves a field as it is, and an empty text takes it
/// away. Images are data URLs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileEdit {
    pub name: Option<String>,
    pub pronouns: Option<String>,
    pub bio: Option<String>,
    pub accent: Option<Option<u64>>,
    pub avatar: Option<String>,
    pub banner: Option<String>,
    pub timezone: Option<String>,
    pub timezone_flags: Option<u64>,
    pub badges: Option<BadgeChoice>,
}

/// The same for one community, where what is empty follows the global profile.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemberEdit {
    pub nick: Option<String>,
    pub pronouns: Option<String>,
    pub bio: Option<String>,
    pub accent: Option<Option<u64>>,
    pub avatar: Option<String>,
    pub banner: Option<String>,
    /// [`AVATAR_UNSET`] and [`BANNER_UNSET`].
    pub flags: Option<u64>,
}

/// Which badges other people see, and how much of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BadgeChoice {
    pub hidden: Vec<String>,
    /// Shows Visionary as a regular subscription.
    pub masked: bool,
    pub date_hidden: bool,
    pub pass_date_hidden: bool,
    pub pass_count_hidden: bool,
}

/// One badge of the account, as its own settings list it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Badge {
    pub key: String,
    #[serde(default)]
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub caption: Option<String>,
    /// A badge image hash on the static CDN.
    #[serde(default)]
    asset: Option<String>,
    /// The whole address of the image, when there is one.
    #[serde(default, rename = "asset_url")]
    pub image: Option<String>,
    #[serde(default)]
    pub hidden: bool,
}

/// The badges as they would be with a choice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct BadgePreview {
    /// Every badge the account holds, in order, with whether it is hidden.
    #[serde(default, rename = "own_badges")]
    pub own: Vec<Badge>,
    /// The badges other people would see.
    #[serde(default, rename = "profile_badges")]
    pub shown: Vec<Badge>,
}

/// The image as the server takes it, or `None` when it isn't one it takes.
pub fn data_url(bytes: &[u8]) -> Option<String> {
    let kind = match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, 0xFF, ..] => "jpeg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "webp",
        _ => return None,
    };
    Some(format!(
        "data:image/{kind};base64,{}",
        STANDARD.encode(bytes)
    ))
}

impl ProfileEdit {
    pub(crate) fn body(&self) -> Value {
        let mut body = Map::new();
        put(&mut body, "global_name", &self.name);
        put(&mut body, "pronouns", &self.pronouns);
        put(&mut body, "bio", &self.bio);
        put(&mut body, "avatar", &self.avatar);
        put(&mut body, "banner", &self.banner);
        put(&mut body, "timezone", &self.timezone);
        if let Some(accent) = self.accent {
            body.insert("accent_color".into(), json!(accent));
        }
        if let Some(flags) = self.timezone_flags {
            body.insert("timezone_privacy_flags".into(), json!(flags));
        }
        if let Some(badges) = &self.badges {
            badges.put(&mut body);
        }
        body.into()
    }
}

impl MemberEdit {
    pub(crate) fn body(&self) -> Value {
        let mut body = Map::new();
        put(&mut body, "nick", &self.nick);
        put(&mut body, "pronouns", &self.pronouns);
        put(&mut body, "bio", &self.bio);
        put(&mut body, "avatar", &self.avatar);
        put(&mut body, "banner", &self.banner);
        if let Some(accent) = self.accent {
            body.insert("accent_color".into(), json!(accent));
        }
        if let Some(flags) = self.flags {
            body.insert("profile_flags".into(), json!((flags != 0).then_some(flags)));
        }
        body.into()
    }
}

impl BadgeChoice {
    fn put(&self, body: &mut Map<String, Value>) {
        body.insert("hidden_profile_badges".into(), json!(self.hidden));
        for (key, on) in [
            ("premium_badge_masked", self.masked),
            ("premium_badge_timestamp_hidden", self.date_hidden),
            (
                "operator_pass_badge_timestamp_hidden",
                self.pass_date_hidden,
            ),
            ("operator_pass_badge_count_hidden", self.pass_count_hidden),
        ] {
            body.insert(key.into(), json!(on));
        }
    }
}

fn put(body: &mut Map<String, Value>, key: &str, value: &Option<String>) {
    if let Some(value) = value {
        body.insert(key.into(), json!(filled(value)));
    }
}

impl Instance {
    /// The account's badges as they would be with this choice. Nothing is saved.
    pub fn badges(&self, token: &Secret, choice: &BadgeChoice) -> Result<BadgePreview, NetError> {
        let mut body = Map::new();
        choice.put(&mut body);
        let mut preview: BadgePreview = self.http.json(
            Method::POST,
            &self.url("/users/@me/profile-badges/preview"),
            Some(token),
            Some(&body.into()),
        )?;
        for badge in preview.own.iter_mut().chain(&mut preview.shown) {
            if badge.image.is_none()
                && let (Some(base), Some(hash)) = (&self.static_cdn, &badge.asset)
            {
                badge.image = Some(format!("{base}/badges/{hash}.webp"));
            }
        }
        Ok(preview)
    }
}
