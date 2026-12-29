use serde_json::{Value, json};

use crate::{gateway, mock_user, not_found};

const MANAGE_GUILD: u64 = 32;
const MEMBERS_PAGE_PERMISSIONS: u64 = 2 | 4 | MANAGE_GUILD | (1 << 27) | (1 << 28) | (1 << 40);
const FLUXER_EPOCH_SECONDS: i64 = 1_420_070_400;

pub(crate) fn api(id: &str, body: &Value, gateway: &gateway::State) -> (u16, Value) {
    let Some(guild) = gateway.guilds.iter().find(|guild| guild["id"] == id) else {
        return not_found();
    };
    let me = &gateway.user["id"];
    let guild_members = array(&guild["members"]);
    let Some(account) = guild_members
        .iter()
        .find(|member| member["user"]["id"] == *me)
    else {
        return not_found();
    };
    let owner = guild["properties"]["owner_id"] == *me;
    let mut permissions = array(&guild["roles"])
        .iter()
        .filter(|role| role["id"] == id || array(&account["roles"]).contains(&role["id"]))
        .filter_map(|role| role["permissions"].as_str()?.parse::<u64>().ok())
        .fold(0, |bits, role| bits | role);
    if owner || permissions & 8 != 0 {
        permissions = u64::MAX;
    }
    let mfa_ok = guild["properties"]["mfa_level"].as_u64().unwrap_or(0) == 0
        || owner
        || gateway.user["mfa_enabled"] == true;
    if permissions & MEMBERS_PAGE_PERMISSIONS == 0 || !mfa_ok {
        return (403, json!({"code": "MISSING_PERMISSIONS"}));
    }
    let can_view_invites = permissions & MANAGE_GUILD != 0;
    let mut members: Vec<_> = guild_members
        .iter()
        .filter_map(|member| {
            let user_id = member["user"]["id"].as_str()?;
            Some(result(id, user_id, member, can_view_invites))
        })
        .collect();
    if id == "10" {
        for (user_id, name, _) in &gateway.members {
            if !members.iter().any(|member| member["user_id"] == *user_id) {
                let (status, user) = mock_user(user_id);
                let user = if status == 200 {
                    user
                } else {
                    json!({"username": name})
                };
                let member = json!({"user": user, "roles": []});
                members.push(result(id, user_id, &member, can_view_invites));
            }
        }
    }

    let query = body["query"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    members.retain(|member| {
        let timestamp = member["joined_at"].as_i64().unwrap_or_default();
        let created = member["user_id"]
            .as_str()
            .and_then(|id| id.parse::<u64>().ok())
            .map_or(0, |snowflake| {
                ((snowflake >> 22) / 1000) as i64 + FLUXER_EPOCH_SECONDS
            });
        (query.is_empty()
            || member["user_id"] == query
            || ["username", "global_name", "nickname"]
                .iter()
                .filter_map(|field| member[*field].as_str())
                .any(|name| name.to_lowercase().contains(&query)))
            && array(&body["role_ids"])
                .iter()
                .all(|role| array(&member["role_ids"]).contains(role))
            && in_range(timestamp, &body["joined_at_gte"], &body["joined_at_lte"])
            && in_range(
                created,
                &body["user_created_at_gte"],
                &body["user_created_at_lte"],
            )
            && (!can_view_invites
                || (matches_filter(
                    &body["join_source_type"],
                    &member["supplemental"]["join_source_type"],
                ) && matches_filter(
                    &body["source_invite_code"],
                    &member["supplemental"]["source_invite_code"],
                )))
    });
    let descending = body["sort_order"] != "asc";
    members.sort_by(|a, b| {
        let order = a["joined_at"].as_u64().cmp(&b["joined_at"].as_u64());
        if descending { order.reverse() } else { order }
    });
    let total = members.len();
    let offset = body["offset"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    let limit = body["limit"].as_u64().unwrap_or(25).clamp(1, 100);
    let page: Vec<_> = members
        .into_iter()
        .skip(offset)
        .take(limit as usize)
        .collect();
    (
        200,
        json!({
            "guild_id": id, "members": page, "page_result_count": page.len(),
            "total_result_count": total, "indexing": false
        }),
    )
}

fn result(guild: &str, id: &str, member: &Value, can_view_invites: bool) -> Value {
    let user = &member["user"];
    let (_, fallback) = mock_user(id);
    let (joined_at, source, invite, inviter) = match (guild, id) {
        ("10", "1") => (1_730_539_800, Some(1), Some("fluxer-pt"), Some("2")),
        ("10", "2") | ("12", "1") => (1_741_953_600, Some(0), None, None),
        _ => (1_755_713_700, Some(1), Some("fluxer-pt"), Some("1")),
    };
    let supplemental = if can_view_invites {
        json!({"join_source_type": source, "source_invite_code": invite, "inviter_id": inviter})
    } else {
        json!({"join_source_type": null, "source_invite_code": null, "inviter_id": null})
    };
    json!({
        "id": format!("{guild}_{id}"), "guild_id": guild, "user_id": id,
        "username": user["username"].as_str().or_else(|| fallback["username"].as_str()).unwrap_or(id),
        "discriminator": user["discriminator"].as_str().unwrap_or("0000"),
        "global_name": user.get("global_name").unwrap_or(&fallback["global_name"]),
        "nickname": member["nick"], "role_ids": array(&member["roles"]),
        "joined_at": joined_at, "supplemental": supplemental,
        "is_bot": user["bot"].as_bool().unwrap_or(false),
    })
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn matches_filter(filter: &Value, value: &Value) -> bool {
    let values = array(filter);
    values.is_empty() || values.contains(value)
}

fn in_range(value: i64, min: &Value, max: &Value) -> bool {
    min.as_i64().is_none_or(|min| value >= min) && max.as_i64().is_none_or(|max| value <= max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_details_and_filters_require_manage_guild() {
        let mut gateway = gateway::State::default();
        gateway.guilds[0]["roles"][1]["permissions"] = json!("2");
        let (status, page) = api("10", &json!({"source_invite_code": ["missing"]}), &gateway);
        assert_eq!(status, 200);
        assert_eq!(page["total_result_count"], 4);
        assert!(array(&page["members"]).iter().all(|member| {
            member["supplemental"]
                == json!({"join_source_type": null, "source_invite_code": null, "inviter_id": null})
        }));
    }
}
