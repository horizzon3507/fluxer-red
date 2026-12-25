use std::{thread, time::Duration};

use serde::Deserialize;
use serde_json::json;
use ureq::http::Method;

use crate::{Instance, NetError, Secret, User};

const CANCEL_TRIES: usize = 3;
const CANCEL_WAIT: Duration = Duration::from_millis(500);
const CANCEL_WAIT_LIMIT: Duration = Duration::from_secs(10);

/// A login that waits for the person to approve it in the browser.
#[derive(Debug, Clone)]
pub struct Handoff {
    instance: Instance,
    code: String,
    poll_secret: Secret,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandoffStatus {
    Pending,
    Denied,
    Expired,
    /// The server sends the token only once.
    Completed {
        token: Secret,
        user: Option<User>,
    },
}

#[derive(Deserialize)]
struct Started {
    code: String,
    poll_secret: Secret,
}

#[derive(Deserialize)]
struct Status {
    status: String,
    token: Option<Secret>,
    user: Option<User>,
}

impl Handoff {
    pub fn start(instance: &Instance) -> Result<Self, NetError> {
        let Started { code, poll_secret } = instance.http.json(
            Method::POST,
            &instance.url("/auth/handoff/initiate"),
            None,
            Some(&json!({})),
        )?;
        // The code goes into addresses.
        let code: String = code.chars().filter(|c| *c != '-').collect();
        if code.is_empty() || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(NetError::BadAnswer("the login code is malformed".into()));
        }
        Ok(Self {
            instance: instance.clone(),
            code,
            poll_secret,
        })
    }

    /// The code in two halves, as the browser shows it.
    pub fn code(&self) -> String {
        let (a, b) = self.code.split_at(self.code.len() / 2);
        format!("{a}-{b}")
    }

    pub fn approval_page(&self) -> String {
        self.instance.approval_page(&self.code())
    }

    pub fn status(&self) -> Result<HandoffStatus, NetError> {
        let answer: Status = self.instance.http.json(
            Method::POST,
            &self.url("/status"),
            None,
            Some(&json!({ "poll_secret": self.poll_secret.expose() })),
        )?;
        match (answer.status.as_str(), answer.token) {
            ("pending", _) => Ok(HandoffStatus::Pending),
            ("denied", _) => Ok(HandoffStatus::Denied),
            ("expired", _) => Ok(HandoffStatus::Expired),
            ("completed", Some(token)) => Ok(HandoffStatus::Completed {
                token,
                user: answer.user,
            }),
            _ => Err(NetError::BadAnswer("unknown login status".into())),
        }
    }

    /// Withdraws the code. If the person had already approved it, this ends the new session.
    ///
    /// Withdrawing throws away a token that is ready without ending its session, so this first
    /// asks for the token, and asks again if the server is busy.
    pub fn cancel(&self) -> Result<(), NetError> {
        for _ in 0..CANCEL_TRIES {
            match self.status() {
                Ok(HandoffStatus::Completed { token, .. }) => {
                    return self.instance.sign_out(&token);
                }
                Ok(HandoffStatus::Denied | HandoffStatus::Expired) => return Ok(()),
                Ok(HandoffStatus::Pending) => break,
                Err(NetError::Api { retry_after, .. }) => {
                    thread::sleep(retry_after.unwrap_or(CANCEL_WAIT).min(CANCEL_WAIT_LIMIT));
                }
                Err(_) => thread::sleep(CANCEL_WAIT),
            }
        }
        self.instance.http.empty(
            Method::DELETE,
            &self.url(""),
            None,
            Some(&json!({ "poll_secret": self.poll_secret.expose() })),
        )
    }

    fn url(&self, action: &str) -> String {
        self.instance
            .url(&format!("/auth/handoff/{}{action}", self.code))
    }
}
