// Runs the frontend tests the way a busy CI machine schedules React (#603).
// React's scheduler normally renders, commits and runs effects in one go on a
// fast machine. Under load it yields between those steps, so a test can act
// after the screen changed but before React's effects ran. This makes React
// yield after every task and come back 4 ms late, which turns those timing
// flakes into failures every time.
//
// It patches node_modules/scheduler for the run and puts it back after.
// Usage: node scripts/test-busy-ci.mjs [vitest args, e.g. a test file]
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";

const file = createRequire(import.meta.url).resolve("scheduler/cjs/scheduler.development.js");
const original = readFileSync(file, "utf8");
const patches = [
  // Yield after each task, not only once 5 ms have passed.
  ["currentTask.expirationTime > currentTime &&\n                    shouldYieldToHost()", "currentTask.expirationTime > currentTime &&\n                    (busyRan++ > 0 || shouldYieldToHost())"],
  ["startTime = currentTime;\n        var hasMoreWork = !0;", "startTime = currentTime;\n        var busyRan = 0;\n        var hasMoreWork = !0;"],
  // Come back late, as on a loaded machine.
  ["localSetImmediate(performWorkUntilDeadline);", "localSetTimeout(performWorkUntilDeadline, 4);"],
];
let patched = original;
for (const [from, to] of patches) {
  if (!patched.includes(from)) {
    console.error(`React's scheduler changed and this script no longer fits it: can't find\n${from}`);
    process.exit(2);
  }
  patched = patched.replace(from, to);
}
writeFileSync(file, patched);
let status = 1;
try {
  // The late timer can fire after a test file's page is gone ("window is not
  // defined"): that is this script's doing, not a failing test, so it is ignored.
  status = spawnSync("npx", ["vitest", "run", "--dangerouslyIgnoreUnhandledErrors", ...process.argv.slice(2)], { stdio: "inherit" }).status ?? 1;
} finally {
  writeFileSync(file, original);
}
process.exit(status);
