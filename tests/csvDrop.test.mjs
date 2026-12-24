import { strict as assert } from "node:assert";
import { test } from "node:test";
import { csvDropPath, isOverDropArea } from "../src/lib/csvDrop.ts";

test("drop hit testing converts physical pixels to the visible area", () => {
  const bounds = { left: 10, top: 20, right: 110, bottom: 120 };
  assert.equal(isOverDropArea({ x: 20, y: 40 }, bounds, 2), true);
  assert.equal(isOverDropArea({ x: 218, y: 238 }, bounds, 2), true);
  assert.equal(isOverDropArea({ x: 220, y: 100 }, bounds, 2), false);
  assert.equal(isOverDropArea({ x: 40, y: 38 }, bounds, 2), false);
});

test("drop accepts exactly one CSV path and rejects other drops", () => {
  assert.equal(csvDropPath(["/tmp/Words.CSV"]), "/tmp/Words.CSV");
  assert.throws(() => csvDropPath([]), /one CSV/);
  assert.throws(() => csvDropPath(["a.csv", "b.csv"]), /one CSV/);
  assert.throws(() => csvDropPath(["a.txt"]), /Drop a CSV/);
});
