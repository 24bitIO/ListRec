# List Rec

A work-in-progress macOS desktop app for recording CSV cue lists, built with Tauri, Rust and Svelte. Recordings stay on the local machine.

## Workflow

1. Create a project and import a CSV in **Cue Lists** using the button or by dropping one file into the drop area. Choose whether it has a header, map the prompt, filename and optional subfolder columns, and map a unique cue ID or generate IDs in the project's CSV copy.
2. Select input and playback devices in **Audio Settings** and save the settings. A missing explicitly selected device must be replaced or reset to the system default.
3. In **Record**, choose a valid cue list and select a cue from the status table. Use its Play button to audition the preferred take, or review the selected cue below. Save cue values, start recording with the transport controls above the waveform, and use the configurable shortcuts: **R** retakes, **T** accepts and immediately starts another take, **N** accepts and starts the next cue, **S** accepts and stops, and **Escape** discards and stops. On the final cue, **N** accepts and stops. Shortcuts do not run while typing. The waveform switches between live audio and the reviewed take.
4. Review saved takes and select a preferred take. Drag the waveform handles to set the fade-in start and fade-out end, and enter fade durations in milliseconds. Arrow keys move a focused handle by 10 ms (100 ms with Shift); Home and End move it to its limits. Audition uses the selected playback device. Source recordings are kept intact, including captured audio outside the edit points; handles cannot include audio from before recording started or after it stopped. Failed or silent recordings remain staged for retry or explicit discard.
5. Preview all numbered takes into the project's `Exports` folder, or selected takes without suffixes into a separate chosen folder. Existing destinations require confirmation. Choose 16 kHz/16-bit mono PCM for PlayWrite or 48 kHz/24-bit mono PCM. Actual quality is limited by the recording device.
6. To clean up exports, scan for orphaned managed exports and unrecognized files, select the candidates and confirm deletion. Source recordings are not included.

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
