export type WorkspaceState = {
  projectPath: string;
  listId: string | null;
};

const storageKey = "list-rec:last-workspace";

export function readWorkspaceState(storage: Pick<Storage, "getItem">): WorkspaceState | null {
  const serialized = storage.getItem(storageKey);
  if (serialized === null) return null;

  let value: unknown;
  try {
    value = JSON.parse(serialized);
  } catch {
    throw new Error("Saved workspace state is not valid JSON.");
  }

  if (
    typeof value !== "object" ||
    value === null ||
    !("projectPath" in value) ||
    typeof value.projectPath !== "string" ||
    !value.projectPath ||
    !("listId" in value) ||
    (value.listId !== null && typeof value.listId !== "string")
  ) {
    throw new Error("Saved workspace state is invalid.");
  }

  return { projectPath: value.projectPath, listId: value.listId };
}

export function writeWorkspaceState(
  storage: Pick<Storage, "setItem">,
  state: WorkspaceState,
): void {
  storage.setItem(storageKey, JSON.stringify(state));
}
