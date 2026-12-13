import { queueOf, type Queued } from "./TimePage";

test("only the person who clocked sends their offline punches (#202)", () => {
  const q: Queued[] = [
    { kind: "in", jobId: "1", atMs: 1, who: "alice" },
    { kind: "in", jobId: "2", atMs: 2, who: "bob" },
    { kind: "in", jobId: "3", atMs: 3 },
  ];
  expect(queueOf(q, "alice").map((i) => i.atMs)).toEqual([1]);
  expect(queueOf(q, "bob")).toHaveLength(1);
  expect(queueOf(q, undefined)).toHaveLength(0);
});
