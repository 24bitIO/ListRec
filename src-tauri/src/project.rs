use crate::audio::{self, EditPoints, WavIdentity};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use uuid::Uuid;

const PROJECT_FILE: &str = "list-rec.json";
static PROJECT_LOCK: Mutex<()> = Mutex::new(());

fn lock_project() -> Result<MutexGuard<'static, ()>, String> {
    PROJECT_LOCK
        .lock()
        .map_err(|_| "Project state lock is poisoned.".into())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mapping {
    pub prompt: Option<usize>,
    pub id: Option<usize>,
    pub subfolder: Option<usize>,
    pub filename: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CueList {
    pub id: Uuid,
    pub filename: String,
    pub has_headers: bool,
    pub mapping: Mapping,
    #[serde(default)]
    pub generated_ids: bool,
    #[serde(default)]
    pub generated_id_header: Option<String>,
    #[serde(default)]
    pub mapped_headers: Option<Vec<String>>,
    #[serde(default)]
    pub cues: BTreeMap<String, CueState>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub id: Uuid,
    pub name: String,
    pub lists: Vec<CueList>,
    #[serde(default)]
    pub suffix: TakeSuffix,
    #[serde(default = "default_threshold")]
    pub silence_threshold_db: f32,
}

fn default_threshold() -> f32 {
    -40.0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TakeSuffix {
    pub prefix: String,
    pub width: usize,
    pub start: u32,
}

impl Default for TakeSuffix {
    fn default() -> Self {
        Self {
            prefix: "-T".into(),
            width: 2,
            start: 1,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CueOverrides {
    pub prompt: Option<String>,
    pub subfolder: Option<String>,
    pub filename: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Take {
    pub id: Uuid,
    pub index: u32,
    pub path: String,
    pub sample_rate: u32,
    pub frames: u64,
    pub edit: EditPoints,
    #[serde(default)]
    pub keyboard_activity_excluded: bool,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub warnings_acknowledged: bool,
}

#[derive(Deserialize)]
pub struct WarningTarget {
    cue_id: String,
    take_id: Uuid,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CueState {
    pub overrides: CueOverrides,
    pub takes: Vec<Take>,
    pub selected_take: Option<Uuid>,
    pub next_index: u32,
    pub skipped: bool,
    pub pending: Vec<PendingTake>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PendingTake {
    pub id: Uuid,
    pub index: u32,
    pub path: String,
    pub sample_rate: u32,
    #[serde(default = "default_threshold")]
    pub threshold_db: f32,
    pub error: Option<String>,
    #[serde(default)]
    pub keyboard_start: bool,
    #[serde(default)]
    pub keyboard_end: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CaptureTarget {
    pub project_path: String,
    pub list_id: Uuid,
    pub cue_id: String,
    pub subfolder: String,
    pub filename: String,
    #[serde(default)]
    pub suffix: TakeSuffix,
    #[serde(default = "default_threshold")]
    pub threshold_db: f32,
}

#[derive(Debug, Serialize)]
pub struct Cue {
    pub id: String,
    pub prompt: String,
    pub subfolder: String,
    pub filename: String,
    pub state: CueState,
}

#[derive(Debug, Serialize)]
pub struct CueListData {
    pub cues: Vec<Cue>,
    pub orphaned: Vec<String>,
}

#[derive(Serialize)]
pub struct OpenProject {
    pub path: String,
    pub project: Project,
}

#[derive(Serialize)]
pub struct CsvPreview {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub row_count: usize,
}

fn message(context: &str, error: impl std::fmt::Display) -> String {
    format!("{context}: {error}")
}

fn single_name(name: &str) -> Result<(), String> {
    let path = Path::new(name);
    if name.trim().is_empty()
        || name != name.trim()
        || path.components().count() != 1
        || !matches!(path.components().next(), Some(Component::Normal(_)))
        || name.contains(['/', '\\', ':'])
    {
        return Err("Enter a single valid name without path separators.".into());
    }
    Ok(())
}

fn project_dir(path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err("Project path must be absolute.".into());
    }
    let metadata = fs::symlink_metadata(&path).map_err(|e| message("Cannot open project", e))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("Project must be a directory, not a symbolic link.".into());
    }
    Ok(path)
}

fn regular_file(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| message("Cannot inspect file", e))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("Not a regular file: {}", path.display()));
    }
    Ok(())
}

fn child_directory(root: &Path, name: &str) -> Result<PathBuf, String> {
    let path = root.join(name);
    let metadata =
        fs::symlink_metadata(&path).map_err(|e| message("Cannot inspect directory", e))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!("Not a regular directory: {}", path.display()));
    }
    Ok(path)
}

fn contains_case_insensitive(dir: &Path, name: &str) -> Result<bool, String> {
    for entry in fs::read_dir(dir).map_err(|e| message("Cannot read directory", e))? {
        let entry = entry.map_err(|e| message("Cannot read directory entry", e))?;
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(name)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn load(root: &Path) -> Result<Project, String> {
    let file = root.join(PROJECT_FILE);
    regular_file(&file)?;
    let bytes = fs::read(file).map_err(|e| message("Cannot read project", e))?;
    let project: Project =
        serde_json::from_slice(&bytes).map_err(|e| message("Invalid project file", e))?;
    if project.version != 1 {
        return Err(format!("Unsupported project version: {}", project.version));
    }
    Ok(project)
}

fn save(root: &Path, project: &Project) -> Result<(), String> {
    let target = root.join(PROJECT_FILE);
    if target.exists() {
        regular_file(&target)?;
    }
    let temporary = root.join(format!(".list-rec-{}.tmp", Uuid::new_v4()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| message("Cannot create project temporary file", e))?;
        let data =
            serde_json::to_vec_pretty(project).map_err(|e| message("Cannot encode project", e))?;
        file.write_all(&data)
            .and_then(|_| file.sync_all())
            .map_err(|e| message("Cannot write project", e))?;
        fs::rename(&temporary, &target).map_err(|e| message("Cannot save project", e))
    })();
    if result.is_err() && temporary.exists() {
        if let Err(error) = fs::remove_file(&temporary) {
            return Err(format!(
                "{}; could not remove temporary file {}: {error}",
                result.unwrap_err(),
                temporary.display()
            ));
        }
    }
    result
}

fn as_open(root: PathBuf, project: Project) -> Result<OpenProject, String> {
    let path = root
        .into_os_string()
        .into_string()
        .map_err(|_| "Project path is not valid UTF-8.".to_string())?;
    Ok(OpenProject { path, project })
}

#[tauri::command]
pub fn create_project(parent: String, name: String) -> Result<OpenProject, String> {
    let _guard = lock_project()?;
    single_name(&name)?;
    let parent = Path::new(&parent);
    if !parent.is_absolute() || !parent.is_dir() {
        return Err("Select an existing parent directory.".into());
    }
    let root = parent.join(&name);
    fs::create_dir(&root).map_err(|e| message("Cannot create project folder", e))?;
    let setup = (|| {
        fs::create_dir(root.join("CSV")).map_err(|e| message("Cannot create CSV folder", e))?;
        fs::create_dir(root.join("Recordings"))
            .map_err(|e| message("Cannot create Recordings folder", e))?;
        fs::create_dir(root.join("Exports"))
            .map_err(|e| message("Cannot create Exports folder", e))?;
        let project = Project {
            version: 1,
            id: Uuid::new_v4(),
            name,
            lists: Vec::new(),
            suffix: TakeSuffix::default(),
            silence_threshold_db: default_threshold(),
        };
        save(&root, &project)?;
        as_open(root.clone(), project)
    })();
    setup.map_err(|e| {
        format!(
            "{e}. The incomplete project folder remains at {}.",
            root.display()
        )
    })
}

#[tauri::command]
pub fn open_project(path: String) -> Result<OpenProject, String> {
    let root = project_dir(&path)?;
    child_directory(&root, "CSV")?;
    child_directory(&root, "Recordings")?;
    child_directory(&root, "Exports")?;
    let project = load(&root)?;
    as_open(root, project)
}

fn read_csv(path: &Path, has_headers: bool) -> Result<CsvPreview, String> {
    regular_file(path)?;
    let bytes = fs::read(path).map_err(|e| message("Cannot read CSV", e))?;
    parse_csv(&bytes, has_headers)
}

fn parse_csv(bytes: &[u8], has_headers: bool) -> Result<CsvPreview, String> {
    let text = std::str::from_utf8(&bytes).map_err(|e| message("CSV must be UTF-8", e))?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(false)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let mut records = reader.records();
    let first = records
        .next()
        .ok_or("CSV is empty.")?
        .map_err(|e| message("Invalid CSV", e))?;
    let columns = if has_headers {
        first
            .iter()
            .enumerate()
            .map(|(index, column)| {
                if column.is_empty() {
                    format!("Column {}", index + 1)
                } else {
                    column.to_string()
                }
            })
            .collect()
    } else {
        (1..=first.len())
            .map(|index| format!("Column {index}"))
            .collect()
    };
    let mut rows = Vec::new();
    let mut row_count = 0;
    if !has_headers {
        rows.push(first.iter().map(str::to_string).collect());
        row_count += 1;
    }
    for record in records {
        let record = record.map_err(|e| message("Invalid CSV", e))?;
        if rows.len() < 100 {
            rows.push(record.iter().map(str::to_string).collect());
        }
        row_count += 1;
    }
    Ok(CsvPreview {
        columns,
        rows,
        row_count,
    })
}

fn validate_ids(path: &Path, has_headers: bool, column: usize) -> Result<(), String> {
    regular_file(path)?;
    let bytes = fs::read(path).map_err(|e| message("Cannot read CSV", e))?;
    let text = std::str::from_utf8(&bytes).map_err(|e| message("CSV must be UTF-8", e))?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let mut ids = HashSet::new();
    for (index, record) in reader.records().enumerate() {
        let record = record.map_err(|e| message("Invalid CSV", e))?;
        if has_headers && index == 0 {
            continue;
        }
        let id = record
            .get(column)
            .ok_or("The mapped ID column no longer exists.")?
            .trim();
        if id.is_empty() {
            return Err(format!("Cue ID is empty in CSV record {}.", index + 1));
        }
        if !ids.insert(id.to_string()) {
            return Err(format!(
                "Duplicate cue ID in CSV record {}: {id}",
                index + 1
            ));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn preview_csv(path: String, has_headers: bool) -> Result<CsvPreview, String> {
    read_csv(Path::new(&path), has_headers)
}

#[tauri::command]
pub fn import_csv(
    project_path: String,
    source: String,
    has_headers: bool,
) -> Result<OpenProject, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    load(&root)?;
    let csv_dir = child_directory(&root, "CSV")?;
    let recordings = child_directory(&root, "Recordings")?;
    let exports = child_directory(&root, "Exports")?;
    let source = Path::new(&source);
    regular_file(source)?;
    let bytes = fs::read(source).map_err(|e| message("Cannot read CSV", e))?;
    parse_csv(&bytes, has_headers)?;
    let filename = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("CSV filename must be valid UTF-8.")?;
    single_name(filename)?;
    if !filename.to_ascii_lowercase().ends_with(".csv") {
        return Err("Choose a CSV file.".into());
    }
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or("Invalid CSV filename.")?;
    single_name(stem)?;
    if contains_case_insensitive(&csv_dir, filename)?
        || contains_case_insensitive(&exports, stem)?
        || contains_case_insensitive(&recordings, stem)?
    {
        return Err(
            "A CSV, recording folder or export folder with that name already exists.".into(),
        );
    }
    let destination = csv_dir.join(filename);
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)
        .map_err(|e| message("Cannot create CSV copy", e))?;
    output
        .write_all(&bytes)
        .and_then(|_| output.sync_all())
        .map_err(|e| {
            format!(
                "Cannot write CSV copy: {e}. A partial file may remain at {}.",
                destination.display()
            )
        })?;
    register_csv_inner(project_path, filename.to_string(), has_headers)
        .map_err(|e| format!("{e}. The CSV copy remains at {}.", destination.display()))
}

#[tauri::command]
pub fn preview_list(project_path: String, list_id: Uuid) -> Result<CsvPreview, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    single_name(&list.filename)?;
    let path = child_directory(&root, "CSV")?.join(&list.filename);
    if list.generated_ids {
        generate_ids(&path, list)?;
    }
    read_csv(&path, list.has_headers)
}

#[tauri::command]
pub fn discover_csv(project_path: String) -> Result<Vec<String>, String> {
    let root = project_dir(&project_path)?;
    let project = load(&root)?;
    let directory = child_directory(&root, "CSV")?;
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).map_err(|e| message("Cannot read CSV folder", e))? {
        let entry = entry.map_err(|e| message("Cannot read CSV folder entry", e))?;
        let filename = entry
            .file_name()
            .into_string()
            .map_err(|_| "A filename in the CSV folder is not valid UTF-8.")?;
        if !filename.to_ascii_lowercase().ends_with(".csv")
            || project
                .lists
                .iter()
                .any(|list| list.filename.eq_ignore_ascii_case(&filename))
        {
            continue;
        }
        single_name(&filename)?;
        regular_file(&entry.path())?;
        files.push(filename);
    }
    files.sort();
    Ok(files)
}

#[tauri::command]
pub fn register_csv(
    project_path: String,
    filename: String,
    has_headers: bool,
) -> Result<OpenProject, String> {
    let _guard = lock_project()?;
    register_csv_inner(project_path, filename, has_headers)
}

fn register_csv_inner(
    project_path: String,
    filename: String,
    has_headers: bool,
) -> Result<OpenProject, String> {
    single_name(&filename)?;
    if !filename.to_ascii_lowercase().ends_with(".csv") {
        return Err("Choose a CSV file.".into());
    }
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    if project
        .lists
        .iter()
        .any(|list| list.filename.eq_ignore_ascii_case(&filename))
    {
        return Err("This CSV is already in the project.".into());
    }
    let csv_dir = child_directory(&root, "CSV")?;
    let recordings = child_directory(&root, "Recordings")?;
    let exports = child_directory(&root, "Exports")?;
    read_csv(&csv_dir.join(&filename), has_headers)?;
    let stem = Path::new(&filename)
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or("Invalid CSV filename.")?;
    single_name(stem)?;
    if contains_case_insensitive(&recordings, stem)? || contains_case_insensitive(&exports, stem)? {
        return Err("A recording or export folder with that name already exists.".into());
    }
    fs::create_dir(recordings.join(stem))
        .map_err(|e| message("Cannot create recording folder", e))?;
    fs::create_dir(exports.join(stem)).map_err(|e| {
        format!("Cannot create export folder: {e}. The recording folder remains in the project.")
    })?;
    project.lists.push(CueList {
        id: Uuid::new_v4(),
        filename,
        has_headers,
        mapping: Mapping {
            prompt: None,
            id: None,
            subfolder: None,
            filename: None,
        },
        generated_ids: false,
        generated_id_header: None,
        mapped_headers: None,
        cues: BTreeMap::new(),
    });
    save(&root, &project).map_err(|e| {
        format!("{e}. The recording and export folders remain but the CSV is not registered.")
    })?;
    as_open(root, project)
}

#[tauri::command]
pub fn set_mapping(
    project_path: String,
    list_id: Uuid,
    mapping: Mapping,
) -> Result<OpenProject, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    single_name(&list.filename)?;
    let csv_path = child_directory(&root, "CSV")?.join(&list.filename);
    let preview = read_csv(&csv_path, list.has_headers)?;
    for index in [
        mapping.prompt,
        mapping.id,
        mapping.subfolder,
        mapping.filename,
    ]
    .into_iter()
    .flatten()
    {
        if index >= preview.columns.len() {
            return Err("A mapped column no longer exists in the CSV.".into());
        }
    }
    if let Some(column) = mapping.id {
        validate_ids(&csv_path, list.has_headers, column)?;
    }
    if list.mapping.id != mapping.id {
        if !list.cues.is_empty() {
            return Err("Cannot change cue ID mapping while this list has saved cue state.".into());
        }
        list.generated_ids = false;
        list.generated_id_header = None;
    }
    list.mapping = mapping;
    list.mapped_headers = list.has_headers.then_some(preview.columns);
    save(&root, &project)?;
    as_open(root, project)
}

fn replace_csv(path: &Path, original: &[u8], data: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("Invalid CSV location.")?;
    let temporary = parent.join(format!(".list-rec-{}.tmp", Uuid::new_v4()));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| message("Cannot create temporary CSV", e))?;
        file.write_all(data)
            .and_then(|_| file.sync_all())
            .map_err(|e| message("Cannot write temporary CSV", e))?;
        regular_file(path)?;
        let current = fs::read(path).map_err(|e| message("Cannot re-read CSV", e))?;
        if current != original {
            return Err("The CSV changed while cue IDs were being generated; retry.".into());
        }
        fs::rename(&temporary, path).map_err(|e| message("Cannot update CSV", e))
    })();
    if result.is_err() && temporary.exists() {
        if let Err(error) = fs::remove_file(&temporary) {
            return Err(format!(
                "{}; cannot remove temporary CSV {}: {error}",
                result.unwrap_err(),
                temporary.display()
            ));
        }
    }
    result
}

fn generate_ids(path: &Path, list: &mut CueList) -> Result<bool, String> {
    regular_file(path)?;
    let original = fs::read(path).map_err(|e| message("Cannot read CSV", e))?;
    let text = std::str::from_utf8(&original).map_err(|e| message("CSV must be UTF-8", e))?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let mut records = reader
        .records()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| message("Invalid CSV", e))?;
    if records.is_empty() || records[0].is_empty() {
        return Err("CSV is empty.".into());
    }
    let adding_column = !list.generated_ids;
    if adding_column && list.mapping.id.is_some() {
        return Err("Clear the mapped cue ID column before generating IDs.".into());
    }
    let id_column = if adding_column {
        records[0].len()
    } else {
        list.mapping
            .id
            .ok_or("Generated cue ID mapping is missing.")?
    };
    if list.generated_ids && list.has_headers {
        let actual = records[0]
            .get(id_column)
            .ok_or("The generated ID column is missing.")?;
        if Some(actual) != list.generated_id_header.as_deref() {
            return Err("The generated ID column changed; resolve the CSV mapping first.".into());
        }
    }
    let header = if adding_column && list.has_headers {
        let mut name = "list_rec_cue_id".to_string();
        let mut suffix = 2;
        while records[0].iter().any(|column| column == name) {
            name = format!("list_rec_cue_id_{suffix}");
            suffix += 1;
        }
        Some(name)
    } else {
        list.generated_id_header.clone()
    };
    let mut changed = adding_column;
    let mut seen = HashSet::new();
    for (index, record) in records.iter_mut().enumerate() {
        if adding_column {
            if record.len() != id_column {
                return Err(format!(
                    "CSV record {} has a different number of columns.",
                    index + 1
                ));
            }
            if list.has_headers && index == 0 {
                record.push_field(header.as_deref().ok_or("Missing ID header.")?);
            } else {
                record.push_field(&Uuid::new_v4().to_string());
            }
        } else {
            if record.len() == id_column && !(list.has_headers && index == 0) {
                record.push_field(&Uuid::new_v4().to_string());
                changed = true;
            } else if record.len() != id_column + 1 {
                return Err(format!(
                    "CSV record {} has an unexpected number of columns.",
                    index + 1
                ));
            }
            if !(list.has_headers && index == 0)
                && record
                    .get(id_column)
                    .ok_or("Generated cue ID is missing.")?
                    .trim()
                    .is_empty()
            {
                let mut replacement = csv::StringRecord::new();
                for (column, field) in record.iter().enumerate() {
                    if column == id_column {
                        replacement.push_field(&Uuid::new_v4().to_string());
                    } else {
                        replacement.push_field(field);
                    }
                }
                *record = replacement;
                changed = true;
            }
        }
        if !(list.has_headers && index == 0) {
            let id = record
                .get(id_column)
                .ok_or("Generated cue ID is missing.")?
                .trim();
            if !seen.insert(id.to_string()) {
                return Err(format!(
                    "Duplicate cue ID in CSV record {}: {id}",
                    index + 1
                ));
            }
        }
    }
    if changed {
        let mut writer = csv::WriterBuilder::new()
            .has_headers(false)
            .terminator(if original.windows(2).any(|window| window == b"\r\n") {
                csv::Terminator::CRLF
            } else {
                csv::Terminator::Any(b'\n')
            })
            .from_writer(Vec::new());
        for record in records {
            writer
                .write_record(&record)
                .map_err(|e| message("Cannot encode CSV", e))?;
        }
        let encoded = writer
            .into_inner()
            .map_err(|e| message("Cannot finish CSV", e))?;
        let mut data = Vec::with_capacity(encoded.len() + 3);
        if original.starts_with(&[0xef, 0xbb, 0xbf]) {
            data.extend_from_slice(&[0xef, 0xbb, 0xbf]);
        }
        data.extend_from_slice(&encoded);
        replace_csv(path, &original, &data)?;
    }
    list.mapping.id = Some(id_column);
    list.generated_ids = true;
    list.generated_id_header = header;
    Ok(changed)
}

#[tauri::command]
pub fn generate_cue_ids(project_path: String, list_id: Uuid) -> Result<OpenProject, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    single_name(&list.filename)?;
    let path = child_directory(&root, "CSV")?.join(&list.filename);
    generate_ids(&path, list)?;
    if list.has_headers {
        list.mapped_headers = Some(read_csv(&path, true)?.columns);
    }
    save(&root, &project)
        .map_err(|e| format!("{e}. The CSV may already contain generated IDs."))?;
    as_open(root, project)
}

fn cues_for_list(root: &Path, list: &mut CueList) -> Result<CueListData, String> {
    single_name(&list.filename)?;
    let path = child_directory(root, "CSV")?.join(&list.filename);
    if list.generated_ids {
        generate_ids(&path, list)?;
    }
    if list.has_headers {
        if let Some(expected) = &list.mapped_headers {
            if &read_csv(&path, true)?.columns != expected {
                return Err(
                    "CSV columns changed; review and save the mapping before recording.".into(),
                );
            }
        }
    }
    let id_column = list
        .mapping
        .id
        .ok_or("Map or generate a cue ID column first.")?;
    regular_file(&path)?;
    let bytes = fs::read(&path).map_err(|e| message("Cannot read CSV", e))?;
    let text = std::str::from_utf8(&bytes).map_err(|e| message("CSV must be UTF-8", e))?;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let mut seen = HashSet::new();
    let mut cues = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let record = record.map_err(|e| message("Invalid CSV", e))?;
        if list.has_headers && index == 0 {
            continue;
        }
        let value = |column: Option<usize>| -> Result<String, String> {
            match column {
                Some(column) => record.get(column).map(str::to_string).ok_or_else(|| {
                    format!("A mapped column is missing from CSV record {}.", index + 1)
                }),
                None => Ok(String::new()),
            }
        };
        let id = value(Some(id_column))?.trim().to_string();
        if id.is_empty() || !seen.insert(id.clone()) {
            return Err(format!(
                "Cue ID is empty or duplicated in CSV record {}.",
                index + 1
            ));
        }
        let state = list.cues.get(&id).cloned().unwrap_or_default();
        let prompt = state
            .overrides
            .prompt
            .clone()
            .unwrap_or(value(list.mapping.prompt)?);
        let subfolder = state
            .overrides
            .subfolder
            .clone()
            .unwrap_or(value(list.mapping.subfolder)?);
        let filename = state
            .overrides
            .filename
            .clone()
            .unwrap_or(value(list.mapping.filename)?);
        cues.push(Cue {
            id,
            prompt,
            subfolder,
            filename,
            state,
        });
    }
    let orphaned = list
        .cues
        .keys()
        .filter(|id| !seen.contains(*id))
        .cloned()
        .collect();
    Ok(CueListData { cues, orphaned })
}

#[tauri::command]
pub fn list_cues(project_path: String, list_id: Uuid) -> Result<CueListData, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    cues_for_list(&root, list)
}

#[tauri::command]
pub fn set_cue_overrides(
    project_path: String,
    list_id: Uuid,
    cue_id: String,
    overrides: CueOverrides,
) -> Result<CueListData, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    if !cues_for_list(&root, list)?
        .cues
        .iter()
        .any(|cue| cue.id == cue_id)
    {
        return Err("Cue is no longer present in the CSV.".into());
    }
    list.cues.entry(cue_id).or_default().overrides = overrides;
    let result = cues_for_list(&root, list)?;
    save(&root, &project)?;
    Ok(result)
}

#[tauri::command]
pub fn set_cue_skipped(
    project_path: String,
    list_id: Uuid,
    cue_id: String,
    skipped: bool,
) -> Result<CueListData, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    if !cues_for_list(&root, list)?
        .cues
        .iter()
        .any(|cue| cue.id == cue_id)
    {
        return Err("Cue is no longer present in the CSV.".into());
    }
    list.cues.entry(cue_id).or_default().skipped = skipped;
    let result = cues_for_list(&root, list)?;
    save(&root, &project)?;
    Ok(result)
}

#[tauri::command]
pub fn set_take_selection(
    project_path: String,
    list_id: Uuid,
    cue_id: String,
    take_id: Option<Uuid>,
) -> Result<CueListData, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    let state = list
        .cues
        .get_mut(&cue_id)
        .ok_or("Cue has no saved takes.")?;
    if let Some(id) = take_id {
        if !state.takes.iter().any(|take| take.id == id) {
            return Err("Take does not belong to this cue.".into());
        }
    }
    state.selected_take = take_id;
    let result = cues_for_list(&root, list)?;
    save(&root, &project)?;
    Ok(result)
}

#[tauri::command]
pub fn clear_take_warnings(
    project_path: String,
    list_id: Uuid,
    targets: Vec<WarningTarget>,
) -> Result<CueListData, String> {
    if targets.is_empty() {
        return Err("No take warnings were selected.".into());
    }
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    let cues = cues_for_list(&root, list)?;
    for target in &targets {
        let cue = cues
            .cues
            .iter()
            .find(|cue| cue.id == target.cue_id)
            .ok_or("Cue is no longer present in the CSV.")?;
        if !cue.state.takes.iter().any(|take| take.id == target.take_id) {
            return Err("Take does not belong to this cue.".into());
        }
    }
    for target in targets {
        let take = list
            .cues
            .get_mut(&target.cue_id)
            .and_then(|state| {
                state
                    .takes
                    .iter_mut()
                    .find(|take| take.id == target.take_id)
            })
            .ok_or("Take no longer exists.")?;
        take.warnings_acknowledged = true;
    }
    let result = cues_for_list(&root, list)?;
    save(&root, &project)?;
    Ok(result)
}

#[tauri::command]
pub fn set_take_edit(
    project_path: String,
    list_id: Uuid,
    cue_id: String,
    take_id: Uuid,
    edit: EditPoints,
) -> Result<CueListData, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    let state = list
        .cues
        .get_mut(&cue_id)
        .ok_or("Cue has no saved takes.")?;
    let take = state
        .takes
        .iter_mut()
        .find(|take| take.id == take_id)
        .ok_or("Take not found.")?;
    edit.validate(take.frames)?;
    take.edit = edit;
    let result = cues_for_list(&root, list)?;
    save(&root, &project)?;
    Ok(result)
}

#[tauri::command]
pub fn set_take_suffix(project_path: String, suffix: TakeSuffix) -> Result<OpenProject, String> {
    let _guard = lock_project()?;
    validate_suffix(&suffix)?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    project.suffix = suffix;
    save(&root, &project)?;
    as_open(root, project)
}

#[tauri::command]
pub fn set_silence_threshold(
    project_path: String,
    threshold_db: f32,
) -> Result<OpenProject, String> {
    let _guard = lock_project()?;
    validate_threshold(threshold_db)?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    project.silence_threshold_db = threshold_db;
    save(&root, &project)?;
    as_open(root, project)
}

fn validate_threshold(threshold: f32) -> Result<(), String> {
    if !threshold.is_finite() || !(-100.0..=0.0).contains(&threshold) {
        return Err("Silence threshold must be between -100 and 0 dBFS.".into());
    }
    Ok(())
}

fn validate_suffix(suffix: &TakeSuffix) -> Result<(), String> {
    if suffix.prefix.is_empty()
        || suffix.prefix.contains(['/', '\\', ':'])
        || suffix.prefix.chars().any(char::is_control)
        || suffix.width == 0
        || suffix.width > 8
        || suffix.start == 0
    {
        return Err(
            "Suffix requires a safe prefix, padding from 1 to 8, and a positive starting index."
                .into(),
        );
    }
    Ok(())
}

fn relative_parts(value: &str, allow_empty: bool) -> Result<Vec<&str>, String> {
    if value.is_empty() && allow_empty {
        return Ok(Vec::new());
    }
    if value.is_empty() || value.starts_with('/') || value.contains(['\\', ':']) {
        return Err("Use a safe relative path without backslashes or drive prefixes.".into());
    }
    let parts: Vec<_> = value.split('/').collect();
    for part in &parts {
        single_name(part)?;
        if part.chars().any(char::is_control) {
            return Err("Paths cannot contain control characters.".into());
        }
    }
    Ok(parts)
}

fn recording_list_dir(root: &Path, list: &CueList) -> Result<PathBuf, String> {
    single_name(&list.filename)?;
    let stem = Path::new(&list.filename)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or("Invalid cue list filename.")?;
    single_name(stem)?;
    child_directory(&child_directory(root, "Recordings")?, stem)
}

fn ensure_child_directory(root: &Path, name: &str) -> Result<PathBuf, String> {
    single_name(name)?;
    let path = root.join(name);
    match fs::create_dir(&path) {
        Ok(()) => Ok(path),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            child_directory(root, name)
        }
        Err(error) => Err(message("Cannot create recording folder", error)),
    }
}

fn pending_dir(root: &Path, list: &CueList) -> Result<PathBuf, String> {
    ensure_child_directory(&recording_list_dir(root, list)?, ".pending")
}

fn take_relative_path(
    target: &CaptureTarget,
    suffix: &TakeSuffix,
    index: u32,
) -> Result<String, String> {
    validate_suffix(suffix)?;
    let mut parts = relative_parts(&target.subfolder, true)?;
    let filename_parts = relative_parts(&target.filename, false)?;
    let (filename, parents) = filename_parts
        .split_last()
        .ok_or("A filename is required.")?;
    parts.extend_from_slice(parents);
    let stem = if filename.to_ascii_lowercase().ends_with(".wav") {
        &filename[..filename.len() - 4]
    } else {
        filename
    };
    single_name(stem)?;
    let final_name = format!(
        "{stem}{}{index:0width$}.wav",
        suffix.prefix,
        width = suffix.width
    );
    single_name(&final_name)?;
    let mut path = parts.join("/");
    if !path.is_empty() {
        path.push('/');
    }
    path.push_str(&final_name);
    Ok(path)
}

fn check_target(root: &Path, project: &mut Project, target: &CaptureTarget) -> Result<(), String> {
    validate_threshold(target.threshold_db)?;
    if project.suffix != target.suffix || project.silence_threshold_db != target.threshold_db {
        return Err("Recording settings changed; review the cue before recording.".into());
    }
    take_relative_path(target, &target.suffix, target.suffix.start)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == target.list_id)
        .ok_or("Cue list not found.")?;
    let cues = cues_for_list(root, list)?;
    let cue = cues
        .cues
        .iter()
        .find(|cue| cue.id == target.cue_id)
        .ok_or("Cue is no longer present in the CSV.")?;
    if cue.subfolder != target.subfolder || cue.filename != target.filename {
        return Err("Cue output values changed before recording began; review the cue.".into());
    }
    recording_list_dir(root, list)?;
    Ok(())
}

pub fn validate_capture_target(target: &CaptureTarget) -> Result<(), String> {
    let _guard = lock_project()?;
    let root = project_dir(&target.project_path)?;
    let mut project = load(&root)?;
    check_target(&root, &mut project, target)
}

pub fn prepare_take(
    target: CaptureTarget,
    id: Uuid,
    sample_rate: u32,
    keyboard_start: bool,
) -> Result<File, String> {
    if sample_rate == 0 {
        return Err("Invalid recording sample rate.".into());
    }
    let _guard = lock_project()?;
    let root = project_dir(&target.project_path)?;
    let mut project = load(&root)?;
    validate_threshold(target.threshold_db)?;
    take_relative_path(&target, &target.suffix, target.suffix.start)?;
    let suffix = target.suffix.clone();
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == target.list_id)
        .ok_or("Cue list not found.")?;
    let pending = pending_dir(&root, list)?;
    let state = list.cues.entry(target.cue_id.clone()).or_default();
    let index = state.next_index.max(suffix.start);
    let next_index = index.checked_add(1).ok_or("Take index is too large.")?;
    let path = take_relative_path(&target, &suffix, index)?;
    let raw_path = pending.join(format!("{id}.raw"));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&raw_path)
        .map_err(|e| message("Cannot create recording staging file", e))?;
    state.next_index = next_index;
    state.pending.push(PendingTake {
        id,
        index,
        path,
        sample_rate,
        threshold_db: target.threshold_db,
        error: None,
        keyboard_start,
        keyboard_end: false,
    });
    save(&root, &project)
        .map_err(|e| format!("{e}. The staging file remains at {}.", raw_path.display()))?;
    Ok(file)
}

pub fn set_pending_keyboard_end(target: &CaptureTarget, id: Uuid) -> Result<(), String> {
    let _guard = lock_project()?;
    let root = project_dir(&target.project_path)?;
    let mut project = load(&root)?;
    let pending = project
        .lists
        .iter_mut()
        .find(|list| list.id == target.list_id)
        .and_then(|list| list.cues.get_mut(&target.cue_id))
        .and_then(|state| state.pending.iter_mut().find(|pending| pending.id == id))
        .ok_or("Pending take not found.")?;
    pending.keyboard_end = true;
    save(&root, &project)
}

pub fn fail_take(target: &CaptureTarget, id: Uuid, error: &str) -> Result<(), String> {
    let _guard = lock_project()?;
    let root = project_dir(&target.project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == target.list_id)
        .ok_or("Cue list not found.")?;
    let pending = list
        .cues
        .get_mut(&target.cue_id)
        .and_then(|state| state.pending.iter_mut().find(|item| item.id == id))
        .ok_or("Pending take not found.")?;
    pending.error = Some(error.to_string());
    save(&root, &project)
}

pub fn discard_take(target: &CaptureTarget, id: Uuid) -> Result<(), String> {
    let _guard = lock_project()?;
    let root = project_dir(&target.project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == target.list_id)
        .ok_or("Cue list not found.")?;
    let raw = pending_dir(&root, list)?.join(format!("{id}.raw"));
    let state = list
        .cues
        .get_mut(&target.cue_id)
        .ok_or("Cue state not found.")?;
    if !state.pending.iter().any(|pending| pending.id == id) {
        return Err("Pending take not found.".into());
    }
    match fs::remove_file(&raw) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(message("Cannot delete discarded recording", error)),
    }
    state.pending.retain(|pending| pending.id != id);
    save(&root, &project)
}

#[derive(Debug)]
pub struct CompletedTake {
    pub warnings: Vec<String>,
}

fn pending_details(
    target: &CaptureTarget,
    id: Uuid,
) -> Result<(PathBuf, PendingTake, Uuid), String> {
    let _guard = lock_project()?;
    let root = project_dir(&target.project_path)?;
    let project = load(&root)?;
    let list = project
        .lists
        .iter()
        .find(|list| list.id == target.list_id)
        .ok_or("Cue list not found.")?;
    let pending = list
        .cues
        .get(&target.cue_id)
        .and_then(|state| state.pending.iter().find(|item| item.id == id))
        .cloned()
        .ok_or("Pending take not found.")?;
    let raw = pending_dir(&root, list)?.join(format!("{id}.raw"));
    regular_file(&raw)?;
    Ok((raw, pending, project.id))
}

fn remove_temporary(path: &Path, error: String) -> String {
    match fs::remove_file(path) {
        Ok(()) => error,
        Err(cleanup) if cleanup.kind() == std::io::ErrorKind::NotFound => error,
        Err(cleanup) => format!(
            "{error}; cannot remove temporary WAV {}: {cleanup}",
            path.display()
        ),
    }
}

pub fn finish_take(target: &CaptureTarget, id: Uuid) -> Result<CompletedTake, String> {
    let (raw, pending, project_id) = pending_details(target, id)?;
    let parent = raw.parent().ok_or("Invalid staging path.")?;
    let temporary = parent.join(format!("{id}-{}.wav", Uuid::new_v4()));
    let output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| message("Cannot create source WAV", e))?;
    let prepared = (|| {
        let frames = audio::raw_to_source_wav(&raw, output, pending.sample_rate)?;
        let analysis = audio::analyse_with_guards(
            &temporary,
            pending.threshold_db,
            512,
            if pending.keyboard_start { 200 } else { 0 },
            if pending.keyboard_end { 150 } else { 0 },
        )?;
        let edit = analysis.suggested.ok_or_else(|| {
            if pending.keyboard_start || pending.keyboard_end {
                "No speech detected outside the keyboard transition windows; staged audio was retained. Retry without keyboard protection if speech falls in those windows."
            } else {
                "No speech detected; the staged recording was retained for retry or discard."
            }
        })?;
        audio::append_identity(
            &temporary,
            &WavIdentity {
                project_id,
                list_id: target.list_id,
                cue_id: &target.cue_id,
                take_id: id,
            },
        )?;
        let mut warnings = Vec::new();
        if analysis.clipped {
            warnings.push("The take may be clipped.".to_string());
        } else if analysis.peak < 0.05 {
            warnings.push("The take is very quiet.".to_string());
        }
        if analysis.excluded_activity {
            warnings.push("Sound was excluded near a keyboard transition; review the trim in case it includes speech.".to_string());
        }
        Ok::<_, String>((frames, edit, warnings, analysis.excluded_activity))
    })();
    let (frames, edit, mut warnings, keyboard_activity_excluded) =
        prepared.map_err(|error| remove_temporary(&temporary, error))?;
    let commit = (|| {
        let _guard = lock_project()?;
        let root = project_dir(&target.project_path)?;
        let mut project = load(&root)?;
        let list = project
            .lists
            .iter_mut()
            .find(|list| list.id == target.list_id)
            .ok_or("Cue list not found.")?;
        let recording_dir = recording_list_dir(&root, list)?;
        let state = list
            .cues
            .get_mut(&target.cue_id)
            .ok_or("Cue state not found.")?;
        let current = state
            .pending
            .iter()
            .find(|item| item.id == id)
            .ok_or("Pending take no longer exists.")?;
        if current.path != pending.path
            || current.index != pending.index
            || current.sample_rate != pending.sample_rate
            || current.threshold_db != pending.threshold_db
            || current.keyboard_start != pending.keyboard_start
            || current.keyboard_end != pending.keyboard_end
        {
            return Err("Pending take changed during processing.".into());
        }
        let parts = relative_parts(&pending.path, false)?;
        let (filename, parents) = parts.split_last().ok_or("Recording filename is missing.")?;
        let mut directory = recording_dir;
        for part in parents {
            directory = ensure_child_directory(&directory, part)?;
        }
        if contains_case_insensitive(&directory, filename)? {
            return Err(format!(
                "Recording already exists: {}. The staged audio was retained.",
                directory.join(filename).display()
            ));
        }
        let destination = directory.join(filename);
        fs::hard_link(&temporary, &destination)
            .map_err(|e| message("Cannot commit source recording", e))?;
        state.takes.push(Take {
            id,
            index: pending.index,
            path: pending.path.clone(),
            sample_rate: pending.sample_rate,
            frames,
            edit,
            keyboard_activity_excluded,
            warnings: warnings.clone(),
            warnings_acknowledged: false,
        });
        state.pending.retain(|item| item.id != id);
        save(&root, &project).map_err(|e| {
            format!(
                "{e}. A source WAV was created at {}; staged audio was retained.",
                destination.display()
            )
        })?;
        Ok::<_, String>(())
    })();
    if let Err(error) = commit {
        return Err(remove_temporary(&temporary, error));
    }
    for path in [&temporary, &raw] {
        if let Err(error) = fs::remove_file(path) {
            warnings.push(format!(
                "Cannot remove staging file {}: {error}",
                path.display()
            ));
        }
    }
    Ok(CompletedTake { warnings })
}

fn source_take_path(root: &Path, list: &CueList, take: &Take) -> Result<PathBuf, String> {
    let parts = relative_parts(&take.path, false)?;
    let (filename, parents) = parts.split_last().ok_or("Recording filename is missing.")?;
    let mut directory = recording_list_dir(root, list)?;
    for part in parents {
        directory = child_directory(&directory, part)?;
    }
    let path = directory.join(filename);
    regular_file(&path)?;
    Ok(path)
}

pub fn take_for_playback(
    project_path: &str,
    list_id: Uuid,
    cue_id: &str,
    take_id: Uuid,
) -> Result<(PathBuf, Take), String> {
    let _guard = lock_project()?;
    let root = project_dir(project_path)?;
    let project = load(&root)?;
    let list = project
        .lists
        .iter()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    let take = list
        .cues
        .get(cue_id)
        .and_then(|state| state.takes.iter().find(|take| take.id == take_id))
        .cloned()
        .ok_or("Take not found.")?;
    let path = source_take_path(&root, list, &take)?;
    Ok((path, take))
}

#[tauri::command]
pub fn analyse_take(
    project_path: String,
    list_id: Uuid,
    cue_id: String,
    take_id: Uuid,
) -> Result<audio::Analysis, String> {
    let (path, take) = take_for_playback(&project_path, list_id, &cue_id, take_id)?;
    let analysis = audio::analyse(&path, -40.0, 1024)?;
    if analysis.frames != take.frames || analysis.sample_rate != take.sample_rate {
        return Err("The source WAV no longer matches the saved take.".into());
    }
    Ok(analysis)
}

#[derive(Serialize)]
pub struct TakeIssue {
    pub cue_id: String,
    pub take_id: Uuid,
    pub error: String,
}

#[tauri::command]
pub async fn check_take_files(
    project_path: String,
    list_id: Uuid,
) -> Result<Vec<TakeIssue>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (root, list, cues) = {
            let _guard = lock_project()?;
            let root = project_dir(&project_path)?;
            let mut project = load(&root)?;
            let list = project
                .lists
                .iter_mut()
                .find(|list| list.id == list_id)
                .ok_or("Cue list not found.")?;
            let cues = cues_for_list(&root, list)?;
            (root, list.clone(), cues)
        };
        let mut issues = Vec::new();
        for cue in cues.cues {
            for take in cue.state.takes {
                let result = (|| {
                    let path = source_take_path(&root, &list, &take)?;
                    let reader = hound::WavReader::open(path)
                        .map_err(|e| message("Cannot read source WAV", e))?;
                    if reader.duration() as u64 != take.frames
                        || reader.spec().sample_rate != take.sample_rate
                    {
                        return Err("The source WAV no longer matches the saved take.".into());
                    }
                    Ok::<_, String>(())
                })();
                if let Err(error) = result {
                    issues.push(TakeIssue {
                        cue_id: cue.id.clone(),
                        take_id: take.id,
                        error,
                    });
                }
            }
        }
        Ok(issues)
    })
    .await
    .map_err(|e| format!("Recording check failed: {e}"))?
}

#[tauri::command]
pub fn delete_take(
    project_path: String,
    list_id: Uuid,
    cue_id: String,
    take_id: Uuid,
) -> Result<(), String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    let take = list
        .cues
        .get(&cue_id)
        .and_then(|state| state.takes.iter().find(|take| take.id == take_id))
        .cloned()
        .ok_or("Take not found.")?;
    let path = source_take_path(&root, list, &take)?;
    fs::remove_file(&path).map_err(|e| message("Cannot delete source recording", e))?;
    let state = list.cues.get_mut(&cue_id).ok_or("Cue state not found.")?;
    state.takes.retain(|take| take.id != take_id);
    if state.selected_take == Some(take_id) {
        state.selected_take = None;
    }
    save(&root, &project).map_err(|e| format!("{e}. The source WAV was already deleted."))?;
    Ok(())
}

pub fn prepare_retry(
    target: &CaptureTarget,
    id: Uuid,
    threshold_db: f32,
    include_keyboard_windows: bool,
) -> Result<(), String> {
    validate_threshold(threshold_db)?;
    let _guard = lock_project()?;
    let root = project_dir(&target.project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == target.list_id)
        .ok_or("Cue list not found.")?;
    let raw = pending_dir(&root, list)?.join(format!("{id}.raw"));
    regular_file(&raw)?;
    let pending = list
        .cues
        .get_mut(&target.cue_id)
        .and_then(|state| state.pending.iter_mut().find(|pending| pending.id == id))
        .ok_or("Pending take not found.")?;
    pending.threshold_db = threshold_db;
    if include_keyboard_windows {
        pending.keyboard_start = false;
        pending.keyboard_end = false;
    }
    pending.error = None;
    save(&root, &project)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportMode {
    Numbered,
    Selected,
    Flagged,
    FlaggedNumbered,
}

#[derive(Serialize)]
pub struct ExportPreview {
    pub destinations: Vec<String>,
    pub conflicts: Vec<String>,
    pub skipped: Vec<String>,
    pub identities: Vec<String>,
}

#[derive(Serialize)]
pub struct ExportResult {
    pub exported: usize,
    pub skipped: Vec<String>,
    pub failures: Vec<String>,
    pub progress_error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct ExportProgress {
    pub completed: usize,
    pub total: usize,
    pub exported: usize,
    pub failed: usize,
}

struct ExportJob {
    cue_id: String,
    take: Take,
    source: PathBuf,
    relative: String,
}

struct ExportPlan {
    project_id: Uuid,
    list_id: Uuid,
    destination: PathBuf,
    jobs: Vec<ExportJob>,
    skipped: Vec<String>,
}

fn unsuffixed_path(cue: &Cue) -> Result<String, String> {
    let mut parts = relative_parts(&cue.subfolder, true)?;
    let filename_parts = relative_parts(&cue.filename, false)?;
    let (filename, parents) = filename_parts
        .split_last()
        .ok_or("A filename is required.")?;
    parts.extend_from_slice(parents);
    let stem = if filename.to_ascii_lowercase().ends_with(".wav") {
        &filename[..filename.len() - 4]
    } else {
        filename
    };
    single_name(stem)?;
    let filename = format!("{stem}.wav");
    let mut path = parts.join("/");
    if !path.is_empty() {
        path.push('/');
    }
    path.push_str(&filename);
    Ok(path)
}

fn export_plan(
    project_path: &str,
    list_id: Uuid,
    mode: ExportMode,
    destination: Option<&str>,
) -> Result<ExportPlan, String> {
    export_plan_for_cues(project_path, list_id, mode, destination, None)
}

fn export_plan_for_cues(
    project_path: &str,
    list_id: Uuid,
    mode: ExportMode,
    destination: Option<&str>,
    cue_ids: Option<&[String]>,
) -> Result<ExportPlan, String> {
    let _guard = lock_project()?;
    let root = project_dir(project_path)?;
    let mut project = load(&root)?;
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    let destination = match mode {
        ExportMode::Numbered | ExportMode::Flagged | ExportMode::FlaggedNumbered => {
            let stem = Path::new(&list.filename)
                .file_stem()
                .and_then(|value| value.to_str())
                .ok_or("Invalid cue list filename.")?;
            single_name(stem)?;
            child_directory(&child_directory(&root, "Exports")?, stem)?
        }
        ExportMode::Selected => {
            let destination =
                project_dir(destination.ok_or("Choose a destination for flagged takes.")?)?;
            let canonical = fs::canonicalize(&destination)
                .map_err(|e| message("Cannot resolve export destination", e))?;
            let project_root =
                fs::canonicalize(&root).map_err(|e| message("Cannot resolve project folder", e))?;
            if canonical.starts_with(&project_root) || project_root.starts_with(&canonical) {
                return Err(
                    "Choose a destination separate from the project folder for flagged takes."
                        .into(),
                );
            }
            destination
        }
    };
    let data = cues_for_list(&root, list)?;
    if let Some(ids) = cue_ids {
        if ids.is_empty()
            || ids
                .iter()
                .any(|id| !data.cues.iter().any(|cue| &cue.id == id))
        {
            return Err("Select one or more cues that are still present in the CSV.".into());
        }
    }
    let mut jobs = Vec::new();
    let mut skipped = Vec::new();
    let mut paths = HashSet::new();
    for cue in data.cues {
        if cue_ids.is_some_and(|ids| !ids.contains(&cue.id)) {
            continue;
        }
        let takes: Vec<_> = match mode {
            ExportMode::Numbered => cue.state.takes.iter().collect(),
            ExportMode::Selected => cue
                .state
                .selected_take
                .and_then(|id| cue.state.takes.iter().find(|take| take.id == id))
                .into_iter()
                .collect(),
            ExportMode::Flagged | ExportMode::FlaggedNumbered => cue
                .state
                .selected_take
                .and_then(|id| cue.state.takes.iter().find(|take| take.id == id))
                .or_else(|| {
                    if cue.state.takes.len() == 1 {
                        cue.state.takes.first()
                    } else {
                        None
                    }
                })
                .into_iter()
                .collect(),
        };
        if takes.is_empty() {
            skipped.push(cue.id.clone());
            continue;
        }
        for take in takes {
            let relative = match mode {
                ExportMode::Numbered | ExportMode::FlaggedNumbered => take.path.clone(),
                ExportMode::Selected | ExportMode::Flagged => unsuffixed_path(&cue)?,
            };
            relative_parts(&relative, false)?;
            if !paths.insert(relative.to_lowercase()) {
                return Err(format!(
                    "Multiple takes target the same export path: {relative}"
                ));
            }
            jobs.push(ExportJob {
                cue_id: cue.id.clone(),
                source: source_take_path(&root, list, take)?,
                take: take.clone(),
                relative,
            });
        }
    }
    Ok(ExportPlan {
        project_id: project.id,
        list_id,
        destination,
        jobs,
        skipped,
    })
}

fn existing_case(directory: &Path, name: &str) -> Result<Option<String>, String> {
    for entry in fs::read_dir(directory).map_err(|e| message("Cannot read export folder", e))? {
        let entry = entry.map_err(|e| message("Cannot read export folder entry", e))?;
        let filename = entry
            .file_name()
            .into_string()
            .map_err(|_| "Export folder contains a non-UTF-8 filename.")?;
        if filename.to_lowercase() == name.to_lowercase() {
            return Ok(Some(filename));
        }
    }
    Ok(None)
}

fn export_destination(
    root: &Path,
    relative: &str,
    create: bool,
) -> Result<(PathBuf, bool), String> {
    let parts = relative_parts(relative, false)?;
    let (filename, parents) = parts.split_last().ok_or("Export filename is missing.")?;
    let mut dir = root.to_path_buf();
    let mut missing = false;
    for part in parents {
        if !missing {
            match existing_case(&dir, part)? {
                Some(actual) => dir = child_directory(&dir, &actual)?,
                None if create => dir = ensure_child_directory(&dir, part)?,
                None => {
                    missing = true;
                    dir.push(part);
                }
            }
        } else {
            dir.push(part);
        }
    }
    if !missing {
        if let Some(actual) = existing_case(&dir, filename)? {
            let path = dir.join(actual);
            regular_file(&path)?;
            return Ok((path, true));
        }
    }
    Ok((dir.join(filename), false))
}

fn inspect_export(plan: &ExportPlan) -> Result<ExportPreview, String> {
    let mut destinations = Vec::new();
    let mut conflicts = Vec::new();
    for job in &plan.jobs {
        let (path, exists) = export_destination(&plan.destination, &job.relative, false)?;
        let path = path.to_string_lossy().into_owned();
        if exists {
            conflicts.push(path.clone());
        }
        destinations.push(path);
    }
    Ok(ExportPreview {
        destinations,
        conflicts,
        skipped: plan.skipped.clone(),
        identities: plan
            .jobs
            .iter()
            .map(|job| format!("{}:{}", job.cue_id, job.take.id))
            .collect(),
    })
}

#[tauri::command]
pub fn preview_export(
    project_path: String,
    list_id: Uuid,
    mode: ExportMode,
    destination: Option<String>,
) -> Result<ExportPreview, String> {
    inspect_export(&export_plan(
        &project_path,
        list_id,
        mode,
        destination.as_deref(),
    )?)
}

#[tauri::command]
pub fn preview_export_cues(
    project_path: String,
    list_id: Uuid,
    cue_ids: Vec<String>,
    mode: ExportMode,
) -> Result<ExportPreview, String> {
    inspect_export(&export_plan_for_cues(
        &project_path,
        list_id,
        mode,
        None,
        Some(&cue_ids),
    )?)
}

fn run_export(
    project_path: &str,
    list_id: Uuid,
    mode: ExportMode,
    destination: Option<&str>,
    format: audio::ExportFormat,
    confirmed_conflicts: Vec<String>,
    expected_destinations: Vec<String>,
    expected_identities: Vec<String>,
    expected_skipped: Vec<String>,
    progress: Option<&tauri::ipc::Channel<ExportProgress>>,
) -> Result<ExportResult, String> {
    run_export_for_cues(
        project_path,
        list_id,
        mode,
        destination,
        format,
        confirmed_conflicts,
        expected_destinations,
        expected_identities,
        expected_skipped,
        None,
        progress,
    )
}

fn run_export_for_cues(
    project_path: &str,
    list_id: Uuid,
    mode: ExportMode,
    destination: Option<&str>,
    format: audio::ExportFormat,
    confirmed_conflicts: Vec<String>,
    expected_destinations: Vec<String>,
    expected_identities: Vec<String>,
    expected_skipped: Vec<String>,
    cue_ids: Option<&[String]>,
    progress: Option<&tauri::ipc::Channel<ExportProgress>>,
) -> Result<ExportResult, String> {
    let plan = export_plan_for_cues(project_path, list_id, mode, destination, cue_ids)?;
    let preview = inspect_export(&plan)?;
    let approved: HashSet<_> = confirmed_conflicts.into_iter().collect();
    if preview.destinations != expected_destinations
        || preview.identities != expected_identities
        || preview.skipped != expected_skipped
        || approved.len() != preview.conflicts.len()
        || preview
            .conflicts
            .iter()
            .any(|path| !approved.contains(path))
    {
        return Err("Export conflicts changed. Preview the export and confirm again.".into());
    }
    let mut result = ExportResult {
        exported: 0,
        skipped: plan.skipped.clone(),
        failures: Vec::new(),
        progress_error: None,
    };
    for (index, job) in plan.jobs.iter().enumerate() {
        let outcome = (|| {
            let (path, exists) = export_destination(&plan.destination, &job.relative, true)?;
            if exists && !approved.contains(&path.to_string_lossy().into_owned()) {
                return Err(format!(
                    "A new export conflict appeared: {}",
                    path.display()
                ));
            }
            let reader = hound::WavReader::open(&job.source)
                .map_err(|e| message("Cannot inspect source WAV", e))?;
            if reader.duration() as u64 != job.take.frames
                || reader.spec().sample_rate != job.take.sample_rate
            {
                return Err("The source WAV no longer matches the saved take.".into());
            }
            let temporary = tempfile::Builder::new()
                .prefix(".list-rec-export-")
                .suffix(".wav")
                .tempfile_in(path.parent().ok_or("Invalid export path.")?)
                .map_err(|e| message("Cannot create temporary export", e))?;
            let file = temporary
                .reopen()
                .map_err(|e| message("Cannot open temporary export", e))?;
            audio::render_to_file(&job.source, file, job.take.edit, format)?;
            audio::append_identity(
                temporary.path(),
                &WavIdentity {
                    project_id: plan.project_id,
                    list_id: plan.list_id,
                    cue_id: &job.cue_id,
                    take_id: job.take.id,
                },
            )?;
            temporary
                .as_file()
                .sync_all()
                .map_err(|e| message("Cannot sync export", e))?;
            if exists {
                regular_file(&path)?;
                temporary
                    .persist(&path)
                    .map_err(|e| message("Cannot replace export", e.error))?;
            } else {
                temporary
                    .persist_noclobber(&path)
                    .map_err(|e| message("Cannot commit export", e.error))?;
            }
            Ok::<_, String>(())
        })();
        match outcome {
            Ok(()) => result.exported += 1,
            Err(error) => result.failures.push(format!("{}: {error}", job.relative)),
        }
        if let Some(channel) = progress {
            if let Err(error) = channel.send(ExportProgress {
                completed: index + 1,
                total: plan.jobs.len(),
                exported: result.exported,
                failed: result.failures.len(),
            }) {
                result
                    .progress_error
                    .get_or_insert_with(|| error.to_string());
            }
        }
    }
    Ok(result)
}

#[tauri::command]
pub async fn export_selected_cues(
    project_path: String,
    list_id: Uuid,
    cue_ids: Vec<String>,
    mode: ExportMode,
    format: audio::ExportFormat,
    confirmed_conflicts: Vec<String>,
    expected_destinations: Vec<String>,
    expected_identities: Vec<String>,
    expected_skipped: Vec<String>,
    on_progress: tauri::ipc::Channel<ExportProgress>,
) -> Result<ExportResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        run_export_for_cues(
            &project_path,
            list_id,
            mode,
            None,
            format,
            confirmed_conflicts,
            expected_destinations,
            expected_identities,
            expected_skipped,
            Some(&cue_ids),
            Some(&on_progress),
        )
    })
    .await
    .map_err(|e| format!("Export worker failed: {e}"))?
}

#[tauri::command]
pub async fn export_takes(
    project_path: String,
    list_id: Uuid,
    mode: ExportMode,
    destination: Option<String>,
    format: audio::ExportFormat,
    confirmed_conflicts: Vec<String>,
    expected_destinations: Vec<String>,
    expected_identities: Vec<String>,
    expected_skipped: Vec<String>,
    on_progress: tauri::ipc::Channel<ExportProgress>,
) -> Result<ExportResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        run_export(
            &project_path,
            list_id,
            mode,
            destination.as_deref(),
            format,
            confirmed_conflicts,
            expected_destinations,
            expected_identities,
            expected_skipped,
            Some(&on_progress),
        )
    })
    .await
    .map_err(|e| format!("Export worker failed: {e}"))?
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MoveItem {
    pub take_id: Uuid,
    pub source: String,
    pub destination: String,
    pub conflict: bool,
    pub unchanged: bool,
}

fn plan_moves(
    root: &Path,
    project: &mut Project,
    list_id: Uuid,
    cue_id: &str,
) -> Result<Vec<MoveItem>, String> {
    let suffix = project.suffix.clone();
    let list = project
        .lists
        .iter_mut()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    let cue = cues_for_list(root, list)?
        .cues
        .into_iter()
        .find(|cue| cue.id == cue_id)
        .ok_or("Cue is no longer present in the CSV.")?;
    let recording_root = recording_list_dir(root, list)?;
    let target = CaptureTarget {
        project_path: root.to_string_lossy().into_owned(),
        list_id,
        cue_id: cue.id.clone(),
        subfolder: cue.subfolder,
        filename: cue.filename,
        suffix: suffix.clone(),
        threshold_db: project.silence_threshold_db,
    };
    let mut paths = HashSet::new();
    let mut result = Vec::new();
    for take in cue.state.takes {
        let relative = take_relative_path(&target, &suffix, take.index)?;
        if !paths.insert(relative.to_lowercase()) {
            return Err(format!(
                "Multiple takes target the same recording path: {relative}"
            ));
        }
        let source = source_take_path(root, list, &take)?;
        let (destination, exists) = export_destination(&recording_root, &relative, false)?;
        let unchanged = source == destination;
        result.push(MoveItem {
            take_id: take.id,
            source: source.to_string_lossy().into_owned(),
            destination: destination.to_string_lossy().into_owned(),
            conflict: exists && !unchanged,
            unchanged,
        });
    }
    Ok(result)
}

#[tauri::command]
pub fn preview_move_takes(
    project_path: String,
    list_id: Uuid,
    cue_id: String,
) -> Result<Vec<MoveItem>, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    plan_moves(&root, &mut project, list_id, &cue_id)
}

#[derive(Serialize)]
pub struct MoveResult {
    pub moved: usize,
    pub failures: Vec<String>,
}

#[tauri::command]
pub fn move_takes(
    project_path: String,
    list_id: Uuid,
    cue_id: String,
    expected: Vec<MoveItem>,
) -> Result<MoveResult, String> {
    let _guard = lock_project()?;
    let root = project_dir(&project_path)?;
    let mut project = load(&root)?;
    let plan = plan_moves(&root, &mut project, list_id, &cue_id)?;
    if plan != expected {
        return Err("The move preview changed. Preview the paths again.".into());
    }
    if plan.iter().any(|item| item.conflict) {
        return Err("Resolve recording path conflicts before moving takes.".into());
    }
    let list = project
        .lists
        .iter()
        .find(|list| list.id == list_id)
        .ok_or("Cue list not found.")?;
    let recording_root = recording_list_dir(&root, list)?;
    let mut result = MoveResult {
        moved: 0,
        failures: Vec::new(),
    };
    for item in plan.iter().filter(|item| !item.unchanged) {
        let outcome = (|| {
            let desired = Path::new(&item.destination)
                .strip_prefix(&recording_root)
                .map_err(|_| "Move destination is outside recordings.")?;
            let desired = desired.to_str().ok_or("Move destination is not UTF-8.")?;
            let (destination, exists) = export_destination(&recording_root, desired, true)?;
            if exists {
                return Err("A recording appeared at the move destination.".into());
            }
            let relative = destination
                .strip_prefix(&recording_root)
                .map_err(|_| "Move destination is outside recordings.")?
                .to_str()
                .ok_or("Move destination is not UTF-8.")?
                .to_string();
            let source = Path::new(&item.source);
            regular_file(source)?;
            let take = project
                .lists
                .iter_mut()
                .find(|list| list.id == list_id)
                .and_then(|list| list.cues.get_mut(&cue_id))
                .and_then(|state| state.takes.iter_mut().find(|take| take.id == item.take_id))
                .ok_or("Take no longer exists.")?;
            fs::hard_link(source, &destination)
                .map_err(|e| message("Cannot create moved recording", e))?;
            let old = std::mem::replace(&mut take.path, relative);
            if let Err(error) = save(&root, &project) {
                if let Some(take) = project
                    .lists
                    .iter_mut()
                    .find(|list| list.id == list_id)
                    .and_then(|list| list.cues.get_mut(&cue_id))
                    .and_then(|state| state.takes.iter_mut().find(|take| take.id == item.take_id))
                {
                    take.path = old;
                }
                return Err(remove_temporary(&destination, error));
            }
            fs::remove_file(source).map_err(|e| {
                format!(
                    "Recording moved, but the original remains at {}: {e}",
                    source.display()
                )
            })?;
            Ok::<_, String>(())
        })();
        match outcome {
            Ok(()) => result.moved += 1,
            Err(error) => result.failures.push(format!("{}: {error}", item.source)),
        }
    }
    Ok(result)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CleanupCandidate {
    pub path: String,
    pub category: String,
    pub fingerprint: String,
}

#[derive(Serialize)]
pub struct CleanupResult {
    pub removed: usize,
    pub failures: Vec<String>,
}

fn cleanup_candidates(root: &Path) -> Result<Vec<CleanupCandidate>, String> {
    let mut project = load(root)?;
    let mut active = HashSet::new();
    for list in &mut project.lists {
        for cue in cues_for_list(root, list)?.cues {
            for take in cue.state.takes {
                active.insert((list.id, cue.id.clone(), take.id));
            }
        }
    }
    let exports = child_directory(root, "Exports")?;
    let mut directories = vec![(exports, String::new())];
    let mut candidates = Vec::new();
    while let Some((directory, prefix)) = directories.pop() {
        for entry in fs::read_dir(&directory).map_err(|e| message("Cannot scan exports", e))? {
            let entry = entry.map_err(|e| message("Cannot scan export entry", e))?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Exports contain a non-UTF-8 filename.")?;
            single_name(&name)?;
            let relative = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let metadata = fs::symlink_metadata(entry.path())
                .map_err(|e| message("Cannot inspect export entry", e))?;
            if metadata.file_type().is_symlink() {
                return Err(format!(
                    "Remove or relocate the symbolic link before cleanup: {relative}"
                ));
            }
            if metadata.is_dir() {
                directories.push((entry.path(), relative));
            } else if metadata.is_file() && !name.eq_ignore_ascii_case(PROJECT_FILE) {
                let category = match audio::read_identity(&entry.path())? {
                    Some(identity) if identity.project_id == project.id => {
                        if active.contains(&(identity.list_id, identity.cue_id, identity.take_id)) {
                            continue;
                        }
                        "orphaned"
                    }
                    _ => "unrecognized",
                };
                let modified = metadata
                    .modified()
                    .map_err(|e| message("Cannot inspect export modification time", e))?
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|e| message("Invalid export modification time", e))?;
                #[cfg(unix)]
                let identity = {
                    use std::os::unix::fs::MetadataExt;
                    format!("{}:{}", metadata.dev(), metadata.ino())
                };
                #[cfg(not(unix))]
                let identity = String::new();
                candidates.push(CleanupCandidate {
                    path: relative,
                    category: category.into(),
                    fingerprint: format!("{}:{}:{identity}", metadata.len(), modified.as_nanos()),
                });
            }
        }
    }
    candidates.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(candidates)
}

#[tauri::command]
pub async fn preview_cleanup(project_path: String) -> Result<Vec<CleanupCandidate>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = lock_project()?;
        cleanup_candidates(&project_dir(&project_path)?)
    })
    .await
    .map_err(|e| format!("Cleanup scan failed: {e}"))?
}

#[tauri::command]
pub async fn purge_exports(
    project_path: String,
    selected: Vec<CleanupCandidate>,
) -> Result<CleanupResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = lock_project()?;
        let root = project_dir(&project_path)?;
        let candidates = cleanup_candidates(&root)?;
        let exports = child_directory(&root, "Exports")?;
        let mut seen = HashSet::new();
        if selected.iter().any(|item| !seen.insert(&item.path)) {
            return Err("The cleanup selection contains duplicate paths.".into());
        }
        let mut result = CleanupResult {
            removed: 0,
            failures: Vec::new(),
        };
        for item in selected {
            if !candidates.iter().any(|candidate| {
                candidate.path == item.path
                    && candidate.category == item.category
                    && candidate.fingerprint == item.fingerprint
            }) {
                result.failures.push(format!(
                    "{}: no longer a matching cleanup candidate",
                    item.path
                ));
                continue;
            }
            let outcome = (|| {
                let parts = relative_parts(&item.path, false)?;
                let (filename, parents) =
                    parts.split_last().ok_or("Cleanup filename is missing.")?;
                let mut directory = exports.clone();
                for part in parents {
                    directory = child_directory(&directory, part)?;
                }
                let path = directory.join(filename);
                regular_file(&path)?;
                fs::remove_file(path).map_err(|e| message("Cannot remove export", e))
            })();
            match outcome {
                Ok(()) => result.removed += 1,
                Err(error) => result.failures.push(format!("{}: {error}", item.path)),
            }
        }
        Ok(result)
    })
    .await
    .map_err(|e| format!("Cleanup worker failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_reject_paths_and_empty_values() {
        for invalid in ["", " ", ".", "..", "../test", "one/two", "one\\two"] {
            assert!(single_name(invalid).is_err(), "{invalid:?}");
        }
        assert!(single_name("dialogue.csv").is_ok());
    }

    #[test]
    fn preview_handles_bom_and_quoted_newlines() {
        let path = std::env::temp_dir().join(format!("list-rec-{}.csv", Uuid::new_v4()));
        fs::write(&path, "\u{feff}id,text\n1,\"hello,\nworld\"\n").unwrap();
        let result = read_csv(&path, true).unwrap();
        assert_eq!(result.columns, ["id", "text"]);
        assert_eq!(result.rows[0][1], "hello,\nworld");
        assert_eq!(result.row_count, 1);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn preview_counts_all_headerless_rows_but_limits_display() {
        let input = "hello,world\n".repeat(150);
        let preview = parse_csv(input.as_bytes(), false).unwrap();
        assert_eq!(preview.columns, ["Column 1", "Column 2"]);
        assert_eq!(preview.rows.len(), 100);
        assert_eq!(preview.row_count, 150);
    }

    #[test]
    fn project_import_and_mapping_survive_reopening() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("cues.csv");
        fs::write(&source, "id,prompt,file\none,Hello,hello\n").unwrap();
        let created = create_project(
            temp.path().to_str().unwrap().to_string(),
            "My Project".to_string(),
        )
        .unwrap();
        let root = PathBuf::from(&created.path);
        for folder in ["CSV", "Recordings", "Exports"] {
            assert!(root.join(folder).is_dir());
        }

        let imported = import_csv(
            created.path.clone(),
            source.to_str().unwrap().to_string(),
            true,
        )
        .unwrap();
        let id = imported.project.lists[0].id;
        assert!(root.join("CSV/cues.csv").is_file());
        assert!(root.join("Recordings/cues").is_dir());
        assert!(root.join("Exports/cues").is_dir());
        assert!(
            import_csv(
                created.path.clone(),
                source.to_str().unwrap().to_string(),
                true
            )
            .is_err()
        );
        set_mapping(
            created.path.clone(),
            id,
            Mapping {
                prompt: Some(1),
                id: Some(0),
                subfolder: None,
                filename: Some(2),
            },
        )
        .unwrap();
        let reopened = open_project(created.path).unwrap();
        assert_eq!(reopened.project.lists[0].mapping.prompt, Some(1));
        assert_eq!(reopened.project.lists[0].mapping.filename, Some(2));
        fs::write(root.join("CSV/new.csv"), "prompt\nGoodbye\n").unwrap();
        assert_eq!(
            discover_csv(reopened.path.clone()).unwrap(),
            vec!["new.csv"]
        );
        let updated = register_csv(reopened.path.clone(), "new.csv".to_string(), true).unwrap();
        assert_eq!(updated.project.lists.len(), 2);
        assert!(discover_csv(reopened.path).unwrap().is_empty());
    }

    #[test]
    fn mapped_cue_ids_must_be_present_and_unique() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("cues.csv");
        fs::write(&path, "id,prompt\none,hello\none,again\n").unwrap();
        assert!(
            validate_ids(&path, true, 0)
                .unwrap_err()
                .contains("Duplicate")
        );
        fs::write(&path, "id,prompt\none,hello\n ,again\n").unwrap();
        assert!(validate_ids(&path, true, 0).unwrap_err().contains("empty"));
        fs::write(&path, "id,prompt\none,hello\ntwo,again\n").unwrap();
        assert!(validate_ids(&path, true, 0).is_ok());
    }

    #[test]
    fn generated_ids_are_persisted_and_extended_for_new_rows() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("cues.csv");
        fs::write(&path, "\u{feff}prompt,file\r\nhello,a\r\nworld,b\r\n").unwrap();
        let mut list = CueList {
            id: Uuid::new_v4(),
            filename: "cues.csv".into(),
            has_headers: true,
            mapping: Mapping {
                prompt: Some(0),
                id: None,
                subfolder: None,
                filename: Some(1),
            },
            generated_ids: false,
            generated_id_header: None,
            mapped_headers: None,
            cues: BTreeMap::new(),
        };
        assert!(generate_ids(&path, &mut list).unwrap());
        assert_eq!(list.mapping.id, Some(2));
        let first = read_csv(&path, true).unwrap();
        let first_id = first.rows[0][2].clone();
        assert!(Uuid::parse_str(&first_id).is_ok());
        assert!(!generate_ids(&path, &mut list).unwrap());
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"new,c\r\n").unwrap();
        assert!(generate_ids(&path, &mut list).unwrap());
        let updated = read_csv(&path, true).unwrap();
        assert_eq!(updated.rows[0][2], first_id);
        assert!(Uuid::parse_str(&updated.rows[2][2]).is_ok());
        assert!(fs::read(&path).unwrap().starts_with(&[0xef, 0xbb, 0xbf]));
    }

    #[test]
    fn cue_overrides_follow_ids_after_csv_reordering() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("cues.csv");
        fs::write(&source, "id,prompt,file\na,first,a\nb,second,b\n").unwrap();
        let project =
            create_project(temp.path().to_str().unwrap().into(), "Project".into()).unwrap();
        let project = import_csv(project.path, source.to_str().unwrap().into(), true).unwrap();
        let id = project.project.lists[0].id;
        set_mapping(
            project.path.clone(),
            id,
            Mapping {
                id: Some(0),
                prompt: Some(1),
                filename: Some(2),
                subfolder: None,
            },
        )
        .unwrap();
        set_cue_overrides(
            project.path.clone(),
            id,
            "a".into(),
            CueOverrides {
                prompt: Some("override".into()),
                ..Default::default()
            },
        )
        .unwrap();
        fs::write(
            Path::new(&project.path).join("CSV/cues.csv"),
            "id,prompt,file\nb,updated,b\na,changed,a\n",
        )
        .unwrap();
        let cues = list_cues(project.path.clone(), id).unwrap();
        assert_eq!(cues.cues[0].id, "b");
        assert_eq!(cues.cues[1].prompt, "override");
        let updated = set_cue_skipped(project.path.clone(), id, "a".into(), true).unwrap();
        assert!(updated.cues[1].state.skipped);
        assert!(
            list_cues(project.path.clone(), id).unwrap().cues[1]
                .state
                .skipped
        );
        assert!(
            set_mapping(
                project.path,
                id,
                Mapping {
                    id: None,
                    prompt: Some(1),
                    filename: Some(2),
                    subfolder: None,
                }
            )
            .is_err()
        );
    }

    #[test]
    fn pending_recordings_reserve_indices_without_reusing_discarded_takes() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("cues.csv");
        fs::write(&source, "id,prompt,file\none,hello,words/hello.wav\n").unwrap();
        let project =
            create_project(temp.path().to_str().unwrap().into(), "Project".into()).unwrap();
        let project = import_csv(project.path, source.to_str().unwrap().into(), true).unwrap();
        let list_id = project.project.lists[0].id;
        set_mapping(
            project.path.clone(),
            list_id,
            Mapping {
                id: Some(0),
                prompt: Some(1),
                filename: Some(2),
                subfolder: None,
            },
        )
        .unwrap();
        let target = CaptureTarget {
            project_path: project.path.clone(),
            list_id,
            cue_id: "one".into(),
            subfolder: "voices".into(),
            filename: "words/hello.wav".into(),
            suffix: TakeSuffix::default(),
            threshold_db: default_threshold(),
        };
        assert!(validate_capture_target(&target).is_err());
        set_cue_overrides(
            project.path.clone(),
            list_id,
            "one".into(),
            CueOverrides {
                subfolder: Some("voices".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let first_id = Uuid::new_v4();
        let first = prepare_take(target.clone(), first_id, 48_000, false).unwrap();
        let cues = list_cues(project.path.clone(), list_id).unwrap();
        assert_eq!(
            cues.cues[0].state.pending[0].path,
            "voices/words/hello-T01.wav"
        );
        drop(first);
        discard_take(&target, first_id).unwrap();
        let second_id = Uuid::new_v4();
        let second = prepare_take(target.clone(), second_id, 48_000, false).unwrap();
        let cues = list_cues(project.path, list_id).unwrap();
        assert_eq!(
            cues.cues[0].state.pending[0].path,
            "voices/words/hello-T02.wav"
        );
        drop(second);
        discard_take(&target, second_id).unwrap();
    }

    #[test]
    fn capture_paths_reject_traversal() {
        let target = CaptureTarget {
            project_path: "/tmp/example".into(),
            list_id: Uuid::new_v4(),
            cue_id: "a".into(),
            subfolder: "../elsewhere".into(),
            filename: "hello.wav".into(),
            suffix: TakeSuffix::default(),
            threshold_db: default_threshold(),
        };
        assert!(take_relative_path(&target, &TakeSuffix::default(), 1).is_err());
        let target = CaptureTarget {
            subfolder: "".into(),
            filename: "/absolute.wav".into(),
            ..target
        };
        assert!(take_relative_path(&target, &TakeSuffix::default(), 1).is_err());
    }

    #[test]
    fn finished_recording_preserves_handles_and_cue_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("cues.csv");
        fs::write(&source, "id,prompt,file\none,hello,hello\n").unwrap();
        let project =
            create_project(temp.path().to_str().unwrap().into(), "Project".into()).unwrap();
        let project = import_csv(project.path, source.to_str().unwrap().into(), true).unwrap();
        let list_id = project.project.lists[0].id;
        set_mapping(
            project.path.clone(),
            list_id,
            Mapping {
                id: Some(0),
                prompt: Some(1),
                filename: Some(2),
                subfolder: None,
            },
        )
        .unwrap();
        let target = CaptureTarget {
            project_path: project.path.clone(),
            list_id,
            cue_id: "one".into(),
            subfolder: "".into(),
            filename: "hello".into(),
            suffix: TakeSuffix::default(),
            threshold_db: default_threshold(),
        };
        let take_id = Uuid::new_v4();
        let mut prepared = prepare_take(target.clone(), take_id, 16_000, false).unwrap();
        for frame in 0..16_000 {
            let sample = if (4_000..8_000).contains(&frame) {
                0.5_f32
            } else {
                0.0
            };
            prepared.write_all(&sample.to_le_bytes()).unwrap();
        }
        prepared.sync_all().unwrap();
        drop(prepared);
        assert!(finish_take(&target, take_id).unwrap().warnings.is_empty());
        let cues = list_cues(project.path.clone(), list_id).unwrap();
        let state = &cues.cues[0].state;
        assert!(state.pending.is_empty());
        assert_eq!(state.takes.len(), 1);
        assert_eq!(state.takes[0].frames, 16_000);
        assert!(state.takes[0].edit.start < 4_000);
        assert!(state.takes[0].edit.end > 8_000);
        let wav = fs::read(Path::new(&project.path).join("Recordings/cues/hello-T01.wav")).unwrap();
        assert!(wav.windows(3).any(|window| window == b"one"));
        assert!(
            !Path::new(&project.path)
                .join(format!("Recordings/cues/.pending/{take_id}.raw"))
                .exists()
        );
        let wav_path = Path::new(&project.path).join("Recordings/cues/hello-T01.wav");
        let backup = Path::new(&project.path).join("Recordings/cues/test-backup.wav");
        fs::rename(&wav_path, &backup).unwrap();
        let issues =
            tauri::async_runtime::block_on(check_take_files(project.path.clone(), list_id))
                .unwrap();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].take_id, take_id);
        fs::write(&wav_path, b"not a WAV").unwrap();
        let issues =
            tauri::async_runtime::block_on(check_take_files(project.path.clone(), list_id))
                .unwrap();
        assert_eq!(issues.len(), 1);
        fs::remove_file(&wav_path).unwrap();
        fs::rename(&backup, &wav_path).unwrap();
        assert!(
            tauri::async_runtime::block_on(check_take_files(project.path, list_id))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn saved_take_warnings_survive_reopening_and_old_takes_load() {
        let temp = tempfile::tempdir().unwrap();
        let csv = temp.path().join("cues.csv");
        fs::write(&csv, "id,file\none,hello\n").unwrap();
        let project =
            create_project(temp.path().to_str().unwrap().into(), "Project".into()).unwrap();
        let project = import_csv(project.path, csv.to_str().unwrap().into(), true).unwrap();
        let list_id = project.project.lists[0].id;
        set_mapping(
            project.path.clone(),
            list_id,
            Mapping {
                id: Some(0),
                prompt: None,
                filename: Some(1),
                subfolder: None,
            },
        )
        .unwrap();
        let target = CaptureTarget {
            project_path: project.path.clone(),
            list_id,
            cue_id: "one".into(),
            subfolder: "".into(),
            filename: "hello".into(),
            suffix: TakeSuffix::default(),
            threshold_db: default_threshold(),
        };
        let id = Uuid::new_v4();
        let mut raw = prepare_take(target.clone(), id, 16_000, false).unwrap();
        for _ in 0..1600 {
            raw.write_all(&0.02_f32.to_le_bytes()).unwrap();
        }
        drop(raw);
        assert_eq!(
            finish_take(&target, id).unwrap().warnings,
            ["The take is very quiet."]
        );
        let cues = list_cues(project.path, list_id).unwrap();
        let take = &cues.cues[0].state.takes[0];
        assert_eq!(take.warnings, ["The take is very quiet."]);
        let mut old = serde_json::to_value(take).unwrap();
        old.as_object_mut().unwrap().remove("warnings");
        old.as_object_mut().unwrap().remove("warnings_acknowledged");
        let old_take = serde_json::from_value::<Take>(old).unwrap();
        assert!(old_take.warnings.is_empty());
        assert!(!old_take.warnings_acknowledged);
    }

    #[test]
    fn clearing_take_warnings_is_selective_persistent_and_atomic() {
        let temp = tempfile::tempdir().unwrap();
        let csv = temp.path().join("cues.csv");
        fs::write(&csv, "id,file\none,hello\ntwo,goodbye\n").unwrap();
        let project =
            create_project(temp.path().to_str().unwrap().into(), "Project".into()).unwrap();
        let project = import_csv(project.path, csv.to_str().unwrap().into(), true).unwrap();
        let list_id = project.project.lists[0].id;
        set_mapping(
            project.path.clone(),
            list_id,
            Mapping {
                id: Some(0),
                prompt: None,
                filename: Some(1),
                subfolder: None,
            },
        )
        .unwrap();
        let mut ids = Vec::new();
        for (cue, filename) in [("one", "hello"), ("one", "hello"), ("two", "goodbye")] {
            let target = CaptureTarget {
                project_path: project.path.clone(),
                list_id,
                cue_id: cue.into(),
                subfolder: "".into(),
                filename: filename.into(),
                suffix: TakeSuffix::default(),
                threshold_db: default_threshold(),
            };
            let id = Uuid::new_v4();
            let mut raw = prepare_take(target.clone(), id, 16_000, false).unwrap();
            for _ in 0..1600 {
                raw.write_all(&0.02_f32.to_le_bytes()).unwrap();
            }
            drop(raw);
            finish_take(&target, id).unwrap();
            ids.push(id);
        }
        let target = |cue: &str, take_id| WarningTarget {
            cue_id: cue.into(),
            take_id,
        };
        assert!(
            clear_take_warnings(
                project.path.clone(),
                list_id,
                vec![target("one", ids[0]), target("one", ids[2])],
            )
            .is_err()
        );
        assert!(
            !list_cues(project.path.clone(), list_id).unwrap().cues[0]
                .state
                .takes[0]
                .warnings_acknowledged
        );
        clear_take_warnings(
            project.path.clone(),
            list_id,
            vec![target("one", ids[0]), target("two", ids[2])],
        )
        .unwrap();
        let reopened = open_project(project.path.clone()).unwrap();
        let cues = list_cues(reopened.path, list_id).unwrap();
        assert!(cues.cues[0].state.takes[0].warnings_acknowledged);
        assert!(!cues.cues[0].state.takes[1].warnings_acknowledged);
        assert!(cues.cues[1].state.takes[0].warnings_acknowledged);
        assert_eq!(
            cues.cues[0].state.takes[0].warnings,
            ["The take is very quiet."]
        );
        assert!(
            tauri::async_runtime::block_on(check_take_files(project.path, list_id))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn exports_all_takes_only_for_chosen_cues() {
        let temp = tempfile::tempdir().unwrap();
        let csv = temp.path().join("cues.csv");
        fs::write(
            &csv,
            "id,file\none,hello\ntwo,goodbye\nthree,unflagged\nfour,empty\n",
        )
        .unwrap();
        let project =
            create_project(temp.path().to_str().unwrap().into(), "Project".into()).unwrap();
        let project = import_csv(project.path, csv.to_str().unwrap().into(), true).unwrap();
        let list_id = project.project.lists[0].id;
        set_mapping(
            project.path.clone(),
            list_id,
            Mapping {
                id: Some(0),
                prompt: None,
                filename: Some(1),
                subfolder: None,
            },
        )
        .unwrap();
        for (cue_id, filename, count) in [
            ("one", "hello", 2),
            ("two", "goodbye", 1),
            ("three", "unflagged", 2),
        ] {
            let target = CaptureTarget {
                project_path: project.path.clone(),
                list_id,
                cue_id: cue_id.into(),
                subfolder: "".into(),
                filename: filename.into(),
                suffix: TakeSuffix::default(),
                threshold_db: default_threshold(),
            };
            for _ in 0..count {
                let id = Uuid::new_v4();
                let mut raw = prepare_take(target.clone(), id, 16_000, false).unwrap();
                for _ in 0..1600 {
                    raw.write_all(&0.5_f32.to_le_bytes()).unwrap();
                }
                drop(raw);
                finish_take(&target, id).unwrap();
            }
        }
        let cues = list_cues(project.path.clone(), list_id).unwrap();
        let flagged_id = cues.cues[0].state.takes[1].id;
        set_take_selection(
            project.path.clone(),
            list_id,
            "one".into(),
            Some(flagged_id),
        )
        .unwrap();

        let flagged =
            preview_export(project.path.clone(), list_id, ExportMode::Flagged, None).unwrap();
        assert_eq!(flagged.destinations.len(), 2);
        assert!(flagged.destinations[0].ends_with("/hello.wav"));
        assert!(flagged.destinations[1].ends_with("/goodbye.wav"));
        assert_eq!(flagged.skipped, ["three", "four"]);
        assert!(flagged.identities[0].ends_with(&flagged_id.to_string()));

        let suffixed = preview_export(
            project.path.clone(),
            list_id,
            ExportMode::FlaggedNumbered,
            None,
        )
        .unwrap();
        assert!(suffixed.destinations[0].ends_with("/hello-T02.wav"));
        assert!(suffixed.destinations[1].ends_with("/goodbye-T01.wav"));
        assert_eq!(suffixed.identities, flagged.identities);
        assert_eq!(suffixed.skipped, flagged.skipped);

        let other_id = cues.cues[0].state.takes[0].id;
        set_take_selection(project.path.clone(), list_id, "one".into(), Some(other_id)).unwrap();
        assert!(
            tauri::async_runtime::block_on(export_takes(
                project.path.clone(),
                list_id,
                ExportMode::Flagged,
                None,
                audio::ExportFormat::Playwrite,
                flagged.conflicts,
                flagged.destinations,
                flagged.identities,
                flagged.skipped,
                tauri::ipc::Channel::new(|_| Ok(())),
            ))
            .is_err()
        );
        set_take_selection(
            project.path.clone(),
            list_id,
            "one".into(),
            Some(flagged_id),
        )
        .unwrap();

        let all =
            preview_export(project.path.clone(), list_id, ExportMode::Numbered, None).unwrap();
        assert_eq!(all.destinations.len(), 5);
        assert_eq!(all.skipped, ["four"]);
        let selected = vec!["two".into(), "three".into()];
        let selected_flagged = preview_export_cues(
            project.path.clone(),
            list_id,
            selected.clone(),
            ExportMode::Flagged,
        )
        .unwrap();
        assert_eq!(selected_flagged.destinations.len(), 1);
        assert!(selected_flagged.destinations[0].ends_with("/goodbye.wav"));
        assert_eq!(selected_flagged.skipped, ["three"]);
        let selected_numbered = preview_export_cues(
            project.path.clone(),
            list_id,
            selected.clone(),
            ExportMode::Numbered,
        )
        .unwrap();
        assert_eq!(selected_numbered.destinations.len(), 3);
        assert!(selected_numbered.skipped.is_empty());
        let result = tauri::async_runtime::block_on(export_selected_cues(
            project.path.clone(),
            list_id,
            selected,
            ExportMode::Flagged,
            audio::ExportFormat::Playwrite,
            selected_flagged.conflicts,
            selected_flagged.destinations,
            selected_flagged.identities,
            selected_flagged.skipped,
            tauri::ipc::Channel::new(|_| Ok(())),
        ))
        .unwrap();
        assert_eq!(result.exported, 1);
        assert_eq!(result.skipped, ["three"]);
        assert!(result.failures.is_empty());
        assert!(
            Path::new(&project.path)
                .join("Exports/cues/goodbye.wav")
                .exists()
        );
        assert!(
            !Path::new(&project.path)
                .join("Exports/cues/hello.wav")
                .exists()
        );
        let flagged =
            preview_export(project.path.clone(), list_id, ExportMode::Flagged, None).unwrap();
        let result = tauri::async_runtime::block_on(export_takes(
            project.path.clone(),
            list_id,
            ExportMode::Flagged,
            None,
            audio::ExportFormat::Playwrite,
            flagged.conflicts,
            flagged.destinations,
            flagged.identities,
            flagged.skipped,
            tauri::ipc::Channel::new(|_| Ok(())),
        ))
        .unwrap();
        assert_eq!(result.exported, 2);
        assert_eq!(result.skipped, ["three", "four"]);
        assert!(result.failures.is_empty());
        assert!(
            Path::new(&project.path)
                .join("Exports/cues/hello.wav")
                .exists()
        );
        let suffixed = preview_export_cues(
            project.path.clone(),
            list_id,
            vec!["one".into()],
            ExportMode::FlaggedNumbered,
        )
        .unwrap();
        let result = tauri::async_runtime::block_on(export_selected_cues(
            project.path.clone(),
            list_id,
            vec!["one".into()],
            ExportMode::FlaggedNumbered,
            audio::ExportFormat::Playwrite,
            suffixed.conflicts,
            suffixed.destinations,
            suffixed.identities,
            suffixed.skipped,
            tauri::ipc::Channel::new(|_| Ok(())),
        ))
        .unwrap();
        assert_eq!(result.exported, 1);
        assert!(result.failures.is_empty());
        assert!(
            Path::new(&project.path)
                .join("Exports/cues/hello-T02.wav")
                .exists()
        );
        let ids = vec!["one".to_string()];
        let preview = preview_export_cues(
            project.path.clone(),
            list_id,
            ids.clone(),
            ExportMode::Numbered,
        )
        .unwrap();
        assert_eq!(preview.destinations.len(), 2);
        assert!(
            preview
                .destinations
                .iter()
                .all(|path| path.contains("hello"))
        );
        assert!(preview.skipped.is_empty());
        let progress = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let received = progress.clone();
        let channel = tauri::ipc::Channel::new(move |message| {
            if let tauri::ipc::InvokeResponseBody::Json(json) = message {
                received
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str::<serde_json::Value>(&json).unwrap());
            }
            Ok(())
        });
        let result = tauri::async_runtime::block_on(export_selected_cues(
            project.path.clone(),
            list_id,
            ids.clone(),
            ExportMode::Numbered,
            audio::ExportFormat::Playwrite,
            preview.conflicts,
            preview.destinations,
            preview.identities,
            preview.skipped,
            channel,
        ))
        .unwrap();
        assert_eq!(result.exported, 2);
        assert!(result.failures.is_empty());
        assert!(result.progress_error.is_none());
        assert_eq!(
            *progress.lock().unwrap(),
            [
                serde_json::json!({"completed": 1, "total": 2, "exported": 1, "failed": 0}),
                serde_json::json!({"completed": 2, "total": 2, "exported": 2, "failed": 0})
            ]
        );
        fs::write(
            Path::new(&project.path).join("Recordings/cues/hello-T02.wav"),
            b"invalid wav",
        )
        .unwrap();
        let preview = preview_export_cues(
            project.path.clone(),
            list_id,
            ids.clone(),
            ExportMode::Numbered,
        )
        .unwrap();
        let progress = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let received = progress.clone();
        let channel = tauri::ipc::Channel::new(move |message| {
            if let tauri::ipc::InvokeResponseBody::Json(json) = message {
                received
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str::<serde_json::Value>(&json).unwrap());
            }
            Ok(())
        });
        let result = tauri::async_runtime::block_on(export_selected_cues(
            project.path.clone(),
            list_id,
            ids.clone(),
            ExportMode::Numbered,
            audio::ExportFormat::Playwrite,
            preview.conflicts,
            preview.destinations,
            preview.identities,
            preview.skipped,
            channel,
        ))
        .unwrap();
        assert_eq!(result.exported, 1);
        assert_eq!(result.failures.len(), 1);
        assert_eq!(
            *progress.lock().unwrap(),
            [
                serde_json::json!({"completed": 1, "total": 2, "exported": 1, "failed": 0}),
                serde_json::json!({"completed": 2, "total": 2, "exported": 1, "failed": 1})
            ]
        );
        let preview = preview_export_cues(
            project.path.clone(),
            list_id,
            ids.clone(),
            ExportMode::Numbered,
        )
        .unwrap();
        let result = tauri::async_runtime::block_on(export_selected_cues(
            project.path.clone(),
            list_id,
            ids,
            ExportMode::Numbered,
            audio::ExportFormat::Playwrite,
            preview.conflicts,
            preview.destinations,
            preview.identities,
            preview.skipped,
            tauri::ipc::Channel::new(|_| Err(std::io::Error::other("progress unavailable").into())),
        ))
        .unwrap();
        assert_eq!(result.exported, 1);
        assert_eq!(result.failures.len(), 1);
        assert!(
            result
                .progress_error
                .unwrap()
                .contains("progress unavailable")
        );
        assert!(
            !Path::new(&project.path)
                .join("Exports/cues/goodbye-T01.wav")
                .exists()
        );
    }

    #[test]
    fn exports_selected_and_numbered_takes_without_changing_sources() {
        let temp = tempfile::tempdir().unwrap();
        let csv = temp.path().join("cues.csv");
        fs::write(&csv, "id,file\none,words/hello\ntwo,words/goodbye\n").unwrap();
        let project =
            create_project(temp.path().to_str().unwrap().into(), "Project".into()).unwrap();
        let project = import_csv(project.path, csv.to_str().unwrap().into(), true).unwrap();
        let list_id = project.project.lists[0].id;
        set_mapping(
            project.path.clone(),
            list_id,
            Mapping {
                id: Some(0),
                prompt: None,
                filename: Some(1),
                subfolder: None,
            },
        )
        .unwrap();
        let target = CaptureTarget {
            project_path: project.path.clone(),
            list_id,
            cue_id: "one".into(),
            subfolder: "".into(),
            filename: "words/hello".into(),
            suffix: TakeSuffix::default(),
            threshold_db: default_threshold(),
        };
        let take_id = Uuid::new_v4();
        let mut raw = prepare_take(target.clone(), take_id, 16_000, false).unwrap();
        for frame in 0..4000 {
            let sample = if (1000..3000).contains(&frame) {
                0.5_f32
            } else {
                0.0
            };
            raw.write_all(&sample.to_le_bytes()).unwrap();
        }
        drop(raw);
        finish_take(&target, take_id).unwrap();
        let source = Path::new(&project.path).join("Recordings/cues/words/hello-T01.wav");
        let original = fs::read(&source).unwrap();
        set_take_edit(
            project.path.clone(),
            list_id,
            "one".into(),
            take_id,
            EditPoints {
                start: 800,
                fade_in_end: 900,
                fade_out_start: 3100,
                end: 3200,
            },
        )
        .unwrap();
        set_take_selection(project.path.clone(), list_id, "one".into(), Some(take_id)).unwrap();
        let destination = temp.path().join("selected");
        fs::create_dir(&destination).unwrap();
        let dest = destination.to_str().unwrap();
        let plan = export_plan(&project.path, list_id, ExportMode::Selected, Some(dest)).unwrap();
        let preview = inspect_export(&plan).unwrap();
        assert_eq!(preview.skipped, ["two"]);
        assert!(preview.destinations[0].ends_with("/words/hello.wav"));
        let result = run_export(
            &project.path,
            list_id,
            ExportMode::Selected,
            Some(dest),
            audio::ExportFormat::Playwrite,
            preview.conflicts,
            preview.destinations,
            preview.identities,
            preview.skipped,
            None,
        )
        .unwrap();
        assert_eq!(result.exported, 1);
        assert!(result.failures.is_empty());
        let exported = destination.join("words/hello.wav");
        let reader = hound::WavReader::open(&exported).unwrap();
        assert_eq!(
            (reader.spec().sample_rate, reader.spec().bits_per_sample),
            (16_000, 16)
        );
        assert!(reader.duration() < 4000);
        assert!(
            fs::read(&exported)
                .unwrap()
                .windows(3)
                .any(|value| value == b"one")
        );
        assert_eq!(fs::read(&source).unwrap(), original);

        let preview = inspect_export(
            &export_plan(&project.path, list_id, ExportMode::Selected, Some(dest)).unwrap(),
        )
        .unwrap();
        assert_eq!(preview.conflicts.len(), 1);
        assert!(
            run_export(
                &project.path,
                list_id,
                ExportMode::Selected,
                Some(dest),
                audio::ExportFormat::HighQuality,
                vec![],
                preview.destinations.clone(),
                preview.identities.clone(),
                preview.skipped.clone(),
                None,
            )
            .is_err()
        );
        let replaced = run_export(
            &project.path,
            list_id,
            ExportMode::Selected,
            Some(dest),
            audio::ExportFormat::HighQuality,
            preview.conflicts.clone(),
            preview.destinations.clone(),
            preview.identities.clone(),
            preview.skipped.clone(),
            None,
        )
        .unwrap();
        assert_eq!(replaced.exported, 1);
        assert!(replaced.failures.is_empty());
        assert_eq!(
            hound::WavReader::open(&exported)
                .unwrap()
                .spec()
                .bits_per_sample,
            24
        );
        let before = fs::read(&exported).unwrap();
        set_take_selection(project.path.clone(), list_id, "one".into(), None).unwrap();
        assert!(
            run_export(
                &project.path,
                list_id,
                ExportMode::Selected,
                Some(dest),
                audio::ExportFormat::HighQuality,
                preview.conflicts,
                preview.destinations,
                preview.identities,
                preview.skipped,
                None,
            )
            .is_err()
        );
        assert_eq!(fs::read(&exported).unwrap(), before);

        let preview = inspect_export(
            &export_plan(&project.path, list_id, ExportMode::Numbered, None).unwrap(),
        )
        .unwrap();
        assert!(preview.destinations[0].ends_with("/words/hello-T01.wav"));
        let selected_ids = vec!["one".to_string()];
        let selected_preview = preview_export_cues(
            project.path.clone(),
            list_id,
            selected_ids.clone(),
            ExportMode::Numbered,
        )
        .unwrap();
        assert_eq!(selected_preview.destinations, preview.destinations);
        assert!(selected_preview.skipped.is_empty());
        let empty_cue = preview_export_cues(
            project.path.clone(),
            list_id,
            vec!["two".into()],
            ExportMode::Numbered,
        )
        .unwrap();
        assert!(empty_cue.destinations.is_empty());
        assert_eq!(empty_cue.skipped, ["two"]);
        assert!(
            preview_export_cues(project.path.clone(), list_id, vec![], ExportMode::Numbered)
                .is_err()
        );
        assert!(
            preview_export_cues(
                project.path.clone(),
                list_id,
                vec!["missing".into()],
                ExportMode::Numbered
            )
            .is_err()
        );
        assert!(
            run_export_for_cues(
                &project.path,
                list_id,
                ExportMode::Numbered,
                None,
                audio::ExportFormat::HighQuality,
                selected_preview.conflicts.clone(),
                selected_preview.destinations.clone(),
                selected_preview.identities.clone(),
                selected_preview.skipped.clone(),
                Some(&["two".into()]),
                None,
            )
            .is_err()
        );
        let selected_result = run_export_for_cues(
            &project.path,
            list_id,
            ExportMode::Numbered,
            None,
            audio::ExportFormat::HighQuality,
            selected_preview.conflicts,
            selected_preview.destinations,
            selected_preview.identities,
            selected_preview.skipped,
            Some(&selected_ids),
            None,
        )
        .unwrap();
        assert_eq!(selected_result.exported, 1);
        let preview = inspect_export(
            &export_plan(&project.path, list_id, ExportMode::Numbered, None).unwrap(),
        )
        .unwrap();
        let result = run_export(
            &project.path,
            list_id,
            ExportMode::Numbered,
            None,
            audio::ExportFormat::HighQuality,
            preview.conflicts,
            preview.destinations,
            preview.identities,
            preview.skipped,
            None,
        )
        .unwrap();
        assert_eq!(result.exported, 1);
        let reader = hound::WavReader::open(
            Path::new(&project.path).join("Exports/cues/words/hello-T01.wav"),
        )
        .unwrap();
        assert_eq!(
            (reader.spec().sample_rate, reader.spec().bits_per_sample),
            (48_000, 24)
        );
        assert_eq!(fs::read(&source).unwrap(), original);

        set_cue_overrides(
            project.path.clone(),
            list_id,
            "one".into(),
            CueOverrides {
                filename: Some("new/hello".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let preview = preview_move_takes(project.path.clone(), list_id, "one".into()).unwrap();
        assert_eq!(preview.len(), 1);
        assert!(!preview[0].conflict);
        let destination = PathBuf::from(&preview[0].destination);
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(&destination, "do not replace").unwrap();
        assert!(move_takes(project.path.clone(), list_id, "one".into(), preview).is_err());
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_eq!(fs::read(&destination).unwrap(), b"do not replace");
        fs::remove_file(&destination).unwrap();
        let preview = preview_move_takes(project.path.clone(), list_id, "one".into()).unwrap();
        let moved = move_takes(project.path.clone(), list_id, "one".into(), preview).unwrap();
        assert_eq!(moved.moved, 1);
        assert!(moved.failures.is_empty());
        assert!(!source.exists());
        assert_eq!(fs::read(destination).unwrap(), original);
        let cues = list_cues(project.path.clone(), list_id).unwrap();
        assert_eq!(cues.cues[0].state.takes[0].path, "new/hello-T01.wav");

        let root = Path::new(&project.path);
        fs::write(root.join("Exports/cues/note.txt"), "unrecognized").unwrap();
        let candidates = cleanup_candidates(root).unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].category, "unrecognized");
        fs::write(root.join("CSV/cues.csv"), "id,file\ntwo,words/goodbye\n").unwrap();
        let candidates = cleanup_candidates(root).unwrap();
        assert!(
            candidates
                .iter()
                .any(|item| item.category == "orphaned" && item.path.ends_with("hello-T01.wav"))
        );
        assert!(
            candidates
                .iter()
                .any(|item| item.category == "unrecognized" && item.path.ends_with("note.txt"))
        );
        fs::write(
            root.join("CSV/cues.csv"),
            "id,file\none,words/hello\ntwo,words/goodbye\n",
        )
        .unwrap();
        fs::write(root.join("Exports/cues/note.txt"), "changed since preview").unwrap();
        let result =
            tauri::async_runtime::block_on(purge_exports(project.path.clone(), candidates))
                .unwrap();
        assert_eq!(result.removed, 0);
        assert_eq!(result.failures.len(), 2);
        assert!(root.join("Exports/cues/words/hello-T01.wav").exists());
        assert!(root.join("Exports/cues/note.txt").exists());
        let candidates = cleanup_candidates(root).unwrap();
        let result =
            tauri::async_runtime::block_on(purge_exports(project.path.clone(), candidates))
                .unwrap();
        assert_eq!(result.removed, 1);
        assert!(result.failures.is_empty());
        assert!(!root.join("Exports/cues/note.txt").exists());
    }

    #[test]
    fn silent_recording_stays_recoverable() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("cues.csv");
        fs::write(&source, "id,file\none,hello\n").unwrap();
        let project =
            create_project(temp.path().to_str().unwrap().into(), "Project".into()).unwrap();
        let project = import_csv(project.path, source.to_str().unwrap().into(), true).unwrap();
        let list_id = project.project.lists[0].id;
        set_mapping(
            project.path.clone(),
            list_id,
            Mapping {
                id: Some(0),
                prompt: None,
                filename: Some(1),
                subfolder: None,
            },
        )
        .unwrap();
        let target = CaptureTarget {
            project_path: project.path.clone(),
            list_id,
            cue_id: "one".into(),
            subfolder: "".into(),
            filename: "hello".into(),
            suffix: TakeSuffix::default(),
            threshold_db: default_threshold(),
        };
        let take_id = Uuid::new_v4();
        let mut prepared = prepare_take(target.clone(), take_id, 16_000, false).unwrap();
        prepared.write_all(&vec![0_u8; 6400]).unwrap();
        drop(prepared);
        assert!(
            finish_take(&target, take_id)
                .unwrap_err()
                .contains("No speech")
        );
        assert!(
            Path::new(&project.path)
                .join(format!("Recordings/cues/.pending/{take_id}.raw"))
                .exists()
        );
        assert!(
            list_cues(project.path, list_id).unwrap().cues[0]
                .state
                .takes
                .is_empty()
        );
    }

    #[test]
    fn keyboard_guards_survive_staging_and_allow_explicit_recovery() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("cues.csv");
        fs::write(&source, "id,file\none,hello\n").unwrap();
        let project =
            create_project(temp.path().to_str().unwrap().into(), "Project".into()).unwrap();
        let project = import_csv(project.path, source.to_str().unwrap().into(), true).unwrap();
        let list_id = project.project.lists[0].id;
        set_mapping(
            project.path.clone(),
            list_id,
            Mapping {
                id: Some(0),
                prompt: None,
                filename: Some(1),
                subfolder: None,
            },
        )
        .unwrap();
        let target = CaptureTarget {
            project_path: project.path.clone(),
            list_id,
            cue_id: "one".into(),
            subfolder: "".into(),
            filename: "hello".into(),
            suffix: TakeSuffix::default(),
            threshold_db: -40.0,
        };
        let id = Uuid::new_v4();
        let mut raw = prepare_take(target.clone(), id, 16_000, true).unwrap();
        for frame in 0..16_000 {
            let sample = if frame < 160 || frame >= 15_840 {
                0.8_f32
            } else {
                0.0
            };
            raw.write_all(&sample.to_le_bytes()).unwrap();
        }
        drop(raw);
        set_pending_keyboard_end(&target, id).unwrap();
        assert!(finish_take(&target, id).unwrap_err().contains("No speech"));
        let pending = &list_cues(project.path.clone(), list_id).unwrap().cues[0]
            .state
            .pending[0];
        assert!(pending.keyboard_start && pending.keyboard_end);
        prepare_retry(&target, id, -40.0, true).unwrap();
        finish_take(&target, id).unwrap();
        let take = &list_cues(project.path, list_id).unwrap().cues[0]
            .state
            .takes[0];
        assert_eq!(take.frames, 16_000);
        assert_eq!(take.edit.start, 0);
        assert_eq!(take.edit.end, 16_000);
    }
}
