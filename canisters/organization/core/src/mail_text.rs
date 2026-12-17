//! Email text in each person's language (#274; epic #13, decision issue #269).
//!
//! Emails go out in the recipient's language: a signed-in person's choice on
//! Me (`user_pref.language`), or the language picked on an invitation. English
//! is the default and its text is unchanged. Vietnamese follows the project
//! glossary (`docs/i18n/glossary.md`): dates in Vietnamese order (13/12/2026),
//! money as US dollars in US style ($1,234.56).
//!
//! Templates use `{name}` placeholders. Values are plain text (the emails are
//! plain text), so nothing here builds HTML.

use rusqlite::{Connection, OptionalExtension};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    En,
    Vi,
}

impl Lang {
    pub fn key(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Vi => "vi",
        }
    }
    pub fn from_key(k: &str) -> Self {
        if k == "vi" {
            Lang::Vi
        } else {
            Lang::En
        }
    }
}

/// The language a signed-in person chose; English when they never chose.
pub fn lang_of(conn: &Connection, principal: &str) -> Lang {
    conn.query_row(
        "SELECT language FROM user_pref WHERE principal = ?1",
        [principal],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .map(|k| Lang::from_key(&k))
    .unwrap_or_default()
}

/// (key, English, Vietnamese).
const TEXT: &[(&str, &str, &str)] = &[
    // Weekly digest.
    ("digest.subject.cash", "Your week: cash {cash}{change}", "Tuần của bạn: tiền mặt {cash}{change}"),
    ("digest.subject.plain", "Your week at a glance", "Tóm tắt tuần của bạn"),
    ("digest.change.up", ", up {pct}% on last week", ", tăng {pct}% so với tuần trước"),
    ("digest.change.down", ", down {pct}% on last week", ", giảm {pct}% so với tuần trước"),
    ("digest.cash_now", "Cash now: {cash}{change}.{link}", "Tiền mặt hiện có: {cash}{change}.{link}"),
    ("digest.by_location", "This month by location:{link}", "Tháng này theo địa điểm:{link}"),
    (
        "digest.team",
        "Your team: {people} people, {remote} remote in {states} states, {clocked} clocked in now:{link}",
        "Đội ngũ của bạn: {people} người, {remote} người làm từ xa ở {states} bang, {clocked} người đang chấm công:{link}",
    ),
    ("digest.team.state", "- Remote in {state}: {people}", "- Làm từ xa ở {state}: {people}"),
    ("digest.team.place", "- At {place}: {people}", "- Tại {place}: {people}"),
    ("digest.health.green", "on track", "ổn định"),
    ("digest.health.amber", "needs a look", "cần xem lại"),
    ("digest.health.red", "in trouble", "đang gặp khó khăn"),
    ("digest.health.no_data", "no sales yet", "chưa có doanh thu"),
    ("digest.health.no_target", "no target set", "chưa đặt mục tiêu"),
    (
        "digest.place",
        "- {name}: revenue {revenue}, expenses {expenses} ({health}{reason})",
        "- {name}: doanh thu {revenue}, chi phí {expenses} ({health}{reason})",
    ),
    ("digest.alerts", "Top alerts:{link}", "Cảnh báo chính:{link}"),
    ("digest.waiting", "Waiting for your approval: {list}.{link}", "Đang chờ bạn duyệt: {list}.{link}"),
    ("digest.due", "Due this week:{link}", "Đến hạn tuần này:{link}"),
    ("digest.due.pay", "- Pay {amount} from {name}, {when}", "- Trả {amount} cho {name}, {when}"),
    ("digest.due.collect", "- Collect {amount} from {name}, {when}", "- Thu {amount} từ {name}, {when}"),
    ("digest.overdue", "overdue since {date}", "quá hạn từ {date}"),
    ("digest.due_on", "due {date}", "đến hạn {date}"),
    ("digest.nothing", "Nothing needs you this week.", "Tuần này không có việc gì cần bạn."),
    (
        "digest.footer",
        "You get this digest each week from Business OS. A Global Admin can change the day and time in Admin.",
        "Bạn nhận bản tóm tắt này mỗi tuần từ Business OS. Quản trị viên có thể đổi ngày và giờ gửi trong phần Quản trị.",
    ),
    ("waiting.claims.one", "1 expense claim", "1 đề nghị thanh toán"),
    ("waiting.claims.other", "{n} expense claims", "{n} đề nghị thanh toán"),
    ("waiting.timesheets.one", "1 timesheet", "1 bảng chấm công"),
    ("waiting.timesheets.other", "{n} timesheets", "{n} bảng chấm công"),
    ("waiting.bills.one", "1 bill", "1 hóa đơn phải trả"),
    ("waiting.bills.other", "{n} bills", "{n} hóa đơn phải trả"),
    ("waiting.credits.one", "1 invoice credit", "1 khoản giảm trừ hóa đơn"),
    ("waiting.credits.other", "{n} invoice credits", "{n} khoản giảm trừ hóa đơn"),
    // Approval reminders.
    ("reminder.subject.one", "1 approval has waited 2 business days", "1 mục cần duyệt đã chờ 2 ngày làm việc"),
    ("reminder.subject.other", "{n} approvals have waited 2 business days", "{n} mục cần duyệt đã chờ 2 ngày làm việc"),
    ("reminder.intro", "These are waiting for you in Business OS:", "Các mục sau đang chờ bạn trong Business OS:"),
    ("reminder.more", "- and {n} more", "- và {n} mục khác"),
    ("reminder.outro", "Open Tasks in Business OS to decide them.", "Mở Công việc trong Business OS để quyết định."),
    // Invitations.
    ("invite.subject", "You're invited to join {org}", "Bạn được mời tham gia {org}"),
    (
        "invite.body",
        "You're invited to join {org} on Business OS as {role} at {place}.\n\nOpen this link on your phone or computer and sign in to accept:\n{link}\n\nThe link works once and expires in 7 days. If you weren't expecting this, ignore this email.",
        "Bạn được mời tham gia {org} trên Business OS với vai trò {role} tại {place}.\n\nMở liên kết này trên điện thoại hoặc máy tính rồi đăng nhập để chấp nhận:\n{link}\n\nLiên kết chỉ dùng được một lần và hết hạn sau 7 ngày. Nếu bạn không chờ email này, hãy bỏ qua.",
    ),
    ("role.Owner", "Owner", "Chủ doanh nghiệp"),
    ("role.Admin", "Global Admin", "Quản trị viên toàn cầu"),
    ("role.FinanceController", "Finance controller", "Kiểm soát tài chính"),
    ("role.Accountant", "Accountant", "Kế toán"),
    ("role.HrManager", "HR manager", "Quản lý nhân sự"),
    ("role.LocationManager", "Location manager", "Quản lý cửa hàng"),
    ("role.Staff", "Staff", "Nhân viên"),
    ("role.Cpa", "CPA", "Kế toán viên công chứng (CPA)"),
    // Work email changed.
    (
        "work_email.subject",
        "Your work email in Business OS was changed",
        "Email công việc của bạn trong Business OS đã được thay đổi",
    ),
    (
        "work_email.body",
        "Someone changed the work email on your Business OS record to {email}. Business OS emails won't go there until you open Me and press Save. If you didn't expect this, tell the owner.",
        "Có người đã đổi email công việc trong hồ sơ Business OS của bạn thành {email}. Business OS sẽ không gửi email đến địa chỉ đó cho đến khi bạn mở mục Tôi và bấm Lưu. Nếu bạn không mong đợi thay đổi này, hãy báo cho chủ doanh nghiệp.",
    ),
    ("work_email.nothing", "nothing", "trống"),
    // Email confirmation (#369).
    ("confirm.subject", "Confirm your email for Business OS", "Xác nhận email của bạn cho Business OS"),
    (
        "confirm.body",
        "Open this link, signed in to Business OS as yourself, to confirm this is your email:\n{link}\n\nThe link works once and expires in 24 hours. If you didn't ask for it, ignore this email.",
        "Mở liên kết này khi đang đăng nhập Business OS bằng tài khoản của bạn để xác nhận đây là email của bạn:\n{link}\n\nLiên kết chỉ dùng được một lần và hết hạn sau 24 giờ. Nếu bạn không yêu cầu, hãy bỏ qua email này.",
    ),    // Moving a lost sign-in to a new device (#376).
    ("move.subject", "Sign in to {org} on your new device", "Đăng nhập {org} trên thiết bị mới của bạn"),
    (
        "move.body",
        "{by} set up a move of your Business OS access to a new device. On the new device, sign in to Business OS (Google, Apple, Microsoft or a passkey), then open this link:\n{link}\n\nThe link works once and expires in 24 hours. Your old sign-in stops working when you use it. If you didn't ask for this, tell {by} or your manager.",
        "{by} đã chuẩn bị chuyển quyền truy cập Business OS của bạn sang thiết bị mới. Trên thiết bị mới, hãy đăng nhập Business OS (Google, Apple, Microsoft hoặc passkey), rồi mở liên kết này:\n{link}\n\nLiên kết chỉ dùng được một lần và hết hạn sau 24 giờ. Lần đăng nhập cũ sẽ ngừng hoạt động khi bạn dùng liên kết. Nếu bạn không yêu cầu, hãy báo cho {by} hoặc quản lý của bạn.",
    ),
    ("move.done.subject", "Your Business OS access moved to a new device", "Quyền truy cập Business OS của bạn đã chuyển sang thiết bị mới"),
    (
        "move.done.body",
        "Your access to {org} now works only from your new sign-in. The old one no longer has access. Set up your authenticator app and confirm your email again on Me if you used them. If this wasn't you, tell the owner at once.",
        "Quyền truy cập {org} của bạn giờ chỉ dùng được từ lần đăng nhập mới. Lần đăng nhập cũ không còn quyền truy cập. Nếu trước đây bạn dùng ứng dụng xác thực và email đã xác nhận, hãy thiết lập lại ở trang Tôi. Nếu không phải bạn, hãy báo ngay cho chủ sở hữu.",
    ),
    // Announcements (#628): only the title leaves the app; the message stays on Today.
    ("announcement.push", "Open Today to read it.", "Mở Hôm nay để đọc."),
    ("announcement.reminder", "Reminder: {title}", "Nhắc lại: {title}"),
    (
        "announcement.email",
        "There's a new announcement for you: {title}\n\nOpen Business OS and look on Today to read it.\n",
        "Bạn có thông báo mới: {title}\n\nMở Business OS và xem ở trang Hôm nay để đọc.\n",
    ),
    // Training (#625): only the title leaves the app.
    ("training.subject", "New training: {title}", "Khóa đào tạo mới: {title}"),
    ("training.push", "Open Today to start it.", "Mở Hôm nay để bắt đầu."),
    (
        "training.email",
        "You have new training: {title}\n\nIt's due {due}. Open Business OS and look on Today to start it.\n",
        "Bạn có khóa đào tạo mới: {title}\n\nHạn hoàn thành: {due}. Mở Business OS và xem ở trang Hôm nay để bắt đầu.\n",
    ),
    // Training reminders (#627): title and due date only.
    ("training.reminder", "Reminder: {title} was due {due}", "Nhắc nhở: {title} đến hạn {due}"),
    ("training.refresher", "{title} is due again {due}", "{title} cần làm lại trước {due}"),
    ("training.expired", "{title} has expired", "{title} đã hết hạn"),
    (
        "training.reminder_email",
        "Your training {title} is due {due}.\n\nOpen Business OS and look under Me, Training to do it.\n",
        "Khóa đào tạo {title} của bạn đến hạn {due}.\n\nMở Business OS và vào Tôi, Đào tạo để làm.\n",
    ),
];

/// The text for `key` in `lang`, with `{name}` placeholders filled. An unknown
/// key returns the key itself, which a test keeps from happening.
pub fn t(lang: Lang, key: &str, vars: &[(&str, &str)]) -> String {
    let template = TEXT
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, en, vi)| match lang {
            Lang::En => *en,
            Lang::Vi => *vi,
        })
        .unwrap_or(key);
    let mut out = template.to_string();
    for (name, value) in vars {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// `key.one` for 1, `key.other` with `{n}` otherwise.
pub fn tn(lang: Lang, key: &str, n: usize) -> String {
    if n == 1 {
        t(lang, &format!("{key}.one"), &[])
    } else {
        t(lang, &format!("{key}.other"), &[("n", &n.to_string())])
    }
}

/// A YYYY-MM-DD date as people read it: unchanged in English, 13/12/2026 in
/// Vietnamese. Anything else is returned as it is.
pub fn date(lang: Lang, d: &str) -> String {
    match (lang, d.split('-').collect::<Vec<_>>().as_slice()) {
        (Lang::Vi, [y, m, day]) if y.len() == 4 && m.len() == 2 && day.len() == 2 => {
            format!("{day}/{m}/{y}")
        }
        _ => d.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|x| x.0))
            .collect();
        v.sort_unstable();
        v
    }

    #[test]
    fn every_key_is_unique_and_both_languages_keep_the_placeholders() {
        let mut keys: Vec<&str> = TEXT.iter().map(|x| x.0).collect();
        keys.sort_unstable();
        let n = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), n, "duplicate keys");
        for (k, en, vi) in TEXT {
            assert!(!en.is_empty() && !vi.is_empty(), "{k}");
            assert_eq!(placeholders(en), placeholders(vi), "{k}");
            assert!(!vi.contains('\u{2014}'), "{k}: no em dashes");
        }
    }

    #[test]
    fn text_counts_and_dates() {
        assert_eq!(
            t(Lang::Vi, "invite.subject", &[("org", "Spa")]),
            "Bạn được mời tham gia Spa"
        );
        assert_eq!(
            t(Lang::En, "invite.subject", &[("org", "Spa")]),
            "You're invited to join Spa"
        );
        assert_eq!(tn(Lang::En, "waiting.bills", 1), "1 bill");
        assert_eq!(tn(Lang::En, "waiting.bills", 3), "3 bills");
        assert_eq!(tn(Lang::Vi, "waiting.bills", 3), "3 hóa đơn phải trả");
        assert_eq!(date(Lang::Vi, "2026-12-13"), "13/12/2026");
        assert_eq!(date(Lang::En, "2026-12-13"), "2026-12-13");
        assert_eq!(date(Lang::Vi, "soon"), "soon");
    }
}
