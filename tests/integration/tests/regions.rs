//! Regions and districts through the real canister (#315): the node rebuild runs
//! in the canister's SQLite, a region groups locations across companies, takes
//! oversee grants only, and its overseer compares its locations.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::directives_api::*;
use organization::groups_api::*;
use organization::reviews_api::*;

use integration_tests::{call_query as query, call_update as update};

#[test]
fn a_region_groups_locations_and_its_overseer_compares_them() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let lan = user("lan");
    update::<ApiResult<u64>>(
        &pic,
        id,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let company = |name: &str| {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "create_legal_entity",
            (NewLegalEntity {
                name: name.into(),
                entity_type: EntityTypeKey::Company,
                tax_id: None,
                fiscal_year_start_month: 1,
                basis: BasisKey::Accrual,
                time_zone: "America/Chicago".into(),
            },),
        )
        .unwrap()
    };
    let (a, b) = (company("Company A"), company("Company B"));
    let unit = |co: u64, name: &str| {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "create_unit",
            (NewUnit {
                legal_entity_id: co,
                kind: NodeKindKey::Location,
                name: name.into(),
                time_zone: "America/Chicago".into(),
                address: None,
            },),
        )
        .unwrap()
    };
    let (bellevue, redmond, tacoma) = (unit(a, "Bellevue"), unit(a, "Redmond"), unit(b, "Tacoma"));
    let north = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_group",
        (NodeKindKey::Region, "Region North".to_string(), None::<u64>),
    )
    .unwrap();
    for u in [bellevue, redmond, tacoma] {
        update::<ApiResult<()>>(&pic, id, owner, "set_group_member", (u, Some(north))).unwrap();
    }
    let grant = |role: RoleKey, mode: AccessMode| {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "grant_access",
            (GrantRequest {
                custom_role_id: None,
                principal: lan,
                role,
                node_id: north,
                mode,
                valid_from_ns: None,
                valid_to_ns: None,
            },),
        )
    };
    assert!(grant(RoleKey::Accountant, AccessMode::Operate).is_err());
    grant(RoleKey::FinanceController, AccessMode::Oversee).unwrap();

    let c: ComparisonView =
        query::<ApiResult<_>>(&pic, id, lan, "compare_group", (Some(north),)).unwrap();
    let names: Vec<&str> = c.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["Bellevue", "Redmond", "Tacoma"]);
    assert_eq!(c.companies, 2);
    assert_eq!(c.overseers.len(), 1);

    // She sees the region but can't shape it, and the region is in the tree.
    let groups: Vec<GroupView> = query::<ApiResult<_>>(&pic, id, lan, "groups", ()).unwrap();
    assert_eq!(groups.len(), 1);
    assert!(groups[0].can_compare);
    assert!(
        update::<ApiResult<()>>(&pic, id, lan, "set_group_member", (tacoma, None::<u64>)).is_err()
    );
    let nodes: Vec<NodeView> = query::<ApiResult<_>>(&pic, id, owner, "list_nodes", ()).unwrap();
    let region = nodes.iter().find(|n| n.id == north).unwrap();
    assert_eq!(region.kind, NodeKindKey::Region);
    assert_eq!(region.legal_entity_id, None);

    // Lan sends Redmond's manager a directive; it reaches only people under her.
    let huy = user("huy");
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: huy,
            role: RoleKey::LocationManager,
            node_id: redmond,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    let to: Vec<DirectiveRecipientView> =
        query::<ApiResult<_>>(&pic, id, lan, "directive_recipients", ()).unwrap();
    assert!(
        to.iter()
            .any(|r| r.principal == huy.to_text() && r.node_id == redmond),
        "{to:?}"
    );
    let d = update::<ApiResult<u64>>(
        &pic,
        id,
        lan,
        "send_directive",
        (NewDirectiveRequest {
            kind: DirectiveKind::Directive,
            recipient: huy.to_text(),
            node_id: redmond,
            record: None,
            text: "Share next month's schedule".into(),
            due_date: "2099-12-18".into(),
        },),
    )
    .unwrap();
    let mine: Vec<DirectiveView> = query::<ApiResult<_>>(&pic, id, huy, "directives", ()).unwrap();
    assert_eq!(mine.len(), 1);
    assert!(mine[0].can_answer);
    update::<ApiResult<()>>(&pic, id, huy, "answer_directive", (d, "Done".to_string())).unwrap();
    update::<ApiResult<()>>(&pic, id, lan, "close_directive", (d,)).unwrap();

    // Reviews open on the hourly timer; the owner's checklist is readable.
    pic.advance_time(std::time::Duration::from_secs(3_700));
    for _ in 0..5 {
        pic.tick();
    }
    let t: ReviewTemplateView =
        query::<ApiResult<_>>(&pic, id, owner, "review_template", ()).unwrap();
    assert_eq!(t.frequency, ReviewFrequency::Monthly);
    let list: Vec<ReviewSummaryView> =
        query::<ApiResult<_>>(&pic, id, lan, "reviews", (None::<String>,)).unwrap();
    assert_eq!(list.len(), 3, "one per location in her region");
}
