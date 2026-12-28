use crate::{Instance, NetError, SearchHit, Secret, search::parse_search_hits};
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::http::Method;

#[derive(Clone, Default)]
pub struct MentionFilters {
    pub exclude_everyone: bool,
    pub exclude_roles: bool,
    pub current_only: bool,
}

pub enum InboxRequest {
    Unread(Vec<(String, String)>),
    Mentions {
        filters: MentionFilters,
        guild: Option<String>,
        before: Option<String>,
    },
    Context {
        channel: String,
        message: String,
    },
    Remove(String),
    Read(Vec<String>),
}

#[derive(Deserialize)]
struct Batch {
    channels: Vec<Preview>,
}

#[derive(Deserialize)]
struct Preview {
    messages: Vec<Value>,
}

pub const MENTION_LIMIT: usize = 50;

impl Instance {
    pub fn inbox(
        &self,
        token: &Secret,
        me: &str,
        request: InboxRequest,
    ) -> Result<Vec<SearchHit>, NetError> {
        let mentions = self.url("/users/@me/mentions");
        match request {
            InboxRequest::Unread(channels) => {
                let mut hits = Vec::new();
                for group in channels.chunks(5) {
                    let requests: Vec<_> = group
                        .iter()
                        .map(|(channel, seen)| {
                            let mut request = json!({"channel_id": channel, "limit":25});
                            if !seen.is_empty() {
                                request["after"] = json!(seen);
                            }
                            request
                        })
                        .collect();
                    let batch: Batch = self.http.json(
                        Method::POST,
                        &self.url("/channels/messages/bulk"),
                        Some(token),
                        Some(&json!({"requests":requests})),
                    )?;
                    for preview in batch.channels {
                        hits.extend(parse_search_hits(&preview.messages, me)?);
                    }
                }
                Ok(hits)
            }
            InboxRequest::Mentions {
                filters,
                guild,
                before,
            } => {
                let mut url = format!(
                    "{mentions}?everyone={}&roles={}&guilds={}&limit={MENTION_LIMIT}",
                    !filters.exclude_everyone, !filters.exclude_roles, !filters.current_only
                );
                if filters.current_only
                    && let Some(id) = guild
                {
                    url.push_str(&format!("&guild_id={id}"));
                }
                if let Some(cursor) = before {
                    url.push_str(&format!("&before={cursor}"));
                }
                let messages: Vec<Value> = self.http.json(Method::GET, &url, Some(token), None)?;
                parse_search_hits(&messages, me)
            }
            InboxRequest::Context { channel, message } => {
                let url = self.url(&format!(
                    "/channels/{channel}/messages?around={message}&limit=11"
                ));
                let messages: Vec<Value> = self.http.json(Method::GET, &url, Some(token), None)?;
                parse_search_hits(&messages, me)
            }
            InboxRequest::Remove(id) => {
                self.http.empty(
                    Method::DELETE,
                    &format!("{mentions}/{id}"),
                    Some(token),
                    None,
                )?;
                Ok(vec![])
            }
            InboxRequest::Read(ids) => {
                for batch in ids.chunks(100) {
                    self.http.empty(
                        Method::POST,
                        &format!("{mentions}/read"),
                        Some(token),
                        Some(&json!({"message_ids":batch})),
                    )?;
                }
                Ok(vec![])
            }
        }
    }
}
