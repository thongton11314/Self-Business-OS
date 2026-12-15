// How a clock-in was checked (#444, board 56), for managers, HR and the owner:
// Face ID, a photo (tap to see it, every view is recorded), or "not checked" with
// the reason. Nothing shows where the place doesn't check.
import { useState } from "react";
import { blobToDataUrl } from "../api/files";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { ClockCheckKind } from "../bindings/organization/enums";
import { useT } from "../i18n";

type Checked = { entryId: bigint; check: ClockCheckKind; newDevice: boolean; reason?: string; hasPhoto: boolean };

export function CheckBadge({ entryId, check, newDevice, reason, hasPhoto }: Checked) {
  const { t } = useT();
  const { api } = useAuth();
  const [photo, setPhoto] = useState<string>();
  const [error, setError] = useState("");
  if (check === ClockCheckKind.NotAsked) return null;
  const good = "rounded bg-teal-50 px-1 text-teal-900 dark:bg-teal-950 dark:text-teal-100";
  const warn = "rounded bg-amber-100 px-1 text-amber-900 dark:bg-amber-900 dark:text-amber-100";
  const open = async () => {
    setError("");
    try {
      const bytes = ok(await api!.clock_photo(entryId));
      // JPEG or WebP; shown as a data: address, since the site's policy blocks blob: images (#424).
      const type = bytes[0] === 0xff ? "image/jpeg" : "image/webp";
      setPhoto(await blobToDataUrl(new Blob([bytes as BlobPart], { type })));
    } catch (e) {
      setError((e as Error).message);
    }
  };
  return (
    <span className="ml-2 inline-flex flex-wrap items-center gap-1">
      {check === ClockCheckKind.FaceId && <span className={good}>{t("clockCheck.badgeFaceId")}</span>}
      {check === ClockCheckKind.FaceId && newDevice && <span className={warn}>{t("clockCheck.badgeNewPhone")}</span>}
      {check === ClockCheckKind.Photo &&
        (hasPhoto ? (
          <button type="button" className={`${good} underline`} onClick={() => void open()}>
            {t("clockCheck.badgePhoto")}
          </button>
        ) : (
          <span className={good}>{t("clockCheck.badgePhotoGone")}</span>
        ))}
      {check === ClockCheckKind.NotChecked && <span className={warn}>{t("clockCheck.badgeNotChecked", { reason: reason ?? "" })}</span>}
      {photo && (
        <span className="mt-1 flex w-full flex-col items-start gap-1">
          <img src={photo} alt={t("clockCheck.photoAlt")} className="max-h-48 rounded border border-slate-200 dark:border-slate-700" />
          <button
            type="button"
            className="text-xs font-semibold text-teal-700 dark:text-teal-300"
            onClick={() => {
              URL.revokeObjectURL(photo);
              setPhoto(undefined);
            }}
          >
            {t("clockCheck.hidePhoto")}
          </button>
        </span>
      )}
      {error && (
        <span role="alert" className="text-xs text-red-600">
          {error}
        </span>
      )}
    </span>
  );
}

/** Clock-ins in the list that weren't checked. */
export function uncheckedCount(items: readonly { check: ClockCheckKind }[]): number {
  return items.filter((i) => i.check === ClockCheckKind.NotChecked).length;
}
