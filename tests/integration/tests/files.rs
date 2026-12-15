//! Files and upload tickets across the organization and files canisters (#79).
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::files_api::*;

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

#[test]
fn upload_with_a_ticket_in_chunks_and_only_readers_download() {
    let o = setup();
    let ann = staff(&o, "ann");
    let bao = staff(&o, "bao");
    // A 1.5 MB PDF: two chunks.
    let data: Vec<u8> = (0..1_500_000u32).map(|i| (i % 253) as u8).collect();
    let t = ask(&o, ann, "bill.pdf", "application/pdf", &data);
    assert_eq!(t.files_canister, Some(o.files));
    assert_eq!(t.ticket.len(), 32);

    // No ticket, a made-up one, or someone else's: refused.
    let bad: Result<UploadStart, ApiError> =
        files_update(&o, ann, "begin_upload", (vec![0u8; 32],));
    assert!(bad.is_err());
    let theirs: Result<UploadStart, ApiError> =
        files_update(&o, bao, "begin_upload", (t.ticket.clone(),));
    assert!(
        theirs.is_err(),
        "a ticket works only for the person it was issued to"
    );
    // Chunks without a started upload are dropped before they cost anything.
    assert!(o
        .pic
        .update_call(
            o.files,
            ann,
            "put_chunk",
            encode_args((t.file_id, 0u32, vec![1u8; 10])).unwrap()
        )
        .is_err());
    // The organization canister refuses ticket calls from anyone but the files
    // canister (dropped at ingress; the method also checks the caller).
    assert!(o
        .pic
        .update_call(
            o.org,
            ann,
            "redeem_file_ticket",
            encode_args((t.ticket.clone(), ann, FilePurpose::Upload)).unwrap()
        )
        .is_err());

    // A fresh ticket (the first was burned by Bao's attempt) starts the upload.
    let t = ask(&o, ann, "bill.pdf", "application/pdf", &data);
    let s: Result<UploadStart, ApiError> =
        files_update(&o, ann, "begin_upload", (t.ticket.clone(),));
    let s = s.unwrap();
    assert_eq!((s.chunks, s.size), (2, data.len() as u64));
    let mib = s.chunk_bytes as usize;
    let r: Result<(), ApiError> = files_update(
        &o,
        ann,
        "put_chunk",
        (s.file_id, 0u32, data[..mib].to_vec()),
    );
    r.unwrap();
    // Interrupted: a new ticket resumes with chunk 0 already in.
    let t2 = ask(&o, ann, "bill.pdf", "application/pdf", &data);
    assert_eq!(t2.file_id, t.file_id);
    let s2: Result<UploadStart, ApiError> = files_update(&o, ann, "begin_upload", (t2.ticket,));
    assert_eq!(s2.unwrap().have, vec![0]);
    let r: Result<(), ApiError> = files_update(
        &o,
        ann,
        "put_chunk",
        (s.file_id, 1u32, data[mib..].to_vec()),
    );
    r.unwrap();
    let r: Result<(), ApiError> = files_update(&o, ann, "finish_upload", (s.file_id,));
    r.unwrap();
    let mine = query::<ApiResult<Vec<FileView>>>(&o.pic, o.org, ann, "my_files", ()).unwrap();
    assert!(mine[0].stored);
    // The same file again needs no upload.
    assert!(ask(&o, ann, "bill.pdf", "application/pdf", &data).already_stored);

    // Bao (staff) can't get Ann's receipt; Ann and the owner can.
    assert!(matches!(
        update::<ApiResult<FileTicket>>(&o.pic, o.org, bao, "request_file_download", (s.file_id,)),
        Err(ApiError::Denied(_))
    ));
    for who in [ann, o.owner] {
        let d = update::<ApiResult<FileTicket>>(
            &o.pic,
            o.org,
            who,
            "request_file_download",
            (s.file_id,),
        )
        .unwrap();
        let open: Result<DownloadStart, ApiError> =
            files_update(&o, who, "open_download", (d.ticket,));
        let open = open.unwrap();
        let mut got = Vec::new();
        for i in 0..open.chunks {
            let c: Result<Vec<u8>, ApiError> =
                query(&o.pic, o.files, who, "get_chunk", (s.file_id, i));
            got.extend(c.unwrap());
        }
        assert_eq!(got, data);
    }
    let peek: Result<Vec<u8>, ApiError> =
        query(&o.pic, o.files, bao, "get_chunk", (s.file_id, 0u32));
    assert!(peek.is_err());
}

#[test]
fn a_big_photo_must_be_shrunk_first() {
    let o = setup();
    let ann = staff(&o, "ann");
    let big = vec![7u8; 4_000_000];
    let r = update::<ApiResult<FileTicket>>(
        &o.pic,
        o.org,
        ann,
        "request_file_upload",
        (FileUploadRequest {
            node_id: o.location,
            kind: FileKind::Receipt,
            name: "photo.jpg".into(),
            mime: "image/jpeg".into(),
            size: big.len() as u64,
            sha256: Sha256::digest(&big).to_vec(),
        },),
    );
    assert!(matches!(r, Err(ApiError::Invalid(_))));
    // About 200 KB, as the browser sends it, is accepted.
    let small = vec![7u8; 200_000];
    let t = ask(&o, ann, "photo.jpg", "image/jpeg", &small);
    let s: Result<UploadStart, ApiError> = files_update(&o, ann, "begin_upload", (t.ticket,));
    assert_eq!(s.unwrap().chunks, 1);
}

#[test]
fn staff_claim_with_a_receipt_and_only_reviewers_see_it() {
    use organization::claims_api::*;
    use organization::people_api::*;
    let o = setup();
    let hr = user("hr");
    let company: u64 = query::<ApiResult<Vec<NodeView>>>(&o.pic, o.org, o.owner, "list_nodes", ())
        .unwrap()
        .into_iter()
        .find(|n| n.kind == NodeKindKey::LegalEntity)
        .unwrap()
        .id;
    update::<ApiResult<u64>>(
        &o.pic,
        o.org,
        o.owner,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: hr,
            role: RoleKey::HrManager,
            node_id: company,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    let ann = staff(&o, "ann");
    let bao = staff(&o, "bao");
    for (name, who) in [("Ann", ann), ("Bao", bao)] {
        update::<ApiResult<u64>>(
            &o.pic,
            o.org,
            hr,
            "save_person",
            (PersonInputView {
                id: None,
                display_name: name.into(),
                work_email: None,
                work_phone: None,
                principal: Some(who.to_text()),
                personal: None,
                first_job: Some(JobInputView {
                    id: None,
                    person_id: 0,
                    company_id: company,
                    location_id: Some(o.location),
                    job_title_id: None,
                    manager_id: None,
                    start_date: "2020-01-06".into(),
                    end_date: None,
                    pay_type: PayTypeKey::Hourly,
                    remote: None,
                }),
            },),
        )
        .unwrap();
    }
    let cats = query::<ApiResult<Vec<ClaimCategoryView>>>(
        &o.pic,
        o.org,
        ann,
        "claim_categories",
        (o.location,),
    )
    .unwrap();
    let claim = |file_id: Option<u64>| ClaimInputView {
        id: None,
        location_id: o.location,
        spent_on: "2020-02-03".into(),
        vendor: "Corner Cafe".into(),
        amount_cents: 9_000,
        account_id: cats[0].account_id,
        client_id: None,
        note: None,
        file_id,
    };
    let id = update::<ApiResult<u64>>(&o.pic, o.org, ann, "save_claim", (claim(None),)).unwrap();
    assert!(matches!(
        update::<ApiResult<ClaimView>>(&o.pic, o.org, ann, "submit_claim", (id,)),
        Err(ApiError::Invalid(_))
    ));
    // Upload the receipt through the files canister, then submit.
    let photo = vec![9u8; 150_000];
    let t = ask(&o, ann, "lunch.jpg", "image/jpeg", &photo);
    let s: Result<UploadStart, ApiError> = files_update(&o, ann, "begin_upload", (t.ticket,));
    let s = s.unwrap();
    let r: Result<(), ApiError> = files_update(&o, ann, "put_chunk", (s.file_id, 0u32, photo));
    r.unwrap();
    let r: Result<(), ApiError> = files_update(&o, ann, "finish_upload", (s.file_id,));
    r.unwrap();
    update::<ApiResult<u64>>(
        &o.pic,
        o.org,
        ann,
        "save_claim",
        (ClaimInputView {
            id: Some(id),
            ..claim(Some(s.file_id))
        },),
    )
    .unwrap();
    let c = update::<ApiResult<ClaimView>>(&o.pic, o.org, ann, "submit_claim", (id,)).unwrap();
    assert_eq!(c.status, ClaimStatus::Submitted);
    // Bao (staff) sees neither the claim nor its receipt; the owner sees both.
    assert!(matches!(
        query::<ApiResult<ClaimView>>(&o.pic, o.org, bao, "get_claim", (id,)),
        Err(ApiError::Denied(_))
    ));
    assert!(matches!(
        update::<ApiResult<FileTicket>>(&o.pic, o.org, bao, "request_file_download", (s.file_id,)),
        Err(ApiError::Denied(_))
    ));
    let queue = update::<ApiResult<Vec<ClaimView>>>(&o.pic, o.org, o.owner, "claims_to_review", ())
        .unwrap();
    assert_eq!(queue.len(), 1);
    update::<ApiResult<()>>(
        &o.pic,
        o.org,
        o.owner,
        "send_back_claim",
        (id, "Which client?".to_string()),
    )
    .unwrap();
    let mine = query::<ApiResult<Vec<ClaimView>>>(&o.pic, o.org, ann, "my_claims", ()).unwrap();
    assert_eq!(mine[0].status, ClaimStatus::SentBack);
    // Submitted again, the owner (no limit) approves: the reimbursement bill is
    // posted at Ann's location with her receipt (#85).
    update::<ApiResult<ClaimView>>(&o.pic, o.org, ann, "submit_claim", (id,)).unwrap();
    assert!(matches!(
        update::<ApiResult<ClaimView>>(&o.pic, o.org, ann, "approve_claim", (id,)),
        Err(ApiError::Denied(_))
    ));
    let c = update::<ApiResult<ClaimView>>(&o.pic, o.org, o.owner, "approve_claim", (id,)).unwrap();
    assert_eq!(c.status, ClaimStatus::Approved);
    let bill = query::<ApiResult<organization::bills_api::BillView>>(
        &o.pic,
        o.org,
        o.owner,
        "get_bill",
        (c.bill_id.unwrap(),),
    )
    .unwrap();
    assert_eq!(bill.status, organization::bills_api::BillStatus::Posted);
    assert_eq!(
        (bill.claim_id, bill.unit_id, bill.file_id),
        (Some(id), o.location, Some(s.file_id))
    );
    assert_eq!(bill.total_cents, 9_000);
}

/// A profile picture (#389) follows its person: whoever sees them in the
/// directory opens it, and nobody else, wherever it was uploaded.
#[test]
fn a_profile_picture_is_seen_by_who_sees_the_person() {
    use organization::people_api::*;
    let o = setup();
    let ann = staff(&o, "ann");
    let bao = staff(&o, "bao");
    let id = update::<ApiResult<u64>>(
        &o.pic,
        o.org,
        ann,
        "join_directory",
        ("Ann".to_string(), Some("555 0100".to_string())),
    )
    .unwrap();
    let face = vec![9u8; 50_000];
    let t = ask(&o, ann, "picture.jpg", "image/jpeg", &face);
    let s: Result<UploadStart, ApiError> = files_update(&o, ann, "begin_upload", (t.ticket,));
    let s = s.unwrap();
    let r: Result<(), ApiError> = files_update(&o, ann, "put_chunk", (s.file_id, 0u32, face));
    r.unwrap();
    let r: Result<(), ApiError> = files_update(&o, ann, "finish_upload", (s.file_id,));
    r.unwrap();
    // Not someone else's file.
    assert!(
        update::<ApiResult<()>>(&o.pic, o.org, bao, "set_my_picture", (Some(s.file_id),)).is_err()
    );
    update::<ApiResult<()>>(&o.pic, o.org, ann, "set_my_picture", (Some(s.file_id),)).unwrap();

    let people =
        query::<ApiResult<Vec<PersonView>>>(&o.pic, o.org, o.owner, "list_people", (None::<u64>,))
            .unwrap();
    let p = people.iter().find(|p| p.id == id).unwrap();
    assert_eq!(p.picture_file_id, Some(s.file_id));
    // The owner sees Ann, so opens it; Bao (staff) can't see Ann, so can't.
    assert!(update::<ApiResult<FileTicket>>(
        &o.pic,
        o.org,
        o.owner,
        "request_file_download",
        (s.file_id,)
    )
    .is_ok());
    assert!(matches!(
        update::<ApiResult<FileTicket>>(&o.pic, o.org, bao, "request_file_download", (s.file_id,)),
        Err(ApiError::Denied(_))
    ));
    // Removed: initials again.
    update::<ApiResult<()>>(&o.pic, o.org, ann, "set_my_picture", (None::<u64>,)).unwrap();
    let me = query::<ApiResult<MyProfileView>>(&o.pic, o.org, ann, "my_profile", ()).unwrap();
    assert_eq!(me.person.unwrap().picture_file_id, None);
}
