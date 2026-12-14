import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { applyTheme, initialTheme } from "./shell/theme";
import "./index.css";
import { getLang, loadEnglish, loadVietnamese } from "./i18n";

applyTheme(initialTheme());
document.documentElement.lang = getLang();

// The English catalog (and the Vietnamese one, when picked) arrive before the
// first draw, so no screen shows bare keys.
void Promise.all([loadEnglish(), getLang() === "vi" ? loadVietnamese() : undefined]).finally(() =>
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  ),
);
