//! Sends, edits and deletes messages.

use serde_json::{Value, json};
use ureq::http::Method;

use crate::{Attachment, Instance, NetError, Secret, Transfer, files::form};

/// A message to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// The server sends a message once for each of these, for 5 minutes. A retry has to keep it.
    pub nonce: String,
    pub text: String,
    /// The message it answers.
    pub reply: Option<String>,
    pub files: Vec<Attachment>,
}

/// Each returns what happened as a frame of the live connection, for whoever reads the channel. So
/// the change shows even while that connection is down.
impl Instance {
    /// `transfer` follows a message with files, and `moved` is called as it goes.
    pub fn send(
        &self,
        token: &Secret,
        channel: &str,
        draft: &Draft,
        transfer: &Transfer,
        moved: impl Fn() + 'static,
    ) -> Result<String, NetError> {
        let mut body = json!({ "content": draft.text, "nonce": draft.nonce });
        if let Some(id) = &draft.reply {
            body["message_reference"] = json!({ "message_id": id });
        }
        let url = self.url(&format!("/channels/{channel}/messages"));
        let sent: Value = if draft.files.is_empty() {
            self.http
                .json(Method::POST, &url, Some(token), Some(&body))?
        } else {
            let files = draft.files.iter().enumerate();
            body["attachments"] = files
                .map(|(i, file)| json!({ "id": i, "filename": file.name }))
                .collect();
            // The nonce is new for each message, so no file has the boundary by chance.
            let boundary = format!("fluxo-{}", draft.nonce);
            let mut form = form(&body, &draft.files, &boundary);
            form.bytes = transfer.follow(form.bytes, form.length, moved);
            self.http.upload(&url, token, form)?
        };
        Ok(frame("MESSAGE_CREATE", &sent))
    }

    pub fn edit(
        &self,
        token: &Secret,
        channel: &str,
        id: &str,
        text: &str,
    ) -> Result<String, NetError> {
        let url = self.url(&format!("/channels/{channel}/messages/{id}"));
        let body = json!({ "content": text });
        let edited: Value = self
            .http
            .json(Method::PATCH, &url, Some(token), Some(&body))?;
        Ok(frame("MESSAGE_UPDATE", &edited))
    }

    pub fn delete(&self, token: &Secret, channel: &str, id: &str) -> Result<String, NetError> {
        let url = self.url(&format!("/channels/{channel}/messages/{id}"));
        match self.http.empty(Method::DELETE, &url, Some(token), None) {
            Ok(()) => {}
            // Someone else, or a try without an answer, deleted it first.
            Err(NetError::Api { code, .. }) if code == "UNKNOWN_MESSAGE" => {}
            Err(error) => return Err(error),
        }
        let gone = json!({ "id": id, "channel_id": channel });
        Ok(frame("MESSAGE_DELETE", &gone))
    }

    /// Marks the channel read up to a message. The live connection tells every session about it.
    pub fn mark_read(&self, token: &Secret, channel: &str, id: &str) -> Result<(), NetError> {
        let url = self.url(&format!("/channels/{channel}/messages/{id}/ack"));
        let body = json!({});
        self.http
            .empty(Method::POST, &url, Some(token), Some(&body))
    }
}

fn frame(event: &str, data: &Value) -> String {
    json!({ "op": 0, "t": event, "d": data }).to_string()
}
