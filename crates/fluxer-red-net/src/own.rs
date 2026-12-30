//! Changes the account's status, its profile, its name in a community and what it hears of each place.

use std::collections::BTreeMap;

use fluxer_red_core::{CustomStatus, Volume};
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::http::Method;

use crate::{Instance, MemberEdit, NetError, ProfileEdit, Secret};

/// Something to change about the account. An empty text takes the old one away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// `online`, `idle`, `dnd` or `invisible`.
    Status {
        status: String,
        /// An RFC 3339 deadline, after which presence returns to online.
        resets_at: Option<String>,
    },
    Custom(CustomStatus),
    Profile(Box<ProfileEdit>),
    /// The profile the account has in one community.
    Member {
        community: String,
        edit: Box<MemberEdit>,
    },
    /// Needs the password again, and the authenticator code where there is one.
    Username {
        username: String,
        discriminator: String,
        password: Secret,
        code: String,
        /// From `sudo_email_code`, when `code` came by email.
        ticket: String,
    },
    /// How loud a community is, or direct messages with an empty ID. The two `no` fields are
    /// whether `@everyone`/`@here` and role mentions count as mentions of the account there.
    Volume {
        community: String,
        volume: Volume,
        no_everyone: bool,
        no_roles: bool,
    },
    /// How the account wants replies to mention it: 0 for no preference, 1 or 5 for mention, 2 or 6
    /// for no mention. 1 and 2 ask the other client to warn before changing it.
    Mention(u64),
    /// The same for its channels. The server forgets the ones that aren't here.
    Channels {
        community: String,
        channels: BTreeMap<String, Volume>,
    },
}

#[derive(Deserialize)]
struct EmailCode {
    ticket: String,
}

impl Instance {
    /// Emails a code that confirms an account without a password or a second factor.
    /// Returns the ticket that goes with it.
    pub fn sudo_email_code(&self, token: &Secret) -> Result<String, NetError> {
        let url = self.url("/users/@me/sudo/email-code");
        let sent: EmailCode = self
            .http
            .json(Method::POST, &url, Some(token), Some(&json!({})))?;
        Ok(sent.ticket)
    }

    /// The live connection tells every session about the change, this one too.
    pub fn change(&self, token: &Secret, change: &Change) -> Result<(), NetError> {
        let (path, body) = match change {
            Change::Status { status, resets_at } => (
                "/users/@me/settings".to_owned(),
                json!({
                    "status": status,
                    "status_resets_at": resets_at,
                    "status_resets_to": resets_at.as_ref().map(|_| "online"),
                }),
            ),
            Change::Custom(custom) => (
                "/users/@me/settings".to_owned(),
                json!({ "custom_status": custom_status(custom) }),
            ),
            Change::Profile(edit) => ("/users/@me".to_owned(), edit.body()),
            Change::Member { community, edit } => {
                (format!("/guilds/{community}/members/@me"), edit.body())
            }
            Change::Username {
                username,
                discriminator,
                password,
                code,
                ticket,
            } => {
                let mut body = json!({ "username": username });
                if !password.expose().is_empty() {
                    body["password"] = json!(password.expose());
                }
                if !discriminator.is_empty() {
                    body["discriminator"] = json!(discriminator);
                }
                if !ticket.is_empty() {
                    body["mfa_method"] = json!("email_code");
                    body["email_code_ticket"] = json!(ticket);
                    body["email_code"] = json!(code);
                } else if !code.is_empty() {
                    body["mfa_method"] = json!("totp");
                    body["mfa_code"] = json!(code);
                }
                ("/users/@me".to_owned(), body)
            }
            Change::Volume {
                community,
                volume,
                no_everyone,
                no_roles,
            } => (
                rules_path(community),
                json!({
                    "message_notifications": volume.level,
                    "muted": volume.muted,
                    "mute_config": mute(volume),
                    "unread_badges": (volume.badges != Volume::INHERIT).then_some(volume.badges),
                    "suppress_everyone": no_everyone,
                    "suppress_roles": no_roles,
                }),
            ),
            Change::Mention(flags) => ("/users/@me".to_owned(), json!({ "mention_flags": flags })),
            Change::Channels {
                community,
                channels,
            } => {
                let channels: serde_json::Map<_, _> = channels
                    .iter()
                    .map(|(id, volume)| (id.clone(), channel(volume)))
                    .collect();
                (
                    rules_path(community),
                    json!({ "channel_overrides": channels }),
                )
            }
        };
        let url = self.url(&path);
        if matches!(change, Change::Profile(_) | Change::Member { .. }) {
            self.http
                .empty_slow(Method::PATCH, &url, Some(token), &body)
        } else {
            self.http
                .empty(Method::PATCH, &url, Some(token), Some(&body))
        }
    }
}

fn rules_path(community: &str) -> String {
    let community = if community.is_empty() {
        "@me"
    } else {
        community
    };
    format!("/users/@me/guilds/{community}/settings")
}

fn mute(volume: &Volume) -> Value {
    if !volume.muted || volume.until.is_empty() {
        return Value::Null;
    }
    json!({ "end_time": volume.until, "selected_time_window": volume.window })
}

fn channel(volume: &Volume) -> Value {
    let badges = (volume.badges != Volume::INHERIT).then_some(volume.badges);
    let mut body = json!({
        "collapsed": volume.collapsed,
        "message_notifications": volume.level,
        "muted": volume.muted,
        "mute_config": mute(volume),
        "unread_badges": badges,
    });
    if volume.flags != 0 {
        body["flags"] = json!(volume.flags);
    }
    body
}

pub(crate) fn filled(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

fn custom_status(custom: &CustomStatus) -> Value {
    if custom.text.is_empty() && custom.emoji.is_empty() && custom.emoji_id.is_empty() {
        return Value::Null;
    }
    let mut body = json!({ "text": filled(&custom.text), "expires_at": filled(&custom.until) });
    if custom.emoji_id.is_empty() {
        body["emoji_name"] = json!(filled(&custom.emoji));
    } else {
        body["emoji_id"] = json!(custom.emoji_id);
    }
    body
}
