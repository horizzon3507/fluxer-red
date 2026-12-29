use fluxer_red_mock::Mock;
use fluxer_red_net::{Instance, MemberSearchParams, NetError, SearchableMember, Secret};

fn search(server: &Instance, token: &Secret, query: &str) -> Vec<SearchableMember> {
    server
        .search_members(
            token,
            "10",
            &MemberSearchParams {
                query: Some(query.into()),
                ..MemberSearchParams::default()
            },
        )
        .unwrap()
        .members
}

#[test]
fn nickname_and_role_changes_are_visible_in_search() {
    let mock = Mock::start();
    let token = Secret::new(mock.sign_in());
    let server = Instance::discover(mock.address()).unwrap();

    for (route, user) in [(None, "1"), (Some("3"), "3")] {
        server
            .update_member_nickname(&token, "10", route, Some("New alias"))
            .unwrap();
        let results = search(&server, &token, "new alias");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].user_id, user);
        assert_eq!(results[0].nickname.as_deref(), Some("New alias"));
        server
            .update_member_nickname(&token, "10", route, None)
            .unwrap();
        assert!(search(&server, &token, "new alias").is_empty());
    }

    server.add_member_role(&token, "10", "3", "91").unwrap();
    server.add_member_role(&token, "10", "3", "91").unwrap();
    assert_eq!(search(&server, &token, "caio")[0].role_ids, ["91"]);
    server.remove_member_role(&token, "10", "3", "91").unwrap();
    assert!(search(&server, &token, "caio")[0].role_ids.is_empty());
}

#[test]
fn role_changes_check_the_roles_rank_not_the_members_rank() {
    let mock = Mock::start();
    let token = Secret::new(mock.sign_in());
    let server = Instance::discover(mock.address()).unwrap();

    for (member, query, remaining) in [("2", "bia", &[][..]), ("1", "marina", &["90"][..])] {
        server.add_member_role(&token, "10", member, "91").unwrap();
        assert!(
            search(&server, &token, query)[0]
                .role_ids
                .iter()
                .any(|id| id == "91")
        );
        server
            .remove_member_role(&token, "10", member, "91")
            .unwrap();
        assert_eq!(search(&server, &token, query)[0].role_ids, remaining);
    }
}

#[test]
fn timeout_can_be_set_and_removed_and_departures_remove_search_results() {
    let mock = Mock::start();
    let token = Secret::new(mock.sign_in());
    let server = Instance::discover(mock.address()).unwrap();
    assert_eq!(server.member_timeout(&token, "10", "3").unwrap(), None);

    let until = "2027-01-01T00:00:00Z";
    server
        .timeout_member(&token, "10", "3", Some(until), Some("spam"))
        .unwrap();
    assert_eq!(
        server.member_timeout(&token, "10", "3").unwrap().as_deref(),
        Some(until)
    );
    assert_eq!(search(&server, &token, "caio").len(), 1);
    server
        .timeout_member(&token, "10", "3", None, Some(""))
        .unwrap();
    assert_eq!(server.member_timeout(&token, "10", "3").unwrap(), None);

    server.kick_member(&token, "10", "3").unwrap();
    assert!(search(&server, &token, "caio").is_empty());
    server
        .ban_member(&token, "10", "4", 3600, Some("spam"), 86400)
        .unwrap();
    assert!(search(&server, &token, "davi").is_empty());
    assert_eq!(search(&server, &token, "").len(), 2);
}

#[test]
fn moderation_errors_do_not_mutate_members() {
    let mock = Mock::start();
    let token = Secret::new(mock.sign_in());
    let server = Instance::discover(mock.address()).unwrap();
    for denied in [
        server.update_member_nickname(&token, "10", Some("2"), Some("denied")),
        server.add_member_role(&token, "10", "3", "90"),
        server.timeout_member(&token, "10", "1", None, None),
        server.kick_member(&token, "10", "2"),
        server.ban_member(&token, "10", "2", 0, None, 0),
    ] {
        assert!(matches!(denied, Err(NetError::Api { status: 403, .. })));
    }
    for missing in [
        server.kick_member(&token, "10", "999"),
        server.add_member_role(&token, "10", "3", "999"),
        server.ban_member(&token, "999", "3", 0, None, 0),
    ] {
        assert!(matches!(missing, Err(NetError::Api { status: 404, .. })));
    }
    let invalid = server.update_member_nickname(&token, "10", Some("3"), Some(""));
    assert!(matches!(invalid, Err(NetError::Api { status: 400, .. })));
    assert_eq!(search(&server, &token, "design")[0].user_id, "2");
    assert!(search(&server, &token, "caio")[0].role_ids.is_empty());
    assert_eq!(search(&server, &token, "").len(), 4);
}
