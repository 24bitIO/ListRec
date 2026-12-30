export type Shortcuts = {
  retake: string;
  accept_another: string;
  accept_next: string;
  accept_stop: string;
  discard: string;
  audition: string;
  previous_cue: string;
  next_cue: string;
};

export const defaultShortcuts: Shortcuts = {
  retake: "Backspace",
  accept_another: "T",
  accept_next: "Space",
  accept_stop: "S",
  discard: "Escape",
  audition: "Enter",
  previous_cue: "ArrowUp",
  next_cue: "ArrowDown",
};

const waveformKeys = new Set([
  "ArrowLeft", "ArrowRight", "Meta+ArrowLeft", "Meta+ArrowRight",
  "Shift+ArrowLeft", "Shift+ArrowRight", "Meta+Shift+ArrowLeft", "Meta+Shift+ArrowRight",
]);

export function shortcutConflict(shortcuts: Shortcuts): boolean {
  const keys = Object.values(shortcuts);
  return keys.some((key) => !key?.trim() || waveformKeys.has(key)) || new Set(keys).size !== keys.length;
}

export function waveformShortcut(key: string | null): { boundary: "start" | "end"; direction: number; fade: boolean } | null {
  switch (key) {
    case "ArrowLeft": return { boundary: "start", direction: -1, fade: false };
    case "ArrowRight": return { boundary: "start", direction: 1, fade: false };
    case "Meta+ArrowLeft": return { boundary: "end", direction: -1, fade: false };
    case "Meta+ArrowRight": return { boundary: "end", direction: 1, fade: false };
    case "Shift+ArrowLeft": return { boundary: "start", direction: -1, fade: true };
    case "Shift+ArrowRight": return { boundary: "start", direction: 1, fade: true };
    case "Meta+Shift+ArrowLeft": return { boundary: "end", direction: -1, fade: true };
    case "Meta+Shift+ArrowRight": return { boundary: "end", direction: 1, fade: true };
    default: return null;
  }
}

export function createWaveformKeyRepeat() {
  let heldKey: string | null = null;
  let timer: ReturnType<typeof setInterval> | null = null;

  function stop() {
    if (timer !== null) clearInterval(timer);
    timer = null;
    heldKey = null;
  }

  return {
    start(key: string, move: (milliseconds: number) => boolean) {
      stop();
      if (!move(10)) return;
      heldKey = key;
      timer = setInterval(() => {
        if (!move(30)) stop();
      }, 100);
    },
    release(key: string) {
      if (key === heldKey || key === "Meta" || key === "Shift") stop();
    },
    stop,
  };
}
