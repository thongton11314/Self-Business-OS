// A US address's time zone from its state (#545, board 60b). States split across
// zones take the zone most of their people live in; the owner can change it.

const BY_STATE: Record<string, string> = {
  AL: "America/Chicago",
  AK: "America/Anchorage",
  AZ: "America/Phoenix",
  AR: "America/Chicago",
  CA: "America/Los_Angeles",
  CO: "America/Denver",
  CT: "America/New_York",
  DE: "America/New_York",
  DC: "America/New_York",
  FL: "America/New_York",
  GA: "America/New_York",
  HI: "Pacific/Honolulu",
  ID: "America/Boise",
  IL: "America/Chicago",
  IN: "America/Indiana/Indianapolis",
  IA: "America/Chicago",
  KS: "America/Chicago",
  KY: "America/New_York",
  LA: "America/Chicago",
  ME: "America/New_York",
  MD: "America/New_York",
  MA: "America/New_York",
  MI: "America/Detroit",
  MN: "America/Chicago",
  MS: "America/Chicago",
  MO: "America/Chicago",
  MT: "America/Denver",
  NE: "America/Chicago",
  NV: "America/Los_Angeles",
  NH: "America/New_York",
  NJ: "America/New_York",
  NM: "America/Denver",
  NY: "America/New_York",
  NC: "America/New_York",
  ND: "America/Chicago",
  OH: "America/New_York",
  OK: "America/Chicago",
  OR: "America/Los_Angeles",
  PA: "America/New_York",
  RI: "America/New_York",
  SC: "America/New_York",
  SD: "America/Chicago",
  TN: "America/Chicago",
  TX: "America/Chicago",
  UT: "America/Denver",
  VT: "America/New_York",
  VA: "America/New_York",
  WA: "America/Los_Angeles",
  WV: "America/New_York",
  WI: "America/Chicago",
  WY: "America/Denver",
  PR: "America/Puerto_Rico",
};

/**
 * The zone for an address like "408 W Davis St, Dallas, TX 75208, USA", if it
 * names a state and the zone is one the app offers (or the nearest one it does).
 */
export function zoneForAddress(address: string, offered: readonly string[]): string | undefined {
  const m = /,\s*([A-Z]{2})\s+\d{5}(?:-\d{4})?\s*(?:,\s*(?:USA|United States))?\s*$/.exec(address.trim());
  const zone = m ? BY_STATE[m[1]] : undefined;
  if (!zone) return undefined;
  if (offered.includes(zone)) return zone;
  // Indiana, Detroit and Boise share the clock of a zone the app may list under another name.
  const same: Record<string, string> = { "America/Indiana/Indianapolis": "America/New_York", "America/Detroit": "America/New_York", "America/Boise": "America/Denver" };
  return same[zone] && offered.includes(same[zone]) ? same[zone] : undefined;
}
