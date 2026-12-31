<script lang="ts">
  import { Channel, invoke } from "@tauri-apps/api/core";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { confirm, open } from "@tauri-apps/plugin-dialog";
  import Activity from "@lucide/svelte/icons/activity";
  import ArrowLeftRight from "@lucide/svelte/icons/arrow-left-right";
  import CassetteTape from "@lucide/svelte/icons/cassette-tape";
  import Circle from "@lucide/svelte/icons/circle";
  import CircleArrowDown from "@lucide/svelte/icons/circle-arrow-down";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CirclePlus from "@lucide/svelte/icons/circle-plus";
  import Check from "@lucide/svelte/icons/check";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Copy from "@lucide/svelte/icons/copy";
  import Download from "@lucide/svelte/icons/download";
  import FileAudio from "@lucide/svelte/icons/file-audio";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import Info from "@lucide/svelte/icons/info";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import ListMusic from "@lucide/svelte/icons/list-music";
  import Minus from "@lucide/svelte/icons/minus";
  import Mic from "@lucide/svelte/icons/mic";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Play from "@lucide/svelte/icons/play";
  import Plus from "@lucide/svelte/icons/plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Save from "@lucide/svelte/icons/save";
  import Search from "@lucide/svelte/icons/search";
  import SkipForward from "@lucide/svelte/icons/skip-forward";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import Square from "@lucide/svelte/icons/square";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Type from "@lucide/svelte/icons/type";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Upload from "@lucide/svelte/icons/upload";
  import X from "@lucide/svelte/icons/x";
  import { onMount, tick } from "svelte";
  import NumberStepper from "../lib/NumberStepper.svelte";
  import Waveform from "../lib/Waveform.svelte";
  import { csvDropPath, isOverDropArea } from "../lib/csvDrop";
  import { abbreviateCueIds } from "../lib/cueIds";
  import { cueScrollOffset, selectCueIds } from "../lib/cueSelection";
  import { meterDb, updatePeakHold, type PeakSample } from "../lib/inputMeter";
  import { createWaveformKeyRepeat, defaultShortcuts, shortcutConflict as hasShortcutConflict, waveformShortcut, type Shortcuts } from "../lib/shortcuts";
  import { adjustFade, boundaryLimits, moveBoundary, type Boundary, type EditPoints } from "../lib/waveformEdit";
  import { readWorkspaceState, writeWorkspaceState } from "../lib/workspaceState";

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
  type DeviceSettings = { input: string | null; output: string | null; shortcuts: Shortcuts; input_gain_db: number; shortcuts_version: number };
  type Take = { id: string; index: number; path: string; sample_rate: number; frames: number; edit: EditPoints; keyboard_activity_excluded: boolean; warnings?: string[]; warnings_acknowledged?: boolean };
  type CueOverrides = { prompt: string | null; subfolder: string | null; filename: string | null };
  type PendingTake = { id: string; index: number; path: string; error: string | null; keyboard_start: boolean; keyboard_end: boolean };
  type CueState = { overrides: CueOverrides; takes: Take[]; pending: PendingTake[]; selected_take: string | null; next_index: number; skipped: boolean };
  type Cue = { id: string; prompt: string; subfolder: string; filename: string; state: CueState };
  type CueStatus = "Needs attention" | "Recording" | "Processing" | "Skipped" | "Recorded" | "Not recorded";
  type CueListData = { cues: Cue[]; orphaned: string[] };
  type CaptureJob = { id: string; cue_id: string; status: string; message: string | null };
  type CaptureStatus = { recording: boolean; cue_id: string | null; sample_rate: number; frames: number; peak: number; waveform: { min: number; max: number }[]; error: string | null; jobs: CaptureJob[] };
  type MonitorStatus = { monitoring: boolean; peak: number; error: string | null };
  type CaptureTarget = { project_path: string; list_id: string; cue_id: string; subfolder: string; filename: string; suffix: Project["suffix"]; threshold_db: number };
  type Analysis = { sample_rate: number; frames: number; waveform: { min: number; max: number }[]; peak: number; clipped: boolean };
  type PlaybackStatus = { state: string; error: string | null };
  type ExportPreview = { destinations: string[]; conflicts: string[]; skipped: string[]; identities: string[] };
  type ExportResult = { exported: number; skipped: string[]; failures: string[]; progress_error: string | null };
  type ExportProgress = { completed: number; total: number; exported: number; failed: number };
  type ExportMode = "numbered" | "flagged" | "flagged_numbered";
  type ExportRequest = { projectPath: string; listId: string; mode: ExportMode; cueIds?: string[]; preview: ExportPreview };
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
  let errorFading = $state(false);
  let notice = $state("");
  let noticeFading = $state(false);
  let audioDevices = $state<AudioDevices>({ inputs: [], outputs: [] });
  let inputDevice = $state("");
  let outputDevice = $state("");
  let devicesLoaded = $state(false);
  let inputGainDb = $state(0);
  let savedInputGainDb = $state(0);
  let gainSaving = $state(false);
  let queuedInputGain: number | null = null;
  let deviceSettingsDirty = $state(false);
  let cueData = $state<CueListData | null>(null);
  let cueId = $state("");
  let selectedCueIds = $state<string[]>([]);
  let selectionAnchor = $state("");
  let cuePrompt = $state("");
  let cueSubfolder = $state("");
  let cueFilename = $state("");
  let cueDirty = $state(false);
  let promptEditEnabled = $state(false);
  let promptFontSize = $state(18);
  let listError = $state(false);
  let shortcuts = $state<Shortcuts>({ ...defaultShortcuts });
  let capture = $state<CaptureStatus | null>(null);
  let monitor = $state<MonitorStatus>({ monitoring: false, peak: 0, error: null });
  let meterLevel = $state(0);
  let peakSamples: PeakSample[] = [];
  let heldPeak = $state(0);
  let suffixPrefix = $state("-T");
  let suffixWidth = $state(2);
  let suffixStart = $state(1);
  let thresholdDb = $state(-40);
  let settingsDirty = $state(false);
  let viewedTakeId = $state("");
  let analysis = $state<Analysis | null>(null);
  let previousWaveform = $state<Analysis["waveform"]>([]);
  let failedTakeAnalysis = $state("");
  let edit = $state<EditPoints | null>(null);
  let editDirty = $state(false);
  let fadeInText = $state("");
  let fadeOutText = $state("");
  let fadeError = $state("");
  let playback = $state<PlaybackStatus>({ state: "idle", error: null });
  let exportFormat = $state<"playwrite" | "high_quality">("playwrite");
  let exportFlaggedOnly = $state(true);
  let exportSuffix = $state(false);
  let exportRequest = $state<ExportRequest | null>(null);
  let exportProgress = $state<(ExportProgress & { status: "running" | "finished" | "failed" }) | null>(null);
  let cleanupCandidates = $state<CleanupCandidate[] | null>(null);
  let cleanupSelected = $state<string[]>([]);
  let movePreview = $state<MoveItem[] | null>(null);
  let takeIssues = $state<TakeIssue[]>([]);
  let takeCheckError = $state("");
  let dropArea: HTMLElement | undefined = $state();
  let dropActive = $state(false);
  let activeTab = $state<"record" | "lists" | "settings">("record");
  let validListIds = $state<string[] | null>(null);
  let listValidationErrors = $state<string[]>([]);
  let quickPreviewCueId = $state("");
  let cueTable: HTMLDivElement | undefined = $state();
  const waveformKeyRepeat = createWaveformKeyRepeat();

  let selected = $derived(project?.project.lists.find((list) => list.id === selectedId));
  let cueStatuses = $derived(new Map((cueData?.cues ?? []).map((cue) => [cue.id, cueStatus(cue)])));
  let shortCueIds = $derived(abbreviateCueIds((cueData?.cues ?? []).map((cue) => cue.id)));
  let inputMissing = $derived(devicesLoaded && !!inputDevice && !audioDevices.inputs.some((device) => device.id === inputDevice));
  let outputMissing = $derived(devicesLoaded && !!outputDevice && !audioDevices.outputs.some((device) => device.id === outputDevice));
  let cueIndex = $derived(cueData?.cues.findIndex((cue) => cue.id === cueId) ?? -1);
  let currentCue = $derived(cueData?.cues[cueIndex]);
  let selectedCues = $derived((cueData?.cues ?? []).filter((cue) => selectedCueIds.includes(cue.id)));
  let multiCue = $derived(selectedCues.length > 1);
  let selectedPendingBusy = $derived(selectedCues.some((cue) => cue.state.pending.some((take) =>
    capture?.jobs.some((job) => job.id === take.id && ["processing", "queued", "discarding"].includes(job.status)))));
  let recording = $derived(capture?.recording ?? false);
  let playing = $derived(playback.state === "rendering" || playback.state === "playing");
  let importDisabled = $derived(!project || busy || cueDirty || editDirty || playing || recording);
  let navigationDisabled = $derived(busy || gainSaving || cueDirty || editDirty || playing || recording);
  let shortcutConflict = $derived(hasShortcutConflict(shortcuts));
  let recordListValid = $derived(!!selected && validListIds?.includes(selected.id) && !listError);
  let viewedTake = $derived(currentCue?.state.takes.find((take) => take.id === viewedTakeId));
  let automaticTake = $derived(currentCue?.state.takes.find((take) => take.id === currentCue?.state.selected_take) ?? currentCue?.state.takes.at(-1));
  let loadingTake = $derived(!recording && !multiCue && !!automaticTake && !viewedTakeId && failedTakeAnalysis !== automaticTake.id);
  let validEdit = $derived(!fadeError && !!edit && !!viewedTake &&
    [edit.start, edit.fade_in_end, edit.fade_out_start, edit.end].every(Number.isSafeInteger) &&
    0 <= edit.start && edit.start < edit.end && edit.start <= edit.fade_in_end &&
    edit.fade_in_end <= edit.fade_out_start && edit.fade_out_start <= edit.end && edit.end <= viewedTake.frames);

  $effect(() => {
    const message = error;
    errorFading = false;
    if (!message) return;
    const fadeTimer = setTimeout(() => errorFading = true, 4700);
    const dismissTimer = setTimeout(() => {
      if (error === message) error = "";
    }, 5000);
    return () => {
      clearTimeout(fadeTimer);
      clearTimeout(dismissTimer);
    };
  });

  $effect(() => {
    const message = notice;
    noticeFading = false;
    if (!message) return;
    const fadeTimer = setTimeout(() => noticeFading = true, 4700);
    const dismissTimer = setTimeout(() => {
      if (notice === message) notice = "";
    }, 5000);
    return () => {
      clearTimeout(fadeTimer);
      clearTimeout(dismissTimer);
    };
  });

  onMount(() => {
    void (async () => {
      await perform(async () => {
        const [devices, settings] = await Promise.all([
          invoke<AudioDevices>("list_audio_devices"),
          invoke<DeviceSettings>("get_audio_settings"),
        ]);
        audioDevices = devices;
        inputDevice = settings.input ?? "";
        outputDevice = settings.output ?? "";
        shortcuts = settings.shortcuts;
        inputGainDb = settings.input_gain_db;
        savedInputGainDb = settings.input_gain_db;
        deviceSettingsDirty = false;
        devicesLoaded = true;
      });
      await restoreWorkspace();
    })();
    let active = true;
    let polling = false;
    let refreshedJobs = "";
    const dropListener = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "leave") {
        dropActive = false;
        return;
      }
      const bounds = dropArea?.getBoundingClientRect();
      const overArea = !!bounds && isOverDropArea(payload.position, bounds, window.devicePixelRatio);
      dropActive = overArea && !importDisabled && payload.type !== "drop";
      if (payload.type === "drop" && overArea && !importDisabled) {
        void perform(async () => importCsvPath(csvDropPath(payload.paths)));
      }
    });
    void dropListener.catch((reason) => {
      if (active) error = `Cannot enable CSV drag and drop: ${String(reason)}`;
    });
    const timer = setInterval(async () => {
      if (polling) return;
      polling = true;
      try {
        const [status, player, inputMonitor] = await Promise.all([
          invoke<CaptureStatus>("recording_status"),
          invoke<PlaybackStatus>("playback_status"),
          invoke<MonitorStatus>("input_monitor_status"),
        ]);
        if (active) {
          capture = status;
          playback = player;
          monitor = inputMonitor;
          meterLevel = status.recording ? status.peak : inputMonitor.monitoring ? inputMonitor.peak : 0;
          peakSamples = updatePeakHold(peakSamples, meterLevel, performance.now());
          heldPeak = Math.max(0, ...peakSamples.map((sample) => sample.level));
        }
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
    return () => {
      active = false;
      clearInterval(timer);
      waveformKeyRepeat.stop();
      void dropListener.then((unlisten) => unlisten()).catch((reason) => {
        console.error("Cannot remove CSV drag-and-drop listener:", reason);
      });
    };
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
    const lists = project?.project.lists;
    let active = true;
    validListIds = null;
    listValidationErrors = [];
    if (!path || !lists) return;
    const configured = lists.filter((list) => list.mapping.id !== null);
    void Promise.all(configured.map(async (list) => {
      try {
        await invoke<CueListData>("list_cues", { projectPath: path, listId: list.id });
        return { list, error: null };
      } catch (reason) {
        return { list, error: String(reason) };
      }
    })).then((results) => {
      if (!active) return;
      validListIds = results.filter((result) => !result.error).map((result) => result.list.id);
      listValidationErrors = results.filter((result) => result.error).map((result) => `${result.list.filename}: ${result.error}`);
    });
    return () => { active = false; };
  });

  $effect(() => {
    const path = project?.path;
    const listId = selectedId;
    const cue = currentCue;
    const alreadyViewed = viewedTakeId;
    const isRecording = recording;
    if (!path || !listId || !cue || alreadyViewed || isRecording || multiCue) return;
    const take = cue.state.takes.find((item) => item.id === cue.state.selected_take) ?? cue.state.takes.at(-1);
    if (!take || take.id === failedTakeAnalysis) return;
    let active = true;
    void invoke<Analysis>("analyse_take", { projectPath: path, listId, cueId: cue.id, takeId: take.id })
      .then((result) => {
        if (!active) return;
        viewedTakeId = take.id;
        analysis = result;
        resetEdit(take);
      }).catch((reason) => {
        if (active) {
          failedTakeAnalysis = take.id;
          error = `Cannot review take: ${String(reason)}`;
        }
      });
    return () => { active = false; };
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
            const remaining = selectedCueIds.filter((id) => updatedCues.cues.some((cue) => cue.id === id));
            const cue = updatedCues.cues.find((item) => item.id === cueId);
            if (selectedCueIds.length && !cue) {
              const next = updatedCues.cues.find((item) => remaining.includes(item.id));
              if (next) { selectCue(next); selectedCueIds = remaining; }
              else { cueId = ""; selectedCueIds = []; }
            } else {
              selectedCueIds = remaining;
              if (cue && remaining.length === 1) setCueFields(cue);
            }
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

  function rememberWorkspace() {
    if (!project) return;
    writeWorkspaceState(localStorage, {
      projectPath: project.path,
      listId: selectedId || null,
    });
  }

  async function activateProject(opened: OpenProject, preferredListId: string | null) {
    project = opened;
    exportRequest = null;
    exportProgress = null;
    cleanupCandidates = null;
    selectedId = "";
    selectedCueIds = [];
    cueId = "";
    preview = null;
    cueData = null;
    loadProjectSettings(project.project);

    const list = project.project.lists.find((item) => item.id === preferredListId)
      ?? project.project.lists[0];
    if (!list) {
      activeTab = "lists";
      rememberWorkspace();
      return;
    }

    await loadList(list);
    activeTab = !listError && list.mapping.id !== null ? "record" : "lists";
  }

  async function restoreWorkspace() {
    await perform(async () => {
      const saved = readWorkspaceState(localStorage);
      if (!saved) return;
      const opened = await invoke<OpenProject>("open_project", { path: saved.projectPath });
      await activateProject(opened, saved.listId);
    });
  }

  async function createProject() {
    await perform(async () => {
      if (!newName.trim()) throw new Error("Enter a project name.");
      const parent = await open({ directory: true, multiple: false, title: "Choose project location" });
      if (!parent) return;
      const created = await invoke<OpenProject>("create_project", { parent, name: newName });
      await activateProject(created, null);
    });
  }

  async function openProject() {
    await perform(async () => {
      await invoke("stop_input_monitor");
      monitor = { monitoring: false, peak: 0, error: null };
      const path = await open({ directory: true, multiple: false, title: "Choose a project folder" });
      if (!path) return;
      const saved = readWorkspaceState(localStorage);
      const opened = await invoke<OpenProject>("open_project", { path });
      await activateProject(opened, saved?.projectPath === path ? saved.listId : null);
    });
  }

  async function loadList(list: CueList, requireValid = false) {
    if (!project) return;
    const data = await invoke<CsvPreview>("preview_list", {
      projectPath: project.path,
      listId: list.id,
    });
    let cues: CueListData | null = null;
    let validationError = "";
    if (list.mapping.id !== null) {
      try {
        cues = await invoke<CueListData>("list_cues", { projectPath: project.path, listId: list.id });
      } catch (reason) {
        if (requireValid) throw reason;
        validationError = String(reason);
      }
    }
    selectedId = list.id;
    exportRequest = null;
    exportProgress = null;
    preview = data;
    mapping = { ...list.mapping };
    copyFrom = "";
    cueData = cues;
    listError = !!validationError;
    rememberWorkspace();
    if (validationError) error = `Cannot load cues: ${validationError}`;
    if (cueData?.cues[0]) selectCue(cueData.cues[0]);
    else { cueId = ""; selectedCueIds = []; }
  }

  async function selectList(list: CueList) {
    await perform(async () => loadList(list));
  }

  async function selectRecordList(id: string) {
    const list = project?.project.lists.find((item) => item.id === id && validListIds?.includes(item.id));
    if (list) await perform(async () => loadList(list, true));
  }

  function cueStatus(cue: Cue): CueStatus {
    if (takeIssues.some((issue) => issue.cue_id === cue.id) || cue.state.pending.some((take) => take.error)) return "Needs attention";
    if (capture?.cue_id === cue.id && recording) return "Recording";
    if (cue.state.pending.length || capture?.jobs.some((job) => job.cue_id === cue.id && job.status === "processing")) return "Processing";
    if (cue.state.skipped) return "Skipped";
    if (cue.state.takes.length) return "Recorded";
    return "Not recorded";
  }

  function cueStatusLabel(cue: Cue): CueStatus {
    return cueStatuses.get(cue.id) ?? "Not recorded";
  }

  function takeWarnings(take: Take): string[] {
    if (take.warnings_acknowledged) return [];
    const savedWarnings = take.warnings ?? [];
    const job = capture?.jobs.find((item) => item.id === take.id && item.status === "saved");
    const warnings = savedWarnings.length ? savedWarnings : job?.message ? [job.message] : [];
    return take.keyboard_activity_excluded && !warnings.some((warning) => warning.includes("keyboard transition"))
      ? [...warnings, "Sound was excluded near a keyboard transition; review the trim for speech."]
      : warnings;
  }

  async function clearWarnings(targets: { cue_id: string; take_id: string }[]) {
    await perform(async () => {
      if (!project || !selected || !targets.length) throw new Error("No take warnings were selected.");
      cueData = await invoke<CueListData>("clear_take_warnings", {
        projectPath: project.path, listId: selected.id, targets,
      });
    });
  }

  function warningTargets(cues: Cue[]) {
    return cues.flatMap((cue) => cue.state.takes.filter((take) => takeWarnings(take).length)
      .map((take) => ({ cue_id: cue.id, take_id: take.id })));
  }

  async function quickPreview(cue: Cue) {
    await perform(async () => {
      if (!project || !selected) return;
      const take = cue.state.selected_take
        ? cue.state.takes.find((item) => item.id === cue.state.selected_take)
        : cue.state.takes.at(-1);
      if (!take) throw new Error("No saved take is available to preview.");
      if (outputMissing || deviceSettingsDirty) throw new Error("Save an available playback device before listening.");
      await invoke("play_take", { projectPath: project.path, listId: selected.id, cueId: cue.id, takeId: take.id, edit: take.edit });
      quickPreviewCueId = cue.id;
      playback = await invoke<PlaybackStatus>("playback_status");
    });
  }

  async function importCsvPath(source: string) {
    if (!project) throw new Error("Open a project before importing a CSV.");
    project = await invoke<OpenProject>("import_csv", {
      projectPath: project.path,
      source,
      hasHeaders,
    });
    const list = project.project.lists.at(-1);
    if (list) await loadList(list);
    notice = "CSV imported into the project.";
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
      await importCsvPath(source);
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
      await invoke("stop_input_monitor");
      monitor = { monitoring: false, peak: 0, error: null };
      await invoke("set_audio_settings", {
        settings: { input: inputDevice || null, output: outputDevice || null, shortcuts, input_gain_db: savedInputGainDb, shortcuts_version: 1 },
      });
      deviceSettingsDirty = false;
      notice = "Audio devices saved.";
    });
  }

  async function changeTab(tab: "record" | "lists" | "settings") {
    if (tab !== "record" && monitor.monitoring) {
      await perform(async () => {
        await invoke("stop_input_monitor");
        monitor = { monitoring: false, peak: 0, error: null };
        activeTab = tab;
      });
    } else activeTab = tab;
  }

  async function toggleInputMonitor() {
    await perform(async () => {
      await invoke(monitor.monitoring ? "stop_input_monitor" : "start_input_monitor");
      monitor = await invoke<MonitorStatus>("input_monitor_status");
    });
  }

  async function saveInputGain() {
    if (!Number.isFinite(inputGainDb) || inputGainDb < -24 || inputGainDb > 24) {
      inputGainDb = savedInputGainDb;
      if (gainSaving) queuedInputGain = savedInputGainDb;
      error = "Input gain must be between -24 and +24 dB.";
      return;
    }
    queuedInputGain = inputGainDb;
    if (gainSaving) return;
    gainSaving = true;
    error = "";
    try {
      while (queuedInputGain !== null) {
        const gainDb = queuedInputGain;
        queuedInputGain = null;
        await invoke("set_input_gain", { gainDb });
        savedInputGainDb = gainDb;
      }
    } catch (reason) {
      queuedInputGain = null;
      inputGainDb = savedInputGainDb;
      error = `Cannot save input gain: ${String(reason)}`;
    } finally {
      gainSaving = false;
    }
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
    promptEditEnabled = false;
  }

  function changePromptFontSize(delta: number) {
    promptFontSize = Math.max(12, Math.min(32, promptFontSize + delta));
  }

  function selectCue(cue: Cue) {
    cueId = cue.id;
    selectedCueIds = [cue.id];
    selectionAnchor = cue.id;
    exportRequest = null;
    setCueFields(cue);
    if (analysis) previousWaveform = analysis.waveform;
    failedTakeAnalysis = "";
    viewedTakeId = "";
    analysis = null;
    edit = null;
    editDirty = false;
    fadeError = "";
    movePreview = null;
  }

  function selectCueRow(cue: Cue, event: MouseEvent | KeyboardEvent) {
    if (navigationDisabled) return;
    const cues = cueData?.cues ?? [];
    const { ids, anchor } = selectCueIds(cues.map((item) => item.id), selectedCueIds, selectionAnchor, cue.id, event.metaKey || event.ctrlKey, event.shiftKey);
    const active = cues.find((item) => item.id === cue.id && ids.includes(item.id)) ?? cues.find((item) => ids.includes(item.id));
    if (active) selectCue(active);
    else { cueId = ""; viewedTakeId = ""; analysis = null; edit = null; }
    selectedCueIds = ids;
    selectionAnchor = anchor;
    exportRequest = null;
    if (ids.length > 1) cueSubfolder = "";
  }

  async function refreshCues() {
    if (!project || !selected) return;
    cueData = await invoke<CueListData>("list_cues", { projectPath: project.path, listId: selected.id });
  }

  function durationText(frames: number, sampleRate: number): string {
    return String(Number((frames * 1000 / sampleRate).toFixed(3)));
  }

  function resetEdit(take: Take) {
    edit = { ...take.edit };
    fadeInText = durationText(take.edit.fade_in_end - take.edit.start, take.sample_rate);
    fadeOutText = durationText(take.edit.end - take.edit.fade_out_start, take.sample_rate);
    fadeError = "";
    editDirty = false;
  }

  function setFadeDuration(which: "in" | "out", value: string) {
    if (!edit || !viewedTake) return;
    if (which === "in") fadeInText = value;
    else fadeOutText = value;
    editDirty = true;
    const fadeIn = Number(fadeInText);
    const fadeOut = Number(fadeOutText);
    if (!fadeInText.trim() || !fadeOutText.trim() || !Number.isFinite(fadeIn) || !Number.isFinite(fadeOut) || fadeIn < 0 || fadeOut < 0) {
      fadeError = "Enter non-negative fade durations.";
      return;
    }
    const inFrames = Math.round(fadeIn * viewedTake.sample_rate / 1000);
    const outFrames = Math.round(fadeOut * viewedTake.sample_rate / 1000);
    if (!Number.isSafeInteger(inFrames) || !Number.isSafeInteger(outFrames) || inFrames + outFrames > edit.end - edit.start) {
      fadeError = "Fade durations cannot overlap or exceed the selected audio.";
      return;
    }
    fadeError = "";
    edit = { ...edit, fade_in_end: edit.start + inFrames, fade_out_start: edit.end - outFrames };
  }

  function adjustBoundary(boundary: Boundary, position: number) {
    if (!edit || !viewedTake || !Number.isFinite(position)) return;
    const updated = moveBoundary(edit, viewedTake.frames, boundary, position);
    if (updated.start !== edit.start || updated.end !== edit.end) {
      edit = updated;
      editDirty = true;
    }
  }

  async function viewTake(take: Take) {
    await perform(async () => {
      if (!project || !selected || !currentCue) return;
      const result = await invoke<Analysis>("analyse_take", {
        projectPath: project.path, listId: selected.id, cueId: currentCue.id, takeId: take.id,
      });
      viewedTakeId = take.id;
      analysis = result;
      resetEdit(take);
    });
  }

  async function persistEdit() {
    if (!project || !selected || !currentCue || !viewedTake || !edit || !validEdit) throw new Error("Enter valid trim and fade points.");
    cueData = await invoke<CueListData>("set_take_edit", {
      projectPath: project.path, listId: selected.id, cueId: currentCue.id, takeId: viewedTake.id, edit,
    });
    editDirty = false;
    notice = "Take edit saved; source audio is unchanged.";
  }

  async function saveEdit() {
    await perform(persistEdit);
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
      quickPreviewCueId = "";
      playback = await invoke<PlaybackStatus>("playback_status");
    });
  }

  async function stopPlayback() {
    await perform(async () => {
      await invoke("stop_playback");
      playback = await invoke<PlaybackStatus>("playback_status");
      quickPreviewCueId = "";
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

  async function resolvePending(take: PendingTake, discard: boolean, includeKeyboardWindows = false) {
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
        await invoke("retry_pending_take", { target, takeId: take.id, thresholdDb, includeKeyboardWindows });
      }
      await refreshCues();
      notice = discard ? "Staged audio discarded." : "Take queued for retry.";
    });
  }

  async function previewExport(selectedOnly: boolean) {
    await perform(async () => {
      if (!project || !selected) return;
      exportProgress = null;
      const mode: ExportMode = exportFlaggedOnly ? (exportSuffix ? "flagged_numbered" : "flagged") : "numbered";
      const request = { projectPath: project.path, listId: selected.id, mode, ...(selectedOnly ? { cueIds: selectedCues.map((cue) => cue.id) } : {}) };
      const preview = selectedOnly
        ? await invoke<ExportPreview>("preview_export_cues", request)
        : await invoke<ExportPreview>("preview_export", { ...request, destination: null });
      exportRequest = { ...request, preview };
    });
  }

  async function exportTakes() {
    await perform(async () => {
      if (!exportRequest) return;
      const { preview, ...request } = exportRequest;
      if (preview.conflicts.length && !await confirm(
        `Replace ${preview.conflicts.length} existing file(s)?`,
        { title: "Replace exports", kind: "warning" },
      )) return;
      exportProgress = { completed: 0, total: preview.destinations.length, exported: 0, failed: 0, status: "running" };
      let active = true;
      const onProgress = new Channel<ExportProgress>((progress) => {
        if (active) exportProgress = { ...progress, status: "running" };
      });
      const args = {
        format: exportFormat, confirmedConflicts: preview.conflicts, onProgress,
        expectedDestinations: preview.destinations, expectedIdentities: preview.identities, expectedSkipped: preview.skipped,
      };
      try {
        const result = request.cueIds
          ? await invoke<ExportResult>("export_selected_cues", { ...request, ...args })
          : await invoke<ExportResult>("export_takes", { ...request, destination: null, ...args });
        active = false;
        exportProgress = { completed: result.exported + result.failures.length, total: preview.destinations.length, exported: result.exported, failed: result.failures.length, status: "finished" };
        exportRequest = null;
        notice = `Exported ${result.exported} take(s); skipped ${result.skipped.length} cue(s).`;
        const errors = [...result.failures, ...(result.progress_error ? [`Progress updates failed: ${result.progress_error}`] : [])];
        if (errors.length) error = `Export errors:\n${errors.join("\n")}`;
      } catch (reason) {
        active = false;
        if (exportProgress) exportProgress = { ...exportProgress, status: "failed" };
        throw reason;
      }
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

  async function persistCue(reset = false) {
    if (!project || !selected || !currentCue) throw new Error("Select a cue before saving.");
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
    if (!cue) throw new Error("The saved cue is no longer in the cue list.");
    setCueFields(cue);
    notice = reset ? "Cue values reset to CSV." : "Cue values saved.";
    movePreview = null;
    if (cue.state.takes.length && (cue.subfolder !== oldSubfolder || cue.filename !== oldFilename)) {
      notice += " Existing takes remain in place; preview a move below if desired.";
    }
  }

  async function saveCue(reset = false) {
    await perform(() => persistCue(reset));
  }

  async function navigateCue(direction: number) {
    const next = cueData?.cues[cueIndex + direction];
    if (!next) return;
    if (!cueDirty && !editDirty) {
      selectCue(next);
    } else {
      await perform(async () => {
        if (editDirty && !validEdit) throw new Error("Enter valid trim and fade points before navigating.");
        if (editDirty) await persistEdit();
        if (cueDirty) await persistCue();
        const savedNext = cueData?.cues.find((cue) => cue.id === next.id);
        if (!savedNext) throw new Error("The next cue is no longer in the cue list.");
        selectCue(savedNext);
      });
    }
    await tick();
    if (cueId !== next.id || activeTab !== "record" || !cueTable) return;
    const row = cueTable.querySelector<HTMLTableRowElement>("tbody tr.current-cue");
    if (!row) return;
    const tableRect = cueTable.getBoundingClientRect();
    const rowRect = row.getBoundingClientRect();
    const viewportTop = tableRect.top + cueTable.clientTop;
    const viewportBottom = viewportTop + cueTable.clientHeight;
    const header = cueTable.querySelector("thead");
    const headerBottom = header?.getBoundingClientRect().bottom ?? viewportTop;
    const visibleTop = Math.min(viewportBottom, Math.max(viewportTop, headerBottom));
    cueTable.scrollTop += cueScrollOffset(rowRect.top, rowRect.bottom, visibleTop, viewportBottom);
  }

  async function saveBatchCues(reset: boolean) {
    await perform(async () => {
      if (!project || !selected || !multiCue) return;
      const cues = [...selectedCues];
      exportRequest = null;
      const failures: string[] = [];
      for (const cue of cues) {
        try {
          cueData = await invoke<CueListData>("set_cue_overrides", {
            projectPath: project.path, listId: selected.id, cueId: cue.id,
            overrides: reset ? { prompt: null, subfolder: null, filename: null } : { ...cue.state.overrides, subfolder: cueSubfolder },
          });
        } catch (reason) { failures.push(`${cue.id}: ${String(reason)}`); }
      }
      cueDirty = false;
      if (failures.length) throw new Error(`Some cues could not be updated: ${failures.join("; ")}`);
      notice = `${cues.length} cues ${reset ? "reset to CSV" : "updated"}. Existing takes remain in place.`;
    });
  }

  async function deleteAllTakes() {
    await perform(async () => {
      if (!project || !selected || !selectedCues.length) return;
      const cues = [...selectedCues];
      const saved = cues.reduce((total, cue) => total + cue.state.takes.length, 0);
      const staged = cues.reduce((total, cue) => total + cue.state.pending.length, 0);
      if (!saved && !staged) return;
      if (!await confirm(`Permanently delete ${saved} saved take(s) and discard ${staged} staged recording(s) across ${cues.length} cue(s)?`, { title: "Delete all takes", kind: "warning" })) return;
      exportRequest = null;
      const failures: string[] = [];
      for (const cue of cues) {
        for (const take of cue.state.takes) {
          try { await invoke("delete_take", { projectPath: project.path, listId: selected.id, cueId: cue.id, takeId: take.id }); }
          catch (reason) { failures.push(`${cue.id}, take ${take.index}: ${String(reason)}`); }
        }
        for (const take of cue.state.pending) {
          try {
            await invoke("discard_pending_take", { target: { project_path: project.path, list_id: selected.id, cue_id: cue.id, subfolder: cue.subfolder, filename: cue.filename, suffix: { ...project.project.suffix }, threshold_db: project.project.silence_threshold_db }, takeId: take.id });
          } catch (reason) { failures.push(`${cue.id}, staged take ${take.index}: ${String(reason)}`); }
        }
      }
      viewedTakeId = ""; analysis = null; edit = null; editDirty = false;
      await refreshCues();
      if (failures.length) throw new Error(`Some recordings could not be deleted: ${failures.join("; ")}`);
      notice = "Selected cues' recordings deleted.";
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

  async function startRecording(keyboard = false) {
    await perform(async () => {
      if (!recordListValid || !currentCue || multiCue || gainSaving || cueDirty || editDirty || playing || listError || settingsDirty || inputMissing || deviceSettingsDirty) {
        throw new Error("Save cue and recording settings and select an available input before recording.");
      }
      await invoke("start_recording", { target: targetFor(currentCue), keyboard });
      capture = await invoke<CaptureStatus>("recording_status");
    });
  }

  async function transitionRecording(action: "retake" | "accept_another" | "accept_next" | "finish" | "discard", keyboard = false) {
    if (!recording) return;
    await perform(async () => {
      const next = action === "accept_next" && cueData && cueIndex + 1 < cueData.cues.length
        ? cueData.cues[cueIndex + 1] : null;
      await invoke("transition_recording", { action, next: next ? targetFor(next) : null, keyboard });
      if (next) selectCue(next);
      capture = await invoke<CaptureStatus>("recording_status");
    });
  }

  function handleShortcut(event: KeyboardEvent) {
    if (!event.repeat) waveformKeyRepeat.stop();
    const target = event.target;
    if (activeTab !== "record" || !recordListValid || multiCue || busy || (target instanceof HTMLElement &&
      (["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName) || target.isContentEditable ||
      ((event.key === " " || event.key === "Enter") && !!target.closest("button"))))) return;
    const key = shortcutKey(event);
    const movement = waveformShortcut(key);
    if (movement && !recording && !playing && viewedTake && analysis && edit && !fadeError) {
      event.preventDefault();
      if (!event.repeat) {
        const path = project?.path;
        const listId = selectedId;
        const currentCueId = cueId;
        const takeId = viewedTake.id;
        waveformKeyRepeat.start(event.key, (milliseconds) => {
          if (activeTab !== "record" || !recordListValid || multiCue || busy || recording || playing ||
            project?.path !== path || selectedId !== listId || cueId !== currentCueId ||
            viewedTake?.id !== takeId || !analysis || !edit || fadeError) return false;
          const step = Math.max(1, Math.round(viewedTake.sample_rate * milliseconds / 1000));
          if (movement.fade) {
            const updated = adjustFade(edit, movement.boundary, movement.direction * step);
            if (updated.fade_in_end !== edit.fade_in_end || updated.fade_out_start !== edit.fade_out_start) {
              edit = updated;
              fadeInText = durationText(updated.fade_in_end - updated.start, viewedTake.sample_rate);
              fadeOutText = durationText(updated.end - updated.fade_out_start, viewedTake.sample_rate);
              editDirty = true;
            }
          } else {
            adjustBoundary(movement.boundary, edit[movement.boundary] + movement.direction * step);
          }
          return true;
        });
      }
      return;
    }
    if (event.repeat || playing || (!recording && gainSaving)) return;
    if (key === shortcuts.retake) {
      event.preventDefault();
      if (recording) void transitionRecording("retake", true);
    } else if (recording && key === shortcuts.accept_another) {
      event.preventDefault();
      void transitionRecording("accept_another", true);
    } else if (key === shortcuts.accept_next) {
      event.preventDefault();
      if (recording) {
        if (!capture?.error) void transitionRecording("accept_next", true);
      } else {
        void startRecording(true);
      }
    } else if (recording && key === shortcuts.discard) {
      event.preventDefault();
      void transitionRecording("discard", true);
    } else if (recording && !capture?.error && key === shortcuts.accept_stop) {
      event.preventDefault();
      void transitionRecording("finish", true);
    } else if (!recording && key === shortcuts.audition && viewedTake && validEdit && !outputMissing && !deviceSettingsDirty) {
      event.preventDefault();
      void playTake();
    } else if (!recording && !gainSaving && cueData && (key === shortcuts.previous_cue || key === shortcuts.next_cue)) {
      event.preventDefault();
      void navigateCue(key === shortcuts.previous_cue ? -1 : 1);
    }
  }
</script>

<svelte:window onkeydown={handleShortcut} onkeyup={(event) => waveformKeyRepeat.release(event.key)} onblur={waveformKeyRepeat.stop} />

<svelte:head>
  <title>CuePunch</title>
</svelte:head>

<div class={["app", { "record-active": !!project && activeTab === "record" }]}>
  <nav class="tabs" aria-label="Workspace sections">
    <button class={{ active: activeTab === "record" }} aria-current={activeTab === "record" ? "page" : undefined} onclick={() => changeTab("record")} disabled={navigationDisabled}><Mic size={16} aria-hidden="true" />Record</button>
    <button class={{ active: activeTab === "lists" }} aria-current={activeTab === "lists" ? "page" : undefined} onclick={() => changeTab("lists")} disabled={navigationDisabled}><ListMusic size={16} aria-hidden="true" />Cue Lists</button>
    <button class={{ active: activeTab === "settings" }} aria-current={activeTab === "settings" ? "page" : undefined} onclick={() => changeTab("settings")} disabled={navigationDisabled}><SlidersHorizontal size={16} aria-hidden="true" />Settings</button>
    <div class="notifications" aria-label="Notifications">
      {#if error}
      <div class={["notification", "notification-error", { fading: errorFading }]} role="alert" title={error}>
          <span>{error}</span>
          <button type="button" aria-label="Dismiss error" onclick={() => error = ""}><X size={15} aria-hidden="true" /></button>
        </div>
      {/if}
      {#if notice}
      <div class={["notification", "notification-notice", { fading: noticeFading }]} role="status" title={notice}>
          <span>{notice}</span>
          <button type="button" aria-label="Dismiss notification" onclick={() => notice = ""}><X size={15} aria-hidden="true" /></button>
        </div>
      {/if}
    </div>
    {#if project}
      <div class="project-name">{project.project.name}<span>{project.path}</span></div>
      <button onclick={openProject} disabled={busy || gainSaving || cueDirty || editDirty || playing || recording}><FolderOpen size={16} aria-hidden="true" />Open</button>
    {/if}
  </nav>

  {#if activeTab === "settings"}
  <main class="settings-workspace">
    <section class="device-settings card">
      <h2>Audio settings</h2>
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
      <p>Select a shortcut field and press the desired keys. Shortcuts do not trigger while typing. Left/Right, Command+Left/Right, and their Shift-modified versions are reserved for waveform editing.</p>
      <div class="mapping">
        {#each [
          { key: "accept_next" as const, label: "Record / accept and next cue" },
          { key: "retake" as const, label: "Retake" },
          { key: "accept_another" as const, label: "Accept and record another" },
          { key: "accept_stop" as const, label: "Accept and stop" },
          { key: "discard" as const, label: "Discard recording" },
          { key: "audition" as const, label: "Audition" },
          { key: "previous_cue" as const, label: "Previous cue" },
          { key: "next_cue" as const, label: "Next cue" },
        ] as shortcut}
          <label>{shortcut.label}
            <input readonly value={shortcuts[shortcut.key]} onkeydown={(event) => bindShortcut(event, shortcut.key)} disabled={busy || recording} />
          </label>
        {/each}
      </div>
      {#if shortcutConflict}<p class="unfinished" role="alert">Shortcut conflict: choose distinct keys that do not conflict with waveform shortcuts.</p>{/if}
      <div class="actions">
        <button onclick={refreshDevices} disabled={busy || recording}><RefreshCw size={16} aria-hidden="true" />Refresh</button>
        <button onclick={saveDevices} disabled={busy || recording || playing || !devicesLoaded || inputMissing || outputMissing}><Save size={16} aria-hidden="true" />Save settings</button>
      </div>
      {#if deviceSettingsDirty}<p class="unfinished">Save device and shortcut changes before recording.</p>{/if}
    </section>
    <section class="card project-record-settings">
      <h2>Recording settings</h2>
      {#if project}
        <p>These settings apply to all cue lists in {project.project.name}.</p>
        <div class="mapping">
          <label>Take suffix prefix
            <input bind:value={suffixPrefix} oninput={() => settingsDirty = true} disabled={busy || recording} />
          </label>
          <div class="setting-number"><label for="suffix-width">Index padding</label>
            <NumberStepper id="suffix-width" label="index padding" value={suffixWidth} min={1} max={8} wide disabled={busy || recording}
              oninput={(value) => { suffixWidth = value === "" ? NaN : Number(value); settingsDirty = true; }} />
          </div>
          <div class="setting-number"><label for="suffix-start">Starting index</label>
            <NumberStepper id="suffix-start" label="starting index" value={suffixStart} min={1} wide disabled={busy || recording}
              oninput={(value) => { suffixStart = value === "" ? NaN : Number(value); settingsDirty = true; }} />
          </div>
          <div class="setting-number"><label for="threshold-db">Silence threshold (dBFS)</label>
            <NumberStepper id="threshold-db" label="silence threshold" value={thresholdDb} min={-100} max={0} wide disabled={busy || recording}
              oninput={(value) => { thresholdDb = value === "" ? NaN : Number(value); settingsDirty = true; }} />
          </div>
        </div>
        <button class="primary" onclick={saveProjectSettings} disabled={busy || recording || !settingsDirty}><Save size={16} aria-hidden="true" />Save recording settings</button>
        {#if settingsDirty}<p class="unfinished">Save recording settings before recording.</p>{/if}
      {:else}
        <p>Open or create a project to configure recording settings.</p>
      {/if}
    </section>
    {#if project}
      <section class="card cleanup-panel">
        <h2>Clean up exports</h2>
        <p>Scan the project's Exports folder for orphaned managed exports and unrecognized files. Nothing is deleted without selection and confirmation.</p>
        <button onclick={previewCleanup} disabled={busy || recording || playing}><Search size={16} aria-hidden="true" />Scan</button>
        {#if cleanupCandidates}
          {#each cleanupCandidates as candidate (candidate.path)}
            <label class="cleanup-item">
              <input type="checkbox" value={candidate.path} bind:group={cleanupSelected} disabled={busy || recording || playing} />
              {candidate.category}: {candidate.path}
            </label>
          {:else}
            <p class="muted">No cleanup candidates found.</p>
          {/each}
          <button onclick={purgeExports} disabled={busy || recording || playing || !cleanupSelected.length}><Trash2 size={16} aria-hidden="true" />Purge</button>
        {/if}
      </section>
    {/if}
  </main>
  {:else if !project}
    <main class="welcome">
      <section class="card">
        <h2>Start a project</h2>
        <p>Create a project folder for your CSV cue lists and exported recordings.</p>
        <label for="project-name">Project name</label>
        <input id="project-name" bind:value={newName} placeholder="My recording project" />
        <div class="actions">
          <button class="primary" onclick={createProject} disabled={busy}><FolderPlus size={16} aria-hidden="true" />Create project</button>
          <button onclick={openProject} disabled={busy}><FolderOpen size={16} aria-hidden="true" />Open project</button>
        </div>
      </section>
    </main>
  {:else}
    <main class={activeTab === "lists" ? "workspace" : "record-workspace"}>
      {#if activeTab === "lists"}
      <aside class="card lists">
        <div class="section-heading">
          <h2>Cue lists</h2>
          <span>{project.project.lists.length}</span>
        </div>
        <label class="checkbox"><input type="checkbox" bind:checked={hasHeaders} /> CSV has a header row</label>
        <div bind:this={dropArea} class={["drop-area", { "drop-active": dropActive, "drop-disabled": importDisabled }]}>
          <p>Drop a CSV file here</p>
          <button class="full" onclick={importCsv} disabled={importDisabled}><Upload size={16} aria-hidden="true" />Import CSV</button>
        </div>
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
              <button onclick={() => registerCsv(filename)} disabled={busy || cueDirty || editDirty || playing || recording}><Plus size={16} aria-hidden="true" />Add {filename}</button>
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
            <button class="primary" onclick={saveMapping} disabled={busy || cueDirty || editDirty || playing || recording}><Save size={16} aria-hidden="true" />Save mapping</button>
            <button onclick={generateCueIds} disabled={busy || cueDirty || editDirty || playing || recording || mapping.id !== null}><Activity size={16} aria-hidden="true" />Generate IDs</button>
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
              <button onclick={copyMapping} disabled={busy || recording || !copyFrom}><Copy size={16} aria-hidden="true" />Copy mapping</button>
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
        {:else}
          <div class="empty">
            <h2>Select a cue list</h2>
            <p>Import a CSV, then choose its columns.</p>
          </div>
        {/if}
      </section>
      {:else}
      <section class="card content record-page">
        {#if playback.error}<p class="unfinished" role="alert">Playback failed: {playback.error}</p>{/if}
        {#if listError}<p class="unfinished" role="alert">Cue list refresh failed. Resolve the CSV issue in Cue Lists before recording.</p>{/if}
        <div class="record-layout">
          <aside class="cue-panel">
            <label>Cue list
              <select value={recordListValid ? selectedId : ""} onchange={(event) => selectRecordList(event.currentTarget.value)} disabled={navigationDisabled || validListIds === null}>
                <option value="">Choose a configured cue list</option>
                {#each project.project.lists.filter((list) => validListIds?.includes(list.id)) as list (list.id)}
                  <option value={list.id}>{list.filename}</option>
                {/each}
              </select>
            </label>
            {#if validListIds === null}
              <p class="muted">Checking cue lists…</p>
            {:else if !validListIds.length}
              <p class="unfinished">No valid configured cue lists. Configure a list in the Cue Lists tab.</p>
            {/if}
            {#each listValidationErrors as validationError}
              <p class="unfinished" role="alert">{validationError}</p>
            {/each}
            {#if recordListValid && selected}
              {#if cueData}
                <div class="table-wrap cue-table" bind:this={cueTable}>
                  <table>
                    <thead><tr><th>Status</th><th>Cue ID</th><th>Takes</th><th>Preview</th><th>Filename</th><th>Subfolder</th><th>Prompt</th></tr></thead>
                    <tbody>
                      {#each cueData.cues as cue (cue.id)}
                        <tr class={{
                          "current-cue": cue.id === cueId,
                          "status-attention": cueStatusLabel(cue) === "Needs attention",
                          "status-recording": cueStatusLabel(cue) === "Recording",
                          "status-processing": cueStatusLabel(cue) === "Processing",
                          "status-skipped": cueStatusLabel(cue) === "Skipped",
                          "status-recorded": cueStatusLabel(cue) === "Recorded",
                          "status-not-recorded": cueStatusLabel(cue) === "Not recorded",
                          "status-warning": cue.state.takes.some((take) => takeWarnings(take).length > 0),
                        }} aria-selected={selectedCueIds.includes(cue.id)} tabindex={navigationDisabled ? -1 : 0}
                          onclick={(event) => selectCueRow(cue, event)}
                          onkeydown={(event) => { if (!navigationDisabled && event.key === " " && (event.metaKey || event.ctrlKey || event.shiftKey)) { event.preventDefault(); event.stopPropagation(); selectCueRow(cue, event); } }}>
                          <td>
                            <span class="status-icon" role="img" aria-label={cueStatusLabel(cue)} title={cueStatusLabel(cue)}>
                              {#if cueStatusLabel(cue) === "Needs attention"}
                                <TriangleAlert size={16} aria-hidden="true" />
                              {:else if cueStatusLabel(cue) === "Recording"}
                                <Mic size={16} aria-hidden="true" />
                              {:else if cueStatusLabel(cue) === "Processing"}
                                <LoaderCircle size={16} aria-hidden="true" />
                              {:else if cueStatusLabel(cue) === "Skipped"}
                                <SkipForward size={16} aria-hidden="true" />
                              {:else if cueStatusLabel(cue) === "Recorded"}
                                <CircleCheck size={16} aria-hidden="true" />
                              {:else}
                                <Circle size={16} aria-hidden="true" />
                              {/if}
                            </span>
                            {#if cue.state.takes.some((take) => takeWarnings(take).length > 0)}
                              <span class="warning-icon" role="img" aria-label="Take warning" title="One or more takes have warnings"><TriangleAlert size={16} aria-hidden="true" /></span>
                            {/if}
                          </td>
                          <td title={cue.id} aria-label={cue.id}>{shortCueIds.get(cue.id)}</td>
                          <td>{cue.state.takes.length}</td>
                          <td><button class="icon-button" onclick={(event) => { event.stopPropagation(); void (quickPreviewCueId === cue.id && playing ? stopPlayback() : quickPreview(cue)); }}
                            onkeydown={(event) => event.stopPropagation()}
                            disabled={busy || recording || multiCue || (playing && quickPreviewCueId !== cue.id) || outputMissing || deviceSettingsDirty || !cue.state.takes.length}
                            aria-label={quickPreviewCueId === cue.id && playing ? `Stop preview for ${cue.prompt || cue.id}` : `Preview ${cue.state.selected_take ? "flagged" : "latest"} take for ${cue.prompt || cue.id}`}
                            title={quickPreviewCueId === cue.id && playing ? "Stop preview" : "Play preview"}>
                            {#if quickPreviewCueId === cue.id && playing}<Square size={16} aria-hidden="true" />{:else}<Play size={16} aria-hidden="true" />{/if}
                          </button></td>
                          <td>{cue.filename}</td><td>{cue.subfolder}</td><td>{cue.prompt}</td>
                        </tr>
                      {:else}
                        <tr><td colspan="7">No cues are available.</td></tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
                <p class="muted selection-help">Command/Ctrl-click to select multiple cues; Shift-click to select a range. On a focused row, use Command/Ctrl+Space or Shift+Space.</p>
              {/if}
            {/if}
          </aside>
          <section class="record-panel">
            {#if recordListValid && selected}
          <section class="input-meter" aria-label="Input level">
            <div class="input-meter-level">
              <span class="input-meter-label">Input level</span>
              <div class="meter-row">
                <div class={["meter-track", { clipping: meterLevel >= 1 || heldPeak >= 1 }]} role="meter" aria-label="Input level" aria-valuemin="-60" aria-valuemax="0" aria-valuenow={Math.round(meterDb(meterLevel))} aria-valuetext={meterLevel > 0 ? `${(20 * Math.log10(meterLevel)).toFixed(0)} dBFS` : "Silence"}>
                  <div class="meter-fill" style:width={`${(meterDb(meterLevel) + 60) / 60 * 100}%`}></div>
                  <div class="meter-hold" style:left={`${(meterDb(heldPeak) + 60) / 60 * 100}%`}></div>
                </div>
                <span class="meter-value" title="Peak held for five seconds">{heldPeak > 0 ? `${(20 * Math.log10(heldPeak)).toFixed(0)} dBFS` : "−∞ dBFS"}</span>
              </div>
            </div>
            <div class="input-meter-controls">
              <button onclick={toggleInputMonitor} disabled={busy || recording || (!monitor.monitoring && (gainSaving || playing || inputMissing || deviceSettingsDirty || !devicesLoaded))} aria-pressed={monitor.monitoring}>
                <Mic size={16} aria-hidden="true" />{monitor.monitoring ? "Stop monitor" : "Monitor input"}
              </button>
              <div class="input-gain">
                <label for="input-gain">Gain</label>
                <NumberStepper id="input-gain" label="input gain" value={inputGainDb} min={-24} max={24} step={0.5} disabled={busy || !devicesLoaded}
                  oninput={(value) => inputGainDb = value === "" ? NaN : Number(value)} onchange={saveInputGain} />
                <span>dB</span>
              </div>
            </div>
            {#if monitor.error}<p class="unfinished" role="alert">{monitor.error}</p>{/if}
          </section>
          <section class="cue-editor">
            {#if cueData?.orphaned.length}
              <p class="unfinished">{cueData.orphaned.length} removed cue(s) still have saved state. Their files have not been deleted.</p>
            {/if}
            {#if takeCheckError}<p class="unfinished" role="alert">{takeCheckError}</p>{/if}
            {#if takeIssues.length}<p class="unfinished" role="alert">{takeIssues.length} source recording(s) are missing or do not match their saved take.</p>{/if}
            {#if multiCue}
              <h3>{selectedCues.length} cues selected</h3>
              <label>Subfolder
                <input bind:value={cueSubfolder} oninput={() => cueDirty = true} disabled={busy || recording || playing} placeholder="Set for selected cues" />
              </label>
              <div class="actions">
                <button class="primary" onclick={() => saveBatchCues(false)} disabled={busy || recording || playing || !cueDirty}><Save size={16} aria-hidden="true" />Save subfolder</button>
                <button onclick={() => { cueSubfolder = ""; cueDirty = false; }} disabled={busy || recording || playing || !cueDirty}><Undo2 size={16} aria-hidden="true" />Discard</button>
                <button onclick={() => saveBatchCues(true)} disabled={busy || recording || playing}><RotateCcw size={16} aria-hidden="true" />Reset cues</button>
              </div>
              <section class="takes">
                <h3>Saved takes</h3>
                {#each selectedCues as cue (cue.id)}
                  <div class="take-row">
                    <span>{cue.prompt || cue.id}: {cue.state.takes.length} saved, {cue.state.pending.length} staged{cue.state.selected_take ? " · flagged take" : ""}</span>
                  </div>
                  {#each cue.state.takes as take (take.id)}
                    <div class="muted batch-take">Take {take.index}: {take.path}{cue.state.selected_take === take.id ? " (flagged)" : ""}</div>
                    {#each takeWarnings(take) as warning}<div class="unfinished">{warning}</div>{/each}
                    {#if takeWarnings(take).length}
                      <button class="clear-warning" aria-label={`Clear warnings for ${cue.prompt || cue.id}, take ${take.index}`} onclick={() => clearWarnings([{ cue_id: cue.id, take_id: take.id }])} disabled={busy || recording || playing}><X size={14} aria-hidden="true" />Clear warnings</button>
                    {/if}
                  {/each}
                {/each}
                {#if warningTargets(selectedCues).length}
                  <button onclick={() => clearWarnings(warningTargets(selectedCues))} disabled={busy || recording || playing}><X size={16} aria-hidden="true" />Clear selected warnings</button>
                {/if}
                <button onclick={deleteAllTakes} disabled={busy || recording || playing || cueDirty || editDirty || selectedPendingBusy || !selectedCues.some((cue) => cue.state.takes.length || cue.state.pending.length)}><Trash2 size={16} aria-hidden="true" />Delete all takes</button>
              </section>
            {:else if currentCue && cueData}
              <div class="cue-fields">
                <div class="prompt-field">
                  <div class="prompt-label-row">
                    <label for="cue-prompt">Prompt</label>
                    <div class="font-size-controls" role="group" aria-label="Prompt font size">
                      <button type="button" aria-label="Decrease prompt font size" title="Decrease prompt font size" onclick={() => changePromptFontSize(-2)} disabled={promptFontSize <= 12}><Minus size={14} aria-hidden="true" /></button>
                      <span aria-live="polite"><Type size={14} aria-hidden="true" />{promptFontSize}px</span>
                      <button type="button" aria-label="Increase prompt font size" title="Increase prompt font size" onclick={() => changePromptFontSize(2)} disabled={promptFontSize >= 32}><Plus size={14} aria-hidden="true" /></button>
                      <button class="prompt-edit" type="button" aria-label="Edit prompt" onclick={() => promptEditEnabled = true} disabled={recording || promptEditEnabled}><Pencil size={14} aria-hidden="true" />Edit</button>
                    </div>
                  </div>
                  <textarea id="cue-prompt" style={`font-size: ${promptFontSize}px`} bind:value={cuePrompt} oninput={() => cueDirty = true} readonly={!promptEditEnabled} disabled={busy || recording}></textarea>
                </div>
                <div class="cue-path-fields">
                  <label>Subfolder
                    <input bind:value={cueSubfolder} oninput={() => cueDirty = true} disabled={busy || recording} />
                  </label>
                  <label>Filename
                    <input bind:value={cueFilename} oninput={() => cueDirty = true} disabled={busy || recording} />
                  </label>
                </div>
              </div>
              <div class="actions">
                <button title={`Previous cue (${shortcuts.previous_cue})`} onclick={() => selectCue(cueData!.cues[cueIndex - 1])} disabled={busy || recording || playing || cueDirty || editDirty || cueIndex <= 0}><ChevronLeft size={16} aria-hidden="true" />Previous</button>
                <button title={`Next cue (${shortcuts.next_cue})`} onclick={() => selectCue(cueData!.cues[cueIndex + 1])} disabled={busy || recording || playing || cueDirty || editDirty || cueIndex >= cueData.cues.length - 1}>Next<ChevronRight size={16} aria-hidden="true" /></button>
                <button class="primary" onclick={() => saveCue()} disabled={busy || recording || !cueDirty}><Save size={16} aria-hidden="true" />Save cue</button>
                <button onclick={() => setCueFields(currentCue!)} disabled={busy || recording || !cueDirty}><Undo2 size={16} aria-hidden="true" />Discard</button>
                <button onclick={() => saveCue(true)} disabled={busy || recording}><RotateCcw size={16} aria-hidden="true" />Reset</button>
                <button onclick={toggleSkipped} disabled={busy || recording || playing || cueDirty || editDirty}>
                  <SkipForward size={16} aria-hidden="true" />
                  {currentCue.state.skipped ? "Unskip cue" : "Skip cue"}
                </button>
              </div>
              {#if currentCue.state.skipped}<p class="muted">This cue is marked skipped.</p>{/if}
              {#if cueDirty}<p class="muted">Save or reset cue values before navigating, or use the previous/next cue shortcuts to save and move.</p>{/if}
              <section class="record-transport" aria-label="Recording transport">
                <div class="transport-buttons" role="group" aria-label="Recording controls">
                  <button class="primary" title={`${recording ? "Accept + next" : "Record"} (${shortcuts.accept_next})`} onclick={(event) => recording ? transitionRecording("accept_next", event.detail === 0) : startRecording(event.detail === 0)} disabled={busy || (recording ? !!capture?.error : (gainSaving || cueDirty || editDirty || playing || listError || settingsDirty || inputMissing || deviceSettingsDirty))}>
                    {#if recording}<CircleArrowDown size={24} aria-hidden="true" />{:else}<CassetteTape size={24} aria-hidden="true" />{/if}
                    <span>{recording ? "Next" : "Record"}</span>
                  </button>
                  <button title={`Retake (${shortcuts.retake})`} onclick={(event) => transitionRecording("retake", event.detail === 0)} disabled={busy || !recording}>
                    <RotateCcw size={24} aria-hidden="true" /><span>Retake</span>
                  </button>
                  <button title={`Accept + take (${shortcuts.accept_another})`} onclick={(event) => transitionRecording("accept_another", event.detail === 0)} disabled={busy || !recording || !!capture?.error}>
                    <CirclePlus size={24} aria-hidden="true" />
                    <span>Take</span>
                  </button>
                  <button title={`Accept + stop (${shortcuts.accept_stop})`} onclick={(event) => transitionRecording("finish", event.detail === 0)} disabled={busy || !recording || !!capture?.error}>
                    <Square size={24} aria-hidden="true" /><span>Stop</span>
                  </button>
                  <button title={`Discard (${shortcuts.discard})`} onclick={(event) => transitionRecording("discard", event.detail === 0)} disabled={busy || !recording}>
                    <X size={24} aria-hidden="true" /><span>Discard</span>
                  </button>
                </div>
                {#if capture?.error}<p class="unfinished" role="alert">{capture.error}</p>{/if}
                {#if settingsDirty}<p class="unfinished">Save recording settings before recording.</p>{/if}
                {#if shortcutConflict}<p class="unfinished" role="alert">Shortcut conflict: choose distinct keys that do not conflict with waveform shortcuts.</p>{/if}
                {#each capture?.jobs.filter((job) => job.status === "failed" && job.cue_id === currentCue.id) ?? [] as job (job.id)}
                  <p class="unfinished" role="alert"><span title={job.cue_id}>Cue {shortCueIds.get(job.cue_id) ?? job.cue_id}</span>: {job.message}</p>
                {/each}
                {#each capture?.jobs.filter((job) => job.status === "saved" && job.message?.includes("Cannot remove staging file") && currentCue.state.takes.some((take) => take.id === job.id)) ?? [] as job (job.id)}
                  <p class="unfinished">Take: {job.message}</p>
                {/each}
              </section>
              <div class="recorder">
                <div class="section-heading">
                  <div class="review-heading">
                    <h3>{recording ? "Recording" : viewedTake ? `Take ${viewedTake.index}` : automaticTake ? `Take ${automaticTake.index}` : "Ready to record"}</h3>
                    {#if !recording && viewedTake && analysis && edit}
                      <details class="review-help">
                        <summary aria-label="Waveform editing help"><Info size={16} aria-hidden="true" /></summary>
                        <div>Drag the handles to set fade boundaries. Left and Right move the in point; Command + Left or Right moves the out point. Shift + Left or Right moves the fade-in end; Shift + Command + Left or Right moves the fade-out start. Tap to move 10 ms, or hold to repeat in 30 ms steps. The source is never altered.</div>
                      </details>
                    {/if}
                  </div>
                  {#if recording && capture}
                    <span>{(capture.frames / capture.sample_rate).toFixed(1)} s</span>
                  {:else if playing && viewedTake && analysis && edit}
                    <span class="playback-status" role="status" aria-label="Playback active" title="Playback active">
                      <svg width="18" height="16" viewBox="0 0 18 16" aria-hidden="true">
                        <rect x="1" y="4" width="3" height="8" rx="1.5" />
                        <rect x="7.5" y="1" width="3" height="14" rx="1.5" />
                        <rect x="14" y="4" width="3" height="8" rx="1.5" />
                      </svg>
                    </span>
                  {/if}
                </div>
                <div class="waveform-display" aria-busy={loadingTake}>
                  <Waveform
                    points={recording ? (capture?.waveform ?? []) : (analysis?.waveform ?? (loadingTake ? previousWaveform : []))}
                    label={recording ? "Live recording waveform" : loadingTake ? "Previous waveform while loading" : "Saved take waveform"}
                    markers={!recording && analysis && edit ? [
                      { position: edit.fade_in_end / analysis.frames, label: "Fade in end", color: "#a99afa" },
                      { position: edit.fade_out_start / analysis.frames, label: "Fade out start", color: "#a99afa" },
                    ] : []}
                    handles={!recording && viewedTake && edit ? [
                      { id: "start", label: "Fade-in start", value: edit.start, ...boundaryLimits(edit, viewedTake.frames, "start") },
                      { id: "end", label: "Fade-out end", value: edit.end, ...boundaryLimits(edit, viewedTake.frames, "end") },
                    ] : []}
                    frames={viewedTake?.frames ?? 0}
                    sampleRate={viewedTake?.sample_rate ?? 1}
                    disabled={busy || playing || !!fadeError || loadingTake}
                    onhandlechange={adjustBoundary}
                  />
                  {#if loadingTake}<span class="waveform-loading" role="status" aria-label="Loading take waveform"><LoaderCircle size={16} aria-hidden="true" /></span>{/if}
                </div>
                {#if !recording && ((viewedTake && analysis && edit) || loadingTake)}
                  {#if analysis?.clipped}<p class="unfinished">This take may be clipped.</p>{:else if analysis && analysis.peak < 0.05}<p class="unfinished">This take is very quiet.</p>{/if}
                  <div class={["review-controls", { loading: loadingTake }]} aria-hidden={loadingTake}>
                    <div class="actions">
                      <button title={`Audition (${shortcuts.audition})`} onclick={playTake} disabled={loadingTake || busy || recording || playing || !validEdit || outputMissing || deviceSettingsDirty}><Play size={16} aria-hidden="true" />Audition</button>
                      <button onclick={stopPlayback} disabled={loadingTake || busy || !playing}><Square size={16} aria-hidden="true" />Stop</button>
                      <button onclick={() => resetEdit(viewedTake!)} disabled={loadingTake || busy || playing || !editDirty}><Undo2 size={16} aria-hidden="true" />Discard</button>
                      <button class="primary" onclick={saveEdit} disabled={loadingTake || busy || recording || playing || !editDirty || !validEdit}><Save size={16} aria-hidden="true" />Save edit</button>
                    </div>
                    <div class="fade-controls">
                      <div class="fade-control"><label for="fade-in">Fade in (ms)</label><NumberStepper id="fade-in" label="fade in" value={fadeInText} allowFraction oninput={(value) => setFadeDuration("in", value)} disabled={loadingTake || busy || recording || playing} /></div>
                      <div class="fade-control"><label for="fade-out">Fade out (ms)</label><NumberStepper id="fade-out" label="fade out" value={fadeOutText} allowFraction oninput={(value) => setFadeDuration("out", value)} disabled={loadingTake || busy || recording || playing} /></div>
                    </div>
                  </div>
                  {#if !loadingTake}
                    {#if fadeError}<p class="unfinished" role="alert">{fadeError}</p>{:else if !validEdit}<p class="unfinished">Points must be ordered within the recording, with trim start before trim end.</p>{/if}
                  {/if}
                {/if}
              </div>
              <section class="takes">
                <h3>Saved takes</h3>
                {#each currentCue.state.takes as take (take.id)}
                  <div class={["take-row", "saved-take-row", { "selected-take": currentCue.state.selected_take === take.id }]}>
                    <div class="take-description">
                      <span>Take {take.index}: {take.path}{currentCue.state.selected_take === take.id ? " (flagged)" : ""}</span>
                      {#each takeWarnings(take) as warning}<span class="unfinished">{warning}</span>{/each}
                      {#if takeWarnings(take).length}
                        <button class="clear-warning" aria-label={`Clear warnings for take ${take.index}`} onclick={() => clearWarnings([{ cue_id: currentCue!.id, take_id: take.id }])} disabled={busy || recording || playing}><X size={14} aria-hidden="true" />Clear warnings</button>
                      {/if}
                      {#if takeIssues.find((issue) => issue.take_id === take.id)}
                        <span class="unfinished">{takeIssues.find((issue) => issue.take_id === take.id)?.error}</span>
                      {/if}
                    </div>
                    <button onclick={() => viewTake(take)} disabled={busy || recording || playing || editDirty}><Activity size={16} aria-hidden="true" />Review</button>
                    <button class="take-selection" onclick={() => selectPreferred(currentCue!.state.selected_take === take.id ? null : take.id)} disabled={busy || recording || playing}>
                      {#if currentCue.state.selected_take === take.id}<X size={16} aria-hidden="true" />{:else}<Check size={16} aria-hidden="true" />{/if}
                      {currentCue.state.selected_take === take.id ? "Clear flag" : "Flag"}
                    </button>
                    <button onclick={() => deleteTake(take)} disabled={busy || recording || playing || editDirty}><Trash2 size={16} aria-hidden="true" />Delete</button>
                  </div>
                {:else}
                  <p class="muted">No saved takes yet.</p>
                {/each}
                {#if warningTargets([currentCue]).length}
                  <button onclick={() => clearWarnings(warningTargets([currentCue!]))} disabled={busy || recording || playing}><X size={16} aria-hidden="true" />Clear cue warnings</button>
                {/if}
                {#if currentCue.state.takes.length + currentCue.state.pending.length > 1}
                  <button onclick={deleteAllTakes} disabled={busy || recording || playing || cueDirty || editDirty || selectedPendingBusy}><Trash2 size={16} aria-hidden="true" />Delete all takes</button>
                {/if}
                {#if currentCue.state.takes.length}
                  <button onclick={previewMoves} disabled={busy || recording || playing || cueDirty || editDirty}><ArrowLeftRight size={16} aria-hidden="true" />Preview move</button>
                  {#if movePreview}
                    <div class="export-paths">
                      {#each movePreview as item (item.take_id)}
                        <div>{item.source} → {item.destination}{item.conflict ? " (CONFLICT)" : item.unchanged ? " (unchanged)" : ""}</div>
                      {/each}
                    </div>
                    <div class="actions">
                      <button onclick={moveTakes} disabled={busy || recording || playing || cueDirty || editDirty || movePreview.some((item) => item.conflict) || !movePreview.some((item) => !item.unchanged)}><Check size={16} aria-hidden="true" />Move</button>
                      <button onclick={() => movePreview = null} disabled={busy}><X size={16} aria-hidden="true" />Cancel</button>
                    </div>
                  {/if}
                {/if}
                {#if currentCue.state.pending.length}
                  <h3>Staged recordings</h3>
                  {#each currentCue.state.pending as pending (pending.id)}
                    <div class="take-row">
                      <span>Take {pending.index}: {pending.error ?? "Pending or processing"}</span>
                      <button onclick={() => resolvePending(pending, false)} disabled={busy || recording || playing || capture?.jobs.some((job) => job.id === pending.id && ["processing", "queued", "discarding"].includes(job.status))}><RotateCcw size={16} aria-hidden="true" />Retry</button>
                      {#if (pending.keyboard_start || pending.keyboard_end) && pending.error}
                        <button onclick={() => resolvePending(pending, false, true)} disabled={busy || recording || playing || capture?.jobs.some((job) => job.id === pending.id && ["processing", "queued", "discarding"].includes(job.status))}><RotateCcw size={16} aria-hidden="true" />Retry incl. keys</button>
                      {/if}
                      <button onclick={() => resolvePending(pending, true)} disabled={busy || recording || playing || capture?.jobs.some((job) => job.id === pending.id && ["processing", "queued", "discarding"].includes(job.status))}><Trash2 size={16} aria-hidden="true" />Discard</button>
                    </div>
                  {/each}
                {/if}
              </section>
            {:else}
              <p>{cueData?.cues.length ? "Select a cue to begin." : "No cues are available."}</p>
            {/if}
          </section>
        {/if}
          </section>
          {#if recordListValid && selected}
            <section class="takes export-panel">
              <div class="section-heading export-heading">
                <h3>Export cue list</h3>
                {#if cueData}<span>{cueIndex + 1} of {cueData.cues.length} · {cueData.cues.filter((cue) => cue.state.takes.length > 0).length} recorded · {cueData.cues.filter((cue) => cue.state.skipped).length} skipped</span>{/if}
              </div>
              <div class="export-controls">
                <label>WAV format
                  <select bind:value={exportFormat} disabled={busy || recording || playing}>
                    <option value="playwrite">16 kHz / 16-bit mono (PlayWrite)</option>
                    <option value="high_quality">48 kHz / 24-bit mono</option>
                  </select>
                </label>
                <div class="export-options">
                  <label><input type="checkbox" role="switch" bind:checked={exportFlaggedOnly} onchange={() => exportRequest = null} disabled={busy || recording || playing} /> Only flagged takes</label>
                  <label><input type="checkbox" role="switch" checked={!exportFlaggedOnly || exportSuffix} onchange={(event) => { exportSuffix = event.currentTarget.checked; exportRequest = null; }} disabled={busy || recording || playing || !exportFlaggedOnly} /> Include take suffix</label>
                </div>
                <div class="actions">
                  <button onclick={() => previewExport(false)} disabled={busy || recording || playing || cueDirty || editDirty || listError}><FileAudio size={16} aria-hidden="true" />Export all cues</button>
                  <button onclick={() => previewExport(true)} disabled={busy || recording || playing || cueDirty || editDirty || listError || !selectedCues.length}><Download size={16} aria-hidden="true" />Export selected cues</button>
                </div>
              </div>
              <p class="muted">Source device quality limits the effective output quality. Exports do not change source recordings.</p>
              {#if exportProgress}
                <div class="export-progress" role="status">
                  <label for="export-progress">{exportProgress.status === "running" ? "Exporting" : exportProgress.status === "failed" ? "Export stopped" : "Export finished"}: {exportProgress.completed} of {exportProgress.total} take(s) processed{exportProgress.failed ? `, ${exportProgress.failed} failed` : ""}</label>
                  <progress id="export-progress" value={exportProgress.completed} max={exportProgress.total}></progress>
                </div>
              {/if}
              {#if exportRequest}
                <p>Export {exportRequest.preview.destinations.length} take(s); skip {exportRequest.preview.skipped.length} cue(s); replace {exportRequest.preview.conflicts.length} existing file(s).</p>
                <div class="actions">
                  <button class="primary" onclick={exportTakes} disabled={busy || recording || playing || cueDirty || editDirty || listError || !exportRequest.preview.destinations.length}><Download size={16} aria-hidden="true" />Export</button>
                  <button onclick={() => exportRequest = null} disabled={busy}><X size={16} aria-hidden="true" />Cancel</button>
                </div>
              {/if}
            </section>
          {/if}
        </div>
      </section>
      {/if}
    </main>
  {/if}
</div>

<style>
  :global(*) { box-sizing: border-box; }
  :global(body) { margin: 0; background: #10141c; color: #e6eaf0; font: 15px/1.5 system-ui, sans-serif; }
  :global(button), :global(input), :global(select), :global(textarea) { font: inherit; }
  .app { max-width: 1600px; margin: auto; padding: 12px 20px 20px; }
  .app.record-active { height: 100dvh; display: flex; flex-direction: column; }
  h2, h3, p { margin: 0 0 12px; }
  h2 { font-size: 20px; }
  h3 { font-size: 16px; margin-top: 30px; }
  .eyebrow { color: #80dbc2; font-size: 11px; font-weight: 700; letter-spacing: .12em; margin-bottom: 8px; }
  .project-name { margin-left: auto; text-align: right; font-weight: 600; }
  .project-name span { display: block; color: #a0abba; font-size: 12px; font-weight: 400; overflow-wrap: anywhere; }
  .welcome { display: grid; place-items: center; min-height: 65vh; }
  .welcome .card { width: min(100%, 520px); }
  .workspace { display: grid; grid-template-columns: 280px minmax(0, 1fr); gap: 18px; align-items: start; }
  .record-workspace { display: flex; flex: 1; min-height: 0; }
  .record-page { display: flex; flex: 1; flex-direction: column; min-width: 0; min-height: 0; }
  .record-layout { display: grid; flex: 1; min-height: 0; grid-template-columns: minmax(360px, 0.9fr) minmax(0, 1.5fr); grid-template-rows: minmax(min(160px, 50%), 1fr) minmax(0, auto); grid-template-areas: "cues recording" "export recording"; column-gap: 24px; align-items: stretch; }
  .settings-workspace { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 18px; align-items: start; }
  .settings-workspace .device-settings { margin-bottom: 0; }
  .cue-panel, .record-panel { min-width: 0; }
  .cue-panel { grid-area: cues; display: flex; flex-direction: column; min-height: 0; overflow-y: auto; }
  .record-panel { grid-area: recording; min-height: 0; overflow-y: auto; }
  .export-panel { grid-area: export; min-width: 0; min-height: 0; overflow-y: auto; margin-top: 0; padding-top: 16px; }
  .export-panel h3 { margin: 0 0 8px; }
  .export-heading { flex-wrap: wrap; column-gap: 12px; row-gap: 0; }
  .export-heading span { font-size: 12px; }
  .export-controls { display: flex; flex-wrap: wrap; align-items: end; gap: 8px; }
  .export-controls label { flex: 1 1 200px; min-width: 0; max-width: 290px; }
  .export-options { display: flex; flex-wrap: wrap; gap: 8px 16px; }
  .export-controls .export-options label { display: flex; flex: none; align-items: center; font-weight: 400; }
  .export-controls .actions { margin: 0; gap: 8px; }
  .export-progress { margin-top: 8px; }
  .export-progress progress { display: block; width: 100%; accent-color: #80dbc2; }
  .export-panel > p.muted { margin: 8px 0 0; font-size: 12px; }
  .cleanup-panel { align-self: start; }
  .project-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .tabs .project-name { margin-left: auto; }
  textarea:read-only { color: #b6c0cd; cursor: default; }
  .tabs { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin: 0 0 12px; }
  .device-settings { margin-bottom: 18px; }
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
  .drop-area { border: 1px dashed #6b7b91; border-radius: 7px; padding: 14px; text-align: center; }
  .drop-area p { margin-bottom: 10px; }
  .drop-area.drop-active { border-color: #80dbc2; background: #21433d; }
  .drop-area.drop-disabled { opacity: .5; }
  .actions { display: flex; align-items: end; flex-wrap: wrap; gap: 10px; margin-top: 18px; }
  .copy-label { min-width: 180px; }
  nav { display: grid; gap: 6px; margin-top: 18px; }
  nav button { text-align: left; overflow-wrap: anywhere; }
  nav button.active { border-color: #80dbc2; background: #21433d; }
  .mapping { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 14px; }
  .setting-number { display: grid; gap: 6px; align-content: start; }
  .recorder { border-top: 1px solid #39475a; margin-top: 24px; padding-top: 12px; }
  .waveform-display { position: relative; }
  .waveform-loading { position: absolute; top: 8px; right: 8px; display: flex; padding: 4px; background: #101821; border-radius: 4px; color: #a8b3c2; }
  .takes { border-top: 1px solid #39475a; margin-top: 24px; }
  .take-row { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin: 8px 0; }
  .take-row span { flex: 1; overflow-wrap: anywhere; }
  .saved-take-row { display: grid; grid-template-columns: minmax(0, 1fr) auto 132px auto; padding: 8px; border: 1px solid transparent; border-radius: 7px; }
  .saved-take-row.selected-take { background: #21433d; border-color: #4a8f7d; }
  .take-description { min-width: 0; }
  .batch-take { overflow-wrap: anywhere; }
  .take-description span { display: block; }
  .record-panel .clear-warning { margin-top: 4px; padding: 2px 6px; font-size: 12px; }
  .take-selection { width: 100%; white-space: nowrap; }
  .export-paths { max-height: 180px; overflow: auto; overflow-wrap: anywhere; font-size: 13px; }
  .cleanup-item { display: flex; align-items: center; margin-top: 8px; overflow-wrap: anywhere; }
  .table-wrap { max-height: 340px; overflow: auto; border: 1px solid #39475a; border-radius: 7px; }
  .cue-table { flex: 1 1 auto; min-height: 80px; max-height: none; margin: 12px 0 16px; }
  .selection-help { font-size: 12px; margin: -8px 0 0; }
  .cue-table table { font-size: 12px; }
  .cue-table th, .cue-table td { padding: 5px 6px; }
  .cue-table tbody tr { cursor: pointer; }
  .cue-table tbody tr.status-attention { background: #3b292d; }
  .cue-table tbody tr.status-recording { background: #432c31; }
  .cue-table tbody tr.status-processing { background: #3b3528; }
  .cue-table tbody tr.status-skipped { background: #292e38; color: #9ba6b5; }
  .cue-table tbody tr.status-recorded { background: #263a33; }
  .cue-table tbody tr.status-not-recorded { background: #202733; }
  .cue-table tbody tr:hover, .cue-table tbody tr[aria-selected="true"] { background: #21433d; }
  .cue-table tbody tr.status-warning { box-shadow: inset 3px 0 #f0c77f; }
  .cue-table tbody tr:focus-visible { outline: 2px solid #80dbc2; outline-offset: -2px; }
  .cue-table button { padding: 4px 7px; font-size: 12px; }
  .cue-table button.icon-button { width: 30px; height: 28px; padding: 4px; }
  .status-icon { display: inline-flex; color: #a8b3c2; }
  .warning-icon { display: inline-flex; color: #f0c77f; margin-left: 4px; }
  .status-attention .status-icon { color: #ff9eaa; }
  .status-recording .status-icon { color: #ff9eaa; }
  .status-processing .status-icon { color: #f0c77f; }
  .status-skipped .status-icon { color: #9ba6b5; }
  .status-recorded .status-icon { color: #80dbc2; }
  .status-not-recorded .status-icon { color: #728096; }
  table { width: 100%; border-collapse: collapse; text-align: left; }
  th, td { padding: 9px 12px; border-bottom: 1px solid #39475a; vertical-align: top; white-space: pre-wrap; }
  th { position: sticky; top: 0; background: #273244; }
  .empty { text-align: center; padding: 90px 20px; }
  .unfinished { margin-top: 20px; color: #f0c77f; }
  .notifications { display: flex; flex: 1 1 200px; align-items: center; gap: 6px; min-width: 0; height: 42px; overflow: hidden; }
  .notification { display: flex; flex: 1 1 0; align-items: center; gap: 8px; min-width: 0; max-width: 100%; height: 34px; padding: 5px 8px; border: 1px solid transparent; border-radius: 7px; font-size: 12px; transition: opacity .3s ease, transform .3s ease; }
  .notification span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .notification button { flex: none; padding: 0 4px; border: 0; background: transparent; color: inherit; }
  .notification-error { border-color: #70464b; background: #30252b; color: #e6c6ca; }
  .notification-notice { border-color: #45685d; background: #24312e; color: #c1d9cf; }
  .notification.fading { opacity: 0; transform: translateY(-3px); pointer-events: none; }
  .record-panel h3 { margin-top: 12px; margin-bottom: 6px; }
  .input-meter { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; margin-bottom: 16px; }
  .input-meter-level { display: flex; flex: 1 1 190px; align-items: center; gap: 8px; min-width: 190px; }
  .input-meter-label { font-size: 13px; font-weight: 600; white-space: nowrap; }
  .input-meter-controls { display: flex; align-items: center; gap: 8px; }
  .meter-row { display: flex; flex: 1; align-items: center; gap: 8px; min-width: 0; }
  .meter-track { position: relative; flex: 1; min-width: 0; height: 12px; border: 1px solid #455268; border-radius: 4px; background: #111823; }
  .meter-fill { height: 100%; background: #80dbc2; border-radius: 3px; }
  .meter-track.clipping .meter-fill { background: #ff7b82; }
  .meter-hold { position: absolute; top: -2px; bottom: -2px; width: 2px; background: #f0c77f; transform: translateX(-1px); }
  .meter-value { min-width: 65px; text-align: right; font-size: 12px; color: #a8b3c2; }
  .input-gain { display: flex; align-items: center; gap: 6px; }
  .input-gain span { font-weight: 400; }
  .input-meter > .unfinished { flex-basis: 100%; }
  .record-panel .section-heading h3 { margin: 0; }
  .record-panel input:not([type="checkbox"]), .record-panel textarea { padding: 6px 8px; }
  .cue-fields { display: grid; grid-template-columns: minmax(0, 1.5fr) minmax(180px, 1fr); gap: 10px; align-items: stretch; }
  .prompt-field { display: flex; flex-direction: column; min-width: 0; height: 126px; }
  .prompt-label-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 6px; }
  .font-size-controls { display: flex; align-items: center; gap: 5px; font-size: 11px; font-weight: 500; }
  .font-size-controls span { display: inline-flex; align-items: center; gap: 3px; min-width: 40px; justify-content: center; color: #a8b3c2; }
  .font-size-controls button { width: 26px; height: 24px; padding: 3px; }
  .font-size-controls .prompt-edit { width: auto; padding: 3px 7px; }
  .prompt-field textarea { flex: 1; height: 96px; min-height: 96px; max-height: 96px; padding: 10px 12px; font-size: 18px; line-height: 1.45; resize: none; }
  .cue-path-fields { display: grid; grid-template-rows: repeat(2, minmax(0, 1fr)); gap: 8px; min-width: 0; }
  .record-panel .record-transport, .record-panel .recorder, .record-panel .takes { border-top: 1px solid #39475a; margin-top: 16px; padding-top: 16px; }
  .recorder > .section-heading { position: relative; }
  .playback-status { display: flex; align-items: center; height: 16px; }
  .playback-status svg { fill: #80dbc2; }
  .playback-status rect { transform-box: fill-box; transform-origin: center; animation: playback-pulse .8s ease-in-out infinite alternate; }
  .playback-status rect:nth-child(2) { animation-delay: -.4s; }
  .playback-status rect:nth-child(3) { animation-delay: -.2s; }
  @keyframes playback-pulse { from { transform: scaleY(.4); } to { transform: scaleY(1); } }
  @media (prefers-reduced-motion: reduce) { .playback-status rect { animation: none; } }
  .review-heading { display: flex; align-items: center; gap: 8px; }
  .review-help summary { display: flex; align-items: center; color: #a8b3c2; cursor: pointer; list-style: none; }
  .review-help summary::-webkit-details-marker { display: none; }
  .review-help summary:focus-visible { outline: 2px solid #80dbc2; outline-offset: 3px; }
  .review-help div { position: absolute; z-index: 2; top: calc(100% + 6px); left: 0; width: min(320px, 100%); padding: 10px; background: #293448; border: 1px solid #46546b; border-radius: 7px; font-size: 12px; }
  .review-controls { display: flex; align-items: end; justify-content: space-between; flex-wrap: wrap; gap: 10px; margin-top: 10px; }
  .review-controls.loading { visibility: hidden; }
  .record-panel .review-controls .actions { margin-top: 0; }
  .fade-controls { display: flex; flex-wrap: wrap; gap: 8px; margin-left: auto; }
  .fade-control { display: flex; align-items: center; gap: 6px; }
  .transport-buttons { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 105px), 1fr)); gap: 5px; max-width: 650px; }
  .record-panel .transport-buttons button { display: flex; flex-direction: column; gap: 5px; min-width: 0; padding: 8px 4px; font-size: 11px; line-height: 1.2; }
  .transport-buttons button span { overflow-wrap: anywhere; }
  .record-panel .takes > h3:first-child { margin-top: 0; }
  .record-panel .actions { gap: 5px; margin-top: 8px; }
  .record-panel button { padding: 5px 8px; font-size: 13px; }
  .record-panel p { margin-bottom: 5px; }
  .record-panel .unfinished { margin-top: 6px; }
  button { display: inline-flex; align-items: center; justify-content: center; gap: 6px; }
  @media (max-width: 1050px) {
    .app.record-active { height: auto; min-height: 100dvh; }
    .record-layout { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto; grid-template-areas: "cues" "recording" "export"; row-gap: 24px; }
    .cue-panel, .record-panel, .export-panel { overflow: visible; }
    .cue-table { flex: none; max-height: 25vh; }
  }
  @media (max-width: 760px) {
    .settings-workspace { grid-template-columns: minmax(0, 1fr); }
    .cue-fields { grid-template-columns: minmax(0, 1fr); }
    .cue-path-fields { grid-template-columns: repeat(2, minmax(0, 1fr)); grid-template-rows: auto; }
  }
  @media (max-width: 500px) {
    .saved-take-row { display: flex; }
    .take-description { flex-basis: 100%; }
    .take-selection { width: 132px; }
  }
  @media (max-width: 760px) {
    .notifications { flex-basis: 100%; order: 4; }
    .tabs .project-name { margin-left: auto; }
  }
</style>
