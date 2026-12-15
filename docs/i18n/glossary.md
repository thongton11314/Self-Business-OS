# Vietnamese glossary

The terms every Vietnamese string uses (Release 3, epic #13; decision issue #269 Q2). The translation Action (#273) sends this file with each request, and hand translations follow it too. The owner can correct any term here at any time; the next run updates the strings that use it.

Keep "Business OS", "Internet Identity", "passkey", product names (Gusto, Square, Plaid, SimpleFIN) and "CPA" as they are.

| English | Tiếng Việt | Notes |
|---|---|---|
| Owner | Chủ doanh nghiệp | The role |
| Global Admin | Quản trị viên toàn cầu | The role ([0055](../decisions/0055-admin-role-named-global-admin.md)); internal id `Admin` |
| Admin (menu area) | Quản trị | The settings area |
| Finance controller | Kiểm soát tài chính | |
| Accountant | Kế toán | |
| HR manager | Quản lý nhân sự | |
| Location manager | Quản lý cửa hàng | A location is usually a shop |
| Staff | Nhân viên | |
| Location | Địa điểm | In menus; "cửa hàng" in role names |
| Company | Công ty | Legal entity |
| Home | Trang chủ | Menu |
| Time, clock in, clock out | Chấm công, vào ca, ra ca | |
| Timesheet | Bảng chấm công | |
| Overtime | Tăng ca | |
| Expenses, expense claim | Chi phí, đề nghị thanh toán | |
| Receipt | Biên lai | |
| Bills and invoices | Hóa đơn | Bill (to pay): hóa đơn phải trả; invoice (to send): hóa đơn bán hàng |
| Books | Sổ sách | |
| Journal entry | Bút toán | |
| Account (chart of accounts) | Tài khoản (hệ thống tài khoản) | |
| Period close | Khóa sổ kỳ | |
| Bank, bank feed | Ngân hàng, dữ liệu ngân hàng | |
| Reconcile | Đối chiếu | |
| Payroll, pay period | Bảng lương, kỳ lương | |
| Pay stub | Phiếu lương | |
| Cash tips | Tiền tip tiền mặt | |
| Approve, send back | Duyệt, trả lại | |
| Tasks | Công việc | |
| Reports | Báo cáo | |
| Insights | Phân tích | |
| Sales | Doanh thu | |
| Booking | Đặt lịch | |
| Ask | Hỏi | The assistant |
| What-if | Giả định | Plans tab and Ask drafts |
| Retainer | Phí trả trước | Monthly invoice drawn down by work |
| Job site | Địa điểm làm việc | A client's site, not our location |
| Between companies (intercompany) | Giữa các công ty | |
| Check (paper) | Séc | |
| Automatic top-up | Tự động nạp cycles | "cycles" stays in English |
| Search | Tìm kiếm | |
| Settings | Cài đặt | |
| Sign in, sign out | Đăng nhập, đăng xuất | |
| Sign-in ID | Mã đăng nhập | The principal |
| Scope | Phạm vi | The place switcher |
| Read-only (frozen) | Chỉ cho xem (tạm khóa) | |

## Adding text to a screen

1. Put the English in `frontend/src/i18n/en.json` under a key named for the screen (`payroll.approve`), and show it with `const { t } = useT(); t("payroll.approve", { name })`. Counts use `tn("key", n)` with `key.one` and `key.other` entries.
2. Add the Vietnamese to `vi.json` with `source` set to the English text's hash (`sourceHash` in `frontend/src/i18n/index.ts`). Once the translation Action (#273) exists, it does this step.
3. `src/i18n/i18n.test.ts` fails on a key used in code but missing from `en.json`, on an unused key, and on a Vietnamese string that drops a `{placeholder}`; it warns about missing or stale Vietnamese.

## Formats (#269 Q3)

Dates in Vietnamese order (13/12/2026). Money stays US dollars in US style ($1,234.56), as do hours and other numbers. Account names, exported file headers and the books keep their English names (#269 Q4).

## Emails and error messages (#274)

- **Emails** go out in the recipient's language: the language a signed-in person chose (`user_pref.language`), or the one picked on an invitation ("Email language", shown once an email is typed; English by default). The weekly digest, invitations, approval reminders and the "work email changed" notice are translated. Their text lives in the organization canister, in `canisters/organization/core/src/mail_text.rs` (key, English, Vietnamese), and a test checks that both languages keep the same `{placeholders}`. English text is unchanged.
- In Vietnamese emails, dates read 13/12/2026 and money stays $1,234.56. Names, task titles, alert texts and location health reasons that other parts of the app write are passed through as they are (English for now).
- **Error messages:** the canister still answers in English. The app shows "Not allowed", "Not found" and the generic error in the person's language, and translates the canister messages listed in `ERROR_KEYS` (`frontend/src/api/organization.ts`, keys `error.msg.*`). Any other message shows as the canister wrote it. To translate one more, add its exact English text to `ERROR_KEYS` with a new `error.msg.*` key.
- Customer-facing emails (invoices) stay in English (#269 Q4 default).

## Loading

Both catalogs are separate chunks, so the first page load stays under its 250 KB budget as screens add text. `main.tsx` loads the English catalog (and the Vietnamese one when it is picked) before the app first draws; the test setup loads English before any test.
