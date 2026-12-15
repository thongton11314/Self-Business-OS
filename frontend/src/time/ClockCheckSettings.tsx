// "Check who clocks in" (#444, board 56): the owner or an admin picks, per place,
// Off, Face ID or fingerprint, or a photo. Places below follow unless they have
// their own setting.
import { ClockCheckMode } from "../bindings/organization/enums";
import type { ClockCheckSetting, NodeView } from "../bindings/organization/organization";
import { useT, type MessageKey } from "../i18n";

const MODES: [ClockCheckMode, MessageKey][] = [
  [ClockCheckMode.Off, "clockCheck.modeOff"],
  [ClockCheckMode.FaceId, "clockCheck.modeFaceId"],
  [ClockCheckMode.Photo, "clockCheck.modePhoto"],
];

export function ClockCheckSettings({
  settings,
  nodes,
  onSet,
}: {
  settings: readonly ClockCheckSetting[];
  nodes: readonly NodeView[];
  onSet: (place: bigint, mode: ClockCheckMode) => Promise<unknown>;
}) {
  const { t } = useT();
  const places = nodes.filter((n) => n.parent_id !== undefined && !n.archived);
  const modeOf = (id: bigint) => settings.find((s) => s.place_id === id)?.mode ?? ClockCheckMode.Off;
  return (
    <div>
      <h2 className="text-lg font-semibold">{t("clockCheck.settingsTitle")}</h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("clockCheck.settingsBody")}</p>
      <ul className="mt-2 space-y-2 text-sm">
        {places.map((n) => (
          <li key={n.id.toString()}>
            <label className="flex flex-wrap items-center gap-2">
              <span className="min-w-40">{n.name}</span>
              <select
                className="min-h-11 rounded-md border border-slate-300 bg-white px-2 dark:border-slate-700 dark:bg-slate-900"
                value={modeOf(n.id)}
                onChange={(e) => void onSet(n.id, e.target.value as ClockCheckMode)}
              >
                {MODES.map(([m, k]) => (
                  <option key={m} value={m}>
                    {t(k)}
                  </option>
                ))}
              </select>
            </label>
          </li>
        ))}
      </ul>
      <p className="mt-2 text-xs text-slate-500">{t("clockCheck.settingsPrivacy")}</p>
    </div>
  );
}
