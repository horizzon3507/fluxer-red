use super::*;
use crate::members_page::tests::{click, scene};

#[test]
fn moderation_capabilities_respect_hierarchy_mfa_and_admin() {
    let rt = scene();
    let (c, me, member) = member_context(&rt.state, "2").unwrap();
    let mut c = c.clone();
    let mut target = member.clone();
    let all =
        |caps: Capabilities| caps.nickname && caps.timeout && caps.kick && caps.ban && caps.roles;
    assert!(all(capabilities(&c, me, &target)));

    c.owner = "3".into();
    c.account_roles = vec!["91".into()];
    assert!(!capabilities(&c, me, &target).kick);
    target.role_ids = vec!["90".into()];
    assert!(!capabilities(&c, me, &target).nickname);
    target.role_ids = vec!["92".into()];
    assert!(all(capabilities(&c, me, &target)));
    assert!(!can_manage_role(&c, me, &c.roles[1]));
    assert!(can_manage_role(&c, me, &c.roles[2]));
    c.roles[2].managed = true;
    assert!(!can_manage_role(&c, me, &c.roles[2]));
    c.roles[2].permissions = ADMINISTRATOR;
    assert!(!capabilities(&c, me, &target).timeout);
    assert!(capabilities(&c, me, &target).ban);

    c.account_roles = vec!["90".into()];
    c.roles[2].permissions = 0;
    assert!(all(capabilities(&c, me, &target)));
    c.can_manage_roles = false;
    c.can_moderate_members = false;
    c.can_kick_members = false;
    c.can_ban_members = false;
    let caps = capabilities(&c, me, &target);
    assert!(caps.nickname && caps.roles && !caps.timeout && !caps.kick && !caps.ban);
    target.role_ids.clear();
    assert!(!capabilities(&c, me, &target).roles);
    target.user_id.clone_from(&c.owner);
    assert!(!capabilities(&c, me, &target).nickname);

    let (_, _, own) = member_context(&rt.state, me).unwrap();
    assert!(capabilities(&c, me, own).nickname);
    let until = Timestamp::from_second(Timestamp::now().as_second() + 60).unwrap();
    c.member_timeouts.insert(me.to_owned(), until.to_string());
    assert!(!capabilities(&c, me, own).nickname);
    c.member_timeouts
        .insert(me.to_owned(), Timestamp::UNIX_EPOCH.to_string());
    assert!(capabilities(&c, me, own).nickname);
}

#[test]
fn custom_ban_duration_clamps_and_rejects_non_numeric_input() {
    assert_eq!(custom_duration(""), None);
    assert_eq!(custom_duration("1d"), None);
    assert_eq!(custom_duration("1"), Some(60));
    assert_eq!(custom_duration("100"), Some(100));
    assert_eq!(
        custom_duration("99999999999999999999999"),
        Some(2 * 365 * DAY)
    );
}

#[test]
fn roles_submenu_stays_open_and_updates_role_assignments() {
    let mut rt = scene();
    click(&mut rt, "member-actions-2");
    click(&mut rt, "members-action-roles");
    assert!(rt.state.members_page.moderation.roles_open);
    for assigned in [true, false] {
        click(&mut rt, "members-moderation-role-90");
        let (_, _, member) = member_context(&rt.state, "2").unwrap();
        assert_eq!(member.role_ids.iter().any(|id| id == "90"), assigned);
        assert!(rt.state.members_page.moderation.roles_open);
    }
}

#[test]
fn roles_submenu_disables_managed_roles_for_the_owner() {
    let mut rt = scene();
    rt.update(|s, _| {
        let Session::SignedIn {
            link: crate::session::Link::Live(d),
            ..
        } = &mut s.session
        else {
            unreachable!();
        };
        d.communities[0].roles[0].managed = true;
    });
    rt.frame(0.);
    click(&mut rt, "member-actions-2");
    click(&mut rt, "members-action-roles");
    click(&mut rt, "members-moderation-role-90");
    let (_, _, member) = member_context(&rt.state, "2").unwrap();
    assert!(!member.role_ids.iter().any(|id| id == "90"));
    assert!(rt.state.members_page.moderation.form.is_none());
    assert!(rt.state.members_page.moderation.roles_open);
}

#[test]
fn moderation_failure_keeps_form_and_reenables_submit() {
    let mut rt = scene();
    click(&mut rt, "member-actions-2");
    click(&mut rt, "members-action-nick");
    let request = Arc::new(());
    rt.update(|s, tx| {
        s.moderation_form().pending = Some((
            request.clone(),
            MemberModeration::UpdateMemberNickname {
                own: false,
                nick: Some("Alias".into()),
            },
        ));
        s.receive_member_moderation(&Arc::new(()), Ok(()), tx);
        assert!(s.moderation_form().pending.is_some());
        s.receive_member_moderation(
            &request,
            Err(NetError::Api {
                status: 403,
                code: String::new(),
                retry_after: None,
            }),
            tx,
        );
        assert!(s.moderation_form().pending.is_none());
    });
    rt.frame(0.);
    assert!(rt.find("members-moderation-error").is_some());
    click(&mut rt, "members-moderation-submit");
    assert!(rt.state.members_page.moderation.form.is_none());
}
