//! The files of messages: reads images, and puts files in the message that takes them.

use std::{
    fmt,
    io::{Cursor, Read},
    sync::Arc,
};

use serde_json::Value;

use crate::{
    Instance, NetError, Secret,
    http::Upload,
    instance::{checked, is_local},
};

const MAX_IMAGE: u64 = 8 * 1024 * 1024;

/// A file to send.
#[derive(Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub bytes: Arc<[u8]>,
}

impl fmt::Debug for Attachment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Attachment({} bytes)", self.bytes.len())
    }
}

impl Instance {
    /// The image at the address of a message's file, still and at most `width` pixels wide.
    pub fn image(&self, token: &Secret, url: &str, width: u32) -> Result<Vec<u8>, NetError> {
        checked(url, "https", is_local(&self.address))?;
        let mark = if url.contains('?') { '&' } else { '?' };
        let sized = format!("{url}{mark}width={width}&format=webp");
        // Some instances serve files from the API itself. No other server can see the token.
        let ours = url.starts_with(&format!("{}/", self.api));
        self.http.file(&sized, ours.then_some(token), MAX_IMAGE)
    }
}

/// A message with its files after it, as the API takes them.
pub(crate) fn form(message: &Value, files: &[Attachment], boundary: &str) -> Upload {
    let mut parts: Vec<Arc<[u8]>> = Vec::new();
    let mut text = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\n\
         Content-Type: application/json\r\n\r\n{message}\r\n"
    );
    for (i, file) in files.iter().enumerate() {
        text += &format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"files[{i}]\"; filename=\"{}\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n",
            quoted(&file.name)
        );
        parts.push(text.into_bytes().into());
        parts.push(file.bytes.clone());
        text = "\r\n".to_owned();
    }
    text += &format!("--{boundary}--\r\n");
    parts.push(text.into_bytes().into());
    let length = parts.iter().map(|part| part.len() as u64).sum();
    let mut bytes: Box<dyn Read> = Box::new(std::io::empty());
    for part in parts {
        bytes = Box::new(bytes.chain(Cursor::new(part)));
    }
    Upload {
        kind: format!("multipart/form-data; boundary={boundary}"),
        length,
        bytes,
    }
}

/// As browsers do it, so a name can't end its header.
fn quoted(name: &str) -> String {
    name.replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_form_says_its_length_and_keeps_names_in_their_header() {
        let file = |name: &str, bytes: &[u8]| Attachment {
            name: name.into(),
            bytes: bytes.into(),
        };
        let files = [file("a\"\r\nX: 1.png", b"\0\r\n"), file("b.txt", b"oi")];
        let mut form = form(&json!({ "content": "" }), &files, "xyz");
        let mut all = Vec::new();
        form.bytes.read_to_end(&mut all).unwrap();
        assert_eq!(form.length, all.len() as u64);
        let text = String::from_utf8(all).unwrap();
        assert!(text.starts_with("--xyz\r\n") && text.ends_with("\r\noi\r\n--xyz--\r\n"));
        assert!(text.contains("filename=\"a%22%0D%0AX: 1.png\"\r\n"));
        assert!(text.contains("\r\n\r\n\0\r\n\r\n--xyz\r\n"));
    }
}
