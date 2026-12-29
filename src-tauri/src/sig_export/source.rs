//! Sage data in a neutral form: the transformation never sees a Sage table name.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Edition {
    Sage100,
    Sage1000,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TierKind {
    Client,
    Supplier,
}

/// When a record was created, as yyyy-mm-dd. A Sage database that was converted or reloaded dates its
/// records from that day: a document or an entry written earlier proves an older record.
#[derive(Debug, Clone, Default)]
pub struct Created {
    pub recorded: String,
    pub first_use: String,
}

#[derive(Debug, Clone)]
pub struct Tier {
    pub kind: TierKind,
    /// Code in Sage: identifies the record in corrections, exclusions and documents.
    pub key: String,
    pub name: String,
    pub address: String,
    pub place: String,
    pub phone: String,
    pub email: String,
    pub ifu: String,
    pub rccm: String,
    pub inactive: bool,
    pub created: Created,
}

#[derive(Debug, Clone, Default)]
pub struct Article {
    pub key: String,
    pub code: String,
    pub name: String,
    pub family: String,
    pub barcode: String,
    pub unit: String,
    /// Text on purpose: a value that is not a number is reported, not replaced by 0.
    pub price: String,
    pub price_includes_tax: bool,
    pub stock_tracked: bool,
    pub stock: f64,
    pub tax_codes: Vec<String>,
    pub has_variants: bool,
    pub inactive: bool,
    pub created: Created,
}

#[derive(Debug, Clone)]
pub struct Tax {
    pub code: String,
    pub name: String,
    pub account: String,
    pub rate: f64,
    pub is_vat: bool,
    pub collected: bool,
}

#[derive(Debug, Clone)]
pub struct Depot {
    pub key: String,
    pub code: String,
    pub name: String,
    pub address: String,
    pub created: Created,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocumentKind {
    Quote,
    SaleInvoice,
    PurchaseInvoice,
}

#[derive(Debug, Clone)]
pub struct Document {
    pub kind: DocumentKind,
    pub piece: String,
    pub date: String,
    pub reference: String,
    pub tier: String,
    pub depot: String,
    /// 1 = return, 2 = credit note in Sage 100.
    pub provenance: i64,
    pub discount_rate: f64,
    pub total_net: Option<f64>,
    pub total_ttc: Option<f64>,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub article: String,
    pub name: String,
    pub quantity: f64,
    pub amount: f64,
    pub vat_rate: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct Source {
    pub tiers: Vec<Tier>,
    pub articles: Vec<Article>,
    pub taxes: Vec<Tax>,
    pub depots: Vec<Depot>,
    pub documents: Vec<Document>,
}
