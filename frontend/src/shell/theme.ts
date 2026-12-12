// Light and dark mode: follows the device until the person picks one.
export type Theme = "light" | "dark";
const KEY = "bos.theme";

export function initialTheme(): Theme {
  const saved = localStorage.getItem(KEY);
  if (saved === "light" || saved === "dark") return saved;
  return window.matchMedia?.("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

export function applyTheme(t: Theme): void {
  document.documentElement.classList.toggle("dark", t === "dark");
  document.documentElement.style.colorScheme = t;
}

export function saveTheme(t: Theme): void {
  localStorage.setItem(KEY, t);
  applyTheme(t);
}
