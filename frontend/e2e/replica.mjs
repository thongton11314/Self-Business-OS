// Playwright global setup (#51): a local replica with the organization canister
// (PocketIC live mode, `tests/integration/src/bin/e2e_replica.rs`), the test owner
// signed up as its owner, and this frontend built with the test sign-in and
// served on PREVIEW_PORT with /api proxied to the replica's gateway.
//
// Needs the organization Wasm built (scripts/build-organization.sh), the replica
// binary (cargo build -p integration-tests --bin e2e_replica) and POCKET_IC_BIN.
import { spawn, execFileSync } from "node:child_process";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { Ed25519KeyIdentity } from "@icp-sdk/core/identity";

export const PREVIEW_PORT = 4173;
const frontend = fileURLToPath(new URL("..", import.meta.url));
const replicaBin = process.env.E2E_REPLICA_BIN ?? fileURLToPath(new URL("../../target/debug/e2e_replica", import.meta.url));

function testOwner() {
  // Same seed as E2E_SEED_HEX in src/auth/e2e.ts: 32 bytes of 0x07.
  const seed = new Uint8Array(32).fill(7);
  return Ed25519KeyIdentity.generate(seed).getPrincipal().toText();
}

function firstLine(child) {
  return new Promise((resolve, reject) => {
    // Canister logs share stdout; the replica's own line starts with E2E_REPLICA.
    const rl = createInterface({ input: child.stdout });
    rl.on("line", (line) => {
      if (line.startsWith("E2E_REPLICA ")) resolve(line.slice("E2E_REPLICA ".length));
    });
    child.once("exit", (code) => reject(new Error(`e2e_replica exited with ${code}`)));
  });
}

export default async function setup() {
  const owner = testOwner();
  // Own process groups, so teardown stops npx's children too.
  // E2E_SCENARIO=1 opens the app on the real-world scenario (docs/scenario.md).
  // E2E_SCENARIO_UNTIL=YYYY-MM-DD carries the shops' days on to that date.
  const args = process.env.E2E_SCENARIO === "1" ? [owner, "--scenario"] : [owner];
  if (process.env.E2E_SCENARIO === "1" && process.env.E2E_SCENARIO_UNTIL) {
    args.push(`--until=${process.env.E2E_SCENARIO_UNTIL}`);
  }
  const replica = spawn(replicaBin, args, { stdio: ["ignore", "pipe", "ignore"], detached: true });
  const { gateway, organization } = JSON.parse(await firstLine(replica));
  // Specs that set up their own records call the canister directly (clock-check.spec.ts).
  process.env.E2E_ORGANIZATION = organization;

  execFileSync("npx", ["vite", "build", "--mode", "e2e", "--outDir", "dist-e2e"], {
    cwd: frontend,
    stdio: "inherit",
    env: { ...process.env, VITE_E2E: "1", VITE_ORGANIZATION_CANISTER_ID: organization },
  });
  const preview = spawn("npx", ["vite", "preview", "--outDir", "dist-e2e", "--port", String(PREVIEW_PORT), "--strictPort"], {
    cwd: frontend,
    stdio: "ignore",
    detached: true,
    env: { ...process.env, E2E_GATEWAY: gateway },
  });
  for (let i = 0; i < 100; i++) {
    try {
      if ((await fetch(`http://localhost:${PREVIEW_PORT}/`)).ok) break;
    } catch {
      /* not up yet */
    }
    await new Promise((r) => setTimeout(r, 200));
  }

  return async () => {
    for (const child of [preview, replica]) {
      try {
        process.kill(-child.pid, "SIGTERM");
      } catch {
        /* already gone */
      }
    }
  };
}
