//! The files of messages, and the form that sends them.

use std::io::Cursor;

use serde_json::{Value, json};
use tiny_http::{Header, Request, Response};

/// The attachment flag of a spoiler.
pub(crate) const SPOILER: u64 = 8;
/// Works until 2106.
pub(crate) const SIGNED: &str = "ex=ffffffff";
pub(crate) const PICTURE: &[u8] = include_bytes!("../assets/tela.png");

#[derive(Default)]
pub(crate) struct Files {
    address: String,
    all: Vec<(String, Vec<u8>)>,
    /// The files of the request being answered.
    pub sent: Vec<Vec<u8>>,
}

impl Files {
    pub fn new(address: &str) -> Self {
        Self {
            address: address.to_owned(),
            ..Self::default()
        }
    }

    /// Keeps a file and returns it as a message has it.
    pub fn add(&mut self, name: &str, bytes: &[u8], flags: u64) -> Value {
        self.all.push((name.to_owned(), bytes.to_owned()));
        let id = self.all.len();
        let path = name.replace(' ', "%20").replace('?', "%3F");
        let mut file = json!({
            "id": id.to_string(),
            "filename": name,
            "content_type": kind(bytes),
            "size": bytes.len(),
            "url": format!("{}/files/{id}/{path}?{SIGNED}", self.address),
            "flags": flags,
        });
        if is_png(bytes) {
            let side = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
            file["width"] = json!(side(16));
            file["height"] = json!(side(20));
        }
        file
    }

    /// The bytes of the file at the end of this path, such as `7/photo.png`.
    pub fn find(&self, path: &str) -> Option<&[u8]> {
        let id: usize = path.split('/').next()?.parse().ok()?;
        Some(&self.all.get(id.checked_sub(1)?)?.1)
    }
}

fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG") && bytes.len() > 24
}

fn kind(bytes: &[u8]) -> &'static str {
    if is_png(bytes) {
        "image/png"
    } else {
        "text/plain"
    }
}

/// Splits a form into its JSON and its files.
pub(crate) fn read_form(body: &[u8]) -> Option<(Value, Vec<Vec<u8>>)> {
    let line = find(body, b"\r\n")?;
    let mark = [b"\r\n", &body[..line]].concat();
    let (mut json, mut files) = (Value::Null, Vec::new());
    let mut rest = &body[line..];
    while let Some(start) = find(rest, b"\r\n\r\n") {
        let head = String::from_utf8_lossy(&rest[..start]).into_owned();
        let part = &rest[start + 4..];
        let end = find(part, &mark)?;
        if head.contains("name=\"payload_json\"") {
            json = serde_json::from_slice(&part[..end]).ok()?;
        } else {
            files.push(part[..end].to_owned());
        }
        rest = &part[end + mark.len()..];
    }
    Some((json, files))
}

fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    bytes.windows(what.len()).position(|part| part == what)
}

pub(crate) fn send(request: Request, bytes: Option<&[u8]>) {
    let bytes = bytes.map(<[u8]>::to_owned);
    let status = if bytes.is_some() { 200 } else { 404 };
    let bytes = bytes.unwrap_or_default();
    let kind = Header::from_bytes("Content-Type", kind(&bytes)).expect("a valid header");
    let answer = Response::new(
        status.into(),
        vec![kind],
        Cursor::new(bytes.clone()),
        Some(bytes.len()),
        None,
    );
    let _ = request.respond(answer);
}
