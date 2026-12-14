import { isWay, lastWay, rememberWay } from "./ways";

test("remembers only the name of the way, and ignores anything else", () => {
  localStorage.clear();
  expect(lastWay()).toBeUndefined();
  rememberWay("apple");
  expect(localStorage.getItem("bos.signInWay")).toBe("apple");
  expect(lastWay()).toBe("apple");
  localStorage.setItem("bos.signInWay", "someone@example.com");
  expect(lastWay()).toBeUndefined();
  expect(isWay("google")).toBe(true);
  expect(isWay("okta")).toBe(false);
});
