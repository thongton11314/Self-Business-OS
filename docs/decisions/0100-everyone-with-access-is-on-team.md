# 0100. Everyone with access is on Team: add your name at sign-in

- Status: Accepted
- Approved: 2026-12-17 by the owner, in the [project thread](https://claude.ai/code/project/chan_01J8fZ5sNX2g3d8Gyj3PLRSd?thread=cmsg_01J8fZ5sNX2g3d8Gyj3PLRSdR77i3CXfSpEff9RbMWuCqJ): decision card "How should people with access but no Team record get recorded?", option "Ask for name at sign-in", after reporting that Team search couldn't find the owner or Thanh ("seem like the data doesn't record"); issue [#727](https://github.com/thongton11314/Self-Business-OS/issues/727)
- Amends #389 (adding yourself to the directory was optional)

## Decision

1. Anyone with access who has no Team (directory) record is asked for their name, and optionally a work phone, the next time they open the app. The app opens once they've added it. Their confirmed email becomes their work email, as before (0042).
2. This covers owners, Global Admins, admins, CPAs and anyone else holding a grant without a job record. People HR already added are unaffected.
3. While the business is frozen nothing can be saved, so they get the old banner instead and use the app as usual.
4. People with access but no job show on Team as "Has access, no job on file" (#725), and Team search finds them.

## Why

Team and Team search only know people who have a directory record. Owners and admins got one only if they chose to add themselves on Me, so the owner and a co-owner were missing from Team. Only the person can give their own name and phone.

## Rejected alternatives

- List people with access but no record by sign-in email and short ID: no name to show, and someone else would have to type it.
- Leave it optional: the gap the owner reported stays.

## Consequences

- Code: `shell/Shell.tsx` `mustJoin` and `JoinStep` (the form is `people/MyPicture.tsx` `JoinDirectory`, saving through `join_directory`). No canister, Candid or migration change.
- Staging and production get it with their next deploy; existing members without a record see the step on their next visit.
