import { fireEvent, render, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import { isAppPath, Markdown, parse } from "./Markdown";

const ANSWER = `### November was better than October
Lotus Petal made **$9,840 profit** in November, *up* on October.

| | Nov 2026 | Oct 2026 | Change |
|---|---|---|---|
| Sales | $48,210 | $45,120 | +$3,090 |
| **Profit** | **$9,840** | **$8,630** | **+$1,210** |

- Pedicures **up $2,400**
- Supplies down $640
  - mostly Glossworks

1. Open **Bills**
2. Press **Pay**

Worth knowing: 3 bank lines aren't confirmed yet.`;

test("an answer draws as a heading, bold, a table, lists and a note, with no raw marks", () => {
  const { container } = render(<Markdown text={ANSWER} />);
  expect(screen.getByRole("heading", { name: "November was better than October" })).toBeTruthy();
  expect(screen.getByText("$9,840 profit").tagName).toBe("STRONG");
  expect(screen.getByText("up").tagName).toBe("EM");
  const table = screen.getByRole("table");
  expect(
    within(table)
      .getAllByRole("columnheader")
      .map((c) => c.textContent),
  ).toEqual(["", "Nov 2026", "Oct 2026", "Change"]);
  expect(within(table).getAllByRole("row")).toHaveLength(3);
  // Amount columns line up on the right; the label column on the left.
  expect(within(table).getByText("$48,210").closest("td")!.style.textAlign).toBe("right");
  expect(within(table).getByText("Sales").closest("td")!.style.textAlign).toBe("left");
  const lists = screen.getAllByRole("list");
  expect(lists.map((l) => l.tagName)).toEqual(["UL", "UL", "OL"]);
  expect(screen.getByText("mostly Glossworks").closest("ul")).not.toBe(lists[0]);
  expect(screen.getByRole("note").textContent).toBe("Worth knowing: 3 bank lines aren't confirmed yet.");
  expect(container.textContent).not.toMatch(/\*\*|###|\|/);
});

test("HTML, scripts, pictures and outside links stay plain text", () => {
  const onLink = vi.fn();
  const { container } = render(
    <Markdown
      text={
        "<script>alert(1)</script> <img src=x onerror=alert(1)>\n\n[Click me](https://evil.example) ![logo](https://evil.example/x.png) [Bad](javascript:alert(1)) [Twice](//evil.example)\n\n```\n<b>code</b>\n```"
      }
      onLink={onLink}
    />,
  );
  expect(container.querySelector("script, img, a, b, iframe")).toBeNull();
  expect(container.textContent).toContain("<script>alert(1)</script>");
  expect(container.textContent).toContain("Click me");
  expect(container.textContent).toContain("logo");
  expect(container.textContent).toContain("<b>code</b>");
  expect(container.textContent).not.toContain("evil.example");
  expect(screen.queryAllByRole("button")).toHaveLength(0);
});

test("app links open the screen; only app paths count", () => {
  const onLink = vi.fn();
  render(<Markdown text="See [the November P&L](/reports?kind=pnl&from=202611&to=202611)." onLink={onLink} />);
  fireEvent.click(screen.getByRole("button", { name: "the November P&L" }));
  expect(onLink).toHaveBeenCalledWith("/reports?kind=pnl&from=202611&to=202611");
  expect(isAppPath("/bills?tab=bills")).toBe(true);
  for (const bad of ["//evil.example", "https://evil.example", "javascript:alert(1)", "/a b", "/x<y"]) expect(isAppPath(bad)).toBe(false);
});

test("names go back in after formatting, so a name can't add formatting or a link", () => {
  const placeholders = [
    { token: "[P1]", value: "**Anna** [x](/settings)" },
    { token: "[P2]", value: "Bao" },
  ];
  const onLink = vi.fn();
  const { container } = render(<Markdown text={"**[P1]** paid.\n\n| Who |\n|---|\n| [P2] |"} placeholders={placeholders} onLink={onLink} />);
  expect(container.querySelector("strong")!.textContent).toBe("**Anna** [x](/settings)");
  expect(screen.queryAllByRole("button")).toHaveLength(0);
  expect(screen.getByRole("cell", { name: "Bao" })).toBeTruthy();
});

test("odd input still draws: ragged tables, cut-short answers, empty text", () => {
  const blocks = parse("| A | B |\n|---|---|\n| 1 |\n| 1 | 2 | 3 |\n\nThe answer was cut sho");
  expect(blocks[0]).toEqual({
    kind: "table",
    head: ["A", "B"],
    align: [undefined, "right"],
    rows: [
      ["1", ""],
      ["1", "2"],
    ],
  });
  expect(blocks[1]).toEqual({ kind: "paragraph", lines: ["The answer was cut sho"] });
  expect(parse("")).toEqual([]);
  expect(parse("> A quoted caveat")[0].kind).toBe("note");
  expect(parse("Lưu ý: chưa đối chiếu")[0].kind).toBe("note");
  const { container } = render(<Markdown text={"Line one\nline two"} />);
  expect(container.querySelectorAll("br")).toHaveLength(1);
});
