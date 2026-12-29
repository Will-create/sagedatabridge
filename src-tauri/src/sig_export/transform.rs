//! Mapping and validation: Sage records → rows SIG accepts without any manual change.
//! Pure functions: no database, no file. Every departure from the source is reported.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;
use serde::Serialize;

use super::catalogue::{Entity, SIG_VAT_GROUPS};
use super::normalize::{self as n, code_key, name_key, round};
use super::source::*;
use super::Options;

/// The importer reads at most 10 000 rows, titles included.
pub const MAX_ROWS_PER_FILE: usize = 9_999;
/// Difference on a document total below which SIG says nothing.
const TOTAL_TOLERANCE: f64 = 2.0;
/// Largest loss accepted on a line when its unit price is cut to two decimals.
const LINE_TOLERANCE: f64 = 0.5;
const FREIGHT_CODE: &str = "FRAIS_ANNEXES";
const FREIGHT_NAME: &str = "Frais de port et frais annexes";

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Cell {
    Empty,
    Number(f64),
    Text(String),
}

impl Cell {
    fn text(value: impl Into<String>) -> Self {
        let value = value.into();
        if value.is_empty() { Cell::Empty } else { Cell::Text(value) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct Issue {
    pub level: Level,
    /// Field the user can correct in the export screen.
    pub field: Option<&'static str>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Record {
    pub key: String,
    pub label: String,
    #[serde(skip)]
    pub rows: Vec<Vec<Cell>>,
    pub issues: Vec<Issue>,
    /// Set when the record is not exported.
    pub excluded: Option<String>,
}

impl Record {
    fn new(key: &str, label: &str) -> Self {
        Self { key: key.into(), label: label.into(), rows: vec![], issues: vec![], excluded: None }
    }

    fn note(&mut self, level: Level, field: Option<&'static str>, message: impl Into<String>) {
        self.issues.push(Issue { level, field, message: message.into() });
    }

    fn exclude(mut self, field: Option<&'static str>, reason: impl Into<String>) -> Self {
        let reason = reason.into();
        self.rows.clear();
        self.note(Level::Error, field, reason.clone());
        self.excluded = Some(reason);
        self
    }

    /// Left out by choice, or because SIG already has it: not an anomaly.
    fn skip(mut self, reason: impl Into<String>) -> Self {
        self.rows.clear();
        self.excluded = Some(reason.into());
        self
    }

    /// Text within the 255 characters SIG keeps.
    fn cut(&mut self, value: &str, label: &str, max: usize) -> String {
        let (short, was_cut) = n::truncate(value, max);
        if was_cut {
            self.note(Level::Warning, None, format!("{label} raccourci à {max} caractères."));
        }
        short
    }
}

#[derive(Debug, Clone)]
pub struct Dataset {
    pub entity: Entity,
    pub records: Vec<Record>,
}

/// Applies the corrections typed by the user to the Sage data, before anything else: documents
/// then refer to the corrected names and codes.
pub fn apply_corrections(source: &mut Source, options: &Options) {
    let get = |entity: Entity, key: &str, field: &str| -> Option<String> {
        options.corrections.get(&entity)?.get(key)?.get(field).map(|v| n::text(v))
    };
    for t in &mut source.tiers {
        let entity = tier_entity(t.kind);
        for (field, target) in [
            ("nom", &mut t.name),
            ("ifu", &mut t.ifu),
            ("email", &mut t.email),
            ("telephone", &mut t.phone),
        ] {
            if let Some(v) = get(entity, &t.key, field) {
                *target = v;
            }
        }
        if let Some(v) = get(entity, &t.key, "creation") {
            t.created = typed_date(&v);
        }
    }
    for a in &mut source.articles {
        for (field, target) in [("code", &mut a.code), ("designation", &mut a.name), ("prix", &mut a.price)] {
            if let Some(v) = get(Entity::Produits, &a.key, field) {
                *target = v;
            }
        }
        if let Some(v) = get(Entity::Produits, &a.key, "creation") {
            a.created = typed_date(&v);
        }
    }
}

fn tier_entity(kind: TierKind) -> Entity {
    match kind {
        TierKind::Client => Entity::Clients,
        TierKind::Supplier => Entity::Fournisseurs,
    }
}

fn document_entity(kind: DocumentKind) -> Entity {
    match kind {
        DocumentKind::Quote => Entity::Proformas,
        DocumentKind::SaleInvoice => Entity::Factures,
        DocumentKind::PurchaseInvoice => Entity::FacturesFournisseurs,
    }
}

/// VAT group or code written in the files.
#[derive(Debug, Clone, PartialEq)]
struct Vat {
    code: String,
    rate: f64,
    in_sig: bool,
}

struct VatMap<'a> {
    taxes: &'a [Tax],
    options: &'a Options,
}

impl VatMap<'_> {
    fn of(&self, tax: &Tax) -> Vat {
        let choice = self.options.vat_map.get(&tax.code).map(String::as_str).unwrap_or("");
        if let Some((group, rate)) = SIG_VAT_GROUPS.iter().find(|(g, _)| *g == choice) {
            return Vat { code: group.to_string(), rate: *rate, in_sig: true };
        }
        if choice != "own" {
            if let Some(vat) = standard(tax.rate) {
                return vat;
            }
        }
        // A one-letter code would be taken for a standard group of SIG and change its rate.
        let code = if code_key(&tax.code).chars().count() <= 1 { format!("TVA_{}", tax.code) } else { tax.code.clone() };
        Vat { code, rate: tax.rate, in_sig: false }
    }

    fn by_code(&self, code: &str) -> Option<&Tax> {
        self.taxes.iter().find(|t| t.code.eq_ignore_ascii_case(code))
    }

    fn by_rate(&self, rate: f64) -> Option<Vat> {
        standard(rate).or_else(|| {
            self.taxes
                .iter()
                .find(|t| exported_tax(t) && same_rate(t.rate, rate))
                .map(|t| self.of(t))
        })
    }

    /// First VAT among the taxes of the article, and whether it carries other taxes.
    fn of_article(&self, article: &Article) -> (Option<Vat>, bool) {
        let taxes: Vec<&Tax> = article.tax_codes.iter().filter_map(|c| self.by_code(c)).collect();
        let vat = taxes.iter().find(|t| t.is_vat).map(|t| self.of(t));
        (vat, taxes.iter().any(|t| !t.is_vat && t.rate != 0.0))
    }
}

/// A (exempt), B (18 %) and C (10 %) exist in every SIG.
fn standard(rate: f64) -> Option<Vat> {
    let code = [("A", 0.0), ("B", 18.0), ("C", 10.0)].into_iter().find(|(_, r)| same_rate(*r, rate))?;
    Some(Vat { code: code.0.into(), rate: code.1, in_sig: true })
}

fn same_rate(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.001
}

fn exported_tax(tax: &Tax) -> bool {
    tax.is_vat && tax.collected && (0.0..100.0).contains(&tax.rate)
}

/// Third party as the documents must name it.
#[derive(Debug, Clone)]
struct TierRef {
    name: String,
    ifu: String,
    removed: bool,
}

/// Article created for the documents: VAT different from the one of the article, or charges.
struct ExtraArticle {
    name: String,
    price: f64,
    unit: String,
    service: bool,
    vat: Vat,
    reason: String,
}

/// Oldest proven date of a record, for the "Date de création" column.
fn created(r: &mut Record, created: &Created, today: NaiveDate) -> Option<NaiveDate> {
    let valid = |value: &str| n::date(value).filter(|d| *d <= today);
    let (recorded, first_use) = (valid(&created.recorded), valid(&created.first_use));
    match (recorded, first_use) {
        (Some(date), Some(used)) if used < date => {
            r.note(
                Level::Info,
                Some("creation"),
                format!(
                    "Sage date la fiche du {}, mais elle est utilisée dès le {} : cette date plus ancienne est retenue.",
                    date.format("%d/%m/%Y"),
                    used.format("%d/%m/%Y")
                ),
            );
            Some(used)
        }
        (None, Some(used)) => {
            r.note(Level::Info, Some("creation"), "Sage n’a pas de date de création : date de la première utilisation retenue.");
            Some(used)
        }
        (None, None) => {
            r.note(Level::Warning, Some("creation"), "Date de création inconnue : SIG notera la date d’import.");
            None
        }
        (date, _) => date,
    }
}

fn day(date: Option<NaiveDate>) -> Cell {
    date.map_or(Cell::Empty, |d| Cell::Text(d.format("%d/%m/%Y").to_string()))
}

fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// Date typed by the user, as 31/12/2020 or 2020-12-31. It replaces both dates of Sage.
fn typed_date(value: &str) -> Created {
    let date = NaiveDate::parse_from_str(value, "%d/%m/%Y").map(|d| d.to_string()).unwrap_or_else(|_| value.to_string());
    Created { recorded: date, first_use: String::new() }
}

pub fn build(source: &Source, entities: &[Entity], options: &Options) -> Vec<Dataset> {
    let selected: HashSet<Entity> = entities.iter().copied().collect();
    let vat = VatMap { taxes: &source.taxes, options };

    // Inactive records are kept when an exported document needs them.
    let mut used_tiers: HashSet<(TierKind, &str)> = HashSet::new();
    let mut used_articles: HashSet<&str> = HashSet::new();
    for d in source.documents.iter().filter(|d| selected.contains(&document_entity(d.kind))) {
        used_tiers.insert((document_tier(d.kind), d.tier.as_str()));
        used_articles.extend(d.lines.iter().map(|l| l.article.as_str()));
    }

    let mut output: BTreeMap<Entity, Vec<Record>> = BTreeMap::new();
    let mut tier_refs: HashMap<(TierKind, String), TierRef> = HashMap::new();
    for kind in [TierKind::Client, TierKind::Supplier] {
        let records = tiers(source, kind, options, &used_tiers, &mut tier_refs);
        output.insert(tier_entity(kind), records);
    }
    let (depot_records, depot_codes) = depots(source, options);
    output.insert(Entity::Depots, depot_records);
    let article_codes = article_codes(source);

    let mut context = Documents {
        options,
        vat: &vat,
        tiers: &tier_refs,
        depots: if selected.contains(&Entity::Depots) { depot_codes } else { HashMap::new() },
        articles: source.articles.iter().map(|a| (a.key.as_str(), a)).collect(),
        article_codes: &article_codes,
        article_removed: |key: &str| options.is_excluded(Entity::Produits, key),
        with_articles: selected.contains(&Entity::Produits),
        extras: BTreeMap::new(),
        received: HashMap::new(),
        numbers: HashMap::new(),
    };
    for d in &source.documents {
        let entity = document_entity(d.kind);
        if selected.contains(&entity) {
            let record = context.document(d);
            output.entry(entity).or_default().push(record);
        }
    }
    let Documents { extras, received, .. } = context;

    output.insert(
        Entity::Produits,
        products(source, options, &vat, &article_codes, &used_articles, &received, &extras),
    );
    output.insert(Entity::Tva, taxes(source, options, &vat));

    Entity::ALL
        .into_iter()
        .filter(|e| selected.contains(e))
        .map(|entity| Dataset { entity, records: output.remove(&entity).unwrap_or_default() })
        .collect()
}

fn taxes(source: &Source, options: &Options, vat: &VatMap) -> Vec<Record> {
    let mut seen: HashSet<String> = HashSet::new();
    source
        .taxes
        .iter()
        .map(|t| {
            let mut r = Record::new(&t.code, &format!("{} {}", t.code, t.name));
            if !t.is_vat {
                return r.skip("Taxe autre que la TVA (parafiscale, montant fixe, intracommunautaire) : sans équivalent dans SIG.");
            }
            if !t.collected {
                return r.skip("TVA déductible : SIG ne gère que la TVA facturée aux clients.");
            }
            if !exported_tax(t) {
                return r.exclude(None, format!("Taux de {} % : ce n’est pas un taux de TVA facturable.", french(t.rate)));
            }
            if options.is_excluded(Entity::Tva, &t.code) {
                return r.skip("Exclu par l’utilisateur.");
            }
            let target = vat.of(t);
            if target.in_sig {
                let reason = format!("Déjà dans SIG : groupe {} ({} %).", target.code, french(target.rate));
                return if same_rate(target.rate, t.rate) {
                    r.skip(reason)
                } else {
                    r.note(Level::Warning, None, format!("Taux Sage {} % remplacé par le groupe {} à {} %.", french(t.rate), target.code, french(target.rate)));
                    r.skip(reason)
                };
            }
            if !seen.insert(code_key(&target.code)) {
                return r.exclude(None, "Code identique à une autre taxe pour SIG.");
            }
            // The account is an integer column in SIG.
            let account = match t.account.parse::<u32>() {
                Ok(v) if v <= i32::MAX as u32 => Cell::Number(v as f64),
                Ok(_) | Err(_) if !t.account.is_empty() => {
                    r.note(Level::Warning, None, format!("Compte {} non repris : SIG attend un nombre.", t.account));
                    Cell::Empty
                }
                _ => Cell::Empty,
            };
            r.note(Level::Info, None, "Taux hors des groupes officiels A à P : il sera créé dans SIG, mais le boîtier fiscal ne le connaît pas.");
            r.rows.push(vec![Cell::text(&target.code), Cell::text(&t.name), account, Cell::Number(t.rate)]);
            r
        })
        .collect()
}

fn depots(source: &Source, options: &Options) -> (Vec<Record>, HashMap<String, String>) {
    let mut taken = HashSet::new();
    let mut codes = HashMap::new();
    let records = source
        .depots
        .iter()
        .map(|d| {
            let mut r = Record::new(&d.key, &format!("{} {}", d.code, d.name));
            if options.is_excluded(Entity::Depots, &d.key) {
                return r.skip("Exclu par l’utilisateur.");
            }
            let code = unique_code(&d.code, &mut taken);
            if code != d.code {
                r.note(Level::Warning, None, format!("Code « {} » déjà pris pour SIG : exporté sous « {code} ».", d.code));
            }
            let name = if d.name.is_empty() { code.clone() } else { d.name.clone() };
            let name = r.cut(&name, "Libellé", n::MAX_TEXT);
            let date = created(&mut r, &d.created, today());
            let address = r.cut(&described(vec![d.address.clone()], date), "Description", n::MAX_TEXT);
            codes.insert(d.key.clone(), code.clone());
            r.rows.push(vec![Cell::text(code), Cell::text(name), Cell::text(address), day(date)]);
            r
        })
        .collect();
    (records, codes)
}

/// SIG ignores spaces, dots, dashes and case in codes: "CH-1" would overwrite "CH1".
fn unique_code(code: &str, taken: &mut HashSet<String>) -> String {
    let base = if code_key(code).is_empty() { format!("CODE_{}", code.chars().count()) } else { code.to_string() };
    let mut candidate = base.clone();
    let mut suffix = 2;
    while !taken.insert(code_key(&candidate)) {
        candidate = format!("{base}_{suffix}");
        suffix += 1;
    }
    candidate
}

fn tiers(
    source: &Source,
    kind: TierKind,
    options: &Options,
    used: &HashSet<(TierKind, &str)>,
    refs: &mut HashMap<(TierKind, String), TierRef>,
) -> Vec<Record> {
    let entity = tier_entity(kind);
    let list: Vec<&Tier> = source.tiers.iter().filter(|t| t.kind == kind).collect();
    let kept = |t: &Tier| {
        !t.name.is_empty()
            && !options.is_excluded(entity, &t.key)
            && (!t.inactive || options.include_inactive || used.contains(&(kind, t.key.as_str())))
    };

    // SIG merges a name without IFU with any record of the same name. The one that keeps the name
    // is the first with an IFU, otherwise the first of all.
    let mut names: HashMap<String, Vec<&Tier>> = HashMap::new();
    for t in list.iter().filter(|t| kept(t)) {
        names.entry(name_key(&t.name)).or_default().push(t);
    }
    let mut taken: HashSet<String> = names.keys().cloned().collect();
    let mut first_with_ifu: HashMap<String, &Tier> = HashMap::new();
    let mut records = Vec::with_capacity(list.len());

    for t in list {
        let mut r = Record::new(&t.key, &format!("{} {}", t.key, t.name));
        let slot = (kind, t.key.clone());
        let removed = |name: &str| TierRef { name: name.to_string(), ifu: t.ifu.clone(), removed: true };
        if options.is_excluded(entity, &t.key) {
            refs.insert(slot, removed(&t.name));
            records.push(r.skip("Exclu par l’utilisateur."));
            continue;
        }
        if t.name.is_empty() {
            refs.insert(slot, removed(""));
            records.push(r.exclude(Some("nom"), "Nom / raison sociale vide : obligatoire dans SIG."));
            continue;
        }
        if !kept(t) {
            refs.insert(slot, removed(&t.name));
            records.push(r.skip("En sommeil dans Sage."));
            continue;
        }
        if t.inactive && !options.include_inactive {
            r.note(Level::Info, None, "En sommeil dans Sage, exporté car des documents l’utilisent.");
        }

        let ifu_key = code_key(&t.ifu);
        if !ifu_key.is_empty() {
            if let Some(first) = first_with_ifu.get(&ifu_key) {
                let target = refs.get(&(kind, first.key.clone())).cloned();
                if let Some(target) = target {
                    refs.insert(slot, target);
                }
                let reason = format!(
                    "Même IFU ({}) que {} {} : SIG n’accepte qu’une fiche par IFU. Ses documents sont rattachés à cette fiche.",
                    t.ifu, first.key, first.name
                );
                records.push(r.exclude(Some("ifu"), reason));
                continue;
            }
            first_with_ifu.insert(ifu_key.clone(), t);
        }

        let name_id = name_key(&t.name);
        let group = &names[&name_id];
        let keeper = group.iter().find(|x| !code_key(&x.ifu).is_empty()).unwrap_or(&group[0]);
        let mut name = t.name.clone();
        if group.len() > 1 && ifu_key.is_empty() && keeper.key != t.key {
            name = format!("{} ({})", t.name, t.key);
            let mut suffix = 2;
            while !taken.insert(name_key(&name)) {
                name = format!("{} ({} {suffix})", t.name, t.key);
                suffix += 1;
            }
            r.note(
                Level::Warning,
                Some("nom"),
                format!("Doublon possible : même nom que {}. Exporté sous « {name} » pour que SIG ne fusionne pas les deux fiches.", keeper.key),
            );
        }
        let name = r.cut(&name, "Nom", n::MAX_TEXT);
        let address = r.cut(&t.address, "Adresse", n::MAX_TEXT);
        let place = r.cut(&t.place, "Localisation", n::MAX_TEXT);

        let account = if !t.key.is_empty()
            && t.key.len() <= 30
            && t.key.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        {
            Cell::text(&t.key)
        } else {
            r.note(Level::Warning, None, "Compte de tiers non repris : SIG n’accepte que lettres, chiffres, point et tiret.");
            Cell::Empty
        };
        let company = !ifu_key.is_empty() || kind == TierKind::Supplier;
        refs.insert(slot, TierRef { name: name.clone(), ifu: t.ifu.clone(), removed: false });
        let mut row = vec![
            Cell::text(name),
            Cell::text(address),
            Cell::text(place),
            Cell::text(&t.phone),
            Cell::text(&t.ifu),
            Cell::text(&t.rccm),
            account,
        ];
        if kind == TierKind::Client {
            if ifu_key.is_empty() {
                r.note(Level::Info, Some("ifu"), "Sans IFU : classé client consommateur (CC). L’IFU est obligatoire pour facturer une société.");
            }
            row.push(if t.email.is_empty() || n::is_email(&t.email) {
                Cell::text(&t.email)
            } else {
                r.note(Level::Warning, Some("email"), format!("Adresse e-mail « {} » incorrecte : non exportée.", t.email));
                Cell::Empty
            });
        }
        row.push(Cell::text(if company { "PM" } else { "CC" }));
        row.push(day(created(&mut r, &t.created, today())));
        r.rows.push(row);
        records.push(r);
    }
    records
}

/// Sage reference → code written in the files.
fn article_codes(source: &Source) -> HashMap<String, String> {
    let mut taken = HashSet::new();
    source
        .articles
        .iter()
        .map(|a| {
            let (code, _) = n::truncate(&a.code, 45);
            (a.key.clone(), unique_code(&code, &mut taken))
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn products(
    source: &Source,
    options: &Options,
    vat: &VatMap,
    codes: &HashMap<String, String>,
    used: &HashSet<&str>,
    received: &HashMap<String, f64>,
    extras: &BTreeMap<String, ExtraArticle>,
) -> Vec<Record> {
    let mut records: Vec<Record> = source
        .articles
        .iter()
        .map(|a| product(a, options, vat, &codes[&a.key], used, received.get(&a.key).copied().unwrap_or(0.0)))
        .collect();
    for (code, extra) in extras {
        let mut r = Record::new(code, &format!("{code} {}", extra.name));
        r.note(Level::Info, None, extra.reason.clone());
        r.rows.push(vec![
            Cell::text(code),
            Cell::text(&extra.name),
            Cell::Number(extra.price),
            Cell::Empty,
            Cell::text(&extra.unit),
            Cell::Empty,
            Cell::Empty,
            Cell::text(if extra.service { "LOCSER" } else { "LOCBIE" }),
            Cell::text(&extra.vat.code),
            Cell::Empty,
        ]);
        records.push(r);
    }
    records
}

/// SIG keeps this text today: the creation date is not lost while it has no field for it.
fn described(mut parts: Vec<String>, date: Option<NaiveDate>) -> String {
    if let Some(date) = date {
        parts.insert(0, format!("Créé dans Sage le {}", date.format("%d/%m/%Y")));
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" ; ")
}

fn product(a: &Article, options: &Options, vat: &VatMap, code: &str, used: &HashSet<&str>, received: f64) -> Record {
    let mut r = Record::new(&a.key, &format!("{} {}", a.key, a.name));
    if options.is_excluded(Entity::Produits, &a.key) {
        return r.skip("Exclu par l’utilisateur.");
    }
    if a.inactive && !options.include_inactive {
        if !used.contains(a.key.as_str()) {
            return r.skip("En sommeil dans Sage.");
        }
        r.note(Level::Info, None, "En sommeil dans Sage, exporté car des documents l’utilisent.");
    }
    if a.name.is_empty() {
        return r.exclude(Some("designation"), "Désignation vide : obligatoire dans SIG.");
    }
    let price = match n::number(&a.price) {
        Some(p) if p < 0.0 => return r.exclude(Some("prix"), "Prix négatif : refusé par SIG."),
        Some(p) => p,
        None if a.price.is_empty() => 0.0,
        None => return r.exclude(Some("prix"), format!("Prix « {} » : ce n’est pas un nombre.", a.price)),
    };
    if price == 0.0 {
        r.note(Level::Warning, Some("prix"), "Prix de vente à zéro.");
    } else if (round(price, 2) - price).abs() > 1e-6 {
        r.note(Level::Warning, Some("prix"), format!("Prix {} arrondi à deux décimales par SIG.", french(price)));
    }
    if code != a.code {
        r.note(
            Level::Warning,
            Some("code"),
            format!("SIG confond le code « {} » avec celui d’un autre article : exporté sous « {code} ».", a.code),
        );
    }
    let (target, other_taxes) = vat.of_article(a);
    let vat_cell = match &target {
        Some(v) => Cell::text(&v.code),
        None => {
            r.note(Level::Warning, None, "Aucune TVA de vente dans Sage : article exonéré dans SIG (groupe A).");
            Cell::text("A")
        }
    };
    if other_taxes {
        r.note(Level::Warning, None, "Taxes parafiscales de Sage non reprises : à saisir dans SIG si nécessaire.");
    }
    if a.has_variants {
        r.note(Level::Warning, None, "Article à gammes : SIG n’a pas de déclinaisons, un seul article est exporté.");
    }

    let service = !a.stock_tracked && options.untracked_are_services;
    let stock = if service || !a.stock_tracked || !options.include_stock {
        if received > 0.0 {
            r.note(Level::Warning, None, format!("Non suivi en stock dans Sage : l’import des achats ajoutera {} en stock dans SIG.", french(received)));
        }
        Cell::Empty
    } else {
        let current = round(a.stock, 3);
        let opening = round(current - received, 3);
        if current < 0.0 {
            r.note(Level::Warning, None, format!("Stock Sage négatif ({}) : exporté à zéro.", french(current)));
        } else if opening < 0.0 {
            r.note(
                Level::Warning,
                None,
                format!(
                    "Les achats exportés ({}) dépassent le stock Sage ({}) : après import, ramener le stock à {} (Stock → Ajustement).",
                    french(received), french(current), french(current)
                ),
            );
        } else if received > 0.0 {
            r.note(
                Level::Info,
                None,
                format!("Stock de départ {} : les factures d’achat exportées ajouteront {} pour retrouver {}.", french(opening), french(received), french(current)),
            );
        }
        Cell::Number(opening.max(0.0))
    };

    let name = r.cut(&a.name, "Désignation", n::MAX_TEXT);
    let unit = r.cut(&a.unit, "Unité", 50);
    let mut description = Vec::new();
    if !a.family.is_empty() {
        description.push(format!("Famille Sage : {}", a.family));
    }
    if !a.barcode.is_empty() {
        description.push(format!("Code-barres : {}", a.barcode));
    }
    let date = created(&mut r, &a.created, today());
    let description = r.cut(&described(description, date), "Description", n::MAX_TEXT);
    let (without_tax, with_tax) =
        if a.price_includes_tax { (Cell::Empty, Cell::Number(price)) } else { (Cell::Number(round(price, 2)), Cell::Empty) };
    r.rows.push(vec![
        Cell::text(code),
        Cell::text(name),
        without_tax,
        with_tax,
        Cell::text(unit),
        stock,
        Cell::text(description),
        Cell::text(if service { "LOCSER" } else { "LOCBIE" }),
        vat_cell,
        day(date),
    ]);
    r
}

fn document_tier(kind: DocumentKind) -> TierKind {
    if kind == DocumentKind::PurchaseInvoice { TierKind::Supplier } else { TierKind::Client }
}

struct Documents<'a, F: Fn(&str) -> bool> {
    options: &'a Options,
    vat: &'a VatMap<'a>,
    tiers: &'a HashMap<(TierKind, String), TierRef>,
    depots: HashMap<String, String>,
    articles: HashMap<&'a str, &'a Article>,
    article_codes: &'a HashMap<String, String>,
    article_removed: F,
    with_articles: bool,
    extras: BTreeMap<String, ExtraArticle>,
    /// Quantity each exported purchase invoice brings into stock, per article.
    received: HashMap<String, f64>,
    numbers: HashMap<Entity, HashSet<String>>,
}

impl<F: Fn(&str) -> bool> Documents<'_, F> {
    fn document(&mut self, d: &Document) -> Record {
        let entity = document_entity(d.kind);
        let purchase = d.kind == DocumentKind::PurchaseInvoice;
        let mut r = Record::new(&d.piece, &d.piece);
        if self.options.is_excluded(entity, &d.piece) {
            return r.skip("Exclu par l’utilisateur.");
        }
        if matches!(d.provenance, 1 | 2) {
            return r.exclude(None, "Avoir ou retour : SIG n’importe que des factures positives.");
        }
        let Some(date) = n::date(&d.date) else {
            return r.exclude(None, format!("Date « {} » absente ou hors limites.", d.date));
        };
        let Some(tier) = self.tiers.get(&(document_tier(d.kind), d.tier.clone())) else {
            return r.exclude(None, format!("Tiers « {} » introuvable dans Sage.", d.tier));
        };
        r.label = format!("{} {}", d.piece, tier.name);
        if tier.removed {
            return r.exclude(None, format!("Le tiers {} n’est pas exporté.", d.tier));
        }
        let tier = tier.clone();

        // LINES
        struct Out {
            code: String,
            name: String,
            quantity: f64,
            price: f64,
            amount: f64,
            rate: Option<f64>,
        }
        let mut lines: Vec<Out> = Vec::new();
        let mut received: Vec<(String, f64)> = Vec::new();
        let mut variants: Vec<(String, ExtraArticle)> = Vec::new();
        let mut comments = 0;
        for l in &d.lines {
            if l.quantity < 0.0 || l.amount < 0.0 {
                return r.exclude(None, format!("Ligne négative (« {} ») : SIG n’accepte que des quantités et prix positifs.", l.name));
            }
            if l.quantity == 0.0 && l.amount == 0.0 {
                comments += 1;
                continue;
            }
            let quantity = if l.quantity == 0.0 { 1.0 } else { round(l.quantity, 3) };
            if quantity == 0.0 {
                return r.exclude(None, format!("Quantité trop petite pour SIG (« {} »).", l.name));
            }
            let mut out = Out {
                code: String::new(),
                name: l.name.clone(),
                quantity,
                price: round(l.amount / quantity, 2),
                amount: l.amount,
                rate: l.vat_rate,
            };
            // Two decimals are not enough for a small unit price in a large quantity.
            if !purchase && (out.price * quantity - l.amount).abs() > LINE_TOLERANCE {
                out.name = format!("{} ({} × {})", l.name, french(quantity), french(round(l.amount / quantity, 6)));
                out.quantity = 1.0;
                out.price = round(l.amount, 2);
                r.note(Level::Info, None, format!("« {} » : prix unitaire trop fin pour SIG, ligne reprise en un montant global.", l.name));
            }
            if let Some(article) = self.articles.get(l.article.as_str()).copied() {
                if (self.article_removed)(&article.key) {
                    return r.exclude(None, format!("L’article {} n’est pas exporté.", article.key));
                }
                out.code = self.article_codes[&article.key].clone();
                if out.name.is_empty() {
                    out.name = article.name.clone();
                }
                let article_vat = self.vat.of_article(article).0;
                let article_rate = article_vat.map_or(0.0, |v| v.rate);
                if let Some(rate) = l.vat_rate.filter(|rate| !same_rate(*rate, article_rate)) {
                    match self.vat.by_rate(rate) {
                        // SIG taxes a line at the rate of its article, whatever the file says.
                        Some(vat) if self.with_articles && !purchase => {
                            let code = format!("{}_TVA{}", out.code, french(rate).replace(',', "_"));
                            out.name = format!("{} (TVA {} %)", out.name, french(rate));
                            variants.push((
                                code.clone(),
                                ExtraArticle {
                                    name: format!("{} (TVA {} %)", article.name, french(rate)),
                                    price: out.price,
                                    unit: article.unit.clone(),
                                    service: !article.stock_tracked && self.options.untracked_are_services,
                                    vat,
                                    reason: format!(
                                        "Créé pour les documents de {} facturés à {} % au lieu de {} % : SIG applique toujours la TVA de l’article.",
                                        article.key, french(rate), french(article_rate)
                                    ),
                                },
                            ));
                            out.code = code;
                        }
                        _ => r.note(
                            Level::Warning,
                            None,
                            format!("{} : TVA de {} % dans Sage, mais SIG appliquera {} % (TVA de l’article).", article.key, french(rate), french(article_rate)),
                        ),
                    }
                }
                if purchase {
                    received.push((article.key.clone(), out.quantity));
                }
            } else {
                if !l.article.is_empty() {
                    out.code = l.article.clone();
                }
                if out.name.is_empty() {
                    out.name = if l.article.is_empty() { "Ligne sans désignation".into() } else { l.article.clone() };
                }
                r.note(Level::Info, None, format!("« {} » n’est pas un article Sage : SIG le créera.", out.name));
            }
            lines.push(out);
        }
        if lines.is_empty() {
            return r.exclude(None, "Aucune ligne avec quantité ou montant.");
        }
        if comments > 0 {
            r.note(Level::Info, None, format!("{comments} ligne(s) de commentaire non reprise(s) : SIG exige une quantité et un prix."));
        }

        // FOOTER: Sage net = lines − cash discount + charges
        let gross: f64 = round(lines.iter().map(|l| l.amount).sum(), 2);
        let mut discount = round(gross * d.discount_rate / 100.0, 2);
        let net = d.total_net.map_or(gross - discount, |v| round(v, 2));
        let mut charges = round(net - (gross - discount), 2);
        if charges.abs() < 0.05 || charges < 0.0 {
            discount = round(discount - charges, 2); // cents, or another reduction of the footer
            charges = 0.0;
        }
        if discount < 0.0 {
            charges = -discount;
            discount = 0.0;
        }
        if purchase && (discount > 0.0 || charges > 0.0) && gross > 0.0 {
            // No global discount for purchases in SIG: spread over the unit prices.
            let factor = net / gross;
            for l in &mut lines {
                l.amount = round(l.amount * factor, 2);
                l.price = round(l.amount / l.quantity, 2);
            }
            r.note(Level::Info, None, format!("Remise et frais de pied ({}) répartis sur les prix : SIG n’a pas de remise globale à l’achat.", french(round(net - gross, 2))));
            discount = 0.0;
        } else if charges > 0.0 {
            let rate = lines[0].rate;
            let mut code = String::new();
            if let Some(vat) = rate.and_then(|rate| self.vat.by_rate(rate)).filter(|_| self.with_articles) {
                code = format!("{FREIGHT_CODE}_{}", vat.code);
                variants.push((
                    code.clone(),
                    ExtraArticle {
                        name: format!("{FREIGHT_NAME} (TVA {} %)", french(vat.rate)),
                        price: 0.0,
                        unit: String::new(),
                        service: true,
                        vat,
                        reason: "Créé pour les frais de port et de pied des documents.".into(),
                    },
                ));
            }
            r.note(Level::Info, None, format!("Frais de pied de document ({}) repris en ligne.", french(charges)));
            lines.push(Out { code, name: FREIGHT_NAME.into(), quantity: 1.0, price: charges, amount: charges, rate });
        }
        if discount > 0.0 {
            r.note(Level::Info, None, format!("Escompte ou remise de pied ({}) repris en remise globale.", french(discount)));
        }
        let computed: f64 = lines.iter().map(|l| round(l.quantity * l.price, 2)).sum::<f64>() - discount;
        if (computed - net).abs() > TOTAL_TOLERANCE {
            r.note(
                Level::Warning,
                None,
                format!("Total HT {} dans Sage, {} dans SIG (prix unitaires à deux décimales).", french(net), french(round(computed, 2))),
            );
        }
        if lines.len() > MAX_ROWS_PER_FILE {
            return r.exclude(None, format!("{} lignes : SIG en lit {MAX_ROWS_PER_FILE} au plus par fichier.", lines.len()));
        }

        // NUMBER: rows are grouped by it, compared without punctuation or accents.
        let numbers = self.numbers.entry(entity).or_default();
        let reference = r.cut(&d.reference, "Référence", n::MAX_TEXT);
        let mut number = d.piece.clone();
        if purchase && !name_key(&d.reference).is_empty() && !numbers.contains(&name_key(&d.reference)) {
            number = reference.clone();
        }
        let base = number.clone();
        let mut suffix = 2;
        while !numbers.insert(name_key(&number)) {
            number = format!("{base} ({suffix})");
            suffix += 1;
        }
        if number != base {
            r.note(Level::Warning, None, format!("Numéro déjà utilisé par une autre pièce : exporté sous « {number} »."));
        }

        for (code, extra) in variants {
            self.extras.entry(code).or_insert(extra);
        }
        for (key, quantity) in received {
            *self.received.entry(key).or_insert(0.0) += quantity;
        }

        let depot = self.depots.get(&d.depot).cloned().unwrap_or_default();
        let mut head = vec![
            Cell::text(&number),
            Cell::text(date.format("%d/%m/%Y").to_string()),
            Cell::text(&tier.name),
            Cell::text(&tier.ifu),
        ];
        match d.kind {
            DocumentKind::Quote | DocumentKind::SaleInvoice => head.extend([
                Cell::text(&reference),
                if discount > 0.0 { Cell::Number(discount) } else { Cell::Empty },
                Cell::text(depot),
            ]),
            DocumentKind::PurchaseInvoice => head.extend([
                Cell::text(if number == d.piece { reference.clone() } else { d.piece.clone() }),
                Cell::text(format!("Import Sage, pièce {}", d.piece)),
                Cell::text(depot),
            ]),
        }
        for l in lines {
            let name = r.cut(&l.name, "Désignation", n::MAX_TEXT);
            let mut row = head.clone();
            row.extend([
                Cell::text(l.code),
                Cell::text(name),
                Cell::Number(l.quantity),
                Cell::Number(l.price),
                Cell::Number(round(l.amount, 2)),
                l.rate.map_or(Cell::Empty, Cell::Number),
                Cell::Number(net),
                d.total_ttc.map_or(Cell::Empty, |v| Cell::Number(round(v, 2))),
            ]);
            r.rows.push(row);
        }
        r
    }
}

pub fn french(value: f64) -> String {
    round(value, 6).to_string().replace('.', ",")
}

#[cfg(test)]
#[path = "transform_tests.rs"]
mod tests;
