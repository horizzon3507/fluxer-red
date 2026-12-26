use serde::Deserialize;
use ureq::http::Method;

use crate::{Instance, NetError, Secret};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    #[serde(default)]
    pub discriminator: Option<String>,
    pub global_name: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
}

impl User {
    pub fn display_name(&self) -> &str {
        self.global_name.as_deref().unwrap_or(&self.username)
    }
}

impl Instance {
    pub fn me(&self, token: &Secret) -> Result<User, NetError> {
        self.http
            .json(Method::GET, &self.url("/users/@me"), Some(token), None)
    }

    /// Up to `limit` messages of a channel, newest first, as the API writes them.
    pub(crate) fn messages(
        &self,
        token: &Secret,
        channel: &str,
        limit: u64,
        before: Option<&str>,
    ) -> Result<String, NetError> {
        let before = before.map(|id| format!("&before={id}")).unwrap_or_default();
        let path = format!("/channels/{channel}/messages?limit={limit}{before}");
        self.http.text(Method::GET, &self.url(&path), Some(token))
    }

    /// Ends the session this token belongs to.
    pub fn sign_out(&self, token: &Secret) -> Result<(), NetError> {
        self.http
            .empty(Method::POST, &self.url("/auth/logout"), Some(token), None)
    }
}
