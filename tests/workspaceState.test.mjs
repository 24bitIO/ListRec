import { strict as assert } from "node:assert";
import { test } from "node:test";
import { readWorkspaceState, writeWorkspaceState } from "../src/lib/workspaceState.ts";

function createStorage(initial = {}) {
  const values = new Map(Object.entries(initial));
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
  };
}

test("workspace state remembers the project and selected cue list", () => {
  const storage = createStorage();
  const state = { projectPath: "/projects/dialogue", listId: "list-1" };

  writeWorkspaceState(storage, state);

  assert.deepEqual(readWorkspaceState(storage), state);
});

test("workspace state supports a project with no selected cue list", () => {
  const storage = createStorage();
  const state = { projectPath: "/projects/new", listId: null };

  writeWorkspaceState(storage, state);

  assert.deepEqual(readWorkspaceState(storage), state);
});

test("invalid saved workspace state is reported", () => {
  assert.throws(
    () => readWorkspaceState(createStorage({ "list-rec:last-workspace": "{" })),
    /not valid JSON/,
  );
  assert.throws(
    () => readWorkspaceState(createStorage({ "list-rec:last-workspace": '{"projectPath":""}' })),
    /state is invalid/,
  );
});
