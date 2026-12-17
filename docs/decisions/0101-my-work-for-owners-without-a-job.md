# 0101. My work shows for every Owner and Global Admin, job or not

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the project chat: asked "Do you want me to make it show for every owner and admin, even without a job?", answered "Yeah, should be"; issue [#731](https://github.com/thongton11314/Self-Business-OS/issues/731)
- Amends #458 (the switch showed only for people with a current job)

## Decision

1. The Business / My work switch on Home shows for every Owner and Global Admin, even with no job. Managers and other roles still need a current job; staff see My work only, as before.
2. My work with no job shows "No job on file yet", what My work will show, and an **Add my job** button that opens the person on Team (`/admin/people?person=<id>`). Training, announcements and For you still show.
3. For someone with no job at all, whoever manages people where that person has access (the owner, a Global Admin, HR there) sees **Add job** on their Team record. Adding the job is checked at the job's place as for anyone.

## Why

The owner and the co-owner couldn't find the switch, because neither had a job record. The owner expects the top roles to always reach their own side of the app.

## Rejected alternatives

- Keep the switch for people with a job only: the owner said it doesn't make sense.
- Show My work empty with no job: nothing to do there and no way forward.

## Consequences

- Code: `home/WorkSwitch.tsx` `isTop`, `pages/TodayPage.tsx` `ClockCard` `addJob`, `pages/PeoplePage.tsx` `personFromLink`, `people.rs` `Reach::reaches_member` (sets `can_manage` for people with no jobs). No Candid or migration change.
