use fluxer_red_net::{
    AVATAR_UNSET, BadgeChoice, BadgePreview, Change, MemberEdit, NetError, Plans, Profile,
    ProfileEdit, Secret,
};
use rune::{Key, KeyEvent, Runtime, TextEdit, image::ImageCache};

use super::{
    super::tests::{answer, press, save, scene, settle, write},
    *,
};

/// Tall enough for the whole page.
const TALL: (f32, f32) = (1440., 2400.);

fn sent_edit(rt: &mut Runtime<State>) -> ProfileEdit {
    match &save(rt)[..] {
        [Change::Profile(edit)] => (**edit).clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn unsaved_changes_hold_the_profile_type_until_reset() {
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "pronouns");
    write(&mut rt, "x");
    assert!(rt.find("save").is_some());
    rt.update(|s, _| s.choose_profile(Some("10".into())));
    settle(&mut rt);
    assert!(rt.find("display-name").is_some());
    press(&mut rt, "reset");
    assert!(rt.find("save").is_none());
    rt.update(|s, _| s.choose_profile(Some("10".into())));
    settle(&mut rt);
    assert!(rt.find("nick").is_some());
}

#[test]
fn the_accent_color_is_picked_typed_and_removed() {
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "accent-swatch");
    press(&mut rt, "square");
    press(&mut rt, "color-done");
    let picked = sent_edit(&mut rt).accent.flatten().expect("a color");
    assert_ne!(picked, DEFAULT_ACCENT);
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "accent-hex");
    write(&mut rt, "#112233");
    assert_eq!(sent_edit(&mut rt).accent, Some(Some(0x112233)));
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "accent-hex");
    write(&mut rt, "#112233");
    press(&mut rt, "accent-reset");
    assert!(rt.find("save").is_none());
}

#[test]
fn the_time_zone_dialog_changes_the_zone_and_who_sees_it() {
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "edit-local-time");
    press(&mut rt, "zone-friends");
    assert!(
        rt.find("save").is_none(),
        "everyone already includes friends"
    );
    press(&mut rt, "zone-everyone");
    press(&mut rt, "zone-friends");
    press(&mut rt, "zone-done");
    let edit = sent_edit(&mut rt);
    assert_eq!((edit.timezone, edit.timezone_flags), (None, Some(2)));

    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "edit-local-time");
    press(&mut rt, "zone-unset");
    press(&mut rt, "zone-done");
    assert_eq!(sent_edit(&mut rt).timezone.as_deref(), Some(""));
}

#[test]
fn badges_can_be_hidden_and_masked() {
    let mut rt = scene("settings-profile-badges", TALL);
    press(&mut rt, "badge-bug_hunter");
    press(&mut rt, "badge-mask");
    assert_eq!(
        sent_edit(&mut rt).badges,
        Some(BadgeChoice {
            hidden: vec!["bug_hunter".into()],
            masked: true,
            ..BadgeChoice::default()
        })
    );
}

#[test]
fn badges_that_fail_or_are_none_say_so() {
    let mut rt = scene("settings-profile", TALL);
    rt.update(|s, _| s.on_badges(Err(NetError::Unreachable("x".into()))));
    settle(&mut rt);
    assert!(rt.find("badges-retry").is_some());
    rt.update(|s, _| s.on_badges(Ok(BadgePreview::default())));
    settle(&mut rt);
    assert!(rt.find("badges-retry").is_none());
}

#[test]
fn a_new_username_is_confirmed_with_the_password() {
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "change-username");
    press(&mut rt, "rename-password");
    write(&mut rt, "segredo");
    press(&mut rt, "rename-submit");
    let change = Change::Username {
        username: "marina".into(),
        discriminator: "4821".into(),
        password: Secret::new("segredo".to_owned()),
        code: String::new(),
        ticket: String::new(),
    };
    assert_eq!(rt.state.settings.form.sent(), std::slice::from_ref(&change));
    answer(&mut rt, &change, Err(NetError::Unreachable("x".into())));
    assert!(rt.find("rename-submit").is_some(), "stays open");
    press(&mut rt, "rename-submit");
    answer(&mut rt, &change, Ok(()));
    assert!(rt.find("rename-submit").is_none());
}

#[test]
fn a_community_profile_overrides_or_hides_what_is_global() {
    let mut rt = scene("settings-profile-community", TALL);
    let profile: Profile = serde_json::from_value(serde_json::json!({
        "user": { "id": "1", "username": "marina" },
        "guild_member": { "avatar": "ava-there", "profile_flags": 0 },
        "guild_member_profile": { "pronouns": "elu", "bio": "Só aqui" },
    }))
    .unwrap();
    rt.update(|s, _| s.on_member_profile("10", Ok(profile)));
    settle(&mut rt);
    assert!(rt.find("save").is_none());
    assert_eq!(rt.state.settings.form.member.pronouns.words(), "elu");
    assert!(rt.find("change-avatar").is_some(), "it has its own");

    press(&mut rt, "avatar-Unset");
    assert!(rt.find("change-avatar").is_none());
    let change = Change::Member {
        community: "10".into(),
        edit: Box::new(MemberEdit {
            avatar: Some(String::new()),
            flags: Some(AVATAR_UNSET),
            ..MemberEdit::default()
        }),
    };
    assert_eq!(save(&mut rt), std::slice::from_ref(&change));
    answer(&mut rt, &change, Ok(()));
    assert!(rt.find("save").is_none());
}

#[test]
fn a_chosen_image_is_checked_and_goes_as_data() {
    let dir = std::env::temp_dir().join(format!("fluxer-red-picture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut rt = scene("settings-profile", TALL);
    let cache = ImageCache::new(std::sync::Arc::new(|| {}));
    let slot = Slot {
        community: None,
        banner: false,
    };

    let text = dir.join("notes.txt");
    std::fs::write(&text, "not an image").unwrap();
    let refused = Upload::read(&text, &cache);
    assert!(matches!(refused, Err(Refused::NotAnImage)));
    assert!(matches!(
        Upload::read(&dir, &cache),
        Err(Refused::Unreadable)
    ));
    rt.update(|s, _| s.on_picture_chosen(slot.clone(), refused));
    settle(&mut rt);
    assert!(rt.find("trouble").is_some());

    let image = dir.join("face.png");
    std::fs::write(&image, b"\x89PNG\r\n\x1a\nrest").unwrap();
    let upload = Upload::read(&image, &cache);
    rt.update(|s, _| s.on_picture_chosen(slot, upload));
    settle(&mut rt);
    let avatar = sent_edit(&mut rt).avatar.unwrap();
    assert!(avatar.starts_with("data:image/png;base64,"), "{avatar}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn counts_the_biography() {
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "bio");
    rt.key(KeyEvent::from(Key::End));
    write(&mut rt, "!");
    let edit = sent_edit(&mut rt);
    assert!(edit.bio.unwrap().ends_with('!'));
}

#[test]
fn escape_closes_a_profile_dialog_before_the_settings() {
    for (opener, inside) in [
        ("change-username", "rename-submit"),
        ("edit-local-time", "zone-done"),
    ] {
        let mut rt = scene("settings-profile", TALL);
        press(&mut rt, opener);
        assert!(rt.find(inside).is_some());
        rt.key(KeyEvent::from(Key::Escape));
        settle(&mut rt);
        assert!(rt.find(inside).is_none(), "{inside}");
        assert_eq!(
            rt.state.settings.open,
            Some(super::super::Tab::Profile),
            "{opener}"
        );
    }
}

#[test]
fn the_tools_of_a_field_sit_within_its_row() {
    let rt = scene("settings-profile", TALL);
    let at = |key: &str| rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
    let ((hex_x, hex_y), (swatch_x, swatch_y)) = (at("accent-hex"), at("accent-swatch"));
    assert!((hex_y - swatch_y).abs() < 2. && swatch_x > hex_x);
    let (bio, emoji, left) = (at("bio"), at("bio-emoji"), at("bio-left"));
    assert!(emoji.0 > bio.0 && left.1 > emoji.1);
    assert!((emoji.0 - left.0).abs() < 4., "{emoji:?} {left:?}");
}

#[test]
fn an_emoji_goes_into_the_biography() {
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "bio-emoji");
    press(&mut rt, "emoji-search");
    write(&mut rt, "grinning");
    press(&mut rt, "emoji-😀");
    assert!(rt.find("emoji-search").is_none());
    let bio = sent_edit(&mut rt).bio.unwrap();
    assert!(bio.contains('😀'), "{bio}");
}

/// The community profile of an account whose plan grants nothing.
fn locked() -> Runtime<State> {
    let mut rt = scene("settings-profile-community", TALL);
    rt.update(|s, _| s.plans = Some(Plans::default()));
    settle(&mut rt);
    rt
}

#[test]
fn without_a_plan_the_community_banner_color_and_biography_are_locked() {
    let mut rt = locked();
    assert!(rt.find("plan-notice").is_some());
    assert!(rt.find("banner-notice").is_some());
    assert!(rt.find("use-global-profile").is_none(), "nothing to drop");
    press(&mut rt, "accent-swatch");
    assert!(rt.find("color-done").is_none());
    press(&mut rt, "bio");
    write(&mut rt, "nova");
    press(&mut rt, "banner-Custom");
    assert!(rt.find("save").is_none());

    // The global profile keeps its color and biography.
    rt.update(|s, _| s.choose_profile(None));
    settle(&mut rt);
    assert!(rt.find("plan-notice").is_none());
    press(&mut rt, "accent-swatch");
    assert!(rt.find("color-done").is_some());
}

#[test]
fn use_global_profile_drops_what_an_old_plan_left() {
    let mut rt = locked();
    let look: Profile = serde_json::from_str(
        r#"{"user":{"id":"1","username":"marina"},
            "guild_member":{"profile_flags":1},
            "guild_member_profile":{"bio":"antiga","accent_color":255,"banner":"b"}}"#,
    )
    .unwrap();
    rt.update(|s, _| s.on_member_profile("10", Ok(look)));
    settle(&mut rt);
    press(&mut rt, "use-global-profile");
    let sent = rt.state.settings.form.sent().to_vec();
    let [change @ Change::Member { community, edit }] = &sent[..] else {
        panic!("{sent:?}");
    };
    assert_eq!(community, "10");
    assert_eq!(
        **edit,
        MemberEdit {
            bio: Some(String::new()),
            accent: Some(None),
            banner: Some(String::new()),
            flags: Some(AVATAR_UNSET),
            ..MemberEdit::default()
        }
    );
    answer(&mut rt, change, Ok(()));
    assert!(rt.find("use-global-profile").is_none());
    assert!(rt.find("save").is_none());
}

#[test]
fn a_time_zone_set_again_says_who_sees_it() {
    let mut global = Global::default();
    global.timezone_flags.sync(2);
    global.timezone.now = "America/Sao_Paulo".into();
    let edit = global.edit();
    assert_eq!(edit.timezone_flags, Some(2));
}

#[test]
fn a_custom_image_not_chosen_keeps_the_picture_hidden() {
    let mut look = Editor::default();
    look.avatar.mode.sync(Mode::Unset);
    look.avatar.set(Mode::Custom);
    look.banner.mode.sync(Mode::Custom);
    look.banner.set(Mode::Inherit);
    assert_eq!(member_edit(&look).flags, Some(AVATAR_UNSET));
}

#[test]
fn the_biography_limit_counts_an_emoji_twice() {
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "bio");
    rt.update(|s, _| s.settings.form.global.look.bio.edit = TextEdit::new("a".repeat(319)));
    settle(&mut rt);
    press(&mut rt, "bio-emoji");
    press(&mut rt, "emoji-search");
    write(&mut rt, "grinning");
    press(&mut rt, "emoji-😀");
    assert!(rt.find("trouble").is_some());
    assert_eq!(rt.state.settings.form.global.look.bio.edit.text.len(), 319);
}

#[test]
fn an_account_without_a_password_confirms_with_a_code_by_email() {
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "change-username");
    rt.update(|s, _| s.on_email_code(Ok("bilhete".into())));
    settle(&mut rt);
    press(&mut rt, "rename-code");
    write(&mut rt, "123456");
    press(&mut rt, "rename-submit");
    let change = Change::Username {
        username: "marina".into(),
        discriminator: "4821".into(),
        password: Secret::new(String::new()),
        code: "123456".into(),
        ticket: "bilhete".into(),
    };
    assert_eq!(rt.state.settings.form.sent(), std::slice::from_ref(&change));
}

#[test]
fn an_animated_avatar_needs_a_plan_that_grants_it() {
    // A GIF with two frames of one pixel.
    const GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff\
        \x21\xf9\x04\x00\x0a\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x44\x01\x00\
        \x21\xf9\x04\x00\x0a\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x4c\x01\x00\x3b";
    let dir = std::env::temp_dir().join(format!("fluxer-red-gif-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("moving.gif");
    std::fs::write(&path, GIF).unwrap();
    let upload = Upload::read(&path, &ImageCache::new(std::sync::Arc::new(|| {})));
    std::fs::remove_dir_all(dir).unwrap();
    assert!(upload.as_ref().is_ok_and(Upload::animated));
    let mut rt = scene("settings-profile", TALL);
    rt.update(|s, _| {
        s.plans = Some(Plans::default());
        let slot = Slot {
            community: None,
            banner: false,
        };
        s.on_picture_chosen(slot, upload);
    });
    settle(&mut rt);
    assert!(rt.find("trouble").is_some());
    assert!(!rt.state.settings.form.global.look.avatar.changed());
}

#[test]
fn a_still_image_is_cropped_before_it_goes_into_the_profile() {
    let dir = std::env::temp_dir().join(format!("fluxer-red-crop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("wide.png");
    let rgba = vec![255; 800 * 400 * 4];
    std::fs::write(&path, rune::encode_png_rgba8(800, 400, &rgba).unwrap()).unwrap();
    let cache = ImageCache::new(std::sync::Arc::new(|| {}));
    let slot = Slot {
        community: None,
        banner: false,
    };
    let mut rt = scene("settings-profile", TALL);
    let choose = |rt: &mut Runtime<State>| {
        let upload = Upload::read(&path, &cache);
        rt.update(|s, _| s.on_picture_chosen(slot.clone(), upload));
        settle(rt);
        assert!(rt.find("crop-stage").is_some());
    };

    choose(&mut rt);
    assert!(rt.find("crop-skip").is_none(), "a square is wanted");
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt);
    assert!(rt.find("crop-stage").is_none());
    assert!(!rt.state.settings.form.global.look.avatar.changed());

    choose(&mut rt);
    press(&mut rt, "crop-rotate");
    press(&mut rt, "crop-reset");
    press(&mut rt, "crop-save");
    assert!(rt.find("crop-stage").is_none());
    let avatar = sent_edit(&mut rt).avatar.unwrap();
    assert!(avatar.starts_with("data:image/png;base64,"), "{avatar}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reset_drops_the_preview_of_the_badge_choice_it_discards() {
    let mut rt = scene("settings-profile-badges", TALL);
    press(&mut rt, "badge-visionary");
    let choice = rt.state.settings.form.global.badges.now.clone();
    assert!(!rt.state.stale_badges(&choice));
    press(&mut rt, "reset");
    assert!(matches!(&rt.state.settings.form.badges, Some(Ok(badges)) if badges.shown.is_empty()));
    assert!(
        rt.state.stale_badges(&choice),
        "a late answer is for the old choice"
    );
}

#[test]
fn the_picker_keeps_the_hue_of_a_gray_and_opens_on_the_inherited_color() {
    let mut rt = scene("settings-profile", TALL);
    rt.update(|s, _| {
        s.settings.form.global.look.set_accent(Some(0x808080));
        s.settings.form.scope = Some("10".into());
    });
    settle(&mut rt);
    assert_eq!(rt.state.settings.form.shown_accent(), 0x808080);
    press(&mut rt, "accent-swatch");
    press(&mut rt, "hue");
    rt.key(KeyEvent::from(Key::Right));
    settle(&mut rt);
    let first = rt.state.settings.form.picker.unwrap();
    rt.key(KeyEvent::from(Key::Right));
    settle(&mut rt);
    let second = rt.state.settings.form.picker.unwrap();
    assert!(second.h > first.h && first.h > 0., "{first:?} {second:?}");
}

#[test]
fn an_animation_too_large_to_hold_is_not_taken_for_a_still() {
    // Six one-pixel frames on a 4000 by 4000 canvas.
    let mut gif = b"GIF89a\xa0\x0f\xa0\x0f\x80\0\0\0\0\0\xff\xff\xff".to_vec();
    for _ in 0..6 {
        gif.extend_from_slice(b",\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0");
    }
    gif.push(b';');
    let folder = std::env::temp_dir().join(format!("fluxer-red-large-gif-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("large.gif");
    std::fs::write(&path, gif).unwrap();
    let upload = Upload::read(&path, &ImageCache::new(Arc::new(|| {}))).unwrap();
    std::fs::remove_dir_all(folder).unwrap();
    assert!(upload.animated());
}

#[test]
fn the_community_preview_shows_only_what_the_member_wrote() {
    let mut rt = scene("settings-profile-badges", TALL);
    assert!(rt.find("profile-bio").is_some());
    assert!(rt.find("preview-time").is_some());
    rt.update(|s, _| s.choose_profile(Some("10".into())));
    settle(&mut rt);
    assert!(rt.find("profile-bio").is_none(), "not the global one");
    assert!(rt.find("preview-time").is_none());
    assert!(rt.find("profile-roles").is_none());
}

#[test]
fn a_hidden_badge_has_no_variants() {
    let mut rt = scene("settings-profile-badges", TALL);
    assert!(
        rt.find("badge-note-visionary").is_none(),
        "instance unknown"
    );
    rt.update(|s, _| s.plans = Some(Plans::default()));
    settle(&mut rt);
    assert!(rt.find("badge-note-visionary").is_some());
    assert!(rt.find("badge-mask").is_some());
    press(&mut rt, "badge-visionary");
    assert!(rt.find("badge-mask").is_none());
    assert!(rt.find("badge-date").is_none());
    assert!(rt.find("badge-note-visionary").is_some());
}
