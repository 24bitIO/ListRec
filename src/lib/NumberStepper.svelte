<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";

  let {
    id, value, min = 0, max, step = 1, allowFraction = false, wide = false, disabled = false, label, oninput, onchange,
  }: {
    id: string;
    value: string | number;
    min?: number;
    max?: number;
    step?: number;
    allowFraction?: boolean;
    wide?: boolean;
    disabled?: boolean;
    label: string;
    oninput: (value: string) => void;
    onchange?: () => void;
  } = $props();

  function adjust(direction: number) {
    const parsed = Number(value);
    const current = value === "" || !Number.isFinite(parsed) ? Math.min(max ?? Infinity, Math.max(min, 0)) : parsed;
    const next = Math.min(max ?? Infinity, Math.max(min, Number((current + direction * step).toFixed(10))));
    oninput(String(next));
    onchange?.();
  }
</script>

<div class={["number-stepper", { wide }]}>
  <input {id} type="number" {min} {max} step={allowFraction ? "any" : step} value={typeof value === "number" && !Number.isFinite(value) ? "" : value} {disabled}
    oninput={(event) => oninput(event.currentTarget.value)}
    onchange={() => onchange?.()} />
  <div class="stepper-buttons">
    <button type="button" aria-label={`Increase ${label}`} {disabled} onclick={() => adjust(1)}><ChevronUp size={12} aria-hidden="true" /></button>
    <button type="button" aria-label={`Decrease ${label}`} {disabled} onclick={() => adjust(-1)}><ChevronDown size={12} aria-hidden="true" /></button>
  </div>
</div>

<style>
  .number-stepper { display: flex; align-items: stretch; }
  .number-stepper.wide { width: 100%; }
  input { width: calc(4ch + 16px); min-width: 0; color: #edf2f7; background: #111823; border: 1px solid #455268; border-radius: 7px 0 0 7px; padding: 6px 8px; }
  .wide input { flex: 1; width: 0; padding: 10px; }
  input::-webkit-inner-spin-button, input::-webkit-outer-spin-button { appearance: none; margin: 0; }
  input { appearance: textfield; }
  .stepper-buttons { display: flex; flex-direction: column; width: 20px; }
  button { display: flex; flex: 1; align-items: center; justify-content: center; min-height: 16px; padding: 0; color: #e8edf4; background: #293448; border: 1px solid #46546b; cursor: pointer; }
  button:first-child { border-radius: 0 7px 0 0; }
  button:last-child { border-top: 0; border-radius: 0 0 7px 0; }
  button:hover:not(:disabled) { border-color: #80dbc2; }
  button:disabled { opacity: .5; cursor: not-allowed; }
</style>
