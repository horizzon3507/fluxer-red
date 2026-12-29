use fluxer_red_mock::Mock;
use fluxer_red_net::{Instance, MemberSearchParams, NetError, Secret};
use serde_json::json;

#[test]
fn members_search_filters_sorts_and_paginates() {
    let mock = Mock::start();
    let token = Secret::new(mock.sign_in());
    let server = Instance::discover(mock.address()).unwrap();
    let response = server
        .search_members(
            &token,
            "10",
            &MemberSearchParams {
                limit: Some(1),
                offset: Some(1),
                sort_by: Some("joinedAt".into()),
                sort_order: Some("asc".into()),
                ..MemberSearchParams::default()
            },
        )
        .unwrap();
    assert_eq!(response.guild_id, "10");
    assert_eq!(response.total_result_count, 4);
    assert_eq!(response.page_result_count, 1);
    assert!(!response.indexing);
    assert_eq!(response.members[0].user_id, "2");

    let role_and_nickname = server
        .search_members(
            &token,
            "10",
            &MemberSearchParams {
                query: Some(" DeSiGn ".into()),
                role_ids: vec!["91".into()],
                joined_at_gte: Some(1_741_953_600),
                ..MemberSearchParams::default()
            },
        )
        .unwrap();
    assert_eq!(role_and_nickname.total_result_count, 1);
    assert_eq!(
        role_and_nickname.members[0].nickname.as_deref(),
        Some("Bia (Design)")
    );

    let via_invite = server
        .search_members(
            &token,
            "10",
            &MemberSearchParams {
                joined_at_lte: Some(1_741_953_600),
                user_created_at_gte: Some(1_420_070_400),
                join_source_type: vec![1],
                source_invite_code: vec!["fluxer-pt".into()],
                ..MemberSearchParams::default()
            },
        )
        .unwrap();
    assert_eq!(via_invite.total_result_count, 1);
    assert_eq!(
        via_invite.members[0].supplemental.inviter_id.as_deref(),
        Some("2")
    );
}

#[test]
fn members_search_can_return_empty_and_checks_permissions() {
    let mock = Mock::start();
    let token = Secret::new(mock.sign_in());
    let server = Instance::discover(mock.address()).unwrap();
    let empty = server
        .search_members(
            &token,
            "10",
            &MemberSearchParams {
                user_created_at_lte: Some(1_420_070_399),
                ..MemberSearchParams::default()
            },
        )
        .unwrap();
    assert!(empty.members.is_empty());
    assert_eq!(empty.total_result_count, 0);
    assert_eq!(empty.page_result_count, 0);

    let denied = server.search_members(&token, "11", &MemberSearchParams::default());
    assert!(matches!(denied, Err(NetError::Api { status: 403, .. })));
}

#[test]
fn members_search_omits_unset_filters() {
    assert_eq!(json!(MemberSearchParams::default()), json!({}));
}
