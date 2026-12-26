//! Twemoji 17.0.2, CC BY 4.0. See assets/twemoji/NOTICE.md and pack.py.

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    sync::LazyLock,
};

use rune::{
    El, Pixels, el,
    image::{SurfaceFit, svg_rgba},
};

struct Entry {
    block: &'static [u8],
    slot: usize,
}

static INDEX: LazyLock<HashMap<&str, Entry>> = LazyLock::new(|| {
    let mut data = include_bytes!("../assets/twemoji/emoji.gz").as_slice();
    let mut index = HashMap::new();
    for line in include_str!("../assets/twemoji/index.txt").lines() {
        let (size, keys) = line.split_once(' ').unwrap();
        let (block, rest) = data.split_at(size.parse().unwrap());
        data = rest;
        for (slot, key) in keys.split(' ').enumerate() {
            index.insert(key, Entry { block, slot });
        }
    }
    assert!(data.is_empty());
    index
});

pub fn lookup(glyph: &str) -> Option<&'static str> {
    if glyph.is_ascii() {
        return None;
    }
    // Fluxer's EmojiCodepointUtils keeps VS16 in joiner sequences except eye-in-speech-bubble.
    let stripped;
    let key = if glyph.contains('\u{fe0f}') {
        stripped = glyph.replace('\u{fe0f}', "");
        if glyph.contains('\u{200d}') && stripped != "👁‍🗨" {
            glyph
        } else {
            &stripped
        }
    } else {
        glyph
    };
    INDEX.get_key_value(key).map(|(&key, _)| key)
}

// One raster at twice the picker size, shared with smaller inline and reaction images.
// Keep at most 4 MiB of pixels and the last decompressed block.
#[derive(Default)]
struct Cache {
    pixels: HashMap<&'static str, Pixels>,
    order: VecDeque<&'static str>,
    block: &'static [u8],
    decoded: Vec<u8>,
}

impl Cache {
    fn get(&mut self, key: &'static str) -> Option<&Pixels> {
        if !self.pixels.contains_key(key) {
            let entry = &INDEX[key];
            if !std::ptr::eq(self.block, entry.block) {
                self.decoded = rune_deflate::decompress_gzip(entry.block).ok()?;
                self.block = entry.block;
            }
            let svg = self.decoded.split(|&b| b == 0).nth(entry.slot)?;
            let (w, h, rgba) = svg_rgba(svg, 64).ok()?;
            if self.order.len() == 256 {
                self.pixels.remove(self.order.pop_front()?);
            }
            self.order.push_back(key);
            self.pixels.insert(key, Pixels::from_rgba(w, h, rgba));
        }
        self.pixels.get(key)
    }
}

pub fn image(glyph: &str, size: f32) -> Option<El> {
    thread_local! {
        static CACHE: RefCell<Cache> = RefCell::default();
    }
    let key = lookup(glyph)?;
    CACHE.with_borrow_mut(|cache| {
        Some(
            el().w(size)
                .h(size)
                .shrink_by(0.)
                .pixels_fit(cache.get(key)?, SurfaceFit::Fit)
                .a11y_hidden(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_fluxer_codepoints() {
        for glyph in ["👍🏽", "🇧🇷", "👩🏾‍💻", "🏳️‍🌈", "❤️‍🔥", "👩‍⚕️"]
        {
            assert_eq!(lookup(glyph), Some(glyph));
        }
        assert_eq!(lookup("❤️"), Some("❤"));
        assert_eq!(lookup("1️⃣"), Some("1⃣"));
        assert_eq!(lookup("👁️‍🗨️"), Some("👁‍🗨"));
        for plain in ["1", "texto", "❤︎", "👍👍", "é"] {
            assert_eq!(lookup(plain), None);
        }
    }

    #[test]
    fn all_official_graphics_decode_with_bounded_cache() {
        assert_eq!(INDEX.len(), 3979);
        let mut cache = Cache::default();
        for line in include_str!("../assets/twemoji/index.txt").lines() {
            for key in line.split(' ').skip(1) {
                assert!(cache.get(key).is_some(), "{key}");
            }
        }
        assert_eq!(cache.pixels.len(), 256);
    }
}
