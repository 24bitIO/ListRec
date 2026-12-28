import { strict as assert } from "node:assert";
import { test } from "node:test";
import { abbreviateCueIds } from "../src/lib/cueIds.ts";

test("cue IDs use at least seven characters and expand to distinguish similar IDs", () => {
  const ids = abbreviateCueIds(["e5baa763-one", "e5baa763-two", "short", "e5baa76"]);
  assert.equal(ids.get("e5baa763-one"), "e5baa763-o");
  assert.equal(ids.get("e5baa763-two"), "e5baa763-t");
  assert.equal(ids.get("e5baa76"), "e5baa76");
  assert.equal(ids.get("short"), "short");
});

test("abbreviations do not split Unicode characters", () => {
  assert.equal(abbreviateCueIds(["🎵🎵🎵🎵🎵🎵🎵🎵"]).get("🎵🎵🎵🎵🎵🎵🎵🎵"), "🎵🎵🎵🎵🎵🎵🎵");
});
