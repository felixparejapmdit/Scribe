//! Scribe domain library: storage, ingestion, rendering, segmentation and revisioned edits.
//! No UI dependency; the Tauri app and the tests drive it directly.

pub mod edit;
pub mod error;
pub mod ingest;
pub mod library;
pub mod render;
pub mod segment;
pub mod store;

pub use error::{Error, Result};
pub use store::Store;
