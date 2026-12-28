use crate::devices::{self, DeviceSettings};
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, StreamConfig};
use serde::Serialize;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use tauri::State;

#[derive(Default)]
struct Level {
    peak: f32,
    error: Option<String>,
    gain: devices::InputGain,
}

struct Session {
    level: Arc<Mutex<Level>>,
    stop: mpsc::Sender<()>,
    worker: JoinHandle<()>,
}

#[derive(Default)]
pub struct Monitor {
    session: Mutex<Option<Session>>,
}

#[derive(Serialize)]
pub struct MonitorStatus {
    pub monitoring: bool,
    pub peak: f32,
    pub error: Option<String>,
}

fn input_callback<T>(data: &[T], channels: usize, level: &Mutex<Level>)
where
    T: Sample + Copy,
    f32: FromSample<T>,
{
    let mut level = match level.lock() {
        Ok(level) => level,
        Err(error) => {
            eprintln!("Input monitor lock failed: {error}");
            return;
        }
    };
    if channels == 0 || data.len() % channels != 0 {
        level.error = Some("The input device supplied an incomplete audio frame.".into());
        return;
    }
    let gain = level.gain.linear();
    for frame in data.chunks_exact(channels) {
        let value = frame
            .iter()
            .map(|sample| f64::from(sample.to_sample::<f32>()))
            .sum::<f64>()
            / channels as f64;
        if !value.is_finite() {
            level.error = Some("The input device supplied an invalid audio sample.".into());
            return;
        }
        level.peak = level.peak.max((value as f32 * gain).abs());
    }
}

fn make_stream<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    level: Arc<Mutex<Level>>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + Sample + Copy,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let errors = Arc::clone(&level);
    device
        .build_input_stream(
            *config,
            move |data: &[T], _| input_callback(data, channels, &level),
            move |error| match errors.lock() {
                Ok(mut level) => level.error = Some(format!("Input monitor error: {error}")),
                Err(lock_error) => eprintln!("Cannot report input monitor error: {lock_error}"),
            },
            None,
        )
        .map_err(|error| format!("Cannot open input monitor: {error}"))
}

fn run_input(
    settings: DeviceSettings,
    level: Arc<Mutex<Level>>,
    ready: mpsc::Sender<Result<(), String>>,
    stop: mpsc::Receiver<()>,
) {
    let result = (|| {
        let device = devices::input_device(&settings)?;
        let config = device
            .default_input_config()
            .map_err(|error| format!("Cannot configure input device: {error}"))?;
        let stream_config = config.config();
        let stream = match config.sample_format() {
            SampleFormat::I8 => make_stream::<i8>(&device, &stream_config, level)?,
            SampleFormat::I16 => make_stream::<i16>(&device, &stream_config, level)?,
            SampleFormat::I32 => make_stream::<i32>(&device, &stream_config, level)?,
            SampleFormat::I64 => make_stream::<i64>(&device, &stream_config, level)?,
            SampleFormat::U8 => make_stream::<u8>(&device, &stream_config, level)?,
            SampleFormat::U16 => make_stream::<u16>(&device, &stream_config, level)?,
            SampleFormat::U32 => make_stream::<u32>(&device, &stream_config, level)?,
            SampleFormat::U64 => make_stream::<u64>(&device, &stream_config, level)?,
            SampleFormat::F32 => make_stream::<f32>(&device, &stream_config, level)?,
            SampleFormat::F64 => make_stream::<f64>(&device, &stream_config, level)?,
            other => return Err(format!("Unsupported input sample format: {other}")),
        };
        stream
            .play()
            .map_err(|error| format!("Cannot start input monitor: {error}"))?;
        Ok(stream)
    })();
    match result {
        Ok(stream) => {
            if ready.send(Ok(())).is_ok() {
                let _ = stop.recv();
            }
            drop(stream);
        }
        Err(error) => {
            if let Err(send_error) = ready.send(Err(error)) {
                eprintln!("Cannot report input monitor startup failure: {send_error}");
            }
        }
    }
}

impl Monitor {
    fn start(
        &self,
        settings: DeviceSettings,
        recorder: &crate::capture::Recorder,
        gain: devices::InputGain,
    ) -> Result<(), String> {
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Input monitor lock is poisoned.")?;
        if recorder.has_active()? {
            return Err("Stop recording before starting input monitoring.".into());
        }
        if session.is_some() {
            return Err("Input monitoring is already active.".into());
        }
        devices::apply_saved_gain(&gain, &settings)?;
        let level = Arc::new(Mutex::new(Level {
            gain,
            ..Level::default()
        }));
        let (ready_tx, ready_rx) = mpsc::channel();
        let (stop, stop_rx) = mpsc::channel();
        let worker_level = Arc::clone(&level);
        let worker = thread::spawn(move || run_input(settings, worker_level, ready_tx, stop_rx));
        match ready_rx
            .recv()
            .map_err(|error| format!("Input monitor startup failed: {error}"))?
        {
            Ok(()) => {
                *session = Some(Session {
                    level,
                    stop,
                    worker,
                });
                Ok(())
            }
            Err(error) => {
                worker
                    .join()
                    .map_err(|_| "Input monitor worker panicked.")?;
                Err(error)
            }
        }
    }

    fn stop_session(session: &mut Option<Session>) -> Result<(), String> {
        if let Some(active) = session.take() {
            let sent = active.stop.send(());
            active
                .worker
                .join()
                .map_err(|_| "Input monitor worker panicked.")?;
            sent.map_err(|error| format!("Cannot stop input monitor: {error}"))?;
        }
        Ok(())
    }

    pub fn with_stopped<T>(&self, action: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let mut session = self
            .session
            .lock()
            .map_err(|_| "Input monitor lock is poisoned.")?;
        Self::stop_session(&mut session)?;
        action()
    }

    pub fn stop(&self) -> Result<(), String> {
        self.with_stopped(|| Ok(()))
    }

    fn status(&self) -> Result<MonitorStatus, String> {
        let session = self
            .session
            .lock()
            .map_err(|_| "Input monitor lock is poisoned.")?;
        if let Some(active) = session.as_ref() {
            let mut level = active
                .level
                .lock()
                .map_err(|_| "Input level lock is poisoned.")?;
            Ok(MonitorStatus {
                monitoring: true,
                peak: std::mem::take(&mut level.peak),
                error: level.error.clone(),
            })
        } else {
            Ok(MonitorStatus {
                monitoring: false,
                peak: 0.0,
                error: None,
            })
        }
    }
}

#[tauri::command]
pub async fn start_input_monitor(
    app: tauri::AppHandle,
    monitor: State<'_, Arc<Monitor>>,
    recorder: State<'_, crate::capture::Recorder>,
    gain: State<'_, devices::InputGain>,
) -> Result<(), String> {
    if recorder.has_active()? {
        return Err("Stop recording before starting input monitoring.".into());
    }
    let settings = devices::get_audio_settings(app)?;
    let monitor = Arc::clone(monitor.inner());
    let recorder = recorder.inner().clone();
    let gain = gain.inner().clone();
    tauri::async_runtime::spawn_blocking(move || monitor.start(settings, &recorder, gain))
        .await
        .map_err(|error| format!("Input monitor worker failed: {error}"))?
}

#[tauri::command]
pub async fn stop_input_monitor(monitor: State<'_, Arc<Monitor>>) -> Result<(), String> {
    let monitor = Arc::clone(monitor.inner());
    tauri::async_runtime::spawn_blocking(move || monitor.stop())
        .await
        .map_err(|error| format!("Input monitor worker failed: {error}"))?
}

#[tauri::command]
pub fn input_monitor_status(monitor: State<'_, Arc<Monitor>>) -> Result<MonitorStatus, String> {
    monitor.status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_captures_peak_of_mono_mix_and_reports_bad_frames() {
        let level = Mutex::new(Level::default());
        level.lock().unwrap().gain.set_db(6.0).unwrap();
        input_callback(&[0.8_f32, 0.4, -0.5, -0.5], 2, &level);
        assert!((level.lock().unwrap().peak - 0.6 * 10_f32.powf(6.0 / 20.0)).abs() < 0.0001);
        input_callback(&[0.5_f32], 2, &level);
        assert!(level.lock().unwrap().error.is_some());
    }
}
