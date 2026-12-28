import { strict as assert } from "node:assert";
import { test } from "node:test";
import { meterDb, updatePeakHold } from "../src/lib/inputMeter.ts";

test("peak hold keeps the highest recent level for five seconds", () => {
  let samples = updatePeakHold([], 0.8, 0);
  samples = updatePeakHold(samples, 0.2, 1000);
  samples = updatePeakHold(samples, 0, 4999);
  assert.equal(Math.max(...samples.map((sample) => sample.level)), 0.8);
  samples = updatePeakHold(samples, 0, 5000);
  assert.equal(Math.max(...samples.map((sample) => sample.level)), 0.2);
  assert.deepEqual(updatePeakHold(samples, 0, 6000), []);
});

test("meter levels are bounded in dBFS", () => {
  assert.equal(meterDb(0), -60);
  assert.equal(meterDb(1), 0);
  assert.equal(meterDb(2), 0);
  assert.ok(Math.abs(meterDb(0.1) + 20) < 0.001);
  assert.equal(updatePeakHold([], 1.5, 0)[0].level, 1.5);
});
