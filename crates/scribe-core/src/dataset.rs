//! Dataset management: letter metadata, grouped train/validation/test splits.

use crate::error::Result;
use crate::store::Store;
use rusqlite::OptionalExtension;

/// The unit that is never divided between splits: the writer group if known, else the letter.
pub fn group_of(store: &Store, letter: &str) -> Result<String> {
    let group: Option<Option<String>> = store
        .conn
        .query_row("SELECT writer_group FROM letter_meta WHERE letter_id = ?1", [letter], |r| r.get(0))
        .optional()?;
    Ok(group.flatten().filter(|g| !g.trim().is_empty()).map(|g| format!("writer:{g}")).unwrap_or_else(|| format!("letter:{letter}")))
}

pub fn split_of_letter(store: &Store, letter: &str) -> Result<Option<String>> {
    let group = group_of(store, letter)?;
    Ok(store.conn.query_row("SELECT split FROM splits WHERE group_key = ?1", [group], |r| r.get(0)).optional()?)
}
