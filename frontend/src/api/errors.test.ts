import { loadVietnamese, setLanguage } from "../i18n";
import { errorText } from "./organization";

afterEach(() => setLanguage("en"));

test("canister errors read in the person's language where they have a key", async () => {
  expect(errorText({ __kind__: "Invalid", Invalid: "pick a company" })).toBe("pick a company");
  // The per-person limit (#453) reads the canister's call_limits::TOO_FAST.
  expect(errorText({ __kind__: "Invalid", Invalid: "you're doing that too fast; wait a minute and try again" })).toBe("you're doing that too fast; wait a minute and try again");
  expect(errorText({ __kind__: "Denied", Denied: "needs a signed-in user" })).toBe("Not allowed: needs a signed-in user");
  setLanguage("vi");
  await loadVietnamese();
  expect(errorText({ __kind__: "Invalid", Invalid: "pick a company" })).toBe("hãy chọn một công ty");
  expect(errorText({ __kind__: "Invalid", Invalid: "you're doing that too fast; wait a minute and try again" })).toBe("bạn thao tác quá nhanh; hãy đợi một phút rồi thử lại");
  expect(errorText({ __kind__: "Denied", Denied: "needs a signed-in user" })).toBe("Không được phép: cần đăng nhập");
  // Without a key, the canister's own words.
  expect(errorText({ __kind__: "Invalid", Invalid: "the period ends on 2026-12-13" })).toBe("the period ends on 2026-12-13");
  expect(errorText({ __kind__: "NotFound", NotFound: "bill 4" })).toBe("Không tìm thấy: bill 4");
});
