#!/usr/bin/env bash
# Nightly encrypted export (decision 0029 #3, #227). Run by the owner's
# scheduler on their own computer, signed in with a controller identity.
#
#   scripts/export-nightly.sh [owner-identity] [folder]
#
# Asks the organization canister for the same encrypted export as Admin,
# Operations (age, to the owner's export key; audited as ops.export), downloads
# it 1 MiB at a time and saves business-os-<env>-YYYY-MM-DD.db.age in the folder
# (default ~/business-os-backups/<env>/exports; point it at your cloud drive).
# The plaintext never leaves the canister, so the folder only holds files that
# open with your private key. Keeps the newest 30 files (BOS_EXPORT_KEEP).
#
# An interrupted run leaves no half file: the next run starts a fresh export.
# Needs icp-cli and Node.js (both in the runbook's step 0). BOS_ENV as for the
# deploy script (production by default).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/config.sh
source scripts/production-lib.sh

ID="${1:-owner}"
DIR="${2:-$HOME/business-os-backups/$BOS_ENV/exports}"
KEEP="${BOS_EXPORT_KEEP:-30}"
mkdir -p "$DIR"
umask 077
out="$DIR/business-os-$BOS_ENV-$(date -u +%Y-%m-%d).db.age"
part="$out.part"
rm -f "$DIR"/*.part

# The first `blob "..."` in a Candid text reply, as raw bytes on stdout.
blob() {
  node -e '
    const t = require("fs").readFileSync(0, "utf8");
    const m = t.match(/blob\s+"((?:[^"\\]|\\.)*)"/s);
    if (!m) { process.stderr.write("no blob in the reply\n"); process.exit(1); }
    const s = m[1], out = [];
    for (let i = 0; i < s.length; i++) {
      const c = s[i];
      if (c !== "\\") { out.push(...Buffer.from(c, "utf8")); continue; }
      const n = s[++i];
      if (/[0-9a-fA-F]/.test(n)) { out.push(parseInt(s.substr(i, 2), 16)); i++; continue; }
      const esc = { n: 10, r: 13, t: 9, "\"": 34, "\x27": 39, "\\": 92 }[n];
      if (esc === undefined) { process.stderr.write("unknown escape \\" + n + "\n"); process.exit(1); }
      out.push(esc);
    }
    process.stdout.write(Buffer.from(out));
  '
}
field() { grep -oE "(^|[^a-z_])$1 = [0-9_]+" | head -n1 | grep -oE '[0-9_]+$' | tr -d _; }

reply="$(icpe canister call organization start_export_by_controller '()' --output candid 2>&1)" || {
  echo "$reply" >&2
  die "the export didn't start."
}
grep -q "Ok" <<<"$reply" || die "the export didn't start: $(tr '\n' ' ' <<<"$reply")"
run="$(field id <<<"$reply")"
chunks="$(field chunks <<<"$reply")"
size="$(field file_bytes <<<"$reply")"
[[ -n "$run" && -n "$chunks" && -n "$size" ]] || die "couldn't read the export run from: $reply"

finish() { icpe canister call organization finish_export_by_controller "($run : nat64)" >/dev/null 2>&1 || true; }
trap 'finish; rm -f "$part"' EXIT

blob <<<"$reply" >"$part"
for ((i = 0; i < chunks; i++)); do
  icpe canister call organization export_chunk_by_controller "($run : nat64, $i : nat32)" --query --output candid | blob >>"$part"
done

got="$(wc -c <"$part" | tr -d ' ')"
[[ "$got" == "$size" ]] || die "downloaded $got bytes, expected $size; nothing saved."
head -c 21 "$part" | grep -q '^age-encryption.org/v1' || die "the file isn't an age file; nothing saved."
mv "$part" "$out"
finish
trap - EXIT

# Keep the newest $KEEP exports.
find "$DIR" -maxdepth 1 -name "business-os-$BOS_ENV-*.db.age" -type f | sort | head -n "-$KEEP" | while read -r f; do rm -f "$f"; done
echo "Saved $out ($got bytes, encrypted to your export key)."
