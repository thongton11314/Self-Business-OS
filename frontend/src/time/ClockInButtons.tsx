// Clock-in buttons with the place's check (#444, board 56): Face ID through a
// passkey set up once on this phone, or a front-camera photo. A missed check
// never blocks: the clock-in goes through marked "not checked" with the reason.
import { useEffect, useRef, useState } from "react";
import { useAuth } from "../auth/auth";
import type { ClockPlaceView, ClockProof, MyTimeView } from "../bindings/organization/organization";
import { ClockCheckMode } from "../bindings/organization/enums";
import { useT } from "../i18n";
import { faceIdAvailable, faceIdProof, keysOnThisPhone, photoProof, setUpFaceId, skipped } from "./clockCheck";

type Props = {
  my: MyTimeView;
  placeName: (id: bigint) => string;
  clockIn: (jobId: bigint, proof?: ClockProof) => Promise<unknown>;
  busy: boolean;
  run: (f: () => Promise<unknown>) => Promise<unknown>;
  big: string;
};

const link = "min-h-11 px-2 text-sm font-semibold text-teal-700 hover:underline disabled:opacity-60 dark:text-teal-300";

export function ClockInButtons({ my, placeName, clockIn, busy, run, big }: Props) {
  const { t } = useT();
  const { api, principal } = useAuth();
  const [setup, setSetup] = useState<ClockPlaceView>();
  const [failed, setFailed] = useState<ClockPlaceView>();
  const [canFaceId, setCanFaceId] = useState<boolean>();
  const photoFor = useRef<ClockPlaceView>(undefined);
  const fileInput = useRef<HTMLInputElement>(null);
  const keys = keysOnThisPhone(principal, my.passkeys);
  const label = (p: ClockPlaceView) => (my.places.length === 1 ? t("time.clockIn") : t("time.clockInAt", { place: placeName(p.place_id) }));

  useEffect(() => {
    if (my.places.some((p) => p.check === ClockCheckMode.FaceId)) void faceIdAvailable().then(setCanFaceId);
  }, [my.places]);

  const withFaceId = (p: ClockPlaceView, keyIds: Uint8Array[]) =>
    run(async () => {
      let proof: ClockProof;
      try {
        proof = await faceIdProof(api!, keyIds);
      } catch {
        setFailed(p);
        return;
      }
      setFailed(undefined);
      await clockIn(p.job_id, proof);
    });

  const tap = (p: ClockPlaceView) => {
    if (p.check === ClockCheckMode.Photo) {
      photoFor.current = p;
      fileInput.current?.click();
      return;
    }
    if (p.check === ClockCheckMode.FaceId) {
      if (keys.length > 0) return withFaceId(p, keys);
      setSetup(p);
      return;
    }
    return run(() => clockIn(p.job_id));
  };

  const without = (p: ClockPlaceView, reason: string) =>
    run(async () => {
      setSetup(undefined);
      setFailed(undefined);
      await clockIn(p.job_id, skipped(reason));
    });

  if (setup) {
    return (
      <div className="space-y-3" role="region" aria-label={t("clockCheck.setupTitle")}>
        <h2 className="text-xl font-semibold">{t("clockCheck.setupTitle")}</h2>
        <p className="text-sm text-slate-700 dark:text-slate-300">{t("clockCheck.setupBody", { place: placeName(setup.place_id) })}</p>
        <ul className="space-y-1 text-sm text-slate-600 dark:text-slate-400">
          <li>{t("clockCheck.setupFace")}</li>
          <li>{t("clockCheck.setupNothing")}</li>
          <li>{t("clockCheck.setupNewPhone")}</li>
        </ul>
        {canFaceId === false ? (
          <>
            <p className="text-sm text-amber-800 dark:text-amber-300">{t("clockCheck.noFaceId")}</p>
            <button type="button" className={big} disabled={busy} onClick={() => void without(setup, "no Face ID or screen lock on this phone")}>
              {label(setup)}
            </button>
          </>
        ) : (
          <button
            type="button"
            className={big}
            disabled={busy}
            onClick={() =>
              void run(async () => {
                const p = setup;
                let id: Uint8Array;
                try {
                  id = await setUpFaceId(api!, principal!, t("clockCheck.keyName"));
                } catch {
                  setFailed(p);
                  setSetup(undefined);
                  return;
                }
                setSetup(undefined);
                await withFaceId(p, [id]);
              })
            }
          >
            {t("clockCheck.setupButton")}
          </button>
        )}
        <button type="button" className={link} disabled={busy} onClick={() => void without(setup, "skipped setting up Face ID")}>
          {t("clockCheck.notNow")}
        </button>
        <p className="text-xs text-slate-500">{t("clockCheck.stillPaid")}</p>
      </div>
    );
  }

  return (
    <>
      {my.places.map((p) => (
        <div key={p.job_id.toString()} className="flex flex-col gap-1">
          <button type="button" className={big} disabled={busy} onClick={() => void tap(p)}>
            {label(p)}
          </button>
          {p.check === ClockCheckMode.Photo && (
            <>
              <span className="text-xs text-slate-500">{t("clockCheck.photoNote")}</span>
              <button type="button" className={link} disabled={busy} onClick={() => void without(p, "camera not working")}>
                {t("clockCheck.noCamera")}
              </button>
            </>
          )}
          {p.check === ClockCheckMode.FaceId && keys.length > 0 && <span className="text-xs text-slate-500">{t("clockCheck.faceIdNote")}</span>}
        </div>
      ))}
      {failed && (
        <div role="alert" className="space-y-2 rounded-lg bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-100">
          <p>{t("clockCheck.failed")}</p>
          <div className="flex flex-wrap gap-2">
            <button type="button" className={link} disabled={busy} onClick={() => void (keys.length > 0 ? withFaceId(failed, keys) : setSetup(failed))}>
              {t("clockCheck.tryAgain")}
            </button>
            <button type="button" className={link} disabled={busy} onClick={() => void without(failed, "Face ID didn't work")}>
              {t("clockCheck.withoutIt")}
            </button>
          </div>
        </div>
      )}
      <input
        ref={fileInput}
        type="file"
        accept="image/*"
        capture="user"
        className="hidden"
        aria-label={t("clockCheck.photoInput")}
        onChange={(e) => {
          const file = e.target.files?.[0];
          const p = photoFor.current;
          e.target.value = "";
          if (!file || !p) return;
          void run(async () => clockIn(p.job_id, await photoProof(file)));
        }}
      />
    </>
  );
}
