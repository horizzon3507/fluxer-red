//! Fluxer user/preferences/v1/preferences.proto. Only favorites (field 40) is ours.
use crate::{Instance, NetError, Secret};
use base64::prelude::*;
use prost::{
    Message,
    encoding::{self, WireType},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ureq::http::Method;

#[derive(Clone, PartialEq, Eq, Message)]
pub struct FavoriteChannel {
    #[prost(string, tag = "1")]
    pub id: String,
    #[prost(string, tag = "2")]
    pub guild: String,
    #[prost(string, optional, tag = "3")]
    pub parent: Option<String>,
    #[prost(int32, tag = "4")]
    pub position: i32,
    #[prost(string, optional, tag = "5")]
    pub nickname: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct FavoriteCategory {
    #[prost(string, tag = "1")]
    pub id: String,
    #[prost(string, tag = "2")]
    pub name: String,
    #[prost(int32, tag = "3")]
    pub position: i32,
}

#[derive(Clone, PartialEq, Eq, Message)]
pub struct FavoriteChannels {
    #[prost(message, repeated, tag = "1")]
    pub channels: Vec<FavoriteChannel>,
    #[prost(message, repeated, tag = "2")]
    pub categories: Vec<FavoriteCategory>,
    #[prost(string, repeated, tag = "3")]
    pub collapsed: Vec<String>,
    #[prost(bool, tag = "4")]
    pub hide_muted: bool,
}

#[derive(Clone, Debug)]
pub enum FavoriteEdit {
    Add(FavoriteChannel),
    Remove(String),
    Category(FavoriteCategory),
    HideMuted(bool),
    Collapse(String, bool),
}

fn invalid() -> NetError {
    NetError::BadAnswer("invalid synced_preferences".into())
}

fn snapshot(value: &Value) -> Result<Vec<u8>, NetError> {
    match value.get("synced_preferences") {
        Some(Value::Null) => Ok(vec![]),
        Some(Value::String(s)) => BASE64_STANDARD.decode(s).map_err(|_| invalid()),
        _ => Err(invalid()),
    }
}

// Prost discards unknown fields on re-encode. Keep the original wire slices instead,
// including unknown fields inside the other channels, categories and favorites itself.
fn fields<'a>(
    mut bytes: &'a [u8],
    mut visit: impl FnMut(u32, &[u8], Option<&'a [u8]>) -> Result<(), NetError>,
) -> Result<(), NetError> {
    while !bytes.is_empty() {
        let start = bytes;
        let (tag, wire) = encoding::decode_key(&mut bytes).map_err(|_| invalid())?;
        let payload = if wire == WireType::LengthDelimited {
            let len = encoding::decode_varint(&mut bytes).map_err(|_| invalid())?;
            let (value, rest) = bytes
                .split_at_checked(usize::try_from(len).map_err(|_| invalid())?)
                .ok_or_else(invalid)?;
            bytes = rest;
            Some(value)
        } else {
            encoding::skip_field(wire, tag, &mut bytes, Default::default())
                .map_err(|_| invalid())?;
            None
        };
        visit(tag, &start[..start.len() - bytes.len()], payload)?;
    }
    Ok(())
}

fn favorites(bytes: &[u8]) -> Result<(&[u8], FavoriteChannels), NetError> {
    let mut raw = None;
    fields(bytes, |tag, _, value| {
        if tag == 40 && raw.replace(value.ok_or_else(invalid)?).is_some() {
            return Err(invalid());
        }
        Ok(())
    })?;
    let raw = raw.unwrap_or_default();
    let mut list = FavoriteChannels::decode(raw).map_err(|_| invalid())?;
    list.channels.sort_by_key(|c| c.position);
    list.categories.sort_by_key(|c| c.position);
    Ok((raw, list))
}

fn edit(bytes: &[u8], edit: &FavoriteEdit) -> Result<Vec<u8>, NetError> {
    let (raw, list) = favorites(bytes)?;
    let mut next = vec![];
    fields(raw, |tag, field, value| {
        let discard = match edit {
            FavoriteEdit::Remove(id) if tag == 1 => {
                FavoriteChannel::decode(value.ok_or_else(invalid)?)
                    .map_err(|_| invalid())?
                    .id
                    == *id
            }
            FavoriteEdit::HideMuted(_) => tag == 4,
            FavoriteEdit::Collapse(id, _) => tag == 3 && value == Some(id.as_bytes()),
            _ => false,
        };
        if !discard {
            next.extend_from_slice(field);
        }
        Ok(())
    })?;
    match edit {
        FavoriteEdit::Add(ch) if !list.channels.iter().any(|c| c.id == ch.id) => {
            let mut ch = ch.clone();
            ch.position = list
                .channels
                .last()
                .map_or(0, |last| last.position.saturating_add(1));
            encoding::message::encode(1, &ch, &mut next);
        }
        FavoriteEdit::Category(cat) if !list.categories.iter().any(|c| c.id == cat.id) => {
            let mut cat = cat.clone();
            cat.position = list
                .categories
                .last()
                .map_or(0, |last| last.position.saturating_add(1));
            encoding::message::encode(2, &cat, &mut next);
        }
        FavoriteEdit::HideMuted(true) => encoding::bool::encode(4, &true, &mut next),
        FavoriteEdit::Collapse(id, true) => encoding::string::encode(3, id, &mut next),
        _ => {}
    }
    let mut result = Vec::new();
    let mut replaced = false;
    fields(bytes, |tag, field, _| {
        if tag == 40 {
            replaced = true;
            encoding::bytes::encode(40, &next, &mut result);
        } else {
            result.extend_from_slice(field);
        }
        Ok(())
    })?;
    if !replaced && !next.is_empty() {
        encoding::bytes::encode(40, &next, &mut result);
    }
    Ok(result)
}

impl Instance {
    pub fn favorite_channels(
        &self,
        token: &Secret,
        change: Option<&FavoriteEdit>,
    ) -> Result<FavoriteChannels, NetError> {
        let url = self.url("/users/@me/settings");
        for retry in [true, false] {
            let settings = self.http.json(Method::GET, &url, Some(token), None)?;
            let bytes = snapshot(&settings)?;
            let Some(change) = change else {
                return Ok(favorites(&bytes)?.1);
            };
            let updated = edit(&bytes, change)?;
            if updated == bytes {
                return Ok(favorites(&bytes)?.1);
            }
            let body = json!({"synced_preferences":BASE64_STANDARD.encode(updated),
                "synced_preferences_base_hash":format!("{:x}",Sha256::digest(&bytes))});
            match self
                .http
                .json(Method::PATCH, &url, Some(token), Some(&body))
            {
                Err(NetError::Api { status: 409, .. }) if retry => continue,
                response => return Ok(favorites(&snapshot(&response?)?)?.1),
            }
        }
        unreachable!()
    }
}

impl FavoriteChannels {
    /// Immediate UI projection. Writes always edit the original server bytes instead.
    pub fn apply(&mut self, change: &FavoriteEdit) {
        match change {
            FavoriteEdit::Add(ch) if !self.channels.iter().any(|c| c.id == ch.id) => {
                self.channels.push(ch.clone())
            }
            FavoriteEdit::Remove(id) => self.channels.retain(|c| c.id != *id),
            FavoriteEdit::Category(cat) if !self.categories.iter().any(|c| c.id == cat.id) => {
                self.categories.push(cat.clone())
            }
            FavoriteEdit::Collapse(id, enabled) => {
                self.collapsed.retain(|c| c != id);
                if *enabled {
                    self.collapsed.push(id.clone());
                }
            }
            FavoriteEdit::HideMuted(hide) => self.hide_muted = *hide,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add() -> FavoriteEdit {
        FavoriteEdit::Add(FavoriteChannel {
            id: "102".into(),
            guild: "10".into(),
            ..Default::default()
        })
    }

    #[test]
    fn editing_keeps_unknown_fields_byte_for_byte_at_every_level() {
        let mut channel = FavoriteChannel {
            id: "200".into(),
            guild: "@me".into(),
            nickname: Some("Bia".into()),
            ..Default::default()
        }
        .encode_to_vec();
        channel.extend([0x78, 0x81, 0x00]);
        let mut nested = vec![0x28, 1, 0x52, 2, 0xaa, 0xbb];
        encoding::bytes::encode(1, &channel, &mut nested);
        let mut original = vec![0x08, 1];
        encoding::bytes::encode(40, &nested, &mut original);
        original.extend([0x92, 3, 2, 0x11, 0xff]);
        let added = edit(&original, &add()).unwrap();
        assert_eq!(added, edit(&added, &add()).unwrap());
        let (raw, list) = favorites(&added).unwrap();
        assert!(raw.starts_with(&nested));
        assert_eq!(list.channels[1].position, 1);
        assert_eq!(
            edit(&added, &FavoriteEdit::Remove("102".into())).unwrap(),
            original
        );
    }

    #[test]
    fn refuses_to_replace_a_missing_or_damaged_snapshot() {
        assert!(snapshot(&json!({})).is_err());
        assert!(snapshot(&json!({"synced_preferences":"!"})).is_err());
        for invalid in [
            &[0xc2, 2, 3, 1][..],
            &[0xc2, 2, 0, 0xc2, 2, 0],
            &[0xc2, 2, 1, 10],
        ] {
            assert!(edit(invalid, &add()).is_err());
        }
    }

    #[test]
    fn conflict_retries_with_the_other_clients_changes() {
        let mock = fluxer_red_mock::Mock::start();
        let token = Secret::new(mock.sign_in());
        let instance = Instance::discover(mock.address()).unwrap();
        let mut concurrent = vec![0x92, 3, 2, 0x11, 0xff];
        let saved = FavoriteChannels {
            channels: vec![FavoriteChannel {
                id: "200".into(),
                guild: "@me".into(),
                ..Default::default()
            }],
            hide_muted: true,
            ..Default::default()
        };
        encoding::message::encode(40, &saved, &mut concurrent);
        mock.race_preferences(BASE64_STANDARD.encode(&concurrent));
        let list = instance.favorite_channels(&token, Some(&add())).unwrap();
        assert!(list.hide_muted);
        assert_eq!(list.channels[0].id, "200");
        assert_eq!(list.channels[1].id, "102");
        assert_eq!(
            snapshot(&mock.account_settings()).unwrap(),
            edit(&concurrent, &add()).unwrap()
        );
    }

    #[test]
    fn favorites_are_shared_by_clients_and_writes_include_the_snapshot_hash() {
        let mock = fluxer_red_mock::Mock::start();
        let token = Secret::new(mock.sign_in());
        let instance = Instance::discover(mock.address()).unwrap();
        let before = vec![0x08, 1];
        mock.change(
            "/users/@me/settings",
            &json!({"synced_preferences":BASE64_STANDARD.encode(&before)}),
        );
        let list = instance.favorite_channels(&token, Some(&add())).unwrap();
        assert_eq!(list.channels[0].id, "102");
        assert_eq!(
            mock.account_settings()["synced_preferences_base_hash"],
            format!("{:x}", Sha256::digest(&before))
        );
        assert_eq!(instance.favorite_channels(&token, None).unwrap(), list);
        instance
            .favorite_channels(&token, Some(&FavoriteEdit::Remove("102".into())))
            .unwrap();
        assert!(
            instance
                .favorite_channels(&token, None)
                .unwrap()
                .channels
                .is_empty()
        );
    }
}
