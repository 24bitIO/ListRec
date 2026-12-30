import { strict as assert } from "node:assert";
import { test } from "node:test";
import { cueScrollOffset, selectCueIds } from "../src/lib/cueSelection.ts";

test("cue selection replaces, toggles, and clears individual cues", () => {
  const cues = ["a", "b", "c"];
  assert.deepEqual(selectCueIds(cues, ["a", "b"], "a", "c", false, false), { ids: ["c"], anchor: "c" });
  assert.deepEqual(selectCueIds(cues, ["a"], "a", "c", true, false), { ids: ["a", "c"], anchor: "c" });
  assert.deepEqual(selectCueIds(cues, ["a"], "a", "a", true, false), { ids: [], anchor: "a" });
});

test("range selection follows cue order in either direction and handles a missing anchor", () => {
  const cues = ["a", "b", "c", "d"];
  assert.deepEqual(selectCueIds(cues, ["b"], "b", "d", false, true), { ids: ["b", "c", "d"], anchor: "b" });
  assert.deepEqual(selectCueIds(cues, ["d"], "d", "b", false, true), { ids: ["b", "c", "d"], anchor: "d" });
  assert.deepEqual(selectCueIds(cues, ["a"], "missing", "b", false, true), { ids: ["b"], anchor: "b" });
});

test("cue scrolling reveals obscured rows without moving rows already visible", () => {
  assert.equal(cueScrollOffset(110, 140, 100, 200), 0);
  assert.equal(cueScrollOffset(85, 115, 100, 200), -15);
  assert.equal(cueScrollOffset(180, 215, 100, 200), 15);
  assert.equal(cueScrollOffset(150, 300, 100, 200), 50);
});
