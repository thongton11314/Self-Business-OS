//! Clock in and out through the canister (#81).
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::people_api::*;
use organization::time_api::*;

use candid::Principal;
use integration_tests::{call_query as query, call_update as update};

fn grant(
    pic: &pocket_ic::PocketIc,
    id: Principal,
    by: Principal,
    who: Principal,
    role: RoleKey,
    node: u64,
) {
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

fn job(company: u64, location: Option<u64>) -> JobInputView {
    JobInputView {
        id: None,
        person_id: 0,
        company_id: company,
        location_id: location,
        job_title_id: None,
        manager_id: None,
        start_date: "2020-01-06".into(),
        end_date: None,
        pay_type: PayTypeKey::Hourly,
        remote: None,
    }
}

fn person(name: &str, job: JobInputView, principal: Option<Principal>) -> PersonInputView {
    PersonInputView {
        id: None,
        display_name: name.into(),
        work_email: None,
        work_phone: None,
        principal: principal.map(|p| p.to_text()),
        personal: Some(PersonalView {
            legal_name: Some(format!("{name} Legal")),
            emergency_name: None,
            emergency_phone: None,
        }),
        first_job: Some(job),
    }
}

#[test]
fn staff_clock_in_once_tag_and_managers_see_who_is_in() {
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
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let north = update::<ApiResult<u64>>(
        &pic,
        id,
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
    let (hr, manager, staff) = (user("hr"), user("manager"), user("staff"));
    grant(&pic, id, owner, hr, RoleKey::HrManager, company);
    grant(&pic, id, owner, manager, RoleKey::LocationManager, north);
    grant(&pic, id, owner, staff, RoleKey::Staff, north);
    update::<ApiResult<u64>>(
        &pic,
        id,
        hr,
        "save_person",
        (person("Ann", job(company, Some(north)), Some(staff)),),
    )
    .unwrap();

    let now = pic.get_time().as_nanos_since_unix_epoch();
    let day = 86_400_000_000_000u64;
    let mine =
        query::<ApiResult<MyTimeView>>(&pic, id, staff, "my_time", (now - day, now + day)).unwrap();
    assert!(mine.in_directory);
    let job_id = mine.places[0].job_id;
    update::<ApiResult<u64>>(&pic, id, staff, "clock_in", (job_id, None::<u64>)).unwrap();
    assert!(matches!(
        update::<ApiResult<u64>>(&pic, id, staff, "clock_in", (job_id, None::<u64>)),
        Err(ApiError::Invalid(_))
    ));
    // The owner requires a tag at North; clocking out untagged is refused.
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_time_tag_rule",
        (
            TagRuleView {
                scope: TagRuleScope::Place,
                scope_id: north,
            },
            true,
        ),
    )
    .unwrap();
    let out = ClockOutRequest {
        tag: TimeTag::default(),
        cash_tips_cents: 2_000,
        note: None,
        device_time_ns: None,
    };
    assert!(matches!(
        update::<ApiResult<()>>(&pic, id, staff, "clock_out", (out.clone(),)),
        Err(ApiError::Invalid(_))
    ));
    update::<ApiResult<()>>(
        &pic,
        id,
        staff,
        "tag_time",
        (TimeTag {
            client_id: None,
            project: Some("Wedding".into()),
        },),
    )
    .unwrap();
    let inside =
        query::<ApiResult<Vec<TimeEntryView>>>(&pic, id, manager, "clocked_in", ()).unwrap();
    assert_eq!(inside.len(), 1);
    assert_eq!(inside[0].person_name, "Ann");
    // Staff can't see the team's clock.
    assert!(
        query::<ApiResult<Vec<TimeEntryView>>>(&pic, id, staff, "clocked_in", ())
            .unwrap()
            .is_empty()
    );

    pic.advance_time(std::time::Duration::from_secs(3600));
    pic.tick();
    update::<ApiResult<()>>(&pic, id, staff, "clock_out", (out,)).unwrap();
    let now = pic.get_time().as_nanos_since_unix_epoch();
    let list = query::<ApiResult<Vec<TimeEntryView>>>(
        &pic,
        id,
        manager,
        "place_time",
        (north, now - day, now + day),
    )
    .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].cash_tips_cents, 2_000);
    assert_eq!(list[0].project.as_deref(), Some("Wedding"));
}

#[test]
fn staff_submit_a_week_and_the_manager_approves_it() {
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
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let north = update::<ApiResult<u64>>(
        &pic,
        id,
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
    let (hr, manager, staff) = (user("hr"), user("manager"), user("staff"));
    grant(&pic, id, owner, hr, RoleKey::HrManager, company);
    grant(&pic, id, owner, manager, RoleKey::LocationManager, north);
    grant(&pic, id, owner, staff, RoleKey::Staff, north);
    update::<ApiResult<u64>>(
        &pic,
        id,
        hr,
        "save_person",
        (person("Ann", job(company, Some(north)), Some(staff)),),
    )
    .unwrap();

    let now = pic.get_time().as_nanos_since_unix_epoch();
    let day = 86_400_000_000_000u64;
    let week = bos_core::localtime::week_start(now, "America/Chicago");
    let mine =
        query::<ApiResult<MyTimeView>>(&pic, id, staff, "my_time", (now - day, now + day)).unwrap();
    let job_id = mine.places[0].job_id;
    update::<ApiResult<u64>>(&pic, id, staff, "clock_in", (job_id, None::<u64>)).unwrap();
    pic.advance_time(std::time::Duration::from_secs(1800));
    pic.tick();
    update::<ApiResult<()>>(
        &pic,
        id,
        staff,
        "clock_out",
        (ClockOutRequest {
            tag: TimeTag::default(),
            cash_tips_cents: 0,
            note: None,
            device_time_ns: None,
        },),
    )
    .unwrap();
    let sheets =
        update::<ApiResult<Vec<u64>>>(&pic, id, staff, "submit_timesheet", (week.clone(),))
            .unwrap();
    assert_eq!(sheets.len(), 1);
    let queue = update::<ApiResult<Vec<TimesheetDetailView>>>(
        &pic,
        id,
        manager,
        "timesheets_to_approve",
        (),
    )
    .unwrap();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].sheet.minutes, 30);
    assert_eq!(queue[0].entries.len(), 1);
    // Staff can't approve, even their own.
    assert!(matches!(
        update::<ApiResult<()>>(
            &pic,
            id,
            staff,
            "decide_timesheet",
            (sheets[0], true, String::new())
        ),
        Err(ApiError::Denied(_))
    ));
    update::<ApiResult<()>>(
        &pic,
        id,
        manager,
        "decide_timesheet",
        (sheets[0], true, String::new()),
    )
    .unwrap();
    let w = query::<ApiResult<TimesheetWeekView>>(
        &pic,
        id,
        staff,
        "my_timesheet_week",
        (week.clone(),),
    )
    .unwrap();
    assert_eq!(w.sheets[0].status, TimesheetStatus::Approved);
    let all = query::<ApiResult<Vec<TimesheetView>>>(
        &pic,
        id,
        manager,
        "place_timesheets",
        (north, week),
    )
    .unwrap();
    assert_eq!(all.len(), 1);
}

/// Phone notifications (#487): the app key is made once, each person manages
/// only their own phones, and addresses outside the push services are refused.
#[test]
fn people_turn_phone_notifications_on_and_off_for_their_own_phones() {
    use organization::push_api::*;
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
    let key = update::<ApiResult<String>>(&pic, id, owner, "push_key", ()).unwrap();
    assert_eq!(key.len(), 87, "65 bytes in base64url");
    assert_eq!(
        update::<ApiResult<String>>(&pic, id, owner, "push_key", ()).unwrap(),
        key
    );
    // Strangers are turned away before the canister runs anything.
    assert!(pic
        .update_call(
            id,
            user("stranger"),
            "push_key",
            candid::encode_args(()).unwrap()
        )
        .is_err());

    let phone = |endpoint: &str| {
        PushSubscribeInput {
        endpoint: endpoint.into(),
        p256dh: "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4".into(),
        auth: "BTBZMqHH6r4Tts7J_aSIgg".into(),
        label: "iPhone".into(),
    }
    };
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "push_subscribe",
        (phone("https://web.push.apple.com/owner"),),
    )
    .unwrap();
    assert!(update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "push_subscribe",
        (phone("https://attacker.example/collect"),),
    )
    .is_err());
    let mine =
        query::<ApiResult<Vec<PushDeviceView>>>(&pic, id, owner, "my_push_devices", ()).unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].service, "web.push.apple.com");
    assert!(pic
        .update_call(
            id,
            user("stranger"),
            "push_unsubscribe",
            candid::encode_one("https://web.push.apple.com/owner".to_string()).unwrap(),
        )
        .is_err());
    assert!(update::<ApiResult<bool>>(
        &pic,
        id,
        owner,
        "push_unsubscribe",
        ("https://web.push.apple.com/owner".to_string(),),
    )
    .unwrap());
    assert!(
        query::<ApiResult<Vec<PushDeviceView>>>(&pic, id, owner, "my_push_devices", ())
            .unwrap()
            .is_empty()
    );
}

/// Civil date (YYYY-MM-DD) for days since 1970-01-01.
fn civil(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[test]
fn staff_ask_for_a_shift_and_the_manager_approves_it() {
    use organization::shift_requests_api::*;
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
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let north = update::<ApiResult<u64>>(
        &pic,
        id,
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
    let (hr, manager, staff) = (user("hr"), user("manager"), user("staff"));
    grant(&pic, id, owner, hr, RoleKey::HrManager, company);
    grant(&pic, id, owner, manager, RoleKey::LocationManager, north);
    grant(&pic, id, owner, staff, RoleKey::Staff, north);
    update::<ApiResult<u64>>(
        &pic,
        id,
        hr,
        "save_person",
        (person("Ann", job(company, Some(north)), Some(staff)),),
    )
    .unwrap();

    let now = pic.get_time().as_nanos_since_unix_epoch();
    let day = civil((now / 86_400_000_000_000) as i64 + 3);
    let ask = ShiftAskInput::Slot(ShiftSlotInput {
        place_id: north,
        day: day.clone(),
        start_min: 9 * 60,
        end_min: 15 * 60,
        note: Some("Can cover the morning".into()),
    });
    let req = update::<ApiResult<u64>>(&pic, id, staff, "ask_for_shift", (ask,)).unwrap();
    let mine = query::<ApiResult<Vec<ShiftRequestView>>>(&pic, id, staff, "my_shift_requests", ())
        .unwrap();
    assert_eq!(mine.len(), 1);
    assert!(matches!(mine[0].status, ShiftRequestStatus::Pending));
    assert!(!mine[0].waiting_on.is_empty());

    // Staff can't approve, even their own.
    assert!(update::<ApiResult<()>>(
        &pic,
        id,
        staff,
        "decide_shift_request",
        (req, true, None::<String>)
    )
    .is_err());
    let queue = query::<ApiResult<Vec<ShiftRequestView>>>(
        &pic,
        id,
        manager,
        "shift_requests_to_approve",
        (),
    )
    .unwrap();
    assert_eq!(queue.iter().map(|r| r.id).collect::<Vec<_>>(), vec![req]);
    update::<ApiResult<()>>(
        &pic,
        id,
        manager,
        "decide_shift_request",
        (req, true, None::<String>),
    )
    .unwrap();
    let mine = query::<ApiResult<Vec<ShiftRequestView>>>(&pic, id, staff, "my_shift_requests", ())
        .unwrap();
    assert!(matches!(mine[0].status, ShiftRequestStatus::Approved));
    assert_eq!(mine[0].day, day);
}

#[test]
fn staff_change_when_they_can_work_and_the_manager_approves_it() {
    use organization::availability_api::*;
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
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let north = update::<ApiResult<u64>>(
        &pic,
        id,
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
    let (hr, manager, staff) = (user("hr"), user("manager"), user("staff"));
    grant(&pic, id, owner, hr, RoleKey::HrManager, company);
    grant(&pic, id, owner, manager, RoleKey::LocationManager, north);
    grant(&pic, id, owner, staff, RoleKey::Staff, north);
    update::<ApiResult<u64>>(
        &pic,
        id,
        hr,
        "save_person",
        (person("Ann", job(company, Some(north)), Some(staff)),),
    )
    .unwrap();

    let now = pic.get_time().as_nanos_since_unix_epoch();
    let from = civil((now / 86_400_000_000_000) as i64 + 7);
    let hours = AvailabilityDay::Hours {
        start_min: 9 * 60,
        end_min: 17 * 60,
    };
    let input = AvailabilityInput {
        effective_from: from.clone(),
        days: vec![
            hours,
            hours,
            hours,
            AvailabilityDay::Off,
            hours,
            AvailabilityDay::Any,
            AvailabilityDay::Any,
        ],
        max_week_min: Some(30 * 60),
        open_alerts: true,
        note: Some("Class on Thursdays".into()),
    };
    // Six days are refused.
    let mut short = input.clone();
    short.days.pop();
    assert!(
        update::<ApiResult<u64>>(&pic, id, staff, "ask_availability_change", (short,)).is_err()
    );
    let aid =
        update::<ApiResult<u64>>(&pic, id, staff, "ask_availability_change", (input,)).unwrap();
    let mine =
        query::<ApiResult<MyAvailabilityView>>(&pic, id, staff, "my_availability", ()).unwrap();
    assert_eq!(mine.pending.as_ref().map(|v| v.id), Some(aid));
    // Staff can't approve or read the place's availability.
    assert!(update::<ApiResult<()>>(
        &pic,
        id,
        staff,
        "decide_availability",
        (aid, true, None::<String>)
    )
    .is_err());
    assert!(query::<ApiResult<Vec<PersonAvailabilityView>>>(
        &pic,
        id,
        staff,
        "availability_at",
        (north, from.clone())
    )
    .is_err());
    let waiting =
        query::<ApiResult<Vec<AvailabilityView>>>(&pic, id, manager, "availability_to_approve", ())
            .unwrap();
    assert_eq!(waiting.iter().map(|v| v.id).collect::<Vec<_>>(), vec![aid]);
    update::<ApiResult<()>>(
        &pic,
        id,
        manager,
        "decide_availability",
        (aid, true, None::<String>),
    )
    .unwrap();
    let week = query::<ApiResult<Vec<PersonAvailabilityView>>>(
        &pic,
        id,
        manager,
        "availability_at",
        (north, from),
    )
    .unwrap();
    assert_eq!(week.len(), 1);
    assert_eq!(week[0].days[3], Some(AvailabilityDay::Off));
}

#[test]
fn staff_give_a_shift_to_a_coworker_who_accepts_and_the_manager_approves_it() {
    use organization::schedule_api::*;
    use organization::shift_swaps_api::*;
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
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let north = update::<ApiResult<u64>>(
        &pic,
        id,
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
    let (hr, manager, hannah, lily) = (user("hr"), user("manager"), user("hannah"), user("lily"));
    grant(&pic, id, owner, hr, RoleKey::HrManager, company);
    grant(&pic, id, owner, manager, RoleKey::LocationManager, north);
    grant(&pic, id, owner, hannah, RoleKey::Staff, north);
    grant(&pic, id, owner, lily, RoleKey::Staff, north);
    let hannah_id = update::<ApiResult<u64>>(
        &pic,
        id,
        hr,
        "save_person",
        (person("Hannah", job(company, Some(north)), Some(hannah)),),
    )
    .unwrap();
    let lily_id = update::<ApiResult<u64>>(
        &pic,
        id,
        hr,
        "save_person",
        (person("Lily", job(company, Some(north)), Some(lily)),),
    )
    .unwrap();

    let now = pic.get_time().as_nanos_since_unix_epoch();
    let day = civil((now / 86_400_000_000_000) as i64 + 4);
    let shift = update::<ApiResult<u64>>(
        &pic,
        id,
        manager,
        "save_shift",
        (ShiftInputView {
            id: None,
            place_id: north,
            person_id: hannah_id,
            day: day.clone(),
            start_min: 9 * 60,
            end_min: 17 * 60,
            confirm_license: None,
        },),
    )
    .unwrap();
    update::<ApiResult<u32>>(&pic, id, manager, "publish_schedule", (north, day.clone())).unwrap();

    // Hannah sees Lily as someone to give it to, and asks.
    let options =
        query::<ApiResult<Vec<SwapCoworkerView>>>(&pic, id, hannah, "shift_swap_options", (shift,))
            .unwrap();
    assert!(options.iter().any(|c| c.person_id == lily_id));
    let swap = update::<ApiResult<u64>>(
        &pic,
        id,
        hannah,
        "ask_shift_swap",
        (ShiftSwapInput {
            shift_id: shift,
            offer: ShiftSwapOffer::GiveTo { person_id: lily_id },
            note: Some("Family thing".into()),
        },),
    )
    .unwrap();
    // Nothing waits on the manager until Lily says yes.
    let queue =
        query::<ApiResult<Vec<ShiftSwapView>>>(&pic, id, manager, "shift_swaps_to_approve", ())
            .unwrap();
    assert!(queue.is_empty());
    let asks = query::<ApiResult<MyShiftSwapsView>>(&pic, id, lily, "my_shift_swaps", ()).unwrap();
    assert_eq!(asks.to_answer.len(), 1);
    let out =
        update::<ApiResult<ShiftSwapOutcome>>(&pic, id, lily, "answer_shift_swap", (swap, true))
            .unwrap();
    assert_eq!(out, ShiftSwapOutcome::Done);
    let queue =
        query::<ApiResult<Vec<ShiftSwapView>>>(&pic, id, manager, "shift_swaps_to_approve", ())
            .unwrap();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].sides[0].week_min, 8 * 60);
    // Staff can't approve.
    assert!(update::<ApiResult<ShiftSwapOutcome>>(
        &pic,
        id,
        lily,
        "decide_shift_swap",
        (swap, ShiftSwapDecision::Approve),
    )
    .is_err());
    update::<ApiResult<ShiftSwapOutcome>>(
        &pic,
        id,
        manager,
        "decide_shift_swap",
        (swap, ShiftSwapDecision::Approve),
    )
    .unwrap();
    let lily_shifts = query::<ApiResult<MyScheduleView>>(&pic, id, lily, "my_schedule", ())
        .unwrap()
        .shifts;
    assert_eq!(lily_shifts.len(), 1);
    assert_eq!(lily_shifts[0].id, shift);
    let hannah_shifts = query::<ApiResult<MyScheduleView>>(&pic, id, hannah, "my_schedule", ())
        .unwrap()
        .shifts;
    assert!(hannah_shifts.is_empty());
}

#[test]
fn a_manager_plans_repeating_shifts_around_a_closed_day_and_staff_confirm_the_week() {
    use organization::schedule_api::*;
    use organization::shift_requests_api::*;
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
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let north = update::<ApiResult<u64>>(
        &pic,
        id,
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
    let (hr, manager, hannah) = (user("hr"), user("manager"), user("hannah"));
    grant(&pic, id, owner, hr, RoleKey::HrManager, company);
    grant(&pic, id, owner, manager, RoleKey::LocationManager, north);
    grant(&pic, id, owner, hannah, RoleKey::Staff, north);
    let hannah_id = update::<ApiResult<u64>>(
        &pic,
        id,
        hr,
        "save_person",
        (person("Hannah", job(company, Some(north)), Some(hannah)),),
    )
    .unwrap();
    let today = (pic.get_time().as_nanos_since_unix_epoch() / 86_400_000_000_000) as i64;
    let closed = civil(today + 60);

    // The owner closes a day and lets staff ask only for open shifts; the
    // manager reads the rules but can't change them.
    let mut rules =
        query::<ApiResult<ScheduleRulesView>>(&pic, id, manager, "schedule_rules", (north,))
            .unwrap();
    assert!(!rules.can_change);
    rules.rules.any_requests = false;
    rules.rules.closed = vec![ClosedDayView {
        day: closed.clone(),
        name: "Inventory".into(),
    }];
    assert!(update::<ApiResult<()>>(
        &pic,
        id,
        manager,
        "set_schedule_rules",
        (north, rules.rules.clone()),
    )
    .is_err());
    update::<ApiResult<()>>(&pic, id, owner, "set_schedule_rules", (north, rules.rules)).unwrap();

    // Every day of the closed day's week: the check names the closed day and
    // adding is refused.
    let all = AddShiftsInput {
        place_id: north,
        person_id: Some(hannah_id),
        week_of: closed.clone(),
        weekdays: (0..7).collect(),
        start_min: 10 * 60,
        end_min: 18 * 60,
        break_min: 30,
        until: None,
        note: Some("Open the register".into()),
    };
    let checks =
        query::<ApiResult<ShiftChecksView>>(&pic, id, manager, "check_shifts", (all.clone(),))
            .unwrap();
    assert_eq!(checks.closed, vec![closed.clone()]);
    assert_eq!(checks.days.len(), 7);
    assert!(update::<ApiResult<Vec<u64>>>(&pic, id, manager, "add_shifts", (all, true)).is_err());

    // Tue, Thu and Sat from next week, repeating for three weeks, published.
    let next = AddShiftsInput {
        place_id: north,
        person_id: Some(hannah_id),
        week_of: civil(today + 7),
        weekdays: vec![1, 3, 5],
        start_min: 10 * 60,
        end_min: 18 * 60,
        break_min: 30,
        until: Some(civil(today + 7 + 20)),
        note: None,
    };
    let checks =
        query::<ApiResult<ShiftChecksView>>(&pic, id, manager, "check_shifts", (next.clone(),))
            .unwrap();
    assert!(checks.clashes.is_empty() && checks.closed.is_empty());
    let ids = update::<ApiResult<Vec<u64>>>(&pic, id, manager, "add_shifts", (next, true)).unwrap();
    assert_eq!(ids.len(), checks.days.len());
    assert!(ids.len() >= 9);

    // Hannah confirms her first week; the manager sees it.
    let first = query::<ApiResult<MyScheduleView>>(&pic, id, hannah, "my_schedule", ()).unwrap();
    assert_eq!(first.asks.len(), 1);
    assert!(first.asks[0].open_shifts && !first.asks[0].any_time);
    let day = first.shifts[0].day.clone();
    assert_eq!(first.shifts[0].break_min, 30);
    let n = update::<ApiResult<u32>>(
        &pic,
        id,
        hannah,
        "confirm_my_week",
        (day.clone(), true, None::<String>),
    )
    .unwrap();
    assert_eq!(n, 3);
    let c = query::<ApiResult<ScheduleConfirmationsView>>(
        &pic,
        id,
        manager,
        "schedule_confirmations",
        (north, day.clone()),
    )
    .unwrap();
    assert_eq!((c.people, c.confirmed), (1, 1));

    // Asking for any day and time is off at North.
    assert!(update::<ApiResult<u64>>(
        &pic,
        id,
        hannah,
        "ask_for_shift",
        (ShiftAskInput::Slot(ShiftSlotInput {
            place_id: north,
            day: civil(today + 30),
            start_min: 9 * 60,
            end_min: 17 * 60,
            note: None,
        }),),
    )
    .is_err());
}
