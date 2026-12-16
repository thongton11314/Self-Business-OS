# 0080. Training programs and announcements under People › Training

- Status: Accepted
- Approved: 2026-12-16 by the owner, in the project thread (decision card "Approve the training and announcements mockups, boards 107 to 114?", option "Approve as drawn"); recorded on #624
- Builds on joining and leaving ([0075](0075-joining-and-leaving-progress.md)), documents to sign (#588), licenses (#587), Needs you ([0078](0078-tasks-folded-into-needs-you.md)) and phone notifications ([0064](0064-phone-notifications-web-push.md)). Moves "training records" out of Later in the design doc.

## Decision

Staff training becomes **People › Training**: an admin builds a program from short steps, publishes it, and it lands by company, place and job title on each person's phone, with progress tracked per place. Plain announcements use the same publish flow. Mockups: boards 107 to 114 on the [streamlined experience canvas](https://claude.ai/artifact/3y5w3VjGAgB4wM7FXpugBt); images in [design/training-2026-12-16](../design/training-2026-12-16/); research in [training-research-2026-12-16.md](../design/training-research-2026-12-16.md).

| Board | What | Build issue |
|---|---|---|
| 107 | People › Training: programs, who each is for, status, done counts, templates, who can publish | #625 |
| 108 | Build a program: ordered steps (Read, Watch a video link, Quiz, Show a manager, Sign), audience by company, place and job title, due date from the start date, repeat every N months | #625 |
| 109 | Publish: audience count, "small fix" or "everyone does it again", one email, one phone notification and a Training due card per person | #625 |
| 110, 111 | Staff phone: Training due and announcements on Today, Me › Training, one step at a time, quiz tries, sign-off waits | #626 |
| 112 | Training › Progress: people by program per place, manager sign-off, late, expired, CSV for inspections | #627 |
| 113 | Joining steps that tick themselves, sign-offs and late items in Needs you, a warning on the schedule, an Ask tool | #627 |
| 114 | Training › Announcements: short news with "I've read it", read counts and Remind | #628 |

The owner's approval takes every pick shown on the boards:

- The menu name is **Training**. Business setup › Programs keeps promotions, campaigns and loyalty ([0013](0013-owner-insights-and-growth.md)).
- **Who publishes:** Global Admin and owner to any company, place or job title, or all at once; HR within the companies they cover; managers for their own place only. Managers, HR and the owner sign off "Show a manager" steps for their places.
- **Videos are links** (YouTube or Vimeo), not uploads.
- **Missing or expired training warns** the manager when scheduling, like an expired license; it never blocks clock-in.
- **Training time is paid:** done while clocked in, or the minutes go on the timesheet for approval.
- **Announcements ship with training**, not later.

Build order: #625 after #588 (the Sign step reuses document signing), then #626 and #628, then #627.

## Why

The owner asked how to publish training such as Nail technician requirements, tool safety, conduct and company rules so staff see it in their portal, whether a Global Admin can push it, and how staff are told. 7shifts, Connecteam, Trainual, Homebase, Gusto, Rippling and BambooHR all use the same loop: build from small steps, publish, assign by role and place, do it on a phone, sign off skills, renew before it lapses. Reusing the approved joining, licenses, documents and Needs you pieces keeps one place for each kind of work.

## Rejected alternatives

- Call it Programs: the word already means promotions and loyalty in Business setup and Insights.
- Upload videos into the app: storage cycles for files that free video sites host well.
- Block clock-in until training is done (Rippling can): can leave a shift uncovered; same reasoning as 0075.
- Announcements later: they need the same audience and notification code, so building them together costs little.
- A paid course catalog (Gusto, BambooHR): spends money per course; templates and links to free state courses come first.

## Consequences

- New tables for programs, versions, steps, assignments, progress, sign-offs and announcements; migrations take the next free numbers when built.
- One core training progress function for the Progress page, an endpoint and an Ask tool ([0037](0037-ai-ready-and-easy-navigation.md)).
- Each publish sends one email and at most one web push per person and phone, never one per step (cycles: one outcall per notification, [icp-playbook.md](../icp-playbook.md)).
- The staff phone bar gains a Training slot; joining templates (#591) gain "Finish program" items that tick themselves.
- The live design doc's "Later: training records" is now planned; refresh its snapshot when the live doc is next updated.
