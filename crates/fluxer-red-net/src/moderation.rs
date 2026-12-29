//! Member moderation in a community.

use serde::Deserialize;
use serde_json::json;
use ureq::http::Method;

use crate::{Instance, NetError, Secret};

#[derive(Deserialize)]
struct MemberTimeout {
    communication_disabled_until: Option<String>,
}

impl Instance {
    pub fn member_timeout(
        &self,
        token: &Secret,
        guild_id: &str,
        user_id: &str,
    ) -> Result<Option<String>, NetError> {
        let url = self.url(&format!("/guilds/{guild_id}/members/{user_id}"));
        let member: MemberTimeout = self.http.json(Method::GET, &url, Some(token), None)?;
        Ok(member.communication_disabled_until)
    }

    pub fn update_member_nickname(
        &self,
        token: &Secret,
        guild_id: &str,
        user_id: Option<&str>,
        nick: Option<&str>,
    ) -> Result<(), NetError> {
        let user_id = user_id.unwrap_or("@me");
        let url = self.url(&format!("/guilds/{guild_id}/members/{user_id}"));
        let body = json!({ "nick": nick });
        self.http
            .empty(Method::PATCH, &url, Some(token), Some(&body))
    }

    pub fn add_member_role(
        &self,
        token: &Secret,
        guild_id: &str,
        user_id: &str,
        role_id: &str,
    ) -> Result<(), NetError> {
        let url = self.url(&format!(
            "/guilds/{guild_id}/members/{user_id}/roles/{role_id}"
        ));
        self.http.empty(Method::PUT, &url, Some(token), None)
    }

    pub fn remove_member_role(
        &self,
        token: &Secret,
        guild_id: &str,
        user_id: &str,
        role_id: &str,
    ) -> Result<(), NetError> {
        let url = self.url(&format!(
            "/guilds/{guild_id}/members/{user_id}/roles/{role_id}"
        ));
        self.http.empty(Method::DELETE, &url, Some(token), None)
    }

    pub fn timeout_member(
        &self,
        token: &Secret,
        guild_id: &str,
        user_id: &str,
        until: Option<&str>,
        reason: Option<&str>,
    ) -> Result<(), NetError> {
        let url = self.url(&format!("/guilds/{guild_id}/members/{user_id}"));
        let mut body = json!({ "communication_disabled_until": until });
        if let Some(reason) = reason.filter(|reason| !reason.is_empty()) {
            body["timeout_reason"] = json!(reason);
        }
        self.http
            .empty(Method::PATCH, &url, Some(token), Some(&body))
    }

    pub fn kick_member(
        &self,
        token: &Secret,
        guild_id: &str,
        user_id: &str,
    ) -> Result<(), NetError> {
        let url = self.url(&format!("/guilds/{guild_id}/members/{user_id}"));
        self.http.empty(Method::DELETE, &url, Some(token), None)
    }

    pub fn ban_member(
        &self,
        token: &Secret,
        guild_id: &str,
        user_id: &str,
        delete_message_seconds: u64,
        reason: Option<&str>,
        ban_duration_seconds: u64,
    ) -> Result<(), NetError> {
        let url = self.url(&format!("/guilds/{guild_id}/bans/{user_id}"));
        let body = json!({
            "delete_message_seconds": delete_message_seconds,
            "reason": reason,
            "ban_duration_seconds": ban_duration_seconds,
        });
        self.http.empty(Method::PUT, &url, Some(token), Some(&body))
    }
}
