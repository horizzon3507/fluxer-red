//! Cropping a chosen image before it goes into the profile.

use std::sync::Arc;

use rune::{
    Color, El, MagnifyEvent, Phase, Tx, WheelEvent, col, el,
    image::{ImageCache, ImageLimits, Pixels},
    row,
};
use rune_kit::{Button, ButtonVariant, Kit, Slider};

use crate::{app::State, settings::hint};

use super::{
    button,
    editor::{Refused, Slot, Upload},
};

/// The area the image is shown in.
const STAGE: (f32, f32) = (378., 280.);
const MAX_ZOOM: f32 = 3.;

/// The pixels of a still image.
#[derive(Clone)]
pub(super) struct Source {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Source {
    /// Reads the pixels upright, on the calling thread.
    pub fn decode(bytes: Vec<u8>) -> Option<Self> {
        let limits = ImageLimits::new().with_max_source_pixels(8192 * 8192);
        let decoded = rune::task::block_on(rune::decode_rgba_scaled(bytes, 4096, limits));
        let (width, height, rgba) = decoded.ok()?;
        Some(Self {
            width,
            height,
            rgba,
        })
    }

    /// A quarter turn clockwise.
    fn turned(&self) -> Self {
        let (width, height) = (self.width as usize, self.height as usize);
        let mut rgba = Vec::with_capacity(self.rgba.len());
        for x in 0..width {
            for y in (0..height).rev() {
                let at = (y * width + x) * 4;
                rgba.extend_from_slice(&self.rgba[at..at + 4]);
            }
        }
        Self {
            width: self.height,
            height: self.width,
            rgba,
        }
    }

    /// The part at `(x, y)` of `from` pixels, averaged down to `to`.
    fn cut(&self, (x, y): (u32, u32), from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
        let span = |i: u32, from: u32, to: u32| {
            let at = |i: u32| (u64::from(i) * u64::from(from) / u64::from(to)) as u32;
            at(i)..at(i + 1).max(at(i) + 1)
        };
        let mut out = Vec::with_capacity(to.0 as usize * to.1 as usize * 4);
        for row in 0..to.1 {
            for column in 0..to.0 {
                // Colors count by how opaque their pixel is.
                let (mut color, mut alpha, mut count) = ([0u64; 3], 0u64, 0u64);
                for sy in span(row, from.1, to.1) {
                    for sx in span(column, from.0, to.0) {
                        let at = ((y + sy) as usize * self.width as usize + (x + sx) as usize) * 4;
                        let pixel = &self.rgba[at..at + 4];
                        for (sum, &value) in color.iter_mut().zip(pixel) {
                            *sum += u64::from(value) * u64::from(pixel[3]);
                        }
                        alpha += u64::from(pixel[3]);
                        count += 1;
                    }
                }
                out.extend(color.map(|sum| sum.checked_div(alpha).unwrap_or(0) as u8));
                out.push((alpha / count) as u8);
            }
        }
        out
    }
}

/// The shape and sizes of a kind of image, as the official client has them.
struct Shape {
    aspect: f32,
    round: bool,
    max: (u32, u32),
    min: (u32, u32),
}

fn shape(banner: bool) -> Shape {
    if banner {
        Shape {
            aspect: 17. / 6.,
            round: false,
            max: (2048, 723),
            min: (680, 240),
        }
    } else {
        Shape {
            aspect: 1.,
            round: true,
            max: (1024, 1024),
            min: (256, 256),
        }
    }
}

/// An image being cropped.
pub(in crate::settings) struct Crop {
    pub(super) slot: Slot,
    pub(super) original: Upload,
    source: Arc<Source>,
    /// The source after the quarter turns.
    turned: Arc<Source>,
    shown: Pixels,
    /// The shade over everything outside the frame.
    mask: Pixels,
    turns: u8,
    zoom: f32,
    /// How far the image is from the middle of the frame, in screen points.
    offset: (f32, f32),
    grabbed: (f32, f32),
}

impl Crop {
    pub(super) fn new(slot: Slot, original: Upload, source: Arc<Source>) -> Self {
        let mut crop = Self {
            slot,
            original,
            shown: pixels(&source),
            turned: source.clone(),
            source,
            mask: Pixels::new(),
            turns: 0,
            zoom: 1.,
            offset: (0., 0.),
            grabbed: (0., 0.),
        };
        crop.shade();
        crop
    }

    /// Draws the shade for the frame, a circle for an avatar.
    fn shade(&mut self) {
        // Two pixels a point, so the edge stays sharp on dense screens.
        let (width, height) = (STAGE.0 as u32 * 2, STAGE.1 as u32 * 2);
        let (frame, round) = (self.frame(), shape(self.slot.banner).round);
        let rgba = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let from_middle = |at: u32, size: u32| at as f32 + 0.5 - size as f32 / 2.;
                let (x, y) = (from_middle(x, width), from_middle(y, height));
                // How far outside the frame the pixel is.
                let outside = if round {
                    x.hypot(y) - frame.0
                } else {
                    (x.abs() - frame.0).max(y.abs() - frame.1)
                };
                if !round && outside > -2. && outside <= 0. {
                    [255; 4]
                } else {
                    [0, 0, 0, ((outside + 0.5).clamp(0., 1.) * 153.) as u8]
                }
            })
            .collect();
        self.mask = Pixels::from_rgba(width, height, rgba);
    }

    /// The frame, the largest of its shape inside the image as first shown.
    fn frame(&self) -> (f32, f32) {
        let aspect = shape(self.slot.banner).aspect;
        let (width, height) = self.fitted();
        let wide = width.min(height * aspect);
        (wide, wide / aspect)
    }

    /// The size of the image on the screen before any zoom.
    fn fitted(&self) -> (f32, f32) {
        let fit = self.fit();
        (
            self.turned.width as f32 * fit,
            self.turned.height as f32 * fit,
        )
    }

    fn fit(&self) -> f32 {
        (STAGE.0 / self.turned.width as f32).min(STAGE.1 / self.turned.height as f32)
    }

    /// Screen points for each pixel of the image.
    fn scale(&self) -> f32 {
        self.fit() * self.zoom
    }

    fn place(&mut self, x: f32, y: f32) {
        let (scale, frame) = (self.scale(), self.frame());
        let room = |pixels: u32, frame: f32| ((pixels as f32 * scale - frame) / 2.).max(0.);
        let (across, down) = (
            room(self.turned.width, frame.0),
            room(self.turned.height, frame.1),
        );
        self.offset = (x.clamp(-across, across), y.clamp(-down, down));
    }

    pub(super) fn zoom(&mut self, zoom: f32) {
        let zoom = zoom.clamp(1., MAX_ZOOM);
        let ratio = zoom / self.zoom;
        self.zoom = zoom;
        self.place(self.offset.0 * ratio, self.offset.1 * ratio);
    }

    fn rotate(&mut self) {
        self.turns = (self.turns + 1) % 4;
        self.turned = Arc::new(self.turned.turned());
        self.shown = pixels(&self.turned);
        self.offset = (0., 0.);
        self.shade();
    }

    fn reset(&mut self) {
        (self.turns, self.zoom, self.offset) = (0, 1., (0., 0.));
        self.turned = self.source.clone();
        self.shown = pixels(&self.source);
        self.shade();
    }

    fn edited(&self) -> bool {
        self.turns != 0 || self.zoom != 1. || self.offset != (0., 0.)
    }

    /// Whether the image can go as it is.
    pub(super) fn skippable(&self) -> bool {
        let shape = shape(self.slot.banner);
        let (width, height) = (self.source.width, self.source.height);
        width <= shape.max.0
            && height <= shape.max.1
            && (width as f32 / height as f32 - shape.aspect).abs() < 0.01
    }

    /// The part of the image inside the frame: where it starts and its size, in pixels.
    fn selected(&self) -> ((u32, u32), (u32, u32)) {
        let (scale, frame) = (self.scale(), self.frame());
        let along = |pixels: u32, frame: f32, offset: f32| {
            let size = ((frame / scale).round() as u32).clamp(1, pixels);
            let start = (pixels as f32 - size as f32) / 2. - offset / scale;
            (start.round().clamp(0., (pixels - size) as f32) as u32, size)
        };
        let across = along(self.turned.width, frame.0, self.offset.0);
        let down = along(self.turned.height, frame.1, self.offset.1);
        ((across.0, down.0), (across.1, down.1))
    }

    /// The image as saved: a PNG no larger than the official client makes.
    pub(super) fn png(&self) -> Option<Vec<u8>> {
        let (at, from) = self.selected();
        let max = shape(self.slot.banner).max;
        let shrink = (max.0 as f32 / from.0 as f32)
            .min(max.1 as f32 / from.1 as f32)
            .min(1.);
        let to = (
            ((from.0 as f32 * shrink).round() as u32).max(1),
            ((from.1 as f32 * shrink).round() as u32).max(1),
        );
        rune::encode_png_rgba8(to.0, to.1, &self.turned.cut(at, from, to)).ok()
    }

    /// The cropped image, ready to go.
    pub(super) fn cropped(&self, cache: &ImageCache) -> Result<Upload, Refused> {
        // Encoding only fails when there are no pixels.
        Upload::new(self.png().unwrap_or_default(), cache)
    }

    /// Whether saving sends the chosen file itself.
    pub(super) fn keeps_original(&self) -> bool {
        let (frame, image) = (self.frame(), self.fitted());
        let covers = (image.0 - frame.0).abs() <= 1. && (image.1 - frame.1).abs() <= 1.;
        !self.edited() && self.skippable() && covers
    }
}

impl std::fmt::Debug for Crop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Crop(..)")
    }
}

fn pixels(source: &Source) -> Pixels {
    Pixels::from_rgba(source.width, source.height, source.rgba.clone())
}

pub(super) fn title(banner: bool) -> &'static str {
    if banner {
        "Recortar banner do perfil"
    } else {
        "Recortar avatar"
    }
}

fn change(s: &mut State, f: impl FnOnce(&mut Crop)) {
    if let Some(crop) = &mut s.settings.form.crop {
        f(crop);
    }
}

fn stage(crop: &Crop) -> El {
    let scale = crop.scale();
    let size = (
        crop.turned.width as f32 * scale,
        crop.turned.height as f32 * scale,
    );
    let stage = el()
        .key("crop-stage")
        .w(STAGE.0)
        .h(STAGE.1)
        .shrink_by(0.)
        .fill(Color::BLACK)
        .clip_rounded(8.)
        .child(
            el().pixels(&crop.shown)
                .absolute(
                    (STAGE.0 - size.0) / 2. + crop.offset.0,
                    (STAGE.1 - size.1) / 2. + crop.offset.1,
                )
                .size(size.0, size.1),
        )
        .child(
            el().pixels(&crop.mask)
                .absolute(0., 0.)
                .size(STAGE.0, STAGE.1),
        );
    stage
        .on_drag(|s: &mut State, drag, _: &mut Tx| {
            change(s, |crop| match drag.phase {
                Phase::Down => crop.grabbed = crop.offset,
                _ => crop.place(crop.grabbed.0 + drag.dx, crop.grabbed.1 + drag.dy),
            });
        })
        .on_wheel(|s: &mut State, wheel: WheelEvent, _: &mut Tx| {
            change(s, |crop| crop.zoom(crop.zoom * (wheel.dy * 0.002).exp()));
            true
        })
        .on_magnify(|s: &mut State, pinch: MagnifyEvent, _: &mut Tx| {
            change(s, |crop| crop.zoom(crop.zoom * (1. + pinch.delta)));
            true
        })
}

pub(super) fn body(crop: &Crop, k: &Kit) -> El {
    let (min, banner) = (shape(crop.slot.banner).min, crop.slot.banner);
    let what = if banner { "o banner" } else { "o avatar" };
    let ratio = if banner { " (17:6)" } else { "" };
    let mut actions = row()
        .w_full()
        .gap(8.)
        .child(
            Button::new("Redefinir")
                .variant(ButtonVariant::Ghost)
                .disabled(!crop.edited())
                .on_press(|s: &mut State, _: &mut Tx| change(s, Crop::reset))
                .build(k)
                .key("crop-reset"),
        )
        .child(row().grow(1.))
        .child(button(
            "crop-cancel",
            "Cancelar",
            ButtonVariant::Ghost,
            |s, _| s.close_crop(),
            k,
        ));
    if crop.skippable() {
        actions = actions.child(button(
            "crop-skip",
            "Pular recorte",
            ButtonVariant::Outline,
            |s, _| s.finish_crop(true),
            k,
        ));
    }
    actions = actions.child(button(
        "crop-save",
        if banner {
            "Salvar banner"
        } else {
            "Salvar avatar"
        },
        ButtonVariant::Submit,
        |s, _| s.finish_crop(false),
        k,
    ));
    col()
        .w_full()
        .gap(14.)
        .items_center()
        .child(hint(
            &format!(
                "Arraste para reposicionar {what} e use a roda do mouse ou o gesto de pinça para \
                 aproximar. O tamanho mínimo recomendado é de {}×{} pixels{ratio}.",
                min.0, min.1
            ),
            k,
        ))
        .child(stage(crop))
        .child(
            row()
                .w_full()
                .gap(12.)
                .items_center()
                .child(
                    Slider::new("crop-zoom", crop.zoom)
                        .range(1.0..=MAX_ZOOM)
                        .step(0.01)
                        .label("Zoom")
                        .width(280.)
                        .on_change(|s: &mut State, zoom, _| change(s, |crop| crop.zoom(zoom)))
                        .build(k),
                )
                .child(button(
                    "crop-rotate",
                    "Girar",
                    ButtonVariant::Outline,
                    |s, _| change(s, Crop::rotate),
                    k,
                )),
        )
        .child(actions)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red pixels on the left, blue ones on the right.
    fn crop(width: u32, height: u32, banner: bool) -> Crop {
        let rgba = (0..height)
            .flat_map(|_| 0..width)
            .flat_map(|x| {
                if x < width / 2 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                }
            })
            .collect();
        let source = Arc::new(Source {
            width,
            height,
            rgba,
        });
        let slot = Slot {
            community: None,
            banner,
        };
        let cache = ImageCache::new(Arc::new(|| {}));
        let original = Upload::new(b"\x89PNG\r\n\x1a\n".to_vec(), &cache).unwrap();
        Crop::new(slot, original, source)
    }

    #[test]
    fn the_frame_picks_the_middle_and_follows_drag_and_zoom() {
        let mut wide = crop(800, 400, false);
        assert_eq!(wide.selected(), ((200, 0), (400, 400)));
        wide.place(1000., 1000.);
        assert_eq!(wide.selected(), ((0, 0), (400, 400)));
        wide.zoom(2.);
        assert_eq!(wide.selected().1, (200, 200));
        wide.reset();
        wide.rotate();
        assert_eq!(wide.selected(), ((0, 200), (400, 400)));
        assert_eq!((wide.turned.width, wide.turned.height), (400, 800));
        // Red was on the left, so a turn clockwise brings it to the top.
        assert_eq!(wide.turned.rgba[..4], [255, 0, 0, 255]);
    }

    #[test]
    fn a_saved_crop_is_never_larger_than_the_limit() {
        let large = crop(2400, 1200, false);
        let saved = Source::decode(large.png().unwrap()).unwrap();
        assert_eq!((saved.width, saved.height), (1024, 1024));
        assert_eq!(saved.rgba[..4], [255, 0, 0, 255]);
        assert_eq!(saved.rgba[saved.rgba.len() - 4..], [0, 0, 255, 255]);

        let banner = crop(3400, 1200, true);
        let saved = Source::decode(banner.png().unwrap()).unwrap();
        assert_eq!((saved.width, saved.height), (2048, 723));
    }

    #[test]
    fn only_an_image_within_the_bounds_can_skip_the_crop() {
        assert!(crop(512, 512, false).keeps_original());
        assert!(!crop(2048, 2048, false).skippable());
        assert!(!crop(800, 400, false).skippable());
        assert!(crop(680, 240, true).keeps_original());
        // Near enough to skip, but saving would cut what the frame leaves out.
        let near = crop(1000, 991, false);
        assert!(near.skippable() && !near.keeps_original());
        let mut zoomed = crop(512, 512, false);
        zoomed.zoom(1.5);
        assert!(zoomed.skippable() && !zoomed.keeps_original());
    }
}
