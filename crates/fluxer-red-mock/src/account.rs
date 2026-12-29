//! The account's own profile, status and names.

use serde_json::{Value, json};

use crate::{Mock, State};

impl Mock {
    /// The account as its own client sees it.
    pub fn account(&self) -> Value {
        self.state().gateway.user.clone()
    }

    /// The settings that go with the account to every client.
    pub fn account_settings(&self) -> Value {
        self.state().gateway.user_settings.clone()
    }

    /// Simulate another device winning the next preferences write.
    pub fn race_preferences(&self, snapshot: String) {
        self.state().concurrent_preferences = Some(snapshot);
    }

    /// The account's nickname in a community.
    pub fn nick(&self, community: &str) -> Option<String> {
        let mut state = self.state();
        let member = state.gateway.own_member(community)?;
        member["nick"].as_str().map(str::to_owned)
    }

    /// The notification settings of a community, or of direct messages for none.
    pub fn notifications(&self, community: Option<&str>) -> Value {
        let state = self.state();
        let mut settings = state.gateway.settings.iter();
        settings
            .find(|s| s["guild_id"].as_str() == community)
            .cloned()
            .unwrap_or_default()
    }

    /// The status the last client said it has.
    pub fn shown_status(&self) -> Option<String> {
        self.state().gateway.shown_status.clone()
    }

    /// Changes something as another client of the account would. `path` starts after the version.
    pub fn change(&self, path: &str, body: &Value) {
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let (status, answer) = patch(&parts, body, &mut self.state());
        assert_eq!(status, 200, "{answer}");
    }
}

pub(crate) fn patch(path: &[&str], body: &Value, state: &mut State) -> (u16, Value) {
    let gateway = &mut state.gateway;
    match path {
        ["users", "@me"] => {
            if too_long(body, &[("global_name", 32), ("pronouns", 40), ("bio", 320)]) {
                return invalid();
            }
            let mut body = body.clone();
            if let Some(fields) = body.as_object_mut() {
                let mut proof = fields.remove("password");
                proof = fields.remove("mfa_code").or(proof);
                if fields.remove("email_code_ticket").is_some() {
                    proof = fields.remove("email_code").or(proof);
                }
                fields.remove("mfa_method");
                if fields.contains_key("username") && proof.is_none() {
                    return (403, json!({ "code": "SUDO_MODE_REQUIRED" }));
                }
            }
            if !keep_images(&mut body) {
                return invalid();
            }
            let body = &body;
            merge(&mut gateway.user, body);
            // The server answers the `mention_flags` of a PATCH as `mention_reply_flags` in the
            // user object.
            if let Some(flags) = body.get("mention_flags") {
                gateway.user["mention_reply_flags"] = flags.clone();
                gateway
                    .user
                    .as_object_mut()
                    .unwrap()
                    .remove("mention_flags");
            }
            let user = gateway.user.clone();
            gateway.dispatch("USER_UPDATE", &user);
            (200, user)
        }
        ["users", "@me", "settings"] => {
            if too_long(&body["custom_status"], &[("text", 128)]) {
                return invalid();
            }
            if body.get("synced_preferences_base_hash").is_some()
                && let Some(snapshot) = state.concurrent_preferences.take()
            {
                gateway.user_settings["synced_preferences"] = json!(snapshot);
                return (409, json!({"code":"SYNCED_PREFERENCES_CONFLICT"}));
            }
            merge(&mut gateway.user_settings, body);
            let settings = gateway.user_settings.clone();
            gateway.dispatch("USER_SETTINGS_UPDATE", &settings);
            (200, settings)
        }
        ["users", "@me", "guilds", community, "settings"] => {
            let id = match *community {
                "@me" => Value::Null,
                id => json!(id),
            };
            let at = gateway.settings.iter().position(|s| s["guild_id"] == id);
            let mut settings = at.map_or_else(
                || json!({ "guild_id": id, "message_notifications": 3, "muted": false, "version": 0 }),
                |at| gateway.settings.remove(at),
            );
            merge(&mut settings, body);
            settings["version"] = json!(settings["version"].as_u64().unwrap_or(0) + 1);
            gateway.settings.push(settings.clone());
            gateway.dispatch("USER_GUILD_SETTINGS_UPDATE", &settings);
            (200, settings)
        }
        _ => crate::not_found(),
    }
}

/// Puts a hash in the place of each image sent, as the media service would.
pub(crate) fn keep_images(body: &mut Value) -> bool {
    for key in ["avatar", "banner"] {
        match body.get(key) {
            Some(Value::String(url)) if url.starts_with("data:image/") => {
                body[key] = json!(format!("new-{key}-{}", url.len()));
            }
            Some(Value::String(_)) => return false,
            _ => {}
        }
    }
    true
}

/// Shows what the account saved for itself in the community asked for.
pub(crate) fn own_profile(profile: &mut Value, query: &str, gateway: &mut crate::gateway::State) {
    if profile["user"]["id"] != gateway.user["id"] {
        return;
    }
    let saved = |value: &Value| (!value.is_null()).then(|| value.clone());
    for key in ["global_name", "avatar", "banner", "accent_color", "bio"] {
        if let Some(value) = saved(&gateway.user[key]) {
            profile["user"][key] = value;
        }
    }
    for key in ["banner", "accent_color", "bio", "pronouns"] {
        if let Some(value) = saved(&gateway.user[key]) {
            profile["user_profile"][key] = value;
        }
    }
    let guild = query
        .split('&')
        .find_map(|pair| pair.strip_prefix("guild_id="));
    let Some(member) = guild.and_then(|id| gateway.own_member(id)) else {
        return;
    };
    for key in ["nick", "avatar", "banner", "profile_flags"] {
        profile["guild_member"][key] = member[key].clone();
    }
    profile["guild_member_profile"] = json!({
        "bio": member["bio"],
        "pronouns": member["pronouns"],
        "accent_color": member["accent_color"],
        "banner": member["banner"],
    });
}

/// The badges of the account, hidden or not as the choice says.
pub(crate) fn badges(choice: &Value) -> Value {
    let hidden = |key: &str| {
        choice["hidden_profile_badges"]
            .as_array()
            .is_some_and(|keys| keys.iter().any(|k| k == key))
    };
    let badge = |key: &str, label: &str, caption: &str| {
        json!({
            "key": key, "kind": key, "label": label, "caption": caption,
            "asset": null, "asset_url": null, "hidden": hidden(key),
        })
    };
    let own = [
        badge("bug_hunter", "Caça-bugs do Fluxer", "Bugs"),
        badge("visionary", "Visionary do Fluxer", "Visionary"),
        badge("operator_pass", "Operator Pass", "Pass"),
    ];
    let shown: Vec<&Value> = own.iter().filter(|b| b["hidden"] == false).collect();
    json!({ "profile_badges": shown, "own_badges": own })
}

fn merge(old: &mut Value, new: &Value) {
    for (key, value) in new.as_object().into_iter().flatten() {
        old[key] = value.clone();
    }
}

/// An empty text is refused too, as the real one does.
fn too_long(body: &Value, limits: &[(&str, usize)]) -> bool {
    limits.iter().any(|(key, limit)| {
        body[key]
            .as_str()
            .is_some_and(|text| text.is_empty() || text.encode_utf16().count() > *limit)
    })
}

fn invalid() -> (u16, Value) {
    (
        400,
        json!({ "code": "INVALID_FORM_BODY", "message": "Invalid form body" }),
    )
}
