//! Scribe domain library: storage, ingestion, rendering, segmentation and revisioned edits.
//! No UI dependency; the Tauri app and the tests drive it directly.

pub mod backup;
pub mod dataset;
pub mod deskew;
pub mod edit;
pub mod error;
pub mod export;
pub mod infer;
pub mod ingest;
pub mod library;
pub mod lines;
pub mod metrics;
pub mod models;
pub mod render;
pub mod segment;
pub mod storage;
pub mod store;
pub mod teacher;
pub mod training;
pub mod transcript;

pub use error::{Error, Result};
pub use store::Store;
