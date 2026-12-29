//! Searches indexed members of a community.

use serde::{Deserialize, Serialize};
use ureq::http::Method;

use crate::{Instance, NetError, Secret};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MemberSearchParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub role_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<String>,
    /// Unix seconds, inclusive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joined_at_gte: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joined_at_lte: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub join_source_type: Vec<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub source_invite_code: Vec<String>,
    /// Unix seconds, inclusive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_created_at_gte: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_created_at_lte: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MemberSearchResponse {
    pub guild_id: String,
    pub members: Vec<SearchableMember>,
    pub page_result_count: u64,
    pub total_result_count: u64,
    pub indexing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SearchableMember {
    pub id: String,
    pub guild_id: String,
    pub user_id: String,
    pub username: String,
    pub discriminator: String,
    pub global_name: Option<String>,
    pub nickname: Option<String>,
    pub role_ids: Vec<String>,
    /// When the member joined, in Unix seconds.
    pub joined_at: i64,
    pub supplemental: MemberSupplemental,
    pub is_bot: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MemberSupplemental {
    pub join_source_type: Option<u64>,
    pub source_invite_code: Option<String>,
    pub inviter_id: Option<String>,
}

impl Instance {
    pub fn search_members(
        &self,
        token: &Secret,
        guild_id: &str,
        params: &MemberSearchParams,
    ) -> Result<MemberSearchResponse, NetError> {
        let url = self.url(&format!("/guilds/{guild_id}/members-search"));
        let body = serde_json::json!(params);
        self.http.json(Method::POST, &url, Some(token), Some(&body))
    }
}
