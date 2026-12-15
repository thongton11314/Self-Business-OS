# 0056. Remote and virtual-office teams: one work-style setting, remote jobs with a state and time zone

- Status: Accepted
- Approved: 2026-12-15 by the owner, on the decision card "Approve the remote and virtual-office mockups (boards 53 to 55)?" in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdHxMwXKYTwvkp8HdGxWKKTK) (option "Approve as drawn"), recorded in [#442](https://github.com/thongton11314/Self-Business-OS/issues/442). The owner asked for it on 2026-12-14 and said "Go ahead" on 2026-12-15.

## Decision

Mockup boards 53, 54 and 55 on the [Business OS mockups](https://claude.ai/artifact/1GyHynMzV7Bmc2aFsHgZTd) canvas are the design, as drawn.

| # | Topic | Answer |
|---|---|---|
| Q1 | How the business works | One setting for the whole business: **At our places**, **Remote or virtual office**, or **A mix**. Asked as setup step 2 and changeable any time in Admin, Business setup (owner and admins, audited). Until picked, it behaves as At our places, so installs from before it look as they did. Remote turns the Locations step into "Business address (optional)" on the head office (a registered agent, virtual office or mailbox address; never on the map) and takes Point of sale out of setup. |
| Q2 | Remote jobs | Each job is At a location or Remote. A remote job keeps a US state (required) and a time zone (from the state, changeable for states with two zones), and still belongs to a place for books and approvals (the head office by default). Its clock-ins, days and Monday-to-Sunday weeks use the job's time zone; overtime stays over 40 hours for the person's whole week. New jobs start as Remote when the business is Remote. No GPS, and no home address outside the sealed private details. |
| Q3 | Home and the Monday email | Remote and mixed businesses get a "Your team" card: remote people by state, everyone else by place, and how many are clocked in. Remote hides location health on Home and in the Monday email; mixed keeps it. At our places is unchanged. |
| Q4 | Payroll export | A `work_state` column: the remote job's state, else the state in the place's address (the head office's for company-wide jobs), blank when neither is known. |

## Why

Business OS was modelled on a business with several locations. An office-only or remote business already worked (addresses and locations are optional, a job can be company-wide, clock-in records the job not GPS), but setup, Home and the email still led with locations, nothing recorded which state a remote person works from (needed for multi-state payroll tax), and a remote person's week was cut on head-office time.

## Rejected alternatives

- Remote jobs keep the place's time zone and add only the state: offered on the card as "Approve without time zone change", not chosen.
- A per-company setting: one business per install (0022) and the owner's question was about the business as a whole; per job covers the mix.
- Tracking where people clock in from: not needed for any of the above, and a privacy cost.

## Consequences

- Task [#443](https://github.com/thongton11314/Self-Business-OS/issues/443) under Organization and access (#57). Migration 89 (`work_style`, and `job.work_mode`, `work_state`, `time_zone`).
- New methods `work_style`, `set_work_style` and `team_by_state`; `JobView` and `JobInputView` gain an optional `remote`. Backward compatible: no setup step was added to `SetupStepKey` (the frontend inserts the step), Point of sale is left out of `setup_progress` for remote businesses.
- One core read, `work_style::team_by_state`, serves Home, the endpoint, the Monday email and Ask's new `team_by_state` tool (0037). Counts only, no names; people are counted where the viewer has `people.read`, clocked-in only where they have `time.read`.
- The payroll file has one more column; the first upload to the provider should map or ignore it.
