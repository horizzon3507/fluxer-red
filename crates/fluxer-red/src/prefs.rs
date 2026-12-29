//! What the person chose for this computer. It stays in a file between launches.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use rune::ColorScheme;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn is_dark(self, system: bool) -> bool {
        match self {
            Self::System => system,
            Self::Light => false,
            Self::Dark => true,
        }
    }

    /// For the parts of the window that the system draws.
    pub fn scheme(self) -> ColorScheme {
        match self {
            Self::System => ColorScheme::System,
            Self::Light => ColorScheme::Light,
            Self::Dark => ColorScheme::Dark,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontSize {
    Small,
    #[default]
    Normal,
    Large,
    Huge,
}

impl FontSize {
    pub const ALL: [Self; 4] = [Self::Small, Self::Normal, Self::Large, Self::Huge];

    pub fn scale(self) -> f32 {
        match self {
            Self::Small => 0.9,
            Self::Normal => 1.0,
            Self::Large => 1.15,
            Self::Huge => 1.3,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    #[default]
    Cozy,
    Compact,
}

impl Density {
    pub const ALL: [Self; 2] = [Self::Cozy, Self::Compact];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpoilerMode {
    #[default]
    OnClick,
    Moderator,
    Always,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StickerAnimation {
    #[default]
    Always,
    Interact,
    Never,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DmPreviewMode {
    All,
    Unread,
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TtsRate {
    Tenth,
    Half,
    #[default]
    Normal,
    OneAndHalf,
    Double,
}

impl TtsRate {
    pub const OPTIONS: [(Self, &str, f32); 5] = [
        (Self::Tenth, "x0,1", 0.1),
        (Self::Half, "x0,5", 0.5),
        (Self::Normal, "x1,0", 1.0),
        (Self::OneAndHalf, "x1,5", 1.5),
        (Self::Double, "x2,0", 2.0),
    ];

    pub fn label(self) -> &'static str {
        Self::OPTIONS[self as usize].1
    }
    pub fn multiplier(self) -> f32 {
        Self::OPTIONS[self as usize].2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    // One value the app doesn't know, as from a newer version, must not lose the others.
    #[serde(deserialize_with = "known")]
    pub theme: Theme,
    #[serde(deserialize_with = "known")]
    pub font: FontSize,
    #[serde(deserialize_with = "known")]
    pub density: Density,
    pub show_send_button: bool,
    /// Whether new messages make notifications on this computer.
    pub notify: bool,
    pub hide_favorites: bool,
    /// Whether notifications have the text of the message.
    pub preview: bool,
    /// Whether the icon in the dock or the taskbar counts what is unread.
    pub badge: bool,
    /// Whether notifications make a sound.
    pub sound: bool,
    /// Space in points between groups in the comfortable display, from the same stops as Fluxer.
    pub group_spacing_cozy: u8,
    /// Space in points between groups in the dense display, from the same stops as Fluxer.
    pub group_spacing_compact: u8,
    /// Whether dense messages show small avatars. They are hidden otherwise.
    pub show_compact_avatars: bool,
    /// Application zoom as a percentage.
    pub zoom: u16,
    /// Whether the interface uses the operating system's font instead of Fluxer Sans.
    pub system_font: bool,
    pub inline_embed_media: bool,
    pub inline_attachment_media: bool,
    pub render_embeds: bool,
    pub render_reactions: bool,
    #[serde(deserialize_with = "known")]
    pub render_spoilers: SpoilerMode,
    pub convert_emoticons: bool,
    #[serde(deserialize_with = "saturation")]
    pub saturation: u8,
    pub always_underline_links: bool,
    pub dim_strikethrough: bool,
    #[serde(deserialize_with = "known")]
    pub dm_preview_mode: DmPreviewMode,
    pub announce_new_messages: bool,
    #[serde(deserialize_with = "known")]
    pub tts_rate: TtsRate,
    pub chat_focus_ring: bool,
    pub show_context_menu_shortcuts: bool,
    pub animate_emojis: bool,
    pub gif_auto_play: bool,
    pub gif_picker_auto_play: bool,
    #[serde(deserialize_with = "known")]
    pub sticker_animation: StickerAnimation,
    pub sync_reduced_motion: bool,
    pub reduced_motion: bool,
    pub keep_interaction_unfocused: bool,
}

impl Prefs {
    pub const SPACING_STOPS: [u8; 5] = [0, 4, 8, 16, 24];
    pub const ZOOM_MIN: u16 = 50;
    pub const ZOOM_MAX: u16 = 200;

    pub fn group_spacing(&self, density: Density) -> u8 {
        let value = match density {
            Density::Cozy => self.group_spacing_cozy,
            Density::Compact => self.group_spacing_compact,
        };
        value.min(*Self::SPACING_STOPS.iter().max().unwrap())
    }

    fn normalize(&mut self) {
        self.saturation = self.saturation.min(100);
        self.zoom = self.zoom.clamp(Self::ZOOM_MIN, Self::ZOOM_MAX);
        for value in [
            &mut self.group_spacing_cozy,
            &mut self.group_spacing_compact,
        ] {
            *value = Self::SPACING_STOPS
                .into_iter()
                .min_by_key(|stop| stop.abs_diff(*value))
                .unwrap();
        }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            font: FontSize::default(),
            density: Density::default(),
            show_send_button: false,
            notify: true,
            hide_favorites: false,
            preview: true,
            badge: true,
            sound: true,
            group_spacing_cozy: 16,
            group_spacing_compact: 0,
            show_compact_avatars: false,
            zoom: 100,
            system_font: false,
            inline_embed_media: true,
            inline_attachment_media: true,
            render_embeds: true,
            render_reactions: true,
            render_spoilers: SpoilerMode::OnClick,
            convert_emoticons: false,
            saturation: 100,
            always_underline_links: false,
            dim_strikethrough: true,
            dm_preview_mode: DmPreviewMode::None,
            announce_new_messages: false,
            tts_rate: TtsRate::Normal,
            chat_focus_ring: false,
            show_context_menu_shortcuts: false,
            animate_emojis: true,
            gif_auto_play: true,
            gif_picker_auto_play: true,
            sticker_animation: StickerAnimation::Always,
            sync_reduced_motion: true,
            reduced_motion: false,
            keep_interaction_unfocused: false,
        }
    }
}

fn known<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

fn saturation<'de, D: serde::Deserializer<'de>>(from: D) -> Result<u8, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(value.as_f64().map_or(100, |v| v.clamp(0., 100.) as u8))
}

/// The preferences and the file they are in. Tests and headless runs have no file.
#[derive(Debug, Clone, Default)]
pub struct Store {
    pub now: Prefs,
    file: Option<PathBuf>,
    /// The last change isn't in the file, so it only lasts until the app closes.
    pub unsaved: bool,
}

static LOADED: OnceLock<Store> = OnceLock::new();

impl Store {
    /// Reads the file before the first window, so it opens as it was left.
    pub fn load() -> &'static Self {
        LOADED.get_or_init(|| folder().map_or_else(Self::default, |dir| Self::at(&dir)))
    }

    /// What `load` read, or the defaults if it never ran.
    pub fn loaded() -> Self {
        LOADED.get().cloned().unwrap_or_default()
    }

    pub fn at(folder: &Path) -> Self {
        let file = folder.join("settings.json");
        let now = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                eprintln!("fluxer-red: the settings file is damaged: {error}");
                Prefs::default()
            }),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    eprintln!("fluxer-red: can't read the settings: {error}");
                }
                Prefs::default()
            }
        };
        let mut now = now;
        now.normalize();
        Self {
            now,
            file: Some(file),
            unsaved: false,
        }
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Prefs)) {
        let old = self.now;
        change(&mut self.now);
        self.now.saturation = self.now.saturation.min(100);
        if self.now == old && !self.unsaved {
            return;
        }
        if let Some(file) = &self.file {
            let saved = save(file, &self.now);
            if let Err(error) = &saved {
                eprintln!("fluxer-red: can't save the settings: {error}");
            }
            self.unsaved = saved.is_err();
        }
    }
}

/// Goes through another file, so a crash in the middle leaves the old one whole.
fn save(file: &Path, prefs: &Prefs) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("json.new");
    fs::write(&new, serde_json::to_vec_pretty(prefs)?)?;
    fs::rename(&new, file)
}

fn folder() -> Option<PathBuf> {
    let path = |name: &str| {
        let path = PathBuf::from(std::env::var_os(name)?);
        path.is_absolute().then_some(path)
    };
    let base = if cfg!(windows) {
        path("APPDATA")
    } else if cfg!(target_os = "macos") {
        path("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        path("XDG_CONFIG_HOME").or_else(|| path("HOME").map(|home| home.join(".config")))
    };
    base.map(|base| base.join("fluxer-red"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fluxer-red-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn choices_are_there_on_the_next_launch() {
        let dir = temporary("prefs");
        let mut store = Store::at(&dir);
        assert_eq!(store.now, Prefs::default());
        store.change(|p| {
            p.theme = Theme::Light;
            p.font = FontSize::Large;
            p.density = Density::Compact;
            p.notify = false;
            p.preview = false;
            p.badge = false;
            p.sound = false;
            p.group_spacing_cozy = 8;
            p.group_spacing_compact = 4;
            p.show_compact_avatars = true;
            p.zoom = 125;
            p.system_font = true;
        });
        assert!(!store.unsaved);
        assert_eq!(Store::at(&dir).now, store.now);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_bad_value_does_not_lose_the_others() {
        let dir = temporary("prefs-bad");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        fs::write(
            &file,
            r#"{"theme":"sepia","font":"huge","zoom":300,"group_spacing_cozy":7,"new":1}"#,
        )
        .unwrap();
        let expected = Prefs {
            font: FontSize::Huge,
            zoom: 200,
            group_spacing_cozy: 8,
            ..Prefs::default()
        };
        assert_eq!(Store::at(&dir).now, expected);
        fs::write(&file, "{").unwrap();
        assert_eq!(Store::at(&dir).now, Prefs::default());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chat_and_accessibility_preferences_survive_reopening() {
        let dir = temporary("prefs-chat-a11y");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        fs::write(&file, "{}").unwrap();
        let mut store = Store::at(&dir);
        let p = store.now;
        assert!(p.inline_embed_media && p.inline_attachment_media);
        assert!(p.render_embeds && p.render_reactions);
        assert!(!p.convert_emoticons);
        assert_eq!(p.render_spoilers, SpoilerMode::OnClick);
        assert_eq!(p.saturation, 100);
        assert!(!p.always_underline_links && p.dim_strikethrough);
        assert_eq!(p.dm_preview_mode, DmPreviewMode::None);
        assert!(!p.announce_new_messages && !p.chat_focus_ring);
        assert!(!p.show_context_menu_shortcuts && p.animate_emojis);
        assert_eq!(p.tts_rate, TtsRate::Normal);
        assert!(p.gif_auto_play && p.gif_picker_auto_play);
        assert_eq!(p.sticker_animation, StickerAnimation::Always);
        assert!(p.sync_reduced_motion && !p.reduced_motion && !p.keep_interaction_unfocused);

        store.change(|p| {
            p.inline_embed_media = false;
            p.inline_attachment_media = false;
            p.render_embeds = false;
            p.render_reactions = false;
            p.render_spoilers = SpoilerMode::Moderator;
            p.convert_emoticons = true;
            p.saturation = 37;
            p.always_underline_links = true;
            p.dim_strikethrough = false;
            p.dm_preview_mode = DmPreviewMode::Unread;
            p.announce_new_messages = true;
            p.tts_rate = TtsRate::Tenth;
            p.chat_focus_ring = true;
            p.show_context_menu_shortcuts = true;
            p.animate_emojis = false;
            p.gif_auto_play = false;
            p.gif_picker_auto_play = false;
            p.sticker_animation = StickerAnimation::Interact;
            p.sync_reduced_motion = false;
            p.reduced_motion = true;
            p.keep_interaction_unfocused = true;
        });
        assert!(!store.unsaved);
        assert_eq!(Store::at(&dir).now, store.now);

        for (raw, expected) in [("-12", 0), ("300", 100), ("\"bad\"", 100)] {
            fs::write(&file, format!(r#"{{"saturation":{raw},"chat_focus_ring":true,"render_spoilers":"new","sticker_animation":"new"}}"#)).unwrap();
            let p = Store::at(&dir).now;
            assert_eq!(p.saturation, expected);
            assert!(p.chat_focus_ring);
            assert_eq!(p.render_spoilers, SpoilerMode::OnClick);
            assert_eq!(p.sticker_animation, StickerAnimation::Always);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_choice_that_cannot_be_saved_still_applies() {
        let file = temporary("prefs-full");
        fs::write(&file, "").unwrap();
        let mut store = Store::at(&file);
        store.change(|p| p.theme = Theme::Dark);
        assert_eq!(store.now.theme, Theme::Dark);
        assert!(store.unsaved);
        fs::remove_file(file).unwrap();
    }
}
