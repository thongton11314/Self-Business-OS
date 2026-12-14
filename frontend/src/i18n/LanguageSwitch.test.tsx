import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { LanguageKey, ThemeKey } from "../bindings/organization/organization";
import { MeProfileScreen } from "../pages/MeProfile";
import { setLanguage } from ".";
import { LanguageSwitch } from "./LanguageSwitch";

afterEach(() => setLanguage("en"));

test("picking Tiếng Việt before sign-in switches the screen and is kept", async () => {
  render(
    <>
      <LanguageSwitch />
      <MeProfileScreen profile={{ prefs: { language: LanguageKey.English, theme: ThemeKey.System } }} zones={[]} nodes={[]} onSave={async () => {}} />
    </>,
  );
  expect(screen.getByText("Settings")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Language", { selector: "select[aria-label]" }), { target: { value: "vi" } });
  await waitFor(() => expect(screen.getByText("Cài đặt")).toBeInTheDocument());
  expect(localStorage.getItem("bos.lang")).toBe("vi");
  expect(document.documentElement.lang).toBe("vi");
});
