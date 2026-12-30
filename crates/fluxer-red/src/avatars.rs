//! Community icons, user avatars, and role colors, with a bounded in-memory cache.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ops::Range,
    sync::Arc,
};

use fluxer_red_net::{Asset, Community, MemberRow, Person, User};
use rune::{
    Color, El, Shape, canvas, col, el,
    image::{Image, ImageCache, SurfaceFit},
    text,
};
use rune_kit::Kit;

use crate::{app::State, home, session::Session};

/// Concurrent media CDN requests for icons and avatars.
const LINES: usize = 6;
/// Upper bounds for cached icons and avatars, across channels and communities.
const MAX_COUNT: usize = 256;
const MAX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Default)]
pub struct Avatars {
    all: HashMap<Asset, Slot>,
    order: VecDeque<Asset>,
    busy: usize,
    /// Bumped each time a decoded image lands, so memos know when an asset changed.
    next_rev: u64,
    icon_revision: u64,
    avatar_revision: u64,
    chat_scan: Option<ChatScan>,
}

#[derive(PartialEq, Eq)]
struct ChatScan {
    attempt: rune::machine::Attempt,
    messages: u64,
    directory: u64,
    rows: Range<usize>,
}

enum Slot {
    Waiting,
    Loading,
    Ready(u64, Image),
    Failed,
}

impl Avatars {
    pub fn icon_revision(&self) -> u64 {
        self.icon_revision
    }

    pub fn avatar_revision(&self) -> u64 {
        self.avatar_revision
    }

    fn changed(&mut self, asset: &Asset) {
        match asset {
            Asset::Icon { .. } => self.icon_revision += 1,
            Asset::Avatar { .. } => self.avatar_revision += 1,
            _ => {}
        }
    }

    pub fn get(&self, asset: &Asset) -> Option<&Image> {
        match self.all.get(asset) {
            Some(Slot::Ready(_, image)) => Some(image),
            _ => None,
        }
    }

    /// What a memoized view needs to know about an asset's image state.
    pub fn version(&self, asset: Option<&Asset>) -> (u8, u64) {
        let Some(asset) = asset else {
            return (0, 0);
        };
        match self.all.get(asset) {
            Some(Slot::Ready(rev, _)) => (2, *rev),
            Some(Slot::Failed) => (1, 0),
            _ => (0, 0),
        }
    }

    pub fn put(&mut self, asset: Asset, image: Image) {
        if !self.all.contains_key(&asset) {
            self.order.push_back(asset.clone());
        }
        self.next_rev += 1;
        let rev = self.next_rev;
        self.changed(&asset);
        self.all.insert(asset, Slot::Ready(rev, image));
        self.trim();
    }

    pub fn forget(&mut self) {
        self.chat_scan = None;
        if self.all.iter().any(|(asset, slot)| {
            matches!(asset, Asset::Icon { .. }) && matches!(slot, Slot::Ready(..))
        }) {
            self.icon_revision += 1;
        }
        if self.all.iter().any(|(asset, slot)| {
            matches!(asset, Asset::Avatar { .. }) && matches!(slot, Slot::Ready(..))
        }) {
            self.avatar_revision += 1;
        }
        self.all.clear();
        self.order.clear();
    }

    fn prioritize(&mut self, wanted: &[Asset]) {
        let visible: HashSet<_> = wanted.iter().collect();
        self.order.retain(|asset| !visible.contains(asset));
        self.order.extend(wanted.iter().rev().cloned());
    }

    fn trim(&mut self) {
        loop {
            let over_bytes = self.bytes() > MAX_BYTES;
            if !over_bytes && self.all.len() <= MAX_COUNT {
                break;
            }
            let Some(index) = self.order.iter().position(|key| match self.all.get(key) {
                Some(Slot::Loading) => false,
                Some(Slot::Ready(..)) => true,
                _ => !over_bytes,
            }) else {
                break;
            };
            if let Some(oldest) = self.order.remove(index) {
                self.chat_scan = None;
                if matches!(self.all.remove(&oldest), Some(Slot::Ready(..))) {
                    self.changed(&oldest);
                }
            }
        }
    }

    fn bytes(&self) -> usize {
        self.all
            .values()
            .map(|slot| match slot {
                Slot::Ready(_, image) => image.decoded_bytes(),
                _ => 0,
            })
            .sum()
    }
}

impl State {
    /// Queues downloads for community icons and avatars currently reachable on the screen.
    pub fn show_avatars(&mut self) {
        self.avatars.chat_scan = None;
        self.queue_avatars(true, None);
    }

    pub fn show_scrolling_avatars(&mut self) {
        let Some(chat) = &self.chat else { return };
        let Some(page) = chat.page() else { return };
        let rows = chat_asset_rows(&chat.rows, page.messages.len());
        if self.avatars.chat_scan.as_ref().is_some_and(|scan| {
            scan.attempt == chat.attempt
                && scan.messages == chat.message_revision
                && scan.directory == self.directory_revision
                && scan.rows.start <= rows.start
                && scan.rows.end >= rows.end
        }) {
            return;
        }
        let scan = ChatScan {
            attempt: chat.attempt,
            messages: chat.message_revision,
            directory: self.directory_revision,
            rows: rows.start.saturating_sub(4)..rows.end.saturating_add(4).min(page.messages.len()),
        };
        self.queue_avatars(true, Some(scan));
    }

    fn queue_avatars(&mut self, enqueue_missing: bool, scan: Option<ChatScan>) {
        let rows = scan
            .as_ref()
            .or(self.avatars.chat_scan.as_ref())
            .map(|scan| &scan.rows);
        let (wanted, complete) = self.needed_assets_in(rows);
        if enqueue_missing {
            self.avatars.chat_scan = scan.filter(|_| complete);
        }
        let Some(service) = &self.service else {
            return;
        };
        if !matches!(self.session, Session::SignedIn { .. }) {
            return;
        }
        if enqueue_missing {
            self.avatars.prioritize(&wanted);
        }
        for asset in wanted {
            if enqueue_missing {
                self.avatars
                    .all
                    .entry(asset.clone())
                    .or_insert(Slot::Waiting);
            }
            if matches!(self.avatars.all.get(&asset), Some(Slot::Waiting))
                && self.avatars.busy < LINES
            {
                self.avatars.all.insert(asset.clone(), Slot::Loading);
                self.avatars.busy += 1;
                service.asset(asset);
            }
        }
        self.avatars.trim();
    }

    pub fn on_asset(&mut self, asset: Asset, image: Option<Image>) {
        self.desk.expressions.loaded(&asset);
        self.avatars.busy = self.avatars.busy.saturating_sub(1);
        if let Some(slot) = self.avatars.all.get_mut(&asset) {
            let changed = image.is_some() || matches!(slot, Slot::Ready(..));
            *slot = match image {
                Some(image) => {
                    self.avatars.next_rev += 1;
                    Slot::Ready(self.avatars.next_rev, image)
                }
                None => Slot::Failed,
            };
            if changed {
                self.avatars.changed(&asset);
            }
        }
        self.avatars.trim();
        // Drain the pending batch without re-enqueuing images evicted by this download.
        self.queue_avatars(false, None);
    }

    /// Display role color (`0xRRGGBB`) for `user_id` in the open community, or `0` for none.
    pub fn role_color(&self, user_id: &str) -> u64 {
        let Some(directory) = self.directory() else {
            return 0;
        };
        let Some(community) = self.home.community(directory) else {
            return 0;
        };
        if let Some(&color) = community.colors.get(user_id)
            && color != 0
        {
            return color;
        }
        self.people.color_of(user_id)
    }

    #[cfg(test)]
    fn needed_assets(&self) -> Vec<Asset> {
        self.needed_assets_in(None).0
    }

    fn needed_assets_in(&self, rows: Option<&Range<usize>>) -> (Vec<Asset>, bool) {
        const MAX_RAIL: usize = 96;
        const MAX_DIRECT: usize = 64;
        const MAX_MEMBERS: usize = 96;

        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut push = |asset: Asset| {
            if out.len() < MAX_COUNT && seen.insert(asset.clone()) {
                out.push(asset);
            }
            out.len() < MAX_COUNT
        };
        if let Session::SignedIn { account, .. } = &self.session {
            if let Some(asset) = account_asset(&account.user) {
                push(asset);
            }
            for asset in self.status_assets(&account.user) {
                if !push(asset) {
                    return (out, false);
                }
            }
        }
        for asset in self.profile_settings_assets() {
            if !push(asset) {
                return (out, false);
            }
        }
        for asset in self.desk.expressions.pending() {
            if !push(asset) {
                return (out, false);
            }
        }
        if let Some(card) = &self.profile {
            if let Some(asset) = card.avatar_asset() {
                push(asset);
            }
            if let Some(asset) = card.banner_asset() {
                push(asset);
            }
        }
        if self.home.exploring {
            for asset in self.discovery.assets() {
                if !push(asset) {
                    return (out, false);
                }
            }
        }
        if self.home.members_open {
            for asset in crate::members_page::assets(self) {
                if !push(asset) {
                    return (out, false);
                }
            }
        }
        let open_community = self.directory().and_then(|d| self.home.community(d));
        if let Some(community) = open_community
            && let Some(asset) = community_asset(community)
        {
            push(asset);
        }
        if let Some(directory) = self.directory() {
            for community in directory.communities.iter().take(MAX_RAIL) {
                if let Some(asset) = community_asset(community) {
                    push(asset);
                }
            }
            if open_community.is_none() {
                for channel in directory.direct.iter().take(MAX_DIRECT) {
                    for person in &channel.people {
                        if let Some(asset) = person_asset(person) {
                            push(asset);
                        }
                    }
                }
            }
        }
        if let Some(community) = open_community {
            for row in self.people.visible_rows().iter().take(MAX_MEMBERS) {
                if let Some(asset) = member_asset(&community.id, row) {
                    push(asset);
                }
            }
        }
        if let Some(chat) = &self.chat
            && let Some(page) = chat.page()
        {
            let count = page.messages.len();
            let rows = rows
                .cloned()
                .unwrap_or_else(|| chat_asset_rows(&chat.rows, count));
            let window = &page.messages[rows.start.min(count)..rows.end.min(count)];
            for message in window {
                for sticker in &message.stickers {
                    if let Some(asset) = crate::embeds::sticker_asset(sticker)
                        && !push(asset)
                    {
                        return (out, false);
                    }
                }
            }
            for message in window.iter().rev() {
                if let Some(asset) = person_asset(&message.author)
                    && !push(asset)
                {
                    return (out, false);
                }
                for reaction in &message.reactions {
                    if let Some(asset) = emoji_asset_for(self, &reaction.id)
                        && !push(asset)
                    {
                        return (out, false);
                    }
                }
                for block in &message.blocks {
                    for run in &block.runs {
                        if run.kind == fluxer_red_net::RunKind::Emoji
                            && let Some(asset) = emoji_run_asset(self, run)
                            && !push(asset)
                        {
                            return (out, false);
                        }
                    }
                }
            }
        }
        for person in self.desk.reactors_people() {
            if let Some(asset) = person_asset(person)
                && !push(asset)
            {
                return (out, true);
            }
        }
        if let Some(community) = open_community {
            for emoji in &community.emojis {
                if !push(Asset::Emoji {
                    id: emoji.id.clone(),
                    animated: emoji.animated,
                }) {
                    return (out, true);
                }
            }
        }
        if let Some(directory) = self.directory() {
            for community in &directory.communities {
                if let Some(asset) = community_asset(community)
                    && !push(asset)
                {
                    return (out, true);
                }
            }
            for channel in &directory.direct {
                for person in &channel.people {
                    if let Some(asset) = person_asset(person)
                        && !push(asset)
                    {
                        return (out, true);
                    }
                }
            }
        }
        (out, true)
    }
}

fn chat_asset_rows(rows: &Range<usize>, count: usize) -> Range<usize> {
    if rows.is_empty() {
        0..count
    } else {
        rows.start.saturating_sub(5).min(count)..rows.end.saturating_add(4).min(count)
    }
}

pub fn community_asset(community: &Community) -> Option<Asset> {
    (!community.icon.is_empty()).then(|| Asset::Icon {
        community: community.id.clone(),
        hash: community.icon.clone(),
    })
}

pub fn account_asset(user: &User) -> Option<Asset> {
    user.avatar
        .as_deref()
        .filter(|h| !h.is_empty())
        .map(|hash| Asset::Avatar {
            user: user.id.clone(),
            hash: hash.to_owned(),
        })
}

pub fn person_asset(person: &Person) -> Option<Asset> {
    (!person.avatar.is_empty()).then(|| Asset::Avatar {
        user: person.id.clone(),
        hash: person.avatar.clone(),
    })
}

pub fn member_asset(community_id: &str, row: &MemberRow) -> Option<Asset> {
    if !row.guild_avatar.is_empty() && !community_id.is_empty() {
        Some(Asset::MemberAvatar {
            community: community_id.to_owned(),
            user: row.id.clone(),
            hash: row.guild_avatar.clone(),
        })
    } else if !row.avatar.is_empty() {
        Some(Asset::Avatar {
            user: row.id.clone(),
            hash: row.avatar.clone(),
        })
    } else {
        None
    }
}

fn photo(s: &State, asset: Option<Asset>, size: f32) -> Option<El> {
    let image = s.avatars.get(&asset?)?;
    Some(
        el().size(size, size)
            .shrink_by(0.)
            .radius(size / 2.)
            .pixels_fit(image.pixels(), SurfaceFit::Fill)
            .a11y_hidden(),
    )
}

pub fn member_face(s: &State, asset: Option<Asset>, id: &str, size: f32) -> El {
    const PALETTE: [u32; 6] = [0x4641d9, 0xf0b100, 0x00bba7, 0x2b7fff, 0xad46ff, 0x6a7282];
    photo(s, asset, size).unwrap_or_else(|| {
        let index = id.parse::<u64>().unwrap_or_default() % PALETTE.len() as u64;
        canvas(
            Shape::new()
                .view_box(512., 512.)
                .fill_svg(include_str!("../assets/fluxer-waves.path"), Color::WHITE),
        )
        .size(size, size)
        .shrink_by(0.)
        .radius(size / 2.)
        .fill(Color::srgb(PALETTE[index as usize]))
        .a11y_hidden()
    })
}

/// Renders a circular user avatar, falling back to initials when no image is ready.
pub fn face(s: &State, asset: Option<Asset>, name: &str, size: f32, k: &Kit) -> El {
    let radius = size / 2.0;
    if let Some(photo) = photo(s, asset, size) {
        return photo;
    }
    let font = if size <= 20.0 {
        k.ty.caption()
    } else if size <= 28.0 {
        k.ty.small_medium
    } else {
        k.ty.ui_medium
    };
    let letters = if size <= 20.0 {
        home::initials(name).chars().take(1).collect()
    } else {
        home::initials(name)
    };
    col()
        .w(size)
        .h(size)
        .shrink_by(0.0)
        .center()
        .radius(radius)
        .fill(k.c.bg_deep)
        .border(1.0, k.c.border_base)
        .a11y_hidden()
        .child(text(letters).font(font).color(k.c.text_base))
}

pub fn emoji_asset_for(s: &State, id: &str) -> Option<Asset> {
    if id.is_empty() {
        return None;
    }
    let animated = s.directory().is_some_and(|dir| {
        dir.communities
            .iter()
            .flat_map(|c| c.emojis.iter())
            .any(|e| e.id == id && e.animated)
    });
    Some(Asset::Emoji {
        id: id.to_owned(),
        animated,
    })
}

pub fn emoji_run_asset(s: &State, run: &fluxer_red_net::Run) -> Option<Asset> {
    if !run.target.is_empty() && run.is(fluxer_red_net::Run::ANIMATED_EMOJI) {
        Some(Asset::Emoji {
            id: run.target.clone(),
            animated: true,
        })
    } else {
        emoji_asset_for(s, &run.target)
    }
}

/// Renders a custom server emoji image if cached, or `None` while loading.
pub fn emoji(
    s: &State,
    asset: Option<Asset>,
    size: f32,
    playback: crate::embeds::Playback,
) -> Option<El> {
    let image = s.avatars.get(&asset?)?;
    Some(
        playback
            .draw(
                s,
                String::new(),
                el().w(size).h(size).shrink_by(0.0),
                image,
                SurfaceFit::Fit,
            )
            .a11y_hidden(),
    )
}

/// Renders a community icon image if cached, or `None` so the rail tile falls back to initials.
pub fn tile_icon(s: &State, community: &Community, selected: bool) -> Option<El> {
    let asset = community_asset(community)?;
    let image = s.avatars.get(&asset)?;
    Some(
        el().w_full()
            .h_full()
            .radius(if selected { 14. } else { 22. })
            .pixels_fit(image.pixels(), SurfaceFit::Fill)
            .a11y_hidden(),
    )
}

/// Converts a Fluxer role color (`0xRRGGBB`) to a theme-readable `Color` (>= 4.5:1 contrast).
pub fn role_color(rgb: u64, k: &Kit) -> Color {
    if rgb == 0 || rgb > 0xFF_FFFF {
        return k.c.text_base;
    }
    let color = Color::srgb(rgb as u32);
    let min_contrast = |c: Color| contrast(c, k.c.bg_base).min(contrast(c, k.c.bg_deep));
    if min_contrast(color) >= 4.5 {
        return color;
    }
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..8 {
        let mid = 0.5 * (lo + hi);
        if min_contrast(color.mix(k.c.text_base, mid)) >= 4.5 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    color.mix(k.c.text_base, hi)
}

fn contrast(a: Color, b: Color) -> f32 {
    let (la, lb) = (a.luminance(), b.luminance());
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Creates a crisp procedural badge image for headless scenes and tests.
pub fn sample_image(top: [u8; 3], bottom: [u8; 3]) -> Image {
    let side = 32u32;
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        let t = y as f32 / (side - 1) as f32;
        let mix = |a: u8, b: u8| ((a as f32) * (1.0 - t) + (b as f32) * t).round() as u8;
        let (r, g, b) = (
            mix(top[0], bottom[0]),
            mix(top[1], bottom[1]),
            mix(top[2], bottom[2]),
        );
        for x in 0..side {
            let dx = x as f32 - 15.5;
            let dy = y as f32 - 15.5;
            let highlight = if dx * dx + dy * dy < 64.0 { 24 } else { 0 };
            rgba.extend_from_slice(&[
                r.saturating_add(highlight),
                g.saturating_add(highlight),
                b.saturating_add(highlight),
                255,
            ]);
        }
    }
    let cache = ImageCache::new(Arc::new(|| {}));
    cache.rgba(side, side, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_color_falls_back_to_text_base_and_stays_readable_in_both_themes() {
        let dark = Kit::neutral(true);
        let light = Kit::neutral(false);
        assert_eq!(role_color(0, &dark), dark.c.text_base);
        assert_eq!(role_color(0, &light), light.c.text_base);

        // Every role color meets >= 4.5:1 WCAG contrast on both chat and sidebar surfaces.
        for rgb in [0x101010, 0xF5F5DC, 0xE06C75, 0x61AFEF] {
            for k in [&dark, &light] {
                let c = role_color(rgb, k);
                assert!(contrast(c, k.c.bg_base) >= 4.5);
                assert!(contrast(c, k.c.bg_deep) >= 4.5);
            }
        }
        // Colors that already meet contrast keep their exact RGB.
        assert_eq!(role_color(0xE06C75, &dark), Color::srgb(0xE06C75));
    }

    #[test]
    fn current_avatar_survives_previous_search_eviction() {
        let mut cache = Avatars::default();
        let asset = |i: usize| Asset::Avatar {
            user: i.to_string(),
            hash: "h".into(),
        };
        for i in 0..MAX_COUNT {
            cache.put(asset(i), sample_image([1; 3], [2; 3]));
        }
        cache.prioritize(&[asset(0)]);
        cache.put(asset(MAX_COUNT), sample_image([1; 3], [2; 3]));
        assert!(cache.get(&asset(0)).is_some());
        assert!(cache.get(&asset(1)).is_none());
    }

    #[test]
    fn cache_evicts_oldest_entries_when_full() {
        let mut cache = Avatars::default();
        for i in 0..(MAX_COUNT + 10) {
            let asset = Asset::Avatar {
                user: i.to_string(),
                hash: "h".into(),
            };
            cache.put(asset, sample_image([0xE0, 0x6C, 0x75], [0x61, 0xAF, 0xEF]));
        }
        assert!(cache.all.len() <= MAX_COUNT);
        assert!(
            cache
                .get(&Asset::Avatar {
                    user: "0".into(),
                    hash: "h".into(),
                })
                .is_none()
        );
        assert!(
            cache
                .get(&Asset::Avatar {
                    user: (MAX_COUNT + 9).to_string(),
                    hash: "h".into(),
                })
                .is_some()
        );
    }

    #[test]
    fn scrolling_reuses_covered_assets_until_rows_or_content_change() {
        let mut s = State::new();
        let mut chat = crate::chat::Chat::new(rune::machine::Attempt(1), "chat".into());
        chat.on(fluxer_red_net::RoomNews::Page(fluxer_red_net::Page {
            messages: (0..50)
                .map(|id| crate::chat::sample(&id.to_string(), "hi"))
                .collect(),
            more: false,
        }));
        chat.rows = 12..20;
        s.chat = Some(chat);
        s.show_scrolling_avatars();
        assert_eq!(s.avatars.chat_scan.as_ref().unwrap().rows, 3..28);
        s.chat.as_mut().unwrap().rows = 13..21;
        s.show_scrolling_avatars();
        assert_eq!(s.avatars.chat_scan.as_ref().unwrap().rows, 3..28);
        s.chat.as_mut().unwrap().rows = 30..40;
        s.show_scrolling_avatars();
        assert_eq!(s.avatars.chat_scan.as_ref().unwrap().rows, 21..48);
        s.chat.as_mut().unwrap().message_revision += 1;
        s.show_scrolling_avatars();
        assert_eq!(
            s.avatars.chat_scan.as_ref().unwrap().messages,
            s.chat.as_ref().unwrap().message_revision
        );
        s.avatars.forget();
        assert!(s.avatars.chat_scan.is_none());
        s.chat = None;
        s.show_scrolling_avatars();
        assert!(s.avatars.chat_scan.is_none());
    }

    #[test]
    fn needed_assets_deduplicates_and_caps_at_cache_limit() {
        let mut s = State::new();
        let communities = (0..(MAX_COUNT + 50))
            .map(|i| Community {
                id: i.to_string(),
                name: format!("c-{i}"),
                icon: format!("ico-{i}"),
                available: true,
                channels: vec![],
                colors: Default::default(),
                emojis: vec![],
                stickers: vec![],
                ..Community::default()
            })
            .collect();
        s.session = Session::SignedIn {
            attempt: rune::machine::Attempt(0),
            account: crate::session::Account {
                user: User {
                    discriminator: None,
                    id: "1".into(),
                    username: "marina".into(),
                    global_name: Some("Marina".into()),
                    avatar: Some("ava-1".into()),
                },
                token: fluxer_red_net::Secret::new("t"),
                saved: true,
            },
            link: crate::session::Link::Live(fluxer_red_net::Directory {
                communities,
                direct: vec![],
                relationships: vec![],
            }),
        };
        let wanted = s.needed_assets();
        assert_eq!(wanted.len(), MAX_COUNT);
        let unique: HashSet<_> = wanted.iter().collect();
        assert_eq!(unique.len(), MAX_COUNT);
    }

    #[test]
    fn removing_a_role_color_in_directory_clears_cached_member_color() {
        let mut s = State::new();
        let old = Community {
            id: "10".into(),
            name: "Fluxer".into(),
            icon: String::new(),
            available: true,
            channels: vec![],
            colors: [("1".into(), 0xE06C75), ("2".into(), 0x61AFEF)]
                .into_iter()
                .collect(),
            emojis: vec![],
            stickers: vec![],
            ..Community::default()
        };
        let mut new = old.clone();
        new.colors.remove("2");
        crate::people::sample(&mut s, false);
        assert_eq!(s.people.color_of("2"), 0x61AFEF);
        s.people.sync_colors(&old, &new);
        assert_eq!(s.people.color_of("2"), 0);
        assert_eq!(s.people.color_of("1"), 0xE06C75);
        // Member 5 was only in people.list (not in old.colors), so its color is preserved.
        assert_eq!(s.people.color_of("5"), 0x98C379);
    }

    #[test]
    fn scrolling_a_large_member_list_queues_newly_visible_avatars() {
        let mut s = State::new();
        let rows: Vec<MemberRow> = (0..400)
            .map(|i| MemberRow {
                tag: String::new(),
                id: i.to_string(),
                name: format!("user-{i}"),
                status: "online".into(),
                count: 0,
                avatar: format!("ava-{i}"),
                guild_avatar: String::new(),
                color: 0,
            })
            .collect();
        s.session = Session::SignedIn {
            attempt: rune::machine::Attempt(0),
            account: crate::session::Account {
                user: User {
                    discriminator: None,
                    id: "1".into(),
                    username: "marina".into(),
                    global_name: Some("Marina".into()),
                    avatar: Some("ava-1".into()),
                },
                token: fluxer_red_net::Secret::new("t"),
                saved: true,
            },
            link: crate::session::Link::Live(fluxer_red_net::Directory {
                communities: vec![Community {
                    id: "10".into(),
                    name: "Fluxer".into(),
                    icon: "ico-10".into(),
                    available: true,
                    channels: vec![],
                    colors: Default::default(),
                    emojis: vec![],
                    stickers: vec![],
                    ..Community::default()
                }],
                direct: vec![],
                relationships: vec![],
            }),
        };
        s.home.go_to(Some("10".into()));
        s.people.set_list(fluxer_red_net::Members {
            channel: "102".into(),
            total: rows.len() as u64,
            online: rows.len() as u64,
            size: rows.len() as u64,
            rows,
        });
        s.people.set_visible(300..320);
        let wanted = s.needed_assets();
        assert!(wanted.len() <= MAX_COUNT);
        assert!(wanted.contains(&Asset::Avatar {
            user: "305".into(),
            hash: "ava-305".into(),
        }));
    }

    #[test]
    fn chat_history_does_not_crowd_out_sidebar_icons_or_dm_avatars() {
        let mut s = State::new();
        let messages: Vec<fluxer_red_net::Message> = (0..(MAX_COUNT + 40))
            .map(|i| {
                let mut m = crate::chat::sample_of(
                    &format!("u-{i}"),
                    &format!("Author {i}"),
                    &format!("m-{i}"),
                    "oi",
                );
                m.author.avatar = format!("ava-{i}");
                m
            })
            .collect();
        s.session = Session::SignedIn {
            attempt: rune::machine::Attempt(0),
            account: crate::session::Account {
                user: User {
                    discriminator: None,
                    id: "1".into(),
                    username: "marina".into(),
                    global_name: Some("Marina".into()),
                    avatar: Some("ava-1".into()),
                },
                token: fluxer_red_net::Secret::new("t"),
                saved: true,
            },
            link: crate::session::Link::Live(fluxer_red_net::Directory {
                communities: vec![
                    Community {
                        id: "10".into(),
                        name: "Um".into(),
                        icon: "ico-10".into(),
                        available: true,
                        channels: vec![],
                        colors: Default::default(),
                        emojis: vec![],
                        stickers: vec![],
                        ..Community::default()
                    },
                    Community {
                        id: "20".into(),
                        name: "Dois".into(),
                        icon: "ico-20".into(),
                        available: true,
                        channels: vec![],
                        colors: Default::default(),
                        emojis: vec![],
                        stickers: vec![],
                        ..Community::default()
                    },
                ],
                direct: vec![fluxer_red_net::Channel {
                    id: "200".into(),
                    name: String::new(),
                    kind: 1,
                    parent: String::new(),
                    url: String::new(),
                    topic: String::new(),
                    last: String::new(),
                    preview: String::new(),
                    seen: String::new(),
                    unread: false,
                    mentions: 0,
                    unread_mentions: 0,
                    can_write: true,
                    can_mention_everyone: false,
                    can_delete: false,
                    can_manage_messages: false,
                    can_pin: false,
                    people: vec![Person {
                        id: "2".into(),
                        name: "Bia".into(),
                        avatar: "ava-bia".into(),
                        mention: 0,
                    }],
                }],
                relationships: vec![],
            }),
        };
        s.home.go_to(None);
        let mut chat = crate::chat::Chat::new(rune::machine::Attempt(0), "200".into());
        chat.page = crate::chat::Loaded::Ready {
            page: fluxer_red_net::Page {
                messages,
                more: false,
            },
            stale: false,
        };
        s.chat = Some(chat);
        let wanted = s.needed_assets();
        assert_eq!(wanted.len(), MAX_COUNT);
        assert!(wanted.contains(&Asset::Icon {
            community: "20".into(),
            hash: "ico-20".into(),
        }));
        assert!(wanted.contains(&Asset::Avatar {
            user: "2".into(),
            hash: "ava-bia".into(),
        }));
    }
}
