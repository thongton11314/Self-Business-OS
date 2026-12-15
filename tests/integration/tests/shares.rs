//! Share links across the organization and files canisters (#80): a signed-in
//! visitor with no account downloads through a link; a revoked link downloads
//! nothing and the attempt is logged.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::files_api::*;
use organization::shares_api::*;

use candid::{encode_args, CandidType, Principal};
use integration_tests::{call_query as query, call_update as update};
use pocket_ic::{CanisterSettings, EnvironmentVariable, PocketIc};
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(CandidType, Deserialize, Clone, Debug)]
struct UploadStart {
    file_id: u64,
    size: u64,
    chunk_bytes: u64,
    chunks: u32,
    have: Vec<u32>,
}

#[derive(CandidType, Deserialize, Clone, Debug)]
struct DownloadStart {
    file_id: u64,
    mime: String,
    size: u64,
    chunks: u32,
    sha256: Vec<u8>,
    open_until_ns: u64,
}

struct Org {
    pic: PocketIc,
    org: Principal,
    files: Principal,
    owner: Principal,
    location: u64,
    company: u64,
}

/// Both canisters, each told the other's id the way icp-cli does it.
fn setup() -> Org {
    let pic = new_pic();
    let controller = test_controller();
    let org = pic.create_canister_with_settings(Some(controller), None);
    let files = pic.create_canister_with_settings(Some(controller), None);
    let env = vec![
        integration_tests::frontend_env(),
        EnvironmentVariable {
            name: "PUBLIC_CANISTER_ID:organization".into(),
            value: org.to_text(),
        },
        EnvironmentVariable {
            name: "PUBLIC_CANISTER_ID:files".into(),
            value: files.to_text(),
        },
    ];
    for (id, name) in [(org, "organization"), (files, "files")] {
        pic.update_canister_settings(
            id,
            Some(controller),
            CanisterSettings {
                environment_variables: Some(env.clone()),
                ..CanisterSettings::default()
            },
        )
        .unwrap();
        pic.add_cycles(id, 100_000_000_000_000);
        pic.install_canister(
            id,
            built_wasm(name),
            encode_args(()).unwrap(),
            Some(controller),
        );
        integration_tests::relax_call_limits(&pic, controller, id);
    }
    let owner = user("owner");
    update::<ApiResult<u64>>(
        &pic,
        org,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let company = update::<ApiResult<u64>>(
        &pic,
        org,
        owner,
        "create_legal_entity",
        (NewLegalEntity {
            name: "Company A".into(),
            entity_type: EntityTypeKey::Company,
            tax_id: None,
            fiscal_year_start_month: 1,
            basis: BasisKey::Accrual,
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let location = update::<ApiResult<u64>>(
        &pic,
        org,
        owner,
        "create_unit",
        (NewUnit {
            legal_entity_id: company,
            kind: NodeKindKey::Location,
            name: "North".into(),
            time_zone: "America/Chicago".into(),
            address: None,
        },),
    )
    .unwrap();
    Org {
        pic,
        org,
        files,
        owner,
        location,
        company,
    }
}

fn staff(o: &Org, name: &str) -> Principal {
    let p = user(name);
    update::<ApiResult<u64>>(
        &o.pic,
        o.org,
        o.owner,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: p,
            role: RoleKey::Staff,
            node_id: o.location,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    p
}

fn ask(o: &Org, who: Principal, name: &str, mime: &str, data: &[u8]) -> FileTicket {
    update::<ApiResult<FileTicket>>(
        &o.pic,
        o.org,
        who,
        "request_file_upload",
        (FileUploadRequest {
            node_id: o.location,
            kind: FileKind::Receipt,
            name: name.into(),
            mime: mime.into(),
            size: data.len() as u64,
            sha256: Sha256::digest(data).to_vec(),
        },),
    )
    .unwrap()
}

fn files_update<R: CandidType + for<'a> Deserialize<'a>>(
    o: &Org,
    who: Principal,
    method: &str,
    args: impl candid::utils::ArgumentEncoder,
) -> R {
    update::<R>(&o.pic, o.files, who, method, args)
}

fn upload(o: &Org, who: Principal, data: &[u8]) -> u64 {
    let t = ask(o, who, "bank.pdf", "application/pdf", data);
    let s: Result<UploadStart, ApiError> = files_update(o, who, "begin_upload", (t.ticket,));
    let s = s.unwrap();
    let r: Result<(), ApiError> =
        files_update(o, who, "put_chunk", (s.file_id, 0u32, data.to_vec()));
    r.unwrap();
    let r: Result<(), ApiError> = files_update(o, who, "finish_upload", (s.file_id,));
    r.unwrap();
    s.file_id
}

#[test]
fn a_link_downloads_until_revoked_and_every_attempt_is_logged() {
    let o = setup();
    let ann = staff(&o, "ann");
    let data = b"statement for november".to_vec();
    let file = upload(&o, ann, &data);
    let made = update::<ApiResult<ShareLinkCreated>>(
        &o.pic,
        o.org,
        o.owner,
        "create_share_link",
        (NewShareLink {
            legal_entity_id: o.company,
            label: "November for the CPA".into(),
            file_ids: vec![file],
            days: None,
            app_origin: "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io".into(),
        },),
    )
    .unwrap();
    let code = made.link.split('#').nth(1).unwrap().to_string();
    // Staff can't make links.
    assert!(update::<ApiResult<ShareLinkCreated>>(
        &o.pic,
        o.org,
        ann,
        "create_share_link",
        (NewShareLink {
            legal_entity_id: o.company,
            label: "x".into(),
            file_ids: vec![file],
            days: None,
            app_origin: "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io".into(),
        },),
    )
    .is_err());

    // A visitor with no grant sees the files and downloads one.
    let visitor = user("visitor");
    let seen = query::<ApiResult<SharedFilesView>>(
        &o.pic,
        o.org,
        Principal::anonymous(),
        "view_shared_files",
        (code.clone(),),
    )
    .unwrap();
    assert_eq!(seen.files[0].name, "bank.pdf");
    let t = update::<ApiResult<FileTicket>>(
        &o.pic,
        o.org,
        visitor,
        "download_shared_file",
        (code.clone(), file),
    )
    .unwrap();
    let d: Result<DownloadStart, ApiError> =
        files_update(&o, visitor, "open_download", (t.ticket,));
    assert_eq!(d.unwrap().chunks, 1);
    let bytes =
        query::<Result<Vec<u8>, ApiError>>(&o.pic, o.files, visitor, "get_chunk", (file, 0u32))
            .unwrap();
    assert_eq!(bytes, data);
    // Anonymous downloads are dropped at ingress.
    assert!(o
        .pic
        .update_call(
            o.org,
            Principal::anonymous(),
            "download_shared_file",
            encode_args((code.clone(), file)).unwrap()
        )
        .is_err());

    // Revoked: nothing downloads, and the attempt is logged.
    update::<ApiResult<()>>(&o.pic, o.org, o.owner, "revoke_share_link", (made.id,)).unwrap();
    assert!(query::<ApiResult<SharedFilesView>>(
        &o.pic,
        o.org,
        visitor,
        "view_shared_files",
        (code.clone(),)
    )
    .is_err());
    let refused = update::<ApiResult<FileTicket>>(
        &o.pic,
        o.org,
        visitor,
        "download_shared_file",
        (code, file),
    );
    assert!(matches!(refused, Err(ApiError::Invalid(_))));
    let log = query::<ApiResult<Vec<ShareAccessView>>>(
        &o.pic,
        o.org,
        o.owner,
        "share_link_log",
        (made.id,),
    )
    .unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].outcome, ShareOutcome::Revoked);
    assert_eq!(log[0].principal, visitor.to_text());
    assert_eq!(log[1].outcome, ShareOutcome::Downloaded);
    let links = query::<ApiResult<Vec<ShareLinkView>>>(
        &o.pic,
        o.org,
        o.owner,
        "list_share_links",
        (o.company,),
    )
    .unwrap();
    assert_eq!(
        (links[0].state, links[0].downloads, links[0].refused),
        (ShareLinkState::Revoked, 1, 1)
    );
}
