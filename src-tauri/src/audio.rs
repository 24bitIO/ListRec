use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
    calculate_cutoff,
};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditPoints {
    pub start: u64,
    pub fade_in_end: u64,
    pub fade_out_start: u64,
    pub end: u64,
}

impl EditPoints {
    pub fn validate(self, frames: u64) -> Result<(), String> {
        if self.start >= self.end
            || self.start > self.fade_in_end
            || self.fade_in_end > self.fade_out_start
            || self.fade_out_start > self.end
            || self.end > frames
        {
            return Err("Invalid trim or fade points.".into());
        }
        Ok(())
    }

    fn gain(self, frame: u64) -> f32 {
        if frame < self.fade_in_end {
            let length = self.fade_in_end - self.start;
            (frame - self.start) as f32 / length as f32
        } else if frame >= self.fade_out_start {
            let length = self.end - self.fade_out_start;
            (self.end - 1 - frame) as f32 / length as f32
        } else {
            1.0
        }
    }
}

#[derive(Debug, Serialize)]
pub struct WaveformPoint {
    pub min: f32,
    pub max: f32,
}

#[derive(Debug, Serialize)]
pub struct Analysis {
    pub sample_rate: u32,
    pub frames: u64,
    pub waveform: Vec<WaveformPoint>,
    pub suggested: Option<EditPoints>,
    pub peak: f32,
    pub clipped: bool,
    pub excluded_activity: bool,
}

#[derive(Debug, Serialize)]
pub struct WavIdentity<'a> {
    pub project_id: Uuid,
    pub list_id: Uuid,
    pub cue_id: &'a str,
    pub take_id: Uuid,
}

#[derive(Debug, Deserialize)]
pub struct SavedWavIdentity {
    pub project_id: Uuid,
    pub list_id: Uuid,
    pub cue_id: String,
    pub take_id: Uuid,
}

pub fn read_identity(path: &Path) -> Result<Option<SavedWavIdentity>, String> {
    let mut file = File::open(path).map_err(|e| format!("Cannot read export: {e}"))?;
    let length = file
        .metadata()
        .map_err(|e| format!("Cannot inspect export: {e}"))?
        .len();
    if length < 12 {
        return Ok(None);
    }
    let mut header = [0_u8; 12];
    file.read_exact(&mut header)
        .map_err(|e| format!("Cannot read export header: {e}"))?;
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return Ok(None);
    }
    let riff_end = u64::from(u32::from_le_bytes(header[4..8].try_into().unwrap())) + 8;
    if riff_end > length || riff_end < 12 {
        return Ok(None);
    }
    let mut offset = 12_u64;
    while offset + 8 <= riff_end {
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| format!("Cannot seek export: {e}"))?;
        let mut chunk = [0_u8; 8];
        file.read_exact(&mut chunk)
            .map_err(|e| format!("Cannot read export chunk: {e}"))?;
        let size = u64::from(u32::from_le_bytes(chunk[4..].try_into().unwrap()));
        let data = offset + 8;
        if data + size > riff_end {
            return Ok(None);
        }
        if &chunk[..4] == b"LIST" && size >= 4 {
            let mut list_type = [0_u8; 4];
            file.read_exact(&mut list_type)
                .map_err(|e| format!("Cannot read export metadata: {e}"))?;
            if &list_type == b"INFO" {
                let mut pos = data + 4;
                while pos + 8 <= data + size {
                    file.seek(SeekFrom::Start(pos))
                        .map_err(|e| format!("Cannot seek export metadata: {e}"))?;
                    let mut info = [0_u8; 8];
                    file.read_exact(&mut info)
                        .map_err(|e| format!("Cannot read export metadata: {e}"))?;
                    let info_size = u64::from(u32::from_le_bytes(info[4..].try_into().unwrap()));
                    if pos + 8 + info_size > data + size {
                        return Ok(None);
                    }
                    if &info[..4] == b"ICMT" && info_size <= 1024 * 1024 {
                        let mut content = vec![0; info_size as usize];
                        file.read_exact(&mut content)
                            .map_err(|e| format!("Cannot read export identity: {e}"))?;
                        while content.last() == Some(&0) {
                            content.pop();
                        }
                        if let Ok(identity) = serde_json::from_slice(&content) {
                            return Ok(Some(identity));
                        }
                    }
                    pos += 8 + info_size + info_size % 2;
                }
            }
        }
        offset = data + size + size % 2;
    }
    Ok(None)
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Playwrite,
    HighQuality,
}

impl ExportFormat {
    fn spec(self) -> WavSpec {
        let (sample_rate, bits_per_sample) = match self {
            Self::Playwrite => (16_000, 16),
            Self::HighQuality => (48_000, 24),
        };
        WavSpec {
            channels: 1,
            sample_rate,
            bits_per_sample,
            sample_format: SampleFormat::Int,
        }
    }
}

fn open_source(path: &Path) -> Result<WavReader<BufReader<File>>, String> {
    let reader = WavReader::open(path).map_err(|e| format!("Cannot open WAV: {e}"))?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.sample_rate == 0 {
        return Err("Source WAV must be mono and have a valid sample rate.".into());
    }
    match (spec.sample_format, spec.bits_per_sample) {
        (SampleFormat::Int, 1..=32) | (SampleFormat::Float, 32) => Ok(reader),
        _ => Err("Unsupported source WAV sample format.".into()),
    }
}

type Samples<'a> = Box<dyn Iterator<Item = Result<f32, String>> + 'a>;

fn samples(reader: &mut WavReader<BufReader<File>>) -> Samples<'_> {
    let spec = reader.spec();
    match spec.sample_format {
        SampleFormat::Float => Box::new(reader.samples::<f32>().map(|result| {
            let sample = result.map_err(|e| format!("Cannot read WAV sample: {e}"))?;
            if !sample.is_finite() {
                return Err("WAV contains a non-finite sample.".into());
            }
            Ok(sample)
        })),
        SampleFormat::Int if spec.bits_per_sample <= 16 => {
            let divisor = (1_u64 << (spec.bits_per_sample - 1)) as f32;
            Box::new(reader.samples::<i16>().map(move |result| {
                result
                    .map(|s| s as f32 / divisor)
                    .map_err(|e| e.to_string())
            }))
        }
        SampleFormat::Int => {
            let divisor = (1_u64 << (spec.bits_per_sample - 1)) as f32;
            Box::new(reader.samples::<i32>().map(move |result| {
                result
                    .map(|s| s as f32 / divisor)
                    .map_err(|e| e.to_string())
            }))
        }
    }
}

pub fn analyse(path: &Path, threshold_db: f32, points: usize) -> Result<Analysis, String> {
    analyse_with_guards(path, threshold_db, points, 0, 0)
}

pub fn analyse_with_guards(
    path: &Path,
    threshold_db: f32,
    points: usize,
    start_guard_ms: u32,
    end_guard_ms: u32,
) -> Result<Analysis, String> {
    if !threshold_db.is_finite() || !(-100.0..=0.0).contains(&threshold_db) {
        return Err("Silence threshold must be between -100 and 0 dBFS.".into());
    }
    if points == 0 || points > 16_384 {
        return Err("Waveform point count must be between 1 and 16384.".into());
    }
    let mut reader = open_source(path)?;
    let sample_rate = reader.spec().sample_rate;
    let frames = u64::from(reader.duration());
    if frames == 0 {
        return Err("The recording is empty.".into());
    }
    let bin_size = frames.div_ceil(points as u64);
    let window_size = (u64::from(sample_rate) / 100).max(1);
    let guard_start = (u64::from(sample_rate) * u64::from(start_guard_ms) / 1000).min(frames);
    let guard_end = frames.saturating_sub(u64::from(sample_rate) * u64::from(end_guard_ms) / 1000);
    let threshold = 10_f64.powf(f64::from(threshold_db) / 20.0);
    let mut waveform = Vec::new();
    let mut bin_min = f32::INFINITY;
    let mut bin_max = f32::NEG_INFINITY;
    let mut peak = 0_f32;
    let mut energy = 0_f64;
    let mut included_count = 0_u64;
    let mut excluded_energy = 0_f64;
    let mut excluded_count = 0_u64;
    let mut excluded_activity = false;
    let mut window_count = 0_u64;
    let mut window_start = 0_u64;
    let mut speech_start = None;
    let mut speech_end = 0_u64;
    let mut count = 0_u64;
    for sample in samples(&mut reader) {
        let sample = sample?;
        bin_min = bin_min.min(sample);
        bin_max = bin_max.max(sample);
        peak = peak.max(sample.abs());
        let sample_energy = f64::from(sample) * f64::from(sample);
        if count >= guard_start && count < guard_end {
            energy += sample_energy;
            included_count += 1;
        } else {
            excluded_energy += sample_energy;
            excluded_count += 1;
        }
        window_count += 1;
        count += 1;
        if count % bin_size == 0 || count == frames {
            waveform.push(WaveformPoint {
                min: bin_min,
                max: bin_max,
            });
            bin_min = f32::INFINITY;
            bin_max = f32::NEG_INFINITY;
        }
        if window_count == window_size || count == frames {
            if included_count > 0 && (energy / included_count as f64).sqrt() >= threshold {
                speech_start.get_or_insert(window_start.max(guard_start));
                speech_end = count.min(guard_end);
            }
            if excluded_count > 0 && (excluded_energy / excluded_count as f64).sqrt() >= threshold {
                excluded_activity = true;
            }
            window_start = count;
            window_count = 0;
            energy = 0.0;
            included_count = 0;
            excluded_energy = 0.0;
            excluded_count = 0;
        }
    }
    if count != frames {
        return Err("WAV data is incomplete.".into());
    }
    let padding = u64::from(sample_rate) * 80 / 1000;
    let fade = u64::from(sample_rate) * 30 / 1000;
    let suggested = speech_start.map(|speech_start| {
        let start = speech_start.saturating_sub(padding).max(guard_start);
        let end = (speech_end + padding).min(guard_end);
        EditPoints {
            start,
            fade_in_end: (start + fade).min(speech_start),
            fade_out_start: end.saturating_sub(fade).max(speech_end),
            end,
        }
    });
    Ok(Analysis {
        sample_rate,
        frames,
        waveform,
        suggested,
        peak,
        clipped: peak >= 0.999,
        excluded_activity,
    })
}

fn write_sample<W: Write + Seek>(
    writer: &mut WavWriter<W>,
    sample: f32,
    bits: u16,
) -> Result<(), String> {
    let sample = sample.clamp(-1.0, 1.0);
    if bits == 16 {
        let value = (sample * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
        writer.write_sample(value)
    } else {
        let value = (sample * 8_388_608.0)
            .round()
            .clamp(-8_388_608.0, 8_388_607.0) as i32;
        writer.write_sample(value)
    }
    .map_err(|e| format!("Cannot write WAV sample: {e}"))
}

pub fn render<W: Write + Seek>(
    source: &Path,
    output: W,
    edit: EditPoints,
    format: ExportFormat,
) -> Result<(), String> {
    render_with_spec(source, output, edit, format.spec())
}

pub fn render_preview<W: Write + Seek>(
    source: &Path,
    output: W,
    edit: EditPoints,
    sample_rate: u32,
) -> Result<(), String> {
    if sample_rate == 0 {
        return Err("Invalid playback sample rate.".into());
    }
    render_with_spec(
        source,
        output,
        edit,
        WavSpec {
            channels: 1,
            sample_rate,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        },
    )
}

fn render_with_spec<W: Write + Seek>(
    source: &Path,
    output: W,
    edit: EditPoints,
    spec: WavSpec,
) -> Result<(), String> {
    let mut reader = open_source(source)?;
    let input_rate = reader.spec().sample_rate;
    edit.validate(u64::from(reader.duration()))?;
    reader
        .seek(edit.start as u32)
        .map_err(|e| format!("Cannot seek source WAV: {e}"))?;
    let mut writer = WavWriter::new(output, spec).map_err(|e| format!("Cannot create WAV: {e}"))?;
    let frame_count = edit.end - edit.start;
    let mut source_samples = samples(&mut reader);

    if input_rate == spec.sample_rate {
        for frame in edit.start..edit.end {
            let value = source_samples.next().ok_or("Source WAV ended early.")??;
            write_sample(&mut writer, value * edit.gain(frame), spec.bits_per_sample)?;
        }
    } else {
        let ratio = f64::from(spec.sample_rate) / f64::from(input_rate);
        let window = WindowFunction::Blackman2;
        let params = SincInterpolationParameters {
            sinc_len: 128,
            f_cutoff: calculate_cutoff(128, window),
            interpolation: SincInterpolationType::Quadratic,
            oversampling_factor: 256,
            window,
        };
        let mut resampler = SincFixedIn::<f32>::new(ratio, 1.0, params, 1024, 1)
            .map_err(|e| format!("Cannot configure audio resampler: {e}"))?;
        let expected = ((u128::from(frame_count) * u128::from(spec.sample_rate)
            + u128::from(input_rate) / 2)
            / u128::from(input_rate))
        .max(1) as u64;
        let mut written = 0_u64;
        let mut consumed = 0_u64;
        while written < expected {
            let remaining = frame_count - consumed;
            let take = remaining.min(resampler.input_frames_next() as u64) as usize;
            let mut input = Vec::with_capacity(take);
            for _ in 0..take {
                let frame = edit.start + consumed;
                let value = source_samples.next().ok_or("Source WAV ended early.")??;
                input.push(value * edit.gain(frame));
                consumed += 1;
            }
            let output = if take == 0 {
                resampler.process_partial::<Vec<f32>>(None, None)
            } else if take == resampler.input_frames_next() {
                resampler.process(&[input], None)
            } else {
                resampler.process_partial(Some(&[input]), None)
            }
            .map_err(|e| format!("Audio resampling failed: {e}"))?;
            let channel = &output[0];
            for sample in channel {
                if written == expected {
                    break;
                }
                write_sample(&mut writer, *sample, spec.bits_per_sample)?;
                written += 1;
            }
        }
    }
    writer
        .finalize()
        .map_err(|e| format!("Cannot finalize WAV: {e}"))
}

pub fn render_to_file(
    source: &Path,
    output: File,
    edit: EditPoints,
    format: ExportFormat,
) -> Result<(), String> {
    render(source, BufWriter::new(output), edit, format)
}

pub fn raw_to_source_wav(raw: &Path, destination: File, sample_rate: u32) -> Result<u64, String> {
    if sample_rate == 0 {
        return Err("Invalid recording sample rate.".into());
    }
    let file = File::open(raw).map_err(|e| format!("Cannot open staged audio: {e}"))?;
    let length = file
        .metadata()
        .map_err(|e| format!("Cannot inspect staged audio: {e}"))?
        .len();
    if length == 0 || length % 4 != 0 || length > u64::from(u32::MAX) - 1024 {
        return Err("Staged audio is empty, incomplete, or too large for a WAV file.".into());
    }
    let spec = WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut reader = BufReader::new(file);
    let mut writer = WavWriter::new(BufWriter::new(destination), spec)
        .map_err(|e| format!("Cannot create source WAV: {e}"))?;
    let mut bytes = [0_u8; 4];
    for _ in 0..length / 4 {
        reader
            .read_exact(&mut bytes)
            .map_err(|e| format!("Cannot read staged audio: {e}"))?;
        let value = f32::from_le_bytes(bytes);
        if !value.is_finite() {
            return Err("Staged audio contains an invalid sample.".into());
        }
        writer
            .write_sample(value)
            .map_err(|e| format!("Cannot write source WAV: {e}"))?;
    }
    writer
        .finalize()
        .map_err(|e| format!("Cannot finalize source WAV: {e}"))?;
    Ok(length / 4)
}

pub fn append_identity(path: &Path, identity: &WavIdentity<'_>) -> Result<(), String> {
    let content =
        serde_json::to_vec(identity).map_err(|e| format!("Cannot encode WAV identity: {e}"))?;
    let text_len = content
        .len()
        .checked_add(1)
        .ok_or("WAV identity is too large.")?;
    let chunk_size = u32::try_from(text_len).map_err(|_| "WAV identity is too large.")?;
    let padding = text_len % 2;
    let list_size = 4_u64 + 8 + text_len as u64 + padding as u64;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| format!("Cannot open WAV metadata: {e}"))?;
    let original_len = file
        .metadata()
        .map_err(|e| format!("Cannot inspect WAV metadata: {e}"))?
        .len();
    let total_len = original_len
        .checked_add(8 + list_size)
        .ok_or("WAV is too large.")?;
    let riff_size = u32::try_from(total_len.checked_sub(8).ok_or("Invalid WAV length.")?)
        .map_err(|_| "WAV is too large for RIFF metadata.")?;
    let list_size = u32::try_from(list_size).map_err(|_| "WAV metadata is too large.")?;
    let mut header = [0_u8; 12];
    file.read_exact(&mut header)
        .map_err(|e| format!("Cannot read WAV header: {e}"))?;
    if &header[0..4] != b"RIFF" || &header[8..12] != b"WAVE" {
        return Err("Cannot add metadata to a non-RIFF WAV.".into());
    }
    file.seek(SeekFrom::End(0))
        .map_err(|e| format!("Cannot seek WAV: {e}"))?;
    file.write_all(b"LIST")
        .and_then(|_| file.write_all(&list_size.to_le_bytes()))
        .and_then(|_| file.write_all(b"INFOICMT"))
        .and_then(|_| file.write_all(&chunk_size.to_le_bytes()))
        .and_then(|_| file.write_all(&content))
        .and_then(|_| file.write_all(&[0]))
        .map_err(|e| format!("Cannot write WAV metadata: {e}"))?;
    if padding != 0 {
        file.write_all(&[0])
            .map_err(|e| format!("Cannot pad WAV metadata: {e}"))?;
    }
    file.seek(SeekFrom::Start(4))
        .and_then(|_| file.write_all(&riff_size.to_le_bytes()))
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("Cannot finalize WAV metadata: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;

    fn source(path: &Path, rate: u32, values: &[f32]) {
        let mut writer = WavWriter::create(
            path,
            WavSpec {
                channels: 1,
                sample_rate: rate,
                bits_per_sample: 32,
                sample_format: SampleFormat::Float,
            },
        )
        .unwrap();
        for value in values {
            writer.write_sample(*value).unwrap();
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn detection_preserves_handles_and_internal_silence() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("source.wav");
        let mut values = vec![0.0; 16_000];
        values[4_000..6_000].fill(0.5);
        values[8_000..10_000].fill(0.5);
        source(&path, 16_000, &values);
        let analysis = analyse(&path, -35.0, 100).unwrap();
        let edit = analysis.suggested.unwrap();
        assert!(edit.start < 4_000);
        assert!(edit.end > 10_000);
        assert!(edit.fade_in_end <= 4_000);
        assert!(edit.fade_out_start >= 10_000);
        assert_eq!(edit.fade_in_end - edit.start, 480);
        assert_eq!(edit.end - edit.fade_out_start, 480);
        assert_eq!(analysis.frames, values.len() as u64);
        assert_eq!(analysis.waveform.len(), 100);
        assert_eq!(hound::WavReader::open(path).unwrap().duration(), 16_000);
    }

    #[test]
    fn default_fades_do_not_extend_into_detected_speech() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("speech.wav");
        let mut values = vec![0.0; 16_000];
        values[..8_000].fill(0.5);
        source(&path, 16_000, &values);
        let edit = analyse(&path, -35.0, 100).unwrap().suggested.unwrap();
        assert_eq!(edit.start, 0);
        assert_eq!(edit.fade_in_end, 0);
        assert_eq!(edit.end - edit.fade_out_start, 480);
    }

    #[test]
    fn silence_has_no_suggested_edit() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("silence.wav");
        source(&path, 16_000, &[0.0; 1600]);
        assert!(analyse(&path, -40.0, 10).unwrap().suggested.is_none());
    }

    #[test]
    fn keyboard_guards_exclude_boundary_clicks_without_removing_source() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("clicks.wav");
        for rate in [16_000, 48_000] {
            let mut values = vec![0.0; rate as usize];
            values[..rate as usize / 100].fill(0.8);
            values[rate as usize - rate as usize / 100..].fill(0.8);
            values[rate as usize / 3..rate as usize / 2].fill(0.3);
            source(&path, rate, &values);
            let full = analyse(&path, -40.0, 100).unwrap().suggested.unwrap();
            assert_eq!(full.start, 0);
            assert_eq!(full.end, u64::from(rate));
            let guarded = analyse_with_guards(&path, -40.0, 100, 200, 150).unwrap();
            let edit = guarded.suggested.unwrap();
            assert!(guarded.excluded_activity);
            assert!(edit.start >= u64::from(rate) * 200 / 1000);
            assert!(edit.start < u64::from(rate) / 3);
            assert!(edit.end > u64::from(rate) / 2);
            assert!(edit.end <= u64::from(rate) * 850 / 1000);
            assert_eq!(WavReader::open(&path).unwrap().duration(), rate);
        }
    }

    #[test]
    fn keyboard_clicks_alone_and_overlapping_guards_do_not_accept_silence() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("click.wav");
        let mut values = vec![0.0; 16_000];
        values[..160].fill(0.8);
        values[15_840..].fill(0.8);
        source(&path, 16_000, &values);
        let analysis = analyse_with_guards(&path, -40.0, 100, 200, 150).unwrap();
        assert!(analysis.suggested.is_none());
        assert!(analysis.excluded_activity);
        source(&path, 16_000, &[0.5; 1600]);
        let analysis = analyse_with_guards(&path, -40.0, 100, 200, 150).unwrap();
        assert!(analysis.suggested.is_none());
        assert!(analysis.excluded_activity);
    }

    #[test]
    fn renders_trimmed_fades_in_both_export_formats() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("source.wav");
        source(&path, 48_000, &vec![0.5; 48_000]);
        let edit = EditPoints {
            start: 4_800,
            fade_in_end: 5_280,
            fade_out_start: 42_720,
            end: 43_200,
        };
        for (format, rate, bits) in [
            (ExportFormat::Playwrite, 16_000, 16),
            (ExportFormat::HighQuality, 48_000, 24),
        ] {
            let output = temp.path().join(format!("{rate}.wav"));
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)
                .unwrap();
            render_to_file(&path, file, edit, format).unwrap();
            let mut reader = WavReader::open(output).unwrap();
            assert_eq!(reader.spec().sample_rate, rate);
            assert_eq!(reader.spec().bits_per_sample, bits);
            assert_eq!(reader.spec().channels, 1);
            assert_eq!(reader.duration(), rate * 4 / 5);
            let first = reader.samples::<i32>().next().unwrap().unwrap();
            assert!(first.abs() < 256, "rate {rate}: {first}");
        }
        assert_eq!(hound::WavReader::open(path).unwrap().duration(), 48_000);
    }

    #[test]
    fn rejects_invalid_boundaries() {
        let edit = EditPoints {
            start: 2,
            fade_in_end: 8,
            fade_out_start: 5,
            end: 10,
        };
        assert!(edit.validate(20).is_err());
    }

    #[test]
    fn resampling_preserves_timing_and_short_takes() {
        let temp = tempfile::tempdir().unwrap();
        for length in [1, 10, 1024, 1025, 6000] {
            let mut values = vec![0.0; length];
            values[length / 2] = 0.9;
            let path = temp.path().join(format!("source-{length}.wav"));
            source(&path, 48_000, &values);
            let output = temp.path().join(format!("out-{length}.wav"));
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)
                .unwrap();
            let edit = EditPoints {
                start: 0,
                fade_in_end: 0,
                fade_out_start: length as u64,
                end: length as u64,
            };
            render_to_file(&path, file, edit, ExportFormat::Playwrite).unwrap();
            let mut reader = WavReader::open(output).unwrap();
            assert_eq!(reader.duration(), ((length as u32 + 1) / 3).max(1));
            if length == 6000 {
                let samples: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>().unwrap();
                let peak = samples
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, value)| value.abs())
                    .unwrap()
                    .0;
                assert!(peak.abs_diff(1000) <= 1, "peak at {peak}");
            }
        }
    }

    #[test]
    fn source_wav_keeps_samples_and_embeds_cue_identity() {
        let temp = tempfile::tempdir().unwrap();
        let raw = temp.path().join("source.raw");
        let mut file = File::create(&raw).unwrap();
        for sample in [0.0_f32, 0.25, -0.5] {
            file.write_all(&sample.to_le_bytes()).unwrap();
        }
        drop(file);
        let path = temp.path().join("source.wav");
        let output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        assert_eq!(raw_to_source_wav(&raw, output, 48_000).unwrap(), 3);
        let identity = WavIdentity {
            project_id: Uuid::new_v4(),
            list_id: Uuid::new_v4(),
            cue_id: "cue-1",
            take_id: Uuid::new_v4(),
        };
        append_identity(&path, &identity).unwrap();
        let data = std::fs::read(&path).unwrap();
        assert_eq!(
            u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize,
            data.len() - 8
        );
        assert!(data.windows(4).any(|window| window == b"ICMT"));
        assert!(data.windows(5).any(|window| window == b"cue-1"));
        let mut reader = WavReader::open(path).unwrap();
        assert_eq!(
            reader
                .samples::<f32>()
                .collect::<Result<Vec<_>, _>>()
                .unwrap(),
            [0.0, 0.25, -0.5]
        );
    }
}
