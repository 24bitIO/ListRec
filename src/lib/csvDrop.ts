type Position = { x: number; y: number };
type Bounds = { left: number; right: number; top: number; bottom: number };

export function isOverDropArea(position: Position, bounds: Bounds, pixelRatio: number): boolean {
  const x = position.x / pixelRatio;
  const y = position.y / pixelRatio;
  return x >= bounds.left && x < bounds.right && y >= bounds.top && y < bounds.bottom;
}

export function csvDropPath(paths: string[]): string {
  if (paths.length !== 1) throw new Error("Drop one CSV file at a time.");
  if (!paths[0].toLowerCase().endsWith(".csv")) throw new Error("Drop a CSV file.");
  return paths[0];
}
