use crate::devices::{self, DeviceSettings};
use crate::project::{self, CaptureTarget};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, StreamConfig};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;
use tauri::State;
use uuid::Uuid;

const QUEUE_CAPACITY: usize = 256;

#[derive(Clone, Debug, Serialize)]
pub struct CaptureJob {
    pub id: Uuid,
    pub cue_id: String,
    pub status: String,
    pub message: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LivePoint {
    pub min: f32,
    pub max: f32,
}

#[derive(Debug, Serialize)]
pub struct CaptureStatus {
    pub recording: bool,
    pub cue_id: Option<String>,
    pub sample_rate: u32,
    pub frames: u64,
    pub peak: f32,
    pub waveform: Vec<LivePoint>,
    pub error: Option<String>,
    pub jobs: Vec<CaptureJob>,
}

type Jobs = Arc<Mutex<BTreeMap<Uuid, CaptureJob>>>;

#[derive(Clone)]
struct ActiveTake {
    id: Uuid,
    target: CaptureTarget,
    keyboard_start: bool,
}

struct LiveCapture {
    tx: SyncSender<WriteMessage>,
    gain: devices::InputGain,
    current: Option<ActiveTake>,
    sample_rate: u32,
    frames: u64,
    peak: f32,
    waveform: Vec<LivePoint>,
    bin_size: u64,
    bin_count: u64,
    bin_min: f32,
    bin_max: f32,
    error: Option<String>,
    fatal_error: bool,
}

impl LiveCapture {
    fn reset(&mut self, current: Option<ActiveTake>) {
        self.current = current;
        self.frames = 0;
        self.waveform.clear();
        self.bin_size = (u64::from(self.sample_rate) / 100).max(1);
        self.bin_count = 0;
        self.bin_min = f32::INFINITY;
        self.bin_max = f32::NEG_INFINITY;
        self.error = None;
        self.fatal_error = false;
    }

    fn append_waveform(&mut self, samples: &[f32]) {
        for sample in samples {
            self.peak = self.peak.max(sample.abs());
            self.bin_min = self.bin_min.min(*sample);
            self.bin_max = self.bin_max.max(*sample);
            self.bin_count += 1;
            if self.bin_count == self.bin_size {
                self.waveform.push(LivePoint {
                    min: self.bin_min,
                    max: self.bin_max,
                });
                self.bin_count = 0;
                self.bin_min = f32::INFINITY;
                self.bin_max = f32::NEG_INFINITY;
                if self.waveform.len() == 2048 {
                    self.waveform = self
                        .waveform
                        .chunks_exact(2)
                        .map(|pair| LivePoint {
                            min: pair[0].min.min(pair[1].min),
                            max: pair[0].max.max(pair[1].max),
                        })
                        .collect();
                    self.bin_size *= 2;
                }
            }
        }
        self.frames += samples.len() as u64;
    }
}

enum WriteMessage {
    Switch {
        previous: Option<(Uuid, bool)>,
        next: Option<ActiveTake>,
        sample_rate: u32,
        keyboard_end: bool,
    },
    Samples {
        id: Uuid,
        values: Vec<f32>,
    },
}

struct Session {
    shared: Arc<Mutex<LiveCapture>>,
    stop: mpsc::Sender<()>,
}

#[derive(Clone, Default)]
pub struct Recorder {
    active: Arc<Mutex<Option<Session>>>,
    jobs: Jobs,
    starting: Arc<AtomicBool>,
}

struct StartingGuard(Arc<AtomicBool>);

impl Drop for StartingGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn set_job(jobs: &Jobs, id: Uuid, cue_id: &str, status: &str, message: Option<String>) {
    match jobs.lock() {
        Ok(mut jobs) => {
            jobs.insert(
                id,
                CaptureJob {
                    id,
                    cue_id: cue_id.to_string(),
                    status: status.to_string(),
                    message,
                },
            );
        }
        Err(error) => eprintln!("Cannot update recording status: {error}"),
    }
}

fn report_failed(jobs: &Jobs, take: &ActiveTake, error: String, has_pending: bool) {
    let message = if has_pending {
        match project::fail_take(&take.target, take.id, &error) {
            Ok(()) => error,
            Err(save_error) => format!("{error}; cannot save failure state: {save_error}"),
        }
    } else {
        error
    };
    set_job(jobs, take.id, &take.target.cue_id, "failed", Some(message));
}

struct StagedWriter {
    take: ActiveTake,
    writer: Option<BufWriter<File>>,
    error: Option<String>,
    has_pending: bool,
}

fn report_live_error(shared: &Arc<Mutex<LiveCapture>>, id: Uuid, error: &str) {
    match shared.lock() {
        Ok(mut live) => {
            if live.current.as_ref().is_some_and(|take| take.id == id) {
                live.error = Some(error.to_string());
            }
        }
        Err(lock_error) => eprintln!("Cannot report recording error: {lock_error}"),
    }
}

fn writer_loop(rx: Receiver<WriteMessage>, jobs: Jobs, shared: Arc<Mutex<LiveCapture>>) {
    let mut current: Option<StagedWriter> = None;
    while let Ok(message) = rx.recv() {
        match message {
            WriteMessage::Switch {
                previous,
                next,
                sample_rate,
                keyboard_end,
            } => {
                if let Some((id, accept)) = previous {
                    match current.take() {
                        Some(mut staged) if staged.take.id == id => {
                            let flush_error = staged.writer.as_mut().and_then(|writer| {
                                writer
                                    .flush()
                                    .and_then(|_| writer.get_ref().sync_all())
                                    .err()
                            });
                            drop(staged.writer.take());
                            if let Some(error) = flush_error {
                                staged.error = Some(format!("Cannot flush staged audio: {error}"));
                            }
                            let take = staged.take;
                            if accept && keyboard_end && staged.has_pending {
                                if let Err(error) =
                                    project::set_pending_keyboard_end(&take.target, take.id)
                                {
                                    staged.error = Some(format!(
                                        "Cannot save keyboard transition protection: {error}"
                                    ));
                                }
                            }
                            if !accept && staged.has_pending {
                                match project::discard_take(&take.target, take.id) {
                                    Ok(()) => {
                                        set_job(&jobs, id, &take.target.cue_id, "discarded", None)
                                    }
                                    Err(error) => report_failed(&jobs, &take, error, true),
                                }
                            } else if let Some(error) = staged.error {
                                report_failed(&jobs, &take, error, staged.has_pending);
                            } else if accept && staged.has_pending {
                                set_job(&jobs, id, &take.target.cue_id, "processing", None);
                                let jobs = Arc::clone(&jobs);
                                thread::spawn(move || {
                                    match project::finish_take(&take.target, take.id) {
                                        Ok(result) => set_job(
                                            &jobs,
                                            id,
                                            &take.target.cue_id,
                                            "saved",
                                            (!result.warnings.is_empty())
                                                .then(|| result.warnings.join("; ")),
                                        ),
                                        Err(error) => report_failed(&jobs, &take, error, true),
                                    }
                                });
                            } else {
                                set_job(&jobs, id, &take.target.cue_id, "discarded", None);
                            }
                        }
                        _ => eprintln!("Recording staging order was inconsistent for take {id}."),
                    }
                }
                if let Some(take) = next {
                    let prepared = project::prepare_take(
                        take.target.clone(),
                        take.id,
                        sample_rate,
                        take.keyboard_start,
                    );
                    current = Some(match prepared {
                        Ok(file) => StagedWriter {
                            take,
                            writer: Some(BufWriter::new(file)),
                            error: None,
                            has_pending: true,
                        },
                        Err(error) => {
                            report_failed(&jobs, &take, error.clone(), false);
                            report_live_error(&shared, take.id, &error);
                            StagedWriter {
                                take,
                                writer: None,
                                error: Some(error),
                                has_pending: false,
                            }
                        }
                    });
                } else {
                    break;
                }
            }
            WriteMessage::Samples { id, values } => {
                if let Some(staged) = current.as_mut() {
                    if staged.take.id != id {
                        staged.error = Some("Audio arrived for the wrong take.".into());
                        continue;
                    }
                    if let Some(writer) = staged.writer.as_mut() {
                        for sample in values {
                            if let Err(error) = writer.write_all(&sample.to_le_bytes()) {
                                let message = format!("Cannot write staged audio: {error}");
                                staged.error = Some(message.clone());
                                staged.writer = None;
                                report_failed(
                                    &jobs,
                                    &staged.take,
                                    message.clone(),
                                    staged.has_pending,
                                );
                                report_live_error(&shared, staged.take.id, &message);
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
}

fn input_callback<T>(data: &[T], channels: usize, shared: &Arc<Mutex<LiveCapture>>)
where
    T: Sample + Copy,
    f32: FromSample<T>,
{
    let mut live = match shared.lock() {
        Ok(live) => live,
        Err(error) => {
            eprintln!("Recording state lock failed: {error}");
            return;
        }
    };
    let Some(take) = live.current.as_ref() else {
        return;
    };
    if live.error.is_some() {
        return;
    }
    if channels == 0 || data.len() % channels != 0 {
        live.error = Some("The input device supplied an incomplete audio frame.".into());
        return;
    }
    let id = take.id;
    let gain = live.gain.linear();
    let mut values = Vec::with_capacity(data.len() / channels);
    for frame in data.chunks_exact(channels) {
        let value = frame
            .iter()
            .map(|sample| f64::from(sample.to_sample::<f32>()))
            .sum::<f64>()
            / channels as f64;
        if !value.is_finite() {
            live.error = Some("The input device supplied an invalid audio sample.".into());
            return;
        }
        values.push(value as f32 * gain);
    }
    match live.tx.try_send(WriteMessage::Samples {
        id,
        values: values.clone(),
    }) {
        Ok(()) => live.append_waveform(&values),
        Err(TrySendError::Full(_)) => {
            live.error = Some("Audio staging could not keep up; this take is incomplete.".into())
        }
        Err(TrySendError::Disconnected(_)) => {
            live.error = Some("The audio staging worker stopped unexpectedly.".into())
        }
    }
}

fn make_stream<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    shared: Arc<Mutex<LiveCapture>>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + Sample + Copy,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let on_error = Arc::clone(&shared);
    device
        .build_input_stream(
            *config,
            move |data: &[T], _| input_callback(data, channels, &shared),
            move |error| match on_error.lock() {
                Ok(mut live) => {
                    live.error = Some(format!("Input device error: {error}"));
                    live.fatal_error = true;
                }
                Err(lock_error) => eprintln!("Cannot report input device error: {lock_error}"),
            },
            None,
        )
        .map_err(|e| format!("Cannot open input stream: {e}"))
}

fn run_input(
    settings: DeviceSettings,
    shared: Arc<Mutex<LiveCapture>>,
    ready: mpsc::Sender<Result<u32, String>>,
    stop: Receiver<()>,
) {
    let result = (|| {
        let device = devices::input_device(&settings)?;
        let config = device
            .default_input_config()
            .map_err(|e| format!("Cannot configure input device: {e}"))?;
        let sample_rate = config.sample_rate();
        let stream_config = config.config();
        let stream = match config.sample_format() {
            SampleFormat::I8 => make_stream::<i8>(&device, &stream_config, shared)?,
            SampleFormat::I16 => make_stream::<i16>(&device, &stream_config, shared)?,
            SampleFormat::I32 => make_stream::<i32>(&device, &stream_config, shared)?,
            SampleFormat::I64 => make_stream::<i64>(&device, &stream_config, shared)?,
            SampleFormat::U8 => make_stream::<u8>(&device, &stream_config, shared)?,
            SampleFormat::U16 => make_stream::<u16>(&device, &stream_config, shared)?,
            SampleFormat::U32 => make_stream::<u32>(&device, &stream_config, shared)?,
            SampleFormat::U64 => make_stream::<u64>(&device, &stream_config, shared)?,
            SampleFormat::F32 => make_stream::<f32>(&device, &stream_config, shared)?,
            SampleFormat::F64 => make_stream::<f64>(&device, &stream_config, shared)?,
            other => return Err(format!("Unsupported input sample format: {other}")),
        };
        stream
            .play()
            .map_err(|e| format!("Cannot start input stream: {e}"))?;
        Ok((stream, sample_rate))
    })();
    match result {
        Ok((stream, sample_rate)) => {
            if ready.send(Ok(sample_rate)).is_ok() {
                let _ = stop.recv();
            }
            drop(stream);
        }
        Err(error) => {
            if let Err(send_error) = ready.send(Err(error)) {
                eprintln!("Cannot report input startup failure: {send_error}");
            }
        }
    }
}

impl Recorder {
    pub fn has_active(&self) -> Result<bool, String> {
        let active = self
            .active
            .lock()
            .map_err(|_| "Recording state lock is poisoned.")?;
        Ok(active.is_some() || self.starting.load(Ordering::SeqCst))
    }

    fn reserve_pending(&self, take: &ActiveTake, status: &str) -> Result<(), String> {
        let active = self
            .active
            .lock()
            .map_err(|_| "Recording state lock is poisoned.")?;
        if let Some(session) = active.as_ref() {
            let live = session
                .shared
                .lock()
                .map_err(|_| "Recording state lock is poisoned.")?;
            if live
                .current
                .as_ref()
                .is_some_and(|current| current.id == take.id)
            {
                return Err("Stop the current take before changing its staged audio.".into());
            }
        }
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| "Recording job lock is poisoned.")?;
        if jobs.get(&take.id).is_some_and(|job| {
            ["recording", "processing", "discarding"].contains(&job.status.as_str())
        }) {
            return Err("This take is still being processed.".into());
        }
        jobs.insert(
            take.id,
            CaptureJob {
                id: take.id,
                cue_id: take.target.cue_id.clone(),
                status: status.into(),
                message: None,
            },
        );
        Ok(())
    }

    fn start(
        &self,
        settings: DeviceSettings,
        target: CaptureTarget,
        keyboard: bool,
        gain: devices::InputGain,
    ) -> Result<Uuid, String> {
        if self.starting.swap(true, Ordering::SeqCst) {
            return Err("Recording is already starting.".into());
        }
        let _starting = StartingGuard(Arc::clone(&self.starting));
        project::validate_capture_target(&target)?;
        {
            let active = self
                .active
                .lock()
                .map_err(|_| "Recording state lock is poisoned.")?;
            if active.is_some() {
                return Err("A recording is already active.".into());
            }
        }
        let (tx, rx) = mpsc::sync_channel(QUEUE_CAPACITY);
        let shared = Arc::new(Mutex::new(LiveCapture {
            tx,
            gain,
            current: None,
            sample_rate: 0,
            frames: 0,
            peak: 0.0,
            waveform: Vec::new(),
            bin_size: 1,
            bin_count: 0,
            bin_min: f32::INFINITY,
            bin_max: f32::NEG_INFINITY,
            error: None,
            fatal_error: false,
        }));
        let (ready_tx, ready_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let stream_shared = Arc::clone(&shared);
        thread::spawn(move || run_input(settings, stream_shared, ready_tx, stop_rx));
        let sample_rate = ready_rx
            .recv()
            .map_err(|e| format!("Input startup failed: {e}"))??;
        let take = ActiveTake {
            id: Uuid::new_v4(),
            target,
            keyboard_start: keyboard,
        };
        {
            let mut live = shared
                .lock()
                .map_err(|_| "Recording state lock is poisoned.")?;
            live.sample_rate = sample_rate;
            live.tx
                .try_send(WriteMessage::Switch {
                    previous: None,
                    next: Some(take.clone()),
                    sample_rate,
                    keyboard_end: false,
                })
                .map_err(|e| format!("Cannot start audio staging: {e}"))?;
            live.reset(Some(take.clone()));
        }
        set_job(&self.jobs, take.id, &take.target.cue_id, "recording", None);
        let jobs = Arc::clone(&self.jobs);
        let writer_shared = Arc::clone(&shared);
        thread::spawn(move || writer_loop(rx, jobs, writer_shared));
        *self
            .active
            .lock()
            .map_err(|_| "Recording state lock is poisoned.")? = Some(Session {
            shared,
            stop: stop_tx,
        });
        Ok(take.id)
    }

    fn transition(
        &self,
        action: &str,
        next: Option<CaptureTarget>,
        keyboard: bool,
    ) -> Result<Option<Uuid>, String> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| "Recording state lock is poisoned.")?;
        let session = active.as_ref().ok_or("No recording is active.")?;
        let mut live = session
            .shared
            .lock()
            .map_err(|_| "Recording state lock is poisoned.")?;
        let previous = live.current.clone().ok_or("No recording is active.")?;
        let (accept, next_target) = match action {
            "retake" => (false, Some(previous.target.clone())),
            "accept_another" => (true, Some(previous.target.clone())),
            "accept_next" => (true, next),
            "finish" => (true, None),
            "discard" => (false, None),
            _ => return Err("Unknown recording action.".into()),
        };
        if live.error.is_some() && accept {
            return Err(format!(
                "This take is incomplete: {}. Discard or retake it.",
                live.error.as_deref().unwrap_or("input error")
            ));
        }
        if live.fatal_error && next_target.is_some() {
            return Err(
                "The input device stopped. Discard this take and choose an available device."
                    .into(),
            );
        }
        let next_take = next_target.map(|target| ActiveTake {
            id: Uuid::new_v4(),
            target,
            keyboard_start: keyboard,
        });
        let sample_rate = live.sample_rate;
        let mut jobs = self
            .jobs
            .lock()
            .map_err(|_| "Recording job lock is poisoned.")?;
        live.tx
            .try_send(WriteMessage::Switch {
                previous: Some((previous.id, accept)),
                next: next_take.clone(),
                sample_rate,
                keyboard_end: keyboard,
            })
            .map_err(|e| format!("Cannot transition recording: {e}"))?;
        jobs.insert(
            previous.id,
            CaptureJob {
                id: previous.id,
                cue_id: previous.target.cue_id.clone(),
                status: if accept { "processing" } else { "discarding" }.into(),
                message: None,
            },
        );
        if let Some(take) = &next_take {
            jobs.insert(
                take.id,
                CaptureJob {
                    id: take.id,
                    cue_id: take.target.cue_id.clone(),
                    status: "recording".into(),
                    message: None,
                },
            );
        }
        drop(jobs);
        live.reset(next_take.clone());
        drop(live);
        if next_take.is_none() {
            let result = session.stop.send(());
            *active = None;
            result.map_err(|e| format!("Cannot stop input stream: {e}"))?;
        }
        Ok(next_take.map(|take| take.id))
    }

    fn status(&self) -> Result<CaptureStatus, String> {
        let active = self
            .active
            .lock()
            .map_err(|_| "Recording state lock is poisoned.")?;
        let jobs = self
            .jobs
            .lock()
            .map_err(|_| "Recording job lock is poisoned.")?
            .values()
            .cloned()
            .collect();
        if let Some(session) = active.as_ref() {
            let mut live = session
                .shared
                .lock()
                .map_err(|_| "Recording state lock is poisoned.")?;
            let mut waveform = live.waveform.clone();
            if live.bin_count > 0 {
                waveform.push(LivePoint {
                    min: live.bin_min,
                    max: live.bin_max,
                });
            }
            Ok(CaptureStatus {
                recording: live.current.is_some(),
                cue_id: live.current.as_ref().map(|take| take.target.cue_id.clone()),
                sample_rate: live.sample_rate,
                frames: live.frames,
                peak: std::mem::take(&mut live.peak),
                waveform,
                error: live.error.clone(),
                jobs,
            })
        } else {
            Ok(CaptureStatus {
                recording: false,
                cue_id: None,
                sample_rate: 0,
                frames: 0,
                peak: 0.0,
                waveform: Vec::new(),
                error: None,
                jobs,
            })
        }
    }
}

#[tauri::command]
pub async fn start_recording(
    app: tauri::AppHandle,
    recorder: State<'_, Recorder>,
    monitor: State<'_, Arc<crate::monitor::Monitor>>,
    gain: State<'_, devices::InputGain>,
    player: State<'_, crate::playback::Player>,
    target: CaptureTarget,
    keyboard: bool,
) -> Result<Uuid, String> {
    if player.is_active()? {
        return Err("Stop playback before recording.".into());
    }
    let settings = devices::get_audio_settings(app)?;
    let recorder = recorder.inner().clone();
    let monitor = Arc::clone(monitor.inner());
    let gain = gain.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        monitor.with_stopped(|| {
            devices::apply_saved_gain(&gain, &settings)?;
            recorder.start(settings, target, keyboard, gain)
        })
    })
    .await
    .map_err(|e| format!("Cannot start recording worker: {e}"))?
}

#[tauri::command]
pub fn transition_recording(
    recorder: State<'_, Recorder>,
    action: String,
    next: Option<CaptureTarget>,
    keyboard: bool,
) -> Result<Option<Uuid>, String> {
    recorder.transition(&action, next, keyboard)
}

#[tauri::command]
pub fn recording_status(recorder: State<'_, Recorder>) -> Result<CaptureStatus, String> {
    recorder.status()
}

#[tauri::command]
pub fn retry_pending_take(
    recorder: State<'_, Recorder>,
    target: CaptureTarget,
    take_id: Uuid,
    threshold_db: f32,
    include_keyboard_windows: bool,
) -> Result<(), String> {
    let take = ActiveTake {
        id: take_id,
        target,
        keyboard_start: false,
    };
    recorder.reserve_pending(&take, "processing")?;
    let jobs = Arc::clone(&recorder.jobs);
    thread::spawn(move || {
        let result = project::prepare_retry(
            &take.target,
            take.id,
            threshold_db,
            include_keyboard_windows,
        )
        .and_then(|_| project::finish_take(&take.target, take.id));
        match result {
            Ok(result) => set_job(
                &jobs,
                take.id,
                &take.target.cue_id,
                "saved",
                (!result.warnings.is_empty()).then(|| result.warnings.join("; ")),
            ),
            Err(error) => report_failed(&jobs, &take, error, true),
        }
    });
    Ok(())
}

#[tauri::command]
pub fn discard_pending_take(
    recorder: State<'_, Recorder>,
    target: CaptureTarget,
    take_id: Uuid,
) -> Result<(), String> {
    let take = ActiveTake {
        id: take_id,
        target,
        keyboard_start: false,
    };
    recorder.reserve_pending(&take, "discarding")?;
    match project::discard_take(&take.target, take.id) {
        Ok(()) => {
            set_job(
                &recorder.jobs,
                take.id,
                &take.target.cue_id,
                "discarded",
                None,
            );
            Ok(())
        }
        Err(error) => {
            report_failed(&recorder.jobs, &take, error.clone(), true);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{self, Mapping};
    use std::fs;
    use std::time::{Duration, Instant};

    fn shared(tx: SyncSender<WriteMessage>) -> Arc<Mutex<LiveCapture>> {
        Arc::new(Mutex::new(LiveCapture {
            tx,
            gain: devices::InputGain::default(),
            current: None,
            sample_rate: 16_000,
            frames: 0,
            peak: 0.0,
            waveform: Vec::new(),
            bin_size: 160,
            bin_count: 0,
            bin_min: f32::INFINITY,
            bin_max: f32::NEG_INFINITY,
            error: None,
            fatal_error: false,
        }))
    }

    #[test]
    fn queue_overflow_is_reported_instead_of_silently_dropping_audio() {
        let (tx, _rx) = mpsc::sync_channel(1);
        let shared = shared(tx);
        let take = ActiveTake {
            id: Uuid::new_v4(),
            keyboard_start: false,
            target: CaptureTarget {
                project_path: "/tmp/example".into(),
                list_id: Uuid::new_v4(),
                cue_id: "one".into(),
                subfolder: "".into(),
                filename: "one".into(),
                suffix: Default::default(),
                threshold_db: -40.0,
            },
        };
        shared.lock().unwrap().reset(Some(take));
        input_callback(&[0.5_f32; 100], 1, &shared);
        input_callback(&[0.5_f32; 100], 1, &shared);
        let live = shared.lock().unwrap();
        assert!(live.error.as_deref().unwrap().contains("could not keep up"));
        assert_eq!(live.frames, 100);
    }

    #[test]
    fn input_peak_covers_all_samples_between_status_reads() {
        let (tx, _rx) = mpsc::sync_channel(4);
        let shared = shared(tx);
        let (stop, _stop_rx) = mpsc::channel();
        let recorder = Recorder::default();
        *recorder.active.lock().unwrap() = Some(Session {
            shared: Arc::clone(&shared),
            stop,
        });
        {
            let mut live = shared.lock().unwrap();
            live.append_waveform(&[0.1, -0.8, 0.2]);
            live.append_waveform(&[0.3]);
        }
        assert!((recorder.status().unwrap().peak - 0.8).abs() < 0.0001);
        assert_eq!(recorder.status().unwrap().peak, 0.0);
    }

    #[test]
    fn software_gain_is_applied_to_staged_audio_and_meter() {
        let (tx, rx) = mpsc::sync_channel(4);
        let shared = shared(tx);
        let take = ActiveTake {
            id: Uuid::new_v4(),
            keyboard_start: false,
            target: CaptureTarget {
                project_path: "/tmp/example".into(),
                list_id: Uuid::new_v4(),
                cue_id: "one".into(),
                subfolder: "".into(),
                filename: "one".into(),
                suffix: Default::default(),
                threshold_db: -40.0,
            },
        };
        {
            let mut live = shared.lock().unwrap();
            live.gain.set_db(6.0).unwrap();
            live.reset(Some(take));
        }
        input_callback(&[0.2_f32, -0.3], 1, &shared);
        let WriteMessage::Samples { values, .. } = rx.recv().unwrap() else {
            panic!("Expected samples")
        };
        let multiplier = 10_f32.powf(6.0 / 20.0);
        assert!((values[0] - 0.2 * multiplier).abs() < 0.0001);
        assert!((shared.lock().unwrap().peak - 0.3 * multiplier).abs() < 0.0001);
    }

    #[test]
    fn rapid_switch_keeps_samples_with_their_own_cues() {
        let temp = tempfile::tempdir().unwrap();
        let csv = temp.path().join("cues.csv");
        fs::write(&csv, "id,prompt,file\none,first,one\ntwo,second,two\n").unwrap();
        let project =
            project::create_project(temp.path().to_str().unwrap().into(), "Project".into())
                .unwrap();
        let project =
            project::import_csv(project.path, csv.to_str().unwrap().into(), true).unwrap();
        let list_id = project.project.lists[0].id;
        project::set_mapping(
            project.path.clone(),
            list_id,
            Mapping {
                prompt: Some(1),
                id: Some(0),
                subfolder: None,
                filename: Some(2),
            },
        )
        .unwrap();
        let take = |cue: &str| ActiveTake {
            id: Uuid::new_v4(),
            keyboard_start: false,
            target: CaptureTarget {
                project_path: project.path.clone(),
                list_id,
                cue_id: cue.into(),
                subfolder: "".into(),
                filename: cue.into(),
                suffix: Default::default(),
                threshold_db: -40.0,
            },
        };
        let first = take("one");
        let second = take("two");
        let (tx, rx) = mpsc::sync_channel(QUEUE_CAPACITY);
        let shared = shared(tx);
        let jobs: Jobs = Arc::default();
        let worker_jobs = Arc::clone(&jobs);
        let worker_shared = Arc::clone(&shared);
        let worker = thread::spawn(move || writer_loop(rx, worker_jobs, worker_shared));
        {
            let mut live = shared.lock().unwrap();
            live.tx
                .send(WriteMessage::Switch {
                    previous: None,
                    next: Some(first.clone()),
                    sample_rate: 16_000,
                    keyboard_end: false,
                })
                .unwrap();
            live.reset(Some(first.clone()));
        }

        input_callback(&vec![0.25_f32; 3200], 1, &shared);
        {
            let mut live = shared.lock().unwrap();
            live.tx
                .send(WriteMessage::Switch {
                    previous: Some((first.id, true)),
                    next: Some(second.clone()),
                    sample_rate: 16_000,
                    keyboard_end: false,
                })
                .unwrap();
            live.reset(Some(second.clone()));
        }
        input_callback(&vec![0.75_f32; 3200], 1, &shared);
        {
            let mut live = shared.lock().unwrap();
            live.tx
                .send(WriteMessage::Switch {
                    previous: Some((second.id, true)),
                    next: None,
                    sample_rate: 16_000,
                    keyboard_end: false,
                })
                .unwrap();
            live.reset(None);
        }
        worker.join().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let state = jobs.lock().unwrap();
            if [first.id, second.id]
                .iter()
                .all(|id| state.get(id).is_some_and(|job| job.status == "saved"))
            {
                break;
            }
            assert!(Instant::now() < deadline, "jobs: {state:?}");
            drop(state);
            thread::sleep(Duration::from_millis(10));
        }
        let cues = project::list_cues(project.path.clone(), list_id).unwrap();
        assert_eq!(cues.cues[0].state.takes[0].id, first.id);
        assert_eq!(cues.cues[1].state.takes[0].id, second.id);
        let path = std::path::Path::new(&project.path);
        let mut one = hound::WavReader::open(path.join("Recordings/cues/one-T01.wav")).unwrap();
        let mut two = hound::WavReader::open(path.join("Recordings/cues/two-T01.wav")).unwrap();
        assert_eq!(one.samples::<f32>().next().unwrap().unwrap(), 0.25);
        assert_eq!(two.samples::<f32>().next().unwrap().unwrap(), 0.75);
    }
    #[test]
    fn keyboard_transition_protects_both_takes_and_preserves_audio() {
        let temp = tempfile::tempdir().unwrap();
        let csv = temp.path().join("cues.csv");
        fs::write(&csv, "id,file\none,one\ntwo,two\n").unwrap();
        let project =
            project::create_project(temp.path().to_str().unwrap().into(), "Project".into())
                .unwrap();
        let project =
            project::import_csv(project.path, csv.to_str().unwrap().into(), true).unwrap();
        let list_id = project.project.lists[0].id;
        project::set_mapping(
            project.path.clone(),
            list_id,
            Mapping {
                id: Some(0),
                prompt: None,
                subfolder: None,
                filename: Some(1),
            },
        )
        .unwrap();
        let target = |cue: &str| CaptureTarget {
            project_path: project.path.clone(),
            list_id,
            cue_id: cue.into(),
            subfolder: "".into(),
            filename: cue.into(),
            suffix: Default::default(),
            threshold_db: -40.0,
        };
        let first = ActiveTake {
            id: Uuid::new_v4(),
            target: target("one"),
            keyboard_start: false,
        };
        let (tx, rx) = mpsc::sync_channel(QUEUE_CAPACITY);
        let shared = shared(tx);
        let jobs: Jobs = Arc::default();
        let worker_jobs = Arc::clone(&jobs);
        let worker_shared = Arc::clone(&shared);
        let worker = thread::spawn(move || writer_loop(rx, worker_jobs, worker_shared));
        {
            let mut live = shared.lock().unwrap();
            live.tx
                .send(WriteMessage::Switch {
                    previous: None,
                    next: Some(first.clone()),
                    sample_rate: 16_000,
                    keyboard_end: false,
                })
                .unwrap();
            live.reset(Some(first.clone()));
        }
        let (stop, _stop_rx) = mpsc::channel();
        let recorder = Recorder {
            active: Arc::new(Mutex::new(Some(Session {
                shared: Arc::clone(&shared),
                stop,
            }))),
            jobs: Arc::clone(&jobs),
            starting: Arc::new(AtomicBool::new(false)),
        };
        let mut first_audio = vec![0.0_f32; 16_000];
        first_audio[4000..8000].fill(0.3);
        first_audio[15_840..].fill(0.8);
        input_callback(&first_audio, 1, &shared);
        let second_id = recorder
            .transition("accept_next", Some(target("two")), true)
            .unwrap()
            .unwrap();
        let mut second_audio = vec![0.0_f32; 16_000];
        second_audio[..160].fill(0.8);
        second_audio[6000..10_000].fill(0.3);
        input_callback(&second_audio, 1, &shared);
        recorder.transition("finish", None, false).unwrap();
        worker.join().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let state = jobs.lock().unwrap();
            if [first.id, second_id]
                .iter()
                .all(|id| state.get(id).is_some_and(|job| job.status == "saved"))
            {
                break;
            }
            assert!(Instant::now() < deadline, "jobs: {state:?}");
            drop(state);
            thread::sleep(Duration::from_millis(10));
        }
        let cues = project::list_cues(project.path.clone(), list_id)
            .unwrap()
            .cues;
        let first_take = &cues[0].state.takes[0];
        let second_take = &cues[1].state.takes[0];
        assert_eq!((first_take.frames, second_take.frames), (16_000, 16_000));
        assert!(first_take.edit.end <= 13_600);
        assert!(second_take.edit.start >= 3_200);
        assert!(first_take.keyboard_activity_excluded && second_take.keyboard_activity_excluded);
        let root = std::path::Path::new(&project.path);
        let mut first_wav =
            hound::WavReader::open(root.join("Recordings/cues/one-T01.wav")).unwrap();
        let mut second_wav =
            hound::WavReader::open(root.join("Recordings/cues/two-T01.wav")).unwrap();
        assert_eq!(first_wav.samples::<f32>().last().unwrap().unwrap(), 0.8);
        assert_eq!(second_wav.samples::<f32>().next().unwrap().unwrap(), 0.8);
    }
}
