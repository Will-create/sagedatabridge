//! Read-only extraction. Every statement here is a SELECT, sent through the shared connection
//! layer. Columns are probed first: they differ between Sage versions.

use std::collections::{HashMap, HashSet};

use super::catalogue::Entity;
use super::normalize::{number, text};
use super::source::*;
use super::Options;
use crate::db::{self, DbClient, QueryExecutionContext};
use crate::sage_entity_service::{br, parse_string};

const TIMEOUT_SECS: u64 = 600;

const TABLES: [&str; 19] = [
    "F_COMPTET", "F_ARTICLE", "F_FAMILLE", "F_ARTCOMPTA", "F_FAMCOMPTA", "F_TAXE", "F_DEPOT",
    "F_ARTSTOCK", "F_DOCENTETE", "F_DOCLIGNE", "P_UNITE", "TTIERS", "TROLETIERS",
    "TCOMPTEGENERAL", "TSITE", "TADRESSE", "SDB_ARTICLE", "F_ECRITUREC", "P_DOSSIER",
];

/// Tables and columns that exist in the database.
pub struct Schema(HashMap<String, HashSet<String>>);

impl Schema {
    pub async fn probe(client: &mut DbClient) -> Result<Self, String> {
        let names = TABLES.map(|t| format!("'{t}'")).join(",");
        let sql = format!(
            "SELECT TABLE_NAME, COLUMN_NAME FROM INFORMATION_SCHEMA.COLUMNS \
             WHERE TABLE_SCHEMA = 'dbo' AND TABLE_NAME IN ({names})"
        );
        let mut tables: HashMap<String, HashSet<String>> = HashMap::new();
        for row in query(client, "schema", &sql).await? {
            tables.entry(row[0].to_uppercase()).or_default().insert(row[1].to_uppercase());
        }
        Ok(Self(tables))
    }

    pub fn has(&self, table: &str) -> bool {
        self.0.contains_key(table)
    }

    fn has_column(&self, table: &str, column: &str) -> bool {
        self.0.get(table).is_some_and(|c| c.contains(&column.to_uppercase()))
    }

    /// The column, or NULL when this version of Sage does not have it.
    fn col(&self, alias: &str, table: &str, column: &str) -> String {
        if self.has_column(table, column) {
            format!("{alias}.{}", br(column))
        } else {
            "CAST(NULL AS varchar(1))".to_string()
        }
    }

    /// A date as yyyy-mm-dd, whatever the regional settings of the server.
    fn day(&self, alias: &str, table: &str, column: &str) -> String {
        format!("CONVERT(varchar(10), {}, 120)", self.col(alias, table, column))
    }

    fn cols(&self, alias: &str, table: &str, columns: &[&str]) -> String {
        columns.iter().map(|c| self.col(alias, table, c)).collect::<Vec<_>>().join(", ")
    }

    pub fn edition(&self) -> Option<Edition> {
        if self.has("F_COMPTET") {
            Some(Edition::Sage100)
        } else if self.has("TTIERS") {
            Some(Edition::Sage1000)
        } else {
            None
        }
    }

    /// Why this database cannot provide the entity, or None when it can.
    pub fn missing(&self, entity: Entity) -> Option<&'static str> {
        let need = |tables: &[&str], reason| {
            if tables.iter().all(|t| self.has(t)) { None } else { Some(reason) }
        };
        match self.edition() {
            None => Some("Base non reconnue comme Sage 100 ou Sage 1000."),
            Some(Edition::Sage100) => match entity {
                Entity::Tva => need(&["F_TAXE"], "Table des taxes (F_TAXE) absente."),
                Entity::Clients | Entity::Fournisseurs => None,
                Entity::Depots => need(&["F_DEPOT"], "Pas de gestion commerciale dans cette base (F_DEPOT absente)."),
                Entity::Produits => need(&["F_ARTICLE"], "Pas de gestion commerciale dans cette base (F_ARTICLE absente)."),
                _ => need(&["F_DOCENTETE", "F_DOCLIGNE"], "Pas de gestion commerciale dans cette base (F_DOCENTETE absente)."),
            },
            Some(Edition::Sage1000) => match entity {
                Entity::Clients | Entity::Fournisseurs => need(
                    &["TROLETIERS", "TCOMPTEGENERAL"],
                    "Rôles des tiers (TROLETIERS) absents : impossible de distinguer clients et fournisseurs.",
                ),
                Entity::Produits => need(
                    &["SDB_ARTICLE"],
                    "Sage 1000 : seuls les articles créés dans Sage Data Bridge peuvent être exportés, et il n’y en a pas.",
                ),
                Entity::Tva => need(&["SDB_ARTICLE"], "Sage 1000 : aucun taux de TVA à reprendre pour SIG."),
                _ => Some("Non pris en charge pour Sage 1000 (Sage 100 uniquement)."),
            },
        }
    }
}

async fn query(client: &mut DbClient, name: &str, sql: &str) -> Result<Vec<Vec<String>>, String> {
    let context = QueryExecutionContext::new("sig_export", name)
        .with_database(client.config.database.clone())
        .with_timeout_secs(TIMEOUT_SECS);
    let data = db::execute_logged_query(client, sql, context).await?;
    Ok(data.rows.iter().map(|row| row.iter().map(|v| parse_string(Some(v))).collect()).collect())
}

fn amount(value: &str) -> f64 {
    number(value).unwrap_or(0.0)
}

fn flag(value: &str) -> bool {
    amount(value) != 0.0 || value.eq_ignore_ascii_case("true")
}

fn join(parts: &[&str], separator: &str) -> String {
    parts.iter().map(|p| text(p)).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(separator)
}

fn earliest(a: &str, b: &str) -> String {
    [text(a), text(b)].into_iter().filter(|d| !d.is_empty()).min().unwrap_or_default()
}

/// Number of Sage records per entity, before any selection.
pub async fn count(client: &mut DbClient, schema: &Schema, entity: Entity) -> Result<i64, String> {
    let sql = match (schema.edition(), entity) {
        (Some(Edition::Sage100), Entity::Tva) => "SELECT COUNT(*) FROM F_TAXE".to_string(),
        (Some(Edition::Sage100), Entity::Depots) => "SELECT COUNT(*) FROM F_DEPOT".into(),
        (Some(Edition::Sage100), Entity::Clients) => "SELECT COUNT(*) FROM F_COMPTET WHERE CT_Type = 0".into(),
        (Some(Edition::Sage100), Entity::Fournisseurs) => "SELECT COUNT(*) FROM F_COMPTET WHERE CT_Type = 1".into(),
        (Some(Edition::Sage100), Entity::Produits) => "SELECT COUNT(*) FROM F_ARTICLE".into(),
        (Some(Edition::Sage100), document) => {
            format!("SELECT COUNT(*) FROM F_DOCENTETE WHERE DO_Type IN ({})", types(document))
        }
        (Some(Edition::Sage1000), Entity::Clients | Entity::Fournisseurs) => {
            let prefix = if entity == Entity::Clients { "41" } else { "40" };
            format!(
                "SELECT COUNT(DISTINCT r.oidTiers) FROM TROLETIERS r \
                 INNER JOIN TCOMPTEGENERAL g ON g.oid = r.oidcomptePrivilegie WHERE g.codeCompte LIKE '{prefix}%'"
            )
        }
        (Some(Edition::Sage1000), Entity::Produits) => "SELECT COUNT(*) FROM SDB_ARTICLE".into(),
        (Some(Edition::Sage1000), Entity::Tva) => "SELECT COUNT(DISTINCT taux_tva) FROM SDB_ARTICLE".into(),
        _ => return Ok(0),
    };
    let rows = query(client, "count", &sql).await?;
    Ok(rows.first().and_then(|r| r.first()).and_then(|v| number(v)).unwrap_or(0.0) as i64)
}

fn types(entity: Entity) -> &'static str {
    match entity {
        Entity::Proformas => "0",
        Entity::Factures => "6, 7",
        _ => "16, 17",
    }
}

/// Reads what the selected entities need, including the records they refer to.
pub async fn load(
    client: &mut DbClient,
    schema: &Schema,
    entities: &[Entity],
    options: &Options,
    mut step: impl FnMut(&str) -> Result<(), String>,
) -> Result<Source, String> {
    let edition = schema.edition().ok_or("Cette base n’est pas une base Sage 100 ou Sage 1000 reconnue.")?;
    let mut source = Source::default();
    let documents: Vec<Entity> = entities.iter().copied().filter(|e| e.is_document()).collect();
    let wants = |e: Entity| entities.contains(&e);

    if edition == Edition::Sage1000 {
        if wants(Entity::Clients) || wants(Entity::Fournisseurs) {
            step("Lecture des tiers")?;
            source.tiers = sage1000_tiers(client, schema, options).await?;
        }
        if wants(Entity::Produits) || wants(Entity::Tva) {
            step("Lecture des articles")?;
            sage1000_articles(client, schema, &mut source).await?;
        }
        return Ok(source);
    }

    if schema.has("F_TAXE") && (wants(Entity::Tva) || wants(Entity::Produits) || !documents.is_empty()) {
        step("Lecture des taxes")?;
        source.taxes = taxes(client, schema).await?;
    }
    if schema.has("F_DEPOT") && wants(Entity::Depots) {
        step("Lecture des dépôts")?;
        source.depots = depots(client, schema).await?;
    }
    if wants(Entity::Clients) || wants(Entity::Fournisseurs) || !documents.is_empty() {
        step("Lecture des tiers")?;
        source.tiers = tiers(client, schema, options).await?;
    }
    if schema.has("F_ARTICLE") && (wants(Entity::Produits) || !documents.is_empty()) {
        step("Lecture des articles")?;
        source.articles = articles(client, schema).await?;
    }
    for entity in documents {
        step("Lecture des documents")?;
        source.documents.extend(read_documents(client, schema, entity, options).await?);
    }
    Ok(source)
}

async fn taxes(client: &mut DbClient, s: &Schema) -> Result<Vec<Tax>, String> {
    let columns = s.cols("t", "F_TAXE", &["TA_Code", "TA_Intitule", "CG_Num", "TA_Taux", "TA_TTaux", "TA_Type", "TA_Sens"]);
    let rows = query(client, "taxes", &format!("SELECT {columns} FROM F_TAXE t ORDER BY t.TA_Code")).await?;
    Ok(rows
        .iter()
        .map(|r| Tax {
            code: text(&r[0]),
            name: text(&r[1]),
            account: text(&r[2]),
            rate: amount(&r[3]),
            // TA_TTaux 0 = percentage, TA_Type 0 = VAT on debits (others: parafiscal, intra-community…)
            is_vat: amount(&r[4]) == 0.0 && amount(&r[5]) == 0.0,
            collected: amount(&r[6]) == 1.0,
        })
        .collect())
}

async fn depots(client: &mut DbClient, s: &Schema) -> Result<Vec<Depot>, String> {
    let columns = s.cols("d", "F_DEPOT", &["DE_No", "DE_Code", "DE_Intitule", "DE_Adresse", "DE_Complement", "DE_CodePostal", "DE_Ville"]);
    let created = s.day("d", "F_DEPOT", "cbCreation");
    let rows = query(client, "depots", &format!("SELECT {columns}, {created} FROM F_DEPOT d ORDER BY d.DE_No")).await?;
    Ok(rows
        .iter()
        .map(|r| Depot {
            key: text(&r[0]),
            code: if text(&r[1]).is_empty() { format!("DEPOT{}", text(&r[0])) } else { text(&r[1]) },
            name: text(&r[2]),
            address: join(&[&r[3], &r[4], &r[5], &r[6]], ", "),
            created: Created { recorded: text(&r[7]), first_use: String::new() },
        })
        .collect())
}

async fn tiers(client: &mut DbClient, s: &Schema, options: &Options) -> Result<Vec<Tier>, String> {
    let columns = s.cols(
        "t",
        "F_COMPTET",
        &[
            "CT_Num", "CT_Intitule", "CT_Type", "CT_Adresse", "CT_Complement", "CT_CodePostal", "CT_Ville",
            "CT_Pays", "CT_Telephone", "CT_EMail", "CT_Identifiant", "CT_Siret", "CT_Sommeil",
        ],
    );
    let created = s.day("t", "F_COMPTET", "cbCreation");
    let mut uses = Vec::new();
    let mut joins = String::new();
    if s.has("F_DOCENTETE") {
        joins.push_str(" LEFT JOIN (SELECT DO_Tiers, MIN(DO_Date) AS d FROM F_DOCENTETE WHERE DO_Date >= '19500101' GROUP BY DO_Tiers) fd ON fd.DO_Tiers = t.CT_Num");
        uses.push("CONVERT(varchar(10), fd.d, 120)");
    }
    if s.has("F_ECRITUREC") {
        // JM_Date is the first day of the period, EC_Jour the day in the month.
        joins.push_str(" LEFT JOIN (SELECT CT_Num, MIN(DATEADD(day, CASE WHEN EC_Jour BETWEEN 1 AND 31 THEN EC_Jour - 1 ELSE 0 END, JM_Date)) AS d FROM F_ECRITUREC WHERE JM_Date >= '19500101' GROUP BY CT_Num) fe ON fe.CT_Num = t.CT_Num");
        uses.push("CONVERT(varchar(10), fe.d, 120)");
    }
    uses.resize(2, "CAST(NULL AS varchar(1))");
    let sql = format!(
        "SELECT {columns}, {created}, {} FROM F_COMPTET t{joins} WHERE t.CT_Type IN (0, 1) ORDER BY t.CT_Num",
        uses.join(", ")
    );
    let rows = query(client, "tiers", &sql).await?;
    Ok(rows
        .iter()
        .map(|r| {
            let field = |choice: &str| match choice {
                "identifiant" => text(&r[10]),
                "siret" => text(&r[11]),
                _ => String::new(),
            };
            Tier {
                kind: if amount(&r[2]) == 0.0 { TierKind::Client } else { TierKind::Supplier },
                key: text(&r[0]),
                name: text(&r[1]),
                address: join(&[&r[3], &r[4]], ", "),
                place: join(&[&join(&[&r[5], &r[6]], " "), &r[7]], ", "),
                phone: text(&r[8]),
                email: text(&r[9]),
                ifu: field(&options.ifu_field),
                rccm: field(&options.rccm_field),
                inactive: flag(&r[12]),
                created: Created { recorded: text(&r[13]), first_use: earliest(&r[14], &r[15]) },
            }
        })
        .collect())
}

async fn articles(client: &mut DbClient, s: &Schema) -> Result<Vec<Article>, String> {
    let mut select = vec![s.cols(
        "a",
        "F_ARTICLE",
        &[
            "AR_Ref", "AR_Design", "FA_CodeFamille", "AR_CodeBarre", "AR_PrixVen", "AR_PrixTTC",
            "AR_SuiviStock", "AR_Gamme1", "AR_Sommeil",
        ],
    )];
    let mut joins = String::new();
    let null = "CAST(NULL AS varchar(1))";

    if s.has("P_UNITE") && s.has_column("P_UNITE", "cbIndice") && s.has_column("F_ARTICLE", "AR_UniteVen") {
        joins.push_str(" LEFT JOIN P_UNITE u ON u.cbIndice = a.AR_UniteVen");
        select.push("u.U_Intitule".into());
    } else {
        select.push(null.into());
    }
    if s.has_column("F_FAMILLE", "FA_Type") {
        joins.push_str(" LEFT JOIN F_FAMILLE f ON f.FA_CodeFamille = a.FA_CodeFamille AND f.FA_Type = 0");
        select.push("f.FA_Intitule".into());
    } else {
        select.push(null.into());
    }
    if s.has("F_ARTSTOCK") {
        joins.push_str(" LEFT JOIN (SELECT AR_Ref, SUM(AS_QteSto) AS q FROM F_ARTSTOCK GROUP BY AR_Ref) st ON st.AR_Ref = a.AR_Ref");
        select.push("st.q".into());
    } else {
        select.push(null.into());
    }
    // Taxes of the first sales category: those of the article, otherwise those of its family.
    for (alias, table, key, prefix) in [
        ("ac", "F_ARTCOMPTA", "AR_Ref", "ACP"),
        ("fc", "F_FAMCOMPTA", "FA_CodeFamille", "FCP"),
    ] {
        if s.has(table) {
            joins.push_str(&format!(
                " LEFT JOIN {table} {alias} ON {alias}.{key} = a.{key} AND {alias}.{prefix}_Type = 0 AND {alias}.{prefix}_Champ = 1"
            ));
        }
        for n in 1..=3 {
            select.push(s.col(alias, table, &format!("{prefix}_ComptaCPT_Taxe{n}")));
        }
    }
    select.push(s.day("a", "F_ARTICLE", "cbCreation"));
    if s.has("F_DOCLIGNE") && s.has("F_DOCENTETE") {
        joins.push_str(
            " LEFT JOIN (SELECT l.AR_Ref, MIN(h.DO_Date) AS d FROM F_DOCLIGNE l INNER JOIN F_DOCENTETE h \
             ON h.DO_Type = l.DO_Type AND h.DO_Piece = l.DO_Piece WHERE h.DO_Date >= '19500101' GROUP BY l.AR_Ref) fu ON fu.AR_Ref = a.AR_Ref",
        );
        select.push("CONVERT(varchar(10), fu.d, 120)".into());
    } else {
        select.push(null.into());
    }
    let sql = format!("SELECT {} FROM F_ARTICLE a{joins} ORDER BY a.AR_Ref", select.join(", "));
    let rows = query(client, "articles", &sql).await?;
    let mut seen = HashSet::new();
    Ok(rows
        .iter()
        .filter(|r| seen.insert(r[0].clone()))
        .map(|r| {
            let codes = |from: usize| -> Vec<String> {
                r[from..from + 3].iter().map(|c| text(c)).filter(|c| !c.is_empty()).collect()
            };
            let own = codes(12);
            Article {
                key: text(&r[0]),
                code: text(&r[0]),
                name: text(&r[1]),
                family: join(&[&r[2], &r[10]], " - "),
                barcode: text(&r[3]),
                unit: text(&r[9]),
                price: text(&r[4]),
                price_includes_tax: flag(&r[5]),
                stock_tracked: flag(&r[6]),
                stock: amount(&r[11]),
                tax_codes: if own.is_empty() { codes(15) } else { own },
                has_variants: flag(&r[7]),
                inactive: flag(&r[8]),
                created: Created { recorded: text(&r[18]), first_use: text(&r[19]) },
            }
        })
        .collect())
}

async fn read_documents(
    client: &mut DbClient,
    s: &Schema,
    entity: Entity,
    options: &Options,
) -> Result<Vec<Document>, String> {
    let kind = match entity {
        Entity::Proformas => DocumentKind::Quote,
        Entity::Factures => DocumentKind::SaleInvoice,
        _ => DocumentKind::PurchaseInvoice,
    };
    let mut filter = format!("h.DO_Type IN ({})", types(entity));
    for (operator, value) in [(">=", &options.date_from), ("<=", &options.date_to)] {
        if !value.is_empty() {
            let day = super::normalize::date(value).ok_or_else(|| format!("Date incorrecte : {value}"))?;
            filter.push_str(&format!(" AND h.DO_Date {operator} '{}'", day.format("%Y%m%d")));
        }
    }
    let columns = s.cols(
        "h",
        "F_DOCENTETE",
        &[
            "DO_Type", "DO_Piece", "DO_Ref", "DO_Tiers", "DE_No", "DO_Provenance", "DO_TxEscompte",
            "DO_TotalHTNet", "DO_TotalTTC",
        ],
    );
    let headers = query(
        client,
        "documents",
        &format!(
            "SELECT CONVERT(varchar(10), h.DO_Date, 120), {columns} FROM F_DOCENTETE h \
             WHERE {filter} ORDER BY h.DO_Date, h.DO_Type, h.DO_Piece"
        ),
    )
    .await?;
    let columns = s.cols(
        "l",
        "F_DOCLIGNE",
        &["DO_Type", "DO_Piece", "AR_Ref", "DL_Design", "DL_Qte", "DL_MontantHT", "DL_Taxe1", "DL_TypeTaux1", "DL_TypeTaxe1"],
    );
    let lines = query(
        client,
        "document_lines",
        &format!(
            "SELECT {columns} FROM F_DOCLIGNE l INNER JOIN F_DOCENTETE h \
             ON h.DO_Type = l.DO_Type AND h.DO_Piece = l.DO_Piece \
             WHERE {filter} ORDER BY l.DO_Type, l.DO_Piece, l.DL_Ligne"
        ),
    )
    .await?;

    let mut by_document: HashMap<(String, String), Vec<Line>> = HashMap::new();
    for r in &lines {
        let is_vat = amount(&r[7]) == 0.0 && amount(&r[8]) == 0.0;
        by_document.entry((text(&r[0]), text(&r[1]))).or_default().push(Line {
            article: text(&r[2]),
            name: text(&r[3]),
            quantity: amount(&r[4]),
            amount: amount(&r[5]),
            vat_rate: if is_vat { number(&r[6]) } else { None },
        });
    }
    Ok(headers
        .iter()
        .map(|r| Document {
            kind,
            date: text(&r[0]),
            piece: text(&r[2]),
            reference: text(&r[3]),
            tier: text(&r[4]),
            depot: text(&r[5]),
            provenance: amount(&r[6]) as i64,
            discount_rate: amount(&r[7]),
            total_net: number(&r[8]),
            total_ttc: number(&r[9]),
            lines: by_document.remove(&(text(&r[1]), text(&r[2]))).unwrap_or_default(),
        })
        .collect())
}

// SAGE 1000

async fn sage1000_tiers(client: &mut DbClient, s: &Schema, options: &Options) -> Result<Vec<Tier>, String> {
    let mut columns = vec![
        "LEFT(g.codeCompte, 2)".to_string(),
        s.cols(
            "t",
            "TTIERS",
            &["code", "raisonSociale", "Caption", "nom", "prenom", "eMail", "codeSIRET", "numeroTVACEE", "immatriculationRegistre"],
        ),
        s.col("r", "TROLETIERS", "enActivite"),
        s.day("t", "TTIERS", "dateCreation"),
        s.day("r", "TROLETIERS", "dateCreation"),
    ];
    let mut joins = String::new();
    if s.has_column("TROLETIERS", "oidsitePrivilegie") && s.has_column("TSITE", "oidAdresse") && s.has("TADRESSE") {
        joins.push_str(" LEFT JOIN TSITE si ON si.oid = r.oidsitePrivilegie LEFT JOIN TADRESSE ad ON ad.oid = si.oidAdresse");
        columns.push(s.cols(
            "ad",
            "TADRESSE",
            &["nomRueVoie", "complementAdresse", "codePostal", "ville", "telephone1", "eMail"],
        ));
    }
    let sql = format!(
        "SELECT {} FROM TROLETIERS r INNER JOIN TTIERS t ON t.oid = r.oidTiers \
         INNER JOIN TCOMPTEGENERAL g ON g.oid = r.oidcomptePrivilegie{joins} \
         WHERE LEFT(g.codeCompte, 2) IN ('40', '41') ORDER BY t.code",
        columns.join(", ")
    );
    let mut seen = HashSet::new();
    Ok(query(client, "sage1000_tiers", &sql)
        .await?
        .iter()
        .filter_map(|r| {
            let kind = if r[0] == "41" { TierKind::Client } else { TierKind::Supplier };
            let key = text(&r[1]);
            if !seen.insert((kind, key.clone())) {
                return None; // several roles of the same kind
            }
            let extra = |i: usize| r.get(i).map(|v| text(v)).unwrap_or_default();
            let name = [text(&r[2]), text(&r[3]), join(&[&r[4], &r[5]], " ")]
                .into_iter()
                .find(|n| !n.is_empty())
                .unwrap_or_default();
            // Same choice as in Sage 100: tax identifier, or company registration number.
            let field = |choice: &str| match choice {
                "identifiant" => text(&r[8]),
                "siret" if text(&r[7]).is_empty() => text(&r[9]),
                "siret" => text(&r[7]),
                _ => String::new(),
            };
            Some(Tier {
                kind,
                key,
                name,
                address: join(&[&extra(13), &extra(14)], ", "),
                place: join(&[&extra(15), &extra(16)], " "),
                phone: extra(17),
                email: if text(&r[6]).is_empty() { extra(18) } else { text(&r[6]) },
                ifu: field(&options.ifu_field),
                rccm: field(&options.rccm_field),
                inactive: !r[10].is_empty() && !flag(&r[10]),
                created: Created { recorded: earliest(&r[11], &r[12]), first_use: String::new() },
            })
        })
        .collect())
}

/// Sage 1000 has no article table: these are the articles created in the invoicing of Sage Data Bridge.
async fn sage1000_articles(client: &mut DbClient, s: &Schema, source: &mut Source) -> Result<(), String> {
    if !s.has("SDB_ARTICLE") {
        return Ok(());
    }
    let columns = s.cols(
        "a",
        "SDB_ARTICLE",
        &["code", "libelle", "prix_ht", "taux_tva", "unite", "category", "en_activite", "created_at"],
    );
    for r in query(client, "sage1000_articles", &format!("SELECT {columns} FROM SDB_ARTICLE a ORDER BY a.code")).await? {
        let mut tax_codes = Vec::new();
        if let Some(rate) = number(&r[3]) {
            let rate = super::normalize::round(if rate > 0.0 && rate < 1.0 { rate * 100.0 } else { rate }, 4);
            let code = format!("TVA{rate}").replace('.', "_");
            if !source.taxes.iter().any(|t| t.code == code) {
                source.taxes.push(Tax {
                    code: code.clone(),
                    name: format!("TVA {rate} %").replace('.', ","),
                    account: String::new(),
                    rate,
                    is_vat: true,
                    collected: true,
                });
            }
            tax_codes.push(code);
        }
        source.articles.push(Article {
            key: text(&r[0]),
            code: text(&r[0]),
            name: text(&r[1]),
            price: text(&r[2]),
            unit: text(&r[4]),
            family: text(&r[5]),
            stock_tracked: true,
            inactive: !r[6].is_empty() && !flag(&r[6]),
            created: Created { recorded: text(&r[7]), first_use: String::new() },
            tax_codes,
            ..Article::default()
        });
    }
    Ok(())
}
