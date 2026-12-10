mod material;
mod lab_pbr;
mod container;
mod content;
mod domain;
mod model;
mod bbmodel;
mod exporter;
mod placement;
mod train_preview;
mod model_pose;
#[cfg(test)]
mod workflow_tests;

use container::{has_project_magic, is_project_path, Container, ContentEntry};
use content::{append_document, check_revision, commit_edit, entry_index, next_revision, read_document, write_document, ContentDocument, RevisionCheck};
use domain::{AssetDefinition, AssetDependency, MaterialBinding, ModelLayer, EyeCandyDefinition, RailDefinition, SignDefinition, TrainDefinition};
use model::ImportAnalysis;
use exporter::{ExportOptions, ExportReport, ValidationIssue};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectSummary {
    name: String,
    path: String,
    last_opened: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectData {
    name: String,
    namespace: String,
    description: String,
    content: Vec<ContentEntry>,
    path: String,
    recovered: bool,
}

struct ProjectSession {
    container: Container,
    preview_cache: PreviewCache,
}

const PREVIEW_CACHE_MAX_BYTES: usize = 64 * 1024 * 1024;
const PREVIEW_CACHE_MAX_ENTRIES: usize = 16;

#[derive(Default)]
struct PreviewCache {
    entries: VecDeque<(String, Vec<u8>)>,
    bytes: usize,
}

impl PreviewCache {
    fn get(&mut self, key: &str) -> Option<Vec<u8>> {
        let index = self.entries.iter().position(|(cached, _)| cached == key)?;
        let entry = self.entries.remove(index)?;
        let result = entry.1.clone();
        self.entries.push_back(entry);
        Some(result)
    }

    fn insert(&mut self, key: String, value: Vec<u8>) {
        if value.len() > PREVIEW_CACHE_MAX_BYTES { return; }
        self.bytes += value.len();
        self.entries.push_back((key, value));
        while self.bytes > PREVIEW_CACHE_MAX_BYTES || self.entries.len() > PREVIEW_CACHE_MAX_ENTRIES {
            if let Some((_, evicted)) = self.entries.pop_front() { self.bytes -= evicted.len(); }
        }
    }
}

#[derive(Default)]
struct AppState {
    active: Mutex<Option<ProjectSession>>,
    pending_paths: Mutex<VecDeque<PathBuf>>,
}

fn project_path_from_arguments<I, S>(arguments: I) -> Option<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    arguments
        .into_iter()
        .map(|value| PathBuf::from(value.as_ref()))
        .find_map(|path| {
            if path.is_file() && is_project_path(&path) && has_project_magic(&path) {
                path.canonicalize().ok()
            } else {
                None
            }
        })
}

fn queue_project_path(app: &AppHandle, path: PathBuf) {
    if let Ok(mut pending) = app.state::<AppState>().pending_paths.lock() {
        if !pending.iter().any(|queued| paths_equal(queued, &path)) {
            pending.push_back(path.clone());
        }
    }
    let _ = app.emit("open-project-file", path.to_string_lossy().into_owned());
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}
fn lock_error() -> String {
    "The project session is unavailable.".into()
}

fn project_data(container: &Container) -> ProjectData {
    ProjectData {
        name: container.index.name.clone(),
        namespace: container.index.namespace.clone(),
        description: container.index.description.clone(),
        content: container.index.content.clone(),
        path: container.path().to_string_lossy().into_owned(),
        recovered: container.recovered,
    }
}

fn project_summary(container: &Container) -> ProjectSummary {
    ProjectSummary {
        name: container.index.name.clone(),
        path: container.path().to_string_lossy().into_owned(),
        last_opened: now_ms(),
    }
}

fn validate_project_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 80 || name.chars().any(char::is_control) {
        Err("Enter a project name up to 80 characters.".into())
    } else {
        Ok(name)
    }
}

fn validate_resource_id(value: &str) -> Result<&str, String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 80 || !value.chars().all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || matches!(character, '_' | '-' | '.')) {
        Err("Use lowercase letters, numbers, dots, underscores, or hyphens for the export ID.".into())
    } else { Ok(value) }
}

fn read_asset(container: &mut Container, id: &str) -> Result<AssetDefinition, String> {
    let hash = container.index.assets.get(id).cloned().ok_or_else(|| "The selected model asset no longer exists.".to_string())?;
    serde_json::from_slice(&container.read_blob(&hash)?).map_err(|e| format!("Invalid model asset: {e}"))
}

fn media_type(path: &Path) -> &'static str {
    match path.extension().and_then(|value| value.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "webp" => "image/webp", "obj" => "model/obj",
        "mtl" => "model/mtl", "fbx" => "model/vnd.fbx", "mqo" => "model/vnd.mqo", "bbmodel" => "model/vnd.blockbench+json", _ => "application/octet-stream",
    }
}

fn recent_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("recent-projects.json"))
}

fn save_recent(app: &AppHandle, recent: &[ProjectSummary]) -> Result<(), String> {
    fs::write(
        recent_path(app)?,
        serde_json::to_vec_pretty(recent).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn read_recent(app: &AppHandle) -> Result<Vec<ProjectSummary>, String> {
    let path = recent_path(app)?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut recent: Vec<ProjectSummary> = serde_json::from_str(&content).unwrap_or_default();
    recent.retain(|item| {
        let project = Path::new(&item.path);
        project.is_file() && is_project_path(project) && has_project_magic(project)
    });
    recent.truncate(30);
    save_recent(app, &recent)?;
    Ok(recent)
}

fn remember(app: &AppHandle, project: ProjectSummary) -> Result<ProjectSummary, String> {
    let mut recent = read_recent(app)?;
    recent.retain(|item| !paths_equal(Path::new(&item.path), Path::new(&project.path)));
    recent.insert(0, project.clone());
    recent.truncate(30);
    save_recent(app, &recent)?;
    Ok(project)
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        let left = left.canonicalize().unwrap_or_else(|_| left.to_path_buf());
        let right = right.canonicalize().unwrap_or_else(|_| right.to_path_buf());
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

fn replace_active(state: &AppState, next: Container) -> Result<ProjectData, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    if let Some(current) = active.as_mut() {
        current.container.flush()?;
    }
    let data = project_data(&next);
    *active = Some(ProjectSession { container: next, preview_cache: PreviewCache::default() });
    Ok(data)
}

#[tauri::command]
fn list_recent_projects(app: AppHandle) -> Result<Vec<ProjectSummary>, String> {
    read_recent(&app)
}

#[tauri::command]
fn reveal_project_in_file_manager(path: String) -> Result<(), String> {
    let project = Path::new(&path);
    if !is_project_path(project) || !project.is_file() {
        return Err("Project file is missing.".into());
    }
    tauri_plugin_opener::reveal_item_in_dir(project).map_err(|error| error.to_string())
}

#[tauri::command]
fn remove_recent_project(app: AppHandle, path: String) -> Result<(), String> {
    let mut recent = read_recent(&app)?;
    recent.retain(|item| !paths_equal(Path::new(&item.path), Path::new(&path)));
    save_recent(&app, &recent)
}

#[tauri::command]
fn create_project(
    app: AppHandle,
    state: State<AppState>,
    path: String,
    name: String,
) -> Result<ProjectData, String> {
    let name = validate_project_name(&name)?;
    let container = Container::create(Path::new(&path), name)?;
    let summary = project_summary(&container);
    let data = replace_active(&state, container)?;
    remember(&app, summary)?;
    Ok(data)
}

#[tauri::command]
fn open_project(
    app: AppHandle,
    state: State<AppState>,
    path: String,
) -> Result<ProjectData, String> {
    let requested = Path::new(&path);
    {
        let mut active = state.active.lock().map_err(|_| lock_error())?;
        if let Some(current) = active.as_mut() {
            if paths_equal(current.container.path(), requested) {
                current.container.flush()?;
                let data = project_data(&current.container);
                remember(&app, project_summary(&current.container))?;
                return Ok(data);
            }
        }
    }
    let container = Container::open(requested)?;
    let summary = project_summary(&container);
    let data = replace_active(&state, container)?;
    remember(&app, summary)?;
    Ok(data)
}

#[tauri::command]
fn get_active_project(state: State<AppState>) -> Result<Option<ProjectData>, String> {
    let active = state.active.lock().map_err(|_| lock_error())?;
    Ok(active
        .as_ref()
        .map(|session| project_data(&session.container)))
}

#[tauri::command(async)]
fn legacy_train_slots(
    length: f64,
    count: u32,
    carriages: Vec<train_preview::LegacyCarriage>,
    asset_parts: std::collections::BTreeMap<String, Vec<String>>,
) -> Result<tauri::ipc::Response, String> {
    let slots = train_preview::arrange_legacy_slots(length, count, &carriages, &asset_parts);
    let bytes = serde_json::to_vec(&slots).map_err(|err| err.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command(async)]
fn resolve_preview_poses(layers: Vec<model_pose::PreviewPoseInput>) -> Result<Vec<model_pose::PreviewPose>, String> {
    layers.into_iter().map(model_pose::resolve_preview_pose).collect::<Result<_, _>>()
        .map_err(|_| "previewModelTransformInvalid".into())
}

#[tauri::command]
fn create_sign(state: State<AppState>, name: String, export_id: String) -> Result<ContentEntry, String> {
    let mut active = state.active.lock().map_err(|e| e.to_string())?;
    let container = &mut active.as_mut().ok_or("No project is open.")?.container;
    let name = validate_project_name(&name)?.to_string();
    let base = validate_resource_id(&export_id)?.to_string();
    let signs = content::load_for_export::<SignDefinition>(container)?;
    let export_id = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}_{n}")))
        .find(|id| signs.iter().all(|sign| sign.export_id != *id)).unwrap();
    let sign = SignDefinition {
        id: Uuid::new_v4().to_string(), revision: 1, name, export_id, texture_hash: None,
        custom_text: String::new(), flip_custom_text: false, flip_texture: false,
        small: false, background_color: String::new(),
    };
    commit_edit(container, |container| append_document(container, &sign))
}

#[tauri::command]
fn get_sign(state: State<AppState>, sign_id: String) -> Result<SignDefinition, String> {
    let mut active = state.active.lock().map_err(|e| e.to_string())?;
    let container = &mut active.as_mut().ok_or("No project is open.")?.container;
    let index = entry_index::<SignDefinition>(container, &sign_id)?;
    read_document(container, index)
}

#[tauri::command]
fn update_sign(state: State<AppState>, mut sign: SignDefinition, expected_revision: u64) -> Result<SignDefinition, String> {
    let mut active = state.active.lock().map_err(|e| e.to_string())?;
    let container = &mut active.as_mut().ok_or("No project is open.")?.container;
    let index = entry_index::<SignDefinition>(container, &sign.id)?;
    let current = read_document::<SignDefinition>(container, index)?;
    check_revision(&current, Some(expected_revision), RevisionCheck::Save)?;
    sign.name = validate_project_name(&sign.name)?.to_string();
    sign.export_id = validate_resource_id(&sign.export_id)?.to_string();
    if content::load_for_export::<SignDefinition>(container)?.iter()
        .any(|other| other.id != sign.id && other.export_id == sign.export_id) {
        return Err("A sign with this export ID already exists.".into());
    }
    sign.revision = next_revision(&current)?;
    commit_edit(container, |container| write_document(container, index, &sign))?;
    Ok(sign)
}

#[tauri::command]
fn delete_sign(state: State<AppState>, sign_id: String) -> Result<(), String> {
    let mut active = state.active.lock().map_err(|e| e.to_string())?;
    let container = &mut active.as_mut().ok_or("No project is open.")?.container;
    let index = entry_index::<SignDefinition>(container, &sign_id)?;
    commit_edit(container, |container| { container.index.content.remove(index); Ok(()) })
}

fn create_eye_candy_into(container: &mut Container, name: &str, export_id: &str) -> Result<ContentEntry, String> {
    let name = name.trim(); validate_project_name(name)?; let export_id = validate_resource_id(export_id)?;
    if container.index.content.iter().any(|entry| entry.kind == "eye_candy" && entry.name.eq_ignore_ascii_case(name)) { return Err("An eye candy with this name already exists.".into()); }
    for existing in exporter::load_eye_candies(container)? {
        if existing.export_id == export_id { return Err("An eye candy with this export ID already exists.".into()); }
    }
    let eye_candy = EyeCandyDefinition::new(name, export_id);
    commit_edit(container, |container| append_document(container, &eye_candy))
}

#[tauri::command]
fn create_eye_candy(state: State<AppState>, name: String, export_id: String) -> Result<ContentEntry, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    create_eye_candy_into(&mut active.as_mut().ok_or("No project is open.")?.container, &name, &export_id)
}

#[tauri::command]
fn get_eye_candy(state: State<AppState>, eye_candy_id: String) -> Result<EyeCandyDefinition, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let container = &mut active.as_mut().ok_or("No project is open.")?.container;
    let index = entry_index::<EyeCandyDefinition>(container, &eye_candy_id)?; read_document::<EyeCandyDefinition>(container, index)
}

fn update_eye_candy_into(container: &mut Container, mut eye_candy: EyeCandyDefinition, expected_revision: u64) -> Result<EyeCandyDefinition, String> {
    if eye_candy.models.len() > 1 { return Err("Eye candy can use only one model. Import or choose a replacement model.".into()); }
    eye_candy.name = validate_project_name(&eye_candy.name)?.to_string(); eye_candy.export_id = validate_resource_id(&eye_candy.export_id)?.to_string();
    if eye_candy.color.len() != 6 || !eye_candy.color.chars().all(|c| c.is_ascii_hexdigit()) { return Err("Eye candy color must contain six hexadecimal digits.".into()); }
    let index = entry_index::<EyeCandyDefinition>(container, &eye_candy.id)?;
    let current = read_document::<EyeCandyDefinition>(container, index)?;
    check_revision(&current, Some(expected_revision), RevisionCheck::Save)?;
    if container.index.content.iter().enumerate().any(|(position, entry)| position != index && entry.kind == "eye_candy" && entry.name.eq_ignore_ascii_case(&eye_candy.name)) { return Err("An eye candy with this name already exists.".into()); }
    for existing in exporter::load_eye_candies(container)? {
        if existing.id != eye_candy.id && existing.export_id == eye_candy.export_id { return Err("An eye candy with this export ID already exists.".into()); }
    }
    for layer in &eye_candy.models {
        if !layer.part_rules.is_empty() {
            return Err("Train placement rules cannot be applied to eye candy models.".into());
        }
        validate_static_layer::<EyeCandyDefinition>(container, layer, "An eye candy material references an invalid texture.")?;
    }
    eye_candy.revision = next_revision(&current)?;
    commit_edit(container, |container| write_document(container, index, &eye_candy))?;
    Ok(eye_candy)
}

#[tauri::command]
fn update_eye_candy(state: State<AppState>, eye_candy: EyeCandyDefinition, expected_revision: u64) -> Result<EyeCandyDefinition, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    update_eye_candy_into(&mut active.as_mut().ok_or("No project is open.")?.container, eye_candy, expected_revision)
}

fn validate_layer_asset<D: ContentDocument>(container: &Container, layer: &ModelLayer) -> Result<(), String> {
    if !container.index.assets.contains_key(&layer.asset_id) {
        return Err(format!("A model referenced by this {} is missing from the Asset Library.", D::LABEL.to_ascii_lowercase()));
    }
    Ok(())
}

fn validate_static_layer<D: ContentDocument>(container: &mut Container, layer: &ModelLayer, invalid_texture: &str) -> Result<(), String> {
    layer.transform.validate()?;
    validate_layer_asset::<D>(container, layer)?;
    for transform in layer.part_transforms.values() { transform.validate()?; }
    for binding in &layer.material_bindings {
        binding.properties.validate()?;
        for hash in binding.texture_hashes() {
            let bytes = container.read_blob(hash)?;
            image::load_from_memory(&bytes).map_err(|_| invalid_texture.to_string())?;
        }
    }
    Ok(())
}

fn remove_content_entry(container: &mut Container, index: usize) -> Result<(), String> {
    commit_edit(container, |container| {
        container.index.content.remove(index);
        Ok(())
    })
}

fn delete_eye_candy_from(container: &mut Container, eye_candy_id: &str) -> Result<(), String> {
    let index = entry_index::<EyeCandyDefinition>(container, eye_candy_id)?;
    remove_content_entry(container, index)
}

#[tauri::command]
fn delete_eye_candy(state: State<AppState>, eye_candy_id: String) -> Result<(), String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    delete_eye_candy_from(&mut active.as_mut().ok_or("No project is open.")?.container, &eye_candy_id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EyeCandyImportResult {
    eye_candy: EyeCandyDefinition,
    asset: AssetDefinition,
    materials: Vec<model::ModelMaterial>,
}

fn replace_layer_asset(layer: &mut ModelLayer, asset: &AssetDefinition, materials: &[model::ModelMaterial]) {
    let parts: std::collections::HashSet<_> = asset.parts.iter().map(|part| &part.id).collect();
    let material_ids: std::collections::HashSet<_> = materials.iter().map(|material| &material.id).collect();
    layer.asset_id.clone_from(&asset.id);
    layer.material_bindings.retain(|binding| material_ids.contains(&binding.material_id));
    layer.hidden_parts.retain(|id| parts.contains(id));
    layer.part_transforms.retain(|id, _| parts.contains(id));
    layer.mtr4_parts.retain(|id, _| parts.contains(id));
    layer.part_render_stages.retain(|id, _| parts.contains(id));
    layer.part_rules.retain(|id, _| parts.contains(id));
    layer.door_animations.retain(|id, _| parts.contains(id));
}

fn import_eye_candy_model_into(container: &mut Container, eye_candy_id: &str, path: &Path, dependency_overrides: &std::collections::BTreeMap<String, String>, expected_revision: u64) -> Result<EyeCandyImportResult, String> {
    edit_eye_candy_model(container, eye_candy_id, expected_revision, RevisionCheck::Import, |container| {
        import_model_asset_into(container, path, dependency_overrides)
    })
}

fn edit_eye_candy_model(
    container: &mut Container,
    eye_candy_id: &str,
    expected_revision: u64,
    revision_check: RevisionCheck,
    load_asset: impl FnOnce(&mut Container) -> Result<AssetDefinition, String>,
) -> Result<EyeCandyImportResult, String> {
    let index = entry_index::<EyeCandyDefinition>(container, eye_candy_id)?;
    let mut eye_candy = read_document::<EyeCandyDefinition>(container, index)?;
    check_revision(&eye_candy, Some(expected_revision), revision_check)?;
    eye_candy.revision = next_revision(&eye_candy)?;
    commit_edit(container, |container| {
        let mut asset = load_asset(container)?;
        let document = read_model_document(container, &asset)?;
        enrich_model_asset(container, &mut asset, &document)?;
        let layer = if let Some(previous) = eye_candy.models.first() {
            let mut layer = previous.clone();
            replace_layer_asset(&mut layer, &asset, &document.materials);
            layer.name.clone_from(&asset.name);
            layer.part_rules.clear();
            layer.door_animations.clear();
            layer
        } else {
            new_model_layer(&asset)
        };
        validate_static_layer::<EyeCandyDefinition>(container, &layer, "An eye candy material references an invalid texture.")?;
        eye_candy.models = vec![layer];
        write_document(container, index, &eye_candy)?;
        Ok(EyeCandyImportResult { eye_candy, asset, materials: document.materials })
    })
}

#[tauri::command(async)]
fn import_eye_candy_model(state: State<AppState>, eye_candy_id: String, path: String, dependency_overrides: std::collections::BTreeMap<String, String>, expected_revision: u64) -> Result<EyeCandyImportResult, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    import_eye_candy_model_into(&mut active.as_mut().ok_or("No project is open.")?.container, &eye_candy_id, Path::new(&path), &dependency_overrides, expected_revision)
}

#[tauri::command(async)]
fn attach_eye_candy_model(state: State<AppState>, eye_candy_id: String, asset_id: String, expected_revision: u64) -> Result<EyeCandyImportResult, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let container = &mut active.as_mut().ok_or("No project is open.")?.container;
    edit_eye_candy_model(container, &eye_candy_id, expected_revision, RevisionCheck::Save, |container| read_asset(container, &asset_id))
}

fn create_rail_into(container: &mut Container, name: &str, export_id: &str) -> Result<ContentEntry, String> {
    let name = name.trim(); validate_project_name(name)?; let export_id = validate_resource_id(export_id)?;
    if container.index.content.iter().any(|entry| entry.kind == "rail" && entry.name.eq_ignore_ascii_case(name)) { return Err("A rail with this name already exists.".into()); }
    let rail = RailDefinition::new(name, export_id);
    commit_edit(container, |container| append_document(container, &rail))
}

#[tauri::command]
fn create_rail(state: State<AppState>, name: String, export_id: String) -> Result<ContentEntry, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    create_rail_into(&mut active.as_mut().ok_or("No project is open.")?.container, &name, &export_id)
}

#[tauri::command]
fn get_rail(state: State<AppState>, rail_id: String) -> Result<RailDefinition, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let container = &mut active.as_mut().ok_or("No project is open.")?.container;
    let index = entry_index::<RailDefinition>(container, &rail_id)?; read_document::<RailDefinition>(container, index)
}

fn update_rail_into(container: &mut Container, mut rail: RailDefinition, expected_revision: u64) -> Result<RailDefinition, String> {
    rail.name = validate_project_name(&rail.name)?.to_string(); rail.export_id = validate_resource_id(&rail.export_id)?.to_string();
    if !rail.repeat_interval.is_finite() || rail.repeat_interval <= 0.0 || rail.repeat_interval > 100.0 { return Err("Rail repeat interval must be greater than zero and at most 100 metres.".into()); }
    let index = entry_index::<RailDefinition>(container, &rail.id)?;
    let current = read_document::<RailDefinition>(container, index)?;
    check_revision(&current, Some(expected_revision), RevisionCheck::Save)?;
    if container.index.content.iter().enumerate().any(|(position, entry)| position != index && entry.kind == "rail" && entry.name.eq_ignore_ascii_case(&rail.name)) { return Err("A rail with this name already exists.".into()); }
    for layer in &rail.models {
        validate_static_layer::<RailDefinition>(container, layer, "A rail material references an invalid texture.")?;
    }
    rail.revision = next_revision(&current)?;
    commit_edit(container, |container| write_document(container, index, &rail))?;
    Ok(rail)
}

#[tauri::command]
fn update_rail(state: State<AppState>, rail: RailDefinition, expected_revision: u64) -> Result<RailDefinition, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    update_rail_into(&mut active.as_mut().ok_or("No project is open.")?.container, rail, expected_revision)
}

#[tauri::command]
fn delete_rail(state: State<AppState>, rail_id: String) -> Result<(), String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let container = &mut active.as_mut().ok_or("No project is open.")?.container;
    let index = entry_index::<RailDefinition>(container, &rail_id)?;
    remove_content_entry(container, index)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RailImportResult { rail: RailDefinition, asset: AssetDefinition }

fn import_rail_model_into(container: &mut Container, rail_id: &str, path: &Path, dependency_overrides: &std::collections::BTreeMap<String, String>, expected_revision: u64) -> Result<RailImportResult, String> {
    let index = entry_index::<RailDefinition>(container, rail_id)?;
    let mut rail = read_document::<RailDefinition>(container, index)?;
    check_revision(&rail, Some(expected_revision), RevisionCheck::Import)?;
    rail.revision = next_revision(&rail)?;
    commit_edit(container, |container| {
        let asset = import_model_asset_into(container, path, dependency_overrides)?;
        rail.models.push(new_model_layer(&asset));
        write_document(container, index, &rail)?;
        Ok(RailImportResult { rail, asset })
    })
}

#[tauri::command(async)]
fn import_rail_model(state: State<AppState>, rail_id: String, path: String, dependency_overrides: std::collections::BTreeMap<String, String>, expected_revision: u64) -> Result<RailImportResult, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    import_rail_model_into(&mut active.as_mut().ok_or("No project is open.")?.container, &rail_id, Path::new(&path), &dependency_overrides, expected_revision)
}

#[tauri::command(async)]
fn import_default_rail_model(app: AppHandle, state: State<AppState>, rail_id: String, expected_revision: u64) -> Result<RailImportResult, String> {
    #[cfg(debug_assertions)]
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../public/models/rail.obj");
    #[cfg(not(debug_assertions))]
    let path = app.path().resolve("models/rail.obj", tauri::path::BaseDirectory::Resource).map_err(|e| e.to_string())?;
    #[cfg(debug_assertions)] let _ = app;
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    import_rail_model_into(&mut active.as_mut().ok_or("No project is open.")?.container, &rail_id, &path, &Default::default(), expected_revision)
}

#[tauri::command]
fn create_train(state: State<AppState>, name: String, export_id: String) -> Result<ContentEntry, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 80 {
        return Err("Enter a train name up to 80 characters.".into());
    }
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active
        .as_mut()
        .ok_or_else(|| "Open a project before creating content.".to_string())?;
    let export_id = validate_resource_id(&export_id)?;
    if session.container.index.content.iter().any(|entry| entry.kind == "train" && entry.name.eq_ignore_ascii_case(name)) { return Err("A train with this name already exists.".into()); }
    let train = TrainDefinition::new(name, export_id);
    let entry = commit_edit(&mut session.container, |container| append_document(container, &train))?;
    if session.container.should_compact().unwrap_or(false) {
        let _ = session.container.compact();
    }
    Ok(entry)
}

#[tauri::command]
fn get_train(state: State<AppState>, train_id: String) -> Result<TrainDefinition, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or_else(|| "Open a project before editing a train.".to_string())?;
    let index = entry_index::<TrainDefinition>(&session.container, &train_id)?;
    read_document::<TrainDefinition>(&mut session.container, index)
}

fn write_train_and_references(
    container: &mut Container,
    index: usize,
    train: &TrainDefinition,
    previous: &TrainDefinition,
) -> Result<(), String> {
    let changed: Vec<_> = train.carriages.iter().filter(|car| car.shared_id.is_some() &&
        previous.carriages.iter().find(|old| old.id == car.id) != Some(*car)).collect();
    if !changed.is_empty() {
        for other_index in 0..container.index.content.len() {
            if other_index == index || container.index.content[other_index].kind != TrainDefinition::KIND { continue; }
            let mut other = read_document::<TrainDefinition>(container, other_index)?;
            let mut dirty = false;
            for target in &mut other.carriages {
                let Some(source) = changed.iter().find(|car| car.shared_id.as_deref() == Some(target.shared_id.as_deref().unwrap_or(&target.id))) else { continue; };
                let mut updated = (*source).clone();
                updated.id.clone_from(&target.id);
                updated.export_id.clone_from(&target.export_id);
                updated.placement.clone_from(&target.placement);
                for layer in updated.body_models.iter_mut().chain(&mut updated.bogie_1_models).chain(&mut updated.bogie_2_models) {
                    layer.part_rules.clear();
                    if let Some(old) = target.model_layers().find(|old| old.id == layer.id) {
                        layer.part_rules.clone_from(&old.part_rules);
                        if layer.asset_id != old.asset_id && !layer.part_rules.is_empty() {
                            let asset = read_asset(container, &layer.asset_id)?;
                            layer.part_rules.retain(|id, _| asset.parts.iter().any(|part| &part.id == id));
                        }
                    }
                }
                if &updated != target {
                    dirty = true;
                    *target = updated;
                }
            }
            if dirty {
                other.revision = next_revision(&other)?;
                write_document(container, other_index, &other)?;
            }
        }
    }
    write_document(container, index, train)
}

#[tauri::command]
fn update_train(state: State<AppState>, mut train: TrainDefinition, expected_revision: u64) -> Result<TrainDefinition, String> {
    validate_project_name(&train.name)?; validate_resource_id(&train.export_id)?;
    for carriage in &train.carriages {
        for door in carriage.body_models.iter().flat_map(|layer| layer.door_animations.values()) {
            door.validate()?;
        }
        if carriage.bogie_1_models.iter().chain(&carriage.bogie_2_models).any(|layer| !layer.door_animations.is_empty()) {
            return Err("Door animations must be assigned to carriage body parts.".into());
        }
        for layer in carriage.model_layers() {
            layer.transform.validate()?;
            for binding in &layer.material_bindings { binding.properties.validate()?; }
            for transform in layer.part_transforms.values() { transform.validate()?; }
        }
    }
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or_else(|| "Open a project before editing a train.".to_string())?;
    let index = entry_index::<TrainDefinition>(&session.container, &train.id)?;
    let current = read_document::<TrainDefinition>(&mut session.container, index)?;
    check_revision(&current, Some(expected_revision), RevisionCheck::Save)?;
    for carriage in &train.carriages {
        for layer in carriage.model_layers() {
            validate_layer_asset::<TrainDefinition>(&session.container, layer)?;
        }
    }
    if session.container.index.content.iter().enumerate().any(|(position, entry)| position != index && entry.kind == "train" && entry.name.eq_ignore_ascii_case(&train.name)) { return Err("A train with this name already exists.".into()); }
    train.revision = next_revision(&current)?;
    commit_edit(&mut session.container, |container| write_train_and_references(container, index, &train, &current))?;
    Ok(train)
}

#[tauri::command]
fn delete_train(state: State<AppState>, train_id: String) -> Result<(), String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or_else(|| "Open a project before deleting a train.".to_string())?;
    let index = entry_index::<TrainDefinition>(&session.container, &train_id)?;
    remove_content_entry(&mut session.container, index)
}

#[tauri::command(async)]
fn analyze_model_import(path: String, dependency_overrides: std::collections::BTreeMap<String, String>) -> Result<ImportAnalysis, String> {
    let path = Path::new(&path); if !path.is_file() { return Err("Choose an existing model file.".into()); }
    model::analyze(path, &dependency_overrides)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelImportResult {
    train: TrainDefinition,
    asset: AssetDefinition,
    materials: Vec<model::ModelMaterial>,
    layer_id: String,
}

struct TrainModelTarget<'a> {
    train_id: &'a str,
    carriage_id: &'a str,
    slot: &'a str,
    replace_layer_id: Option<&'a str>,
}

#[tauri::command(async)]
fn import_model(state: State<AppState>, train_id: String, carriage_id: String, slot: String, path: String, dependency_overrides: std::collections::BTreeMap<String, String>, expected_revision: Option<u64>, replace_layer_id: Option<String>) -> Result<ModelImportResult, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or("Open a project before importing a model.")?;
    let target = TrainModelTarget { train_id: &train_id, carriage_id: &carriage_id, slot: &slot, replace_layer_id: replace_layer_id.as_deref() };
    import_model_into(&mut session.container, target, &path, &dependency_overrides, expected_revision)
}

fn import_model_into(container: &mut Container, target: TrainModelTarget<'_>, path: &str, dependency_overrides: &std::collections::BTreeMap<String, String>, expected_revision: Option<u64>) -> Result<ModelImportResult, String> {
    edit_train_model(container, target, expected_revision, RevisionCheck::Import, |container| {
        import_model_asset_into(container, Path::new(path), dependency_overrides)
    })
}

fn edit_train_model(
    container: &mut Container,
    target: TrainModelTarget<'_>,
    expected_revision: Option<u64>,
    revision_check: RevisionCheck,
    load_asset: impl FnOnce(&mut Container) -> Result<AssetDefinition, String>,
) -> Result<ModelImportResult, String> {
    let index = entry_index::<TrainDefinition>(container, target.train_id)?;
    let mut train = read_document::<TrainDefinition>(container, index)?;
    check_revision(&train, expected_revision, revision_check)?;
    let previous = train.clone();
    train.revision = next_revision(&train)?;
    let (asset, materials, layer_id) = commit_edit(container, |container| {
        let carriage = train.carriages.iter_mut().find(|item| item.id == target.carriage_id)
            .ok_or("The selected carriage no longer exists.")?;
        let layers = match target.slot {
            "body" => &mut carriage.body_models,
            "bogie1" => &mut carriage.bogie_1_models,
            "bogie2" => &mut carriage.bogie_2_models,
            _ => return Err("Choose a valid carriage model slot.".into()),
        };
        let replace_index = target.replace_layer_id.map(|id| {
            layers.iter().position(|layer| layer.id == id).ok_or("modelLayerMissing")
        }).transpose()?;
        let mut asset = load_asset(container)?;
        let document = read_model_document(container, &asset)?;
        enrich_model_asset(container, &mut asset, &document)?;
        let layer_id = if let Some(index) = replace_index {
            let layer = &mut layers[index];
            replace_layer_asset(layer, &asset, &document.materials);
            if target.slot != "body" { layer.door_animations.clear(); }
            layer.id.clone()
        } else {
            let layer = new_model_layer(&asset);
            let id = layer.id.clone();
            layers.push(layer);
            id
        };
        write_train_and_references(container, index, &train, &previous)?;
        Ok((asset, document.materials, layer_id))
    })?;
    Ok(ModelImportResult { train, asset, materials, layer_id })
}

fn new_model_layer(asset: &AssetDefinition) -> ModelLayer {
    ModelLayer { id: Uuid::new_v4().to_string(), name: asset.name.clone(), asset_id: asset.id.clone(), flip_texture_v: false, visible: true, material_bindings: Vec::new(), part_rules: Default::default(), hidden_parts: Vec::new(), transform: Default::default(), part_transforms: Default::default(), render_stage: Default::default(), part_render_stages: Default::default(), door_animations: Default::default(), mtr4_parts: Default::default(), gangway: None, barrier: None }
}

fn import_model_asset_into(container: &mut Container, path: &Path, dependency_overrides: &std::collections::BTreeMap<String, String>) -> Result<AssetDefinition, String> {
    if !path.is_file() { return Err("Choose an existing model file.".into()); }
    let (document, referenced_files, embedded_dependencies) = model::parse_with_dependencies(path, dependency_overrides)?;
    let source = fs::read(path).map_err(|e| e.to_string())?; let source_hash = container.put_blob(&source, media_type(path))?;
    let mut dependencies = Vec::new();
    for referenced in referenced_files {
        let name = referenced.file_name().and_then(|value| value.to_str()).unwrap_or("dependency").to_string();
        let resolved = if referenced.exists() { referenced } else { dependency_overrides.get(&name).map(PathBuf::from).ok_or_else(|| format!("Locate the missing model dependency: {name}"))? };
        let bytes = fs::read(&resolved).map_err(|e| format!("Unable to read {name}: {e}"))?; let hash = container.put_blob(&bytes, media_type(&resolved))?;
        if media_type(&resolved).starts_with("image/") {
            remember_texture_dimensions(container, &hash, &bytes)?;
            container.index.texture_names.entry(hash.clone()).or_insert_with(|| name.clone());
        }
        dependencies.push(AssetDependency { name, hash, media_type: media_type(&resolved).into() });
    }
    for (name, bytes) in embedded_dependencies {
        if dependencies.iter().any(|dependency| dependency.name.eq_ignore_ascii_case(&name)) { continue; }
        let hash = container.put_blob(&bytes, media_type(Path::new(&name)))?;
        if media_type(Path::new(&name)).starts_with("image/") {
            remember_texture_dimensions(container, &hash, &bytes)?;
            container.index.texture_names.entry(hash.clone()).or_insert_with(|| name.clone());
        }
        dependencies.push(AssetDependency { name: name.clone(), hash, media_type: media_type(Path::new(&name)).into() });
    }
    for hash in container.index.assets.values().cloned().collect::<Vec<_>>() {
        let mut existing: AssetDefinition = serde_json::from_slice(&container.read_blob(&hash)?).map_err(|e| e.to_string())?;
        if existing.source_hash == source_hash && existing.dependencies == dependencies {
            annotate_asset_obj_groups(&mut existing, &source);
            return Ok(existing);
        }
    }
    let document_hash = container.put_blob(&rmp_serde::to_vec_named(&document).map_err(|e| e.to_string())?, "application/vnd.mtrpack.model+msgpack")?;
    let preview_hash = String::new(); let asset_id = Uuid::new_v4().to_string();
    let mut asset = AssetDefinition { id: asset_id.clone(), name: path.file_stem().and_then(|value| value.to_str()).unwrap_or("Model").into(), source_format: model::model_format(path)?, source_hash, document_hash, preview_hash, dependencies, parts: model::summaries(&document), warnings: document.warnings.clone(), legacy_uv_correction: false };
    annotate_asset_obj_groups(&mut asset, &source);
    let preview = asset_preview(container, &asset, &[])?;
    asset.preview_hash = container.put_blob(&preview, "model/gltf-binary")?;
    let asset_hash = container.put_blob(&serde_json::to_vec(&asset).map_err(|e| e.to_string())?, "application/vnd.mtrpack.asset+json")?; container.index.assets.insert(asset_id.clone(), asset_hash);
    Ok(asset)
}

#[tauri::command(async)]
fn import_model_asset(state: State<AppState>, path: String, dependency_overrides: std::collections::BTreeMap<String, String>) -> Result<AssetDefinition, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or("No project is open.")?;
    commit_edit(&mut session.container, |container| import_model_asset_into(container, Path::new(&path), &dependency_overrides))
}

#[tauri::command]
fn attach_model_asset(state: State<AppState>, train_id: String, carriage_id: String, slot: String, asset_id: String, expected_revision: u64, replace_layer_id: Option<String>) -> Result<ModelImportResult, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or("No project is open.")?;
    let target = TrainModelTarget { train_id: &train_id, carriage_id: &carriage_id, slot: &slot, replace_layer_id: replace_layer_id.as_deref() };
    edit_train_model(&mut session.container, target, Some(expected_revision), RevisionCheck::Save, |container| {
        read_asset(container, &asset_id)
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelCatalogItem { id: String, name: String, source_format: domain::ModelFormat, part_count: usize, triangle_count: usize, thumbnail_hash: Option<String>, references: Vec<String> }
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TextureCatalogItem { hash: String, name: String, width: u32, height: u32, references: Vec<String> }
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AssetCatalog { models: Vec<ModelCatalogItem>, textures: Vec<TextureCatalogItem> }

fn image_dimensions(bytes: &[u8]) -> Result<[u32; 2], String> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format().map_err(|e| e.to_string())?;
    let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
    Ok([width, height])
}

fn remember_texture_dimensions(container: &mut Container, hash: &str, bytes: &[u8]) -> Result<(), String> {
    if !container.index.texture_dimensions.contains_key(hash) {
        container.index.texture_dimensions.insert(hash.to_string(), image_dimensions(bytes)?);
    }
    Ok(())
}

fn visit_content_layers(
    container: &mut Container,
    mut visit: impl FnMut(&str, &ModelLayer),
) -> Result<(), String> {
    for index in 0..container.index.content.len() {
        match container.index.content[index].kind.as_str() {
            TrainDefinition::KIND => {
                let train = read_document::<TrainDefinition>(container, index)?;
                for carriage in &train.carriages {
                    let prefix = format!("{} / {}", train.name, carriage.name);
                    for layer in carriage.model_layers() { visit(&prefix, layer); }
                }
            }
            RailDefinition::KIND => {
                let rail = read_document::<RailDefinition>(container, index)?;
                for layer in &rail.models { visit(&rail.name, layer); }
            }
            EyeCandyDefinition::KIND => {
                let eye_candy = read_document::<EyeCandyDefinition>(container, index)?;
                for layer in &eye_candy.models { visit(&eye_candy.name, layer); }
            }
            _ => {}
        }
    }
    Ok(())
}

fn asset_catalog(container: &mut Container) -> Result<AssetCatalog, String> {
    let mut model_refs: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    let mut texture_refs: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    visit_content_layers(container, |prefix, layer| {
        let label = format!("{prefix} / {}", layer.name);
        model_refs.entry(layer.asset_id.clone()).or_default().push(label.clone());
        for hash in layer.material_bindings.iter().flat_map(MaterialBinding::texture_hashes)
            .chain(layer.gangway.iter().chain(layer.barrier.iter()).flat_map(|model| model.textures.iter().flatten())) {
            texture_refs.entry(hash.clone()).or_default().push(label.clone());
        }
    })?;
    for sign in content::load_for_export::<SignDefinition>(container)? {
        if let Some(hash) = sign.texture_hash {
            texture_refs.entry(hash).or_default().push(sign.name);
        }
    }
    let mut names = container.index.texture_names.clone();
    let mut models = Vec::new();
    for (id, hash) in container.index.assets.clone() {
        let asset: AssetDefinition = serde_json::from_slice(&container.read_blob(&hash)?).map_err(|e| e.to_string())?;
        for dependency in &asset.dependencies {
            if dependency.media_type.starts_with("image/") {
                names.entry(dependency.hash.clone()).or_insert_with(|| dependency.name.clone());
                texture_refs.entry(dependency.hash.clone()).or_default().push(format!("{} / {}", asset.name, dependency.name));
            }
        }
        models.push(ModelCatalogItem { thumbnail_hash: container.index.asset_thumbnail_hashes.get(&id).cloned(), id, name: asset.name, source_format: asset.source_format, part_count: asset.parts.len(), triangle_count: asset.parts.iter().map(|part| part.triangle_count).sum(), references: model_refs.remove(&asset.id).unwrap_or_default() });
    }
    for hash in texture_refs.keys() { names.entry(hash.clone()).or_insert_with(|| "Imported texture".into()); }
    let mut textures = Vec::new();
    for (hash, name) in names {
        let dimensions = if let Some(dimensions) = container.index.texture_dimensions.get(&hash) { *dimensions }
        else {
            let bytes = container.read_blob(&hash)?;
            let dimensions = image_dimensions(&bytes).map_err(|e| format!("Unable to read texture {name}: {e}"))?;
            container.index.texture_dimensions.insert(hash.clone(), dimensions);
            dimensions
        };
        textures.push(TextureCatalogItem { hash: hash.clone(), name, width: dimensions[0], height: dimensions[1], references: texture_refs.remove(&hash).unwrap_or_default() });
    }
    models.sort_by(|a,b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    textures.sort_by(|a,b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(AssetCatalog { models, textures })
}

#[tauri::command]
fn list_assets(state: State<AppState>) -> Result<AssetCatalog, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or("No project is open.")?;
    asset_catalog(&mut session.container)
}

#[tauri::command]
fn list_model_assets(state: State<AppState>) -> Result<Vec<ModelCatalogItem>, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or("No project is open.")?;
    let mut models = Vec::with_capacity(session.container.index.assets.len());
    for (id, hash) in session.container.index.assets.clone() {
        let asset: AssetDefinition = serde_json::from_slice(&session.container.read_blob(&hash)?).map_err(|e| e.to_string())?;
        models.push(ModelCatalogItem {
            thumbnail_hash: session.container.index.asset_thumbnail_hashes.get(&id).cloned(),
            id,
            name: asset.name,
            source_format: asset.source_format,
            part_count: asset.parts.len(),
            triangle_count: asset.parts.iter().map(|part| part.triangle_count).sum(),
            references: Vec::new(),
        });
    }
    models.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(models)
}

#[tauri::command]
fn rename_asset(state: State<AppState>, kind: String, id: String, name: String) -> Result<(), String> {
    let name = validate_project_name(&name)?.to_string();
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or("No project is open.")?;
    let previous = session.container.index.clone();
    let result = (|| {
        match kind.as_str() {
            "model" => {
                let mut asset = read_asset(&mut session.container, &id)?;
                asset.name = name;
                let hash = session.container.put_blob(&serde_json::to_vec(&asset).map_err(|e| e.to_string())?, "application/vnd.mtrpack.asset+json")?;
                session.container.index.assets.insert(id, hash);
            }
            "texture" => {
                if !asset_catalog(&mut session.container)?.textures.iter().any(|item| item.hash == id) { return Err("The selected texture no longer exists.".into()); }
                session.container.index.texture_names.insert(id, name);
            }
            _ => return Err("Choose a valid asset type.".into()),
        }
        session.container.commit()
    })();
    if result.is_err() { session.container.index = previous; }
    result
}

#[tauri::command]
fn delete_asset(state: State<AppState>, kind: String, id: String) -> Result<(), String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or("No project is open.")?;
    let catalog = asset_catalog(&mut session.container)?;
    let previous = session.container.index.clone();
    let result = (|| {
        match kind.as_str() {
            "model" => {
                let item = catalog.models.iter().find(|item| item.id == id).ok_or("The selected model asset no longer exists.")?;
                if !item.references.is_empty() { return Err("Remove this model from every train, rail, and eye candy before deleting it.".into()); }
                session.container.index.assets.remove(&id);
                session.container.index.asset_thumbnail_hashes.remove(&id);
            }
            "texture" => {
                let item = catalog.textures.iter().find(|item| item.hash == id).ok_or("The selected texture no longer exists.")?;
                if !item.references.is_empty() { return Err("Remove this texture from every model, train, rail, and eye candy before deleting it.".into()); }
                session.container.index.texture_names.remove(&id);
            }
            _ => return Err("Choose a valid asset type.".into()),
        }
        session.container.commit()
    })();
    if result.is_err() { session.container.index = previous; }
    result
}

#[tauri::command(async)]
fn store_asset_thumbnail(state: State<AppState>, asset_id: String, bytes: Vec<u8>) -> Result<String, String> {
    if bytes.len() > 1024 * 1024 { return Err("Model thumbnails must be smaller than 1 MiB.".into()); }
    let image = image::load_from_memory(&bytes).map_err(|e| format!("Unable to read model thumbnail: {e}"))?;
    if image.width() != 240 || image.height() != 160 { return Err("Model thumbnails must be 240 × 160 pixels.".into()); }
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or("No project is open.")?;
    if !session.container.index.assets.contains_key(&asset_id) { return Err("The selected model asset no longer exists.".into()); }
    if let Some(hash) = session.container.index.asset_thumbnail_hashes.get(&asset_id) { return Ok(hash.clone()); }
    let previous = session.container.index.clone();
    let result = (|| {
        let hash = session.container.put_blob(&bytes, "image/png")?;
        session.container.index.asset_thumbnail_hashes.insert(asset_id, hash.clone());
        session.container.commit()?;
        Ok(hash)
    })();
    if result.is_err() { session.container.index = previous; }
    result
}

#[tauri::command(async)]
fn get_model_asset(state: State<AppState>, asset_id: String) -> Result<AssetDefinition, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?; let session = active.as_mut().ok_or_else(|| "No project is open.".to_string())?;
    let mut asset = read_asset(&mut session.container, &asset_id)?;
    if asset.source_format == domain::ModelFormat::Obj {
        let document = read_model_document(&mut session.container, &asset)?;
        enrich_model_asset(&mut session.container, &mut asset, &document)?;
    }
    Ok(asset)
}

fn read_model_document(container: &mut Container, asset: &AssetDefinition) -> Result<model::ModelDocument, String> {
    rmp_serde::from_slice(&container.read_blob(&asset.document_hash)?).map_err(|e| e.to_string())
}

fn resolve_model_uv_origin(container: &mut Container, asset: &AssetDefinition, document: &mut model::ModelDocument) -> Result<bool, String> {
    let corrected = needs_uv_origin_check(asset, document)
        && model::is_metasequoia_obj(&container.read_blob(&asset.source_hash)?);
    document.uv_origin_top_left |= corrected;
    Ok(corrected)
}

fn needs_uv_origin_check(asset: &AssetDefinition, document: &model::ModelDocument) -> bool {
    asset.source_format == domain::ModelFormat::Obj && !document.uv_origin_top_left
}

fn enrich_model_asset(container: &mut Container, asset: &mut AssetDefinition, document: &model::ModelDocument) -> Result<(), String> {
    let inspect_uv = needs_uv_origin_check(asset, document);
    asset.legacy_uv_correction = false;
    if inspect_uv || needs_obj_groups(asset) {
        let source = container.read_blob(&asset.source_hash)?;
        asset.legacy_uv_correction = inspect_uv && model::is_metasequoia_obj(&source);
        annotate_asset_obj_groups(asset, &source);
    }
    Ok(())
}

fn needs_obj_groups(asset: &AssetDefinition) -> bool {
    asset.source_format == domain::ModelFormat::Obj
        && asset.parts.first().is_some_and(|part| part.obj_group.is_none())
}

fn annotate_asset_obj_groups(asset: &mut AssetDefinition, source: &[u8]) {
    if needs_obj_groups(asset) {
        model::annotate_obj_groups(source, &mut asset.parts);
    }
}

#[tauri::command]
fn has_train_bbmodels(state: State<AppState>) -> Result<bool, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let container = &mut active.as_mut().ok_or("No project is open.")?.container;
    for train in exporter::load_trains(container)? {
        if exporter::train_uses_bbmodels(container, &train, false) { return Ok(true); }
    }
    Ok(false)
}

fn asset_preview(container: &mut Container, asset: &AssetDefinition, bindings: &[MaterialBinding]) -> Result<Vec<u8>, String> {
    let mut document = read_model_document(container, asset)?;
    resolve_model_uv_origin(container, asset, &mut document)?;
    render_asset_preview(container, asset, document, bindings, false)
}

fn render_asset_preview(
    container: &mut Container,
    asset: &AssetDefinition,
    mut document: model::ModelDocument,
    bindings: &[MaterialBinding],
    flip_texture_v: bool,
) -> Result<Vec<u8>, String> {
    let mut textures = std::collections::BTreeMap::new();
    let mut normalized = std::collections::BTreeMap::new();
    let dependency_hash = |texture: &str| -> Result<String,String> {
        let name=texture.rsplit(['/', '\\']).next().unwrap_or(texture);
        let mut matches=asset.dependencies.iter().filter(|dep|dep.name.eq_ignore_ascii_case(name));
        let dependency=matches.next().ok_or_else(||format!("Missing texture: {name}"))?;
        if matches.any(|other|other.hash!=dependency.hash) {return Err(format!("Ambiguous texture filename: {name}"));}
        Ok(dependency.hash.clone())
    };
    for binding in bindings {
        binding.properties.validate()?;
        if !document.materials.iter().any(|m|m.id==binding.material_id) {return Err(format!("Unknown material binding: {}",binding.material_id));}
    }
    for material in &mut document.materials {
        let binding=bindings.iter().find(|binding|binding.material_id==material.id);
        let hash=if let Some(hash)=binding.and_then(|b|b.texture_asset_id.clone()){Some(hash)}else{material.texture.as_deref().map(&dependency_hash).transpose()?};
        if let Some(hash)=hash {textures.insert(material.id.clone(),normalized_texture(container,&hash,&mut normalized)?);}
        let mut maps=material.properties.maps.iter().filter(|(channel,_)|!binding.is_some_and(|b|b.properties.maps.contains_key(channel))).map(|(channel,name)|Ok((*channel,dependency_hash(name)?))).collect::<Result<std::collections::BTreeMap<_,_>,String>>()?;
        if let Some(binding)=binding {maps.extend(binding.properties.maps.clone());material.properties.overlay(&binding.properties);}
        for (channel,hash) in maps {textures.insert(format!("{}:{}",material.id,channel.key()),normalized_texture(container,&hash,&mut normalized)?);}
    }
    model::to_glb_with_uv_orientation(&document, &textures, document.flip_v(flip_texture_v))
}

fn normalized_texture(container: &mut Container, hash: &str, cache: &mut std::collections::BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    if let Some(bytes) = cache.get(hash) { return Ok(bytes.clone()); }
    let bytes = normalize_png(&container.read_blob(hash)?)?;
    cache.insert(hash.to_string(), bytes.clone());
    Ok(bytes)
}

#[tauri::command(async)]
fn get_model_preview(state: State<AppState>, asset_id: String, material_bindings: Option<Vec<MaterialBinding>>, flip_texture_v: Option<bool>) -> Result<tauri::ipc::Response, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?; let session = active.as_mut().ok_or("No project is open.")?;
    let asset = read_asset(&mut session.container, &asset_id)?;
    let bindings = material_bindings.unwrap_or_default();
    let flip_texture_v = flip_texture_v.unwrap_or(false);
    let use_stored_preview = bindings.is_empty() && !flip_texture_v && !asset.preview_hash.is_empty();
    let bytes = if use_stored_preview && asset.source_format != domain::ModelFormat::Obj {
        session.container.read_blob(&asset.preview_hash)?
    } else {
        let key = format!("{}:{}:{flip_texture_v}:{}", asset.id, asset.document_hash, blake3::hash(&rmp_serde::to_vec_named(&bindings).map_err(|e| e.to_string())?).to_hex());
        if let Some(cached) = session.preview_cache.get(&key) { cached }
        else {
            let mut document = read_model_document(&mut session.container, &asset)?;
            let corrected = resolve_model_uv_origin(&mut session.container, &asset, &mut document)?;
            let generated = if use_stored_preview && !corrected {
                session.container.read_blob(&asset.preview_hash)?
            } else {
                render_asset_preview(&mut session.container, &asset, document, &bindings, flip_texture_v)?
            };
            session.preview_cache.insert(key, generated.clone());
            generated
        }
    };
    Ok(tauri::ipc::Response::new(bytes))
}
#[tauri::command(async)]
fn get_model_materials(state: State<AppState>, asset_id: String) -> Result<Vec<model::ModelMaterial>, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?; let session = active.as_mut().ok_or("No project is open.")?;
    let asset = read_asset(&mut session.container, &asset_id)?;
    let document: model::ModelDocument = rmp_serde::from_slice(&session.container.read_blob(&asset.document_hash)?).map_err(|e| e.to_string())?;
    Ok(document.materials)
}
#[tauri::command(async)]
fn store_image_bytes(state: State<AppState>, bytes: Vec<u8>) -> Result<String, String> {
    let bytes = normalize_png(&bytes)?;
    let mut active = state.active.lock().map_err(|_| lock_error())?; let session = active.as_mut().ok_or("No project is open.")?;
    let previous = session.container.index.clone();
    let result = (|| {
        let hash = session.container.put_blob(&bytes, "image/png")?;
        remember_texture_dimensions(&mut session.container, &hash, &bytes)?;
        session.container.commit()?;
        Ok(hash)
    })();
    if result.is_err() { session.container.index = previous; }
    result
}
#[tauri::command(async)]
fn import_texture_file(state: State<AppState>, path: String) -> Result<String, String> {
    if fs::metadata(&path).map_err(|e|e.to_string())?.len() > 32 * 1024 * 1024 { return Err("Images must be smaller than 32 MiB.".into()); }
    let bytes = normalize_png(&fs::read(&path).map_err(|e|e.to_string())?)?;
    let name = Path::new(&path).file_name().and_then(|value| value.to_str()).unwrap_or("Texture").to_string();
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or("No project is open.")?;
    let previous = session.container.index.clone();
    let result = (|| {
        let hash = session.container.put_blob(&bytes, "image/png")?;
        remember_texture_dimensions(&mut session.container, &hash, &bytes)?;
        session.container.index.texture_names.entry(hash.clone()).or_insert(name);
        session.container.commit()?;
        Ok(hash)
    })();
    if result.is_err() { session.container.index = previous; }
    result
}
#[tauri::command]
fn get_image_asset(state: State<AppState>, hash: String) -> Result<tauri::ipc::Response, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?; let session = active.as_mut().ok_or("No project is open.")?;
    Ok(tauri::ipc::Response::new(session.container.read_blob(&hash)?))
}

#[tauri::command(async)]
fn get_texture_thumbnail(state: State<AppState>, hash: String) -> Result<tauri::ipc::Response, String> {
    let bytes = {
        let mut active = state.active.lock().map_err(|_| lock_error())?;
        let session = active.as_mut().ok_or("No project is open.")?;
        session.container.read_blob(&hash)?
    };
    Ok(tauri::ipc::Response::new(texture_thumbnail(bytes)?))
}

fn texture_thumbnail(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    const MAX_EDGE: u32 = 256;
    let (image, already_png) = decode_project_image(&bytes)?;
    if image.width() <= MAX_EDGE && image.height() <= MAX_EDGE {
        return if already_png { Ok(bytes) } else { encode_png(&image) };
    }
    encode_png(&image.thumbnail(MAX_EDGE, MAX_EDGE))
}

#[tauri::command]
fn set_project_cover(state: State<AppState>, bytes: Option<Vec<u8>>) -> Result<(), String> {
    let bytes = bytes.map(|value| normalize_png(&value)).transpose()?;
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let session = active.as_mut().ok_or("No project is open.")?;
    let previous = session.container.index.clone();
    session.container.index.cover_hash = bytes.map(|value| session.container.put_blob(&value, "image/png")).transpose()?;
    if let Err(error) = session.container.commit() { session.container.index = previous; return Err(error); }
    Ok(())
}

#[tauri::command]
fn get_project_cover(state: State<AppState>, path: String) -> Result<tauri::ipc::Response, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    let mut other;
    let container = if let Some(session) = active.as_mut().filter(|session| paths_equal(session.container.path(), Path::new(&path))) {
        &mut session.container
    } else { other = Container::open(Path::new(&path))?; &mut other };
    let bytes = match container.index.cover_hash.clone() { Some(hash) => container.read_blob(&hash)?, None => Vec::new() };
    Ok(tauri::ipc::Response::new(bytes))
}

fn normalize_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() > 32 * 1024 * 1024 { return Err("Images must be smaller than 32 MiB.".into()); }
    let (image, already_png) = decode_project_image(bytes)?;
    if already_png { return Ok(bytes.to_vec()); }
    encode_png(&image)
}

fn decode_project_image(bytes: &[u8]) -> Result<(image::DynamicImage, bool), String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default(); limits.max_image_width = Some(8192); limits.max_image_height = Some(8192); limits.max_alloc = Some(256 * 1024 * 1024); reader.limits(limits);
    let already_png = reader.format() == Some(image::ImageFormat::Png);
    let image = reader.decode().map_err(|e| format!("Unable to decode image: {e}"))?;
    Ok((image, already_png))
}

fn encode_png(image: &image::DynamicImage) -> Result<Vec<u8>, String> {
    let mut output = std::io::Cursor::new(Vec::new());
    image.write_to(&mut output, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(output.into_inner())
}

#[tauri::command]
fn update_project_settings(state: State<AppState>, namespace: String, description: String) -> Result<ProjectData, String> {
    validate_resource_id(&namespace)?;
    let mut active = state.active.lock().map_err(|_| lock_error())?; let session = active.as_mut().ok_or_else(|| "No project is open.".to_string())?;
    let previous = session.container.index.clone(); session.container.index.namespace = namespace; session.container.index.description = description;
    if let Err(error) = session.container.commit() { session.container.index = previous; return Err(error); }
    Ok(project_data(&session.container))
}

#[tauri::command]
fn validate_export(state: State<AppState>, options: ExportOptions) -> Result<Vec<ValidationIssue>, String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?; let session = active.as_mut().ok_or_else(|| "No project is open.".to_string())?;
    exporter::validate(&mut session.container, &options)
}

#[tauri::command]
fn export_resource_pack(state: State<AppState>, path: String, options: ExportOptions) -> Result<ExportReport, String> {
    let mut path = PathBuf::from(path); if !path.extension().and_then(|value|value.to_str()).is_some_and(|value|value.eq_ignore_ascii_case("zip")){path.set_extension("zip");}
    let mut active = state.active.lock().map_err(|_| lock_error())?; let session = active.as_mut().ok_or_else(|| "No project is open.".to_string())?;
    exporter::export(&mut session.container, &path, &options)
}

#[tauri::command]
fn save_project(state: State<AppState>) -> Result<(), String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    active
        .as_mut()
        .ok_or_else(|| "No project is open.".to_string())?
        .container
        .flush()
}

#[tauri::command]
fn close_project(state: State<AppState>) -> Result<(), String> {
    let mut active = state.active.lock().map_err(|_| lock_error())?;
    if let Some(session) = active.as_mut() {
        session.container.flush()?;
    }
    *active = None;
    Ok(())
}

#[tauri::command]
fn take_pending_project_path(state: State<AppState>) -> Result<Option<String>, String> {
    Ok(state
        .pending_paths
        .lock()
        .map_err(|_| lock_error())?
        .pop_front()
        .map(|path| path.to_string_lossy().into_owned()))
}

pub fn run() {
    let mut pending_paths = VecDeque::new();
    if let Some(path) = project_path_from_arguments(std::env::args_os()) {
        pending_paths.push_back(path);
    }
    let state = AppState {
        active: Mutex::new(None),
        pending_paths: Mutex::new(pending_paths),
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(path) = project_path_from_arguments(argv) {
                queue_project_path(app, path);
            }
        }))
        .manage(state)
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            list_recent_projects,
            reveal_project_in_file_manager,
            remove_recent_project,
            create_project,
            open_project,
            get_active_project,
            legacy_train_slots,
            resolve_preview_poses,
            has_train_bbmodels,
            create_sign, get_sign, update_sign, delete_sign,
            create_eye_candy, get_eye_candy, update_eye_candy, delete_eye_candy, import_eye_candy_model, attach_eye_candy_model,
            create_rail, get_rail, update_rail, delete_rail, import_rail_model, import_default_rail_model,
            create_train,
            get_train,
            update_train,
            delete_train,
            analyze_model_import,
            import_model,
            import_model_asset,
            attach_model_asset,
            list_assets,
            list_model_assets,
            rename_asset,
            delete_asset,
            store_asset_thumbnail,
            get_model_asset,
            get_model_preview,
            get_model_materials,
            store_image_bytes,
            import_texture_file,
            get_image_asset,
            get_texture_thumbnail,
            update_project_settings,
            set_project_cover,
            get_project_cover,
            validate_export,
            export_resource_pack,
            save_project,
            close_project,
            take_pending_project_path
        ])
        .run(tauri::generate_context!())
        .expect("failed to run MTR Pack Studio");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_thumbnails_bound_size_and_preserve_aspect_and_transparency() {
        let image = |width, height| {
            image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                width, height, image::Rgba([10, 20, 30, 73]),
            ))
        };
        let small = encode_png(&image(32, 16)).unwrap();
        assert_eq!(texture_thumbnail(small.clone()).unwrap(), small);

        let original = encode_png(&image(768, 384)).unwrap();
        let thumbnail = texture_thumbnail(original).unwrap();
        let decoded = image::load_from_memory(&thumbnail).unwrap().into_rgba8();
        assert_eq!(decoded.dimensions(), (256, 128));
        assert_eq!(decoded.get_pixel(0, 0), &image::Rgba([10, 20, 30, 73]));
    }

    #[test]
    fn project_name_is_independent_from_file_name() {
        let path = std::env::temp_dir().join(format!("renamed-{}.mtrpack", now_ms()));
        let container = Container::create(&path, "Internal Name").unwrap();
        assert_eq!(container.index.name, "Internal Name");
        drop(container);
        let renamed = path.with_file_name(format!("different-{}.mtrpack", now_ms()));
        fs::rename(&path, &renamed).unwrap();
        assert_eq!(
            Container::open(&renamed).unwrap().index.name,
            "Internal Name"
        );
        fs::remove_file(renamed).unwrap();
    }

    #[test]
    fn startup_arguments_only_accept_valid_project_files() {
        let path = std::env::temp_dir().join(format!("argument-{}.mtrpack", now_ms()));
        drop(Container::create(&path, "Argument").unwrap());
        let selected = project_path_from_arguments([
            std::ffi::OsString::from("app.exe"),
            path.clone().into_os_string(),
        ])
        .unwrap();
        assert_eq!(selected, path.canonicalize().unwrap());
        let selected_without_executable =
            project_path_from_arguments([path.clone().into_os_string()]).unwrap();
        assert_eq!(selected_without_executable, path.canonicalize().unwrap());
        assert!(project_path_from_arguments([
            std::ffi::OsString::from("app.exe"),
            std::env::temp_dir().into_os_string()
        ])
        .is_none());
        fs::remove_file(path).unwrap();
    }
}
