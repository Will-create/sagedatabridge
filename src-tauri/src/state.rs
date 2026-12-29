use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::Semaphore;

fn default_sage_edition() -> String {
    "auto".to_string()
}

fn default_active_template_id() -> String {
    "builtin-modern-clean".to_string()
}

fn default_query_timeout_secs() -> u64 {
    60
}

fn default_dashboard_timeout_secs() -> u64 {
    90
}

fn default_login_timeout_secs() -> u64 {
    60
}

/// A saved database connection configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionConfig {
    pub id: String,
    pub name: String,
    pub host: String,
    #[serde(default)]
    pub instance_name: String,
    pub port: u16,
    pub database: String,
    pub username: String,
    pub password: String,
    pub use_windows_auth: bool,
    pub trust_cert: bool,
    pub encrypt: bool,
    #[serde(default = "default_sage_edition")]
    pub sage_edition: String,
    #[serde(default)]
    pub custom_schema: Option<crate::sage_compat::SageSchema>,
}

impl Default for ConnectionConfig {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: String::new(),
            host: String::from("localhost"),
            instance_name: String::new(),
            port: 1433,
            database: String::new(),
            username: String::new(),
            password: String::new(),
            use_windows_auth: false,
            trust_cert: true,
            encrypt: false,
            sage_edition: "auto".to_string(),
            custom_schema: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoiceTemplate {
    pub id: String,
    #[serde(default)]
    pub connection_id: String,
    pub name: String,
    pub primary_color: String,
    pub secondary_color: String,
    pub font_family: String,
    #[serde(default = "default_font_size_px")]
    pub font_size_px: u8,
    pub show_logo: bool,
    #[serde(default)]
    pub logo_base64: String,
    #[serde(default)]
    pub company_name: String,
    #[serde(default)]
    pub company_address: String,
    #[serde(default)]
    pub company_siret: String,
    #[serde(default)]
    pub company_tva: String,
    #[serde(default)]
    pub company_phone: String,
    #[serde(default)]
    pub company_email: String,
    #[serde(default)]
    pub company_website: String,
    #[serde(default)]
    pub footer_text: String,
    #[serde(default)]
    pub legal_mentions: String,
    #[serde(default)]
    pub show_bank_details: bool,
    #[serde(default)]
    pub bank_iban: String,
    #[serde(default)]
    pub bank_bic: String,
    #[serde(default)]
    pub conditions_paiement: String,
    #[serde(default)]
    pub mention_tva: String,
    pub layout: String,
}

fn default_font_size_px() -> u8 {
    10
}

/// Info about a database table
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableInfo {
    pub schema: String,
    pub name: String,
    pub full_name: String,
    pub row_count: Option<i64>,
}

/// Info about a table column
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub is_nullable: bool,
    pub is_primary_key: bool,
    pub ordinal: i32,
    pub max_length: Option<i32>,
    pub precision: Option<i32>,
    pub scale: Option<i32>,
}

/// A foreign-key relationship between two tables
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelationshipInfo {
    pub constraint_name: String,
    pub source_schema: String,
    pub source_table: String,
    pub source_column: String,
    pub target_schema: String,
    pub target_table: String,
    pub target_column: String,
    pub ordinal: i32,
}

/// A filter condition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Filter {
    pub column: String,
    pub operator: String, // =, !=, >, <, >=, <=, LIKE, NOT LIKE, IS NULL, IS NOT NULL, BETWEEN, IN
    pub value: Option<String>,
    pub value2: Option<String>,    // for BETWEEN
    pub data_type: Option<String>, // hint for value quoting
}

/// Result of a table data query
#[derive(Debug, Serialize, Deserialize)]
pub struct TableData {
    pub columns: Vec<ColumnInfo>,
    pub rows: Vec<Vec<serde_json::Value>>,
    pub total_count: i64,
    pub page: u32,
    pub page_size: u32,
}

/// A user-saved SQL query
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedQuery {
    pub id: String,
    pub connection_id: String,
    pub name: String,
    pub sql: String,
    pub updated_at: String,
}

impl Default for SavedQuery {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            connection_id: String::new(),
            name: String::new(),
            sql: String::new(),
            updated_at: chrono::Utc::now().to_rfc3339(),
        }
    }
}

/// A query execution log entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryHistoryEntry {
    pub id: String,
    pub connection_id: String,
    pub connection_name: String,
    pub sql: String,
    pub ran_at: String,
    pub ok: bool,
    pub row_count: Option<i64>,
    pub error: Option<String>,
}

impl Default for QueryHistoryEntry {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            connection_id: String::new(),
            connection_name: String::new(),
            sql: String::new(),
            ran_at: chrono::Utc::now().to_rfc3339(),
            ok: true,
            row_count: None,
            error: None,
        }
    }
}

/// App config stored on disk
#[derive(Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub password_hash: Option<String>,
    pub admin_password_hash: Option<String>,
    pub connections: Vec<ConnectionConfig>,
    pub saved_queries: Vec<SavedQuery>,
    pub query_history: Vec<QueryHistoryEntry>,
    pub input_history: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub invoice_templates: Vec<InvoiceTemplate>,
    #[serde(default = "default_active_template_id")]
    pub active_template_id: String,
    #[serde(default = "default_query_timeout_secs")]
    pub query_timeout_secs: u64,
    #[serde(default = "default_dashboard_timeout_secs")]
    pub dashboard_timeout_secs: u64,
    #[serde(default = "default_login_timeout_secs")]
    pub login_timeout_secs: u64,
    #[serde(default = "default_fiscal_year_start_month")]
    pub fiscal_year_start_month: u8,
    #[serde(default = "default_fiscal_year_start_day")]
    pub fiscal_year_start_day: u8,
    #[serde(default = "default_account_ar")]
    pub account_ar: String,
    #[serde(default = "default_account_sales")]
    pub account_sales: String,
    #[serde(default = "default_account_vat")]
    pub account_vat: String,
    #[serde(default = "default_invoice_units")]
    pub invoice_units: Vec<String>,
    #[serde(default = "default_invoice_vat_rates")]
    pub invoice_vat_rates: Vec<f64>,
    #[serde(default = "default_invoice_unit")]
    pub invoice_default_unit: String,
    #[serde(default = "default_invoice_vat_rate")]
    pub invoice_default_vat_rate: f64,
    #[serde(default = "default_invoice_currency")]
    pub invoice_default_currency: String,
    #[serde(default)]
    pub invoice_default_payment_terms: String,
    #[serde(default)]
    pub invoice_extra_taxes: Vec<InvoiceExtraTaxSetting>,
    #[serde(default)]
    pub tax_types: Vec<TaxTypeSetting>,
    #[serde(default)]
    pub operation_templates: Vec<crate::operations::OperationTemplate>,
    #[serde(default)]
    pub operation_jobs: Vec<crate::operations::OperationJob>,
}

fn default_fiscal_year_start_month() -> u8 {
    1
}

fn default_fiscal_year_start_day() -> u8 {
    1
}

fn default_account_ar() -> String {
    "411000".to_string()
}
fn default_account_sales() -> String {
    "701000".to_string()
}
fn default_account_vat() -> String {
    "443000".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InvoiceExtraTaxSetting {
    pub name: String,
    pub rate: f64,
    #[serde(default)]
    pub account: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxTypeSetting {
    pub id: String,
    pub name: String,
    pub rate: f64,
    #[serde(default)]
    pub account: String,
    #[serde(default = "default_tax_active")]
    pub active: bool,
}

impl Default for TaxTypeSetting {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            rate: 0.0,
            account: String::new(),
            active: true,
        }
    }
}

fn default_tax_active() -> bool {
    true
}

fn default_invoice_units() -> Vec<String> {
    vec![
        "Pce".to_string(),
        "Kg".to_string(),
        "L".to_string(),
        "H".to_string(),
        "Jour".to_string(),
    ]
}

fn default_invoice_vat_rates() -> Vec<f64> {
    vec![18.0, 20.0, 10.0, 5.5, 0.0]
}

fn default_invoice_unit() -> String {
    "Pce".to_string()
}

fn default_invoice_vat_rate() -> f64 {
    18.0
}

fn default_invoice_currency() -> String {
    "XOF".to_string()
}

/// Connection status
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
    Error(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportJob {
    pub id: String,
    pub dedupe_key: String,
    pub kind: String,
    pub label: String,
    pub status: String,
    pub phase: String,
    pub processed_rows: i64,
    pub total_rows: i64,
    pub bytes_written: u64,
    pub percent: u8,
    pub output_paths: Vec<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub error: Option<String>,
    pub cancellable: bool,
    pub cancel_requested: bool,
}

/// Runtime state for a connection
#[derive(Debug, Clone)]
pub struct ActiveConnection {
    pub config: ConnectionConfig,
    pub status: ConnectionStatus,
}

/// Global application state
pub struct AppState {
    pub config: Mutex<AppConfig>,
    pub active_connections: Mutex<HashMap<String, ActiveConnection>>,
    pub active_schemas: Mutex<HashMap<String, crate::sage_compat::SageSchema>>,
    pub client_cache: Mutex<HashMap<String, Arc<crate::db::CachedClient>>>,
    pub export_jobs: Mutex<HashMap<String, ExportJob>>,
    pub export_slots: Arc<Semaphore>,
    pub operation_slots: Arc<Semaphore>,
    pub data_dir: PathBuf,
    pub config_path: PathBuf,
}

/// Budget management was removed in 6.2.0. Its records would disappear from config.json at the
/// next save, so they are first copied, alone (no connection data), to a separate archive.
fn archive_removed_budget_data(config_path: &std::path::Path, data_dir: &std::path::Path) {
    let archive_path = data_dir.join("budget-archive.json");
    if archive_path.exists() {
        return;
    }
    let Some(config) = std::fs::read_to_string(config_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
    else {
        return;
    };
    let mut archive = serde_json::Map::new();
    for key in ["exploitation_reports", "exploitation_mappings"] {
        if let Some(records) = config.get(key).filter(|v| v.as_array().is_some_and(|a| !a.is_empty())) {
            archive.insert(key.to_string(), records.clone());
        }
    }
    if archive.is_empty() {
        return;
    }
    if let Ok(json) = serde_json::to_string_pretty(&archive) {
        if let Err(error) = std::fs::write(&archive_path, json) {
            eprintln!("[config] budget archive failed: {error}");
        }
    }
}

#[cfg(test)]
mod budget_archive_tests {
    use super::*;

    #[test]
    fn old_config_still_loads_and_budgets_are_archived_without_connections() {
        let dir = std::env::temp_dir().join(format!("sdb-budget-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let raw = r#"{"saved_queries":[],"fiscal_year_start_month":4,"connections":[],
            "exploitation_reports":[{"key":"h|d|2026","report":{"name":"B"}}],"secret":"motdepasse"}"#;
        std::fs::write(&path, raw).unwrap();
        archive_removed_budget_data(&path, &dir);
        let archived = std::fs::read_to_string(dir.join("budget-archive.json")).unwrap();
        assert!(archived.contains("h|d|2026"));
        assert!(!archived.contains("motdepasse"));
        assert_eq!(serde_json::from_str::<AppConfig>(raw).unwrap().fiscal_year_start_month, 4);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

impl AppState {
    pub fn new() -> Self {
        let data_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("SageDataBridge");

        let config_path = data_dir.join("config.json");

        archive_removed_budget_data(&config_path, &data_dir);

        // Load config from disk if it exists
        let mut config = if config_path.exists() {
            std::fs::read_to_string(&config_path)
                .ok()
                .and_then(|s| serde_json::from_str::<AppConfig>(&s).ok())
                .unwrap_or_default()
        } else {
            AppConfig::default()
        };

        let mut should_save = false;
        for connection in &mut config.connections {
            if !connection.use_windows_auth && !connection.password.is_empty() {
                if crate::credential_store::write(&connection.id, &connection.password).is_ok() {
                    connection.password.clear();
                    should_save = true;
                }
            }
        }
        crate::operations::recover_interrupted_jobs(&mut config);
        should_save |= config.operation_jobs.iter().any(|job| job.status == "interrupted");
        if should_save {
            if let Ok(json) = serde_json::to_string_pretty(&config) {
                let _ = std::fs::create_dir_all(&data_dir);
                let _ = std::fs::write(&config_path, json);
            }
        }

        Self {
            config: Mutex::new(config),
            active_connections: Mutex::new(HashMap::new()),
            active_schemas: Mutex::new(HashMap::new()),
            client_cache: Mutex::new(HashMap::new()),
            export_jobs: Mutex::new(HashMap::new()),
            export_slots: Arc::new(Semaphore::new(2)),
            operation_slots: Arc::new(Semaphore::new(1)),
            data_dir,
            config_path,
        }
    }

    pub fn save_config(&self) -> Result<(), String> {
        let config = self.config.lock().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.data_dir).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(&*config).map_err(|e| e.to_string())?;
        std::fs::write(&self.config_path, json).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn resolve_connection_config(&self, id: &str) -> Result<ConnectionConfig, String> {
        {
            let active = self.active_connections.lock().map_err(|e| e.to_string())?;
            if let Some(connection) = active.get(id) {
                return Ok(connection.config.clone());
            }
        }

        let config = self.config.lock().map_err(|e| e.to_string())?;
        let mut connection = config
            .connections
            .iter()
            .find(|connection| connection.id == id)
            .cloned()
            .ok_or_else(|| format!("Connection '{}' not found", id))?;
        drop(config);
        if !connection.use_windows_auth && connection.password.is_empty() {
            connection.password = crate::credential_store::read(&connection.id)?
                .ok_or_else(|| format!("No Windows Credential Manager password is available for connection '{}'. Edit the connection and enter its password again.", connection.name))?;
        }
        Ok(connection)
    }

    pub fn get_active_connection(&self, id: &str) -> Result<ConnectionConfig, String> {
        self.resolve_connection_config(id)
    }

    pub fn invalidate_client_cache(&self, id: &str) -> Result<(), String> {
        let mut cache = self.client_cache.lock().map_err(|e| e.to_string())?;
        cache.remove(id);
        Ok(())
    }

    pub fn get_connection_schema(&self, id: &str) -> Option<crate::sage_compat::SageSchema> {
        let schemas = self.active_schemas.lock().ok()?;
        schemas.get(id).cloned()
    }
}
