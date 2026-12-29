use super::*;
use std::collections::HashMap;

fn tier(kind: TierKind, key: &str, name: &str, ifu: &str) -> Tier {
    Tier {
        kind,
        key: key.into(),
        name: name.into(),
        address: String::new(),
        place: String::new(),
        phone: String::new(),
        email: String::new(),
        ifu: ifu.into(),
        rccm: String::new(),
        inactive: false,
        created: Created { recorded: "2020-01-15".into(), first_use: String::new() },
    }
}

fn article(key: &str, price: &str, tax: &str) -> Article {
    Article {
        key: key.into(),
        code: key.into(),
        name: format!("Article {key}"),
        price: price.into(),
        stock_tracked: true,
        stock: 10.0,
        tax_codes: vec![tax.into()],
        ..Article::default()
    }
}

fn tax(code: &str, rate: f64) -> Tax {
    Tax { code: code.into(), name: format!("TVA {rate}"), account: "4457120".into(), rate, is_vat: true, collected: true }
}

fn line(article: &str, quantity: f64, amount: f64, rate: f64) -> Line {
    Line { article: article.into(), name: format!("Ligne {article}"), quantity, amount, vat_rate: Some(rate) }
}

fn document(kind: DocumentKind, piece: &str, tier: &str, lines: Vec<Line>) -> Document {
    Document {
        kind,
        piece: piece.into(),
        date: "2025-03-31".into(),
        reference: String::new(),
        tier: tier.into(),
        depot: String::new(),
        provenance: 0,
        discount_rate: 0.0,
        total_net: None,
        total_ttc: None,
        lines,
    }
}

fn source() -> Source {
    let mut s = Source::default();
    s.taxes = vec![tax("C18", 18.0), tax("C20", 20.0), tax("C00", 0.0)];
    s.tiers = vec![tier(TierKind::Client, "C1", "Alpha", ""), tier(TierKind::Supplier, "F1", "Fournisseur", "")];
    s.articles = vec![article("A1", "100", "C18"), article("A2", "50", "C20")];
    s
}

fn run(s: &Source, entities: &[Entity]) -> HashMap<Entity, Vec<Record>> {
    build(s, entities, &Options::default()).into_iter().map(|d| (d.entity, d.records)).collect()
}

fn column(entity: Entity, row: &[Cell], title: &str) -> Cell {
    row[entity.headers().iter().position(|h| *h == title).unwrap()].clone()
}

fn t(value: &str) -> Cell {
    Cell::Text(value.into())
}

#[test]
fn every_row_has_one_cell_per_title() {
    let mut s = source();
    s.depots = vec![Depot { key: "1".into(), code: "01".into(), name: "Siège".into(), address: String::new(), created: Created::default() }];
    s.documents = [DocumentKind::Quote, DocumentKind::SaleInvoice, DocumentKind::PurchaseInvoice]
        .into_iter()
        .map(|k| document(k, "P1", if k == DocumentKind::PurchaseInvoice { "F1" } else { "C1" }, vec![line("A1", 1.0, 100.0, 18.0)]))
        .collect();
    for (entity, records) in run(&s, &Entity::ALL) {
        assert!(records.iter().any(|r| !r.rows.is_empty()), "{entity:?}");
        for row in records.iter().flat_map(|r| &r.rows) {
            assert_eq!(row.len(), entity.headers().len(), "{entity:?}");
        }
    }
}

#[test]
fn standard_rates_use_the_groups_of_sig_and_others_are_created() {
    let out = run(&source(), &[Entity::Tva, Entity::Produits]);
    let vat = &out[&Entity::Tva];
    assert!(vat[0].excluded.as_ref().unwrap().contains("groupe B"));
    assert_eq!(vat[1].rows[0], vec![t("C20"), t("TVA 20"), Cell::Number(4457120.0), Cell::Number(20.0)]);
    let title = "TVA (groupe ou taux)";
    let groups: Vec<Cell> = out[&Entity::Produits].iter().map(|r| column(Entity::Produits, &r.rows[0], title)).collect();
    assert_eq!(groups, vec![t("B"), t("C20")]);
}

#[test]
fn a_one_letter_sage_code_never_overwrites_a_sig_group() {
    let mut s = source();
    s.taxes = vec![tax("B", 20.0)];
    assert_eq!(run(&s, &[Entity::Tva])[&Entity::Tva][0].rows[0][0], t("TVA_B"));
}

#[test]
fn same_names_and_same_ifu_are_not_merged_silently() {
    let mut s = source();
    s.tiers = vec![
        tier(TierKind::Client, "C1", "Société Été", ""),
        tier(TierKind::Client, "C2", "SOCIETE ETE", ""),
        tier(TierKind::Client, "C3", "Beta", "00012345A"),
        tier(TierKind::Client, "C4", "Beta agence", "0001 2345-A"),
    ];
    s.documents = vec![document(DocumentKind::SaleInvoice, "FA1", "C4", vec![line("A1", 1.0, 1.0, 18.0)])];
    let out = run(&s, &[Entity::Clients, Entity::Factures]);
    let clients = &out[&Entity::Clients];
    assert_eq!(clients[1].rows[0][0], t("SOCIETE ETE (C2)"));
    assert!(clients[3].excluded.as_ref().unwrap().contains("Même IFU"));
    // The documents of the second record follow the first one.
    assert_eq!(out[&Entity::Factures][0].rows[0][2], t("Beta"));
    assert_eq!(column(Entity::Clients, &clients[2].rows[0], "Catégorie"), t("PM"));
}

#[test]
fn codes_that_sig_confuses_are_renamed_everywhere() {
    let mut s = source();
    s.articles = vec![article("CH1", "1", "C18"), article("CH-1", "2", "C18")];
    s.documents = vec![document(DocumentKind::SaleInvoice, "FA1", "C1", vec![line("CH-1", 1.0, 2.0, 18.0)])];
    let out = run(&s, &[Entity::Produits, Entity::Factures]);
    assert_eq!(out[&Entity::Produits][1].rows[0][0], t("CH-1_2"));
    assert_eq!(column(Entity::Factures, &out[&Entity::Factures][0].rows[0], "Article (code)"), t("CH-1_2"));
}

#[test]
fn prices_and_stock() {
    let mut s = source();
    s.articles = vec![
        Article { price_includes_tax: true, ..article("A1", "118", "C18") },
        article("A2", "-1", "C18"),
        article("A3", "abc", "C18"),
        Article { stock: -4.0, ..article("A4", "1", "") },
        Article { stock_tracked: false, ..article("A5", "1", "C18") },
        Article { inactive: true, ..article("A6", "1", "C18") },
    ];
    let p = run(&s, &[Entity::Produits]).remove(&Entity::Produits).unwrap();
    assert_eq!((p[0].rows[0][2].clone(), p[0].rows[0][3].clone()), (Cell::Empty, Cell::Number(118.0)));
    assert!(p[1].excluded.is_some() && p[2].excluded.is_some());
    assert_eq!(p[3].rows[0][5], Cell::Number(0.0));
    assert_eq!(p[3].rows[0][8], t("A"));
    assert_eq!((p[4].rows[0][5].clone(), p[4].rows[0][7].clone()), (Cell::Empty, t("LOCSER")));
    assert!(p[5].excluded.as_ref().unwrap().contains("sommeil"));
}

#[test]
fn footer_discount_and_charges_give_the_sage_total() {
    // FA00007 of the BIJOU demo company: 590 − 3 % + 15 of freight = 587.30
    let mut s = source();
    let mut d = document(DocumentKind::SaleInvoice, "FA7", "C1", vec![line("A2", 1.0, 590.0, 20.0)]);
    d.discount_rate = 3.0;
    d.total_net = Some(587.3);
    s.documents = vec![d];
    let out = run(&s, &[Entity::Produits, Entity::Factures]);
    let rows = &out[&Entity::Factures][0].rows;
    let get = |row: usize, title| column(Entity::Factures, &rows[row], title);
    assert_eq!(get(0, "Remise globale (montant)"), Cell::Number(17.7));
    assert_eq!(get(1, "Prix unitaire HT"), Cell::Number(15.0));
    assert_eq!(get(1, "Article (code)"), t("FRAIS_ANNEXES_C20"));
    assert!(out[&Entity::Produits].iter().any(|r| r.key == "FRAIS_ANNEXES_C20"));
}

#[test]
fn a_purchase_footer_is_spread_and_the_opening_stock_is_adjusted() {
    let mut s = source();
    let mut d = document(DocumentKind::PurchaseInvoice, "FF1", "F1", vec![line("A1", 4.0, 400.0, 18.0)]);
    d.discount_rate = 3.0;
    d.total_net = Some(388.0);
    d.reference = "FA889".into();
    s.documents = vec![d];
    let out = run(&s, &[Entity::Produits, Entity::FacturesFournisseurs]);
    let row = &out[&Entity::FacturesFournisseurs][0].rows[0];
    assert_eq!((row[0].clone(), row[4].clone()), (t("FA889"), t("FF1")));
    assert_eq!(column(Entity::FacturesFournisseurs, row, "Prix unitaire HT"), Cell::Number(97.0));
    // 10 in stock in Sage, 4 brought by the invoice itself
    assert_eq!(out[&Entity::Produits][0].rows[0][5], Cell::Number(6.0));
    // Without the purchases, the full stock
    assert_eq!(run(&s, &[Entity::Produits])[&Entity::Produits][0].rows[0][5], Cell::Number(10.0));
}

#[test]
fn a_line_at_another_vat_rate_gets_its_own_article() {
    let mut s = source();
    s.documents = vec![document(DocumentKind::SaleInvoice, "FA1", "C1", vec![line("A2", 1.0, 10.0, 0.0)])];
    let out = run(&s, &[Entity::Produits, Entity::Factures]);
    assert_eq!(column(Entity::Factures, &out[&Entity::Factures][0].rows[0], "Article (code)"), t("A2_TVA0"));
    let extra = out[&Entity::Produits].iter().find(|r| r.key == "A2_TVA0").unwrap();
    assert_eq!(extra.rows[0][8], t("A"));
}

#[test]
fn documents_sig_would_refuse_are_excluded_with_a_reason() {
    let mut s = source();
    let sale = |piece: &str, tier: &str, lines| document(DocumentKind::SaleInvoice, piece, tier, lines);
    let mut credit = sale("AV1", "C1", vec![line("A1", 1.0, 1.0, 18.0)]);
    credit.provenance = 2;
    let mut undated = sale("FA0", "C1", vec![line("A1", 1.0, 1.0, 18.0)]);
    undated.date = "1753-01-01".into();
    s.documents = vec![
        credit,
        undated,
        sale("FA1", "C1", vec![line("A1", -1.0, -1.0, 18.0)]),
        sale("FA2", "INCONNU", vec![line("A1", 1.0, 1.0, 18.0)]),
        sale("FA3", "C1", vec![line("", 0.0, 0.0, 0.0)]),
        sale("FA-4", "C1", vec![line("A1", 1.0, 1.0, 18.0)]),
        sale("FA 4", "C1", vec![line("A1", 1.0, 1.0, 18.0), line("", 0.0, 0.0, 0.0)]),
    ];
    let records = &run(&s, &[Entity::Factures])[&Entity::Factures];
    assert!(records[..5].iter().all(|r| r.excluded.is_some() && r.rows.is_empty()));
    assert_eq!(records[5].rows[0][0], t("FA-4"));
    assert_eq!((records[6].rows.len(), records[6].rows[0][0].clone()), (1, t("FA 4 (2)")));
}

#[test]
fn corrections_reach_the_documents() {
    let mut s = source();
    s.tiers[0].name = String::new();
    s.documents = vec![document(DocumentKind::SaleInvoice, "FA1", "C1", vec![line("A1", 1.0, 1.0, 18.0)])];
    let entities = [Entity::Clients, Entity::Factures];
    assert!(run(&s, &entities).values().flatten().all(|r| r.excluded.is_some()));
    let mut options = Options::default();
    options.corrections.entry(Entity::Clients).or_default().entry("C1".into()).or_default().insert("nom".into(), " Gamma ".into());
    apply_corrections(&mut s, &options);
    assert_eq!(run(&s, &entities)[&Entity::Factures][0].rows[0][2], t("Gamma"));
}

#[test]
fn inactive_tier_is_kept_when_a_document_needs_it() {
    let mut s = source();
    s.tiers[0].inactive = true;
    assert!(run(&s, &[Entity::Clients])[&Entity::Clients][0].excluded.is_some());
    s.documents = vec![document(DocumentKind::SaleInvoice, "FA1", "C1", vec![line("A1", 1.0, 1.0, 18.0)])];
    assert!(run(&s, &[Entity::Clients, Entity::Factures])[&Entity::Clients][0].excluded.is_none());
}

#[test]
fn creation_date_is_the_oldest_proven_one() {
    let mut s = source();
    let dates = |recorded: &str, first_use: &str| Created { recorded: recorded.into(), first_use: first_use.into() };
    s.tiers = [
        ("C1", dates("2019-05-02", "2021-01-01")),
        ("C2", dates("2024-12-20", "2018-03-04")), // database reloaded in 2024
        ("C3", dates("1753-01-01", "")),
        ("C4", dates("2999-01-01", "2020-02-29")),
    ]
    .into_iter()
    .map(|(key, created)| Tier { created, ..tier(TierKind::Client, key, key, "") })
    .collect();
    s.articles = vec![Article { created: dates("2017-07-14", ""), ..article("A1", "1", "C18") }];
    let entities = [Entity::Clients, Entity::Produits];
    let title = "Date de création";
    let of = |out: &HashMap<Entity, Vec<Record>>, i: usize| column(Entity::Clients, &out[&Entity::Clients][i].rows[0], title);
    let out = run(&s, &entities);
    assert_eq!(of(&out, 0), t("02/05/2019"));
    assert_eq!(of(&out, 1), t("04/03/2018"));
    assert!(out[&Entity::Clients][1].issues.iter().any(|i| i.message.contains("20/12/2024")));
    assert_eq!(of(&out, 2), Cell::Empty);
    assert_eq!(of(&out, 3), t("29/02/2020"));
    let product = &out[&Entity::Produits][0].rows[0];
    assert_eq!(column(Entity::Produits, product, title), t("14/07/2017"));
    assert_eq!(column(Entity::Produits, product, "Description"), t("Créé dans Sage le 14/07/2017"));

    let mut options = Options::default();
    options.corrections.entry(Entity::Clients).or_default().entry("C3".into()).or_default().insert("creation".into(), "31/12/2015".into());
    apply_corrections(&mut s, &options);
    assert_eq!(of(&run(&s, &entities), 2), t("31/12/2015"));
}

#[test]
fn a_unit_price_too_small_for_two_decimals_keeps_its_amount() {
    let mut s = source();
    s.documents = vec![document(DocumentKind::SaleInvoice, "FA1", "C1", vec![line("A1", 10_000.0, 45.0, 18.0)])];
    let out = run(&s, &[Entity::Factures]);
    let row = &out[&Entity::Factures][0].rows[0];
    assert_eq!(column(Entity::Factures, row, "Quantité"), Cell::Number(1.0));
    assert_eq!(column(Entity::Factures, row, "Prix unitaire HT"), Cell::Number(45.0));
    assert_eq!(column(Entity::Factures, row, "Désignation"), t("Ligne A1 (10000 × 0,0045)"));
}

#[test]
fn a_vat_credit_at_100_percent_is_not_a_rate() {
    let mut s = source();
    s.taxes[0].rate = 100.0;
    assert!(run(&s, &[Entity::Tva])[&Entity::Tva][0].excluded.is_some());
}
