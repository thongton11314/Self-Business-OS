// Translates new and changed English interface text into Vietnamese (#273).
//
//   ANTHROPIC_API_KEY=... node scripts/translate-vi.mjs
//
// Finds the keys in src/i18n/en.json whose Vietnamese is missing or was made from
// older English (the FNV-1a hash in `source`), sends only those, with the
// glossary, to Claude, checks every answer (same keys, same {placeholders}, not
// empty), and writes src/i18n/vi.json once, at the end: a failed run changes
// nothing. Keys no longer in English are dropped. With nothing to translate it
// never calls Claude. Only interface strings and the glossary are sent, never
// user data. The key comes from the repo secret ANTHROPIC_TRANSLATE_KEY, capped
// at $10 a month by the owner (decision 0033).
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import path from "node:path";

const here = path.dirname(fileURLToPath(import.meta.url));
const EN = path.join(here, "../src/i18n/en.json");
const VI = path.join(here, "../src/i18n/vi.json");
const GLOSSARY = path.join(here, "../../docs/i18n/glossary.md");
const MODEL = "claude-opus-5-5";
const BATCH = 60;

/** Same hash as `sourceHash` in src/i18n/index.ts. */
export function sourceHash(text) {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return (h >>> 0).toString(16).padStart(8, "0");
}

/** Keys whose Vietnamese is missing or stale, in English order. */
export function todoKeys(en, vi) {
  return Object.keys(en).filter((k) => !vi[k] || vi[k].source !== sourceHash(en[k]));
}

const placeholders = (s) =>
  [...s.matchAll(/\{(\w+)\}/g)]
    .map((m) => m[1])
    .sort()
    .join(",");

/** Problems with one batch's answer; empty when it can be used. */
export function problems(asked, en, answer) {
  const out = [];
  if (!answer || typeof answer !== "object" || Array.isArray(answer)) return ["the answer is not a JSON object"];
  for (const k of asked) {
    const t = answer[k];
    if (typeof t !== "string" || t.trim() === "") out.push(`${k}: missing`);
    else if (placeholders(t) !== placeholders(en[k])) out.push(`${k}: placeholders {${placeholders(t)}} instead of {${placeholders(en[k])}}`);
  }
  for (const k of Object.keys(answer)) if (!asked.includes(k)) out.push(`${k}: not asked for`);
  return out;
}

/** The new catalog: existing order kept, new keys after, keys gone from English dropped. */
export function merged(en, vi, translated) {
  const next = {};
  for (const k of Object.keys(vi)) if (k in en) next[k] = translated[k] ? { text: translated[k], source: sourceHash(en[k]) } : vi[k];
  for (const k of Object.keys(translated)) if (!(k in next)) next[k] = { text: translated[k], source: sourceHash(en[k]) };
  return next;
}

function system(glossary) {
  return [
    "You translate the interface of Business OS, a back-office app for a small US business with Vietnamese-speaking staff, from English into Vietnamese.",
    'Follow the glossary exactly. Keep {placeholders} exactly as written, untranslated. Keep product names, the app name and "CPA" in English.',
    "Match the English's length and tone: short labels stay short; sentences stay plain and friendly. Use the polite, neutral register of Vietnamese business software.",
    "Keys ending in .one and .other are singular and plural forms; Vietnamese usually uses the same text for both.",
    "Answer with one JSON object mapping each key you were given to its Vietnamese text, and nothing else.",
    "",
    glossary,
  ].join("\n");
}

function parseAnswer(text) {
  const start = text.indexOf("{");
  const end = text.lastIndexOf("}");
  if (start < 0 || end < start) return undefined;
  try {
    return JSON.parse(text.slice(start, end + 1));
  } catch {
    return undefined;
  }
}

async function translateBatch(client, sys, en, keys) {
  const ask = Object.fromEntries(keys.map((k) => [k, en[k]]));
  let last = [];
  for (let attempt = 1; attempt <= 2; attempt++) {
    const note = attempt > 1 ? `\n\nYour last answer had these problems; fix them:\n${last.join("\n")}` : "";
    const res = await client.beta.messages.create({
      model: MODEL,
      max_tokens: 16000,
      output_config: { effort: "medium" },
      betas: ["server-side-fallback-2026-07-01"],
      fallbacks: "default",
      system: sys,
      messages: [{ role: "user", content: `Translate these interface strings:\n${JSON.stringify(ask, null, 2)}${note}` }],
    });
    if (res.stop_reason === "refusal") throw new Error(`Claude declined the batch starting at ${keys[0]}.`);
    if (res.stop_reason === "max_tokens") throw new Error(`The answer for the batch starting at ${keys[0]} was cut off.`);
    const text = res.content
      .filter((b) => b.type === "text")
      .map((b) => b.text)
      .join("");
    const answer = parseAnswer(text);
    last = problems(keys, en, answer);
    if (last.length === 0) return answer;
  }
  throw new Error(`The batch starting at ${keys[0]} still had problems after a retry:\n${last.join("\n")}`);
}

async function main() {
  const en = JSON.parse(readFileSync(EN, "utf8"));
  const vi = JSON.parse(readFileSync(VI, "utf8"));
  const todo = todoKeys(en, vi);
  const gone = Object.keys(vi).filter((k) => !(k in en));
  if (todo.length === 0) {
    if (gone.length > 0) writeFileSync(VI, JSON.stringify(merged(en, vi, {}), null, 2) + "\n");
    console.log(`Vietnamese is current; nothing sent to Claude.${gone.length ? ` Dropped ${gone.length} keys no longer in English.` : ""}`);
    return;
  }
  if (!process.env.ANTHROPIC_API_KEY) {
    throw new Error(
      `${todo.length} strings need Vietnamese, but there is no translation key. The owner adds it as the repo secret ANTHROPIC_TRANSLATE_KEY (docs/hosting-runbook.md, "Translation key").`,
    );
  }
  const { default: Anthropic } = await import("@anthropic-ai/sdk");
  const client = new Anthropic({ maxRetries: 4 });
  const sys = system(readFileSync(GLOSSARY, "utf8"));
  const translated = {};
  for (let i = 0; i < todo.length; i += BATCH) {
    const keys = todo.slice(i, i + BATCH);
    Object.assign(translated, await translateBatch(client, sys, en, keys));
    console.log(`Translated ${Math.min(i + BATCH, todo.length)} of ${todo.length}`);
  }
  writeFileSync(VI, JSON.stringify(merged(en, vi, translated), null, 2) + "\n");
  console.log(`Wrote ${todo.length} Vietnamese strings to src/i18n/vi.json.`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((e) => {
    console.error(`::error::${e.message}`);
    process.exit(1);
  });
}
