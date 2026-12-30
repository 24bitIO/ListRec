import { strict as assert } from "node:assert";
import { test } from "node:test";
import { createWaveformKeyRepeat, defaultShortcuts, shortcutConflict, waveformShortcut } from "../src/lib/shortcuts.ts";

test("shortcut conflicts include duplicate and reserved waveform keys", () => {
  assert.equal(shortcutConflict(defaultShortcuts), false);
  assert.equal(shortcutConflict({ ...defaultShortcuts, audition: "Space" }), true);
  assert.equal(shortcutConflict({ ...defaultShortcuts, audition: "Meta+ArrowRight" }), true);
  for (const key of ["Shift+ArrowLeft", "Shift+ArrowRight", "Meta+Shift+ArrowLeft", "Meta+Shift+ArrowRight"]) {
    assert.equal(shortcutConflict({ ...defaultShortcuts, audition: key }), true);
  }
  assert.equal(shortcutConflict({ ...defaultShortcuts, audition: "" }), true);
  assert.equal(shortcutConflict({ ...defaultShortcuts, audition: "Ctrl+P" }), false);
});

test("waveform shortcuts select the correct boundary and direction", () => {
  assert.deepEqual(waveformShortcut("ArrowLeft"), { boundary: "start", direction: -1, fade: false });
  assert.deepEqual(waveformShortcut("ArrowRight"), { boundary: "start", direction: 1, fade: false });
  assert.deepEqual(waveformShortcut("Meta+ArrowLeft"), { boundary: "end", direction: -1, fade: false });
  assert.deepEqual(waveformShortcut("Meta+ArrowRight"), { boundary: "end", direction: 1, fade: false });
  assert.deepEqual(waveformShortcut("Shift+ArrowLeft"), { boundary: "start", direction: -1, fade: true });
  assert.deepEqual(waveformShortcut("Shift+ArrowRight"), { boundary: "start", direction: 1, fade: true });
  assert.deepEqual(waveformShortcut("Meta+Shift+ArrowLeft"), { boundary: "end", direction: -1, fade: true });
  assert.deepEqual(waveformShortcut("Meta+Shift+ArrowRight"), { boundary: "end", direction: 1, fade: true });
  assert.equal(waveformShortcut("ArrowUp"), null);
});

test("waveform key taps move 10 ms and holds repeat 30 ms without a repeat delay", (t) => {
  t.mock.timers.enable({ apis: ["setInterval"] });
  const repeat = createWaveformKeyRepeat();
  const steps = [];
  repeat.start("ArrowRight", (milliseconds) => { steps.push(milliseconds); return true; });
  repeat.release("ArrowRight");
  t.mock.timers.tick(500);
  assert.deepEqual(steps, [10]);

  repeat.start("ArrowLeft", (milliseconds) => { steps.push(milliseconds); return true; });
  t.mock.timers.tick(300);
  repeat.release("ArrowLeft");
  t.mock.timers.tick(200);
  assert.deepEqual(steps, [10, 10, 30, 30, 30]);
});

test("waveform repeat stops on modifier release, replacement, or invalidated editing", (t) => {
  t.mock.timers.enable({ apis: ["setInterval"] });
  const repeat = createWaveformKeyRepeat();
  const steps = [];
  repeat.start("ArrowLeft", (milliseconds) => { steps.push(milliseconds); return true; });
  repeat.release("ArrowRight");
  t.mock.timers.tick(100);
  repeat.release("Meta");
  t.mock.timers.tick(100);
  repeat.start("ArrowRight", (milliseconds) => { steps.push(milliseconds); return milliseconds === 10; });
  t.mock.timers.tick(300);
  repeat.start("ArrowLeft", (milliseconds) => { steps.push(milliseconds); return true; });
  repeat.release("Shift");
  t.mock.timers.tick(100);
  repeat.stop();
  assert.deepEqual(steps, [10, 30, 10, 30, 10]);
});
