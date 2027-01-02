#[rustfmt::skip]
#[path = "../vendor/soulsteads-platform/database.rs"]
mod database;
#[rustfmt::skip]
#[path = "../vendor/soulsteads-platform/config_reviews.rs"]
mod config_reviews;
#[rustfmt::skip]
#[allow(dead_code)] // The standalone component also exposes APIs outside this embedding.
#[path = "../vendor/soulsteads-platform/config_cli.rs"]
mod config_cli;
#[rustfmt::skip]
#[allow(dead_code)] // The standalone component also exposes APIs outside this embedding.
#[path = "../vendor/soulsteads-platform/config_postgres.rs"]
mod config_postgres;
#[rustfmt::skip]
#[allow(dead_code)] // The standalone component also exposes APIs outside this embedding.
#[path = "../vendor/soulsteads-platform/config_sqlite.rs"]
mod config_sqlite;
#[rustfmt::skip]
#[allow(dead_code)] // The standalone component also exposes APIs outside this embedding.
#[path = "../vendor/soulsteads-platform/config_store.rs"]
mod config_store;
#[rustfmt::skip]
#[path = "../vendor/soulsteads-platform/product_settings.rs"]
mod product_settings;
#[rustfmt::skip]
#[path = "../vendor/soulsteads-platform/product_json_fields.rs"]
mod product_json_fields;
#[rustfmt::skip]
mod managed {
    use manager_http as reqwest;
    include!("../vendor/managed-sign-in/managed.rs");
}
pub mod client;
pub mod dbos;
mod manager_access;
#[rustfmt::skip]
#[path = "../vendor/soulsteads-platform/local_decision.rs"]
mod local_decision;
pub mod mcp;
pub mod safety;
pub mod settings;
#[rustfmt::skip]
#[allow(dead_code)] // The shared parser also supports read-only views in other products.
#[path = "../vendor/soulsteads-platform/strict_json.rs"]
mod strict_json;
mod vela_choice;
// Compatibility names for the narrowly imported native DBOS boundary helpers.
mod essentials {
    pub type PidMarker = crate::safety::HomeLock;
}
mod configstore_files {
    pub use crate::safety::directory;
}

pub mod approvals;
pub mod backup;
mod browser_owner;
mod browser_sessions;
mod desktop_browser;
#[rustfmt::skip]
#[path = "../vendor/soulsteads-platform/desktop_session.rs"]
mod desktop_session;
pub mod canonical;

mod config_admin;
pub mod containment;
pub mod core;
mod definitions_io;
pub mod doctor;
mod github_hooks;
pub mod harness;
mod lost_runs;
mod overview;
pub mod plugin;
pub mod plugin_manifest;
pub mod plugin_registry;
mod plugin_views;
pub mod run_logs;
mod schedule_edit;
pub mod server;
pub mod service_unit;
pub mod skills;
pub mod subagents;
mod tls;
mod transfer;
pub mod workflow_credentials;
pub mod workflows;

mod cli_views;
pub mod operations;
pub use cli_views::Workflows;

mod flow_core;
mod flow_effects;
mod flow_runtime;
pub mod flow_schema;

#[cfg(test)]
mod flow_tests;

pub mod images;
mod inspection;
pub mod queue_views;
pub mod run_views;
mod work_input;

#[cfg(test)]
mod harness_tests;
#[cfg(test)]
mod plugin_tests;
#[cfg(test)]
mod server_tests;

#[cfg(test)]
mod m4_tests;
#[cfg(test)]
mod parity_tests;

mod config_file;
pub mod settings_storage;
mod storage_web;
