<script lang="ts">
  type Point = { min: number; max: number };
  type Marker = { position: number; label: string; color: string };
  type Handle = { id: "start" | "end"; label: string; value: number; min: number; max: number };
  let { points, markers = [], label, handles = [], frames = 0, sampleRate = 1, disabled = false, onhandlechange }: {
    points: Point[]; markers?: Marker[]; label: string; handles?: Handle[];
    frames?: number; sampleRate?: number; disabled?: boolean;
    onhandlechange?: (id: Handle["id"], value: number) => void;
  } = $props();
  let track: HTMLDivElement;
  let drag: { id: Handle["id"]; pointer: number; offset: number } | null = null;
  const y = (value: number) => 50 - Math.max(-1, Math.min(1, value)) * 45;

  function startDrag(event: PointerEvent, handle: Handle) {
    if (disabled || event.button !== 0 || !frames) return;
    const rect = track.getBoundingClientRect();
    drag = { id: handle.id, pointer: event.pointerId, offset: event.clientX - rect.left - handle.value / frames * rect.width };
    event.currentTarget instanceof HTMLElement && event.currentTarget.setPointerCapture(event.pointerId);
    event.preventDefault();
  }

  function dragHandle(event: PointerEvent) {
    if (!drag || drag.pointer !== event.pointerId || disabled) return;
    const rect = track.getBoundingClientRect();
    if (rect.width > 0) onhandlechange?.(drag.id, (event.clientX - rect.left - drag.offset) / rect.width * frames);
  }

  function endDrag(event: PointerEvent) {
    if (drag?.pointer === event.pointerId) drag = null;
  }

  function handleKey(event: KeyboardEvent, handle: Handle) {
    if (disabled) return;
    const step = Math.max(1, Math.round(sampleRate * (event.shiftKey ? 0.1 : 0.01)));
    let value: number;
    switch (event.key) {
      case "ArrowLeft": case "ArrowDown": value = handle.value - step; break;
      case "ArrowRight": case "ArrowUp": value = handle.value + step; break;
      case "Home": value = handle.min; break;
      case "End": value = handle.max; break;
      default: return;
    }
    event.preventDefault();
    event.stopPropagation();
    onhandlechange?.(handle.id, value);
  }
</script>

<div class="track" bind:this={track}>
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
{#each handles as handle (handle.id)}
  <div class={["handle", handle.id, { disabled }]} style:left={`clamp(10px, ${handle.value / frames * 100}%, calc(100% - 10px))`}
    role="slider" aria-label={handle.label} aria-orientation="horizontal"
    aria-valuemin={handle.min} aria-valuemax={handle.max} aria-valuenow={handle.value}
    aria-valuetext={`${(handle.value / sampleRate).toFixed(3)} seconds`}
    aria-disabled={disabled} tabindex={disabled ? -1 : 0}
    onpointerdown={(event) => startDrag(event, handle)} onpointermove={dragHandle}
    onpointerup={endDrag} onpointercancel={endDrag} onlostpointercapture={endDrag}
    onkeydown={(event) => handleKey(event, handle)}>
    <span aria-hidden="true"></span>
  </div>
{/each}
</div>

<style>
  .track { position: relative; }
  svg { display: block; width: 100%; height: 110px; background: #101821; border: 1px solid #405065; border-radius: 6px; }
  .axis { stroke: #39475a; stroke-width: 1; vector-effect: non-scaling-stroke; }
  .wave { stroke: #80dbc2; stroke-width: 1; vector-effect: non-scaling-stroke; }
  .marker { stroke-width: 2; vector-effect: non-scaling-stroke; }
  .handle { position: absolute; height: 50%; width: 20px; transform: translateX(-50%); cursor: ew-resize; touch-action: none; }
  .handle.start { top: 0; }
  .handle.end { top: 50%; }
  .handle::before { content: ""; position: absolute; left: 9px; width: 2px; background: #f0c77f; pointer-events: none; }
  .handle.start::before { top: 0; bottom: -100%; }
  .handle.end::before { top: -100%; bottom: 0; }
  .handle span { position: absolute; top: 0; left: 3px; width: 14px; height: 16px; border-radius: 0 0 4px 4px; background: #f0c77f; }
  .handle.end span { top: auto; bottom: 0; border-radius: 4px 4px 0 0; }
  .handle:focus-visible { outline: 2px solid #fff; outline-offset: -2px; }
  .handle.disabled { cursor: default; opacity: .5; }
</style>
