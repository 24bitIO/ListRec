import { strict as assert } from "node:assert";
import { test } from "node:test";
import { selectCueIds } from "../src/lib/cueSelection.ts";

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
