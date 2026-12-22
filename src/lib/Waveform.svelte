<script lang="ts">
  type Point = { min: number; max: number };
  type Marker = { position: number; label: string; color: string };
  let { points, markers = [], label }: { points: Point[]; markers?: Marker[]; label: string } = $props();
  const y = (value: number) => 50 - Math.max(-1, Math.min(1, value)) * 45;
</script>

<svg viewBox="0 0 1000 100" preserveAspectRatio="none" role="img" aria-label={label}>
  <line x1="0" x2="1000" y1="50" y2="50" class="axis" />
  {#each points as point, index}
    <line
      x1={(index + 0.5) * 1000 / points.length}
      x2={(index + 0.5) * 1000 / points.length}
      y1={y(point.max)}
      y2={y(point.min)}
      class="wave"
    />
  {/each}
  {#each markers as marker}
    <line x1={marker.position * 1000} x2={marker.position * 1000} y1="0" y2="100" stroke={marker.color} class="marker">
      <title>{marker.label}</title>
    </line>
  {/each}
</svg>

<style>
  svg { display: block; width: 100%; height: 110px; background: #101821; border: 1px solid #405065; border-radius: 6px; }
  .axis { stroke: #39475a; stroke-width: 1; vector-effect: non-scaling-stroke; }
  .wave { stroke: #80dbc2; stroke-width: 1; vector-effect: non-scaling-stroke; }
  .marker { stroke-width: 2; vector-effect: non-scaling-stroke; }
</style>
