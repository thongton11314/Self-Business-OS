//! Training programs through the canister (#625, decision 0081): a location
//! manager builds and publishes for their own place only, can't edit the
//! owner's program, and a hire at that place gets the program by itself.
//! Staff do it on their phone (#626): steps in order, quiz tries scored by the
//! canister without ever sending the right answers.
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::{call_query as query, call_update as update, *};
use organization::announcements_api::AudienceView;
use organization::api::*;
use organization::people_api::*;
use organization::training_api::*;
use pocket_ic::PocketIc;

const TZ: &str = "America/Chicago";
/// 2026-12-16, noon in Chicago.
const NOON_DEC_16: u64 = 1_797_444_000_000_000_000;

fn grant(pic: &PocketIc, id: Principal, by: Principal, who: Principal, role: RoleKey, node: u64) {
    update::<ApiResult<u64>>(
        pic,
        id,
        by,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: who,
            role,
            node_id: node,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
}

fn person(name: &str, company: u64, place: u64, start: &str) -> PersonInputView {
    PersonInputView {
        id: None,
        display_name: name.into(),
        work_email: None,
        work_phone: None,
        principal: None,
        personal: None,
        first_job: Some(JobInputView {
            id: None,
            person_id: 0,
            company_id: company,
            location_id: Some(place),
            job_title_id: None,
            manager_id: None,
            start_date: start.into(),
            end_date: None,
            pay_type: PayTypeKey::Hourly,
            remote: None,
        }),
    }
}

fn plan(title: &str, places: Vec<u64>) -> TrainingPlanView {
    TrainingPlanView {
        title: title.into(),
        audience: AudienceView {
            companies: vec![],
            places,
            job_titles: vec![],
        },
        due_new_days: Some(7),
        due_fixed: None,
        repeat_months: None,
        steps: vec![TrainingStepView {
            kind: TrainingStepKind::Read,
            title: "How we book clients".into(),
            body: "Check the client in, confirm the service, take payment.".into(),
            file_id: None,
            url: None,
            minutes: 5,
            pass_mark: 0,
            max_tries: 0,
            questions: vec![],
            doc_id: None,
        }],
    }
}

struct World {
    pic: PocketIc,
    id: Principal,
    owner: Principal,
    company: u64,
    plano: u64,
    frisco: u64,
}

fn world() -> World {
    let pic = new_pic();
    pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(NOON_DEC_16));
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
            time_zone: TZ.into(),
        },),
    )
    .unwrap();
    let company = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_legal_entity",
        (NewLegalEntity {
            name: "Company A".into(),
            entity_type: EntityTypeKey::Company,
            tax_id: None,
            fiscal_year_start_month: 1,
            basis: BasisKey::Accrual,
            time_zone: TZ.into(),
        },),
    )
    .unwrap();
    let loc = |name: &str| {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "create_unit",
            (NewUnit {
                legal_entity_id: company,
                kind: NodeKindKey::Location,
                name: name.into(),
                time_zone: TZ.into(),
                address: None,
            },),
        )
        .unwrap()
    };
    let (plano, frisco) = (loc("Plano"), loc("Frisco"));
    World {
        pic,
        id,
        owner,
        company,
        plano,
        frisco,
    }
}

#[test]
fn a_manager_publishes_for_their_place_and_new_hires_get_it() {
    let World {
        pic,
        id,
        owner,
        company,
        plano,
        frisco,
    } = world();
    let manager = user("manager");
    grant(&pic, id, owner, manager, RoleKey::LocationManager, plano);
    for (name, place) in [("Ann", plano), ("Bao", plano), ("Cam", frisco)] {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "save_person",
            (person(name, company, place, "2026-01-05"),),
        )
        .unwrap();
    }

    // The manager can't build for Frisco.
    assert!(matches!(
        update::<ApiResult<u64>>(
            &pic,
            id,
            manager,
            "save_training_program",
            (None::<u64>, plan("Front desk", vec![frisco]))
        ),
        Err(ApiError::Denied(_))
    ));
    let desk = update::<ApiResult<u64>>(
        &pic,
        id,
        manager,
        "save_training_program",
        (None::<u64>, plan("Front desk", vec![plano])),
    )
    .unwrap();
    let preview = query::<ApiResult<TrainingPublishPreview>>(
        &pic,
        id,
        manager,
        "training_publish_preview",
        (desk,),
    )
    .unwrap();
    assert!(preview.first);
    assert_eq!(preview.reach, 2);
    assert_eq!(
        update::<ApiResult<u32>>(
            &pic,
            id,
            manager,
            "publish_training_program",
            (desk, false, false)
        )
        .unwrap(),
        2
    );

    // The owner's program for Plano: the manager sees it read-only.
    let owners = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_training_program",
        (None::<u64>, plan("Tool cleaning", vec![plano])),
    )
    .unwrap();
    update::<ApiResult<u32>>(
        &pic,
        id,
        owner,
        "publish_training_program",
        (owners, false, false),
    )
    .unwrap();
    assert!(matches!(
        update::<ApiResult<u64>>(
            &pic,
            id,
            manager,
            "save_training_program",
            (Some(owners), plan("Tool cleaning", vec![plano]))
        ),
        Err(ApiError::Denied(_))
    ));
    let list =
        query::<ApiResult<Vec<TrainingSummaryView>>>(&pic, id, manager, "training_programs", ())
            .unwrap();
    assert_eq!(list.len(), 2);
    assert!(list
        .iter()
        .any(|s| s.id == owners && !s.can_edit && s.assigned == 2));
    assert!(list.iter().any(|s| s.id == desk && s.can_edit));

    // A hire at Plano gets both programs by themselves, due 7 days after starting.
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_person",
        (person("Dee", company, plano, "2026-12-21"),),
    )
    .unwrap();
    let list =
        query::<ApiResult<Vec<TrainingSummaryView>>>(&pic, id, owner, "training_programs", ())
            .unwrap();
    assert!(list.iter().all(|s| s.assigned == 3), "{list:?}");
}

#[test]
fn staff_do_their_training_and_the_canister_scores_the_quiz() {
    let World {
        pic,
        id,
        owner,
        company,
        plano,
        ..
    } = world();
    let ann = user("ann");
    let mut input = person("Ann", company, plano, "2026-01-05");
    input.principal = Some(ann.to_string());
    update::<ApiResult<u64>>(&pic, id, owner, "save_person", (input,)).unwrap();
    grant(&pic, id, owner, ann, RoleKey::Staff, plano);
    let mut p = plan("Tool cleaning", vec![plano]);
    p.due_fixed = Some("2026-12-18".into());
    p.steps.push(TrainingStepView {
        kind: TrainingStepKind::Quiz,
        title: "Check what you learned".into(),
        body: String::new(),
        file_id: None,
        url: None,
        minutes: 5,
        pass_mark: 1,
        max_tries: 2,
        questions: vec![TrainingQuestionView {
            prompt: "Used file?".into(),
            answers: vec!["Reuse".into(), "Throw away".into()],
            right: 1,
        }],
        doc_id: None,
    });
    let program =
        update::<ApiResult<u64>>(&pic, id, owner, "save_training_program", (None::<u64>, p))
            .unwrap();
    update::<ApiResult<u32>>(
        &pic,
        id,
        owner,
        "publish_training_program",
        (program, false, false),
    )
    .unwrap();

    // Six days on, Ann is four days late.
    pic.advance_time(std::time::Duration::from_secs(6 * 86_400));
    pic.tick();
    let mine = query::<ApiResult<Vec<MyTrainingView>>>(&pic, id, ann, "my_training", ()).unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(
        (mine[0].steps, mine[0].steps_done, mine[0].late_days),
        (2, 0, 4)
    );
    let copy = mine[0].id;
    // Nobody else opens Ann's copy, not even the owner from the staff side.
    assert!(
        query::<ApiResult<TrainingCopyView>>(&pic, id, owner, "training_copy", (copy,)).is_err()
    );
    let c = query::<ApiResult<TrainingCopyView>>(&pic, id, ann, "training_copy", (copy,)).unwrap();
    assert_eq!(c.steps[0].state, TrainingStepState::Now);
    assert_eq!(c.steps[1].questions[0].answers.len(), 2);
    // The quiz waits for the reading step.
    assert!(update::<ApiResult<TrainingQuizResult>>(
        &pic,
        id,
        ann,
        "answer_training_quiz",
        (copy, 1u32, vec![1u32])
    )
    .is_err());
    update::<ApiResult<TrainingCopyView>>(&pic, id, ann, "training_step_done", (copy, 0u32))
        .unwrap();
    let r = update::<ApiResult<TrainingQuizResult>>(
        &pic,
        id,
        ann,
        "answer_training_quiz",
        (copy, 1u32, vec![0u32]),
    )
    .unwrap();
    assert_eq!((r.score, r.passed, r.tries_left), (0, false, Some(1)));
    let r = update::<ApiResult<TrainingQuizResult>>(
        &pic,
        id,
        ann,
        "answer_training_quiz",
        (copy, 1u32, vec![1u32]),
    )
    .unwrap();
    assert!(r.passed);
    assert!(r.copy.completed_at_ns.is_some());
    // Not clocked in: the 10 minutes wait for the manager as a time fix.
    let list =
        query::<ApiResult<Vec<TrainingSummaryView>>>(&pic, id, owner, "training_programs", ())
            .unwrap();
    assert!(
        list.iter().any(|s| s.id == program && s.done == 1),
        "{list:?}"
    );
}

#[test]
fn managers_see_and_sign_off_only_their_own_place() {
    let World {
        pic,
        id,
        owner,
        company,
        plano,
        frisco,
    } = world();
    let (ann, tina, fred) = (user("ann"), user("tina"), user("fred"));
    let mut input = person("Ann", company, plano, "2026-01-05");
    input.principal = Some(ann.to_string());
    update::<ApiResult<u64>>(&pic, id, owner, "save_person", (input,)).unwrap();
    grant(&pic, id, owner, ann, RoleKey::Staff, plano);
    grant(&pic, id, owner, tina, RoleKey::LocationManager, plano);
    grant(&pic, id, owner, fred, RoleKey::LocationManager, frisco);
    let mut p = plan("Tool cleaning", vec![plano, frisco]);
    p.steps = vec![TrainingStepView {
        kind: TrainingStepKind::Show,
        title: "Disinfect a full set".into(),
        body: "Disinfect every tool while a manager watches.".into(),
        file_id: None,
        url: None,
        minutes: 10,
        pass_mark: 0,
        max_tries: 0,
        questions: vec![],
        doc_id: None,
    }];
    let program =
        update::<ApiResult<u64>>(&pic, id, owner, "save_training_program", (None::<u64>, p))
            .unwrap();
    update::<ApiResult<u32>>(
        &pic,
        id,
        owner,
        "publish_training_program",
        (program, false, false),
    )
    .unwrap();
    let copy =
        query::<ApiResult<Vec<MyTrainingView>>>(&pic, id, ann, "my_training", ()).unwrap()[0].id;
    update::<ApiResult<TrainingCopyView>>(&pic, id, ann, "training_step_done", (copy, 0u32))
        .unwrap();

    assert_eq!(
        query::<ApiResult<Vec<u64>>>(&pic, id, fred, "training_places", ()).unwrap(),
        vec![frisco]
    );
    assert!(
        query::<ApiResult<TrainingGridView>>(&pic, id, fred, "training_progress", (plano,))
            .is_err()
    );
    assert!(update::<ApiResult<()>>(
        &pic,
        id,
        fred,
        "sign_off_training",
        (copy, 0u32, None::<String>)
    )
    .is_err());
    let g = query::<ApiResult<TrainingGridView>>(&pic, id, tina, "training_progress", (plano,))
        .unwrap();
    assert_eq!(g.sign_offs.len(), 1);
    assert_eq!(g.rows[0].cells[0].status, TrainingCellStatus::SignOff);
    update::<ApiResult<()>>(
        &pic,
        id,
        tina,
        "sign_off_training",
        (copy, 0u32, Some("All good".to_string())),
    )
    .unwrap();
    let g = query::<ApiResult<TrainingGridView>>(&pic, id, tina, "training_progress", (plano,))
        .unwrap();
    assert_eq!(g.rows[0].cells[0].status, TrainingCellStatus::Done);
    let csv =
        update::<ApiResult<String>>(&pic, id, tina, "training_progress_csv", (plano,)).unwrap();
    assert!(csv.contains("Ann,,Tool cleaning,1,Done"), "{csv}");
}

/// #645: a program ends with signing an onboarding document; the signed copy
/// is kept and only the person signs their own step.
#[test]
fn a_sign_step_signs_the_onboarding_document_inside_the_program() {
    use organization::hr_docs_api::{HrDocInput, HrDocKind};
    let World {
        pic,
        id,
        owner,
        company,
        plano,
        ..
    } = world();
    let ann = user("ann");
    let mut input = person("Ann", company, plano, "2026-01-05");
    input.principal = Some(ann.to_string());
    update::<ApiResult<u64>>(&pic, id, owner, "save_person", (input,)).unwrap();
    grant(&pic, id, owner, ann, RoleKey::Staff, plano);
    let doc = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_hr_doc",
        (HrDocInput {
            id: None,
            company_id: company,
            name: "Cleaning rules".into(),
            kind: HrDocKind::Sign,
            archived: false,
            title_ids: vec![],
        },),
    )
    .unwrap();
    let text = "I follow the cleaning and disinfection rules.";
    update::<ApiResult<u64>>(&pic, id, owner, "publish_hr_doc", (doc, text.to_string())).unwrap();
    let mut p = plan("Cleaning", vec![plano]);
    p.steps = vec![TrainingStepView {
        kind: TrainingStepKind::Sign,
        title: "Sign the cleaning rules".into(),
        body: String::new(),
        file_id: None,
        url: None,
        minutes: 2,
        pass_mark: 0,
        max_tries: 0,
        questions: vec![],
        doc_id: Some(doc),
    }];
    let program =
        update::<ApiResult<u64>>(&pic, id, owner, "save_training_program", (None::<u64>, p))
            .unwrap();
    update::<ApiResult<u32>>(
        &pic,
        id,
        owner,
        "publish_training_program",
        (program, false, false),
    )
    .unwrap();
    let copy =
        query::<ApiResult<Vec<MyTrainingView>>>(&pic, id, ann, "my_training", ()).unwrap()[0].id;
    let c = query::<ApiResult<TrainingCopyView>>(&pic, id, ann, "training_copy", (copy,)).unwrap();
    let d = c.steps[0].doc.clone().unwrap();
    assert_eq!((d.name.as_str(), d.body.as_str()), ("Cleaning rules", text));
    assert!(!d.signed_latest);
    // The owner isn't in the program: their tap on Ann's copy is refused.
    assert!(update::<ApiResult<TrainingCopyView>>(
        &pic,
        id,
        owner,
        "sign_training_step",
        (copy, 0u32, "Owner".to_string()),
    )
    .is_err());
    let c = update::<ApiResult<TrainingCopyView>>(
        &pic,
        id,
        ann,
        "sign_training_step",
        (copy, 0u32, "Ann Lee".to_string()),
    )
    .unwrap();
    assert!(c.completed_at_ns.is_some());
    let d = c.steps[0].doc.clone().unwrap();
    assert!(d.signed_latest);
    assert!(d.signed_at_ns.is_some_and(|t| t >= NOON_DEC_16));
    let pdf = update::<ApiResult<Vec<u8>>>(
        &pic,
        id,
        ann,
        "signed_hr_doc_pdf",
        (d.signature_id.unwrap(),),
    )
    .unwrap();
    assert!(String::from_utf8_lossy(&pdf).contains("Ann Lee"));
}
