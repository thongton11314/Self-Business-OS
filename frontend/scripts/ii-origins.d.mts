export const MAX_ORIGINS: number;
export function parseDomains(text: string): string[];
export function originsFor(frontendId: string | undefined, domains: string[]): string[];
export function writeFiles(root: string, env: string, dist: string): string[];
export const WAYS: string[];
export function callbacksFor(frontendId: string | undefined): string[];
export const APP_METADATA: { name: string; description: string; logo: string };
export function architectureFor(
  assistantId: string | undefined,
): { version: string; canisters: { id: string; name: string; role: string; description: string }[] } | null;
