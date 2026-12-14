// Send a private link from your own phone (#375, decision 0043): a text message
// opens your messaging app with the link filled in, and Share opens the phone's
// share sheet. Nothing goes through Business OS and no number is stored.
import { useState } from "react";
import { translate, useT, type Lang, type MessageKey } from "../i18n";

/** An `sms:` link with an optional number and the message filled in. */
export function smsHref(phone: string, body: string): string {
  const to = phone.replace(/[^\d+]/g, "");
  // "?&body=" works on both iPhone and Android messaging apps.
  return `sms:${to}?&body=${encodeURIComponent(body)}`;
}

const button = "rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700";

export function LinkShare({ link, message, lang }: { link: string; message: MessageKey; lang?: Lang }) {
  const { t, lang: uiLang } = useT();
  const [phone, setPhone] = useState("");
  const body = translate(lang ?? uiLang, message, { link });
  const canShare = typeof navigator !== "undefined" && typeof navigator.share === "function";
  return (
    <div className="mt-3 flex flex-wrap items-end justify-center gap-2">
      <label className="flex flex-col gap-1 text-left text-sm">
        <span className="text-slate-600 dark:text-slate-400">{t("share.phone")}</span>
        <input
          type="tel"
          value={phone}
          onChange={(e) => setPhone(e.target.value)}
          placeholder="+1 555 123 4567"
          className="rounded-md border border-slate-300 px-2 py-1.5 dark:border-slate-700 dark:bg-slate-900"
        />
      </label>
      <a href={smsHref(phone, body)} className={button}>
        {t("share.text")}
      </a>
      {canShare && (
        <button type="button" className={button} onClick={() => void navigator.share({ text: body }).catch(() => undefined)}>
          {t("share.share")}
        </button>
      )}
    </div>
  );
}
