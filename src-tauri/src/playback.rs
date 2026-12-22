use crate::audio::{self, EditPoints};
use crate::capture::Recorder;
use crate::devices::{self, DeviceSettings};
use crate::project;
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, StreamConfig};
use serde::Serialize;
use std::io::BufWriter;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tauri::State;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize)]
pub struct PlaybackStatus {
    pub state: String,
    pub error: Option<String>,
}

struct PlaybackSession {
    status: Arc<Mutex<PlaybackStatus>>,
    cancel: Arc<AtomicBool>,
}

#[derive(Clone, Default)]
pub struct Player {
    session: Arc<Mutex<Option<PlaybackSession>>>,
}

enum Packet {
    Samples(Vec<f32>),
    End,
    Error(String),
}

fn update(status: &Arc<Mutex<PlaybackStatus>>, state: &str, error: Option<String>) {
    match status.lock() {
        Ok(mut value) => {
            value.state = state.into();
            value.error = error;
        }
        Err(error) => eprintln!("Cannot update playback status: {error}"),
    }
}

fn feed(
    path: std::path::PathBuf,
    tx: SyncSender<Packet>,
    ready: mpsc::Sender<()>,
    cancel: Arc<AtomicBool>,
) {
    let result = (|| {
        let mut reader =
            hound::WavReader::open(path).map_err(|e| format!("Cannot open preview audio: {e}"))?;
        let mut chunk = Vec::with_capacity(4096);
        let mut sent_ready = false;
        for sample in reader.samples::<i32>() {
            if cancel.load(Ordering::SeqCst) {
                return Ok(());
            }
            chunk.push(
                sample.map_err(|e| format!("Cannot read preview audio: {e}"))? as f32 / 8_388_608.0,
            );
            if chunk.len() == 4096 {
                tx.send(Packet::Samples(std::mem::replace(
                    &mut chunk,
                    Vec::with_capacity(4096),
                )))
                .map_err(|_| "Playback output stopped.".to_string())?;
                if !sent_ready {
                    ready
                        .send(())
                        .map_err(|e| format!("Cannot start playback: {e}"))?;
                    sent_ready = true;
                }
            }
        }
        if !chunk.is_empty() {
            tx.send(Packet::Samples(chunk))
                .map_err(|_| "Playback output stopped.".to_string())?;
            if !sent_ready {
                ready
                    .send(())
                    .map_err(|e| format!("Cannot start playback: {e}"))?;
                sent_ready = true;
            }
        }
        tx.send(Packet::End)
            .map_err(|_| "Playback output stopped.".to_string())?;
        if !sent_ready {
            ready
                .send(())
                .map_err(|e| format!("Cannot start playback: {e}"))?;
        }
        Ok::<_, String>(())
    })();
    if let Err(error) = result {
        if !cancel.load(Ordering::SeqCst) {
            if tx.send(Packet::Error(error)).is_ok() {
                let _ = ready.send(());
            }
        }
    }
}

fn output_stream<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    rx: Receiver<Packet>,
    done: mpsc::Sender<Result<(), String>>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + Sample + FromSample<f32>,
{
    let channels = usize::from(config.channels);
    if channels == 0 {
        return Err("Playback device has no channels.".into());
    }
    let mut buffer: Vec<f32> = Vec::new();
    let mut position = 0;
    let mut stopped = false;
    let error_done = done.clone();
    device
        .build_output_stream(
            *config,
            move |output: &mut [T], _| {
                for frame in output.chunks_mut(channels) {
                    if !stopped && position == buffer.len() {
                        match rx.try_recv() {
                            Ok(Packet::Samples(samples)) => {
                                buffer = samples;
                                position = 0;
                            }
                            Ok(Packet::End) => {
                                stopped = true;
                                let _ = done.send(Ok(()));
                            }
                            Ok(Packet::Error(error)) => {
                                stopped = true;
                                let _ = done.send(Err(error));
                            }
                            Err(TryRecvError::Empty) => {
                                stopped = true;
                                let _ = done.send(Err(
                                    "Playback could not read audio quickly enough.".into(),
                                ));
                            }
                            Err(TryRecvError::Disconnected) => {
                                stopped = true;
                                let _ =
                                    done.send(Err("Playback reader stopped unexpectedly.".into()));
                            }
                        }
                    }
                    let sample = if stopped {
                        0.0
                    } else {
                        let value = buffer[position];
                        position += 1;
                        value
                    };
                    for channel in frame {
                        *channel = T::from_sample(sample);
                    }
                }
            },
            move |error| {
                let _ = error_done.send(Err(format!("Playback device error: {error}")));
            },
            None,
        )
        .map_err(|e| format!("Cannot open playback stream: {e}"))
}

fn run(
    settings: DeviceSettings,
    source: std::path::PathBuf,
    take: project::Take,
    edit: EditPoints,
    status: Arc<Mutex<PlaybackStatus>>,
    cancel: Arc<AtomicBool>,
) -> Result<(), String> {
    let reader =
        hound::WavReader::open(&source).map_err(|e| format!("Cannot inspect source WAV: {e}"))?;
    if u64::from(reader.duration()) != take.frames || reader.spec().sample_rate != take.sample_rate
    {
        return Err("The source WAV no longer matches the saved take.".into());
    }
    let device = devices::output_device(&settings)?;
    let supported = device
        .default_output_config()
        .map_err(|e| format!("Cannot configure playback device: {e}"))?;
    let config = supported.config();
    let temp = tempfile::Builder::new()
        .prefix("list-rec-preview-")
        .suffix(".wav")
        .tempfile()
        .map_err(|e| format!("Cannot create preview file: {e}"))?;
    let file = temp
        .reopen()
        .map_err(|e| format!("Cannot open preview file: {e}"))?;
    audio::render_preview(&source, BufWriter::new(file), edit, config.sample_rate)?;
    if cancel.load(Ordering::SeqCst) {
        return Ok(());
    }
    let (tx, rx) = mpsc::sync_channel(4);
    let (ready_tx, ready_rx) = mpsc::channel();
    let feeder_cancel = Arc::clone(&cancel);
    let path = temp.path().to_path_buf();
    let feeder = thread::spawn(move || feed(path, tx, ready_tx, feeder_cancel));
    loop {
        if cancel.load(Ordering::SeqCst) {
            drop(rx);
            feeder
                .join()
                .map_err(|_| "Playback reader thread panicked.")?;
            return Ok(());
        }
        match ready_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(()) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(error) => return Err(format!("Playback reader could not start: {error}")),
        }
    }
    let (done_tx, done_rx) = mpsc::channel();
    let stream = match supported.sample_format() {
        SampleFormat::I8 => output_stream::<i8>(&device, &config, rx, done_tx)?,
        SampleFormat::I16 => output_stream::<i16>(&device, &config, rx, done_tx)?,
        SampleFormat::I32 => output_stream::<i32>(&device, &config, rx, done_tx)?,
        SampleFormat::I64 => output_stream::<i64>(&device, &config, rx, done_tx)?,
        SampleFormat::U8 => output_stream::<u8>(&device, &config, rx, done_tx)?,
        SampleFormat::U16 => output_stream::<u16>(&device, &config, rx, done_tx)?,
        SampleFormat::U32 => output_stream::<u32>(&device, &config, rx, done_tx)?,
        SampleFormat::U64 => output_stream::<u64>(&device, &config, rx, done_tx)?,
        SampleFormat::F32 => output_stream::<f32>(&device, &config, rx, done_tx)?,
        SampleFormat::F64 => output_stream::<f64>(&device, &config, rx, done_tx)?,
        other => return Err(format!("Unsupported playback sample format: {other}")),
    };
    stream
        .play()
        .map_err(|e| format!("Cannot start playback: {e}"))?;
    update(&status, "playing", None);
    let result = loop {
        if cancel.load(Ordering::SeqCst) {
            break Ok(());
        }
        match done_rx.recv_timeout(Duration::from_millis(25)) {
            Ok(result) => break result,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(error) => break Err(format!("Playback stream stopped: {error}")),
        }
    };
    if result.is_ok() {
        for _ in 0..15 {
            if cancel.load(Ordering::SeqCst) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
    drop(stream);
    feeder
        .join()
        .map_err(|_| "Playback reader thread panicked.")?;
    result
}

impl Player {
    pub fn is_active(&self) -> Result<bool, String> {
        let status = self.status()?;
        Ok(status.state == "rendering" || status.state == "playing")
    }

    fn start(
        &self,
        settings: DeviceSettings,
        source: std::path::PathBuf,
        take: project::Take,
        edit: EditPoints,
    ) -> Result<(), String> {
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Playback state lock is poisoned.")?;
        if let Some(current) = session.as_ref() {
            let status = current
                .status
                .lock()
                .map_err(|_| "Playback status lock is poisoned.")?;
            if status.state == "rendering" || status.state == "playing" {
                return Err("Stop the current preview first.".into());
            }
        }
        let status = Arc::new(Mutex::new(PlaybackStatus {
            state: "rendering".into(),
            error: None,
        }));
        let cancel = Arc::new(AtomicBool::new(false));
        let thread_status = Arc::clone(&status);
        let thread_cancel = Arc::clone(&cancel);
        thread::spawn(move || {
            let result = run(
                settings,
                source,
                take,
                edit,
                Arc::clone(&thread_status),
                Arc::clone(&thread_cancel),
            );
            if thread_cancel.load(Ordering::SeqCst) {
                update(&thread_status, "stopped", None);
            } else {
                match result {
                    Ok(()) => update(&thread_status, "finished", None),
                    Err(error) => update(&thread_status, "failed", Some(error)),
                }
            }
        });
        *session = Some(PlaybackSession { status, cancel });
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        let session = self
            .session
            .lock()
            .map_err(|_| "Playback state lock is poisoned.")?;
        if let Some(session) = session.as_ref() {
            session.cancel.store(true, Ordering::SeqCst);
            update(&session.status, "stopped", None);
        }
        Ok(())
    }

    fn status(&self) -> Result<PlaybackStatus, String> {
        let session = self
            .session
            .lock()
            .map_err(|_| "Playback state lock is poisoned.")?;
        match session.as_ref() {
            Some(session) => session
                .status
                .lock()
                .map(|value| value.clone())
                .map_err(|_| "Playback status lock is poisoned.".into()),
            None => Ok(PlaybackStatus {
                state: "idle".into(),
                error: None,
            }),
        }
    }
}

#[tauri::command]
pub fn play_take(
    app: tauri::AppHandle,
    player: State<'_, Player>,
    recorder: State<'_, Recorder>,
    project_path: String,
    list_id: Uuid,
    cue_id: String,
    take_id: Uuid,
    edit: EditPoints,
) -> Result<(), String> {
    if recorder.has_active()? {
        return Err("Stop recording before playback.".into());
    }
    let (source, take) = project::take_for_playback(&project_path, list_id, &cue_id, take_id)?;
    edit.validate(take.frames)?;
    let settings = devices::get_audio_settings(app)?;
    player.start(settings, source, take, edit)
}

#[tauri::command]
pub fn stop_playback(player: State<'_, Player>) -> Result<(), String> {
    player.stop()
}

#[tauri::command]
pub fn playback_status(player: State<'_, Player>) -> Result<PlaybackStatus, String> {
    player.status()
}
