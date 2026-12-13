import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { LanguageKey, PayTypeKey, ThemeKey, type MyProfileView } from "../bindings/organization/organization";
import { MeProfileScreen } from "./MeProfile";

const prefs = { language: LanguageKey.English, theme: ThemeKey.System };

test("a person changes their own fields and settings, not their job", async () => {
  const profile: MyProfileView = {
    person: {
      id: 1n,
      display_name: "Ann",
      can_manage: false,
      personal: { legal_name: "Ann Legal" },
      jobs: [{ id: 2n, person_id: 1n, company_id: 2n, job_title: "Nail tech", title_archived: false, start_date: "2026-01-05", pay_type: PayTypeKey.Hourly, current: true }],
    },
    prefs,
  };
  const onSave = vi.fn(async () => {});
  render(<MeProfileScreen profile={profile} zones={["America/Chicago"]} nodes={[]} onSave={onSave} />);
  expect(screen.getByText(/Nail tech/)).toBeInTheDocument();
  expect(screen.queryByLabelText("Job title")).not.toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Name people see"), { target: { value: "Annie" } });
  fireEvent.change(screen.getByLabelText("Emergency contact"), { target: { value: "Mom" } });
  fireEvent.change(screen.getByLabelText("Show times in"), { target: { value: "America/Chicago" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(onSave).toHaveBeenCalled());
  expect(onSave).toHaveBeenCalledWith({
    display_name: "Annie",
    work_phone: undefined,
    personal: { legal_name: "Ann Legal", emergency_name: "Mom", emergency_phone: undefined },
    prefs: { language: LanguageKey.English, theme: ThemeKey.System, time_zone: "America/Chicago" },
  });
  expect(await screen.findByRole("status")).toHaveTextContent("Saved.");
});

test("someone not in the directory still keeps settings", async () => {
  const onSave = vi.fn(async () => {});
  render(<MeProfileScreen profile={{ prefs }} zones={[]} nodes={[]} onSave={onSave} />);
  expect(screen.getByText(/not in the team directory yet/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Theme"), { target: { value: ThemeKey.Dark } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(onSave).toHaveBeenCalledWith({ prefs: { language: LanguageKey.English, theme: ThemeKey.Dark, time_zone: undefined } }));
});
