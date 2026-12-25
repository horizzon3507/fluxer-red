use serde::Deserialize;
use ureq::http::Method;

use crate::{Instance, NetError, Secret};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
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

    /// Ends the session this token belongs to.
    pub fn sign_out(&self, token: &Secret) -> Result<(), NetError> {
        self.http
            .empty(Method::POST, &self.url("/auth/logout"), Some(token), None)
    }
}
