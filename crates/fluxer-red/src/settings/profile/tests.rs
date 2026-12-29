use fluxer_red_net::{
    AVATAR_UNSET, Badge, BadgeChoice, Change, MemberEdit, NetError, Profile, ProfileEdit, Secret,
};
use rune::{Key, KeyEvent, Runtime};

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
    press(&mut rt, "accent-E06C75");
    assert_eq!(sent_edit(&mut rt).accent, Some(Some(0xE06C75)));
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "accent-hex");
    write(&mut rt, "#112233");
    assert_eq!(sent_edit(&mut rt).accent, Some(Some(0x112233)));
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "accent-E06C75");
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
    rt.update(|s, _| s.on_badges(Ok(Vec::<Badge>::new())));
    settle(&mut rt);
    assert!(rt.find("badges-retry").is_none());
}

#[test]
fn a_new_username_needs_the_password() {
    let mut rt = scene("settings-profile", TALL);
    press(&mut rt, "change-username");
    press(&mut rt, "rename-submit");
    assert!(rt.state.settings.form.sent().is_empty());
    press(&mut rt, "rename-password");
    write(&mut rt, "segredo");
    press(&mut rt, "rename-submit");
    let change = Change::Username {
        username: "marina".into(),
        discriminator: "4821".into(),
        password: Secret::new("segredo".to_owned()),
        code: String::new(),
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
    let cache = rune::image::ImageCache::new(std::sync::Arc::new(|| {}));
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
