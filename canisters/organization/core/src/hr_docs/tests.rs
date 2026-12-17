use super::*;
use crate::catalogs::{save_job_title, JobTitle, PayType};
use crate::files::{self, UploadRequest};
use crate::fixture::{sample, Sample, HR, MANAGER, OWNER, STAFF};
use crate::hiring::{approve, local_midnight_ns, request_hire, HireInput};
use crate::invitations;
use crate::joining::{progress, Kind as JKind, State as JState};

const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";
const MAI: &str = "mai-principal";
const HOUR: u64 = 3_600_000_000_000;

/// 2026-12-13, noon in Chicago.
fn now() -> u64 {
    local_midnight_ns("2026-12-13", "America/Chicago").unwrap() + 12 * HOUR
}

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

fn nail_tech(s: &Sample) -> i64 {
    save_job_title(
        &s.conn,
        &at(OWNER, now()),
        &JobTitle {
            id: None,
            name: "Nail technician".into(),
            pay_type: PayType::Hourly,
            pay_min_cents: Some(1_600),
            pay_max_cents: Some(2_200),
            billable: false,
            bill_rate_cents: None,
            cost_rate_cents: None,
            default_role: crate::access::Role::Staff,
            archived: false,
        },
    )
    .unwrap()
}

/// Mai, a nail technician at location 1 starting on the 21st, signed in from
/// the invite (her access starts on day one).
fn hired(s: &Sample, title: i64) -> i64 {
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &HireInput {
            company_id: s.company_a,
            location_id: Some(s.location_1),
            person_id: None,
            display_name: "Mai Pham".into(),
            email: None,
            job_title_id: Some(title),
            role: crate::access::Role::Staff,
            pay_type: PayType::Hourly,
            pay_cents: 1_800,
            start_date: "2026-12-21".into(),
        },
    )
    .unwrap();
    let ok = approve(&s.conn, &at(HR, now()), id, ORIGIN, [7; 32]).unwrap();
    let code = ok.invite.code.clone().unwrap();
    invitations::redeem(&s.conn, &at(MAI, now()), &code).unwrap();
    invitations::let_in(&s.conn, &at(OWNER, now()), ok.invite.id).unwrap();
    ok.person_id
}

fn doc(s: &Sample, name: &str, kind: Kind, titles: Vec<i64>) -> i64 {
    save_doc(
        &s.conn,
        &at(HR, now()),
        &DocInput {
            id: None,
            company_id: s.company_a,
            name: name.into(),
            kind,
            archived: false,
            title_ids: titles,
        },
    )
    .unwrap()
}

fn step(s: &Sample) -> crate::joining::Step {
    progress(&s.conn, &at(HR, now()), None)
        .unwrap()
        .into_iter()
        .find(|p| p.kind == JKind::Joining)
        .unwrap()
        .steps
        .into_iter()
        .find(|x| x.key == "documents")
        .unwrap()
}

#[test]
fn a_new_hire_signs_before_day_one_and_the_signed_copy_checks_out() {
    let s = sample();
    let title = nail_tech(&s);
    let tips = doc(&s, "Tips policy", Kind::Sign, vec![title]);
    let offer = doc(&s, "Offer letter", Kind::Offer, vec![]);
    let id_doc = doc(&s, "Photo ID", Kind::Upload, vec![]);
    let other = doc(&s, "Front desk script", Kind::Sign, vec![]);
    // Only people who manage the company write documents.
    assert!(save_doc(
        &s.conn,
        &at(STAFF, now()),
        &DocInput {
            id: None,
            company_id: s.company_a,
            name: "Mine".into(),
            kind: Kind::Sign,
            archived: false,
            title_ids: vec![],
        },
    )
    .is_err());
    let v1 = publish(
        &s.conn,
        &at(HR, now()),
        tips,
        "Tips are pooled.\nPaid weekly.",
    )
    .unwrap();
    let offer_v = publish(
        &s.conn,
        &at(HR, now()),
        offer,
        "Dear {name},\nWelcome to {company} as {title} at {place}, starting {start_date}, paid {pay_type}. Your manager is {manager}.",
    )
    .unwrap();
    publish(&s.conn, &at(HR, now()), other, "Greet everyone.").unwrap();
    assert!(publish(&s.conn, &at(MANAGER, now()), tips, "changed").is_err());
    let mai = hired(&s, title);

    // The joining page lists four documents; none done.
    let st = step(&s);
    assert_eq!(st.count, 4);
    assert_ne!(st.state, JState::Done);

    // Mai's own list has the text, with the offer letter filled in.
    let mine = super::mine(&s.conn, &at(MAI, now())).unwrap();
    assert_eq!(mine.len(), 4);
    let letter = mine.iter().find(|d| d.doc_id == offer).unwrap();
    let body = letter.body.clone().unwrap();
    assert!(body.starts_with("Dear Mai Pham,"));
    assert!(body.contains("as Nail technician at"));
    assert!(body.contains("starting 2026-12-21, paid hourly"));
    assert!(!body.contains('{'));

    // She signs the tips policy and the letter by typing her name.
    assert!(sign(&s.conn, &at(MAI, now()), v1, "  ").is_err());
    let sig = sign(&s.conn, &at(MAI, now()), v1, "Mai Pham").unwrap();
    assert!(sign(&s.conn, &at(MAI, now()), v1, "Mai Pham").is_err());
    let sig_offer = sign(&s.conn, &at(MAI, now()), offer_v, "Mai Pham").unwrap();
    // Someone else can't sign her documents, nor one not asked of them.
    assert!(sign(&s.conn, &at(STAFF, now()), v1, "Not Mai").is_err());

    let mine = super::mine(&s.conn, &at(MAI, now())).unwrap();
    let t = mine.iter().find(|d| d.doc_id == tips).unwrap();
    assert_eq!(t.state, State::Signed);
    assert_eq!(t.signature_id, Some(sig));

    // The signed copy: her typed name, the version and the text's SHA-256.
    let pdf = signed_pdf(&s.conn, &at(MAI, now()), sig_offer).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("typed: Mai Pham"));
    let hash: String = s
        .conn
        .query_row(
            "SELECT sha256 FROM hr_doc_signature WHERE id = ?1",
            [sig_offer],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(hash, sha256_hex(&body));
    assert!(text.contains(&hash));
    assert!(signed_pdf(&s.conn, &at(HR, now()), sig).is_ok());
    // A manager sees signed or not, never the copy or the text.
    assert!(signed_pdf(&s.conn, &at(MANAGER, now()), sig).is_err());
    let seen = of_person(&s.conn, &at(MANAGER, now()), mai).unwrap();
    assert!(seen
        .iter()
        .all(|d| d.signature_id.is_none() && d.file_id.is_none() && d.body.is_none()));
    assert_eq!(
        seen.iter().find(|d| d.doc_id == tips).unwrap().state,
        State::Signed
    );
    // Staff elsewhere don't see her list at all.
    assert!(of_person(&s.conn, &at(STAFF, now()), mai).is_err());

    // A changed stored text fails its fingerprint check.
    s.conn
        .execute(
            "UPDATE hr_doc_signature SET signed_text = 'tampered' WHERE id = ?1",
            [sig_offer],
        )
        .unwrap();
    assert!(signed_pdf(&s.conn, &at(HR, now()), sig_offer).is_err());

    // HR uploads her photo ID; it counts only once reviewed.
    let req = UploadRequest {
        node_id: s.location_1,
        kind: files::Kind::Document,
        name: "id.jpg".into(),
        mime: "image/jpeg".into(),
        size: 1_000,
        sha256: vec![9; 32],
    };
    let ticket = files::request_upload(&s.conn, &at(HR, now()), &req, [1; 32]).unwrap();
    // Not stored yet: refused.
    assert!(add_upload(&s.conn, &at(HR, now()), id_doc, mai, ticket.file_id).is_err());
    files::stored(&s.conn, &at(HR, now()), ticket.file_id, &[9; 32]).unwrap();
    let up = add_upload(&s.conn, &at(HR, now()), id_doc, mai, ticket.file_id).unwrap();
    assert!(add_upload(&s.conn, &at(STAFF, now()), id_doc, mai, ticket.file_id).is_err());
    // A manager who reads the books still can't open it.
    let f = files::get(&s.conn, ticket.file_id).unwrap();
    assert!(files::may_read(&s.conn, &at(HR, now()), &f).unwrap());
    assert_eq!(
        may_read_upload(&s.conn, &at(MANAGER, now()), ticket.file_id).unwrap(),
        Some(false)
    );
    let before = step(&s).count;
    assert!(review(&s.conn, &at(MANAGER, now()), up).is_err());
    review(&s.conn, &at(HR, now()), up).unwrap();
    assert_eq!(step(&s).count, before - 1);
}

#[test]
fn a_new_version_asks_signers_again_and_keeps_older_signatures() {
    let s = sample();
    let title = nail_tech(&s);
    let book = doc(&s, "Handbook", Kind::Sign, vec![title]);
    let v3 = publish(&s.conn, &at(HR, now()), book, "Version three.").unwrap();
    let mai = hired(&s, title);
    sign(&s.conn, &at(MAI, now()), v3, "Mai Pham").unwrap();
    assert!(publish(&s.conn, &at(HR, now()), book, "Version three.").is_err());
    // After she starts (before, she sees the row on her phone page instead
    // of a task), HR publishes version 4.
    let later = local_midnight_ns("2026-12-22", "America/Chicago").unwrap() + 12 * HOUR;
    let v4 = publish(&s.conn, &at(HR, later), book, "Version four.").unwrap();

    let d = &of_person(&s.conn, &at(HR, now()), mai).unwrap()[0];
    assert_eq!(d.state, State::NewVersion);
    assert_eq!(d.signed_version, Some(1));
    assert_eq!(d.version, Some(2));
    // Mai has a task to sign it; signing finishes the task.
    let open = |s: &Sample| -> i64 {
        s.conn
            .query_row(
                "SELECT count(*) FROM task WHERE assignee = ?1 AND record = ?2 AND done_at_ns IS NULL",
                rusqlite::params![MAI, format!("hr_doc:{book}")],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(open(&s), 1);
    // The joining step still counts her as done: she signed what she was sent.
    assert_eq!(step(&s).state, JState::Done);
    sign(&s.conn, &at(MAI, later), v4, "Mai Pham").unwrap();
    assert_eq!(open(&s), 0);
    let n: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM hr_doc_signature WHERE person_id = ?1",
            [mai],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 2);
    let list = docs(&s.conn, &at(HR, now()), s.company_a).unwrap();
    assert_eq!((list[0].people, list[0].done), (1, 1));
    assert_eq!(list[0].latest.as_ref().unwrap().version, 2);
    // A published document keeps its kind.
    assert!(save_doc(
        &s.conn,
        &at(HR, now()),
        &DocInput {
            id: Some(book),
            company_id: s.company_a,
            name: "Handbook".into(),
            kind: Kind::Upload,
            archived: false,
            title_ids: vec![],
        },
    )
    .is_err());
}

#[test]
fn documents_for_another_title_or_without_a_hire_are_not_asked() {
    let s = sample();
    let title = nail_tech(&s);
    let other_title = save_job_title(
        &s.conn,
        &at(OWNER, now()),
        &JobTitle {
            id: None,
            name: "Receptionist".into(),
            pay_type: PayType::Hourly,
            pay_min_cents: None,
            pay_max_cents: None,
            billable: false,
            bill_rate_cents: None,
            cost_rate_cents: None,
            default_role: crate::access::Role::Staff,
            archived: false,
        },
    )
    .unwrap();
    let desk = doc(&s, "Desk rules", Kind::Sign, vec![other_title]);
    let v = publish(&s.conn, &at(HR, now()), desk, "Answer the phone.").unwrap();
    let mai = hired(&s, title);
    assert!(of_person(&s.conn, &at(HR, now()), mai).unwrap().is_empty());
    assert!(sign(&s.conn, &at(MAI, now()), v, "Mai Pham").is_err());
    // A document with no version yet isn't listed to sign.
    doc(&s, "Draft", Kind::Sign, vec![]);
    assert!(super::mine(&s.conn, &at(MAI, now())).unwrap().is_empty());
}
