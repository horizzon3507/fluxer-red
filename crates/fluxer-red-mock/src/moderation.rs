use std::collections::HashMap;

use serde_json::{Value, json};
use tiny_http::Method;

use crate::{State as Server, gateway, members_search::array, not_found};

const KICK_MEMBERS: u64 = 2;
const BAN_MEMBERS: u64 = 4;
const ADMINISTRATOR: u64 = 8;
const CHANGE_NICKNAME: u64 = 1 << 26;
const MANAGE_NICKNAMES: u64 = 1 << 27;
const MANAGE_ROLES: u64 = 1 << 28;
const MODERATE_MEMBERS: u64 = 1 << 40;

#[derive(Default)]
pub(crate) struct State {
    bans: HashMap<(String, String), Value>,
}

pub(crate) fn api(
    method: &Method,
    guild_id: &str,
    path: &[&str],
    body: &Value,
    state: &mut Server,
) -> (u16, Value) {
    let (["members" | "bans", target] | ["members", target, "roles", _]) = path else {
        return not_found();
    };
    let gateway = &mut state.gateway;
    let me = gateway.user["id"].as_str().unwrap_or_default();
    let target = if *target == "@me" { me } else { *target };
    let Some(guild) = gateway.guilds.iter_mut().find(|g| g["id"] == guild_id) else {
        return not_found();
    };
    let members = array(&guild["members"]);
    let Some(account) = members.iter().find(|m| m["user"]["id"] == me) else {
        return not_found();
    };
    let Some(at) = members.iter().position(|m| m["user"]["id"] == target) else {
        return not_found();
    };

    let roles = array(&guild["roles"]);
    let owner = &guild["properties"]["owner_id"];
    let owns_guild = owner == me;
    let mut perms = permissions(roles, guild_id, account);
    if owns_guild || perms & ADMINISTRATOR != 0 {
        perms = u64::MAX;
    }
    if !owns_guild && guild["properties"]["mfa_level"] == 1 && gateway.user["mfa_enabled"] != true {
        perms &= !(KICK_MEMBERS | BAN_MEMBERS | MANAGE_ROLES | MODERATE_MEMBERS);
    }
    let own_role = highest_role(roles, account);
    let manage_target =
        owns_guild || (owner != target && higher(own_role, highest_role(roles, &members[at])));
    let moderate_target = me != target && manage_target;
    match (method, path) {
        (Method::Get, ["members", _]) => (200, members[at].clone()),
        (Method::Patch, ["members", _]) => {
            if let Some(nick) = body.get("nick") {
                if me == target {
                    if perms & CHANGE_NICKNAME == 0 {
                        return (200, members[at].clone());
                    }
                } else if perms & MANAGE_NICKNAMES == 0 || !manage_target {
                    return forbidden();
                }
                if !nick.is_null()
                    && !nick
                        .as_str()
                        .is_some_and(|s| !s.is_empty() && s.encode_utf16().count() <= 32)
                {
                    return (400, json!({"code": "INVALID_FORM_BODY"}));
                }
            }
            if body.get("communication_disabled_until").is_some()
                && (!moderate_target
                    || perms & MODERATE_MEMBERS == 0
                    || permissions(roles, guild_id, &members[at]) & ADMINISTRATOR != 0)
            {
                return forbidden();
            }
            let mut body = body.clone();
            if !crate::account::keep_images(&mut body) {
                return (400, json!({"code": "INVALID_FORM_BODY"}));
            }
            let member = &mut guild["members"][at];
            let own: &[&str] = if me == target {
                &[
                    "pronouns",
                    "bio",
                    "accent_color",
                    "avatar",
                    "banner",
                    "profile_flags",
                ]
            } else {
                &[]
            };
            for key in ["nick", "communication_disabled_until", "timeout_reason"]
                .iter()
                .chain(own)
            {
                if let Some(value) = body.get(key) {
                    member[*key] = value.clone();
                }
            }
            let member = member.clone();
            member_changed(gateway, guild_id, &member);
            (200, member)
        }
        (Method::Put | Method::Delete, ["members", _, "roles", role_id]) => {
            let Some(role) = roles
                .iter()
                .find(|role| role["id"] == *role_id && *role_id != guild_id)
            else {
                return not_found();
            };
            if role["managed"] == true
                || perms & MANAGE_ROLES == 0
                || !(owns_guild || higher(own_role, Some(role)))
            {
                return forbidden();
            }
            let member = &mut guild["members"][at];
            let mut assigned = array(&member["roles"]).to_vec();
            if *method == Method::Put {
                if !assigned.iter().any(|id| id == *role_id) {
                    assigned.push(json!(role_id));
                }
            } else {
                assigned.retain(|id| id != *role_id);
            }
            member["roles"] = json!(assigned);
            let member = member.clone();
            member_changed(gateway, guild_id, &member);
            (204, Value::Null)
        }
        (Method::Delete, ["members", _]) | (Method::Put, ["bans", _]) => {
            let ban = *method == Method::Put;
            let permission = if ban { BAN_MEMBERS } else { KICK_MEMBERS };
            if !moderate_target || perms & permission == 0 {
                return forbidden();
            }
            if ban {
                state
                    .moderation
                    .bans
                    .insert((guild_id.into(), target.into()), body.clone());
            }
            let member = guild["members"]
                .as_array_mut()
                .expect("guild members")
                .remove(at);
            let removed = json!({"guild_id": guild_id, "user": member["user"]});
            if guild_id == "10" {
                gateway
                    .members
                    .retain(|(id, ..)| member["user"]["id"] != id.as_str());
                gateway.refresh_member_lists();
            }
            gateway.dispatch("GUILD_MEMBER_REMOVE", &removed);
            (204, Value::Null)
        }
        _ => not_found(),
    }
}

fn member_changed(gateway: &mut gateway::State, guild_id: &str, member: &Value) {
    let mut event = member.clone();
    event["guild_id"] = json!(guild_id);
    gateway.dispatch("GUILD_MEMBER_UPDATE", &event);
    if guild_id == "10" {
        gateway.refresh_member_lists();
    }
}

fn permissions(roles: &[Value], guild_id: &str, member: &Value) -> u64 {
    roles
        .iter()
        .filter(|role| role["id"] == guild_id || array(&member["roles"]).contains(&role["id"]))
        .filter_map(|role| role["permissions"].as_str()?.parse::<u64>().ok())
        .fold(0, |bits, role| bits | role)
}

fn highest_role<'a>(roles: &'a [Value], member: &Value) -> Option<&'a Value> {
    roles
        .iter()
        .filter(|role| array(&member["roles"]).contains(&role["id"]))
        .max_by_key(|role| rank(role))
}

fn higher(left: Option<&Value>, right: Option<&Value>) -> bool {
    left.map(rank) > right.map(rank)
}

fn rank(role: &Value) -> (i64, std::cmp::Reverse<u64>) {
    let id = role["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .unwrap_or(u64::MAX);
    (
        role["position"].as_i64().unwrap_or_default(),
        std::cmp::Reverse(id),
    )
}

fn forbidden() -> (u16, Value) {
    (403, json!({"code": "MISSING_PERMISSIONS"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ban_records_options_and_removes_membership() {
        let mut state = Server::default();
        let body = json!({"delete_message_seconds": 3600, "reason": "spam", "ban_duration_seconds": 86400});
        let response = api(&Method::Put, "10", &["bans", "3"], &body, &mut state);
        assert_eq!(response, (204, Value::Null));
        assert_eq!(
            state.moderation.bans.get(&("10".into(), "3".into())),
            Some(&body)
        );
        assert_eq!(
            api(
                &Method::Get,
                "10",
                &["members", "3"],
                &Value::Null,
                &mut state
            )
            .0,
            404
        );
    }
}
