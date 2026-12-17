// Writes this install's Internet Identity alternative origins file (#252, #37)
// and its sign-in return pages (ii-auth-callbacks, #416)
// into the build, for the environment icp-cli builds (ICP_CLI_ENVIRONMENT).
//
// The app signs everyone in under its own frontend canister's icp0.io address
// (derivationOrigin, src/config.ts). Internet Identity lets another address use
// that only if the icp0.io address lists it here. Each install lists only its
// own: the canister's ic0.app address and the custom domains in
// frontend/domains/<env>.txt (one host per line). Never another install's, or
// whoever controls that install could sign people in as users of this one.
// A build with no canister mapping (local, CI, the release build) lists none.
//
// Usage: node frontend/scripts/ii-origins.mjs [distDir]
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

/** Internet Identity reads at most 10 alternative origins. */
export const MAX_ORIGINS = 10;

const HOST = /^(?=.{1,253}$)([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$/;
const CANISTER_ID = /^[a-z0-9]{5}(-[a-z0-9]{5}){3}-[a-z0-9]{3}$/;

/** Custom domains from a domains file: one host per line, # comments. */
export function parseDomains(text) {
  const hosts = text
    .split("\n")
    .map((l) => l.replace(/#.*/, "").trim().toLowerCase())
    .filter(Boolean);
  for (const h of hosts) {
    if (!HOST.test(h)) throw new Error(`"${h}" is not a bare host name (like books.example.com)`);
  }
  return [...new Set(hosts)];
}

/** The alternative origins for a frontend canister and its custom domains. */
export function originsFor(frontendId, domains) {
  if (!frontendId) return [];
  if (!CANISTER_ID.test(frontendId)) throw new Error(`"${frontendId}" is not a canister id`);
  const list = [`https://${frontendId}.ic0.app`, ...domains.map((d) => `https://${d}`)];
  if (list.length > MAX_ORIGINS) {
    throw new Error(`Internet Identity reads ${MAX_ORIGINS} origins at most; this install has ${list.length}`);
  }
  return list;
}

/** The sign-in ways, each with its own return page (src/auth/ways.ts). */
export const WAYS = ["google", "apple", "microsoft", "passkey"];

/**
 * The pages Internet Identity may send a phone back to after sign-in (#416):
 * this install's own icp0.io return pages only. Internet Identity reads the
 * list from the address a sign-in returns to and accepts only exact matches on
 * that address, so other addresses keep the popup.
 */
export function callbacksFor(frontendId) {
  if (!frontendId) return [];
  if (!CANISTER_ID.test(frontendId)) throw new Error(`"${frontendId}" is not a canister id`);
  return WAYS.map((w) => `https://${frontendId}.icp0.io/auth/${w}`);
}

/**
 * What Internet Identity shows on its own screen while someone signs in
 * (ii-app-metadata, #421): our name and logo instead of a bare address, so staff
 * see the app they meant to open. The logo must be a raster image on this same
 * origin; one bad field makes Internet Identity ignore the whole file.
 */
export const APP_METADATA = {
  name: "Business OS",
  description: "Sign in to your team's app with your Google, Apple or Microsoft account.",
  logo: "/icon-512.png",
};

/**
 * The agent manifest (#522, decision 0085), served at
 * /.well-known/ic-architecture: DFINITY's ICP connector reads and calls only
 * the canisters an app lists here. We list one, the `assistant` gateway, which
 * offers Ask's read tools as the signed-in person; the organization, files and
 * directory canisters are never listed. Null (no file) until the gateway exists
 * on this network, so the connector can reach nothing.
 * Spec: https://docs.internetcomputer.org/guides/frontends/service-discoverability/
 */
export function architectureFor(assistantId) {
  if (!assistantId) return null;
  if (!CANISTER_ID.test(assistantId)) throw new Error(`"${assistantId}" is not a canister id`);
  return {
    version: "1.0.0",
    canisters: [
      {
        id: assistantId,
        name: "assistant",
        role: "backend",
        description:
          "Business OS assistant gateway: reads the business's books, bills, bank, sales and team as the signed-in person, with their access. Read-only. Call get_api_doc() first.",
      },
    ],
  };
}

/** Reads the environment's mapping and domains and writes the files into dist. */
export function writeFiles(root, env, dist) {
  const mapping = join(root, ".icp/data/mappings", `${env}.ids.json`);
  const ids = existsSync(mapping) ? JSON.parse(readFileSync(mapping, "utf8")) : {};
  const frontendId = ids.frontend;
  const domainsFile = join(root, "frontend/domains", `${env}.txt`);
  const domains = existsSync(domainsFile) ? parseDomains(readFileSync(domainsFile, "utf8")) : [];
  if (domains.length > 0 && !frontendId) throw new Error(`${env} has custom domains but no frontend canister yet`);
  const origins = originsFor(frontendId, domains);
  const dir = join(dist, ".well-known");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "ii-alternative-origins"), JSON.stringify({ alternativeOrigins: origins }) + "\n");
  writeFileSync(join(dir, "ii-auth-callbacks"), JSON.stringify({ callbacks: callbacksFor(frontendId) }) + "\n");
  writeFileSync(join(dir, "ii-app-metadata"), JSON.stringify(APP_METADATA) + "\n");
  if (domains.length > 0) writeFileSync(join(dir, "ic-domains"), domains.join("\n") + "\n");
  const architecture = architectureFor(ids.assistant);
  if (architecture) writeFileSync(join(dir, "ic-architecture"), JSON.stringify(architecture, null, 2) + "\n");
  return origins;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
  const env = process.env.ICP_CLI_ENVIRONMENT || "local";
  const dist = process.argv[2] ?? join(root, "frontend/dist");
  try {
    const origins = writeFiles(root, env, dist);
    console.log(`ii-alternative-origins for ${env}: ${origins.length ? origins.join(", ") : "none"}`);
  } catch (e) {
    console.error(`ii-origins: ${e.message}`);
    process.exit(1);
  }
}
