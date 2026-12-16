import { askShortcut, isApple } from "./keys";

test("the Ask shortcut reads Ctrl K off Apple devices (#528)", () => {
  expect(isApple({ platform: "Win32" })).toBe(false);
  expect(isApple({ platform: "Linux x86_64" })).toBe(false);
  expect(isApple({ platform: "MacIntel" })).toBe(true);
  expect(isApple({ platform: "", userAgent: "Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X)" })).toBe(true);
  expect(isApple({ userAgentData: { platform: "Windows" }, platform: "Win32" })).toBe(false);
  expect(askShortcut(false)).toBe("Ctrl K");
  expect(askShortcut(true)).toBe("⌘K");
});
