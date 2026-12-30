use cpal::traits::{DeviceTrait, HostTrait};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use tauri::{Manager, State};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceSettings {
    pub input: Option<String>,
    pub output: Option<String>,
    pub shortcuts: Shortcuts,
    pub input_gain_db: f32,
    #[serde(default)]
    pub shortcuts_version: u32,
}

impl Default for DeviceSettings {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            shortcuts: Shortcuts::default(),
            input_gain_db: 0.0,
            shortcuts_version: 1,
        }
    }
}

#[derive(Clone)]
pub struct InputGain(Arc<AtomicU32>);

impl Default for InputGain {
    fn default() -> Self {
        Self(Arc::new(AtomicU32::new(1.0_f32.to_bits())))
    }
}

impl InputGain {
    pub fn linear(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub(crate) fn set_db(&self, db: f32) -> Result<(), String> {
        validate_gain(db)?;
        self.0
            .store(10_f32.powf(db / 20.0).to_bits(), Ordering::Relaxed);
        Ok(())
    }
}

fn validate_gain(db: f32) -> Result<(), String> {
    if !db.is_finite() || !(-24.0..=24.0).contains(&db) {
        return Err("Input gain must be between -24 and +24 dB.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcuts {
    pub retake: String,
    pub accept_another: String,
    pub accept_next: String,
    pub accept_stop: String,
    pub discard: String,
    pub audition: String,
    pub previous_cue: String,
    pub next_cue: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            retake: "Backspace".into(),
            accept_another: "T".into(),
            accept_next: "Space".into(),
            accept_stop: "S".into(),
            discard: "Escape".into(),
            audition: "Enter".into(),
            previous_cue: "ArrowUp".into(),
            next_cue: "ArrowDown".into(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct AudioDevices {
    pub inputs: Vec<DeviceInfo>,
    pub outputs: Vec<DeviceInfo>,
}

fn info(device: cpal::Device) -> Result<DeviceInfo, String> {
    Ok(DeviceInfo {
        id: device
            .id()
            .map_err(|e| format!("Cannot identify audio device: {e}"))?
            .to_string(),
        name: device
            .description()
            .map_err(|e| format!("Cannot describe audio device: {e}"))?
            .name()
            .to_string(),
    })
}

#[tauri::command]
pub fn list_audio_devices() -> Result<AudioDevices, String> {
    let host = cpal::default_host();
    let inputs = host
        .input_devices()
        .map_err(|e| format!("Cannot list input devices: {e}"))?
        .map(info)
        .collect::<Result<Vec<_>, _>>()?;
    let outputs = host
        .output_devices()
        .map_err(|e| format!("Cannot list playback devices: {e}"))?
        .map(info)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(AudioDevices { inputs, outputs })
}

fn load(path: &Path) -> Result<DeviceSettings, String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(DeviceSettings::default());
        }
        Err(error) => return Err(format!("Cannot inspect audio settings: {error}")),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("Audio settings are not a regular file.".into());
        }
        Ok(_) => {}
    }
    let data = fs::read(path).map_err(|e| format!("Cannot read audio settings: {e}"))?;
    let mut settings: DeviceSettings =
        serde_json::from_slice(&data).map_err(|e| format!("Invalid audio settings: {e}"))?;
    validate_gain(settings.input_gain_db)?;
    if settings.shortcuts_version == 0 {
        settings.shortcuts = Shortcuts::default();
        settings.shortcuts_version = 1;
        save(path, &settings)?;
    }
    Ok(settings)
}

fn save(path: &Path, settings: &DeviceSettings) -> Result<(), String> {
    validate_gain(settings.input_gain_db)?;
    let shortcuts = [
        &settings.shortcuts.retake,
        &settings.shortcuts.accept_another,
        &settings.shortcuts.accept_next,
        &settings.shortcuts.accept_stop,
        &settings.shortcuts.discard,
        &settings.shortcuts.audition,
        &settings.shortcuts.previous_cue,
        &settings.shortcuts.next_cue,
    ];
    let waveform_keys = [
        "ArrowLeft",
        "ArrowRight",
        "Meta+ArrowLeft",
        "Meta+ArrowRight",
        "Shift+ArrowLeft",
        "Shift+ArrowRight",
        "Meta+Shift+ArrowLeft",
        "Meta+Shift+ArrowRight",
    ];
    if shortcuts
        .iter()
        .any(|key| key.trim().is_empty() || key.len() > 80 || waveform_keys.contains(&key.as_str()))
        || shortcuts
            .iter()
            .enumerate()
            .any(|(index, key)| shortcuts[index + 1..].contains(key))
    {
        return Err(
            "Choose distinct, non-empty shortcuts that do not conflict with waveform keys.".into(),
        );
    }
    let parent = path.parent().ok_or("Invalid audio settings location.")?;
    fs::create_dir_all(parent).map_err(|e| format!("Cannot create settings folder: {e}"))?;
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Cannot inspect audio settings: {error}")),
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("Audio settings are not a regular file.".into());
        }
        Ok(_) => {}
    }
    let temporary = parent.join(format!(".audio-settings-{}.tmp", Uuid::new_v4()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| format!("Cannot create temporary settings: {e}"))?;
        let data = serde_json::to_vec_pretty(settings)
            .map_err(|e| format!("Cannot encode settings: {e}"))?;
        file.write_all(&data)
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("Cannot write audio settings: {e}"))?;
        fs::rename(&temporary, path).map_err(|e| format!("Cannot save audio settings: {e}"))
    })();
    if result.is_err() && temporary.exists() {
        if let Err(error) = fs::remove_file(&temporary) {
            return Err(format!(
                "{}; cannot remove temporary settings {}: {error}",
                result.unwrap_err(),
                temporary.display()
            ));
        }
    }
    result
}

fn settings_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|path| path.join("audio.json"))
        .map_err(|e| format!("Cannot find settings folder: {e}"))
}

#[tauri::command]
pub fn get_audio_settings(app: tauri::AppHandle) -> Result<DeviceSettings, String> {
    load(&settings_path(&app)?)
}

#[tauri::command]
pub fn set_input_gain(
    app: tauri::AppHandle,
    gain: State<'_, InputGain>,
    gain_db: f32,
) -> Result<(), String> {
    validate_gain(gain_db)?;
    let path = settings_path(&app)?;
    let mut settings = load(&path)?;
    settings.input_gain_db = gain_db;
    save(&path, &settings)?;
    gain.set_db(gain_db)
}

pub fn apply_saved_gain(gain: &InputGain, settings: &DeviceSettings) -> Result<(), String> {
    gain.set_db(settings.input_gain_db)
}

#[tauri::command]
pub fn set_audio_settings(app: tauri::AppHandle, settings: DeviceSettings) -> Result<(), String> {
    let devices = list_audio_devices()?;
    if let Some(id) = &settings.input {
        if !devices.inputs.iter().any(|device| &device.id == id) {
            return Err("The selected input device is unavailable.".into());
        }
    }
    if let Some(id) = &settings.output {
        if !devices.outputs.iter().any(|device| &device.id == id) {
            return Err("The selected playback device is unavailable.".into());
        }
    }
    save(&settings_path(&app)?, &settings)
}

pub fn input_device(settings: &DeviceSettings) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    if let Some(id) = &settings.input {
        let id = id
            .parse::<cpal::DeviceId>()
            .map_err(|e| format!("Invalid saved input device: {e}"))?;
        let device = host
            .device_by_id(&id)
            .ok_or("The selected input device is unavailable. Choose a replacement.")?;
        if !device.supports_input() {
            return Err("The selected device no longer supports input.".into());
        }
        Ok(device)
    } else {
        host.default_input_device()
            .ok_or("No default input device is available.".into())
    }
}

pub fn output_device(settings: &DeviceSettings) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    if let Some(id) = &settings.output {
        let id = id
            .parse::<cpal::DeviceId>()
            .map_err(|e| format!("Invalid saved playback device: {e}"))?;
        let device = host
            .device_by_id(&id)
            .ok_or("The selected playback device is unavailable. Choose a replacement.")?;
        if !device.supports_output() {
            return Err("The selected device no longer supports playback.".into());
        }
        Ok(device)
    } else {
        host.default_output_device()
            .ok_or("No default playback device is available.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_settings_round_trip_and_missing_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings/audio.json");
        let initial = load(&path).unwrap();
        assert!(initial.input.is_none());
        assert!(initial.output.is_none());
        let saved = DeviceSettings {
            input: Some("coreaudio:input".into()),
            output: Some("coreaudio:output".into()),
            shortcuts: Shortcuts::default(),
            input_gain_db: 6.0,
            shortcuts_version: 1,
        };
        save(&path, &saved).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.input, saved.input);
        assert_eq!(loaded.output, saved.output);
        assert_eq!(loaded.input_gain_db, 6.0);
    }

    #[test]
    fn input_gain_is_bounded_and_defaults_for_existing_settings() {
        let settings: DeviceSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.input_gain_db, 0.0);
        let gain = InputGain::default();
        gain.set_db(6.0).unwrap();
        assert!((gain.linear() - 10_f32.powf(6.0 / 20.0)).abs() < 0.0001);
        assert!(gain.set_db(25.0).is_err());
        assert!(gain.set_db(f32::NAN).is_err());
    }

    #[test]
    fn existing_shortcuts_are_reset_once_and_other_settings_are_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("audio.json");
        fs::write(
            &path,
            r#"{"input":"test-input","input_gain_db":6,"shortcuts":{"retake":"Ctrl+R","accept_another":"T","accept_next":"N"}}"#,
        )
        .unwrap();
        let mut settings = load(&path).unwrap();
        assert_eq!(settings.input.as_deref(), Some("test-input"));
        assert_eq!(settings.input_gain_db, 6.0);
        assert_eq!(settings.shortcuts.retake, "Backspace");
        assert_eq!(settings.shortcuts.accept_next, "Space");
        assert_eq!(settings.shortcuts.audition, "Enter");
        assert_eq!(settings.shortcuts.previous_cue, "ArrowUp");
        assert_eq!(settings.shortcuts.next_cue, "ArrowDown");
        assert_eq!(settings.shortcuts.discard, "Escape");
        assert_eq!(settings.shortcuts.accept_stop, "S");
        settings.shortcuts.discard = "Ctrl+D".into();
        save(&path, &settings).unwrap();
        assert_eq!(load(&path).unwrap().shortcuts.discard, "Ctrl+D");
        assert_eq!(load(&path).unwrap().shortcuts_version, 1);
    }

    #[test]
    fn discard_shortcut_must_be_nonempty_and_distinct() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("audio.json");
        for value in [
            "",
            "Backspace",
            "T",
            "Space",
            "S",
            "Enter",
            "ArrowUp",
            "ArrowDown",
            "ArrowLeft",
            "Meta+ArrowRight",
            "Shift+ArrowLeft",
            "Shift+ArrowRight",
            "Meta+Shift+ArrowLeft",
            "Meta+Shift+ArrowRight",
        ] {
            let mut settings = DeviceSettings::default();
            settings.shortcuts.discard = value.into();
            assert!(save(&path, &settings).unwrap_err().contains("distinct"));
        }
    }

    #[test]
    fn new_shortcuts_can_be_customized_and_must_be_distinct() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("audio.json");
        let mut settings = DeviceSettings::default();
        settings.shortcuts.audition = "Ctrl+P".into();
        settings.shortcuts.previous_cue = "P".into();
        settings.shortcuts.next_cue = "N".into();
        save(&path, &settings).unwrap();
        let saved = load(&path).unwrap();
        assert_eq!(saved.shortcuts.audition, "Ctrl+P");
        assert_eq!(saved.shortcuts.previous_cue, "P");
        assert_eq!(saved.shortcuts.next_cue, "N");
        for value in [
            "",
            "Backspace",
            "T",
            "Space",
            "Escape",
            "P",
            "N",
            "Meta+ArrowLeft",
        ] {
            settings.shortcuts.audition = value.into();
            assert!(save(&path, &settings).is_err());
        }
    }
}
