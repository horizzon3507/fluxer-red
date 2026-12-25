use std::{fmt, time::Duration};

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use ureq::{
    Agent, Body,
    http::{Method, Request, Response, header},
};

use crate::Secret;

const MAX_BODY: u64 = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetError {
    /// The request didn't get an answer.
    Unreachable(String),
    /// The server refused the request.
    Api {
        status: u16,
        code: String,
        retry_after: Option<Duration>,
    },
    /// The answer doesn't have the shape the API documents.
    BadAnswer(String),
}

impl NetError {
    /// The token is no longer good.
    pub fn is_signed_out(&self) -> bool {
        matches!(self, Self::Api { status: 401, .. })
    }
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(why) => write!(f, "no answer from the server: {why}"),
            Self::Api { status, code, .. } => write!(f, "the server answered {status} {code}"),
            Self::BadAnswer(why) => write!(f, "unexpected answer from the server: {why}"),
        }
    }
}

impl std::error::Error for NetError {}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    code: String,
    retry_after: Option<f64>,
}

#[derive(Debug, Clone)]
pub(crate) struct Http(Agent);

impl Http {
    /// `https_only` also applies to redirects.
    pub fn new(https_only: bool) -> Self {
        let config = Agent::config_builder()
            .https_only(https_only)
            .http_status_as_error(false)
            .timeout_global(Some(TIMEOUT))
            .user_agent(user_agent())
            .build();
        Self(config.into())
    }

    pub fn json<T: DeserializeOwned>(
        &self,
        method: Method,
        url: &str,
        token: Option<&Secret>,
        body: Option<&Value>,
    ) -> Result<T, NetError> {
        let mut answer = self.send(method, url, token, body)?;
        let bytes = read(&mut answer)?;
        // The error text could quote the body, and so a token. Keep only where it went wrong.
        serde_json::from_slice(&bytes).map_err(|e| {
            NetError::BadAnswer(format!("{:?} at {}:{}", e.classify(), e.line(), e.column()))
        })
    }

    /// The body as it came, for the core to read.
    pub fn text(
        &self,
        method: Method,
        url: &str,
        token: Option<&Secret>,
    ) -> Result<String, NetError> {
        let mut answer = self.send(method, url, token, None)?;
        String::from_utf8(read(&mut answer)?)
            .map_err(|_| NetError::BadAnswer("the answer isn't UTF-8".into()))
    }

    pub fn empty(
        &self,
        method: Method,
        url: &str,
        token: Option<&Secret>,
        body: Option<&Value>,
    ) -> Result<(), NetError> {
        self.send(method, url, token, body).map(drop)
    }

    fn send(
        &self,
        method: Method,
        url: &str,
        token: Option<&Secret>,
        body: Option<&Value>,
    ) -> Result<Response<Body>, NetError> {
        let mut request = Request::builder().method(method).uri(url);
        if let Some(token) = token {
            request = request.header(header::AUTHORIZATION, token.expose());
        }
        let bad_request = |_| NetError::BadAnswer("the request has an invalid part".into());
        let answer = match body {
            Some(body) => {
                let request = request
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(body.to_string())
                    .map_err(bad_request)?;
                self.0.run(request)
            }
            None => self.0.run(request.body(()).map_err(bad_request)?),
        };
        let mut answer = answer.map_err(|e| NetError::Unreachable(e.to_string()))?;
        if answer.status().is_success() {
            return Ok(answer);
        }
        let header_wait = answer
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok()?.parse::<f64>().ok());
        let error = read(&mut answer)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<ApiError>(&bytes).ok());
        let wait = error.as_ref().and_then(|e| e.retry_after).or(header_wait);
        Err(NetError::Api {
            status: answer.status().as_u16(),
            code: error.map(|e| e.code).unwrap_or_default(),
            retry_after: wait.and_then(|s| Duration::try_from_secs_f64(s).ok()),
        })
    }
}

pub(crate) fn user_agent() -> String {
    let system = match std::env::consts::OS {
        "linux" => "Linux",
        "macos" => "Macintosh",
        "windows" => "Windows NT 10.0",
        other => other,
    };
    format!("Fluxo/{} ({system})", env!("CARGO_PKG_VERSION"))
}

fn read(answer: &mut Response<Body>) -> Result<Vec<u8>, NetError> {
    answer
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|e| NetError::Unreachable(e.to_string()))
}
