// The site's Permissions-Policy (#484): location is allowed for the app's own pages only,
// so the opt-in near-work reminder (#461) can ask; camera and microphone stay off.
import headersFile from "../public/_headers?raw";

function policy(): Record<string, string> {
  const line = headersFile.split("\n").find((l) => l.trim().startsWith("Permissions-Policy:"))!;
  const out: Record<string, string> = {};
  for (const part of line.split(":").slice(1).join(":").split(",")) {
    const [k, v] = part.trim().split("=");
    out[k] = v;
  }
  return out;
}

test("location is allowed for the app itself only", () => {
  expect(policy().geolocation).toBe("(self)");
});

test("camera and microphone stay off", () => {
  expect(policy().camera).toBe("()");
  expect(policy().microphone).toBe("()");
});
