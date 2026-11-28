use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("image error: {0}")]
    Image(#[from] image::ImageError),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("PDF error: {0}")]
    Pdf(String),
    #[error("{name}: {reason}")]
    Invalid { name: String, reason: String },
    #[error("invalid request: {0}")]
    Request(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("data integrity check failed: {0}")]
    Integrity(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn invalid(path: &Path, reason: impl Into<String>) -> Error {
    Error::Invalid {
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string()),
        reason: reason.into(),
    }
}

pub(crate) fn request(msg: impl Into<String>) -> Error {
    Error::Request(msg.into())
}
