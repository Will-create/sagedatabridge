//! Files SIG reads: XLSX, or CSV (UTF-8, semicolon, decimal comma).

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use super::catalogue::NOT_IMPORTABLE;
use super::transform::{Cell, Dataset, Level, Record, MAX_ROWS_PER_FILE};
use super::{Format, OutputFile};
use crate::analytics::{TableXlsxWriter, ZipStream};

fn io(context: &str) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{context} : {e}")
}

/// Records per file: a document is never cut in two.
fn split(records: &[Record]) -> Vec<Vec<&Record>> {
    let mut parts: Vec<Vec<&Record>> = Vec::new();
    let mut rows = 0;
    for record in records.iter().filter(|r| r.excluded.is_none()) {
        if parts.is_empty() || rows + record.rows.len() > MAX_ROWS_PER_FILE {
            parts.push(Vec::new());
            rows = 0;
        }
        rows += record.rows.len();
        parts.last_mut().unwrap().push(record);
    }
    parts
}

pub fn write_dataset(folder: &Path, dataset: &Dataset, format: Format) -> Result<Vec<OutputFile>, String> {
    let parts = split(&dataset.records);
    let mut files = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let suffix = if parts.len() > 1 { format!("-partie-{}", index + 1) } else { String::new() };
        let name = format!("{}{suffix}.{}", dataset.entity.file_stem(), format.extension());
        let path = folder.join(&name);
        let headers = dataset.entity.headers();
        let rows = part.iter().flat_map(|r| r.rows.iter());
        match format {
            Format::Xlsx => write_xlsx(&path, &headers, rows)?,
            Format::Csv => write_csv(&path, &headers, rows)?,
        }
        files.push(OutputFile {
            name,
            path: path.to_string_lossy().into_owned(),
            entity: Some(dataset.entity),
            records: part.len(),
            rows: part.iter().map(|r| r.rows.len()).sum(),
        });
    }
    Ok(files)
}

fn write_xlsx<'a>(path: &Path, headers: &[&str], rows: impl Iterator<Item = &'a Vec<Cell>>) -> Result<(), String> {
    let file = File::create(path).map_err(io("Création du fichier Excel"))?;
    let titles = headers.iter().map(|h| h.to_string()).collect();
    let mut writer = TableXlsxWriter::new(BufWriter::new(file), titles)?;
    for row in rows {
        let numeric: Vec<bool> = row.iter().map(|c| matches!(c, Cell::Number(_))).collect();
        let values: Vec<String> = row
            .iter()
            .map(|c| match c {
                Cell::Empty => String::new(),
                Cell::Number(n) => n.to_string(),
                Cell::Text(t) => t.clone(),
            })
            .collect();
        writer.write_row(&values, &numeric)?;
    }
    writer.flush()?;
    writer.finish().map(|_| ())
}

fn csv_cell(cell: &Cell) -> String {
    let value = match cell {
        Cell::Empty => return String::new(),
        // "1.500" would be read as 1500 by SIG: the comma leaves no doubt.
        Cell::Number(n) => n.to_string().replace('.', ","),
        Cell::Text(t) => t.clone(),
    };
    if value.contains([';', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

fn csv_line(cells: impl Iterator<Item = String>) -> String {
    let mut line = cells.collect::<Vec<_>>().join(";");
    line.push_str("\r\n");
    line
}

fn write_csv<'a>(path: &Path, headers: &[&str], rows: impl Iterator<Item = &'a Vec<Cell>>) -> Result<(), String> {
    let error = io("Écriture du fichier CSV");
    let mut file = BufWriter::new(File::create(path).map_err(&error)?);
    file.write_all("\u{FEFF}".as_bytes()).map_err(&error)?;
    let title = |h: &&str| csv_cell(&Cell::Text(h.to_string()));
    file.write_all(csv_line(headers.iter().map(title)).as_bytes()).map_err(&error)?;
    for row in rows {
        file.write_all(csv_line(row.iter().map(csv_cell)).as_bytes()).map_err(&error)?;
    }
    file.flush().map_err(&error)
}

/// Every anomaly and excluded record, with its reason.
pub fn write_report(folder: &Path, datasets: &[Dataset]) -> Result<PathBuf, String> {
    let text = |s: &str| Cell::Text(s.to_string());
    let mut rows = Vec::new();
    for dataset in datasets {
        for r in &dataset.records {
            let status = if r.excluded.is_some() { "Non exporté" } else { "Exporté" };
            let mut add = |level: &str, message: &str| {
                rows.push(vec![text(dataset.entity.label()), text(&r.key), text(&r.label), text(status), text(level), text(message)]);
            };
            for issue in &r.issues {
                let level = match issue.level {
                    Level::Info => "Information",
                    Level::Warning => "Avertissement",
                    Level::Error => "Erreur",
                };
                add(level, &issue.message);
            }
            if let Some(reason) = r.excluded.as_ref().filter(|m| !r.issues.iter().any(|i| &i.message == *m)) {
                add("Exclusion", reason);
            }
        }
    }
    let path = folder.join("rapport-anomalies.csv");
    write_csv(&path, &["Données", "Clé Sage", "Libellé", "État", "Niveau", "Message"], rows.iter())?;
    Ok(path)
}

pub fn write_guide(folder: &Path, database: &str, files: &[OutputFile]) -> Result<PathBuf, String> {
    let mut out = String::from("\u{FEFF}EXPORT SAGE VERS SIG FACTURATION\r\n\r\n");
    out.push_str(&format!("Base Sage : {database}\r\nDate : {}\r\n\r\n", chrono::Local::now().format("%d/%m/%Y %H:%M")));
    out.push_str("AVANT D’IMPORTER\r\n- Faire une sauvegarde de SIG.\r\n- Faire l’import sur un SIG dont le stock et les documents n’ont pas déjà été repris.\r\n\r\n");
    out.push_str("ORDRE D’IMPORT (Paramètres → Import de données)\r\nChoisir le type indiqué, envoyer le fichier tel quel, vérifier l’aperçu puis valider.\r\n\r\n");
    for (i, f) in files.iter().enumerate() {
        let Some(entity) = f.entity else { continue };
        let module = entity.sig_module().map(|m| format!(" (module {m} de SIG requis)")).unwrap_or_default();
        out.push_str(&format!("{}. {} → type « {} »{module} : {} enregistrement(s)\r\n", i + 1, f.name, entity.label(), f.records));
    }
    out.push_str("\r\nÀ SAVOIR\r\n");
    out.push_str("- SIG ne lit pas les archives ZIP : extraire les fichiers avant de les importer.\r\n");
    out.push_str("- Les factures fournisseurs ajoutent leurs quantités au stock de SIG. Quand articles et factures fournisseurs sont exportés ensemble, le stock de départ en tient compte : importer les deux fichiers.\r\n");
    out.push_str("- Les factures clients arrivent au statut Brouillon et ne touchent pas au stock. Ce sont des pièces d’historique : ne pas les faire signer par le boîtier fiscal.\r\n");
    out.push_str("- Le détail des anomalies est dans rapport-anomalies.csv (ne pas l’importer).\r\n\r\nNON REPRIS PAR SIG\r\n");
    for (what, why) in NOT_IMPORTABLE {
        out.push_str(&format!("- {what} : {why}\r\n"));
    }
    let path = folder.join("LISEZ-MOI.txt");
    fs::write(&path, out).map_err(io("Écriture du mode d’emploi"))?;
    Ok(path)
}

pub fn write_zip(target: &Path, files: &[PathBuf]) -> Result<(), String> {
    let error = io("Création de l’archive ZIP");
    let mut zip = ZipStream::new(BufWriter::new(File::create(target).map_err(&error)?));
    for path in files {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        zip.start_entry(&name)?;
        zip.write_entry_data(&fs::read(path).map_err(&error)?)?;
        zip.finish_entry()?;
    }
    zip.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sig_export::catalogue::Entity;

    fn record(key: usize, rows: usize) -> Record {
        Record { key: key.to_string(), label: String::new(), rows: vec![vec![Cell::Number(1.0)]; rows], issues: vec![], excluded: None }
    }

    #[test]
    fn documents_are_never_split_and_files_stay_under_the_limit() {
        let records: Vec<Record> = (0..5).map(|i| record(i, 4_000)).collect();
        let parts = split(&records);
        assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), vec![2, 2, 1]);
        assert_eq!(split(&[record(0, MAX_ROWS_PER_FILE), record(1, 1)]).len(), 2);
        assert!(split(&[]).is_empty());
    }

    #[test]
    fn csv_uses_decimal_comma_and_quotes_what_needs_it() {
        assert_eq!(csv_cell(&Cell::Number(1.5)), "1,5");
        assert_eq!(csv_cell(&Cell::Number(1500.0)), "1500");
        assert_eq!(csv_cell(&Cell::Text("a;\"b\"".into())), "\"a;\"\"b\"\"\"");
        assert_eq!(Entity::Produits.file_stem(), "05-produits");
    }
}
