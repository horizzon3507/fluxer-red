use fluxer_red_net::{Change, MemberEdit, NetError, Notice, Own, ProfileEdit};
use rune::{Env, Key, Runtime};

use super::*;
use crate::{app::spec, session::Session};

pub(super) fn scene(name: &str, size: (f32, f32)) -> Runtime<State> {
    let mut state = State::new();
    let scenes = spec().scenes;
    scenes.iter().find(|(n, _)| *n == name).unwrap().1(&mut state);
    let mut rt = Runtime::new(state, spec().view, size, Env::new(true, 2.0));
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

pub(super) fn settle(rt: &mut Runtime<State>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

pub(super) fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn desktop_search_finds_the_section_for_an_option_and_resets_on_close() {
    let mut rt = scene("settings-profile", (1080., 720.));
    assert!(rt.find("settings-preview").is_some());
    let [_, _, width, _] = rt.presented("settings-sidebar").unwrap().0;
    assert!((width - 259.2).abs() < 1.);
    press(&mut rt, "settings-search");
    write(&mut rt, "Apelido");
    assert!(rt.find("settings-tabs-0").is_none());
    assert!(rt.find("settings-tabs-3").is_none());
    press(&mut rt, "settings-tabs-2");
    assert_eq!(rt.state.settings.open, Some(Tab::Profile));
    press(&mut rt, "settings-close");
    assert!(rt.state.settings.search.text.is_empty());
    assert!(rt.state.settings.open.is_none());
}

#[test]
fn seven_settings_tabs_are_visible_and_reachable_at_360_points() {
    let mut rt = scene("settings-chat", (360., 720.));
    for i in 0..Tab::ALL.len() {
        let key = format!("settings-tabs-{i}");
        let ([x, _, w, _], _) = rt.presented(&key).unwrap();
        assert!(x >= 0. && x + w <= 360., "{key}: {x}..{}", x + w);
        press(&mut rt, &key);
        assert_eq!(rt.state.settings.open, Some(Tab::ALL[i]));
    }
}

#[test]
fn both_settings_tabs_are_searchable_and_change_the_preferences() {
    let mut rt = scene("settings-chat", (1440., 900.));
    press(&mut rt, "settings-search");
    write(&mut rt, "spoiler");
    assert!(rt.find("settings-tabs-5").is_some());
    assert!(rt.find("settings-tabs-6").is_none());
    press(&mut rt, "inline-embed-media");
    assert!(!rt.state.prefs.now.inline_embed_media);

    let mut rt = scene("settings-a11y", (1440., 900.));
    press(&mut rt, "settings-search");
    write(&mut rt, "saturação");
    assert!(rt.find("settings-tabs-5").is_none());
    assert!(rt.find("settings-tabs-6").is_some());
    press(&mut rt, "always-underline-links");
    assert!(rt.state.prefs.now.always_underline_links);
}

#[test]
fn desktop_settings_sections_scroll_and_collapse() {
    let mut rt = scene("settings-a11y", (1440., 900.));
    let old_y = rt.presented("a11y-speech").unwrap().0[1];
    press(&mut rt, "settings-nav-a11y-speech");
    assert_eq!(rt.state.settings.section, Some("a11y-speech"));
    assert!(rt.presented("a11y-speech").unwrap().0[1] < old_y);
    press(&mut rt, "settings-tabs-6");
    assert!(rt.find("settings-nav-a11y-speech").is_none());
    press(&mut rt, "settings-tabs-5");
    assert_eq!(rt.state.settings.section, None);
    assert!(rt.find("settings-nav-chat-input").is_some());
}

#[test]
fn speech_sample_uses_selected_speed_and_reports_failure() {
    let mut rt = scene("settings-a11y", (1440., 900.));
    let driver = rune::FakeSpeech::new();
    rt.state.settings.speech = Some(rune::Speech::fake(&driver));
    rt.state.prefs.now.tts_rate = crate::prefs::TtsRate::OneAndHalf;
    press(&mut rt, "settings-nav-a11y-speech");
    press(&mut rt, "tts-sample");
    let sample = driver.spoken().pop().unwrap();
    assert_eq!(sample.options.language_tag(), Some("pt-BR"));
    assert_eq!(sample.options.rate_value(), 1.5);
    assert!(driver.fail_active(rune::SpeechError::Unavailable("offline".into())));
    let mut tx = Tx::default();
    assert!(rt.state.settings.poll_sample(&mut tx));
    assert!(rt.state.settings.tts_failed);
    assert!(rt.state.settings.tts_active.is_none());
    assert!(!rt.state.settings.poll_sample(&mut tx));
}

#[test]
fn profile_type_edits_the_community_profile_in_place() {
    let mut rt = scene("settings-profile", (1440., 900.));
    assert_eq!(rt.presented("profile-type-trigger").unwrap().0[3], 44.);
    for key in ["profile-handle", "profile-status", "profile-meta"] {
        assert!(rt.find(key).is_some(), "{key}");
    }
    assert!(rt.find("profile-dm").is_none());
    assert!(rt.find("profile-edit").is_none());
    press(&mut rt, "profile-type-trigger");
    press(&mut rt, "profile-type-option-10");
    assert_eq!(rt.state.settings.open, Some(Tab::Profile));
    assert!(rt.find("nick").is_some());
    assert!(rt.find("profile-scope-note").is_some());
    for gone in [
        "display-name",
        "change-username",
        "edit-local-time",
        "badges",
    ] {
        assert!(rt.find(gone).is_none(), "{gone}");
    }
}

#[test]
fn compact_navigation_reaches_all_sections_without_horizontal_scrolling() {
    let mut rt = scene("settings-profile", (360., 480.));
    assert!(rt.find("settings-sidebar").is_none());
    for (i, tab) in Tab::ALL.into_iter().enumerate() {
        press(&mut rt, &format!("settings-tabs-{i}"));
        assert_eq!(rt.state.settings.open, Some(tab));
    }
}

#[test]
fn sign_out_is_reachable_in_both_layouts() {
    for size in [(360., 480.), (1080., 720.)] {
        let mut rt = scene("settings-profile", size);
        press(&mut rt, "sign-out");
        assert!(matches!(rt.state.session, Session::SignedOut { .. }));
        assert!(rt.state.settings.open.is_none());
    }
}

#[test]
fn every_choice_applies_from_the_window() {
    let mut rt = scene("chat", (1080.0, 720.0));
    press(&mut rt, BUTTON);
    assert_eq!(rt.state.settings.open, Some(Tab::Look));
    press(&mut rt, "open-themes");
    assert_eq!(rt.state.settings.open, Some(Tab::Themes));
    press(&mut rt, "theme-1");
    press(&mut rt, "settings-tabs-0");
    rt.update(|_, tx| tx.scroll_to_instant("settings-scroll-Look", 0.0, 500.0));
    settle(&mut rt);
    press(&mut rt, "font-2");
    press(&mut rt, "density-1");
    let prefs = rt.state.prefs.now;
    assert_eq!(prefs.theme, Theme::Light);
    assert_eq!(prefs.font, FontSize::Large);
    assert_eq!(prefs.density, Density::Compact);
    press(&mut rt, "settings-tabs-1");
    press(&mut rt, "preview");
    press(&mut rt, "notify");
    assert!(!rt.state.prefs.now.preview && !rt.state.prefs.now.notify);
    assert!(rt.find("preview").is_none());
    rt.key(KeyEvent::from(Key::Escape));
    settle(&mut rt);
    assert_eq!(rt.state.settings.open, None);
}

#[test]
fn a_new_look_draws_the_messages_already_on_the_screen_again() {
    let mut rt = scene("chat", (1080.0, 720.0));
    let height = |rt: &Runtime<State>| rt.presented("2").unwrap().0[3];
    let before = height(&rt);
    rt.update(|s, tx| s.change_prefs(|p| p.density = Density::Compact, tx));
    settle(&mut rt);
    let compact = height(&rt);
    assert!(compact < before, "{compact} {before}");
    rt.update(|s, tx| s.change_prefs(|p| p.font = FontSize::Huge, tx));
    settle(&mut rt);
    assert!(height(&rt) > compact);
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt);
}

#[test]
fn appearance_sliders_and_switches_apply_from_the_window() {
    let mut rt = scene("chat", (1080.0, 720.0));
    press(&mut rt, BUTTON);
    assert_eq!(rt.state.settings.open, Some(Tab::Look));

    press(&mut rt, "system-font");
    assert!(rt.state.prefs.now.system_font);

    rt.update(|_, tx| tx.scroll_to_instant("settings-scroll-Look", 0.0, 500.0));
    settle(&mut rt);
    press(&mut rt, "density-1");
    assert_eq!(rt.state.prefs.now.density, Density::Compact);
    assert!(rt.find("hide-avatars").is_some());
    press(&mut rt, "hide-avatars");
    assert!(rt.state.prefs.now.show_compact_avatars);

    rt.update(|_, tx| tx.focus("group-spacing", true));
    settle(&mut rt);
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.prefs.now.group_spacing_compact, 4);
    assert!(rt.state.settings.group_spacing.is_none());

    rt.update(|_, tx| tx.focus("app-zoom", true));
    settle(&mut rt);
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.prefs.now.zoom, 110);
    assert!(rt.state.settings.zoom.is_none());
    assert!((rt.zoom() - 1.1).abs() < 0.001, "zoom {}", rt.zoom());
}

#[test]
fn zoom_pointer_drag_scales_the_window_only_on_release() {
    let mut rt = scene("settings", (1080.0, 720.0));
    let (x, y) = rt.find("app-zoom").expect("app-zoom is drawn");
    rt.pointer_down(x, y);
    rt.pointer_move(x + 24.0, y);
    settle(&mut rt);
    assert!(rt.state.settings.zoom.is_some());
    assert_eq!(rt.zoom(), 1.0, "the moving slider must not move itself");
    rt.pointer_up(x + 24.0, y);
    settle(&mut rt);
    assert!(rt.state.settings.zoom.is_none());
    assert_ne!(rt.zoom(), 1.0);
}

#[test]
fn spacing_zoom_and_compact_avatars_change_the_messages() {
    let mut rt = scene("chat", (1080.0, 720.0));
    let height = |rt: &Runtime<State>| rt.presented("3").unwrap().0[3];
    let before = height(&rt);
    rt.update(|s, tx| s.change_prefs(|p| p.group_spacing_cozy = 0, tx));
    settle(&mut rt);
    let tighter = height(&rt);
    assert!(tighter < before, "{tighter} {before}");

    rt.update(|s, tx| s.change_prefs(|p| p.zoom = 150, tx));
    settle(&mut rt);
    assert_eq!(rt.zoom(), 1.5);

    rt.update(|s, tx| {
        s.change_prefs(
            |p| {
                p.density = Density::Compact;
                p.zoom = 100;
            },
            tx,
        )
    });
    settle(&mut rt);
    assert!(
        rt.find("profile-avatar-3").is_none(),
        "compact hides avatars by default"
    );
    assert!(
        rt.find("profile-author-3").is_some(),
        "the hidden avatar keeps its profile anchor"
    );
    press(&mut rt, "author");
    assert!(rt.find("profile-body").is_some());
    rt.update(|s, _| s.close_profile());
    rt.update(|s, tx| s.change_prefs(|p| p.show_compact_avatars = true, tx));
    settle(&mut rt);
    let avatar = rt.presented("profile-avatar-3").unwrap().0;
    assert!(
        (avatar[2] - 16.0).abs() < 0.1,
        "compact avatar size {avatar:?}"
    );
}

#[test]
fn the_window_fits_the_smallest_app() {
    for name in [
        "settings",
        "settings-themes",
        "settings-notices",
        "settings-profile",
        "settings-community",
        "settings-profile-community",
        "settings-profile-badges",
    ] {
        let rt = scene(name, (360.0, 480.0));
        let ([x, y, w, h], _) = rt.presented("settings-panel").unwrap();
        assert!(
            x >= 0.0 && y >= 0.0 && x + w <= 360.0 && y + h <= 480.0,
            "{name}: {x} {y} {w} {h}"
        );
    }
}

pub(super) fn write(rt: &mut Runtime<State>, words: &str) {
    rt.paste(words);
    settle(rt);
}

pub(super) fn save(rt: &mut Runtime<State>) -> Vec<Change> {
    press(rt, "save");
    rt.state.settings.form.sent().to_vec()
}

pub(super) fn answer(rt: &mut Runtime<State>, change: &Change, result: Result<(), NetError>) {
    rt.update(|s, _| s.on_changed(change, result));
    settle(rt);
}

#[test]
fn a_status_shows_at_once_and_goes_back_if_refused() {
    let mut rt = scene("status-submenu", (1440., 900.));
    assert_eq!(rt.state.status(), Some("dnd"));
    press(&mut rt, "idle");
    assert_eq!(rt.state.status(), Some("idle"));
    let change = Change::Status {
        status: "idle".into(),
        resets_at: None,
    };
    assert_eq!(rt.state.settings.form.sent(), std::slice::from_ref(&change));
    answer(&mut rt, &change, Err(NetError::Unreachable("x".into())));
    assert_eq!(rt.state.status(), Some("dnd"));
    press(&mut rt, "account-profile");
    assert!(rt.find("footer-status-card").is_some());
}

#[test]
fn footer_menu_opens_above_the_footer_and_links_to_profile() {
    let mut rt = scene("chat", (1440., 900.));
    assert!(rt.find("footer-status-card").is_none());
    press(&mut rt, "account-profile");
    let [_, y, _, h] = rt.presented("footer-status-card").unwrap().0;
    assert!(y + h <= rt.presented("account").unwrap().0[1]);
    assert!(rt.find("copy-username").is_some());
    assert!(rt.find("copy-user-id").is_some());
    press(&mut rt, "footer-edit-profile");
    assert_eq!(rt.state.settings.open, Some(Tab::Profile));
    assert!(rt.find("footer-status-card").is_none());
    assert!(rt.find("status-0").is_none());
    assert!(rt.find("custom").is_none());
}

#[test]
fn a_duration_selection_sends_a_timed_status_and_closes_the_menus() {
    let mut rt = scene("footer-menu", (1440., 900.));
    let (x, y) = rt.find("footer-current-status").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    let (x, y) = rt.find("idle").unwrap();
    rt.pointer_move(x, y);
    settle(&mut rt);
    let before = jiff::Timestamp::now();
    press(&mut rt, "presence-for-15");
    let [
        Change::Status {
            status,
            resets_at: Some(at),
        },
    ] = rt.state.settings.form.sent()
    else {
        panic!("expected one timed status change");
    };
    assert_eq!(status, "idle");
    assert!((at.parse::<jiff::Timestamp>().unwrap() - before).as_secs() >= 900);
    assert!(rt.find("footer-duration-menu").is_none());
    assert!(rt.find("footer-presence-menu").is_none());
    assert!(rt.find("footer-status-card").is_none());
}

#[test]
fn custom_status_can_be_set_edited_and_cleared() {
    let mut rt = scene("custom-status", (1440., 900.));
    assert!(rt.find("clear-custom-status").is_none());
    press(&mut rt, "custom-status-text");
    write(&mut rt, &"😀".repeat(65));
    settle(&mut rt);
    press(&mut rt, "clear-custom-status");
    press(&mut rt, "custom-status-text");
    write(&mut rt, "Revisando");
    press(&mut rt, "save-custom-status");
    let [Change::Custom(saved)] = rt.state.settings.form.sent() else {
        panic!("expected a custom status");
    };
    assert_eq!(saved.text, "Revisando");
    assert!(saved.until.parse::<jiff::Timestamp>().is_ok());
    let first = saved.clone();
    answer(
        &mut rt,
        &Change::Custom(first.clone()),
        Err(NetError::Unreachable("x".into())),
    );
    assert!(rt.find("custom-status-panel").is_some());
    press(&mut rt, "save-custom-status");
    let sent = rt.state.settings.form.sent()[0].clone();
    answer(&mut rt, &sent, Ok(()));
    rt.update(|s, _| {
        s.on_own(Own {
            custom: first,
            ..profile::sample()
        })
    });
    press(&mut rt, "account-profile");
    press(&mut rt, "edit-custom-status");
    press(&mut rt, "custom-status-text");
    rt.key(KeyEvent::from(Key::End));
    write(&mut rt, " o projeto");
    press(&mut rt, "save-custom-status");
    assert!(
        matches!(rt.state.settings.form.sent(), [Change::Custom(status)] if status.text == "Revisando o projeto")
    );
    let sent = rt.state.settings.form.sent()[0].clone();
    answer(&mut rt, &sent, Ok(()));
    press(&mut rt, "account-profile");
    press(&mut rt, "edit-custom-status");
    press(&mut rt, "clear-custom-status");
    press(&mut rt, "save-custom-status");
    assert_eq!(
        rt.state.settings.form.sent(),
        &[Change::Custom(Default::default())]
    );
}

#[test]
fn saving_sends_only_what_changed_and_keeps_the_rest_of_it() {
    let mut rt = scene("settings-profile", (1080.0, 720.0));
    assert!(rt.find("save").is_none());
    press(&mut rt, "pronouns");
    rt.key(KeyEvent::from(Key::End));
    write(&mut rt, "/elas");
    settle(&mut rt);
    let sent = save(&mut rt);
    let change = Change::Profile(Box::new(ProfileEdit {
        pronouns: Some("ela/dela/elas".into()),
        ..ProfileEdit::default()
    }));
    assert_eq!(sent, std::slice::from_ref(&change));
    // Nothing goes twice.
    assert_eq!(save(&mut rt), std::slice::from_ref(&change));
    answer(&mut rt, &change, Ok(()));
    rt.update(|s, _| {
        let own = Own {
            pronouns: "ela/dela/elas".into(),
            name: "Marina S.".into(),
            ..profile::sample()
        };
        s.on_own(own);
    });
    settle(&mut rt);
    assert!(rt.find("save").is_none());
    let Session::SignedIn { account, .. } = &rt.state.session else {
        panic!("signed in");
    };
    assert_eq!(account.user.display_name(), "Marina S.");
}

#[test]
fn a_change_from_another_client_does_not_lose_what_is_being_written() {
    let mut rt = scene("settings-profile", (1080.0, 720.0));
    press(&mut rt, "pronouns");
    rt.key(KeyEvent::from(Key::End));
    write(&mut rt, "!");
    rt.update(|s, _| {
        let mut own = profile::sample();
        own.pronouns = "elu".into();
        own.name = "Outra".into();
        s.on_own(own);
    });
    settle(&mut rt);
    let sent = save(&mut rt);
    assert!(
        matches!(&sent[..], [Change::Profile(edit)]
            if edit.name.is_none() && edit.pronouns.as_deref() == Some("ela/dela!")),
        "{sent:?}"
    );
}

#[test]
fn a_nickname_is_for_the_chosen_community() {
    let mut rt = scene("settings-profile-community", (1080.0, 980.0));
    press(&mut rt, "nick");
    rt.key(KeyEvent::from(Key::End));
    write(&mut rt, "zinha");
    settle(&mut rt);
    let change = Change::Member {
        community: "10".into(),
        edit: Box::new(MemberEdit {
            nick: Some("Marizinha".into()),
            ..MemberEdit::default()
        }),
    };
    assert_eq!(save(&mut rt), std::slice::from_ref(&change));
    answer(&mut rt, &change, Ok(()));
    rt.update(|s, _| s.choose_profile(Some("11".into())));
    settle(&mut rt);
    assert!(rt.find("nick").is_none(), "this one doesn't allow it");
}

#[test]
fn do_not_disturb_holds_notices() {
    let mut rt = scene("settings-profile", (1080.0, 720.0));
    let notice = Notice {
        id: "1".into(),
        channel: "102".into(),
        author: "Bia".into(),
        text: "Oi".into(),
    };
    assert_eq!(rt.state.notice_words(&notice), None);
    rt.update(|s, _| {
        let mut own = profile::sample();
        own.status = "online".into();
        s.on_own(own);
    });
    assert!(rt.state.notice_words(&notice).is_some());
}

#[test]
fn a_saved_name_takes_in_what_comes_next() {
    let mut rt = scene("settings-profile", (1080.0, 720.0));
    press(&mut rt, "display-name");
    rt.key(KeyEvent::from(Key::End));
    write(&mut rt, " S. ");
    settle(&mut rt);
    let sent = save(&mut rt);
    assert!(matches!(&sent[..], [Change::Profile(edit)]
        if edit.name.as_deref() == Some("Marina S.")));
    answer(&mut rt, &sent[0], Ok(()));
    for name in ["Marina S.", "Nina"] {
        rt.update(|s, _| {
            s.on_own(Own {
                name: name.into(),
                ..profile::sample()
            });
        });
        settle(&mut rt);
    }
    press(&mut rt, "pronouns");
    rt.key(KeyEvent::from(Key::End));
    write(&mut rt, "/elas");
    settle(&mut rt);
    let sent = save(&mut rt);
    assert!(matches!(&sent[..], [Change::Profile(edit)] if edit.name.is_none()));
}

#[test]
fn the_last_status_chosen_goes_last() {
    let mut rt = scene("settings-profile", (1080.0, 2400.0));
    rt.update(|s, _| {
        s.set_status("idle", 0);
        s.set_status("online", 0);
    });
    let first = Change::Status {
        status: "idle".into(),
        resets_at: None,
    };
    assert_eq!(rt.state.settings.form.sent(), std::slice::from_ref(&first));
    rt.update(|s, _| {
        s.on_own(Own {
            status: "idle".into(),
            ..profile::sample()
        });
    });
    assert_eq!(rt.state.status(), Some("online"));
    answer(&mut rt, &first, Ok(()));
    let last = Change::Status {
        status: "online".into(),
        resets_at: None,
    };
    assert_eq!(rt.state.settings.form.sent(), std::slice::from_ref(&last));
    answer(&mut rt, &last, Ok(()));
    assert_eq!(rt.state.status(), Some("online"));
}

#[test]
fn a_status_ends_at_its_time() {
    let mut rt = scene("settings-profile", (1080.0, 720.0));
    for (until, after, now) in [
        ("2090-01-01T00:00:00Z", "idle", "dnd"),
        ("2020-01-01T00:00:00Z", "idle", "idle"),
        ("2020-01-01T00:00:00Z", "", "online"),
    ] {
        rt.update(|s, _| {
            s.on_own(Own {
                status: "dnd".into(),
                status_until: until.into(),
                status_after: after.into(),
                ..profile::sample()
            });
        });
        assert_eq!(rt.state.status(), Some(now));
    }
}

#[test]
fn control_names_and_keywords_find_their_settings_tab() {
    for (query, tab) in [
        ("Tamanho da fonte do chat", Tab::Look),
        ("Ativar notificações no computador", Tab::Notices),
        ("Nível de notificação", Tab::Community),
        ("Tema base", Tab::Themes),
        ("silenciar notificações", Tab::Community),
    ] {
        let mut rt = scene("settings-profile", (1080., 720.));
        press(&mut rt, "settings-search");
        write(&mut rt, query);
        let key = format!("settings-tabs-{}", tab as usize);
        assert!(rt.find(&key).is_some(), "{query}");
    }
}

#[test]
fn notification_click_clears_the_settings_filter() {
    let mut rt = scene("settings-profile", (1080., 720.));
    press(&mut rt, "settings-search");
    write(&mut rt, "Apelido");
    rt.update(|s, tx| s.open_notice("200", tx));
    assert!(rt.state.settings.search.text.is_empty());
}

#[test]
fn the_mention_preference_goes_to_the_server() {
    let mut rt = scene("settings-notices", (1080.0, 900.0));
    press(&mut rt, "mention-pref-6");
    assert_eq!(
        rt.state.settings.form.sent(),
        &[Change::Mention(6)],
        "the choice is sent"
    );
    rt.update(|s, _| {
        s.on_changed(&Change::Mention(6), Ok(()));
        let mut own = profile::sample();
        own.mention = 6;
        s.on_own(own);
    });
    settle(&mut rt);
    press(&mut rt, "mention-pref-6");
    assert!(
        rt.state.settings.form.sent().is_empty(),
        "already the choice"
    );
    press(&mut rt, "mention-pref-0");
    assert_eq!(rt.state.settings.form.sent(), &[Change::Mention(0)]);
}
