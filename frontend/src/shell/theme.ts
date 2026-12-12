// Light and dark mode: follows the device until the person picks one. One shared
// value, so every switch on the screen shows the same state.
import { useSyncExternalStore } from "react";

export type Theme = "light" | "dark";
const KEY = "bos.theme";
const listeners = new Set<() => void>();
let current: Theme | undefined;

export function initialTheme(): Theme {
  const saved = localStorage.getItem(KEY);
  if (saved === "light" || saved === "dark") return saved;
  return window.matchMedia?.("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

export function applyTheme(t: Theme): void {
  current = t;
  document.documentElement.classList.toggle("dark", t === "dark");
  document.documentElement.style.colorScheme = t;
}

export function getTheme(): Theme {
  return (current ??= initialTheme());
}

export function saveTheme(t: Theme): void {
  localStorage.setItem(KEY, t);
  applyTheme(t);
  listeners.forEach((l) => l());
}

export function useTheme(): Theme {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    getTheme,
  );
}
