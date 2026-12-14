//! Saved dashboard views through the canister (#327).
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::dashboards_api::*;

#[test]
fn a_view_is_saved_opened_from_its_link_and_deleted() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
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
    let which = WhichView::Template("owner".into());
    let filter = DashboardFilterView {
        period: Some(202612),
        company_id: None,
        location_id: None,
        client_id: None,
    };
    let view = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_view",
        (NewSavedView {
            which: which.clone(),
            name: "December".into(),
            filter: filter.clone(),
            shared: true,
        },),
    )
    .unwrap();
    let list =
        query::<ApiResult<Vec<SavedViewView>>>(&pic, id, owner, "saved_views", (which.clone(),))
            .unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].mine && list[0].shared);
    let opened =
        query::<ApiResult<OpenedViewView>>(&pic, id, owner, "open_saved_view", (view,)).unwrap();
    assert_eq!(opened.view.filter, filter);
    assert_eq!(opened.view.which, which);
    update::<ApiResult<()>>(&pic, id, owner, "delete_saved_view", (view,)).unwrap();
    assert!(matches!(
        query::<ApiResult<OpenedViewView>>(&pic, id, owner, "open_saved_view", (view,)),
        Err(ApiError::NotFound(_))
    ));
}
