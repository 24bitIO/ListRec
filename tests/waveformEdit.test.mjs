import { strict as assert } from "node:assert";
import { test } from "node:test";
import { adjustFade, boundaryLimits, moveBoundary } from "../src/lib/waveformEdit.ts";

test("moving either boundary preserves fade lengths and clamps to the available audio", () => {
  const edit = { start: 10, fade_in_end: 20, fade_out_start: 80, end: 100 };
  assert.deepEqual(moveBoundary(edit, 120, "start", -50), { ...edit, start: 0, fade_in_end: 10 });
  assert.deepEqual(moveBoundary(edit, 120, "start", 95), { ...edit, start: 70, fade_in_end: 80 });
  assert.deepEqual(moveBoundary(edit, 120, "end", 110), { ...edit, end: 110, fade_out_start: 90 });
  assert.deepEqual(moveBoundary(edit, 120, "end", 0), { ...edit, end: 40, fade_out_start: 20 });
  assert.deepEqual(moveBoundary(edit, 120, "end", 500), { ...edit, end: 120, fade_out_start: 100 });
});

test("zero-length fades cannot collapse the selected interval", () => {
  const edit = { start: 10, fade_in_end: 10, fade_out_start: 20, end: 20 };
  assert.deepEqual(boundaryLimits(edit, 100, "start"), { min: 0, max: 19 });
  assert.deepEqual(boundaryLimits(edit, 100, "end"), { min: 11, max: 100 });
  assert.equal(moveBoundary(edit, 100, "start", 100).start, 19);
  assert.equal(moveBoundary(edit, 100, "end", 0).end, 11);
});

test("fade duration adjustments preserve boundaries and clamp between zero and the other fade", () => {
  const edit = { start: 10, fade_in_end: 20, fade_out_start: 80, end: 100 };
  assert.deepEqual(adjustFade(edit, "start", 5), { ...edit, fade_in_end: 25 });
  assert.deepEqual(adjustFade(edit, "start", -50), { ...edit, fade_in_end: 10 });
  assert.deepEqual(adjustFade(edit, "start", 100), { ...edit, fade_in_end: 80 });
  assert.deepEqual(adjustFade(edit, "end", -5), { ...edit, fade_out_start: 75 });
  assert.deepEqual(adjustFade(edit, "end", 50), { ...edit, fade_out_start: 100 });
  assert.deepEqual(adjustFade(edit, "end", -100), { ...edit, fade_out_start: 20 });
});
