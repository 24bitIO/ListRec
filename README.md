# CuePunch

A work-in-progress macOS desktop app for recording CSV cue lists, built with Tauri, Rust and Svelte. Recordings stay on the local machine.

## Workflow

1. Create a project and import a CSV in **Cue Lists** using the button or by dropping one file into the drop area. Choose whether it has a header, map the prompt, filename and optional subfolder columns, and map a unique cue ID or generate IDs in the project's CSV copy.
2. Select input and playback devices in **Audio Settings** and save the settings. A missing explicitly selected device must be replaced or reset to the system default.
3. In **Record**, choose a valid cue list and select a cue from the status table. Use its Play button to audition the preferred take, or review the selected cue below. By default, **Space** starts recording or accepts and starts the next cue, **Backspace** retakes, **T** accepts and immediately starts another take, **S** accepts and stops, and **Escape** discards and stops. On the final cue, **Space** accepts and stops. **Enter** auditions the reviewed take; **Up** and **Down** save any pending cue and take edits and select the previous or next cue. Invalid edits or save errors prevent navigation. These shortcuts are configurable in Settings and do not run while typing; focused buttons retain their normal Space and Enter behavior. Existing shortcut settings are reset once to these new defaults. The waveform switches between live audio and the reviewed take.
   The input meter shows the current level and a five-second peak hold during recording. Use **Monitor input** to check levels before recording; monitoring stops when recording starts or you leave the Record tab. Input gain is software gain applied to the signal recorded and shown on the meter; it applies across projects and changes do not alter existing takes. Excessive gain may cause clipping.
4. Review saved takes and flag a preferred take. The cue list abbreviates IDs to a unique prefix; hover to see the full ID. Cues with take warnings have an amber marker in the cue list; warnings are shown with their takes. Drag the waveform handles to set the fade-in start and fade-out end, and enter fade durations in milliseconds. New takes default to up to 30 ms per fade, shortened when needed to avoid detected speech. **Left** and **Right** move the in point; **Command+Left** and **Command+Right** move the out point. **Shift+Left/Right** moves the fade-in end; **Shift+Command+Left/Right** moves the fade-out start. Tap to move 10 ms, or hold to repeat in 30 ms steps. Audition uses the selected playback device. Source recordings are kept intact, including captured audio outside the edit points; handles cannot include audio from before recording started or after it stopped. Failed or silent recordings remain staged for retry or explicit discard.

Take warnings can be cleared individually or for selected cues after review. Clearing is remembered across project sessions and does not change the audio or dismiss staged-recording errors.
5. Command/Ctrl-click cues to toggle their selection, or Shift-click to select a range. For multiple cues, update their subfolders, reset cue overrides, or delete all their saved and staged takes after confirmation. Delete all takes is also available for a single cue with multiple recordings. Existing takes are not moved when cue paths change.
6. Export all cues or the selected cues to the project's `Exports` folder. By default, only flagged takes are exported without take suffixes; a cue with one take is included even if unflagged, while cues with multiple unflagged takes are skipped. Enable the suffix when desired, or turn off **Only flagged takes** to export every take with suffixes. Review the export totals and confirm replacements; the progress meter counts completed and failed takes. Choose 16 kHz/16-bit mono PCM for PlayWrite or 48 kHz/24-bit mono PCM. Actual quality is limited by the recording device.
7. To clean up exports, scan for orphaned managed exports and unrecognized files, select the candidates and confirm deletion. Source recordings are not included.

Projects contain `list-rec.json`, `CSV/`, `Recordings/` and `Exports/`. Each CSV has its own recording and export folders. Accepted recordings contain cue identity metadata; the project manifest is authoritative. Take indices are not reused after deletion. CSV IDs must remain unique and nonempty; removed cues retain their saved state and recordings. The selected list is checked for missing or mismatched source WAVs while idle. Per-cue overrides do not rewrite CSV values. Existing recordings remain at their original paths after a cue path changes; use **Preview move to current cue path** to review and confirm moving them without overwriting conflicts.

For keyboard-triggered recording transitions, automatic trimming excludes the first 200 ms of the new take and the last 150 ms of the accepted take to reduce key noise. Recording still switches immediately and retains all source audio. Pause briefly before speaking and before advancing; sounds in these windows could be speech, so review the warning and adjust the trim if needed. If nothing is detected outside the windows, the staged take is retained and can be retried including those windows.

## Current limitations

This is not yet a complete implementation of the project plan. Hardware recording, playback, device disconnects and native dialogs still need manual macOS verification. Source recordings are limited by the roughly 4 GiB RIFF WAV size limit; oversized staged audio is retained rather than accepted. Review recordings and back up project files before relying on the app. Filesystem checks reject static symlinks and path traversal, but cannot eliminate concurrent filesystem changes by other programs.

## Development

Install Node.js 22.18 or newer, npm, Rust and the [Tauri macOS prerequisites](https://v2.tauri.app/start/prerequisites/), then run:

```sh
npm install
npm run tauri dev
```

Checks:

```sh
npm run check
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```

The app icon uses Lucide's ISC-licensed `mic` icon. Regenerate the platform icons from `static/cuepunch-icon.svg` with `npm run tauri -- icon static/cuepunch-icon.svg`.
