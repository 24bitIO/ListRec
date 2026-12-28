export type PeakSample = { time: number; level: number };

export function updatePeakHold(samples: PeakSample[], level: number, now: number): PeakSample[] {
  const recent = samples.filter((sample) => now - sample.time < 5000);
  if (Number.isFinite(level) && level > 0) recent.push({ time: now, level });
  return recent;
}

export function meterDb(level: number): number {
  return Math.max(-60, Math.min(0, 20 * Math.log10(Math.max(level, 0.001))));
}
