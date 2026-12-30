export type EditPoints = { start: number; fade_in_end: number; fade_out_start: number; end: number };
export type Boundary = "start" | "end";

export function boundaryLimits(edit: EditPoints, frames: number, boundary: Boundary): { min: number; max: number } {
  if (boundary === "start") {
    const fade = edit.fade_in_end - edit.start;
    return { min: 0, max: Math.min(edit.end - 1, edit.fade_out_start - fade) };
  }
  const fade = edit.end - edit.fade_out_start;
  return { min: Math.max(edit.start + 1, edit.fade_in_end + fade), max: frames };
}

export function moveBoundary(edit: EditPoints, frames: number, boundary: Boundary, position: number): EditPoints {
  const { min, max } = boundaryLimits(edit, frames, boundary);
  const value = Math.max(min, Math.min(max, Math.round(position)));
  if (boundary === "start") {
    return { ...edit, start: value, fade_in_end: value + edit.fade_in_end - edit.start };
  }
  return { ...edit, end: value, fade_out_start: value - (edit.end - edit.fade_out_start) };
}

export function adjustFade(edit: EditPoints, boundary: Boundary, delta: number): EditPoints {
  if (boundary === "start") {
    return { ...edit, fade_in_end: Math.max(edit.start, Math.min(edit.fade_out_start, edit.fade_in_end + delta)) };
  }
  return { ...edit, fade_out_start: Math.max(edit.fade_in_end, Math.min(edit.end, edit.fade_out_start + delta)) };
}
