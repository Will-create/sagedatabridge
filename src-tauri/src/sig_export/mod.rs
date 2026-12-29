//! Export of Sage data to files that SIG Facturation imports as they are.
//!
//! catalogue: what SIG imports · extract: read-only SQL · source: neutral Sage data
//! transform: mapping and validation · writer: files · this file: commands and progress.

mod catalogue;
mod extract;
mod normalize;
mod source;
mod transform;
mod writer;

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::db;
use crate::export_jobs::{is_cancelled, now, update_job};
use crate::state::{AppState, ExportJob};
use catalogue::{Entity, NOT_IMPORTABLE, SIG_VAT_GROUPS};
use extract::Schema;
use transform::{Cell, Dataset, Level, Record};

const SAMPLE_ROWS: usize = 100;
const LISTED_RECORDS: usize = 500;
const CANCELLED: &str = "Export annulé.";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub include_inactive: bool,
    /// Sage field that holds the IFU: identifiant, siret or none.
    pub ifu_field: String,
    pub rccm_field: String,
    pub untracked_are_services: bool,
    pub include_stock: bool,
    pub date_from: String,
    pub date_to: String,
    /// Sage tax code → SIG group (A to P), or "own" to create the Sage rate in SIG.
    pub vat_map: HashMap<String, String>,
    /// entity → Sage key → field → corrected value
    pub corrections: HashMap<Entity, HashMap<String, HashMap<String, String>>>,
    pub excluded: HashMap<Entity, HashSet<String>>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            include_inactive: false,
            ifu_field: "identifiant".into(),
            rccm_field: "siret".into(),
            untracked_are_services: true,
            include_stock: true,
            date_from: String::new(),
            date_to: String::new(),
            vat_map: HashMap::new(),
            corrections: HashMap::new(),
            excluded: HashMap::new(),
        }
    }
}

impl Options {
    fn is_excluded(&self, entity: Entity, key: &str) -> bool {
        self.excluded.get(&entity).is_some_and(|keys| keys.contains(key))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Xlsx,
    Csv,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Format::Xlsx => "xlsx",
            Format::Csv => "csv",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct OutputFile {
    pub name: String,
    pub path: String,
    pub entity: Option<Entity>,
    pub records: usize,
    pub rows: usize,
}

#[derive(Debug, Serialize)]
pub struct EntityInfo {
    entity: Entity,
    label: &'static str,
    module: Option<&'static str>,
    detected: i64,
    /// Reason why this database cannot provide it.
    unavailable: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct Description {
    edition: Option<source::Edition>,
    entities: Vec<EntityInfo>,
    not_importable: Vec<(&'static str, &'static str)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Counts {
    entity: Entity,
    label: &'static str,
    detected: usize,
    exportable: usize,
    excluded: usize,
    warnings: usize,
}

#[derive(Debug, Serialize)]
pub struct Preview {
    #[serde(flatten)]
    counts: Counts,
    headers: Vec<&'static str>,
    rows: Vec<Vec<Cell>>,
    /// Records with a remark or a reason of exclusion, errors first.
    records: Vec<Record>,
    records_total: usize,
}

#[derive(Debug, Serialize)]
pub struct TaxChoice {
    code: String,
    name: String,
    rate: f64,
}

#[derive(Debug, Serialize)]
pub struct PreviewResult {
    datasets: Vec<Preview>,
    taxes: Vec<TaxChoice>,
    vat_groups: Vec<(&'static str, f64)>,
}

#[derive(Debug, Serialize)]
pub struct ExportResult {
    folder: String,
    archive: Option<String>,
    files: Vec<OutputFile>,
    counts: Vec<Counts>,
}

fn severity(r: &Record) -> u8 {
    match r.issues.iter().map(|i| i.level).max() {
        Some(Level::Error) => 0,
        Some(Level::Warning) => 1,
        _ if r.excluded.is_some() => 2,
        _ => 3,
    }
}

fn counts(dataset: &Dataset) -> Counts {
    let excluded = dataset.records.iter().filter(|r| r.excluded.is_some()).count();
    Counts {
        entity: dataset.entity,
        label: dataset.entity.label(),
        detected: dataset.records.len(),
        exportable: dataset.records.len() - excluded,
        excluded,
        warnings: dataset.records.iter().filter(|r| r.excluded.is_none() && severity(r) == 1).count(),
    }
}

fn preview(dataset: Dataset) -> Preview {
    let counts = counts(&dataset);
    let rows = dataset.records.iter().flat_map(|r| r.rows.iter()).take(SAMPLE_ROWS).cloned().collect();
    let mut records: Vec<Record> =
        dataset.records.into_iter().filter(|r| r.excluded.is_some() || !r.issues.is_empty()).collect();
    records.sort_by_key(severity);
    let records_total = records.len();
    records.truncate(LISTED_RECORDS);
    Preview { headers: dataset.entity.headers(), counts, rows, records, records_total }
}

/// Entities in import order, with the VAT rates the articles need.
fn complete(schema: &Schema, entities: &[Entity]) -> Result<Vec<Entity>, String> {
    let selected: Vec<Entity> = Entity::ALL
        .into_iter()
        .filter(|e| entities.contains(e) || (*e == Entity::Tva && entities.contains(&Entity::Produits)))
        .filter(|e| *e != Entity::Tva || schema.missing(*e).is_none())
        .collect();
    if selected.is_empty() {
        return Err("Choisissez au moins un type de données.".into());
    }
    for e in &selected {
        if let Some(reason) = schema.missing(*e) {
            return Err(format!("{} : {reason}", e.label()));
        }
    }
    Ok(selected)
}

async fn prepare(
    client: &mut db::DbClient,
    entities: &[Entity],
    options: &Options,
    step: impl FnMut(&str) -> Result<(), String>,
) -> Result<(source::Source, Vec<Dataset>), String> {
    let schema = Schema::probe(client).await?;
    let entities = complete(&schema, entities)?;
    let mut data = extract::load(client, &schema, &entities, options, step).await?;
    let options = options.clone();
    tokio::task::spawn_blocking(move || {
        transform::apply_corrections(&mut data, &options);
        let datasets = transform::build(&data, &entities, &options);
        (data, datasets)
    })
    .await
    .map_err(|e| format!("Préparation interrompue : {e}"))
}

#[tauri::command]
pub async fn sig_export_describe(state: State<'_, AppState>, connection_id: String) -> Result<Description, String> {
    let mut client = db::get_cached_client_snapshot(&state, &connection_id).await?;
    let schema = Schema::probe(&mut client).await?;
    let mut entities = Vec::new();
    for entity in Entity::ALL {
        let unavailable = schema.missing(entity);
        let detected = if unavailable.is_none() { extract::count(&mut client, &schema, entity).await? } else { 0 };
        entities.push(EntityInfo { entity, label: entity.label(), module: entity.sig_module(), detected, unavailable });
    }
    Ok(Description { edition: schema.edition(), entities, not_importable: NOT_IMPORTABLE.to_vec() })
}

#[tauri::command]
pub async fn sig_export_preview(
    state: State<'_, AppState>,
    connection_id: String,
    entities: Vec<Entity>,
    options: Options,
) -> Result<PreviewResult, String> {
    let mut client = db::get_cached_client_snapshot(&state, &connection_id).await?;
    let (data, datasets) = prepare(&mut client, &entities, &options, |_| Ok(())).await?;
    let taxes = data
        .taxes
        .iter()
        .filter(|t| t.is_vat && t.collected)
        .map(|t| TaxChoice { code: t.code.clone(), name: t.name.clone(), rate: t.rate })
        .collect();
    Ok(PreviewResult {
        datasets: datasets.into_iter().map(preview).collect(),
        taxes,
        vat_groups: SIG_VAT_GROUPS.to_vec(),
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSpec {
    pub job_id: String,
    pub connection_id: String,
    pub entities: Vec<Entity>,
    pub options: Options,
    pub format: Format,
    pub folder: String,
    pub zip: bool,
}

/// Runs the whole export and answers with its result; progress goes through the export jobs.
#[tauri::command]
pub async fn sig_export_run(app: AppHandle, state: State<'_, AppState>, spec: RunSpec) -> Result<ExportResult, String> {
    let database = state.resolve_connection_config(&spec.connection_id)?.database;
    {
        let mut jobs = state.export_jobs.lock().map_err(|e| e.to_string())?;
        if jobs.values().any(|j| j.kind == "sig" && matches!(j.status.as_str(), "queued" | "running")) {
            return Err("Un export vers SIG est déjà en cours.".into());
        }
        jobs.insert(
            spec.job_id.clone(),
            ExportJob {
                id: spec.job_id.clone(),
                dedupe_key: format!("sig:{}", spec.job_id),
                kind: "sig".into(),
                label: format!("SIG Facturation : {database}"),
                status: "queued".into(),
                phase: "En attente".into(),
                processed_rows: 0,
                total_rows: 0,
                bytes_written: 0,
                percent: 0,
                output_paths: vec![],
                created_at: now(),
                started_at: None,
                finished_at: None,
                error: None,
                cancellable: true,
                cancel_requested: false,
            },
        );
    }
    let result = run(&app, &state, &spec, &database).await;
    update_job(&app, &spec.job_id, |job| {
        job.finished_at = Some(now());
        job.cancellable = false;
        match &result {
            Ok(done) => {
                job.status = "completed".into();
                job.phase = "Terminé".into();
                job.percent = 100;
                job.output_paths = done.files.iter().map(|f| f.path.clone()).collect();
            }
            Err(error) if error == CANCELLED => {
                job.status = "cancelled".into();
                job.phase = "Annulé".into();
            }
            Err(error) => {
                job.status = "failed".into();
                job.phase = "Échec".into();
                job.error = Some(error.clone());
            }
        }
    })?;
    log(&state.data_dir, &database, &result);
    result
}

async fn run(app: &AppHandle, state: &State<'_, AppState>, spec: &RunSpec, database: &str) -> Result<ExportResult, String> {
    let _permit = state.export_slots.clone().acquire_owned().await.map_err(|e| e.to_string())?;
    let mut percent = 0u8;
    let step = |phase: &str| {
        if is_cancelled(app, &spec.job_id) {
            return Err(CANCELLED.to_string());
        }
        percent = (percent + 8).min(60);
        update_job(app, &spec.job_id, |job| {
            job.status = "running".into();
            job.started_at.get_or_insert_with(now);
            job.phase = phase.into();
            job.percent = percent;
        })
        .map(|_| ())
    };
    let mut client = db::get_cached_client_snapshot(state, &spec.connection_id).await?;
    let (_, datasets) = prepare(&mut client, &spec.entities, &spec.options, step).await?;

    let (app, spec, database) = (app.clone(), spec.clone(), database.to_string());
    tokio::task::spawn_blocking(move || {
        write_all(&datasets, &spec.folder, &database, spec.format, spec.zip, |done, total| {
            if is_cancelled(&app, &spec.job_id) {
                return Err(CANCELLED.to_string());
            }
            update_job(&app, &spec.job_id, |job| {
                job.phase = "Écriture des fichiers".into();
                job.processed_rows = done as i64;
                job.total_rows = total as i64;
                job.percent = 60 + (done * 38 / total.max(1)) as u8;
            })
            .map(|_| ())
        })
    })
    .await
    .map_err(|e| format!("Écriture interrompue : {e}"))?
}

/// Writes everything in a new folder, removed again if the export does not reach its end.
fn write_all(
    datasets: &[Dataset],
    parent: &str,
    database: &str,
    format: Format,
    zip: bool,
    progress: impl FnMut(usize, usize) -> Result<(), String>,
) -> Result<ExportResult, String> {
    if datasets.iter().all(|d| d.records.iter().all(|r| r.excluded.is_some())) {
        return Err("Aucun enregistrement exportable dans cette sélection.".into());
    }
    let safe: String = database.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let name = format!("Export-SIG-{safe}-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let folder = Path::new(parent).join(name);
    std::fs::create_dir(&folder).map_err(|e| format!("Impossible de créer le dossier d’export : {e}"))?;
    let result = write_files(datasets, &folder, database, format, zip, progress);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&folder);
    }
    result
}

fn write_files(
    datasets: &[Dataset],
    folder: &Path,
    database: &str,
    format: Format,
    zip: bool,
    mut progress: impl FnMut(usize, usize) -> Result<(), String>,
) -> Result<ExportResult, String> {
    let total = datasets.iter().flat_map(|d| &d.records).map(|r| r.rows.len()).sum();
    let mut done = 0;
    let mut files = Vec::new();
    for dataset in datasets {
        progress(done, total)?;
        let written = writer::write_dataset(folder, dataset, format)?;
        done += written.iter().map(|f| f.rows).sum::<usize>();
        files.extend(written);
    }
    progress(done, total)?;
    let guide = writer::write_guide(folder, database, &files)?;
    let report = writer::write_report(folder, datasets)?;
    let archive = if zip {
        let mut paths: Vec<PathBuf> = files.iter().map(|f| PathBuf::from(&f.path)).collect();
        paths.extend([guide, report]);
        let target = folder.join("export-sig.zip");
        writer::write_zip(&target, &paths)?;
        Some(target.to_string_lossy().into_owned())
    } else {
        None
    };
    Ok(ExportResult {
        folder: folder.to_string_lossy().into_owned(),
        archive,
        files,
        counts: datasets.iter().map(counts).collect(),
    })
}

/// Shows an export folder in the file manager.
#[tauri::command]
pub fn sig_export_open_folder(path: String) -> Result<(), String> {
    let folder = PathBuf::from(path);
    if !folder.is_dir() {
        return Err("Le dossier d’export n’existe plus.".into());
    }
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(folder)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Impossible d’ouvrir le dossier : {e}"))
}

/// One line per export: what and how many, never a server name or an identifier.
fn log(data_dir: &Path, database: &str, result: &Result<ExportResult, String>) {
    let detail = match result {
        Ok(r) => r
            .counts
            .iter()
            .map(|c| format!("{}={}/{}", c.entity.sig_type(), c.exportable, c.detected))
            .collect::<Vec<_>>()
            .join(" "),
        Err(e) if e == CANCELLED => "annulé".into(),
        Err(_) => "échec".into(),
    };
    let line = format!("{} base={database} {detail}\n", now());
    let written = std::fs::create_dir_all(data_dir).and_then(|_| {
        std::fs::OpenOptions::new().create(true).append(true).open(data_dir.join("sig-export.log"))?.write_all(line.as_bytes())
    });
    if let Err(error) = written {
        eprintln!("[sig_export] log failed: {error}");
    }
}

#[cfg(test)]
mod interop_files;
