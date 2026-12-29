//! Files for the tests against the real importer of SIG (interop/). Run by interop/run.sh:
//!   SDB_IT_OUT=folder SDB_IT_DATABASE=BIJOU cargo test interop_ -- --ignored

use super::source::*;
use super::*;

fn write(name: &str, datasets: &[Dataset], format: Format, zip: bool) {
    let out = PathBuf::from(std::env::var("SDB_IT_OUT").expect("SDB_IT_OUT")).join(name);
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let result = write_files(datasets, &out, name, format, zip, |_, _| Ok(())).unwrap();
    // What SIG must contain after the import, for the comparison.
    let expected: Vec<serde_json::Value> = datasets
        .iter()
        .map(|d| {
            let rows: Vec<&Vec<Cell>> = d.records.iter().flat_map(|r| &r.rows).collect();
            serde_json::json!({ "type": d.entity.sig_type(), "headers": d.entity.headers(), "rows": rows,
                "files": result.files.iter().filter(|f| f.entity == Some(d.entity)).map(|f| &f.name).collect::<Vec<_>>() })
        })
        .collect();
    std::fs::write(out.join("attendu.json"), serde_json::to_vec(&expected).unwrap()).unwrap();
}

#[tokio::test]
#[ignore = "needs a Sage database"]
async fn interop_sage_database() {
    let database = std::env::var("SDB_IT_DATABASE").expect("SDB_IT_DATABASE");
    let config = crate::state::ConnectionConfig {
        database: database.clone(),
        use_windows_auth: true,
        trust_cert: true,
        ..Default::default()
    };
    let mut client = db::connect(&config).await.unwrap();
    let schema = Schema::probe(&mut client).await.unwrap();
    let entities: Vec<Entity> = Entity::ALL.into_iter().filter(|e| schema.missing(*e).is_none()).collect();
    for e in &entities {
        println!("{:?}: {}", e, extract::count(&mut client, &schema, *e).await.unwrap());
    }
    let (_, datasets) = prepare(&mut client, &entities, &Options::default(), |_| Ok(())).await.unwrap();
    for c in datasets.iter().map(counts) {
        println!("{c:?}");
    }
    write(&database, &datasets, Format::Xlsx, true);
    write(&format!("{database}-csv"), &datasets, Format::Csv, false);
}

fn limits() -> Source {
    let mut s = Source::default();
    let tier = |kind, key: &str, name: &str, ifu: &str, email: &str| Tier {
        kind,
        key: key.into(),
        name: normalize::text(name), // as the extraction does
        address: "01 BP 1; Rue \"des Écoles\"".into(),
        place: "Bobo-Dioulasso".into(),
        phone: "0022670000000".into(),
        email: email.into(),
        ifu: ifu.into(),
        rccm: String::new(),
        inactive: false,
        created: Created { recorded: "2024-12-20".into(), first_use: if key == "0001" { "2016-02-29".into() } else { String::new() } },
    };
    use TierKind::*;
    s.tiers = vec![
        tier(Client, "0001", "Œuvre d’Élodie & Fils", "00012345A", "contact@exemple.bf"),
        tier(Client, "0002", "Homonyme", "", "pas un mail"),
        tier(Client, "0003", "HOMONYME", "", ""),
        tier(Client, "0004", "Homonyme", "00099999B", ""),
        tier(Client, "0005", "Agence", "00012345A", ""),
        tier(Client, "0006", "", "", ""),
        tier(Client, "0007", "=SOMME(1;2)", "", ""),
        tier(Client, "0008", "NULL", "", ""),
        tier(Client, "0009", &"Très long ".repeat(40), "", ""),
        tier(Supplier, "F001", "Homonyme", "", ""),
        tier(Supplier, "F002", "Ségou Négoce", "00055555C", ""),
    ];
    let tax = |code: &str, rate| Tax { code: code.into(), name: format!("TVA {code}"), account: "4457".into(), rate, is_vat: true, collected: true };
    s.taxes = vec![tax("C18", 18.0), tax("C10", 10.0), tax("C00", 0.0), tax("C55", 5.5)];
    s.depots = vec![
        Depot { key: "1".into(), code: "01".into(), name: "Siège".into(), address: "Ouagadougou".into(), created: Created { recorded: "2015-01-01".into(), first_use: String::new() } },
        Depot { key: "2".into(), code: "0-1".into(), name: "Annexe".into(), address: String::new(), created: Created::default() },
    ];
    let article = |key: &str, name: &str, price: &str, tax: &str| Article {
        key: key.into(),
        code: key.into(),
        name: name.into(),
        price: price.into(),
        unit: "Pièce".into(),
        stock_tracked: true,
        stock: 1.5,
        created: Created { recorded: "2019-11-05".into(), first_use: String::new() },
        tax_codes: vec![tax.into()],
        ..Article::default()
    };
    s.articles = vec![
        article("00012", "Café moulu 250 g", "1500", "C18"),
        article("CH-1", "Chaîne", "1.5", "C18"),
        article("CH1", "Autre chaîne", "2.125", "C55"),
        article("1.500", "Code à point", "1234567.89", "C10"),
        Article { price_includes_tax: true, ..article("TTC", "Prix TTC", "1180", "C18") },
        Article { stock_tracked: false, ..article("SRV", "Prestation", "100", "C18") },
        article("SANS", "", "1", "C18"),
        article("NEG", "Prix négatif", "-5", "C18"),
        Article { stock: 100.0, ..article("ACH", "Acheté", "10", "C18") },
    ];
    let line = |article: &str, name: &str, quantity, amount, rate| Line { article: article.into(), name: name.into(), quantity, amount, vat_rate: Some(rate) };
    let doc = |kind, piece: &str, tier: &str, lines: Vec<Line>, discount_rate: f64, net: f64, ttc: f64| Document {
        kind,
        piece: piece.into(),
        date: "2025-12-05".into(),
        reference: "Réf/1".into(),
        tier: tier.into(),
        depot: "2".into(),
        provenance: 0,
        discount_rate,
        total_net: Some(net),
        total_ttc: Some(ttc),
        lines,
    };
    use DocumentKind::*;
    s.documents = vec![
        doc(Quote, "DE1", "0001", vec![line("00012", "Café", 2.0, 3000.0, 18.0)], 0.0, 3000.0, 3540.0),
        doc(SaleInvoice, "FA1", "0003", vec![line("CH1", "Autre", 10.0, 21.25, 5.5), line("CH-1", "Chaîne", 1.0, 1.5, 18.0)], 0.0, 22.75, 24.19),
        doc(SaleInvoice, "FA2", "0004", vec![line("00012", "Café", 3.0, 4500.0, 0.0)], 0.0, 4500.0, 4500.0),
        doc(SaleInvoice, "FA3", "0005", vec![line("00012", "Café", 1.0, 1000.0, 18.0)], 5.0, 965.0, 1138.7),
        doc(SaleInvoice, "FA4", "0002", vec![line("00012", "Vrac", 10_000.0, 45.0, 18.0)], 0.0, 45.0, 53.1),
        doc(SaleInvoice, "FA5", "0002", vec![line("00012", "Retour", -1.0, -1500.0, 18.0)], 0.0, -1500.0, -1770.0),
        doc(PurchaseInvoice, "FF1", "F002", vec![line("ACH", "Acheté", 30.0, 300.0, 18.0)], 10.0, 270.0, 318.6),
        doc(PurchaseInvoice, "FF2", "F001", vec![line("ACH", "Acheté", 5.0, 50.0, 18.0)], 0.0, 50.0, 59.0),
    ];
    s
}

#[test]
#[ignore = "writes files for the interoperability tests"]
fn interop_limits() {
    let datasets = transform::build(&limits(), &Entity::ALL, &Options::default());
    write("limites", &datasets, Format::Xlsx, false);
    write("limites-csv", &datasets, Format::Csv, false);
}

#[test]
#[ignore = "writes files for the interoperability tests"]
fn interop_volume() {
    let mut s = limits();
    let model = s.articles[0].clone();
    s.articles = (0..12_000)
        .map(|i| Article { key: format!("ART{i:06}"), code: format!("ART{i:06}"), name: format!("Article n° {i}"), ..model.clone() })
        .collect();
    let datasets = transform::build(&s, &[Entity::Produits], &Options::default());
    write("volume", &datasets, Format::Xlsx, false);
}
