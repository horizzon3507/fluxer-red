//! The profile as it is being edited, for everywhere or for one community.

use std::{fmt, fs::File, io::Read, path::Path, sync::Arc};

use fluxer_red_net::{AVATAR_UNSET, BANNER_UNSET, BadgeChoice, MemberEdit, Own, ProfileEdit};
use rune::{
    TextEdit,
    image::{Image, ImageCache, ImageLimits},
};

use super::crop::Source;

/// The largest image the server takes for a profile.
const MAX_IMAGE: u64 = 10 * 1024 * 1024;

/// A text being changed, and the one the server has.
#[derive(Debug, Default)]
pub(super) struct Draft {
    pub edit: TextEdit,
    pub saved: String,
}

impl Draft {
    /// Takes in what the server has now, unless the person was writing something else.
    pub fn sync(&mut self, now: &str) {
        let settled = now != self.saved && (!self.changed() || self.words() == now);
        if self.edit.text == self.saved || settled {
            self.edit = TextEdit::new(now);
        }
        self.saved = now.to_owned();
    }

    pub fn words(&self) -> &str {
        self.edit.text.trim()
    }

    pub fn changed(&self) -> bool {
        self.words() != self.saved
    }

    fn sent(&self) -> Option<String> {
        self.changed().then(|| self.words().to_owned())
    }

    pub fn reset(&mut self) {
        self.edit = TextEdit::new(&self.saved);
    }
}

/// The same for a choice.
#[derive(Debug, Default)]
pub(super) struct Pick<T> {
    pub now: T,
    pub saved: T,
}

impl<T: Clone + PartialEq> Pick<T> {
    pub fn sync(&mut self, new: T) {
        if self.now == self.saved {
            self.now = new.clone();
        }
        self.saved = new;
    }

    pub fn changed(&self) -> bool {
        self.now != self.saved
    }

    pub fn reset(&mut self) {
        self.now = self.saved.clone();
    }
}

/// An image of this machine, ready to send.
#[derive(Clone)]
pub struct Upload {
    pub(super) data: String,
    pub(crate) image: Image,
    animated: bool,
    /// The pixels, when the image can be cropped.
    pub(super) source: Option<Arc<Source>>,
}

/// Why an image can't be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    TooBig,
    NotAnImage,
    Unreadable,
}

impl Refused {
    pub(super) fn words(self) -> &'static str {
        match self {
            Self::TooBig => "A imagem passa de 10 MB.",
            Self::NotAnImage => "Escolha uma imagem PNG, JPEG, GIF ou WebP.",
            Self::Unreadable => "Não deu para abrir a imagem.",
        }
    }
}

impl Upload {
    pub(super) fn animated(&self) -> bool {
        self.animated
    }

    pub fn read(path: &Path, cache: &ImageCache) -> Result<Self, Refused> {
        let mut bytes = vec![];
        let mut read = || -> std::io::Result<()> {
            // Opening a pipe would wait for someone to write to it.
            if !std::fs::metadata(path)?.is_file() {
                return Err(std::io::Error::other("not a file"));
            }
            File::open(path)?
                .take(MAX_IMAGE + 1)
                .read_to_end(&mut bytes)?;
            Ok(())
        };
        read().map_err(|_| Refused::Unreadable)?;
        if bytes.len() as u64 > MAX_IMAGE {
            return Err(Refused::TooBig);
        }
        let mut upload = Self::new(bytes.clone(), cache)?;
        // There is no encoder for moving images, so they go as they are.
        if !upload.animated {
            upload.source = Source::decode(bytes).map(Arc::new);
        }
        Ok(upload)
    }

    pub(super) fn new(bytes: Vec<u8>, cache: &ImageCache) -> Result<Self, Refused> {
        let data = fluxer_red_net::data_url(&bytes).ok_or(Refused::NotAnImage)?;
        // Streaming keeps an animation too large to hold from passing for a still.
        let motion = cache.load_with_limits(
            bytes.clone(),
            ImageLimits::new().with_stream_animations_over(0),
        );
        let animated = motion.wait().is_ok() && motion.is_animated();
        let limits = ImageLimits::new()
            .with_first_frame_only(true)
            .with_max_source_pixels(8192 * 8192);
        let image = cache.load_scaled_with_limits(bytes, 300., 2., limits);
        Ok(Self {
            data,
            image,
            animated,
            source: None,
        })
    }
}

impl fmt::Debug for Upload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Upload(..)")
    }
}

/// Where a chosen image goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub community: Option<String>,
    pub banner: bool,
}

/// Which image a profile shows. Without a community, `Inherit` is no image at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Inherit,
    Custom,
    Unset,
}

#[derive(Debug, Default)]
pub(super) struct Picture {
    pub mode: Pick<Mode>,
    pub upload: Option<Upload>,
}

impl Picture {
    pub fn changed(&self) -> bool {
        // A custom image that wasn't chosen yet is no change.
        self.upload.is_some() || (self.mode.changed() && self.mode.now != Mode::Custom)
    }

    pub fn choose(&mut self, upload: Upload) {
        self.mode.now = Mode::Custom;
        self.upload = Some(upload);
    }

    pub fn set(&mut self, mode: Mode) {
        self.mode.now = mode;
        if mode != Mode::Custom {
            self.upload = None;
        }
    }

    /// The data URL to send, or an empty text to take the image away.
    fn sent(&self) -> Option<String> {
        match &self.upload {
            Some(upload) => Some(upload.data.clone()),
            None => self.changed().then(String::new),
        }
    }

    /// Takes what was just saved as what the server has.
    pub fn saved(&mut self, sent: &Option<String>) {
        if sent.is_some() && self.sent() == *sent {
            self.upload = None;
            self.mode.saved = self.mode.now;
        }
    }

    pub fn reset(&mut self) {
        self.upload = None;
        self.mode.reset();
    }
}

#[derive(Debug, Default)]
pub(super) struct Editor {
    /// The display name, or the nickname in a community.
    pub name: Draft,
    pub pronouns: Draft,
    pub bio: Draft,
    pub accent: Pick<Option<u64>>,
    pub hex: TextEdit,
    pub avatar: Picture,
    pub banner: Picture,
    /// When a member entered the community.
    pub joined_at: Option<String>,
}

impl Editor {
    pub fn changed(&self) -> bool {
        self.name.changed()
            || self.pronouns.changed()
            || self.bio.changed()
            || self.accent.changed()
            || self.avatar.changed()
            || self.banner.changed()
    }

    pub fn reset(&mut self) {
        self.name.reset();
        self.pronouns.reset();
        self.bio.reset();
        self.accent.reset();
        self.avatar.reset();
        self.banner.reset();
        self.show_accent();
    }

    pub fn set_accent(&mut self, accent: Option<u64>) {
        self.accent.now = accent;
        self.show_accent();
    }

    pub fn show_accent(&mut self) {
        let words = self
            .accent
            .now
            .map_or_else(String::new, |rgb| format!("#{rgb:06X}"));
        self.hex = TextEdit::new(&words);
    }

    /// Takes the color written in the field, once it is a whole one.
    pub fn read_accent(&mut self) {
        let words = self.hex.text.trim().trim_start_matches('#');
        if words.is_empty() {
            self.accent.now = None;
        } else if words.len() == 6
            && let Ok(rgb) = u64::from_str_radix(words, 16)
        {
            self.accent.now = Some(rgb);
        }
    }

    pub fn sync_accent(&mut self, accent: Option<u64>) {
        let before = self.accent.now;
        self.accent.sync(accent);
        if before != self.accent.now {
            self.show_accent();
        }
    }
}

/// The parts that only the global profile has.
#[derive(Debug, Default)]
pub(super) struct Global {
    pub look: Editor,
    pub timezone: Pick<String>,
    pub timezone_flags: Pick<u64>,
    pub badges: Pick<BadgeChoice>,
}

impl Global {
    pub fn sync(&mut self, own: &Own) {
        let look = &mut self.look;
        look.name.sync(&own.name);
        look.pronouns.sync(&own.pronouns);
        look.bio.sync(&own.bio);
        look.sync_accent(own.accent);
        let has = |hash: &str| match hash {
            "" => Mode::Inherit,
            _ => Mode::Custom,
        };
        look.avatar.mode.sync(has(&own.avatar));
        look.banner.mode.sync(has(&own.banner));
        self.timezone.sync(own.timezone.clone());
        self.timezone_flags.sync(own.timezone_flags);
        self.badges.sync(BadgeChoice {
            hidden: own.hidden_badges.clone(),
            masked: own.badge_masked,
            date_hidden: own.badge_date_hidden,
            pass_date_hidden: own.pass_date_hidden,
            pass_count_hidden: own.pass_count_hidden,
        });
    }

    pub fn changed(&self) -> bool {
        self.look.changed()
            || self.timezone.changed()
            || self.timezone_flags.changed()
            || self.badges.changed()
    }

    pub fn reset(&mut self) {
        self.look.reset();
        self.timezone.reset();
        self.timezone_flags.reset();
        self.badges.reset();
    }

    pub fn edit(&self) -> ProfileEdit {
        let look = &self.look;
        // The server shows a new time zone to everyone unless told who may see it.
        let new_zone = self.timezone.saved.is_empty() && !self.timezone.now.is_empty();
        ProfileEdit {
            name: look.name.sent(),
            pronouns: look.pronouns.sent(),
            bio: look.bio.sent(),
            accent: look.accent.changed().then_some(look.accent.now),
            avatar: look.avatar.sent(),
            banner: look.banner.sent(),
            timezone: self.timezone.changed().then(|| self.timezone.now.clone()),
            timezone_flags: (new_zone || self.timezone_flags.changed())
                .then_some(self.timezone_flags.now),
            badges: self.badges.changed().then(|| self.badges.now.clone()),
        }
    }
}

pub(super) fn member_edit(look: &Editor) -> MemberEdit {
    let flags = (look.avatar.changed() || look.banner.changed()).then(|| {
        let unset = |picture: &Picture, bit| {
            // A custom image that wasn't chosen leaves the server's mode as it is.
            let mode = if picture.changed() {
                picture.mode.now
            } else {
                picture.mode.saved
            };
            if mode == Mode::Unset { bit } else { 0 }
        };
        unset(&look.avatar, AVATAR_UNSET) | unset(&look.banner, BANNER_UNSET)
    });
    MemberEdit {
        nick: look.name.sent(),
        pronouns: look.pronouns.sent(),
        bio: look.bio.sent(),
        accent: look.accent.changed().then_some(look.accent.now),
        avatar: look.avatar.sent(),
        banner: look.banner.sent(),
        flags,
    }
}

pub(super) fn member_mode(hash: Option<&str>, flags: u64, unset: u64) -> Mode {
    if flags & unset != 0 {
        Mode::Unset
    } else if hash.is_some_and(|hash| !hash.is_empty()) {
        Mode::Custom
    } else {
        Mode::Inherit
    }
}
