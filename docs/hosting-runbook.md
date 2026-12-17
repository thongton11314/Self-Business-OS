# Business OS hosting runbook

This is how Business OS is built, hosted on the Internet Computer (ICP), and released. The steps marked **Owner** need the owner's own computer, keys, or money. Nobody else can do them, and no key or seed phrase ever goes into chat, email, or this repo.

## How it fits together

| Piece | Where | Who controls it |
|---|---|---|
| Code | GitHub, `thongton11314/Self-Business-OS` | Owner (admin). Claude opens PRs and may merge to `main` once CI passes |
| Tests | GitHub Actions `CI` on every PR and push | Required checks: **Rust**, **Frontend**, **Security** |
| Staging (test copy) | 4 canisters on the confidential subnet | Owner, the offline backup key, and the CI deploy key (staging only) |
| Production (live app) | 4 canisters on the confidential subnet | The owner and the offline backup key only. CI has no production key |

Canisters: `directory`, `organization` (the first organization; later, one per organization), `files`, and `frontend` (the web app, served by the certified static-site canister). The organization and files canisters find each other through the `PUBLIC_CANISTER_ID:<name>` canister environment variables icp-cli sets on every deploy (#79); nothing to configure by hand. If a deploy ever skips them, uploads fail with a clear error and nothing is stored.

Every canister lives on the **confidential (AMD SEV-SNP) subnet** `re2t4-faa75-v3vhk-kdmdr-uyrkl-aik2l-ixd6u-p3fyr-zlfkc-6c5af-zae`, where node operators cannot read memory. The ICP dashboard API confirmed it as `confidential` with 7 nodes on 2026-12-11. `scripts/create-canisters.sh` always creates canisters there.

### Release flow

```
PR ──CI (Rust, Frontend, Security)──► merge to main ──► Deploy staging (automatic, $2/month cap)
                                                          │
             tag vX.Y.Z (or run "Release") ◄──────────────┘
                     │   only if CI (with Reproducible build) passed on main
                     ▼   and staging deployed that exact commit
     Reproducible build, same hashes as staging + published GitHub release
                     │
         Owner reads the release notes and hashes  ◄── GitHub emails watchers
                     │
                     ▼
   Owner runs scripts/deploy-production.sh vX.Y.Z on their own computer
   (rebuilds, compares hashes, freezes, snapshots, upgrades, verifies, smoke-tests, unfreezes)
```

### Notifications (email)

GitHub sends these emails, so no extra mail service is needed:

- **Failed builds and deploys:** turn this on under GitHub → Settings → Notifications → System → Actions → "Only notify for failed workflows", with Email checked.
- **Release notes:** on the repo page, click Watch → Custom → Releases.

---

## One-time setup

### 0. Tools on your computer (Owner)

- Git, the [GitHub CLI](https://cli.github.com/) (`gh auth login`), Docker, and Node.js 22 or later.
- The ICP CLI: `npm install -g @icp-sdk/icp-cli@1.10.0 @icp-sdk/ic-wasm@1.0.0`
- Clone the repo: `gh repo clone thongton11314/Self-Business-OS && cd Self-Business-OS`
- Nothing else: production builds run inside the pinned Docker image, which already has the WASI SDK and wasi2ic that the organization canister's SQLite needs.

### 1. GitHub settings (Owner, about 1 minute)

Done on 2026-12-11 (applied by hand in the GitHub settings pages). Re-run this only if the settings are ever lost:

```bash
scripts/setup-github.sh
```

It does the following:
- Protects `main`: PRs are required, the Rust, Frontend and Security checks must pass, history stays linear, and force pushes and deletion are blocked. Admins (you) can still bypass in an emergency.
- Creates the **staging** environment, which only deploys from protected branches.
- Creates the **production** environment. It runs only for `v*` tags and for `main`. It has no required reviewer, because that rule needs GitHub Enterprise on a private repo. Your gate is that only you can run the production deploy.
- Sets the `STAGING_MONTHLY_CYCLES_CAP` variable to 1.45T cycles, about $2.

<details><summary>Doing it by clicking instead</summary>

1. Settings → Branches → Add branch ruleset (or classic rule) for `main`: require a pull request (0 approvals), require the status checks `Rust`, `Frontend` and `Security` with "up to date" on, require linear history, block force pushes and deletion.
2. Settings → Environments → New environment `staging`: Deployment branches = Protected branches.
3. Settings → Environments → New environment `production`: Deployment branches and tags = Selected: tag `v*`, branch `main`.
4. Settings → Secrets and variables → Actions → Variables → New: `STAGING_MONTHLY_CYCLES_CAP` = `1450000000000`.
</details>

### 2. Your controller identities (Owner)

Controllers can upgrade, stop, or delete a canister, so these are the most important keys.

**Main identity:** your Internet Identity, protected by a passkey.

```bash
icp identity link web owner          # opens id.ai in your browser; sign in with your passkey
icp identity principal --identity owner
```

If the sign-in session expires, run `icp identity reauth owner`. The principal stays the same.

**Backup identity**, kept offline so a lost device never locks you out:

```bash
icp identity new owner-backup --storage password
```

1. Write the printed **seed phrase** on paper and store it somewhere safe, such as a safe or a bank box. Never photograph it or type it into a website or chat.
2. Note its principal: `icp identity principal --identity owner-backup`
3. Optional, for true offline storage: once the seed phrase is safe, run `icp identity delete owner-backup`. Re-create it when needed with `icp identity import owner-backup --read-seed-phrase`.

You can share the two **principals** (they look like `abcde-...-cai`). They're public. Seed phrases and PEM files are not.

### 3. Staging deploy key for GitHub Actions (Owner, about 2 minutes)

This key can only deploy to staging and can be revoked anytime. It goes straight from your computer into a GitHub secret, and never into chat.

```bash
export ICP_HOME="$(mktemp -d)"                     # throwaway workspace
icp identity new staging-deployer --storage plaintext >/dev/null
icp identity principal --identity staging-deployer  # note this principal
gh secret set ICP_STAGING_DEPLOYER_PEM --env staging -R thongton11314/Self-Business-OS \
  < "$ICP_HOME/identity/keys/staging-deployer.pem"
rm -rf "$ICP_HOME"; unset ICP_HOME                 # the only copy is now in GitHub
```

The seed phrase printed to `/dev/null` is discarded on purpose. If the key is ever lost, make a new one.

### 4. Fund cycles (Owner, spends money)

Canisters pay for compute and storage in cycles, which you convert from ICP tokens. 1T cycles costs about $1.35.

```bash
icp identity account-id --identity owner      # send ICP here from your exchange or wallet
icp token balance -n ic --identity owner
icp cycles mint --icp <amount> -n ic --identity owner
icp cycles balance -n ic --identity owner
```

What to load the first time:

| For | Cycles | About |
|---|---|---|
| Staging: 4 canisters × 1T | 4.1T | $5.50 one-time; the monthly cap of $2 then applies |
| Production: 4 canisters × 2T | 8.2T | $11 one-time |
| Reserve (6 months of production running costs) | 2T+ | $3+, and grows with data |

Creating a canister costs about $0.70 or less. The rest of each canister's cycles stays as its balance. Storage costs about $13.70 per GiB per year.

### 5. Create the canisters (Owner, spends cycles)

```bash
# Staging: you + backup + CI deploy key
scripts/create-canisters.sh staging owner <backup-principal> <staging-deployer-principal>

# Production: you + backup only
scripts/create-canisters.sh production owner <backup-principal>
```

The script asks you to type the environment name before it spends anything. When it finishes, commit the canister ID files through a PR:

```bash
git checkout -b chore/canister-ids
git add .icp/data/mappings/ && git commit -m "Add canister IDs" && git push -u origin HEAD
gh pr create --fill
```

You can also paste the IDs into chat. **Canister IDs are public**, and Claude can open the PR.

Once those files are on `main`, deploy staging from Actions, **Deploy staging**, **Run workflow** (big updates only, [0052](decisions/0052-staging-deploys-for-big-updates.md)). The staging app is at `https://<frontend-canister-id>.icp0.io`.

---

## Everyday operations

### Ship to production

1. Make sure staging looks right.
2. Start a release: Actions → **Release** → Run workflow → version `v0.2.0`, or push a tag (`git tag v0.2.0 && git push origin v0.2.0`). Claude may start releases when a feature is done.
   The Release workflow first checks the commit (#43, `scripts/release-gate.sh`): CI must have passed on `main` with the **Reproducible build** job, and **Deploy staging** must have deployed that exact commit successfully in the last 30 days (a deploy the budget guard refused doesn't count). It then rebuilds and stops unless its Wasm hashes equal the ones staging runs. If staging hasn't run the commit yet (it deploys once per phase), press **Deploy staging** → Run workflow, check it, then release. Docs-only commits skip Reproducible build, so release the newest commit where it ran. From the button, no tag is created when the check fails; for a pushed tag, delete it (`git push --delete origin v0.2.0`) and tag a commit that passed.
3. When the Release workflow finishes, open the release on GitHub and read the notes and hashes. Nothing reaches production until you run the next step.
4. On your computer:
   ```bash
   git checkout main && git pull
   scripts/deploy-production.sh v0.2.0 owner
   ```
   What it does (#35):
   1. Checks that the tag is on `main` and the release is published, rebuilds it in the pinned Docker image, and stops if any hash differs from what CI built. It builds the frontend and refuses a bundle that contains the test sign-in (#51), and refuses to run with a `frontend/.env*` file present (security review #48).
   2. Turns on the read-only freeze (writes refused with a read-only message, timer jobs paused), stops the directory, organization and files canisters, and snapshots every canister. The frontend keeps running and shows "Business OS is being updated" while the backends are stopped.
   3. Upgrades (it never reinstalls, so data is kept) and checks the on-chain module hashes. **Any mismatch stops the script with an error and asks whether to roll back now.**
   4. Starts the backends still frozen, runs the smoke test, then lifts the freeze.

   The app is read-only for the few minutes this takes. If the app was already frozen for an incident, run it with `KEEP_FROZEN=1` so it stays frozen afterwards.

**Snapshots kept.** Each snapshot is named by the release it was taken before, in a log on your computer: `~/.business-os/production-snapshots.tsv` (tag, canister, snapshot id, time, kept or deleted). Directory, organization and frontend keep the last 3, so after two bad deploys in a row the snapshot from before the first is still there (ICP allows 10 per canister). The files canister keeps one only through its own upgrade and deletes it once the hashes and smoke test pass, because receipts make it large. The script only ever deletes snapshots that this log recorded; if a canister reaches ICP's limit of 10 with others, it stops and says which to delete.

**If it is interrupted** (network error, laptop closed), run the same command again. A re-run of the same tag reuses the snapshots it already took, so they still hold the state from before the release, and carries on from the upgrade.

**If a canister won't stop**, the script starts the others again, lifts the freeze and exits without upgrading anything. Try again in a few minutes.

**Dry run on staging** (test plan for #35, with your own identity): `BOS_ENV=staging scripts/deploy-production.sh v0.2.0 owner`, then `BOS_ENV=staging scripts/rollback-production.sh v0.2.0 owner`. The staging log is `~/.business-os/staging-snapshots.tsv`. The next CI deploy to staging puts `main` back. **Staging drill in the cloud (#244):** Actions → **Staging drill** → Run workflow runs the same logic on staging with the real icp-cli and the CI staging key (`scripts/staging-drill.sh`), so nobody's computer is needed. It takes the Wasm staging already runs (the newest Deploy staging artifact), checks the hashes, freezes, stops and snapshots the backends, upgrades them to the same Wasm, verifies, smoke-tests, then rolls back with `scripts/rollback-production.sh`, deletes the drill snapshots, and runs `scripts/export-nightly.sh` into a temporary folder if staging's export key is set (skipped otherwise). It ships nothing new and costs about one staging backend upgrade plus the snapshots; the staging monthly cap applies, and it never runs alongside a staging deploy. Writes made to staging during the few minutes of the drill are rolled back. If the drill fails, it starts the backends, lifts the freeze and deletes its snapshots (a failed rollback keeps them). To remove snapshots an older run left behind (#250), run it with **delete leftover snapshots** ticked; only drills take snapshots on staging. What it can't cover: the release and tag checks at the start of `deploy-production.sh` (they need a real release tag, which only you create) and the production keys themselves. The deploy and rollback logic is also tested in CI against a fake icp-cli (`scripts/test-production-scripts.sh`): hash mismatch, two bad deploys, pruning, a canister that won't stop, an interrupted re-run.

### Roll back

```bash
scripts/rollback-production.sh v0.3.0 owner
```

This restores production to the snapshots taken just before `v0.3.0` was deployed: directory, organization and frontend (and files, if its upgrade snapshot still exists, which is only when that deploy did not finish). It checks that every one of those snapshots still exists before it changes anything, so it restores all of them or none. The snapshots come back frozen, so nothing is written until the smoke test passes and the freeze is lifted. Anything written since that deploy is lost, so use it for a broken release, not for undoing a single mistake.

After a finished deploy the files canister keeps its data and code on rollback: its interface stays backward compatible, and receipts uploaded since are simply no longer referenced.

### Check health and cycles

```bash
icp canister status -e production --identity owner     # cycles, memory, module hash, controllers
scripts/smoke-test.sh production --identity owner
icp canister top-up <canister> --amount 1t -e production --identity owner
```

Admin, Operations shows the organization canister's cycles, burn per day (the typical day from one sample a day over the last week: days with a top-up or an upgrade are left out, and a one-off burst does not set it; #477), days left, database, stable memory and heap, with alerts at 90 and 30 days (#73). The files and directory canisters are still checked with the commands above.

#### Automatic top-up of the organization canister (#331)

Off until the owner turns it on in Admin, Operations, Automatic top-up (decision [0039](decisions/0039-release-2-job-sites-top-up-ask-what-if.md), board 41). Only the owner sees or changes it, and saving needs a code from the owner's authenticator app confirmed in the last 15 minutes.

- **Funding.** The owner sends ICP from their wallet to the organization canister's principal (its default ICP ledger account), shown on the card. Claude never funds it, turns it on or tops up.
- **When.** Every hour, if days left (from the daily samples) are below the owner's threshold and this month's top-ups plus one more stay within the monthly limit, the canister pays the per-top-up amount to the cycles minting canister (`rkp4c-7iaaa-aaaaa-aaaca-cai`) for its own cycles: `icrc1_transfer` on the ICP ledger (`ryjl3-tyaaa-aaaaa-aaaba-cai`) to the CMC's account with this canister's subaccount and the memo "TPUP", then `notify_top_up`. The code can pay no other account.
- **Safety.** The transfer is recorded as pending with its block before the notify; a notify that fails or is still processing is retried next hour with the same block, so ICP is never paid twice or lost. A refund from the CMC closes the pending top-up. Each top-up, skip (limit reached, account too low, at most once a day) and failure is audited (`topup.*`) and emailed to the owner.
- **Only the organization canister.** The files and directory canisters, and staging, are still topped up by hand as above.

The organization canister also answers two health queries (#42). Both return aggregates only: no names, contact details or outside services' error text.

- `metrics` (the owner, admins and controllers) returns:
  - cycles and memory;
  - update calls by method since the last upgrade (calls, errors, total and largest instruction count; kept in memory, so they start again at each upgrade, and queries aren't counted because a query can't change state);
  - every table's row count, and whether each company's posted journals balance;
  - each outside feed's last run and whether it has an error;
  - the email queue;
  - denied calls in the last 24 hours.
- `invariants` (controllers only, also while frozen) returns whether the books balance, the companies that don't, every table's row count and the schema version. The smoke test compares it before and after a deploy.

The deploy scripts call `scripts/table-counts.sh` before upgrading (production: once frozen, so no write lands in between) and pass the counts to `scripts/smoke-test.sh --before FILE`. The smoke test fails if any company's books don't balance or if any table has fewer rows than before; in production that stops the deploy, keeps the app frozen and offers the rollback. The row comparison is skipped when the old release didn't answer `invariants`, and the whole invariants check is skipped (with a note) after a rollback to a release from before it. CI tests how the smoke test reads the reply (`scripts/test-invariants.sh`) and the deploy and rollback paths against the fake icp (`scripts/test-production-scripts.sh`).

```bash
icp canister call organization metrics '()' -e production --identity owner
icp canister call organization invariants '()' -e production --identity owner
```

### Freeze the app (incident response, step 1)

The owner freezes from Admin, Operations: every change is refused with a read-only message, reads keep working, and timer jobs (emails, Square reads, bank feeds, reminders, the digest) pause until the freeze is lifted; connection tests and new uploads are refused too (#196). If the owner's sign-in may be the problem, a controller can do the same:

```bash
icp canister call organization freeze_by_controller '(true, opt "incident")' -e production --identity owner
icp canister call organization freeze_by_controller '(false, null)' -e production --identity owner
```

Both are audited (`ops.freeze`, `ops.unfreeze`).

### Locked out of authenticator codes (#288)

If the owner loses the phone with their authenticator app, another owner resets their codes in Admin, Access review. A sole owner asks a controller, with the owner's principal (shown on Me):

```bash
icp canister call organization reset_codes_by_controller '("<owner principal>")' -e production --identity owner
```

The owner then sets up a new app on Me. The reset is audited (`mfa.reset`) and the owner is emailed.

### Encrypted export (backups)

Exports are encrypted to the owner's [age](https://age-encryption.org) public key. Once, on the owner's computer: `age-keygen -o business-os-export-key.txt` prints the public key (`age1...`); paste it into Admin, Operations, Backups, and keep the key file offline with the backup identity. Admin, Operations, Download encrypted export saves `business-os-YYYY-MM-DD.db.age`; open it with `age -d -i business-os-export-key.txt business-os-YYYY-MM-DD.db.age > business-os.db` (a SQLite file). The canister copies the database once per export and seals it 1 MiB at a time as the browser downloads, so the plaintext never leaves ICP; the run's key is dropped when the download ends or after 24 hours. Exports keep working while the app is frozen. Very large databases (over a few GB) will need a stepwise copy; that is not needed yet.

### Nightly encrypted export (Owner, #227)

Decision [0029](decisions/0029-release-gate-and-nightly-export.md) #3. Once the export key is set (Admin, Operations, Backups), a script on your computer saves the same encrypted export as the Admin button, every night, to your cloud drive folder:

```bash
scripts/export-nightly.sh owner ~/path/to/cloud-drive/business-os
```

It calls the organization canister's controller-only export (`start_export_by_controller`, `export_chunk_by_controller`, `finish_export_by_controller`; anyone who isn't a controller is refused), checks the size and that it's an age file, and saves `business-os-production-YYYY-MM-DD.db.age`. The plaintext never leaves the canister, so the folder only ever holds files that open with your private key. It keeps the newest 30 (`BOS_EXPORT_KEEP`). An interrupted run saves nothing and ends the export; the next run starts fresh. Each run is in the audit trail as `ops.export` by your controller principal, and it works while the app is frozen.

Schedule it once a night with your computer's scheduler, signed in with the controller identity (`icp identity reauth owner` if the sign-in expired):

- macOS or Linux, `crontab -e`: `30 2 * * * cd ~/Self-Business-OS && scripts/export-nightly.sh owner ~/path/to/cloud-drive/business-os >> ~/business-os-backups/nightly.log 2>&1`
- Windows: Task Scheduler, a daily task that runs the same command in WSL or Git Bash.

Try it on staging first: `BOS_ENV=staging scripts/export-nightly.sh owner /tmp/bos-test`, then open the file with `age -d -i business-os-export-key.txt <file> > test.db`.

### Weekly offsite backup (Owner, #34)

Decision [0017](decisions/0017-pre-production-review-answers.md) #3: ICP snapshots sit on the same subnet and a controller can delete them, so once a week you keep a copy off ICP. On your computer:

```bash
BACKUP_AGE_RECIPIENT=age1...  BACKUP_OFFSITE_DIR=~/path/to/cloud-drive/business-os \
  scripts/backup-snapshots.sh owner
```

- It freezes the app (read-only for a minute or two), records each backend's `health()`, stops, snapshots and restarts each canister in turn, lifts the freeze, then downloads every snapshot to `~/business-os-backups/production/<date>/` with a `SHA256SUMS` manifest. The backup snapshots are then deleted from ICP, so release snapshots keep their slots.
- Interrupted? Run the same command again: it reuses the snapshots and resumes the download.
- With `BACKUP_AGE_RECIPIENT` (the same `age1...` public key as the export) and `BACKUP_OFFSITE_DIR` (your cloud drive folder) it also writes `business-os-production-<date>.tar.age` there. The drive only ever holds encrypted files; the private key stays offline with the backup identity. Without them the copy stays on your computer only.
- Check a backup any time: `cd ~/business-os-backups/production/<date> && sha256sum -c SHA256SUMS`.
- The nightly encrypted export is below.

### Restore drill, every quarter (Owner, #34)

Decision 0017 #4: drills never use staging, which the CI key controls. Each drill restores a backup into a new canister that only you and the offline backup key control, checks it, and deletes it (about 1T cycles, ~$1.35; most of it comes back on delete).

```bash
scripts/restore-drill.sh ~/business-os-backups/production/<date> <backup-principal> owner
```

It checks the manifest, creates the drill canister on the confidential subnet with exactly those two controllers, uploads and loads the organization snapshot, starts it, and compares its `health()` (name, version, schema version, audit event count) with what production reported when the backup was taken. On success it deletes the drill canister; on failure it leaves it and prints the delete command. Add a line to the log below. The trial-balance check joins when #42 adds a controller invariant check. Needs the backup key from #33.

**Checklist each quarter:** run the weekly backup, run the drill on it, open the latest `.tar.age` from the cloud drive with your private key (`age -d -i business-os-export-key.txt <file> | tar -t`), and log the result.

| Date | Backup | Result | Notes |
|---|---|---|---|
| | | | First drill: on staging data before go-live (`BOS_ENV=staging scripts/backup-snapshots.sh owner`, then the drill), then once on production after go-live |

### Staging budget

`scripts/staging-budget-guard.sh` runs before every staging deploy. It compares this month's cycle use across the staging canisters with `STAGING_MONTHLY_CYCLES_CAP` and skips the deploy once the cap is reached. Each run's summary shows what's been spent. A rise since the last deploy counts as a top-up and moves the month's baseline up, so topping up never hides earlier spend (#155). The CI key can't top up canisters or create new ones, so staging can never spend more than you loaded into it.

### Staging deploys and Candid breaks

`icp deploy` refuses an upgrade whose Candid interface would break existing clients, for example a new case in a variant that an existing method returns. CI compares each PR with `main` so such a change fails there first (#346). When the owner approves a break, `build/staging-candid-break-until` holds a UTC time (ISO 8601); until then `scripts/staging-deploy.sh` deploys with `--yes` and the run shows a warning. After it the check applies again. Changing the file needs the owner's review (CODEOWNERS). Production deploys don't read it.

### Staging deploys: when the owner asks, or every 20 merges

Decision [0052](decisions/0052-staging-deploys-for-big-updates.md) (it replaced once per phase, 0041, and hourly, 0024). A merge to `main` doesn't deploy staging; CI on `main` validates it instead, on a local replica, with screenshots in the run's `screenshots-<sha>` artifact. Staging deploys by itself once 20 merges have landed on `main` since the last deploy (after CI on `main` passes). Otherwise it deploys only when the owner asks, normally for a big update; Claude never dispatches it on its own: Actions, **Deploy staging**, **Run workflow** with a reason, or `gh api -X POST repos/thongton11314/Self-Business-OS/actions/workflows/deploy-staging.yml/dispatches -f ref=main -f 'inputs[reason]=...'`. The run skips if staging deployed in the last 24 hours, unless **urgent** is ticked (`-f 'inputs[urgent]=true'`). Each deploy costs about 40 to 70B cycles on staging (measured 2026-12-15, [hosting-incidents.md](hosting-incidents.md)). Each deploy reuses the build image CI cached. After it, the **Smoke test staging** job opens the live app in a phone and a desktop browser (sign-in screen and accessibility scan, nobody signs in) and fails the run if it breaks (#188). Run it yourself with `STAGING_URL=https://<frontend-id>.icp0.io npm run e2e:staging` in `frontend/`.

### Cycles monitoring

The **Cycles monitor** workflow ([cycles-monitor.yml](../.github/workflows/cycles-monitor.yml), also on demand from the Actions tab) runs `scripts/cycles-monitor.sh` for staging every 6 hours and for production once a day (07:43 UTC). For each canister it reads cycles, idle burn and memory, measures the real burn since the last run, and works out days left above the freezing reserve (staging 30 days, production 180). For each backend it reads the Wasm heap from the public `health()` query and compares it with the canister's Wasm memory limit (staging 512 MiB, production 3 GiB). It opens or updates **[Platform] Staging cycles alert** or **[Platform] Production cycles alert** (labeled `needs-owner`, assigned to you) when:

- a canister has fewer days left above its reserve than 14 (staging) or 60 (production),
- it burns over 5 times its idle rate and over 0.5T a day,
- a backend's heap is over 70% of its Wasm memory limit, or
- status couldn't be read for two days in a row (a single failed read only fails the run, and GitHub emails you; see Notifications).

It comments and closes the issue when things are healthy again.

When the alert opens:
1. Low: top up the canister named in the table (`icp canister top-up <canister> --amount 1t -e <env> --identity owner`, or from the NNS app). Keep a few hundred billion cycles above the reserve in the organization canister; an upgrade prepays its instruction limit.
2. Spike: something runs with nothing to do (the #151 email timer was one). Look at the canister's logs (`icp canister logs <canister> -e <env> --identity owner`), log it in [hosting-incidents.md](hosting-incidents.md), and fix it with a test.
3. Heap: the canister is filling its Wasm memory (production also warns the canister itself at 512 MiB left). Log it as an incident; the fix is a code change (a cache or leak), not a bigger limit.
4. Unreadable: check the monitor key is still a status viewer of every canister (below), and that `ICP_MONITOR_PEM` is set.

Staging uses the staging deploy key (already a staging controller). **Production uses a read-only monitor key** (decision [0017](decisions/0017-pre-production-review-answers.md) #5, #40): a status viewer with no controller rights, so if it leaks it can read cycles, memory, module hash and controllers, and nothing else. It can't upgrade, stop, top up or change any canister. Until it exists the production job notes that it skipped. Once the production canisters exist, on your computer (you create the key; Claude never handles private keys):

```bash
icp identity new monitor --storage plaintext            # a key used only for this
MONITOR=$(icp identity principal --identity monitor)
for c in directory organization files frontend; do
  icp canister settings update "$c" -e production --identity owner --add-status-viewer "$MONITOR"
done
icp canister status -e production --identity monitor     # should list all four, with cycles
icp identity export monitor > monitor.pem                # paste into GitHub, then delete it
```

Paste `monitor.pem` into the repo's **Settings, Secrets and variables, Actions, New repository secret** named `ICP_MONITOR_PEM`, then delete the file (`rm monitor.pem`) and the identity (`icp identity delete monitor`). Run the **Cycles monitor** workflow from the Actions tab to check the production job reads all four. To revoke it: `--remove-status-viewer "$MONITOR"` on each canister and delete the secret. Costs and past incidents: [hosting-incidents.md](hosting-incidents.md).

### Revoke the CI deploy key

```bash
for c in directory organization files frontend; do
  icp canister settings update "$c" -e staging --identity owner --remove-controller <staging-deployer-principal>
done
gh secret delete ICP_STAGING_DEPLOYER_PEM --env staging -R thongton11314/Self-Business-OS
```

To issue a new key, repeat step 3 and add it with `--add-controller`.

### First owner sign-in

A new organization has no owner until a controller invites one (#69).

**Staging, from GitHub (no laptop needed, #120):** open the repo's **Actions** tab, pick **Create staging owner invite**, press **Run workflow**, type `INVITE` and run it. When it finishes, download the **owner-invite** artifact from the run page and open the link inside on the device you'll sign in with. It runs as the CI staging deploy key (already a staging controller). The code is masked in the log and never written to the summary, and the artifact is deleted after 1 day; the repo is private, so only people with access can download it. Once an owner exists the canister refuses new invites, so the button stops working.

**Production, or staging from a terminal:** a controller runs:

```bash
icp canister call organization create_owner_invite '()' -e staging --identity owner   # or -e production
```

It returns a 64-character code that works once, for 24 hours. Send the owner `https://<frontend-canister-id>.icp0.io/welcome#<code>` (staging: `https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io/welcome#<code>`). They sign in with a passkey, name the business and pick its time zone, and become the owner. A new invite cancels the old one; once an owner exists no invite can be made.

### Run the real-world scenario on staging (#431)

Only when the owner asks: it writes a quarter of made-up business into the staging organization and spends about 2 to 3.5T staging cycles. Actions → **Scenario on staging** → Run workflow, one stage at a time ([scenario.md](scenario.md#on-staging-431)):

1. **principal**: the summary shows the runner's sign-in ID. The owner gives it the Admin role at the organization in the app; it starts 24 hours later.
2. **setup**, a day later: companies, places, titles, business lines, everyone's invite.
3. **quarter**, a day after that (3 to 4 hours): the quarter's records and the checks, then the invariants.

It runs as the CI staging deploy key only to derive the scenario people's keys and to read the invariants ([0062](decisions/0062-staging-scenario-keys-from-the-deploy-key.md)); the people are app sign-ins, never controllers. To stop it for good, take the runner's Admin role away in the app. Rotating the deploy key changes every scenario person.

### Staging: make someone an owner at once (0087)

Only when the owner asks, and on staging only. The new owner signs in once and gets access first (for example a Staff invite). An open ownership handover between the same two people that ends the same way is finished by the run; any other open handover is cancelled first (Admin, Owner). Then Actions → **Staging: make owner now** → Run workflow: **from** is the current owner's sign-in ID (on Me), **to** is the new owner's (or `handover` for the person in the current owner's open handover), **then** is `admin` (the current owner becomes a Global Admin) or `owner` (both stay owners). It builds the staging-tools variant from the commit staging runs, upgrades the organization canister to it, makes the call, then puts back the module staging ran before and checks its hash (two upgrades, about 60 to 120B cycles). It needs staging to run a build from after #667; if not, run Deploy staging first. Every owner is emailed and the change is audited. Production has no such call ([0087](decisions/0087-staging-only-make-owner-now.md)).

### Assistant gateway (#522, #677, decision 0085)

`canisters/assistant` lets the owner's own Claude or ChatGPT read the app through DFINITY's ICP connector ([assistant-notes.md](design/assistant-notes.md#outside-assistants-522)). It is in the **staging** environment only (`icp.yaml`); production and customer installs keep their four canisters until the owner approves it there. `canisters_for <env>` in `scripts/config.sh` reads each environment's list from `icp.yaml`, so the smoke test, cycles monitor, "Add staging controller" and `create-canisters.sh` include it on staging and nowhere else.

**On staging it exists:** `5foel-aqaaa-aaaay-aaf4a-cai`, created 2026-12-17 by staging's main canister with the **Staging: create assistant gateway** workflow (below, [0093](decisions/0093-staging-main-canister-creates-the-gateway.md)), 1T cycles, the same controllers as the other staging canisters. Its id is in `.icp/data/mappings/staging.ids.json`, so every staging deploy installs it with the others and the frontend publishes `/.well-known/ic-architecture` listing only it. Then turn on Admin › Integrations › Outside assistants.

### Staging: create the assistant gateway (0093)

Once, and on staging only. Staging must run a build from after #697 (if not, run Deploy staging first). Actions → **Staging: create assistant gateway** → Run workflow, type `CREATE`. Staging's organization canister creates the gateway on its own subnet with 1T cycles from its own balance (plus the fee, about 0.5T) and the same controllers it has: you, your NNS principal, the backup and the CI key. It first checks that all four staging canisters have exactly that set and stops if not. Like 0087, it upgrades to the staging-tools build for the one call and puts back the module staging ran before. It refuses if the gateway already exists or the organization canister would keep under 2T. The run summary shows the new id: add it as `assistant` in `.icp/data/mappings/staging.ids.json` (the #677 PR), merge, and the next Deploy staging installs it. In the NNS app, link the new id under Canisters to see its cycles ([0093](decisions/0093-staging-main-canister-creates-the-gateway.md)).

### Add a staging controller from GitHub (#124)

To let another of your own principals control staging (for example your NNS app ID, so you can see balances and top up from a phone, [0021](decisions/0021-owner-nns-principal-controls-staging.md)): open **Actions**, pick **Add staging controller**, press **Run workflow**, paste the principal and run it. It runs as the CI deploy key and only adds; existing controllers stay. In the NNS app, open Canisters and link each staging canister by its ID (`.icp/data/mappings/staging.ids.json`) to see its cycles and add more.

### Change the owner later

In the app, the Owner role moves only by the ownership handover (Admin, Owner): both people confirm their email on Me first, both enter an authenticator code, and the change happens 72 hours after acceptance ([0042](decisions/0042-owners-only-by-handover-with-confirmed-email.md)). Nobody can be invited or granted Owner directly. The hosting controllers are separate and move as follows.

Add the new owner's principal as a controller on every canister with `--add-controller`, confirm they can run `icp canister status`, and then remove the old principal with `--remove-controller`. Always keep at least two controllers. For two-person approval later, the plan is a multi-approval wallet such as DFINITY's Orbit.

### New customer install (Owner, spends cycles, #126)

Each business gets its own separate install: its own four canisters, data, owner and cycles, with nothing shared ([0022](decisions/0022-one-business-per-install.md), [0032](decisions/0032-customer-installs-deploy-like-production.md)). An install is set up like production and only you deploy it. Run these on your own computer, signed in as your controller identity:

1. **Create it.** Pick a short neutral name (2 to 30 lowercase letters, digits and dashes, such as `acme-bakery` or `c02`). The name is public because it goes into `icp.yaml`, so use a code if the customer's name should stay private. Then choose how many cycles each canister starts with. There is no default. `2t` matches production: about $2.70 per canister, so about $11 for the four, of which ICP keeps about $0.70 per canister as the creation fee.

   ```bash
   scripts/new-install.sh acme-bakery owner <backup-principal> --cycles 2t
   ```

   - The script adds the install to `icp.yaml` with production's settings.
   - It shows your balance and asks you to type the name before it spends anything.
   - It then creates the canisters on the confidential subnet, with you and your backup as the only controllers.
   - If it stops part way, for example because cycles ran low, it lists what exists. Top up and run the same command again: it creates only what is missing and never touches another install.
2. **Commit** `icp.yaml` and `.icp/data/mappings/<name>.ids.json` through a PR. Claude can open it if you paste the IDs. If the install will have its own custom domains, add them in `frontend/domains/<name>.txt` (see Custom domain below).
3. **Deploy the current release** with the same script and checks as production:

   ```bash
   BOS_ENV=acme-bakery scripts/deploy-production.sh v1.2.3 owner
   ```

   Its frontend is built from its own mapping, so its sign-in origins name only this install (#252).
4. **Invite its owner:**

   ```bash
   scripts/install-owner-invite.sh acme-bakery owner
   ```

   The link goes into `~/.business-os/acme-bakery-owner-invite.txt`, which only you can read, and is never printed. Send it to the customer privately and delete the file. It works once, within 24 hours.
5. **Watch its cycles.** Run `scripts/cycles-monitor.sh acme-bakery --identity owner` now and then. It uses production's thresholds. The daily GitHub monitor covers staging and production only.

Every later release goes to each install the same way: `BOS_ENV=<name> scripts/deploy-production.sh <tag> owner`. Rollback works the same way: `BOS_ENV=<name> scripts/rollback-production.sh <tag> owner`.

### Hand an install over to a buyer

Do this only when the buyer asks to run the install themselves, for example after buying it outright. Until then, you stay the controller and run its releases.

1. **Ask for the buyer's principals.** You need two: their main identity and an offline backup, made as in step 2 of One-time setup. Never take their keys or seed phrases, only the principals.
2. **Add their principals as controllers** on all four canisters:

   ```bash
   icp canister settings update <canister> -e <name> --identity owner --add-controller <buyer-principal> --add-controller <buyer-backup>
   ```

   Ask them to run `icp canister status <canister> -e <name> --identity <theirs>` on each canister to confirm it works.
3. **Agree on cycles.** Whatever cycles are left in the canisters go with them. From now on, the buyer tops up, from the NNS app or `icp canister top-up`.
4. **Check the app owner.** The Owner signed in inside the app is separate from the canister controllers. Hand the app's Owner role over in the app (Admin, Owner; #326): the current owner starts, the buyer accepts with an authenticator code, and it takes effect 72 hours later. Move the canister controllers separately, as above. For a fresh install, make sure the buyer's own person is the one who accepted the install's owner invite.
5. **Remove your access, only once they ask:**

   ```bash
   icp canister settings update <canister> -e <name> --identity owner --remove-controller <your-backup> --remove-controller <your-principal>
   ```

   Remove your principal last, in a separate command, after `icp canister status` shows theirs. Keep at least two controllers at every step.
6. **Clean up the repo.** Remove the install's entry from `icp.yaml`, its mapping and any domains file in a PR. The canisters keep running under the buyer, and the IDs stay in git history.

### Custom domain (later)

Start on the free `icp0.io` address. Before staff join, a custom domain can be pointed at the frontend canister (see the ICP custom domains guide).

Phones sign in by leaving for Internet Identity and coming back, not in a second tab (#416): the return pages are `/auth/<way>`, and Internet Identity only returns to a page listed in `/.well-known/ii-auth-callbacks` on that address. The same build step writes that list with the install's own `icp0.io` return pages only (served as JSON, cross-origin, `no-store`, see `_headers`). The app reads the list and uses the redirect only where its own page is on it, so on a custom domain phones keep the popup until that domain's return pages are added to the list.

Internet Identity's own screen shows the app's name and logo, not just its address (#421): the same build step writes `/.well-known/ii-app-metadata` (`APP_METADATA` in `frontend/scripts/ii-origins.mjs`: name of 40 characters or fewer, description of 120 or fewer, logo `/icon-512.png`). Internet Identity reads it from the sign-in address (`derivationOrigin`) cross-origin, and the logo must be a PNG, JPEG, WebP, GIF or AVIF on that same address, 1 MiB or smaller. `_headers` serves both with `Access-Control-Allow-Origin: *`. One invalid field and Internet Identity ignores the whole file, falling back to the bare address; sign-in still works either way.

Sign-in keeps working on a new address because Internet Identity derives everyone's principal for the frontend canister's own `icp0.io` address, whatever address they open (`derivationOrigin`, #37). When someone signs in from another address, Internet Identity checks that address is listed in `/.well-known/ii-alternative-origins`, which the frontend serves as JSON (see `_headers`). The build writes that file for the environment it builds (`frontend/scripts/ii-origins.mjs`, #252): the install's own `ic0.app` address plus its custom domains, never another install's. Otherwise whoever controls one install (staging's CI key, say) could sign people in under another install's principals. To add a custom domain to an install:

1. Add the host, one per line, to `frontend/domains/<environment>.txt` (for example `frontend/domains/production.txt`), and point its DNS at that install's frontend canister as the ICP custom domains guide says. The build writes it into that install's `ic-domains` and alternative origins (9 custom domains at most; a bad line stops the build).
2. Merge, let staging deploy if it's staging's domain (otherwise release), sign in on both addresses and check the **Me** screen shows the same Sign-in ID on both.

Never remove the `icp0.io` address's canister or change `derivationOrigin`: every grant is keyed by the principal it gives.

---

## Secrets and keys

| Secret | Lives in | Purpose | Rotation |
|---|---|---|---|
| Owner identity (Internet Identity passkey) | Your device or passkey manager | Controls staging and production | Passkeys can be added and removed in id.ai |
| Backup identity seed phrase | Paper, offline | Recovery controller | Only if exposed: create a new one, swap controllers |
| `ICP_STAGING_DEPLOYER_PEM` | GitHub secret, `staging` environment only | CI deploys to staging; the manual **Create staging owner invite**, **Add staging controller** and **Scenario on staging** workflows (the last derives the scenario people's app keys from it, [0062](decisions/0062-staging-scenario-keys-from-the-deploy-key.md)); the **Cycles monitor** (reads status only) | Anytime: step 3, then swap controllers |
| `GH_PROJECT_KEY` | GitHub repo secret (Actions) | `Project board` workflow adds and moves cards on project 15. Classic token owned by the owner with only the `project` scope (fine-grained tokens can't reach a user-owned project). No code, secret or canister access | Before it expires: make a new classic token at github.com/settings/tokens/new with only `project` ticked, save it over the secret, then delete the old token |
| `GITHUB_TOKEN` | Issued by GitHub per run | Draft and publish releases | Automatic |

Rules: no keys in the repo (`.gitignore` blocks `*.pem`, `.env*` and seed files), no keys in chat, and production keys never touch CI.

### The repo is public ([0026](decisions/0026-public-repo.md))

Anyone can read the code, history, issues and PRs, and open a PR from a fork. What keeps that safe:

- History was scanned when it went public (2026-12-13, all 78 commits): no keys, tokens, PEM files, seed phrases or personal data.
- No workflow uses `pull_request_target` (GitHub blocks it on public repos by default; `Label PR` and `Project board` use `pull_request`). A fork's PR gets only read-only jobs with no secrets: `CI quick / Quick` and `Metadata` (runs the base branch's script). `Label PR`, `Start full checks` and `Project board` skip fork PRs.
- `ICP_STAGING_DEPLOYER_PEM` is only in the `staging` environment, which only protected branches (`main`) can use. Production keys never touch CI.
- Workflows don't put PR titles, bodies or branch names into `${{ }}` inside `run:` or scripts (pass them through `env:`).

Owner settings to keep on (Settings → ...):

- **Actions → General → Fork pull request workflows**: "Require approval for all external contributors".
- **Code security**: Secret scanning and Push protection on (free for public repos).
- **Environments → production**: add yourself as a Required reviewer (free on public repos), so a production deploy also needs your click in GitHub.
- **Rules → Rulesets → New tag ruleset** for `v*`: restrict creations, updates and deletions to you (bypass list), so only you can create release tags (security review #48, decision 0028). The deploy script also refuses a tag that isn't on `main`.

## Reproducible builds

`build/Dockerfile` pins every input: base images by digest, Rust via `rust-toolchain.toml`, crates via `Cargo.lock`, npm packages via `package-lock.json`, icp-cli 1.10.0 and ic-wasm 1.0.0, recipe versions in `icp.yaml`, and for the organization canister's SQLite the WASI SDK 27 (checked by SHA-256 in `scripts/install-wasi-sdk.sh`) and wasi2ic 0.2.16. Builds run from `git archive HEAD` at fixed paths, so the same commit gives the same Wasm hashes on any machine:

```bash
scripts/reproducible-build.sh                         # writes artifacts/ and SHA256SUMS
scripts/reproducible-build.sh --verify path/to/SHA256SUMS
```

Compare those hashes with `icp canister status` (module hash) to prove what is running on ICP.
