<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { confirm, open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import Waveform from "../lib/Waveform.svelte";

  type Mapping = {
    prompt: number | null;
    id: number | null;
    subfolder: number | null;
    filename: number | null;
  };
  type CueList = {
    id: string;
    filename: string;
    has_headers: boolean;
    mapping: Mapping;
    generated_ids: boolean;
    generated_id_header: string | null;
  };
  type Project = {
    version: number;
    id: string;
    name: string;
    lists: CueList[];
    suffix: { prefix: string; width: number; start: number };
    silence_threshold_db: number;
  };
  type OpenProject = { path: string; project: Project };
  type CsvPreview = { columns: string[]; rows: string[][]; row_count: number };
  type MappingField = keyof Mapping;
  type AudioDevice = { id: string; name: string };
  type AudioDevices = { inputs: AudioDevice[]; outputs: AudioDevice[] };
  type Shortcuts = { retake: string; accept_another: string; accept_next: string };
  type DeviceSettings = { input: string | null; output: string | null; shortcuts: Shortcuts };
  type EditPoints = { start: number; fade_in_end: number; fade_out_start: number; end: number };
  type Take = { id: string; index: number; path: string; sample_rate: number; frames: number; edit: EditPoints };
  type CueOverrides = { prompt: string | null; subfolder: string | null; filename: string | null };
  type PendingTake = { id: string; index: number; path: string; error: string | null };
  type CueState = { overrides: CueOverrides; takes: Take[]; pending: PendingTake[]; selected_take: string | null; next_index: number; skipped: boolean };
  type Cue = { id: string; prompt: string; subfolder: string; filename: string; state: CueState };
  type CueListData = { cues: Cue[]; orphaned: string[] };
  type CaptureJob = { id: string; cue_id: string; status: string; message: string | null };
  type CaptureStatus = { recording: boolean; cue_id: string | null; sample_rate: number; frames: number; waveform: { min: number; max: number }[]; error: string | null; jobs: CaptureJob[] };
  type CaptureTarget = { project_path: string; list_id: string; cue_id: string; subfolder: string; filename: string; suffix: Project["suffix"]; threshold_db: number };
  type Analysis = { sample_rate: number; frames: number; waveform: { min: number; max: number }[]; peak: number; clipped: boolean };
  type PlaybackStatus = { state: string; error: string | null };
  type ExportPreview = { destinations: string[]; conflicts: string[]; skipped: string[]; identities: string[] };
  type ExportResult = { exported: number; skipped: string[]; failures: string[] };
  type ExportRequest = { projectPath: string; listId: string; mode: "numbered" | "selected"; destination: string | null; preview: ExportPreview };
  type CleanupCandidate = { path: string; category: "orphaned" | "unrecognized"; fingerprint: string };
  type CleanupResult = { removed: number; failures: string[] };
  type MoveItem = { take_id: string; source: string; destination: string; conflict: boolean; unchanged: boolean };
  type MoveResult = { moved: number; failures: string[] };
  type TakeIssue = { cue_id: string; take_id: string; error: string };

  const mappingFields: { key: MappingField; label: string }[] = [
    { key: "prompt", label: "Prompt" },
    { key: "id", label: "Cue ID" },
    { key: "subfolder", label: "Subfolder" },
    { key: "filename", label: "Filename" },
  ];

  let project = $state<OpenProject | null>(null);
  let selectedId = $state("");
  let preview = $state<CsvPreview | null>(null);
  let mapping = $state<Mapping>({ prompt: null, id: null, subfolder: null, filename: null });
  let newName = $state("");
  let hasHeaders = $state(true);
  let copyFrom = $state("");
  let unregistered = $state<string[]>([]);
  let busy = $state(false);
  let error = $state("");
  let notice = $state("");
  let audioDevices = $state<AudioDevices>({ inputs: [], outputs: [] });
  let inputDevice = $state("");
  let outputDevice = $state("");
  let devicesLoaded = $state(false);
  let deviceSettingsDirty = $state(false);
  let cueData = $state<CueListData | null>(null);
  let cueId = $state("");
  let cuePrompt = $state("");
  let cueSubfolder = $state("");
  let cueFilename = $state("");
  let cueDirty = $state(false);
  let listError = $state(false);
  let shortcuts = $state<Shortcuts>({ retake: "R", accept_another: "T", accept_next: "N" });
  let capture = $state<CaptureStatus | null>(null);
  let suffixPrefix = $state("-T");
  let suffixWidth = $state(2);
  let suffixStart = $state(1);
  let thresholdDb = $state(-40);
  let settingsDirty = $state(false);
  let viewedTakeId = $state("");
  let analysis = $state<Analysis | null>(null);
  let edit = $state<EditPoints | null>(null);
  let editDirty = $state(false);
  let playback = $state<PlaybackStatus>({ state: "idle", error: null });
  let exportFormat = $state<"playwrite" | "high_quality">("playwrite");
  let exportRequest = $state<ExportRequest | null>(null);
  let cleanupCandidates = $state<CleanupCandidate[] | null>(null);
  let cleanupSelected = $state<string[]>([]);
  let movePreview = $state<MoveItem[] | null>(null);
  let takeIssues = $state<TakeIssue[]>([]);
  let takeCheckError = $state("");

  let selected = $derived(project?.project.lists.find((list) => list.id === selectedId));
  let inputMissing = $derived(devicesLoaded && !!inputDevice && !audioDevices.inputs.some((device) => device.id === inputDevice));
  let outputMissing = $derived(devicesLoaded && !!outputDevice && !audioDevices.outputs.some((device) => device.id === outputDevice));
  let cueIndex = $derived(cueData?.cues.findIndex((cue) => cue.id === cueId) ?? -1);
  let currentCue = $derived(cueData?.cues[cueIndex]);
  let recording = $derived(capture?.recording ?? false);
  let playing = $derived(playback.state === "rendering" || playback.state === "playing");
  let viewedTake = $derived(currentCue?.state.takes.find((take) => take.id === viewedTakeId));
  let validEdit = $derived(!!edit && !!viewedTake &&
    [edit.start, edit.fade_in_end, edit.fade_out_start, edit.end].every(Number.isSafeInteger) &&
    0 <= edit.start && edit.start < edit.end && edit.start <= edit.fade_in_end &&
    edit.fade_in_end <= edit.fade_out_start && edit.fade_out_start <= edit.end && edit.end <= viewedTake.frames);

  onMount(() => {
    void perform(async () => {
      const [devices, settings] = await Promise.all([
        invoke<AudioDevices>("list_audio_devices"),
        invoke<DeviceSettings>("get_audio_settings"),
      ]);
      audioDevices = devices;
      inputDevice = settings.input ?? "";
      outputDevice = settings.output ?? "";
      shortcuts = settings.shortcuts;
      deviceSettingsDirty = false;
      devicesLoaded = true;
    });
    let active = true;
    let polling = false;
    let refreshedJobs = "";
    const timer = setInterval(async () => {
      if (polling) return;
      polling = true;
      try {
        const [status, player] = await Promise.all([
          invoke<CaptureStatus>("recording_status"),
          invoke<PlaybackStatus>("playback_status"),
        ]);
        if (active) { capture = status; playback = player; }
        const path = project?.path;
        const listId = selectedId;
        const completedJobs = status.jobs.filter((job) => ["saved", "failed", "discarded"].includes(job.status));
        const revision = JSON.stringify([path, listId, completedJobs.map((job) => [job.id, job.status, job.message])]);
        if (active && path && listId && !busy && completedJobs.length && revision !== refreshedJobs) {
          const updated = await invoke<CueListData>("list_cues", { projectPath: path, listId });
          if (active && project?.path === path && selectedId === listId) {
            cueData = updated;
            refreshedJobs = revision;
          }
        }
      } catch (reason) {
        if (active) error = `Cannot get recording status: ${String(reason)}`;
      } finally {
        polling = false;
      }
    }, 200);
    return () => { active = false; clearInterval(timer); };
  });

  $effect(() => {
    const path = project?.path;
    if (!path) {
      unregistered = [];
      return;
    }
    let active = true;
    const refresh = async () => {
      try {
        const files = await invoke<string[]>("discover_csv", { projectPath: path });
        if (active) unregistered = files;
      } catch (reason) {
        if (active) error = `Cannot scan the CSV folder: ${String(reason)}`;
      }
    };
    void refresh();
    const timer = setInterval(refresh, 5000);
    return () => {
      active = false;
      clearInterval(timer);
    };
  });

  $effect(() => {
    const path = project?.path;
    const listId = selectedId;
    const mapped = selected?.mapping.id != null;
    takeIssues = [];
    takeCheckError = "";
    if (!path || !listId || !mapped) return;
    let active = true;
    let polling = false;
    const check = async () => {
      if (polling || busy || recording) return;
      polling = true;
      try {
        const issues = await invoke<TakeIssue[]>("check_take_files", { projectPath: path, listId });
        if (active) { takeIssues = issues; takeCheckError = ""; }
      } catch (reason) {
        if (active) takeCheckError = `Cannot check source recordings: ${String(reason)}`;
      } finally {
        polling = false;
      }
    };
    void check();
    const timer = setInterval(check, 5000);
    return () => { active = false; clearInterval(timer); };
  });

  $effect(() => {
    const path = project?.path;
    const listId = selectedId;
    if (!path || !listId) return;
    let active = true;
    const timer = setInterval(async () => {
      if (busy || recording) return;
      try {
        const updated = await invoke<CsvPreview>("preview_list", { projectPath: path, listId });
        const list = project?.project.lists.find((item) => item.id === listId);
        const updatedCues = list?.mapping.id !== null && list?.mapping.id !== undefined
          ? await invoke<CueListData>("list_cues", { projectPath: path, listId })
          : null;
        if (active) {
          listError = false;
          preview = updated;
          cueData = updatedCues;
          if (updatedCues && !cueDirty) {
            const cue = updatedCues.cues.find((item) => item.id === cueId);
            if (cue) setCueFields(cue);
            else if (updatedCues.cues[0]) selectCue(updatedCues.cues[0]);
            else cueId = "";
          }
        }
      } catch (reason) {
        if (active) {
          listError = true;
          if (!cueDirty) cueData = null;
          error = `Cannot refresh cue list: ${String(reason)}`;
        }
      }
    }, 5000);
    return () => {
      active = false;
      clearInterval(timer);
    };
  });

  async function perform(action: () => Promise<void>) {
    busy = true;
    error = "";
    notice = "";
    try {
      await action();
    } catch (reason) {
      error = String(reason);
    } finally {
      busy = false;
    }
  }

  async function createProject() {
    await perform(async () => {
      if (!newName.trim()) throw new Error("Enter a project name.");
      const parent = await open({ directory: true, multiple: false, title: "Choose project location" });
      if (!parent) return;
      project = await invoke<OpenProject>("create_project", { parent, name: newName });
      exportRequest = null;
      cleanupCandidates = null;
      selectedId = "";
      preview = null;
      cueData = null;
      loadProjectSettings(project.project);
    });
  }

  async function openProject() {
    await perform(async () => {
      const path = await open({ directory: true, multiple: false, title: "Choose a project folder" });
      if (!path) return;
      project = await invoke<OpenProject>("open_project", { path });
      exportRequest = null;
      cleanupCandidates = null;
      selectedId = "";
      preview = null;
      cueData = null;
      loadProjectSettings(project.project);
    });
  }

  async function loadList(list: CueList) {
    if (!project) return;
    const data = await invoke<CsvPreview>("preview_list", {
      projectPath: project.path,
      listId: list.id,
    });
    selectedId = list.id;
    exportRequest = null;
    preview = data;
    mapping = { ...list.mapping };
    copyFrom = "";
    cueData = list.mapping.id === null
      ? null
      : await invoke<CueListData>("list_cues", { projectPath: project.path, listId: list.id });
    listError = false;
    if (cueData?.cues[0]) selectCue(cueData.cues[0]);
    else cueId = "";
  }

  async function selectList(list: CueList) {
    await perform(async () => loadList(list));
  }

  async function importCsv() {
    await perform(async () => {
      if (!project) return;
      const source = await open({
        multiple: false,
        title: "Choose a CSV file",
        filters: [{ name: "CSV files", extensions: ["csv"] }],
      });
      if (!source) return;
      project = await invoke<OpenProject>("import_csv", {
        projectPath: project.path,
        source,
        hasHeaders,
      });
      const list = project.project.lists.at(-1);
      if (list) await loadList(list);
      notice = "CSV imported into the project.";
    });
  }

  async function registerCsv(filename: string) {
    await perform(async () => {
      if (!project) return;
      project = await invoke<OpenProject>("register_csv", {
        projectPath: project.path,
        filename,
        hasHeaders,
      });
      unregistered = unregistered.filter((name) => name !== filename);
      const list = project.project.lists.at(-1);
      if (list) await loadList(list);
      notice = "CSV added to the project.";
    });
  }

  async function saveMapping() {
    await perform(async () => {
      if (!project || !selected) return;
      project = await invoke<OpenProject>("set_mapping", {
        projectPath: project.path,
        listId: selected.id,
        mapping,
      });
      const list = project.project.lists.find((item) => item.id === selectedId);
      if (list) await loadList(list);
      notice = "Column mapping saved.";
    });
  }

  async function generateCueIds() {
    await perform(async () => {
      if (!project || !selected) return;
      if (mapping.id !== null) throw new Error("Clear the Cue ID mapping before generating IDs.");
      const listId = selected.id;
      project = await invoke<OpenProject>("set_mapping", {
        projectPath: project.path,
        listId,
        mapping,
      });
      project = await invoke<OpenProject>("generate_cue_ids", { projectPath: project.path, listId });
      const list = project.project.lists.find((item) => item.id === listId);
      if (list) await loadList(list);
      notice = "Cue IDs were saved to the project's CSV copy.";
    });
  }

  async function refreshDevices() {
    await perform(async () => {
      audioDevices = await invoke<AudioDevices>("list_audio_devices");
      devicesLoaded = true;
    });
  }

  async function saveDevices() {
    await perform(async () => {
      await invoke("set_audio_settings", {
        settings: { input: inputDevice || null, output: outputDevice || null, shortcuts },
      });
      deviceSettingsDirty = false;
      notice = "Audio devices saved.";
    });
  }

  async function copyMapping() {
    await perform(async () => {
      const source = project?.project.lists.find((list) => list.id === copyFrom);
      if (!source || !project || !selected || !preview) return;
      const sourcePreview = await invoke<CsvPreview>("preview_list", {
        projectPath: project.path,
        listId: source.id,
      });
      const copied: Mapping = { prompt: null, id: null, subfolder: null, filename: null };
      for (const { key } of mappingFields) {
        const index = source.mapping[key];
        if (index === null) continue;
        if (index >= sourcePreview.columns.length) {
          throw new Error("The source mapping refers to a column that no longer exists.");
        }
        if (source.has_headers && selected.has_headers) {
          const name = sourcePreview.columns[index];
          const matches = preview.columns.flatMap((column, i) => column === name ? [i] : []);
          if (matches.length !== 1 || sourcePreview.columns.filter((column) => column === name).length !== 1) {
            throw new Error(`Column "${name}" is missing or ambiguous. Map it manually.`);
          }
          copied[key] = matches[0];
        } else {
          if (index >= preview.columns.length) {
            throw new Error("The source mapping refers to columns that do not exist in this CSV.");
          }
          copied[key] = index;
        }
      }
      mapping = copied;
      notice = source.has_headers && selected.has_headers
        ? "Mapping copied by column name. Review and save it."
        : "Mapping copied by column position. Review and save it.";
    });
  }

  function setColumn(key: MappingField, value: string) {
    mapping = { ...mapping, [key]: value === "" ? null : Number(value) };
  }

  function setCueFields(cue: Cue) {
    cuePrompt = cue.prompt;
    cueSubfolder = cue.subfolder;
    cueFilename = cue.filename;
    cueDirty = false;
  }

  function selectCue(cue: Cue) {
    cueId = cue.id;
    setCueFields(cue);
    viewedTakeId = "";
    analysis = null;
    edit = null;
    editDirty = false;
    movePreview = null;
  }

  async function refreshCues() {
    if (!project || !selected) return;
    cueData = await invoke<CueListData>("list_cues", { projectPath: project.path, listId: selected.id });
  }

  async function viewTake(take: Take) {
    await perform(async () => {
      if (!project || !selected || !currentCue) return;
      const result = await invoke<Analysis>("analyse_take", {
        projectPath: project.path, listId: selected.id, cueId: currentCue.id, takeId: take.id,
      });
      viewedTakeId = take.id;
      analysis = result;
      edit = { ...take.edit };
      editDirty = false;
    });
  }

  async function saveEdit() {
    await perform(async () => {
      if (!project || !selected || !currentCue || !viewedTake || !edit || !validEdit) throw new Error("Enter valid trim and fade points.");
      cueData = await invoke<CueListData>("set_take_edit", {
        projectPath: project.path, listId: selected.id, cueId: currentCue.id, takeId: viewedTake.id, edit,
      });
      editDirty = false;
      notice = "Take edit saved; source audio is unchanged.";
    });
  }

  async function selectPreferred(takeId: string | null) {
    await perform(async () => {
      if (!project || !selected || !currentCue) return;
      cueData = await invoke<CueListData>("set_take_selection", {
        projectPath: project.path, listId: selected.id, cueId: currentCue.id, takeId,
      });
    });
  }

  async function playTake() {
    await perform(async () => {
      if (!project || !selected || !currentCue || !viewedTake || !edit || !validEdit) throw new Error("Enter valid trim and fade points.");
      if (outputMissing || deviceSettingsDirty) throw new Error("Save an available playback device before listening.");
      await invoke("play_take", { projectPath: project.path, listId: selected.id, cueId: currentCue.id, takeId: viewedTake.id, edit });
      playback = await invoke<PlaybackStatus>("playback_status");
    });
  }

  async function stopPlayback() {
    await perform(async () => {
      await invoke("stop_playback");
      playback = await invoke<PlaybackStatus>("playback_status");
    });
  }

  async function deleteTake(take: Take) {
    await perform(async () => {
      if (!project || !selected || !currentCue) return;
      if (!await confirm(`Permanently delete source recording ${take.path}?`, { title: "Delete take", kind: "warning" })) return;
      await invoke("delete_take", { projectPath: project.path, listId: selected.id, cueId: currentCue.id, takeId: take.id });
      if (viewedTakeId === take.id) { viewedTakeId = ""; analysis = null; edit = null; editDirty = false; }
      await refreshCues();
      notice = "Source take deleted.";
    });
  }

  async function resolvePending(take: PendingTake, discard: boolean) {
    await perform(async () => {
      if (!project || !selected || !currentCue) return;
      if (discard && !await confirm(`Permanently discard staged take ${take.index}?`, { title: "Discard staged audio", kind: "warning" })) return;
      const target: CaptureTarget = {
        project_path: project.path, list_id: selected.id, cue_id: currentCue.id,
        subfolder: currentCue.subfolder, filename: currentCue.filename,
        suffix: { ...project.project.suffix }, threshold_db: project.project.silence_threshold_db,
      };
      if (discard) {
        await invoke("discard_pending_take", { target, takeId: take.id });
      } else {
        await invoke("retry_pending_take", { target, takeId: take.id, thresholdDb });
      }
      await refreshCues();
      notice = discard ? "Staged audio discarded." : "Take queued for retry.";
    });
  }

  async function previewExport(mode: "numbered" | "selected") {
    await perform(async () => {
      if (!project || !selected) return;
      let destination: string | null = null;
      if (mode === "selected") {
        destination = await open({ directory: true, multiple: false, title: "Choose selected-take export folder" });
        if (!destination) return;
      }
      const request = { projectPath: project.path, listId: selected.id, mode, destination };
      const preview = await invoke<ExportPreview>("preview_export", request);
      exportRequest = { ...request, preview };
    });
  }

  async function exportTakes() {
    await perform(async () => {
      if (!exportRequest) return;
      const { preview, ...request } = exportRequest;
      if (preview.conflicts.length && !await confirm(
        `Replace ${preview.conflicts.length} existing file(s)? Review the listed paths first.`,
        { title: "Replace exports", kind: "warning" },
      )) return;
      const result = await invoke<ExportResult>("export_takes", {
        ...request, format: exportFormat, confirmedConflicts: preview.conflicts,
        expectedDestinations: preview.destinations, expectedIdentities: preview.identities, expectedSkipped: preview.skipped,
      });
      exportRequest = null;
      notice = `Exported ${result.exported} take(s); skipped ${result.skipped.length} cue(s).`;
      if (result.failures.length) error = `Export failures:\n${result.failures.join("\n")}`;
    });
  }

  async function previewCleanup() {
    await perform(async () => {
      if (!project) return;
      cleanupCandidates = await invoke<CleanupCandidate[]>("preview_cleanup", { projectPath: project.path });
      cleanupSelected = [];
    });
  }

  async function previewMoves() {
    await perform(async () => {
      if (!project || !selected || !currentCue) return;
      movePreview = await invoke<MoveItem[]>("preview_move_takes", {
        projectPath: project.path, listId: selected.id, cueId: currentCue.id,
      });
    });
  }

  async function moveTakes() {
    await perform(async () => {
      if (!project || !selected || !currentCue || !movePreview) return;
      if (!await confirm("Move these source recordings to the previewed paths?", { title: "Move recordings", kind: "warning" })) return;
      const result = await invoke<MoveResult>("move_takes", {
        projectPath: project.path, listId: selected.id, cueId: currentCue.id, expected: movePreview,
      });
      movePreview = null;
      await refreshCues();
      notice = `Moved ${result.moved} source recording(s).`;
      if (result.failures.length) error = `Move failures:\n${result.failures.join("\n")}`;
    });
  }

  async function purgeExports() {
    await perform(async () => {
      if (!project || !cleanupCandidates) return;
      const selected = cleanupCandidates.filter((candidate) => cleanupSelected.includes(candidate.path));
      if (!selected.length) return;
      if (!await confirm(`Permanently delete ${selected.length} selected export file(s)?`, { title: "Purge exports", kind: "warning" })) return;
      const result = await invoke<CleanupResult>("purge_exports", { projectPath: project.path, selected });
      cleanupCandidates = null;
      cleanupSelected = [];
      notice = `Removed ${result.removed} export file(s).`;
      if (result.failures.length) error = `Cleanup failures:\n${result.failures.join("\n")}`;
    });
  }

  async function saveCue(reset = false) {
    await perform(async () => {
      if (!project || !selected || !currentCue) return;
      const oldSubfolder = currentCue.subfolder;
      const oldFilename = currentCue.filename;
      cueData = await invoke<CueListData>("set_cue_overrides", {
        projectPath: project.path,
        listId: selected.id,
        cueId: currentCue.id,
        overrides: reset
          ? { prompt: null, subfolder: null, filename: null }
          : { prompt: cuePrompt, subfolder: cueSubfolder, filename: cueFilename },
      });
      const cue = cueData.cues.find((item) => item.id === cueId);
      if (cue) setCueFields(cue);
      notice = reset ? "Cue values reset to CSV." : "Cue values saved.";
      movePreview = null;
      if (cue?.state.takes.length && (cue.subfolder !== oldSubfolder || cue.filename !== oldFilename)) {
        notice += " Existing takes remain in place; preview a move below if desired.";
      }
    });
  }

  async function toggleSkipped() {
    await perform(async () => {
      if (!project || !selected || !currentCue) return;
      const skipped = !currentCue.state.skipped;
      cueData = await invoke<CueListData>("set_cue_skipped", {
        projectPath: project.path, listId: selected.id, cueId: currentCue.id, skipped,
      });
      if (skipped && cueIndex + 1 < cueData.cues.length) selectCue(cueData.cues[cueIndex + 1]);
    });
  }

  function loadProjectSettings(value: Project) {
    suffixPrefix = value.suffix.prefix;
    suffixWidth = value.suffix.width;
    suffixStart = value.suffix.start;
    thresholdDb = value.silence_threshold_db;
    settingsDirty = false;
  }

  async function saveProjectSettings() {
    await perform(async () => {
      if (!project) return;
      if (!Number.isInteger(suffixWidth) || !Number.isInteger(suffixStart) || !Number.isFinite(thresholdDb)) {
        throw new Error("Enter valid numeric recording settings.");
      }
      project = await invoke<OpenProject>("set_take_suffix", {
        projectPath: project.path, suffix: { prefix: suffixPrefix, width: suffixWidth, start: suffixStart },
      });
      project = await invoke<OpenProject>("set_silence_threshold", {
        projectPath: project.path, thresholdDb,
      });
      loadProjectSettings(project.project);
      notice = "Recording settings saved.";
    });
  }

  function shortcutKey(event: KeyboardEvent): string | null {
    if (["Control", "Meta", "Alt", "Shift"].includes(event.key)) return null;
    const keys = [
      event.ctrlKey ? "Ctrl" : "",
      event.metaKey ? "Meta" : "",
      event.altKey ? "Alt" : "",
      event.shiftKey ? "Shift" : "",
      event.key === " " ? "Space" : event.key.length === 1 ? event.key.toUpperCase() : event.key,
    ];
    return keys.filter(Boolean).join("+");
  }

  function bindShortcut(event: KeyboardEvent, field: keyof Shortcuts) {
    if (event.key === "Tab") return;
    event.preventDefault();
    const key = shortcutKey(event);
    if (key) {
      shortcuts = { ...shortcuts, [field]: key };
      deviceSettingsDirty = true;
    }
  }

  function targetFor(cue: Cue): CaptureTarget {
    if (!project || !selected) throw new Error("Select a cue list.");
    if (!cue.filename.trim()) throw new Error(`Cue ${cue.id} needs a filename before recording.`);
    return {
      project_path: project.path, list_id: selected.id, cue_id: cue.id,
      subfolder: cue.subfolder, filename: cue.filename, suffix: { ...project.project.suffix },
      threshold_db: project.project.silence_threshold_db,
    };
  }

  async function startRecording() {
    await perform(async () => {
      if (!currentCue || cueDirty || editDirty || playing || listError || settingsDirty || inputMissing || deviceSettingsDirty) {
        throw new Error("Save cue and recording settings and select an available input before recording.");
      }
      await invoke("start_recording", { target: targetFor(currentCue) });
      capture = await invoke<CaptureStatus>("recording_status");
    });
  }

  async function transitionRecording(action: "retake" | "accept_another" | "accept_next" | "finish" | "discard") {
    if (!recording) {
      if (action === "retake") await startRecording();
      return;
    }
    await perform(async () => {
      const next = action === "accept_next" && cueData && cueIndex + 1 < cueData.cues.length
        ? cueData.cues[cueIndex + 1] : null;
      await invoke("transition_recording", { action, next: next ? targetFor(next) : null });
      if (next) selectCue(next);
      capture = await invoke<CaptureStatus>("recording_status");
    });
  }

  function handleShortcut(event: KeyboardEvent) {
    const target = event.target;
    if (event.repeat || busy || playing || editDirty || (target instanceof HTMLElement &&
      (["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName) || target.isContentEditable))) return;
    const key = shortcutKey(event);
    if (key === shortcuts.retake) {
      event.preventDefault();
      void transitionRecording("retake");
    } else if (recording && key === shortcuts.accept_another) {
      event.preventDefault();
      void transitionRecording("accept_another");
    } else if (recording && key === shortcuts.accept_next) {
      event.preventDefault();
      void transitionRecording("accept_next");
    }
  }
</script>

<svelte:window onkeydown={handleShortcut} />

<svelte:head>
  <title>List Rec</title>
</svelte:head>

<div class="app">
  <header>
    <div>
      <p class="eyebrow">CUE LIST RECORDING</p>
      <h1>List Rec</h1>
    </div>
    {#if project}
      <div class="project-name">{project.project.name}<span>{project.path}</span></div>
      <button onclick={openProject} disabled={busy || cueDirty || editDirty || playing || recording}>Open project</button>
    {/if}
  </header>

  {#if error}
    <div class="message error" role="alert">{error}</div>
  {/if}
  {#if notice}
    <div class="message notice" role="status">{notice}</div>
  {/if}

  <details class="device-settings card">
    <summary>Audio devices</summary>
    <p>Selections apply across projects. System defaults are used until changed.</p>
    <div class="mapping">
      <label>
        Input
        <select bind:value={inputDevice} onchange={() => deviceSettingsDirty = true} disabled={busy || recording || playing || !devicesLoaded}>
          <option value="">System default</option>
          {#if inputMissing}<option value={inputDevice}>Unavailable: {inputDevice}</option>{/if}
          {#each audioDevices.inputs as device (device.id)}
            <option value={device.id}>{device.name}</option>
          {/each}
        </select>
      </label>
      <label>
        Playback
        <select bind:value={outputDevice} onchange={() => deviceSettingsDirty = true} disabled={busy || recording || playing || !devicesLoaded}>
          <option value="">System default</option>
          {#if outputMissing}<option value={outputDevice}>Unavailable: {outputDevice}</option>{/if}
          {#each audioDevices.outputs as device (device.id)}
            <option value={device.id}>{device.name}</option>
          {/each}
        </select>
      </label>
    </div>
    {#if inputMissing || outputMissing}
      <p class="unfinished">A selected device is unavailable. Choose a replacement.</p>
    {/if}
    <h3>Keyboard shortcuts</h3>
    <p>Select a shortcut field and press the desired keys. Shortcuts do not trigger while typing.</p>
    <div class="mapping">
      {#each [
        { key: "retake" as const, label: "Retake / start" },
        { key: "accept_another" as const, label: "Accept and record another" },
        { key: "accept_next" as const, label: "Accept and next cue" },
      ] as shortcut}
        <label>{shortcut.label}
          <input readonly value={shortcuts[shortcut.key]} onkeydown={(event) => bindShortcut(event, shortcut.key)} disabled={busy || recording} />
        </label>
      {/each}
    </div>
    <div class="actions">
      <button onclick={refreshDevices} disabled={busy || recording}>Refresh devices</button>
      <button onclick={saveDevices} disabled={busy || recording || playing || !devicesLoaded || inputMissing || outputMissing}>Save devices and shortcuts</button>
    </div>
    {#if deviceSettingsDirty}<p class="unfinished">Save device and shortcut changes before recording.</p>{/if}
  </details>

  {#if !project}
    <main class="welcome">
      <section class="card">
        <h2>Start a project</h2>
        <p>Create a project folder for your CSV cue lists and exported recordings.</p>
        <label for="project-name">Project name</label>
        <input id="project-name" bind:value={newName} placeholder="My recording project" />
        <div class="actions">
          <button class="primary" onclick={createProject} disabled={busy}>Create project</button>
          <button onclick={openProject} disabled={busy}>Open existing project</button>
        </div>
      </section>
    </main>
  {:else}
    <main class="workspace">
      <aside class="card lists">
        <div class="section-heading">
          <h2>Cue lists</h2>
          <span>{project.project.lists.length}</span>
        </div>
        <label class="checkbox"><input type="checkbox" bind:checked={hasHeaders} /> CSV has a header row</label>
        <button class="full" onclick={importCsv} disabled={busy || cueDirty || editDirty || playing || recording}>Import CSV</button>
        <nav aria-label="Cue lists">
          {#each project.project.lists as list (list.id)}
            <button class={{ active: list.id === selectedId }} onclick={() => selectList(list)} disabled={busy || cueDirty || editDirty || playing || recording}>
              {list.filename}
            </button>
          {:else}
            <p class="muted">Import a CSV to begin.</p>
          {/each}
        </nav>
        {#if unregistered.length}
          <h3>Found in CSV folder</h3>
          <p class="muted">Add files using the header setting above.</p>
          <nav aria-label="Unregistered CSV files">
            {#each unregistered as filename (filename)}
              <button onclick={() => registerCsv(filename)} disabled={busy || cueDirty || editDirty || playing || recording}>Add {filename}</button>
            {/each}
          </nav>
        {/if}
      </aside>

      <section class="card content">
        {#if selected && preview}
          <div class="section-heading">
            <div>
              <p class="eyebrow">COLUMN MAPPING</p>
              <h2>{selected.filename}</h2>
            </div>
            <span>{preview.row_count} cues</span>
          </div>
          <p>Choose the CSV columns used for each cue.</p>
          <div class="mapping">
            {#each mappingFields as field (field.key)}
              <label>
                {field.label}
                <select
                  value={mapping[field.key] === null ? "" : String(mapping[field.key])}
                  onchange={(event) => setColumn(field.key, event.currentTarget.value)}
                  disabled={busy || recording}
                >
                  <option value="">Not assigned</option>
                  {#each preview.columns as column, index}
                    <option value={String(index)}>{column} (column {index + 1})</option>
                  {/each}
                </select>
              </label>
            {/each}
          </div>
          <div class="actions">
            <button class="primary" onclick={saveMapping} disabled={busy || cueDirty || editDirty || playing || recording}>Save mapping</button>
            <button onclick={generateCueIds} disabled={busy || cueDirty || editDirty || playing || recording || mapping.id !== null}>Generate cue IDs</button>
            {#if project.project.lists.length > 1}
              <label class="copy-label">
                Copy from
                <select bind:value={copyFrom} disabled={busy || recording}>
                  <option value="">Choose a cue list</option>
                  {#each project.project.lists.filter((list) => list.id !== selectedId) as list}
                    <option value={list.id}>{list.filename}</option>
                  {/each}
                </select>
              </label>
              <button onclick={copyMapping} disabled={busy || recording || !copyFrom}>Copy mapping</button>
            {/if}
          </div>
          <p class="muted">
            {#if selected.generated_ids}
              Generated IDs are stored in the project's CSV copy.
            {:else}
              Map an existing unique ID column, or generate IDs in the project's CSV copy.
            {/if}
          </p>
          <h3>CSV preview</h3>
          <div class="table-wrap">
            <table>
              <thead><tr>{#each preview.columns as column}<th>{column}</th>{/each}</tr></thead>
              <tbody>
                {#each preview.rows as row}
                  <tr>{#each row as cell}<td>{cell}</td>{/each}</tr>
                {/each}
              </tbody>
            </table>
          </div>
          {#if preview.row_count > preview.rows.length}
            <p class="muted">Showing the first {preview.rows.length} cues.</p>
          {/if}
          <details class="record-settings">
            <summary>Recording settings</summary>
            <div class="mapping">
              <label>Take suffix prefix
                <input bind:value={suffixPrefix} oninput={() => settingsDirty = true} disabled={busy || recording} />
              </label>
              <label>Index padding
                <input type="number" min="1" max="8" bind:value={suffixWidth} oninput={() => settingsDirty = true} disabled={busy || recording} />
              </label>
              <label>Starting index
                <input type="number" min="1" bind:value={suffixStart} oninput={() => settingsDirty = true} disabled={busy || recording} />
              </label>
              <label>Silence threshold (dBFS)
                <input type="number" min="-100" max="0" bind:value={thresholdDb} oninput={() => settingsDirty = true} disabled={busy || recording} />
              </label>
            </div>
            <button onclick={saveProjectSettings} disabled={busy || recording || !settingsDirty}>Save recording settings</button>
          </details>
          <section class="cue-editor">
            <div class="section-heading">
              <h3>Recording cue</h3>
              {#if cueData}<span>{cueIndex + 1} of {cueData.cues.length} · {cueData.cues.filter((cue) => cue.state.takes.length > 0).length} recorded · {cueData.cues.filter((cue) => cue.state.skipped).length} skipped</span>{/if}
            </div>
            {#if cueData?.orphaned.length}
              <p class="unfinished">{cueData.orphaned.length} removed cue(s) still have saved state. Their files have not been deleted.</p>
            {/if}
            {#if listError}<p class="unfinished">Cue list refresh failed. Resolve the CSV issue before recording.</p>{/if}
            {#if takeCheckError}<p class="unfinished" role="alert">{takeCheckError}</p>{/if}
            {#if takeIssues.length}<p class="unfinished" role="alert">{takeIssues.length} source recording(s) are missing or do not match their saved take.</p>{/if}
            {#if currentCue && cueData}
              <p class="muted">Cue ID: {currentCue.id}</p>
              <div class="mapping">
                <label class="wide">Prompt
                  <textarea bind:value={cuePrompt} oninput={() => cueDirty = true} disabled={recording}></textarea>
                </label>
                <label>Subfolder
                  <input bind:value={cueSubfolder} oninput={() => cueDirty = true} disabled={recording} />
                </label>
                <label>Filename
                  <input bind:value={cueFilename} oninput={() => cueDirty = true} disabled={recording} />
                </label>
              </div>
              <div class="actions">
                <button onclick={() => selectCue(cueData!.cues[cueIndex - 1])} disabled={busy || recording || playing || cueDirty || editDirty || cueIndex <= 0}>Previous cue</button>
                <button onclick={() => selectCue(cueData!.cues[cueIndex + 1])} disabled={busy || recording || playing || cueDirty || editDirty || cueIndex >= cueData.cues.length - 1}>Next cue</button>
                <button class="primary" onclick={() => saveCue()} disabled={busy || recording || !cueDirty}>Save cue values</button>
                <button onclick={() => setCueFields(currentCue!)} disabled={busy || recording || !cueDirty}>Discard changes</button>
                <button onclick={() => saveCue(true)} disabled={busy || recording}>Reset to CSV</button>
                <button onclick={toggleSkipped} disabled={busy || recording || playing || cueDirty || editDirty}>
                  {currentCue.state.skipped ? "Unskip cue" : "Skip cue"}
                </button>
              </div>
              {#if currentCue.state.skipped}<p class="muted">This cue is marked skipped.</p>{/if}
              {#if cueDirty}<p class="muted">Save or reset cue values before navigating.</p>{/if}
              <div class="recorder">
                <div class="section-heading">
                  <h3>{recording ? "Recording" : "Ready to record"}</h3>
                  {#if recording && capture}<span>{(capture.frames / capture.sample_rate).toFixed(1)} s</span>{/if}
                </div>
                <Waveform points={recording ? (capture?.waveform ?? []) : []} label="Live recording waveform" />
                {#if capture?.error}<p class="unfinished" role="alert">{capture.error}</p>{/if}
                {#if settingsDirty}<p class="unfinished">Save recording settings before recording.</p>{/if}
                <div class="actions">
                  <button class="primary" onclick={() => recording ? transitionRecording("retake") : startRecording()} disabled={busy || (!recording && (cueDirty || editDirty || playing || listError || settingsDirty || inputMissing || deviceSettingsDirty))}>
                    {recording ? "Retake" : "Record"} ({shortcuts.retake})
                  </button>
                  <button onclick={() => transitionRecording("accept_another")} disabled={busy || !recording || !!capture?.error}>Accept + new take ({shortcuts.accept_another})</button>
                  <button onclick={() => transitionRecording("accept_next")} disabled={busy || !recording || !!capture?.error}>Accept + next cue ({shortcuts.accept_next})</button>
                  <button onclick={() => transitionRecording("finish")} disabled={busy || !recording || !!capture?.error}>Accept + stop</button>
                  <button onclick={() => transitionRecording("discard")} disabled={busy || !recording}>Discard + stop</button>
                </div>
                {#each capture?.jobs.filter((job) => job.status === "failed") ?? [] as job (job.id)}
                  <p class="unfinished" role="alert">Cue {job.cue_id}: {job.message}</p>
                {/each}
                {#each capture?.jobs.filter((job) => job.status === "saved" && job.message) ?? [] as job (job.id)}
                  <p class="unfinished">Cue {job.cue_id}: {job.message}</p>
                {/each}
              </div>
              <section class="takes">
                <h3>Saved takes</h3>
                {#each currentCue.state.takes as take (take.id)}
                  <div class="take-row">
                    <span>Take {take.index}: {take.path}{currentCue.state.selected_take === take.id ? " (selected)" : ""}</span>
                    {#if takeIssues.find((issue) => issue.take_id === take.id)}
                      <span class="unfinished">{takeIssues.find((issue) => issue.take_id === take.id)?.error}</span>
                    {/if}
                    <button onclick={() => viewTake(take)} disabled={busy || recording || playing || editDirty}>Review</button>
                    <button onclick={() => selectPreferred(currentCue!.state.selected_take === take.id ? null : take.id)} disabled={busy || recording || playing}>
                      {currentCue.state.selected_take === take.id ? "Clear selection" : "Select"}
                    </button>
                    <button onclick={() => deleteTake(take)} disabled={busy || recording || playing || editDirty}>Delete</button>
                  </div>
                {:else}
                  <p class="muted">No saved takes yet.</p>
                {/each}
                {#if currentCue.state.takes.length}
                  <button onclick={previewMoves} disabled={busy || recording || playing || cueDirty || editDirty}>Preview move to current cue path</button>
                  {#if movePreview}
                    <div class="export-paths">
                      {#each movePreview as item (item.take_id)}
                        <div>{item.source} → {item.destination}{item.conflict ? " (CONFLICT)" : item.unchanged ? " (unchanged)" : ""}</div>
                      {/each}
                    </div>
                    <div class="actions">
                      <button onclick={moveTakes} disabled={busy || recording || playing || cueDirty || editDirty || movePreview.some((item) => item.conflict) || !movePreview.some((item) => !item.unchanged)}>Confirm move</button>
                      <button onclick={() => movePreview = null} disabled={busy}>Cancel move</button>
                    </div>
                  {/if}
                {/if}
                {#if currentCue.state.pending.length}
                  <h3>Staged recordings</h3>
                  {#each currentCue.state.pending as pending (pending.id)}
                    <div class="take-row">
                      <span>Take {pending.index}: {pending.error ?? "Pending or processing"}</span>
                      <button onclick={() => resolvePending(pending, false)} disabled={busy || recording || playing || capture?.jobs.some((job) => job.id === pending.id && ["processing", "queued", "discarding"].includes(job.status))}>Retry</button>
                      <button onclick={() => resolvePending(pending, true)} disabled={busy || recording || playing || capture?.jobs.some((job) => job.id === pending.id && ["processing", "queued", "discarding"].includes(job.status))}>Discard</button>
                    </div>
                  {/each}
                {/if}
                {#if viewedTake && analysis && edit}
                  <h3>Review take {viewedTake.index}</h3>
                  <p class="muted">Full source waveform. Points are sample frames at {analysis.sample_rate} Hz; the source is never altered.</p>
                  <Waveform points={analysis.waveform} label="Saved take waveform" markers={[
                    { position: edit.start / analysis.frames, label: "Trim start", color: "#f0c77f" },
                    { position: edit.fade_in_end / analysis.frames, label: "Fade in end", color: "#a99afa" },
                    { position: edit.fade_out_start / analysis.frames, label: "Fade out start", color: "#a99afa" },
                    { position: edit.end / analysis.frames, label: "Trim end", color: "#f0c77f" },
                  ]} />
                  {#if analysis.clipped}<p class="unfinished">This take may be clipped.</p>{:else if analysis.peak < 0.05}<p class="unfinished">This take is very quiet.</p>{/if}
                  <div class="mapping edit-points">
                    <label>Trim start <input type="number" min="0" max={viewedTake.frames} step="1" bind:value={edit.start} oninput={() => editDirty = true} disabled={busy || recording || playing} /></label>
                    <label>Fade-in end <input type="number" min="0" max={viewedTake.frames} step="1" bind:value={edit.fade_in_end} oninput={() => editDirty = true} disabled={busy || recording || playing} /></label>
                    <label>Fade-out start <input type="number" min="0" max={viewedTake.frames} step="1" bind:value={edit.fade_out_start} oninput={() => editDirty = true} disabled={busy || recording || playing} /></label>
                    <label>Trim end <input type="number" min="0" max={viewedTake.frames} step="1" bind:value={edit.end} oninput={() => editDirty = true} disabled={busy || recording || playing} /></label>
                  </div>
                  {#if !validEdit}<p class="unfinished">Points must be ordered within the recording, with trim start before trim end.</p>{/if}
                  {#if playback.error}<p class="unfinished" role="alert">{playback.error}</p>{/if}
                  <div class="actions">
                    <button onclick={playTake} disabled={busy || recording || playing || !validEdit || outputMissing || deviceSettingsDirty}>Audition edit</button>
                    <button onclick={stopPlayback} disabled={busy || !playing}>Stop playback</button>
                    <button class="primary" onclick={saveEdit} disabled={busy || recording || playing || !editDirty || !validEdit}>Save edit</button>
                    <button onclick={() => { edit = { ...viewedTake!.edit }; editDirty = false; }} disabled={busy || playing || !editDirty}>Discard edit</button>
                  </div>
                  {#if playing}<p class="muted">Playback: {playback.state}</p>{/if}
                {/if}
              </section>
              <section class="takes">
                <h3>Export cue list</h3>
                <label>WAV format
                  <select bind:value={exportFormat} disabled={busy || recording || playing}>
                    <option value="playwrite">16 kHz / 16-bit mono (PlayWrite)</option>
                    <option value="high_quality">48 kHz / 24-bit mono</option>
                  </select>
                </label>
                <p class="muted">Source device quality limits the effective output quality. Exports do not change source recordings.</p>
                <div class="actions">
                  <button onclick={() => previewExport("numbered")} disabled={busy || recording || playing || cueDirty || editDirty || listError}>Preview all numbered takes</button>
                  <button onclick={() => previewExport("selected")} disabled={busy || recording || playing || cueDirty || editDirty || listError}>Preview selected takes</button>
                </div>
                {#if exportRequest}
                  <p>Export {exportRequest.preview.destinations.length} take(s); skip {exportRequest.preview.skipped.length} cue(s).</p>
                  {#if exportRequest.preview.skipped.length}<p class="muted">Skipped cue IDs: {exportRequest.preview.skipped.join(", ")}</p>{/if}
                  <div class="export-paths">
                    {#each exportRequest.preview.destinations as path}
                      <div>{exportRequest.preview.conflicts.includes(path) ? "REPLACE: " : ""}{path}</div>
                    {/each}
                  </div>
                  <div class="actions">
                    <button class="primary" onclick={exportTakes} disabled={busy || recording || playing || cueDirty || editDirty || listError || !exportRequest.preview.destinations.length}>Export</button>
                    <button onclick={() => exportRequest = null} disabled={busy}>Cancel preview</button>
                  </div>
                {/if}
              </section>
            {:else if selected.mapping.id === null}
              <p>Map or generate cue IDs to work with individual cues.</p>
            {:else}
              <p>No cues are available.</p>
            {/if}
            <details class="record-settings">
              <summary>Clean up exports</summary>
              <p>Scan the project's Exports folder for orphaned managed exports and unrecognized files. Nothing is deleted without selection and confirmation.</p>
              <button onclick={previewCleanup} disabled={busy || recording || playing}>Scan exports</button>
              {#if cleanupCandidates}
                {#each cleanupCandidates as candidate (candidate.path)}
                  <label class="cleanup-item">
                    <input type="checkbox" value={candidate.path} bind:group={cleanupSelected} disabled={busy || recording || playing} />
                    {candidate.category}: {candidate.path}
                  </label>
                {:else}
                  <p class="muted">No cleanup candidates found.</p>
                {/each}
                <button onclick={purgeExports} disabled={busy || recording || playing || !cleanupSelected.length}>Purge selected exports</button>
              {/if}
            </details>
          </section>
        {:else}
          <div class="empty">
            <h2>Select a cue list</h2>
            <p>Import a CSV, then choose its columns.</p>
          </div>
        {/if}
      </section>
    </main>
  {/if}
</div>

<style>
  :global(*) { box-sizing: border-box; }
  :global(body) { margin: 0; background: #10141c; color: #e6eaf0; font: 15px/1.5 system-ui, sans-serif; }
  :global(button), :global(input), :global(select), :global(textarea) { font: inherit; }
  .app { max-width: 1600px; margin: auto; padding: 24px; }
  header { display: flex; align-items: center; gap: 20px; margin-bottom: 24px; }
  h1, h2, h3, p { margin: 0 0 12px; }
  h1 { font-size: 25px; line-height: 1; }
  h2 { font-size: 20px; }
  h3 { font-size: 16px; margin-top: 30px; }
  .eyebrow { color: #80dbc2; font-size: 11px; font-weight: 700; letter-spacing: .12em; margin-bottom: 8px; }
  .project-name { margin-left: auto; text-align: right; font-weight: 600; }
  .project-name span { display: block; color: #a0abba; font-size: 12px; font-weight: 400; overflow-wrap: anywhere; }
  .welcome { display: grid; place-items: center; min-height: 65vh; }
  .welcome .card { width: min(100%, 520px); }
  .workspace { display: grid; grid-template-columns: 280px minmax(0, 1fr); gap: 18px; align-items: start; }
  .device-settings { margin-bottom: 18px; }
  .device-settings summary { cursor: pointer; font-weight: 700; }
  .device-settings[open] summary { margin-bottom: 12px; }
  .card { background: #1b2230; border: 1px solid #303b4d; border-radius: 12px; padding: 22px; }
  .section-heading { display: flex; justify-content: space-between; align-items: start; gap: 16px; }
  .section-heading span, .muted, p { color: #a8b3c2; }
  label { display: grid; gap: 6px; font-weight: 600; font-size: 13px; }
  input:not([type="checkbox"]), select, textarea { width: 100%; color: #edf2f7; background: #111823; border: 1px solid #455268; border-radius: 7px; padding: 10px; }
  textarea { min-height: 80px; resize: vertical; }
  input[type="checkbox"] { accent-color: #80dbc2; }
  .checkbox { display: flex; align-items: center; margin: 12px 0; font-weight: 400; }
  button { color: #e8edf4; background: #293448; border: 1px solid #46546b; border-radius: 7px; padding: 9px 14px; cursor: pointer; }
  button:hover:not(:disabled) { border-color: #80dbc2; }
  button:disabled { opacity: .5; cursor: not-allowed; }
  button.primary { background: #80dbc2; color: #10251f; border-color: #80dbc2; font-weight: 700; }
  .full { width: 100%; }
  .actions { display: flex; align-items: end; flex-wrap: wrap; gap: 10px; margin-top: 18px; }
  .copy-label { min-width: 180px; }
  nav { display: grid; gap: 6px; margin-top: 18px; }
  nav button { text-align: left; overflow-wrap: anywhere; }
  nav button.active { border-color: #80dbc2; background: #21433d; }
  .mapping { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 14px; }
  .wide { grid-column: 1 / -1; }
  .cue-editor { border-top: 1px solid #39475a; margin-top: 28px; }
  .record-settings { border-top: 1px solid #39475a; margin-top: 24px; padding-top: 16px; }
  .record-settings summary { cursor: pointer; font-weight: 700; margin-bottom: 14px; }
  .record-settings button { margin-top: 14px; }
  .recorder { border-top: 1px solid #39475a; margin-top: 24px; padding-top: 12px; }
  .takes { border-top: 1px solid #39475a; margin-top: 24px; }
  .take-row { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin: 8px 0; }
  .take-row span { flex: 1; overflow-wrap: anywhere; }
  .edit-points { margin-top: 14px; }
  .export-paths { max-height: 180px; overflow: auto; overflow-wrap: anywhere; font-size: 13px; }
  .cleanup-item { display: flex; align-items: center; margin-top: 8px; overflow-wrap: anywhere; }
  .table-wrap { max-height: 340px; overflow: auto; border: 1px solid #39475a; border-radius: 7px; }
  table { width: 100%; border-collapse: collapse; text-align: left; }
  th, td { padding: 9px 12px; border-bottom: 1px solid #39475a; vertical-align: top; white-space: pre-wrap; }
  th { position: sticky; top: 0; background: #273244; }
  .empty { text-align: center; padding: 90px 20px; }
  .message { border-radius: 8px; padding: 12px 16px; margin-bottom: 16px; white-space: pre-wrap; }
  .error { background: #4a2228; color: #ffd9df; }
  .notice { background: #1d453a; color: #c4f7e6; }
  .unfinished { margin-top: 20px; color: #f0c77f; }
</style>
