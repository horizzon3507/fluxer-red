//! Shared Fluxer surfaces and type, before applying the user's text scale.
use rune::{Color, ColorMatrix, TextStyle, tok::Family};
use rune_kit::Kit;

pub fn badge_red(k: &Kit) -> Color {
    k.c.danger.icon
}

pub fn online(k: &Kit) -> Color {
    k.c.success.icon
}

pub fn register_fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // Fluxer Sans from fluxerapp/fluxer (fluxer_common/js/fluxer-fonts),
        // decompressed from WOFF2 with fontTools. OFL licence beside the fonts.
        let faces: &[&[u8]] = &[
            include_bytes!("../assets/fonts/FluxerSans-Regular.ttf"),
            include_bytes!("../assets/fonts/FluxerSans-Medium.ttf"),
            include_bytes!("../assets/fonts/FluxerSans-SemiBold.ttf"),
            include_bytes!("../assets/fonts/FluxerSans-Bold.ttf"),
            include_bytes!("../assets/fonts/FluxerSans-Italic.ttf"),
        ];
        for &face in faces {
            rune::text::add_font(face);
        }
    });
}

pub const SYSTEM_FONT: &str = "System Font, Segoe UI, system-ui, sans-serif";

pub fn kit(dark: bool, scale: f32, system_font: bool, saturation: u8) -> Kit {
    let mut k = Kit::neutral(dark);
    let pair = |night, day| Color::srgb(if dark { night } else { day });
    let c = &mut k.c;
    c.page = pair(0x1a181e, 0xebecef);
    c.bg_base = pair(0x1e1d23, 0xf0f1f3);
    c.bg_deep = pair(0x0c0b0e, 0xebebef);
    c.layer_01 = pair(0x242229, 0xf3f4f5);
    c.layer_02 = pair(0x2a2831, 0xe5e6e9);
    c.layer_03 = pair(0x313037, 0xd5d6da);
    c.layer_04 = pair(0x39373f, 0xd8d7e0);
    c.bg_accent = pair(0x625cf5, 0x4641d9);
    c.text_base = pair(0xfaf9fc, 0x19181e);
    c.text_muted = pair(0xceccd7, 0x5d6571);
    c.text_faint = pair(0xa19dae, 0x616a78);
    c.text_accent = pair(0x63ceff, 0x0068a6);
    c.icon_base = c.text_muted;
    c.icon_muted = c.text_faint;
    c.border_muted = pair(0x27252d, 0xdcdde1);
    c.border_base = pair(0x393741, 0xdad9e1);
    c.border_focus = pair(0x9a95ff, 0x4641d9);
    c.surface_base = c.bg_base;
    c.surface_weak = c.page;
    c.surface_hover = c.layer_02;
    c.surface_raised = c.layer_01;
    c.surface_raised_hover = c.layer_03;
    c.success.icon = pair(0x16b974, 0x008652);
    c.danger.icon = pair(0xf34242, 0xca2121);
    c.warning.icon = Color::srgb(0xffb000);
    if saturation < 100 {
        let matrix = ColorMatrix::saturate(f32::from(saturation) / 100.);
        for color in [
            &mut c.bg_accent,
            &mut c.text_accent,
            &mut c.icon_accent,
            &mut c.border_focus,
        ] {
            *color = matrix.apply(*color);
        }
        for role in [&mut c.success, &mut c.danger, &mut c.warning, &mut c.info] {
            for color in [&mut role.bg, &mut role.fg, &mut role.border, &mut role.icon] {
                *color = matrix.apply(*color);
            }
        }
    }

    let family = if system_font {
        Family::Named(SYSTEM_FONT)
    } else {
        Family::Named("Fluxer Sans")
    };
    let sans = |size, weight, line| TextStyle::new(size, weight).family(family).lh(line);
    let t = &mut k.ty;
    t.ui = sans(14., 400., 20.);
    t.ui_medium = sans(14., 600., 20.);
    t.ui_compact = sans(14., 400., 18.);
    t.small = sans(12., 400., 16.);
    t.small_medium = sans(12., 600., 16.);
    t.body = sans(16., 400., 22.);
    t.body_medium = sans(16., 600., 22.);
    t.text_small = t.ui;
    t.text_small_medium = t.ui_medium;
    t.text_xsmall = t.small;
    t.text_xsmall_medium = t.small_medium;
    let mut area = rune_kit::TextAreaMetrics::kit(&k);
    area.style = k.ty.body;
    k.metrics.text_area = Some(area);
    k.with_text_scale(scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_saturation_changes_accent_and_status_but_not_surfaces() {
        for dark in [false, true] {
            let normal = kit(dark, 1., false, 100);
            let gray = kit(dark, 1., false, 0);
            assert_eq!(normal.c.page, gray.c.page);
            let matrix = ColorMatrix::saturate(0.);
            for (before, after) in [
                (normal.c.bg_accent, gray.c.bg_accent),
                (normal.c.border_focus, gray.c.border_focus),
                (normal.c.success.icon, gray.c.success.icon),
                (normal.c.warning.icon, gray.c.warning.icon),
                (normal.c.danger.icon, gray.c.danger.icon),
            ] {
                assert_ne!(before, after);
                assert_eq!(matrix.apply(before), after);
            }
        }
    }

    #[test]
    fn both_themes_keep_the_same_type_and_respect_text_scaling() {
        for dark in [true, false] {
            let k = kit(dark, 1., false, 100);
            assert_ne!(k.c.page, k.c.bg_base);
            assert_eq!(k.ty.body.family, Family::Named("Fluxer Sans"));
            assert_eq!(k.ty.body.size, 16.);
            assert_eq!(kit(dark, 1.5, false, 100).ty.body.size, 24.);
            assert_eq!(
                kit(dark, 1., true, 100).ty.body.family,
                Family::Named(SYSTEM_FONT)
            );
        }
    }
}
