//! Revisioned, audited, undoable segmentation edits.
//!
//! Letters keep their ID for life. Every change writes a new immutable version (or a new letter
//! with lineage) inside one transaction, records the before/after state of each affected letter
//! in `edits`, and re-checks that every page belongs to exactly one active letter before commit.

use crate::error::{request, Error, Result};
use crate::render::Crop;
use crate::store::Store;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageRef {
    pub page_id: String,
    #[serde(default)]
    pub rotation: u16,
    #[serde(default)]
    pub crop: Option<Crop>,
    /// Straightening correction in clockwise degrees, applied after `rotation` and before `crop`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub skew: f32,
    /// Perspective straightening: (relative height 0..1, extra degrees) points added to `skew`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tilt_profile: Vec<[f32; 2]>,
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

impl PageRef {
    pub fn new(page_id: impl Into<String>) -> PageRef {
        PageRef { page_id: page_id.into(), rotation: 0, crop: None, skew: 0.0, tilt_profile: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct LetterState {
    status: String,
    merged_into: Option<String>,
    pages: Vec<PageRef>,
    approved: bool,
}

/// `None` = the letter did not exist before the edit.
type Snapshot = BTreeMap<String, Option<LetterState>>;

fn load_state(conn: &Connection, id: &str) -> Result<Option<LetterState>> {
    let row = conn
        .query_row(
            "SELECT l.status, l.merged_into, l.current_version, l.approved_version, v.pages
             FROM letters l JOIN letter_versions v ON v.letter_id = l.id AND v.version = l.current_version
             WHERE l.id = ?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    row.map(|(status, merged_into, current, approved, pages)| {
        Ok(LetterState { status, merged_into, pages: serde_json::from_str(&pages)?, approved: approved == Some(current) })
    })
    .transpose()
}

/// Letter IDs are `L-<first page id>`, suffixed `-r<n>` when a retired letter already holds it.
pub(crate) fn new_letter_id(conn: &Connection, first_page: &str) -> Result<String> {
    let base = format!("L-{first_page}");
    let exists = |id: &str| -> Result<bool> {
        Ok(conn.query_row("SELECT 1 FROM letters WHERE id = ?1", [id], |_| Ok(())).optional()?.is_some())
    };
    if !exists(&base)? {
        return Ok(base);
    }
    for n in 2.. {
        let id = format!("{base}-r{n}");
        if !exists(&id)? {
            return Ok(id);
        }
    }
    unreachable!()
}

pub(crate) fn insert_letter(
    conn: &Connection,
    origin: &str,
    split_from: Option<&str>,
    pages: &[PageRef],
    confidence: Option<f32>,
    reasons: &[String],
    edit_id: Option<i64>,
) -> Result<String> {
    let first = pages.first().ok_or_else(|| request("a letter needs at least one page"))?;
    let id = new_letter_id(conn, &first.page_id)?;
    conn.execute(
        "INSERT INTO letters (id, status, origin, split_from, current_version, confidence, reasons)
         VALUES (?1, 'active', ?2, ?3, 1, ?4, ?5)",
        params![id, origin, split_from, confidence, serde_json::to_string(reasons)?],
    )?;
    conn.execute(
        "INSERT INTO letter_versions (letter_id, version, pages, edit_id) VALUES (?1, 1, ?2, ?3)",
        params![id, serde_json::to_string(pages)?, edit_id],
    )?;
    Ok(id)
}

/// Every imported page belongs to exactly one active letter, and no active letter is empty.
pub fn check_integrity(conn: &Connection) -> Result<()> {
    let all: HashSet<String> =
        conn.prepare("SELECT id FROM pages")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut stmt = conn.prepare(
        "SELECT l.id, v.pages FROM letters l
         JOIN letter_versions v ON v.letter_id = l.id AND v.version = l.current_version
         WHERE l.status = 'active'",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut seen = HashSet::new();
    for row in rows {
        let (letter, pages) = row?;
        let pages: Vec<PageRef> = serde_json::from_str(&pages)?;
        if pages.is_empty() {
            return Err(Error::Integrity(format!("active letter {letter} has no pages")));
        }
        for p in pages {
            if !all.contains(&p.page_id) {
                return Err(Error::Integrity(format!("letter {letter} references unknown page {}", p.page_id)));
            }
            if !seen.insert(p.page_id.clone()) {
                return Err(Error::Integrity(format!("page {} is in more than one letter", p.page_id)));
            }
        }
    }
    if seen.len() != all.len() {
        return Err(Error::Integrity(format!("{} page(s) belong to no letter", all.len() - seen.len())));
    }
    Ok(())
}

struct EditCtx<'a> {
    tx: Transaction<'a>,
    edit_id: i64,
    before: Snapshot,
}

fn begin<'a>(store: &'a mut Store, kind: &str, detail: serde_json::Value) -> Result<EditCtx<'a>> {
    let tx = store.conn.transaction()?;
    tx.execute(
        "INSERT INTO edits (kind, detail, before_state, after_state) VALUES (?1, ?2, '{}', '{}')",
        params![kind, detail.to_string()],
    )?;
    let edit_id = tx.last_insert_rowid();
    Ok(EditCtx { tx, edit_id, before: Snapshot::new() })
}

impl EditCtx<'_> {
    fn touch(&mut self, id: &str) -> Result<()> {
        if !self.before.contains_key(id) {
            let state = load_state(&self.tx, id)?;
            self.before.insert(id.to_owned(), state);
        }
        Ok(())
    }

    fn active(&self, id: &str) -> Result<LetterState> {
        let state = load_state(&self.tx, id)?.ok_or_else(|| Error::NotFound(format!("letter {id}")))?;
        if state.status != "active" {
            return Err(request(format!("letter {id} is no longer active")));
        }
        Ok(state)
    }

    fn set_pages(&mut self, id: &str, pages: Vec<PageRef>) -> Result<()> {
        self.touch(id)?;
        let version: i64 =
            self.tx.query_row("SELECT current_version + 1 FROM letters WHERE id = ?1", [id], |r| r.get(0))?;
        self.tx.execute(
            "INSERT INTO letter_versions (letter_id, version, pages, edit_id) VALUES (?1, ?2, ?3, ?4)",
            params![id, version, serde_json::to_string(&pages)?, self.edit_id],
        )?;
        self.tx.execute("UPDATE letters SET current_version = ?2 WHERE id = ?1", params![id, version])?;
        Ok(())
    }

    fn set_status(&mut self, id: &str, status: &str, merged_into: Option<&str>) -> Result<()> {
        self.touch(id)?;
        self.tx.execute(
            "UPDATE letters SET status = ?2, merged_into = ?3 WHERE id = ?1",
            params![id, status, merged_into],
        )?;
        Ok(())
    }

    fn set_approved(&mut self, id: &str, approved: bool) -> Result<()> {
        self.touch(id)?;
        self.tx.execute(
            "UPDATE letters SET approved_version = CASE WHEN ?2 THEN current_version END WHERE id = ?1",
            params![id, approved],
        )?;
        Ok(())
    }

    fn create(&mut self, split_from: &str, pages: Vec<PageRef>) -> Result<String> {
        let reasons = vec![format!("created by split of {split_from} (edit #{})", self.edit_id)];
        let id = insert_letter(&self.tx, "split", Some(split_from), &pages, None, &reasons, Some(self.edit_id))?;
        self.before.insert(id.clone(), None);
        Ok(id)
    }

    fn finish(self) -> Result<i64> {
        let after: Snapshot = self
            .before
            .keys()
            .map(|id| Ok((id.clone(), load_state(&self.tx, id)?)))
            .collect::<Result<_>>()?;
        self.tx.execute(
            "UPDATE edits SET before_state = ?2, after_state = ?3 WHERE id = ?1",
            params![self.edit_id, serde_json::to_string(&self.before)?, serde_json::to_string(&after)?],
        )?;
        check_integrity(&self.tx)?;
        self.tx.commit()?;
        Ok(self.edit_id)
    }
}

/// Splits a letter before page position `at`; the tail becomes a new letter. Returns its ID.
pub fn split(store: &mut Store, letter: &str, at: usize) -> Result<String> {
    let mut cx = begin(store, "split", json!({ "letter": letter, "at": at }))?;
    let state = cx.active(letter)?;
    if at == 0 || at >= state.pages.len() {
        return Err(request("split position must fall between two pages"));
    }
    let (head, tail) = state.pages.split_at(at);
    cx.set_pages(letter, head.to_vec())?;
    let new_id = cx.create(letter, tail.to_vec())?;
    cx.finish()?;
    Ok(new_id)
}

/// Appends the pages of `letters[1..]` to `letters[0]`, in the given order; the others retire.
pub fn merge(store: &mut Store, letters: &[String]) -> Result<()> {
    let unique: HashSet<&String> = letters.iter().collect();
    if letters.len() < 2 || unique.len() != letters.len() {
        return Err(request("merge needs two or more different letters"));
    }
    let mut cx = begin(store, "merge", json!({ "letters": letters }))?;
    let mut pages = Vec::new();
    for id in letters {
        pages.extend(cx.active(id)?.pages);
    }
    let target = &letters[0];
    cx.set_pages(target, pages)?;
    for id in &letters[1..] {
        cx.set_status(id, "retired", Some(target))?;
    }
    cx.finish()?;
    Ok(())
}

/// Moves pages (keeping their order and transforms) from one letter into another at `index`.
/// This is how a boundary between two letters is corrected. An emptied letter retires.
pub fn move_pages(store: &mut Store, from: &str, page_ids: &[String], to: &str, index: usize) -> Result<()> {
    if from == to || page_ids.is_empty() {
        return Err(request("move needs pages and two different letters"));
    }
    let mut cx = begin(store, "move_pages", json!({ "from": from, "pages": page_ids, "to": to, "index": index }))?;
    let source = cx.active(from)?;
    let mut target = cx.active(to)?.pages;
    let wanted: HashSet<&String> = page_ids.iter().collect();
    let (moved, kept): (Vec<PageRef>, Vec<PageRef>) =
        source.pages.into_iter().partition(|p| wanted.contains(&p.page_id));
    if moved.len() != wanted.len() {
        return Err(request(format!("not every page is in letter {from}")));
    }
    if index > target.len() {
        return Err(request("insert position is past the end of the letter"));
    }
    target.splice(index..index, moved);
    cx.set_pages(to, target)?;
    if kept.is_empty() {
        cx.set_status(from, "retired", Some(to))?;
    } else {
        cx.set_pages(from, kept)?;
    }
    cx.finish()?;
    Ok(())
}

/// `order` must be a permutation of the letter's page IDs.
pub fn reorder(store: &mut Store, letter: &str, order: &[String]) -> Result<()> {
    let mut cx = begin(store, "reorder", json!({ "letter": letter, "order": order }))?;
    let state = cx.active(letter)?;
    let mut by_id: BTreeMap<&str, &PageRef> = state.pages.iter().map(|p| (p.page_id.as_str(), p)).collect();
    let pages: Vec<PageRef> = order
        .iter()
        .map(|id| by_id.remove(id.as_str()).cloned())
        .collect::<Option<_>>()
        .filter(|_| by_id.is_empty())
        .ok_or_else(|| request("new order must contain each page of the letter exactly once"))?;
    cx.set_pages(letter, pages)?;
    cx.finish()?;
    Ok(())
}

fn update_page(
    store: &mut Store,
    kind: &str,
    letter: &str,
    page_id: &str,
    detail: serde_json::Value,
    change: impl FnOnce(&mut PageRef),
) -> Result<()> {
    let mut cx = begin(store, kind, detail)?;
    let mut pages = cx.active(letter)?.pages;
    let page = pages
        .iter_mut()
        .find(|p| p.page_id == page_id)
        .ok_or_else(|| request(format!("page {page_id} is not in letter {letter}")))?;
    let old = page.clone();
    change(page);
    if *page == old {
        return Ok(()); // no change: dropping the transaction discards the edit row
    }
    cx.set_pages(letter, pages)?;
    cx.finish()?;
    Ok(())
}

/// Rotation in clockwise degrees: 0, 90, 180 or 270.
pub fn set_rotation(store: &mut Store, letter: &str, page_id: &str, rotation: u16) -> Result<()> {
    if ![0, 90, 180, 270].contains(&rotation) {
        return Err(request("rotation must be 0, 90, 180 or 270"));
    }
    let detail = json!({ "letter": letter, "page": page_id, "rotation": rotation });
    update_page(store, "rotate", letter, page_id, detail, |p| p.rotation = rotation)
}

pub fn set_crop(store: &mut Store, letter: &str, page_id: &str, crop: Option<Crop>) -> Result<()> {
    if let Some(c) = &crop {
        c.validate()?;
    }
    let detail = json!({ "letter": letter, "page": page_id, "crop": crop });
    update_page(store, "crop", letter, page_id, detail, |p| p.crop = crop)
}

fn round_angle(degrees: f32) -> f32 {
    (degrees * 20.0).round() / 20.0
}

/// Manual straightening: clockwise correction in degrees (0 = none).
pub fn set_skew(store: &mut Store, letter: &str, page_id: &str, degrees: f32) -> Result<()> {
    if !degrees.is_finite() || degrees.abs() > crate::deskew::MAX_ANGLE {
        return Err(request(format!("straightening must be within ±{} degrees", crate::deskew::MAX_ANGLE)));
    }
    let degrees = round_angle(degrees);
    let detail = json!({ "letter": letter, "page": page_id, "skew": degrees });
    update_page(store, "straighten", letter, page_id, detail, |p| p.skew = degrees)
}

/// Measures the tilt of the given pages (all pages when `None`) after their quarter-turn rotation
/// and crop, and applies the corrections in one undoable edit. Returns each changed page and angle.
pub fn straighten(store: &mut Store, letter: &str, pages: Option<&[String]>) -> Result<Vec<(String, f32)>> {
    let state = load_state(&store.conn, letter)?.ok_or_else(|| Error::NotFound(format!("letter {letter}")))?;
    let mut changes = Vec::new();
    for p in &state.pages {
        if pages.is_some_and(|only| !only.contains(&p.page_id)) {
            continue;
        }
        let loc = store.page_location(&p.page_id)?;
        let img = crate::render::cached_page(&store.cache_dir(), &p.page_id, &loc, 1000)?;
        let unskewed = crate::render::apply_transform(img, p.rotation, 0.0, p.crop, &[]);
        let fix = crate::deskew::estimate_profile(&unskewed)
            .unwrap_or(crate::deskew::Straightening { skew: 0.0, profile: Vec::new() });
        let skew = round_angle(fix.skew);
        if skew != p.skew || fix.profile != p.tilt_profile {
            changes.push((p.page_id.clone(), skew, fix.profile));
        }
    }
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    let mut cx = begin(store, "straighten", json!({ "letter": letter, "pages": changes }))?;
    let mut updated = cx.active(letter)?.pages;
    for page in &mut updated {
        if let Some((_, a, profile)) = changes.iter().find(|(id, _, _)| id == &page.page_id) {
            page.skew = *a;
            page.tilt_profile = profile.clone();
        }
    }
    cx.set_pages(letter, updated)?;
    cx.finish()?;
    // Report one representative angle per page: the rotation, or the mean of the profile.
    Ok(changes
        .into_iter()
        .map(|(id, skew, profile)| {
            let extra = if profile.is_empty() { 0.0 } else { profile.iter().map(|p| p[1]).sum::<f32>() / profile.len() as f32 };
            (id, skew + extra)
        })
        .collect())
}

/// Approval binds to the current version, so any later edit invalidates it.
pub fn set_approval(store: &mut Store, letter: &str, approved: bool) -> Result<()> {
    let mut cx = begin(store, if approved { "approve" } else { "unapprove" }, json!({ "letter": letter }))?;
    if cx.active(letter)?.approved == approved {
        return Ok(());
    }
    cx.set_approved(letter, approved)?;
    cx.finish()?;
    Ok(())
}

/// Description of the edit `undo` would revert, if any.
pub fn last_undoable(store: &Store) -> Result<Option<(i64, String)>> {
    Ok(store
        .conn
        .query_row(
            "SELECT id, kind FROM edits WHERE undo_of IS NULL AND undone_by IS NULL ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Reverts the most recent edit not yet undone by restoring each affected letter's prior state
/// as a new version. Returns the reverted edit's ID.
pub fn undo(store: &mut Store) -> Result<Option<i64>> {
    let Some((target, _)) = last_undoable(store)? else { return Ok(None) };
    let before: String = store.conn.query_row("SELECT before_state FROM edits WHERE id = ?1", [target], |r| r.get(0))?;
    let before: Snapshot = serde_json::from_str(&before)?;
    let mut cx = begin(store, "undo", json!({ "edit": target }))?;
    cx.tx.execute("UPDATE edits SET undo_of = ?2 WHERE id = ?1", params![cx.edit_id, target])?;
    for (id, prior) in before {
        match prior {
            None => cx.set_status(&id, "retired", None)?,
            Some(prior) => {
                let now = load_state(&cx.tx, &id)?.ok_or_else(|| Error::NotFound(format!("letter {id}")))?;
                if now.pages != prior.pages {
                    cx.set_pages(&id, prior.pages)?;
                }
                if now.status != prior.status || now.merged_into != prior.merged_into {
                    cx.set_status(&id, &prior.status, prior.merged_into.as_deref())?;
                }
                cx.set_approved(&id, prior.approved)?;
            }
        }
    }
    cx.tx.execute("UPDATE edits SET undone_by = ?2 WHERE id = ?1", params![target, cx.edit_id])?;
    cx.finish()?;
    Ok(Some(target))
}
