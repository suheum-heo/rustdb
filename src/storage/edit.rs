//! Page edits for one statement.
//!
//! The editor copies a page into memory the first time that statement changes
//! it. Unchanged pages stay out of the dirty set, so the redo log does not
//! contain them.

use std::collections::{HashMap, HashSet};

use crate::error::DbError;
use crate::storage::btree::{self, Nodes};
use crate::storage::page::{self, PAGE_SIZE, Page};
use crate::storage::pager::Pager;
use crate::storage::profile;
use crate::storage::record::{self, IndexCatalog, Link, NULL_LINK, StoredRecord};
use crate::storage::store::{IndexImage, MemoryRows, TableView};
use crate::value::{DataType, Value};

const FREE_DIRECTORY_CAPACITY: usize = (PAGE_SIZE - 28) / 4;

#[derive(Clone, Debug)]
pub(crate) struct LiveTable {
    pub table_id: u32,
    pub catalog_page: u32,
    pub catalog_slot: u16,
    pub head: Link,
    pub tail: Link,
    pub next_row_id: u64,
    pub row_ids: Vec<u64>,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug)]
pub(crate) struct LiveIndex {
    pub name: String,
    pub table_id: u32,
    pub column_ordinal: u16,
    pub column_name: String,
    pub root: u32,
    pub catalog_page: u32,
    pub catalog_slot: u16,
}

#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub version: u32,
    pub nonce: u64,
    pub commit_id: u64,
    pub page_count: u32,
    pub catalog_root: u32,
    pub freelist_root: u32,
    pub index_catalog_root: u32,
    pub inline_free: Vec<u32>,
    pub free_ids: Vec<u32>,
    pub directory_pages: Vec<u32>,
    pub tables: HashMap<String, LiveTable>,
    pub indexes: Vec<LiveIndex>,
    pub catalog_tail: u32,
    pub index_catalog_tail: u32,
    /// Next table id to assign. Stored at the end of page 0. It never goes
    /// backward, including across DROP TABLE and restart.
    pub next_table_id: u32,
}

pub(crate) struct Prepared {
    pub snapshot: Snapshot,
    pub pages: Vec<(u32, Page)>,
    pub page_count: u32,
}

#[cfg(test)]
thread_local! { static CLONE_UPDATE_VALUES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cfg(test)]
pub(crate) struct ForceCloneUpdateValues(bool);
#[cfg(test)]
impl ForceCloneUpdateValues {
    pub(crate) fn new() -> Self {
        Self(CLONE_UPDATE_VALUES.with(|flag| flag.replace(true)))
    }
}
#[cfg(test)]
impl Drop for ForceCloneUpdateValues {
    fn drop(&mut self) {
        CLONE_UPDATE_VALUES.with(|flag| flag.set(self.0));
    }
}
fn encode_update(
    row_id: u64,
    prev: Link,
    next: Link,
    values: &[Value],
) -> Result<Vec<u8>, DbError> {
    #[cfg(test)]
    if CLONE_UPDATE_VALUES.with(std::cell::Cell::get) {
        return record::encode_record(&StoredRecord {
            row_id,
            prev,
            next,
            values: values.to_vec(),
        });
    }
    record::encode_record_parts(row_id, prev, next, values)
}

#[cfg(test)]
thread_local! { static FORCE_RELOCATION_FREE_SCAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cfg(test)]
pub(crate) struct ForceRelocationFreeScan(bool);
#[cfg(test)]
impl ForceRelocationFreeScan {
    pub(crate) fn new() -> Self {
        Self(FORCE_RELOCATION_FREE_SCAN.with(|flag| flag.replace(true)))
    }
}
#[cfg(test)]
impl Drop for ForceRelocationFreeScan {
    fn drop(&mut self) {
        FORCE_RELOCATION_FREE_SCAN.with(|flag| flag.set(self.0));
    }
}
fn relocation_free_scan_forced() -> bool {
    #[cfg(test)]
    {
        FORCE_RELOCATION_FREE_SCAN.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        false
    }
}

#[cfg(test)]
thread_local! { static FRESH_RELOCATION_PAGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cfg(test)]
pub(crate) struct ForceFreshRelocationPage(bool);
#[cfg(test)]
impl ForceFreshRelocationPage {
    pub(crate) fn new() -> Self {
        Self(FRESH_RELOCATION_PAGE.with(|f| f.replace(true)))
    }
}
#[cfg(test)]
impl Drop for ForceFreshRelocationPage {
    fn drop(&mut self) {
        FRESH_RELOCATION_PAGE.with(|f| f.set(self.0));
    }
}
fn fresh_relocation_page_forced() -> bool {
    #[cfg(test)]
    {
        FRESH_RELOCATION_PAGE.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        false
    }
}

pub(crate) struct Editor {
    snapshot: Snapshot,
    pages: HashMap<u32, Page>,
    dirty: HashSet<u32>,
    freelist_dirty: bool,
    base_count: u32,
    relocation_destination: Option<(u32, u32)>,
}

impl Editor {
    pub(crate) fn new(snapshot: Snapshot) -> Self {
        let base_count = snapshot.page_count;
        Self {
            snapshot,
            pages: HashMap::new(),
            dirty: HashSet::new(),
            freelist_dirty: false,
            base_count,
            relocation_destination: None,
        }
    }

    pub(crate) fn apply(
        mut self,
        pager: &mut Pager,
        desired: &[TableView<'_>],
        indexes: &[IndexImage],
    ) -> Result<Option<Prepared>, DbError> {
        let desired_names: HashSet<&str> = desired.iter().map(|table| table.name).collect();
        self.drop_absent_indexes(pager, indexes)?;
        let existing: Vec<String> = self.snapshot.tables.keys().cloned().collect();
        for name in existing {
            if !desired_names.contains(name.as_str()) {
                self.drop_table(pager, &name)?;
            }
        }
        for table in desired {
            if self.snapshot.tables.contains_key(table.name) {
                self.sync_table(pager, table)?;
            } else {
                self.create_table(pager, table)?;
                for (row_id, values) in table.rows.iter() {
                    self.append_row(pager, table.name, row_id, values)?;
                }
                self.set_next_row_id(pager, table.name, table.next_row_id)?;
            }
        }
        self.create_missing_indexes(pager, indexes)?;
        self.prepared(pager)
    }

    /// Rewrite `changes` and leave every other stored row unread.
    ///
    /// A value that already matches its slot does not dirty a page. A larger
    /// record uses the existing relocate path. Index pages are dirtied only
    /// when an integer key changes. The returned pages are one atomic commit.
    pub(crate) fn rewrite_changes(
        mut self,
        pager: &mut Pager,
        table: &str,
        changes: &[(u64, Vec<Value>)],
    ) -> Result<Option<Prepared>, DbError> {
        if changes.is_empty() {
            return Ok(None);
        }
        #[cfg(test)]
        let timer = profile::Timer::new(|p| &mut p.update_request);
        let positions = {
            let live = self.snapshot.tables.get(table).ok_or_else(|| {
                DbError::Internal(format!("updated table '{table}' is not stored"))
            })?;
            RowPositions::new(&live.row_ids, table)?
        };
        // Rewrites can relocate slots and patch links, but never change this
        // stored row-id vector. Keep request validation interleaved with edits
        // so a later missing id cannot mask an earlier record/index error.
        let mut seen = HashSet::with_capacity(changes.len());
        #[cfg(test)]
        drop(timer);
        for (row_id, values) in changes {
            #[cfg(test)]
            let timer = profile::Timer::new(|p| &mut p.update_request);
            if !seen.insert(*row_id) {
                return Err(DbError::Internal(format!(
                    "update lists row {row_id} twice in '{table}'"
                )));
            }
            let Some(index) = positions.find(&self.snapshot.tables[table].row_ids, *row_id) else {
                return Err(DbError::Internal(format!(
                    "updated row {row_id} is not stored in '{table}'"
                )));
            };
            #[cfg(test)]
            drop(timer);
            self.rewrite_row(pager, table, index, *row_id, values)?;
        }
        #[cfg(test)]
        let _timer = profile::Timer::new(|p| &mut p.update_finish);
        self.prepared(pager)
    }

    /// Unlink `deleted` and compare `scans`.
    ///
    /// The ids were captured before compaction. They are checked against the
    /// stored snapshot before any row is removed: a duplicate, a zero, an id
    /// past the counter, or an id that is not stored fails with no page
    /// marked dirty. Surviving ids stay in insertion order. `next_row_id` is
    /// left unchanged. `scans` are tables whose stored ids still match memory,
    /// including a delete that matched nothing. Those rows are decoded and
    /// compared, which is the check that a stored record still matches memory.
    /// A survivor of a real delete is not in `scans` and is not cloned.
    ///
    /// One deleted row uses the per-row unlink: it cannot share a leaf with
    /// another deleted posting, and cloning both heap chains is slower than
    /// one removal. Two or more rows remove the heap slots in one pass.
    /// Index postings that share a leaf are removed together when that leaf
    /// stays at its minimum, and the rest use the single-entry delete. A test
    /// can force the per-row loop.
    pub(crate) fn unlink_deleted(
        mut self,
        pager: &mut Pager,
        table: &str,
        deleted: &[u64],
        scans: &[MemoryRows<'_>],
        indexes: &[IndexImage],
    ) -> Result<Option<Prepared>, DbError> {
        if !self.snapshot.tables.contains_key(table) {
            return Err(DbError::Internal(format!(
                "deleted table '{table}' is not stored"
            )));
        }
        self.drop_absent_indexes(pager, indexes)?;
        let validate_mark = profile::start();
        let positions = if deleted.is_empty() {
            Vec::new()
        } else {
            let live = &self.snapshot.tables[table];
            deleted_positions(live, table, deleted)?
        };
        profile::add_validate(validate_mark);
        for scan in scans {
            self.sync_stored_rows(pager, scan)?;
        }
        if !positions.is_empty() {
            if per_row_unlink() || positions.len() == 1 {
                for index in positions {
                    self.unlink_row(pager, table, index)?;
                }
            } else {
                self.unlink_batch(pager, table, &positions)?;
            }
        }
        self.create_missing_indexes(pager, indexes)?;
        self.prepared(pager)
    }

    /// Decode every stored row and rewrite it when memory differs.
    ///
    /// A delete that matched nothing still runs this. The decode reports a
    /// corrupt heap record and a stored value that no longer matches memory.
    /// The in-memory audit does not read the page, so an empty id list is not
    /// a reason to skip it. A stored row that already matches does not dirty
    /// its page.
    fn sync_stored_rows(
        &mut self,
        pager: &mut Pager,
        scan: &MemoryRows<'_>,
    ) -> Result<(), DbError> {
        let count = {
            let live = self.snapshot.tables.get(scan.name).ok_or_else(|| {
                DbError::Internal(format!("stored table '{}' is missing", scan.name))
            })?;
            if live.row_ids.len() != scan.rows.len() || live.links.len() != scan.rows.len() {
                return Err(DbError::Internal(format!(
                    "stored table '{}' does not match memory",
                    scan.name
                )));
            }
            live.row_ids.len()
        };
        for index in 0..count {
            let row_id = self.snapshot.tables[scan.name].row_ids[index];
            let values = &scan.rows[index];
            self.rewrite_row(pager, scan.name, index, row_id, values)?;
        }
        Ok(())
    }

    fn prepared(mut self, pager: &mut Pager) -> Result<Option<Prepared>, DbError> {
        if self.dirty.is_empty() && !self.freelist_dirty {
            return Ok(None);
        }
        let gather_mark = profile::start();
        self.finish(pager)?;
        let dirty = std::mem::take(&mut self.dirty);
        let mut pages: Vec<(u32, Page)> = self
            .pages
            .into_iter()
            .filter(|(id, _)| dirty.contains(id))
            .collect();
        pages.sort_by_key(|(id, _)| *id);
        profile::add_page_gather(gather_mark);
        Ok(Some(Prepared {
            page_count: self.snapshot.page_count,
            snapshot: self.snapshot,
            pages,
        }))
    }

    fn create_table(&mut self, pager: &mut Pager, table: &TableView<'_>) -> Result<(), DbError> {
        let table_id = self.next_table_id()?;
        let bytes = record::encode_catalog(table_id, 1, NULL_LINK, table.name, table.columns)?;
        let (page_id, slot) = self.insert_catalog(pager, &bytes)?;
        self.snapshot.tables.insert(
            table.name.to_string(),
            LiveTable {
                table_id,
                catalog_page: page_id,
                catalog_slot: slot,
                head: NULL_LINK,
                tail: NULL_LINK,
                next_row_id: 1,
                row_ids: Vec::new(),
                links: Vec::new(),
            },
        );
        Ok(())
    }

    fn drop_table(&mut self, pager: &mut Pager, name: &str) -> Result<(), DbError> {
        let live = self
            .snapshot
            .tables
            .get(name)
            .cloned()
            .ok_or_else(|| DbError::Internal(format!("missing table '{name}'")))?;
        let index_positions: Vec<usize> = self
            .snapshot
            .indexes
            .iter()
            .enumerate()
            .filter(|(_, index)| index.table_id == live.table_id)
            .map(|(position, _)| position)
            .rev()
            .collect();
        for position in index_positions {
            self.drop_index_at(pager, position)?;
        }
        while !self
            .snapshot
            .tables
            .get(name)
            .is_some_and(|table| table.links.is_empty())
        {
            let index = self.snapshot.tables[name].links.len() - 1;
            self.unlink_row(pager, name, index)?;
        }
        self.delete_catalog_cell(pager, live.catalog_page, live.catalog_slot)?;
        self.snapshot.tables.remove(name);
        Ok(())
    }

    fn sync_table(&mut self, pager: &mut Pager, desired: &TableView<'_>) -> Result<(), DbError> {
        let current_ids = self.snapshot.tables[desired.name].row_ids.clone();
        let desired_ids: Vec<u64> = desired.rows.iter().map(|(id, _)| id).collect();
        if desired_ids == current_ids {
            for (index, (row_id, values)) in desired.rows.iter().enumerate() {
                self.rewrite_row(pager, desired.name, index, row_id, values)?;
            }
        } else if desired_ids.starts_with(&current_ids) {
            for (row_id, values) in desired.rows.iter().skip(current_ids.len()) {
                self.append_row(pager, desired.name, row_id, values)?;
            }
        } else if is_subsequence(&desired_ids, &current_ids) {
            let keep: HashSet<u64> = desired_ids.into_iter().collect();
            loop {
                let ids = &self.snapshot.tables[desired.name].row_ids;
                let Some(index) = ids.iter().rposition(|id| !keep.contains(id)) else {
                    break;
                };
                self.unlink_row(pager, desired.name, index)?;
            }
        } else {
            return Err(DbError::Internal(format!(
                "cannot apply a non-incremental change to table '{}'",
                desired.name
            )));
        }
        self.set_next_row_id(pager, desired.name, desired.next_row_id)?;
        Ok(())
    }

    fn append_row(
        &mut self,
        pager: &mut Pager,
        name: &str,
        row_id: u64,
        values: &[Value],
    ) -> Result<(), DbError> {
        let bytes = record::encode_record(&StoredRecord {
            row_id,
            prev: NULL_LINK,
            next: NULL_LINK,
            values: values.to_vec(),
        })?;
        let tail = self.snapshot.tables[name].tail;
        let placed = if tail == NULL_LINK {
            let page_id = self.alloc_heap(pager)?;
            let slot = self.insert_new_heap(page_id, &bytes)?;
            Link {
                page: page_id,
                slot,
            }
        } else {
            self.ensure(pager, tail.page)?;
            let inserted = page::insert_cell(self.pages.get_mut(&tail.page).expect("tail"), &bytes);
            self.touch(tail.page)?;
            match inserted {
                Ok(slot) => Link {
                    page: tail.page,
                    slot,
                },
                Err(page::InsertError::Full) => {
                    let page_id = self.alloc_heap(pager)?;
                    let slot = self.insert_new_heap(page_id, &bytes)?;
                    Link {
                        page: page_id,
                        slot,
                    }
                }
                Err(page::InsertError::TooBig) => {
                    return Err(DbError::Storage(format!(
                        "row exceeds the maximum record size of {} bytes",
                        page::MAX_RECORD_LEN
                    )));
                }
            }
        };
        if tail != NULL_LINK {
            let (prev, _) = self.read_links(tail)?;
            self.patch(pager, tail, prev, placed)?;
            self.patch(pager, placed, tail, NULL_LINK)?;
        }
        let live = self.snapshot.tables.get_mut(name).expect("table");
        if live.head == NULL_LINK {
            live.head = placed;
        }
        live.tail = placed;
        live.row_ids.push(row_id);
        live.links.push(placed);
        let head = live.head;
        let next_row_id = row_id
            .checked_add(1)
            .ok_or_else(|| DbError::Storage("row id space is exhausted".to_string()))?;
        live.next_row_id = next_row_id;
        let catalog_page = live.catalog_page;
        let catalog_slot = live.catalog_slot;
        let table_id = live.table_id;
        self.patch_catalog(pager, catalog_page, catalog_slot, next_row_id, head)?;
        self.maintain_indexes(pager, table_id, row_id, None, Some(values))?;
        Ok(())
    }

    fn rewrite_row(
        &mut self,
        pager: &mut Pager,
        name: &str,
        index: usize,
        row_id: u64,
        values: &[Value],
    ) -> Result<(), DbError> {
        #[cfg(test)]
        let _rewrite = profile::Timer::new(|p| &mut p.update_rewrite);
        let link = self.snapshot.tables[name].links[index];
        let table_id = self.snapshot.tables[name].table_id;
        // Compare and retain the complete record before any edit. Nothing can
        // change this slot between this decode and its rewrite. A later row
        // still decodes its current image, including earlier neighbor patches.
        let mark = profile::start();
        self.ensure(pager, link.page)?;
        let bytes = page::cell(&self.pages[&link.page], link.slot)?.to_vec();
        let old = record::decode_record(&bytes).map_err(|_| page::corrupt(link.page))?;
        let same = old.values == values;
        profile::note_row_compare();
        profile::add_compare(mark);
        if same {
            return Ok(());
        }
        let (old_values, prev, next) = if repeat_update_decode() {
            drop(old);
            let values = self.row_values(pager, link)?;
            let (prev, next) = self.read_links(link)?;
            (values, prev, next)
        } else {
            (old.values, old.prev, old.next)
        };
        #[cfg(test)]
        let timer = profile::Timer::new(|p| &mut p.update_encode);
        let bytes = encode_update(row_id, prev, next, values)?;
        #[cfg(test)]
        drop(timer);
        self.ensure(pager, link.page)?;
        let old_len = page::cell(&self.pages[&link.page], link.slot)?.len();
        if bytes.len() <= old_len {
            #[cfg(test)]
            let timer = profile::Timer::new(|p| &mut p.update_overwrite);
            page::overwrite_cell(
                self.pages.get_mut(&link.page).expect("page"),
                link.slot,
                &bytes,
            )?;
            self.touch(link.page)?;
            #[cfg(test)]
            drop(timer);
            self.maintain_indexes(pager, table_id, row_id, Some(&old_values), Some(values))?;
            return Ok(());
        }
        #[cfg(test)]
        let _relocate = profile::Timer::new(|p| &mut p.update_relocate);
        #[cfg(test)]
        let timer = profile::Timer::new(|p| &mut p.relocate_delete);
        self.delete_cell(pager, link)?;
        #[cfg(test)]
        drop(timer);
        #[cfg(test)]
        let timer = profile::Timer::new(|p| &mut p.relocate_place);
        self.ensure(pager, link.page)?;
        let relocated =
            match page::insert_cell(self.pages.get_mut(&link.page).expect("page"), &bytes) {
                Ok(slot) => {
                    self.touch(link.page)?;
                    Link {
                        page: link.page,
                        slot,
                    }
                }
                Err(page::InsertError::Full) => {
                    self.place_relocated(pager, table_id, link.page, &bytes)?
                }
                Err(page::InsertError::TooBig) => {
                    return Err(DbError::Storage(format!(
                        "row exceeds the maximum record size of {} bytes",
                        page::MAX_RECORD_LEN
                    )));
                }
            };
        #[cfg(test)]
        drop(timer);
        #[cfg(test)]
        profile::note_relocation(relocated == link, relocated.page == link.page);
        #[cfg(test)]
        let timer = profile::Timer::new(|p| &mut p.relocate_links);
        self.snapshot.tables.get_mut(name).expect("table").links[index] = relocated;
        if prev != NULL_LINK {
            self.ensure(pager, prev.page)?;
            let (prev_prev, _) = self.read_links(prev)?;
            self.patch(pager, prev, prev_prev, relocated)?;
        }
        if next != NULL_LINK {
            self.ensure(pager, next.page)?;
            let (_, next_next) = self.read_links(next)?;
            self.patch(pager, next, relocated, next_next)?;
        }
        let (head_changed, tail_changed) = {
            let live = &mut self.snapshot.tables.get_mut(name).expect("table");
            let mut head_changed = false;
            let mut tail_changed = false;
            if live.head == link {
                live.head = relocated;
                head_changed = true;
            }
            if live.tail == link {
                live.tail = relocated;
                tail_changed = true;
            }
            (head_changed, tail_changed)
        };
        if head_changed || tail_changed {
            let live = &self.snapshot.tables[name];
            self.patch_catalog(
                pager,
                live.catalog_page,
                live.catalog_slot,
                live.next_row_id,
                live.head,
            )?;
        }
        #[cfg(test)]
        drop(timer);
        #[cfg(test)]
        let timer = profile::Timer::new(|p| &mut p.relocate_free);
        // The installed replacement link proves the original page is occupied.
        // A move to another page still requires the full empty-page check.
        if relocated.page != link.page || relocation_free_scan_forced() {
            self.maybe_free_heap(link.page)?;
        }
        #[cfg(test)]
        drop(timer);
        #[cfg(test)]
        let _indexes = profile::Timer::new(|p| &mut p.relocate_indexes);
        self.maintain_indexes(pager, table_id, row_id, Some(&old_values), Some(values))?;
        Ok(())
    }

    fn unlink_row(&mut self, pager: &mut Pager, name: &str, index: usize) -> Result<(), DbError> {
        let link = self.snapshot.tables[name].links[index];
        let table_id = self.snapshot.tables[name].table_id;
        let row_id = self.snapshot.tables[name].row_ids[index];
        let decode_mark = profile::start();
        let old_values = self.row_values(pager, link)?;
        profile::add_decode(decode_mark);
        let heap_mark = profile::start();
        let prev = if index == 0 {
            NULL_LINK
        } else {
            self.snapshot.tables[name].links[index - 1]
        };
        let next = if index + 1 == self.snapshot.tables[name].links.len() {
            NULL_LINK
        } else {
            self.snapshot.tables[name].links[index + 1]
        };
        if prev != NULL_LINK {
            self.ensure(pager, prev.page)?;
            let (prev_prev, _) = self.read_links(prev)?;
            self.patch(pager, prev, prev_prev, next)?;
        }
        if next != NULL_LINK {
            self.ensure(pager, next.page)?;
            let (_, next_next) = self.read_links(next)?;
            self.patch(pager, next, prev, next_next)?;
        }
        self.delete_cell(pager, link)?;
        let live = self.snapshot.tables.get_mut(name).expect("table");
        live.links.remove(index);
        live.row_ids.remove(index);
        live.head = live.links.first().copied().unwrap_or(NULL_LINK);
        live.tail = live.links.last().copied().unwrap_or(NULL_LINK);
        let head = live.head;
        let next_row_id = live.next_row_id;
        let catalog_page = live.catalog_page;
        let catalog_slot = live.catalog_slot;
        self.patch_catalog(pager, catalog_page, catalog_slot, next_row_id, head)?;
        self.maybe_free_heap(link.page)?;
        profile::add_heap_edit(heap_mark);
        let index_mark = profile::start();
        self.maintain_indexes(pager, table_id, row_id, Some(&old_values), None)?;
        profile::add_index_edit(index_mark);
        Ok(())
    }

    /// Remove every listed slot, then its postings.
    ///
    /// `positions` is the descending stored indexes from [`deleted_positions`].
    /// Keys are decoded before any slot is cleared. The survivor vectors are
    /// built in one pass. Neighbor links are patched in that same descending
    /// order, so a dead cell's leftover bytes match the per-row unlink. Empty
    /// heap pages are released once, after the survivor list is installed.
    fn unlink_batch(
        &mut self,
        pager: &mut Pager,
        name: &str,
        positions: &[usize],
    ) -> Result<(), DbError> {
        let decode_mark = profile::start();
        let (table_id, links, row_ids, next_row_id, catalog_page, catalog_slot) = {
            let live = &self.snapshot.tables[name];
            (
                live.table_id,
                live.links.clone(),
                live.row_ids.clone(),
                live.next_row_id,
                live.catalog_page,
                live.catalog_slot,
            )
        };
        let mut doomed = vec![false; links.len()];
        for &index in positions {
            doomed[index] = true;
        }
        let mut next_alive = vec![links.len(); links.len()];
        let mut next_index = links.len();
        for index in (0..links.len()).rev() {
            next_alive[index] = next_index;
            if !doomed[index] {
                next_index = index;
            }
        }
        let ordinals: Vec<(usize, u16)> = self
            .snapshot
            .indexes
            .iter()
            .enumerate()
            .filter(|(_, index)| index.table_id == table_id)
            .map(|(position, index)| (position, index.column_ordinal))
            .collect();
        let mut postings = vec![Vec::new(); ordinals.len()];
        let mut fields = Vec::new();
        for &index in positions {
            #[cfg(test)]
            if OWNED_DELETE_ROWS.with(|flag| flag.get()) {
                let values = self.row_values(pager, links[index])?;
                for (slot, (_, ordinal)) in ordinals.iter().enumerate() {
                    if let Some(key) = integer_at(&values, *ordinal)? {
                        postings[slot].push((key, row_ids[index]));
                    }
                }
                continue;
            }
            let link = links[index];
            self.ensure(pager, link.page)?;
            let cell = page::cell(&self.pages[&link.page], link.slot)?;
            if ordinals.is_empty() {
                record::decode_links(cell).map_err(|_| page::corrupt(link.page))?;
                continue;
            }
            record::decode_index_fields(cell, &mut fields).map_err(|_| page::corrupt(link.page))?;
            for (slot, (_, ordinal)) in ordinals.iter().enumerate() {
                if let Some(key) = index_field_at(&fields, *ordinal)? {
                    postings[slot].push((key, row_ids[index]));
                }
            }
        }
        profile::add_decode(decode_mark);

        let heap_mark = profile::start();
        // A page that loses every row is replaced by a free-page image. Link
        // patches on that page do not survive the replacement. Pages that keep
        // a row, including a row of another table, still get every patch.
        let mut surviving_pages = HashSet::new();
        for (index, link) in links.iter().copied().enumerate() {
            if !doomed[index] {
                surviving_pages.insert(link.page);
            }
        }
        for (other, table) in &self.snapshot.tables {
            if other == name {
                continue;
            }
            for link in &table.links {
                surviving_pages.insert(link.page);
            }
        }
        let patch_doomed = patch_doomed_pages();
        #[cfg(test)]
        let repeat = REPEAT_LINKS.with(|flag| flag.get());
        #[cfg(not(test))]
        let repeat = false;

        // Positions descend. Each deleted run is scanned backwards once,
        // when its right survivor is first patched from either side.
        let before_run = |end: usize| {
            doomed[..end]
                .iter()
                .rposition(|&deleted| !deleted)
                .map_or(NULL_LINK, |position| links[position])
        };
        for &index in positions {
            let prev = if index == 0 {
                NULL_LINK
            } else {
                links[index - 1]
            };
            let next = if next_alive[index] == links.len() {
                NULL_LINK
            } else {
                links[next_alive[index]]
            };
            if prev != NULL_LINK && (patch_doomed || surviving_pages.contains(&prev.page)) {
                self.ensure(pager, prev.page)?;
                let (mut prev_prev, _) = self.read_links(prev)?;
                // A survivor between two runs gets both final links now.
                // Keep the original writes to deleted cells: clearing their
                // slots leaves the old payload bytes on disk.
                if !repeat && index >= 2 && !doomed[index - 1] && doomed[index - 2] {
                    prev_prev = before_run(index - 1);
                }
                self.patch(pager, prev, prev_prev, next)?;
            }
            // Later visits in this run have the same successor. If the
            // successor borders another run to its right, it was patched
            // as that run's predecessor already.
            if next != NULL_LINK
                && (repeat
                    || (next_alive[index] == index + 1
                        && !doomed.get(index + 2).copied().unwrap_or(false)))
                && (patch_doomed || surviving_pages.contains(&next.page))
            {
                self.ensure(pager, next.page)?;
                let (_, next_next) = self.read_links(next)?;
                let left = if repeat { prev } else { before_run(index) };
                self.patch(pager, next, left, next_next)?;
            }
            if patch_doomed || surviving_pages.contains(&links[index].page) {
                self.delete_cell(pager, links[index])?;
            }
        }
        let mut kept_ids = Vec::with_capacity(links.len() - positions.len());
        let mut kept_links = Vec::with_capacity(links.len() - positions.len());
        for (index, link) in links.iter().copied().enumerate() {
            if doomed[index] {
                continue;
            }
            kept_ids.push(row_ids[index]);
            kept_links.push(link);
        }
        let head = kept_links.first().copied().unwrap_or(NULL_LINK);
        let tail = kept_links.last().copied().unwrap_or(NULL_LINK);
        {
            let live = self.snapshot.tables.get_mut(name).expect("table");
            live.row_ids = kept_ids;
            live.links = kept_links;
            live.head = head;
            live.tail = tail;
        }
        self.patch_catalog(pager, catalog_page, catalog_slot, next_row_id, head)?;
        #[cfg(test)]
        let release_timer = profile::Timer::new(|p| &mut p.heap_release);
        let mut released = HashSet::new();
        for &index in positions {
            let page_id = links[index].page;
            if surviving_pages.contains(&page_id) || !released.insert(page_id) {
                continue;
            }
            // The free image does not depend on the deleted cells. Load the
            // page once so a non-heap page is left alone, then replace it.
            self.ensure(pager, page_id)?;
            // surviving_pages covers every retained link in every table.
            // Patching links and the catalog cannot move a retained row.
            #[cfg(test)]
            if RESCAN_HEAP.with(|flag| flag.get()) {
                self.maybe_free_heap(page_id)?;
                continue;
            }
            self.free_unreferenced_heap(page_id)?;
        }
        #[cfg(test)]
        drop(release_timer);
        profile::add_heap_edit(heap_mark);

        let index_mark = profile::start();
        for (slot, (position, _)) in ordinals.into_iter().enumerate() {
            self.delete_postings(pager, position, &postings[slot])?;
        }
        profile::add_index_edit(index_mark);
        Ok(())
    }

    fn delete_postings(
        &mut self,
        pager: &mut Pager,
        position: usize,
        entries: &[(i64, u64)],
    ) -> Result<(), DbError> {
        if entries.is_empty() {
            return Ok(());
        }
        profile::note_index_updated();
        let root = self.snapshot.indexes[position].root;
        let new_root = {
            let mut nodes = EditNodes {
                editor: self,
                pager,
            };
            btree::delete_many(&mut nodes, root, entries, btree::production())?
        };
        if new_root != root {
            self.snapshot.indexes[position].root = new_root;
            self.rewrite_index_cell(pager, position)?;
        }
        Ok(())
    }

    fn set_next_row_id(
        &mut self,
        pager: &mut Pager,
        name: &str,
        next_row_id: u64,
    ) -> Result<(), DbError> {
        let live = self.snapshot.tables.get_mut(name).expect("table");
        if live.next_row_id == next_row_id {
            return Ok(());
        }
        live.next_row_id = next_row_id;
        let head = live.head;
        let catalog_page = live.catalog_page;
        let catalog_slot = live.catalog_slot;
        self.patch_catalog(pager, catalog_page, catalog_slot, next_row_id, head)
    }

    fn insert_catalog(&mut self, pager: &mut Pager, bytes: &[u8]) -> Result<(u32, u16), DbError> {
        let tail = self.snapshot.catalog_tail;
        self.ensure(pager, tail)?;
        match page::insert_cell(self.pages.get_mut(&tail).expect("catalog"), bytes) {
            Ok(slot) => {
                self.touch(tail)?;
                Ok((tail, slot))
            }
            Err(page::InsertError::Full) => {
                let page_id = self.alloc_page()?;
                let mut page = Page::new();
                page::init_slotted(&mut page, page::TYPE_CATALOG, page_id);
                let slot = match page::insert_cell(&mut page, bytes) {
                    Ok(slot) => slot,
                    Err(_) => {
                        return Err(DbError::Storage(format!(
                            "table definition exceeds the maximum record size of {} bytes",
                            page::MAX_RECORD_LEN
                        )));
                    }
                };
                self.pages.insert(page_id, page);
                self.touch(page_id)?;
                self.ensure(pager, tail)?;
                page::set_next_page(self.pages.get_mut(&tail).expect("catalog"), page_id);
                self.touch(tail)?;
                self.snapshot.catalog_tail = page_id;
                Ok((page_id, slot))
            }
            Err(page::InsertError::TooBig) => Err(DbError::Storage(format!(
                "table definition exceeds the maximum record size of {} bytes",
                page::MAX_RECORD_LEN
            ))),
        }
    }

    fn delete_catalog_cell(
        &mut self,
        pager: &mut Pager,
        page_id: u32,
        slot: u16,
    ) -> Result<(), DbError> {
        self.delete_cell(
            pager,
            Link {
                page: page_id,
                slot,
            },
        )?;
        self.ensure(pager, page_id)?;
        if page::live_slots(&self.pages[&page_id])?.is_empty()
            && page_id != self.snapshot.catalog_root
        {
            self.unlink_catalog_page(pager, page_id)?;
            self.free_page(page_id)?;
        }
        Ok(())
    }

    fn unlink_catalog_page(&mut self, pager: &mut Pager, page_id: u32) -> Result<(), DbError> {
        let mut previous = 0;
        let mut current = self.snapshot.catalog_root;
        while current != 0 {
            self.ensure(pager, current)?;
            let next = page::next_page_of(&self.pages[&current]);
            if current == page_id {
                if previous == 0 {
                    return Err(DbError::Internal(
                        "cannot unlink the catalog root".to_string(),
                    ));
                }
                self.ensure(pager, previous)?;
                page::set_next_page(self.pages.get_mut(&previous).expect("catalog"), next);
                self.touch(previous)?;
                if self.snapshot.catalog_tail == page_id {
                    self.snapshot.catalog_tail = previous;
                }
                return Ok(());
            }
            previous = current;
            current = next;
        }
        Err(page::corrupt_file())
    }

    fn place_relocated(
        &mut self,
        pager: &mut Pager,
        table_id: u32,
        source: u32,
        bytes: &[u8],
    ) -> Result<Link, DbError> {
        if !fresh_relocation_page_forced()
            && let Some((owner, page_id)) = self.relocation_destination
            && owner == table_id
            && page_id != source
        {
            match page::insert_cell(
                self.pages
                    .get_mut(&page_id)
                    .expect("relocation destination"),
                bytes,
            ) {
                Ok(slot) => {
                    self.touch(page_id)?;
                    return Ok(Link {
                        page: page_id,
                        slot,
                    });
                }
                Err(page::InsertError::Full) => (),
                Err(page::InsertError::TooBig) => {
                    return Err(DbError::Storage(format!(
                        "row exceeds the maximum record size of {} bytes",
                        page::MAX_RECORD_LEN
                    )));
                }
            }
        }
        let page_id = self.alloc_heap(pager)?;
        let slot = self.insert_new_heap(page_id, bytes)?;
        // Only this editor's most recent destination is eligible, and only
        // for its owning table. free_page invalidates it before page reuse.
        self.relocation_destination = Some((table_id, page_id));
        Ok(Link {
            page: page_id,
            slot,
        })
    }

    fn insert_new_heap(&mut self, page_id: u32, bytes: &[u8]) -> Result<u16, DbError> {
        let mut page = Page::new();
        page::init_slotted(&mut page, page::TYPE_HEAP, page_id);
        let slot = match page::insert_cell(&mut page, bytes) {
            Ok(slot) => slot,
            Err(_) => {
                return Err(DbError::Storage(format!(
                    "row exceeds the maximum record size of {} bytes",
                    page::MAX_RECORD_LEN
                )));
            }
        };
        self.pages.insert(page_id, page);
        self.touch(page_id)?;
        Ok(slot)
    }

    fn alloc_heap(&mut self, pager: &mut Pager) -> Result<u32, DbError> {
        let id = self.alloc_page()?;
        if id < self.base_count {
            self.ensure(pager, id)?;
        }
        Ok(id)
    }

    fn alloc_page(&mut self) -> Result<u32, DbError> {
        self.freelist_dirty = true;
        if let Some(id) = self.snapshot.free_ids.pop() {
            return Ok(id);
        }
        let id = self.snapshot.page_count;
        self.snapshot.page_count =
            self.snapshot.page_count.checked_add(1).ok_or_else(|| {
                DbError::Storage("database page id space is exhausted".to_string())
            })?;
        Ok(id)
    }

    fn free_page(&mut self, page_id: u32) -> Result<(), DbError> {
        if self
            .relocation_destination
            .is_some_and(|(_, id)| id == page_id)
        {
            self.relocation_destination = None;
        }
        let mut page = Page::new();
        page::write_free_data(&mut page, page_id);
        self.pages.insert(page_id, page);
        self.touch(page_id)?;
        if sort_free_list_forced() {
            self.snapshot.free_ids.push(page_id);
            self.snapshot.free_ids.sort_unstable();
            self.snapshot.free_ids.dedup();
        } else {
            insert_free_id(&mut self.snapshot.free_ids, page_id);
        }
        self.freelist_dirty = true;
        Ok(())
    }

    fn maybe_free_heap(&mut self, page_id: u32) -> Result<(), DbError> {
        let still_used = self
            .snapshot
            .tables
            .values()
            .any(|table| table.links.iter().any(|link| link.page == page_id));
        if still_used {
            return Ok(());
        }
        self.free_unreferenced_heap(page_id)
    }

    fn free_unreferenced_heap(&mut self, page_id: u32) -> Result<(), DbError> {
        if page_id == 0
            || !self
                .pages
                .get(&page_id)
                .is_some_and(|p| page::page_type_of(p) == page::TYPE_HEAP)
        {
            return Ok(());
        }
        self.free_page(page_id)
    }

    fn delete_cell(&mut self, pager: &mut Pager, link: Link) -> Result<(), DbError> {
        self.ensure(pager, link.page)?;
        page::delete_cell(self.pages.get_mut(&link.page).expect("page"), link.slot)?;
        self.touch(link.page)?;
        Ok(())
    }

    fn patch(
        &mut self,
        pager: &mut Pager,
        link: Link,
        prev: Link,
        next: Link,
    ) -> Result<(), DbError> {
        self.ensure(pager, link.page)?;
        let cell = page::cell_mut(self.pages.get_mut(&link.page).expect("page"), link.slot)?;
        record::patch_links(cell, prev, next)?;
        self.touch(link.page)?;
        Ok(())
    }

    fn patch_catalog(
        &mut self,
        pager: &mut Pager,
        page_id: u32,
        slot: u16,
        next_row_id: u64,
        head: Link,
    ) -> Result<(), DbError> {
        self.ensure(pager, page_id)?;
        let cell = page::cell_mut(self.pages.get_mut(&page_id).expect("catalog"), slot)?;
        record::patch_catalog_head(cell, next_row_id, head)?;
        self.touch(page_id)?;
        Ok(())
    }

    fn read_links(&mut self, pager_link: Link) -> Result<(Link, Link), DbError> {
        let page = self.pages.get(&pager_link.page).ok_or_else(|| {
            DbError::Internal(format!("page {} is not in the edit set", pager_link.page))
        })?;
        let bytes = page::cell(page, pager_link.slot)?;
        #[cfg(test)]
        if OWNED_LINKS.with(|flag| flag.get()) {
            let copy = bytes.to_vec();
            let row = record::decode_record(&copy).map_err(|_| page::corrupt(pager_link.page))?;
            return Ok((row.prev, row.next));
        }
        record::decode_links(bytes).map_err(|_| page::corrupt(pager_link.page))
    }

    fn ensure(&mut self, pager: &mut Pager, id: u32) -> Result<(), DbError> {
        if self.pages.contains_key(&id) {
            return Ok(());
        }
        if id >= self.base_count {
            return Err(DbError::Internal(format!(
                "page {id} was allocated without an image"
            )));
        }
        let mut page = Page::new();
        pager.read_into(id, &mut page)?;
        self.pages.insert(id, page);
        Ok(())
    }

    fn finish(&mut self, pager: &mut Pager) -> Result<(), DbError> {
        let capacity = inline_capacity(self.snapshot.version);
        if self.freelist_dirty || self.snapshot.inline_free.len() > capacity {
            self.relayout()?;
        }
        self.write_meta(pager)?;
        let ids: Vec<u32> = self.dirty.iter().copied().collect();
        for id in ids {
            let page = self
                .pages
                .get_mut(&id)
                .ok_or_else(|| DbError::Internal(format!("dirty page {id} is missing")))?;
            match page::page_type_of(page) {
                page::TYPE_HEAP => profile::note_heap_page(),
                page::TYPE_INDEX_LEAF | page::TYPE_INDEX_INTERNAL | page::TYPE_INDEX_CATALOG => {
                    profile::note_index_page()
                }
                _ => profile::note_other_page(),
            }
            {
                let _seal = profile::Timer::new(|profile| &mut profile.page_seal);
                page::seal(page);
            }
            // `page` is the only reference to this image. `seal` just stored
            // the checksum of these bytes. The structural checks below still
            // run. A test can force the old checksum between the two.
            if page::checksum_recheck_forced() {
                let _recheck = profile::Timer::new(|profile| &mut profile.page_recheck);
                page::recheck_checksum(page, id)?;
            }
            {
                let _verify = profile::Timer::new(|profile| &mut profile.page_verify);
                page::validate_fresh_seal(page, id)?;
            }
        }
        Ok(())
    }

    fn write_meta(&mut self, _pager: &mut Pager) -> Result<(), DbError> {
        let mut page = Page::new();
        page::write_meta(
            &mut page,
            page::Meta {
                version: self.snapshot.version,
                page_count: self.snapshot.page_count,
                catalog_root: self.snapshot.catalog_root,
                freelist_root: self.snapshot.freelist_root,
                nonce: self.snapshot.nonce,
                commit_id: self.snapshot.commit_id.checked_add(1).ok_or_else(|| {
                    DbError::Storage("database commit id space is exhausted".to_string())
                })?,
                next_table_id: self.snapshot.next_table_id,
                index_catalog_root: self.snapshot.index_catalog_root,
            },
            &self.snapshot.inline_free,
        )?;
        self.pages.insert(0, page);
        self.touch(0)?;
        self.snapshot.commit_id =
            self.snapshot.commit_id.checked_add(1).ok_or_else(|| {
                DbError::Storage("database commit id space is exhausted".to_string())
            })?;
        Ok(())
    }

    fn relayout(&mut self) -> Result<(), DbError> {
        let old_directories = self.snapshot.directory_pages.clone();
        let mut pool = self.snapshot.free_ids.clone();
        pool.extend(old_directories.iter().copied());
        pool.sort_unstable();
        pool.dedup();
        let capacity = inline_capacity(self.snapshot.version);
        let need = directories_needed(pool.len(), capacity);
        if need > pool.len() {
            return Err(DbError::Internal(
                "cannot reserve freelist directory pages".to_string(),
            ));
        }
        let directories: Vec<u32> = pool.split_off(pool.len() - need);
        let data = pool;
        let capacity = inline_capacity(self.snapshot.version);
        let inline_len = data.len().min(capacity);
        self.snapshot.inline_free = data[..inline_len].to_vec();
        let overflow = data[inline_len..].to_vec();
        let chunks: Vec<&[u32]> = overflow.chunks(FREE_DIRECTORY_CAPACITY).collect();
        if chunks.len() > directories.len() {
            return Err(DbError::Internal(
                "freelist directory count does not match the free-page list".to_string(),
            ));
        }
        for (index, directory_id) in directories.iter().copied().enumerate() {
            let next = directories.get(index + 1).copied().unwrap_or(0);
            let chunk = chunks.get(index).copied().unwrap_or(&[]);
            let mut page = Page::new();
            page::write_free_directory(&mut page, directory_id, next, chunk)?;
            self.pages.insert(directory_id, page);
            self.touch(directory_id)?;
        }
        for id in &data {
            if old_directories.contains(id) {
                let mut page = Page::new();
                page::write_free_data(&mut page, *id);
                self.pages.insert(*id, page);
                self.touch(*id)?;
            }
        }
        self.snapshot.free_ids = data;
        self.snapshot.directory_pages = directories;
        self.snapshot.freelist_root = self.snapshot.directory_pages.first().copied().unwrap_or(0);
        Ok(())
    }

    fn next_table_id(&mut self) -> Result<u32, DbError> {
        let max_existing = self
            .snapshot
            .tables
            .values()
            .map(|table| table.table_id)
            .max()
            .unwrap_or(0);
        let floor = max_existing
            .checked_add(1)
            .ok_or_else(|| DbError::Storage("table id space is exhausted".to_string()))?;
        let id = self.snapshot.next_table_id.max(floor);
        if id == 0 {
            return Err(DbError::Internal(
                "table id counter was not initialized".to_string(),
            ));
        }
        self.snapshot.next_table_id = id
            .checked_add(1)
            .ok_or_else(|| DbError::Storage("table id space is exhausted".to_string()))?;
        Ok(id)
    }

    fn touch(&mut self, id: u32) -> Result<(), DbError> {
        if self.dirty.contains(&id) {
            return Ok(());
        }
        let reserved = usize::from(id != 0 && !self.dirty.contains(&0));
        if self.dirty.len() + 1 + reserved > page::commit_frame_limit() {
            return Err(DbError::Storage(
                "statement changes more pages than one commit can record".to_string(),
            ));
        }
        self.dirty.insert(id);
        Ok(())
    }

    fn drop_absent_indexes(
        &mut self,
        pager: &mut Pager,
        desired: &[IndexImage],
    ) -> Result<(), DbError> {
        let names: HashSet<&str> = desired.iter().map(|index| index.name.as_str()).collect();
        let positions: Vec<usize> = self
            .snapshot
            .indexes
            .iter()
            .enumerate()
            .filter(|(_, index)| !names.contains(index.name.as_str()))
            .map(|(position, _)| position)
            .rev()
            .collect();
        for position in positions {
            self.drop_index_at(pager, position)?;
        }
        Ok(())
    }

    fn create_missing_indexes(
        &mut self,
        pager: &mut Pager,
        desired: &[IndexImage],
    ) -> Result<(), DbError> {
        let mut names = HashSet::new();
        for index in desired {
            if !names.insert(index.name.as_str()) {
                return Err(DbError::invalid(format!(
                    "index '{}' already exists",
                    index.name
                )));
            }
            if self
                .snapshot
                .indexes
                .iter()
                .any(|live| live.name == index.name)
            {
                continue;
            }
            self.create_index(pager, index)?;
        }
        Ok(())
    }

    fn create_index(&mut self, pager: &mut Pager, index: &IndexImage) -> Result<(), DbError> {
        if self.snapshot.version < page::FORMAT_VERSION_V3 {
            return Err(DbError::Storage(
                "database format version 2 requires an explicit migration before CREATE INDEX"
                    .to_string(),
            ));
        }
        let table = self
            .snapshot
            .tables
            .get(&index.table)
            .ok_or_else(|| DbError::TableNotFound(index.table.clone()))?;
        let catalog_page = table.catalog_page;
        let catalog_slot = table.catalog_slot;
        let table_id = table.table_id;
        self.ensure(pager, catalog_page)?;
        let bytes = page::cell(&self.pages[&catalog_page], catalog_slot)?.to_vec();
        let entry = record::decode_catalog(&bytes).map_err(|_| page::corrupt(catalog_page))?;
        let Some(position) = entry
            .columns
            .iter()
            .position(|column| column.name() == index.column)
        else {
            return Err(DbError::ColumnNotFound {
                table: index.table.clone(),
                column: index.column.clone(),
            });
        };
        if entry.columns[position].data_type() != DataType::Integer {
            return Err(DbError::unsupported(format!(
                "index column '{}' must be INTEGER",
                index.column
            )));
        }
        let ordinal = u16::try_from(position).map_err(|_| page::corrupt_file())?;
        let cell = record::encode_index(&IndexCatalog {
            name: index.name.clone(),
            table_id,
            ordinal,
            column: index.column.clone(),
            root: 0,
        })?;
        let (page_id, slot) = self.insert_index_catalog(pager, &cell)?;
        self.snapshot.indexes.push(LiveIndex {
            name: index.name.clone(),
            table_id,
            column_ordinal: ordinal,
            column_name: index.column.clone(),
            root: 0,
            catalog_page: page_id,
            catalog_slot: slot,
        });
        let index_pos = self.snapshot.indexes.len() - 1;
        let row_count = self.snapshot.tables[&index.table].links.len();
        for row_index in 0..row_count {
            let row_id = self.snapshot.tables[&index.table].row_ids[row_index];
            let link = self.snapshot.tables[&index.table].links[row_index];
            let values = self.row_values(pager, link)?;
            if let Some(key) = integer_at(&values, ordinal)? {
                self.mutate_index(pager, index_pos, IndexChange::Insert(key, row_id))?;
            }
        }
        Ok(())
    }

    fn drop_index_at(&mut self, pager: &mut Pager, position: usize) -> Result<(), DbError> {
        let index = self.snapshot.indexes[position].clone();
        let owned = {
            let mut nodes = EditNodes {
                editor: self,
                pager,
            };
            btree::owned_pages(&mut nodes, index.root)?
        };
        for page_id in owned {
            self.free_page(page_id)?;
        }
        self.delete_index_cell(pager, index.catalog_page, index.catalog_slot)?;
        self.snapshot.indexes.remove(position);
        Ok(())
    }

    fn maintain_indexes(
        &mut self,
        pager: &mut Pager,
        table_id: u32,
        row_id: u64,
        old: Option<&[Value]>,
        new: Option<&[Value]>,
    ) -> Result<(), DbError> {
        #[cfg(test)]
        let _timer = profile::Timer::new(|p| &mut p.update_indexes);
        let positions: Vec<usize> = self
            .snapshot
            .indexes
            .iter()
            .enumerate()
            .filter(|(_, index)| index.table_id == table_id)
            .map(|(position, _)| position)
            .collect();
        for position in positions {
            let ordinal = self.snapshot.indexes[position].column_ordinal;
            let old_key = old
                .map(|values| integer_at(values, ordinal))
                .transpose()?
                .flatten();
            let new_key = new
                .map(|values| integer_at(values, ordinal))
                .transpose()?
                .flatten();
            if old_key == new_key {
                continue;
            }
            profile::note_index_updated();
            if let Some(key) = old_key {
                self.mutate_index(pager, position, IndexChange::Delete(key, row_id))?;
            }
            if let Some(key) = new_key {
                self.mutate_index(pager, position, IndexChange::Insert(key, row_id))?;
            }
        }
        Ok(())
    }

    fn mutate_index(
        &mut self,
        pager: &mut Pager,
        position: usize,
        change: IndexChange,
    ) -> Result<(), DbError> {
        let root = self.snapshot.indexes[position].root;
        let new_root = {
            let mut nodes = EditNodes {
                editor: self,
                pager,
            };
            match change {
                IndexChange::Insert(key, row_id) => {
                    #[cfg(test)]
                    let _timer = profile::Timer::new(|p| &mut p.mutation_insert);
                    #[cfg(test)]
                    profile::note_index_mutation(true);
                    btree::insert(&mut nodes, root, key, row_id, btree::production())?
                }
                IndexChange::Delete(key, row_id) => {
                    #[cfg(test)]
                    let _timer = profile::Timer::new(|p| &mut p.mutation_delete);
                    #[cfg(test)]
                    profile::note_index_mutation(false);
                    btree::delete(&mut nodes, root, key, row_id, btree::production())?
                }
            }
        };
        if new_root != root {
            self.snapshot.indexes[position].root = new_root;
            self.rewrite_index_cell(pager, position)?;
        }
        Ok(())
    }

    fn rewrite_index_cell(&mut self, pager: &mut Pager, position: usize) -> Result<(), DbError> {
        #[cfg(test)]
        let _timer = profile::Timer::new(|p| &mut p.mutation_catalog);
        let index = self.snapshot.indexes[position].clone();
        let bytes = record::encode_index(&IndexCatalog {
            name: index.name,
            table_id: index.table_id,
            ordinal: index.column_ordinal,
            column: index.column_name,
            root: index.root,
        })?;
        self.ensure(pager, index.catalog_page)?;
        page::overwrite_cell(
            self.pages
                .get_mut(&index.catalog_page)
                .expect("index catalog"),
            index.catalog_slot,
            &bytes,
        )?;
        self.touch(index.catalog_page)?;
        Ok(())
    }

    fn row_values(&mut self, pager: &mut Pager, link: Link) -> Result<Vec<Value>, DbError> {
        self.ensure(pager, link.page)?;
        let bytes = page::cell(&self.pages[&link.page], link.slot)?.to_vec();
        Ok(record::decode_record(&bytes)
            .map_err(|_| page::corrupt(link.page))?
            .values)
    }

    fn insert_index_catalog(
        &mut self,
        pager: &mut Pager,
        bytes: &[u8],
    ) -> Result<(u32, u16), DbError> {
        if self.snapshot.index_catalog_root == 0 {
            let page_id = self.alloc_page()?;
            if page_id < self.base_count {
                self.ensure(pager, page_id)?;
            }
            let mut page = Page::new();
            page::init_slotted(&mut page, page::TYPE_INDEX_CATALOG, page_id);
            let slot = page::insert_cell(&mut page, bytes).map_err(|_| {
                DbError::Storage(format!(
                    "index definition exceeds the maximum record size of {} bytes",
                    page::MAX_RECORD_LEN
                ))
            })?;
            self.pages.insert(page_id, page);
            self.touch(page_id)?;
            self.snapshot.index_catalog_root = page_id;
            self.snapshot.index_catalog_tail = page_id;
            return Ok((page_id, slot));
        }
        let tail = self.snapshot.index_catalog_tail;
        self.ensure(pager, tail)?;
        match page::insert_cell(self.pages.get_mut(&tail).expect("index catalog"), bytes) {
            Ok(slot) => {
                self.touch(tail)?;
                Ok((tail, slot))
            }
            Err(page::InsertError::Full) => {
                let page_id = self.alloc_page()?;
                let mut page = Page::new();
                page::init_slotted(&mut page, page::TYPE_INDEX_CATALOG, page_id);
                let slot = page::insert_cell(&mut page, bytes).map_err(|_| {
                    DbError::Storage(format!(
                        "index definition exceeds the maximum record size of {} bytes",
                        page::MAX_RECORD_LEN
                    ))
                })?;
                self.pages.insert(page_id, page);
                self.touch(page_id)?;
                self.ensure(pager, tail)?;
                page::set_next_page(self.pages.get_mut(&tail).expect("index catalog"), page_id);
                self.touch(tail)?;
                self.snapshot.index_catalog_tail = page_id;
                Ok((page_id, slot))
            }
            Err(page::InsertError::TooBig) => Err(DbError::Storage(format!(
                "index definition exceeds the maximum record size of {} bytes",
                page::MAX_RECORD_LEN
            ))),
        }
    }

    fn delete_index_cell(
        &mut self,
        pager: &mut Pager,
        page_id: u32,
        slot: u16,
    ) -> Result<(), DbError> {
        self.delete_cell(
            pager,
            Link {
                page: page_id,
                slot,
            },
        )?;
        self.ensure(pager, page_id)?;
        if page::live_slots(&self.pages[&page_id])?.is_empty() {
            self.unlink_index_page(pager, page_id)?;
            self.free_page(page_id)?;
        }
        Ok(())
    }

    fn unlink_index_page(&mut self, pager: &mut Pager, page_id: u32) -> Result<(), DbError> {
        self.ensure(pager, page_id)?;
        let next = page::next_page_of(&self.pages[&page_id]);
        if self.snapshot.index_catalog_root == page_id {
            self.snapshot.index_catalog_root = next;
            if self.snapshot.index_catalog_tail == page_id {
                self.snapshot.index_catalog_tail = next;
            }
            return Ok(());
        }
        let mut previous = 0;
        let mut current = self.snapshot.index_catalog_root;
        while current != 0 {
            self.ensure(pager, current)?;
            let following = page::next_page_of(&self.pages[&current]);
            if current == page_id {
                self.ensure(pager, previous)?;
                page::set_next_page(self.pages.get_mut(&previous).expect("index catalog"), next);
                self.touch(previous)?;
                if self.snapshot.index_catalog_tail == page_id {
                    self.snapshot.index_catalog_tail = previous;
                }
                return Ok(());
            }
            previous = current;
            current = following;
        }
        Err(page::corrupt_file())
    }
}

enum IndexChange {
    Insert(i64, u64),
    Delete(i64, u64),
}

struct EditNodes<'a> {
    editor: &'a mut Editor,
    pager: &'a mut Pager,
}

impl Nodes for EditNodes<'_> {
    fn read_node(&mut self, id: u32) -> Result<Page, DbError> {
        self.editor.ensure(self.pager, id)?;
        self.editor
            .pages
            .get(&id)
            .cloned()
            .ok_or_else(|| page::corrupt(id))
    }

    fn write_node(&mut self, id: u32, page: Page) -> Result<(), DbError> {
        self.editor.touch(id)?;
        self.editor.pages.insert(id, page);
        Ok(())
    }

    fn alloc_node(&mut self) -> Result<u32, DbError> {
        let id = self.editor.alloc_page()?;
        if id < self.editor.base_count {
            self.editor.ensure(self.pager, id)?;
        }
        Ok(id)
    }

    fn free_node(&mut self, id: u32) -> Result<(), DbError> {
        self.editor.free_page(id)
    }
}

fn index_field_at(fields: &[record::IndexField], ordinal: u16) -> Result<Option<i64>, DbError> {
    match fields.get(usize::from(ordinal)) {
        Some(record::IndexField::Null) => Ok(None),
        Some(record::IndexField::Integer(key)) => Ok(Some(*key)),
        Some(record::IndexField::Other) => Err(DbError::Internal(
            "indexed value is not an integer".to_string(),
        )),
        None => Err(DbError::Internal(
            "indexed column is missing from the row".to_string(),
        )),
    }
}

fn integer_at(values: &[Value], ordinal: u16) -> Result<Option<i64>, DbError> {
    let Some(value) = values.get(usize::from(ordinal)) else {
        return Err(DbError::Internal(
            "indexed column is missing from the row".to_string(),
        ));
    };
    match value {
        Value::Null => Ok(None),
        Value::Integer(key) => Ok(Some(*key)),
        _ => Err(DbError::Internal(
            "indexed value is not an integer".to_string(),
        )),
    }
}

fn inline_capacity(version: u32) -> usize {
    if version >= page::FORMAT_VERSION_V3 {
        page::META_FREE_CAPACITY_V3
    } else {
        page::META_FREE_CAPACITY
    }
}

fn directories_needed(unused: usize, capacity: usize) -> usize {
    if unused <= capacity {
        0
    } else {
        (unused - capacity).div_ceil(FREE_DIRECTORY_CAPACITY + 1)
    }
}

#[cfg(test)]
thread_local! {
    static FORCE_PER_ROW_UNLINK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Unlinks one stored index at a time.
///
/// The default path removes the same slots in one pass. This guard keeps the
/// Milestone 29 loop so a test can compare the pages.
#[cfg(test)]
pub(crate) struct ForcePerRowUnlink;

#[cfg(test)]
impl ForcePerRowUnlink {
    pub(crate) fn new() -> Self {
        FORCE_PER_ROW_UNLINK.with(|flag| flag.set(true));
        Self
    }
}

#[cfg(test)]
impl Drop for ForcePerRowUnlink {
    fn drop(&mut self) {
        FORCE_PER_ROW_UNLINK.with(|flag| flag.set(false));
    }
}

fn per_row_unlink() -> bool {
    #[cfg(test)]
    {
        FORCE_PER_ROW_UNLINK.with(|flag| flag.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

#[cfg(test)]
thread_local! {
    static FORCE_DOOMED_PATCHES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    static OWNED_DELETE_ROWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) struct OwnedDeleteRows(bool);

#[cfg(test)]
impl OwnedDeleteRows {
    pub(crate) fn new() -> Self {
        Self(OWNED_DELETE_ROWS.with(|flag| flag.replace(true)))
    }
}

#[cfg(test)]
impl Drop for OwnedDeleteRows {
    fn drop(&mut self) {
        OWNED_DELETE_ROWS.with(|flag| flag.set(self.0));
    }
}

#[cfg(test)]
thread_local! {
    static REPEAT_LINKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) struct RepeatLinks(bool);

#[cfg(test)]
impl RepeatLinks {
    pub(crate) fn new() -> Self {
        Self(REPEAT_LINKS.with(|flag| flag.replace(true)))
    }
}

#[cfg(test)]
impl Drop for RepeatLinks {
    fn drop(&mut self) {
        REPEAT_LINKS.with(|flag| flag.set(self.0));
    }
}

#[cfg(test)]
thread_local! {
    static OWNED_LINKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) struct OwnedLinks(bool);

#[cfg(test)]
impl OwnedLinks {
    pub(crate) fn new() -> Self {
        Self(OWNED_LINKS.with(|flag| flag.replace(true)))
    }
}

#[cfg(test)]
impl Drop for OwnedLinks {
    fn drop(&mut self) {
        OWNED_LINKS.with(|flag| flag.set(self.0));
    }
}

#[cfg(test)]
thread_local! {
    static RESCAN_HEAP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) struct RescanHeap(bool);

#[cfg(test)]
impl RescanHeap {
    pub(crate) fn new() -> Self {
        Self(RESCAN_HEAP.with(|flag| flag.replace(true)))
    }
}

#[cfg(test)]
impl Drop for RescanHeap {
    fn drop(&mut self) {
        RESCAN_HEAP.with(|flag| flag.set(self.0));
    }
}

/// Patch every deleted neighbor, including a page that this batch frees.
///
/// The default batch skips those patches. The free-page image replaces them.
/// This guard is the Milestone 42 comparison.
#[cfg(test)]
pub(crate) struct ForceDoomedHeapPatches;

#[cfg(test)]
impl ForceDoomedHeapPatches {
    pub(crate) fn new() -> Self {
        FORCE_DOOMED_PATCHES.with(|flag| flag.set(true));
        Self
    }
}

#[cfg(test)]
impl Drop for ForceDoomedHeapPatches {
    fn drop(&mut self) {
        FORCE_DOOMED_PATCHES.with(|flag| flag.set(false));
    }
}

fn patch_doomed_pages() -> bool {
    #[cfg(test)]
    {
        FORCE_DOOMED_PATCHES.with(|flag| flag.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

#[cfg(test)]
thread_local! {
    static REPEAT_UPDATE_DECODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Restore the M43 comparison, old-value decode, and link decode.
#[cfg(test)]
pub(crate) struct ForceRepeatedUpdateDecode(bool);

#[cfg(test)]
impl ForceRepeatedUpdateDecode {
    pub(crate) fn new() -> Self {
        Self(REPEAT_UPDATE_DECODE.with(|flag| flag.replace(true)))
    }
}

#[cfg(test)]
impl Drop for ForceRepeatedUpdateDecode {
    fn drop(&mut self) {
        REPEAT_UPDATE_DECODE.with(|flag| flag.set(self.0));
    }
}

fn repeat_update_decode() -> bool {
    #[cfg(test)]
    {
        REPEAT_UPDATE_DECODE.with(|flag| flag.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

/// Stored indexes of `deleted`, highest first.
///
/// Checking finishes before any unlink. The indexes are unique and sorted so
/// the per-row loop can remove them from the high end without disturbing an
/// earlier index. The batched path uses the same indexes and does not shift
/// the vector once per row.
fn deleted_positions(
    live: &LiveTable,
    table: &str,
    deleted: &[u64],
) -> Result<Vec<usize>, DbError> {
    let positions = RowPositions::new(&live.row_ids, table)?;
    let mut seen = HashSet::with_capacity(deleted.len());
    let mut indexes = Vec::with_capacity(deleted.len());
    for row_id in deleted {
        if *row_id == 0 || *row_id >= live.next_row_id {
            return Err(DbError::Internal(format!(
                "deleted row {row_id} is outside the counter for table '{table}'"
            )));
        }
        if !seen.insert(*row_id) {
            return Err(DbError::Internal(format!(
                "delete lists row {row_id} twice in '{table}'"
            )));
        }
        let Some(index) = positions.find(&live.row_ids, *row_id) else {
            return Err(DbError::Internal(format!(
                "deleted row {row_id} is not stored in '{table}'"
            )));
        };
        indexes.push(index);
    }
    indexes.sort_unstable_by(|left, right| right.cmp(left));
    Ok(indexes)
}

fn is_subsequence(needle: &[u64], haystack: &[u64]) -> bool {
    let mut hay = haystack.iter();
    needle.iter().all(|id| hay.any(|candidate| candidate == id))
}

// Open validates uniqueness and sorts this list; relayout sorts and deduplicates
// it, and allocation only pops its largest id. Preserve that invariant without
// re-sorting the entire vector for every page released by a bulk operation.
fn insert_free_id(ids: &mut Vec<u32>, id: u32) {
    if let Err(at) = ids.binary_search(&id) {
        ids.insert(at, id);
    }
}

#[cfg(test)]
thread_local! {
    static FORCE_FREE_LIST_SORT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) struct ForceFreeListSort(bool);

#[cfg(test)]
impl ForceFreeListSort {
    pub(crate) fn new() -> Self {
        Self(FORCE_FREE_LIST_SORT.with(|flag| flag.replace(true)))
    }
}

#[cfg(test)]
impl Drop for ForceFreeListSort {
    fn drop(&mut self) {
        FORCE_FREE_LIST_SORT.with(|flag| flag.set(self.0));
    }
}

fn sort_free_list_forced() -> bool {
    #[cfg(test)]
    {
        FORCE_FREE_LIST_SORT.with(|flag| flag.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

#[cfg(test)]
mod free_list_tests {
    use super::insert_free_id;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    proptest! {
        #[test]
        fn free_and_reallocate_match_ordered_set(
            ops in prop::collection::vec((any::<bool>(), 1u32..9000), 0..1000)
        ) {
            let mut ids = Vec::new();
            let mut expected = BTreeSet::new();
            for (release, id) in ops {
                if release {
                    insert_free_id(&mut ids, id);
                    expected.insert(id);
                } else {
                    prop_assert_eq!(ids.pop(), expected.pop_last());
                }
                prop_assert_eq!(&ids, &expected.iter().copied().collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn descending_duplicate_releases_preserve_reuse_order() {
        let mut ids = Vec::new();
        for id in (1..=8192).rev() {
            insert_free_id(&mut ids, id);
        }
        for id in 1..=8192 {
            insert_free_id(&mut ids, id);
        }
        for id in (1..=8192).rev() {
            assert_eq!(ids.pop(), Some(id));
        }
        assert!(ids.is_empty());
    }
}

/// Lookup for a row-id vector that stays unchanged while this plan is used.
/// Strict ordering proves uniqueness without a hash allocation. Unordered
/// vectors retain the original map and its first-duplicate error. No stored
/// row ids are sorted or renumbered here.
enum RowPositions {
    Ordered,
    Mapped(HashMap<u64, usize>),
}

impl RowPositions {
    fn new(ids: &[u64], table: &str) -> Result<Self, DbError> {
        if !row_map_forced() && ids.windows(2).all(|pair| pair[0] < pair[1]) {
            return Ok(Self::Ordered);
        }
        let mut positions = HashMap::with_capacity(ids.len());
        for (index, row_id) in ids.iter().copied().enumerate() {
            if positions.insert(row_id, index).is_some() {
                return Err(DbError::Internal(format!(
                    "stored table '{table}' repeats row {row_id}"
                )));
            }
        }
        Ok(Self::Mapped(positions))
    }

    fn find(&self, ids: &[u64], id: u64) -> Option<usize> {
        match self {
            Self::Ordered => ids.binary_search(&id).ok(),
            Self::Mapped(positions) => positions.get(&id).copied(),
        }
    }
}

#[cfg(test)]
thread_local! {
    static FORCE_ROW_MAP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(test)]
pub(crate) struct ForceRowMap(bool);
#[cfg(test)]
impl ForceRowMap {
    pub(crate) fn new() -> Self {
        Self(FORCE_ROW_MAP.with(|flag| flag.replace(true)))
    }
}
#[cfg(test)]
impl Drop for ForceRowMap {
    fn drop(&mut self) {
        FORCE_ROW_MAP.with(|flag| flag.set(self.0));
    }
}
fn row_map_forced() -> bool {
    #[cfg(test)]
    {
        FORCE_ROW_MAP.with(|flag| flag.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

#[cfg(test)]
mod row_position_tests {
    use super::*;
    use proptest::prelude::*;

    // A linear reference checks positions and the first repeated stored id.
    fn check(ids: &[u64]) {
        let duplicate = ids
            .iter()
            .enumerate()
            .find(|(at, id)| ids[..*at].contains(id))
            .map(|(_, id)| *id);
        for mapped in [false, true] {
            let _guard = mapped.then(ForceRowMap::new);
            let lookup = RowPositions::new(ids, "users");
            if let Some(id) = duplicate {
                assert_eq!(
                    lookup.err().unwrap().to_string(),
                    DbError::Internal(format!("stored table 'users' repeats row {id}")).to_string()
                );
            } else {
                let lookup = lookup.unwrap();
                for id in (0..=90).chain([u64::MAX - 1, u64::MAX]) {
                    assert_eq!(
                        lookup.find(ids, id),
                        ids.iter().position(|stored| *stored == id)
                    );
                }
            }
        }
    }

    proptest! {
        #[test]
        fn ordered_and_unordered_positions_match_linear_reference(mut ids in prop::collection::vec(0u64..90, 0..200)) {
            check(&ids);
            ids.sort_unstable();
            ids.dedup();
            check(&ids);
        }
    }

    #[test]
    fn ordering_is_checked_and_extreme_ids_are_preserved() {
        for ids in [
            vec![],
            vec![0],
            vec![1, 3, u64::MAX],
            vec![u64::MAX, 0, 3],
            vec![7, 2, 7, 2],
        ] {
            check(&ids);
        }
        assert!(matches!(
            RowPositions::new(&[1, 3, 7], "users").unwrap(),
            RowPositions::Ordered
        ));
        assert!(matches!(
            RowPositions::new(&[7, 1, 3], "users").unwrap(),
            RowPositions::Mapped(_)
        ));
    }

    #[test]
    fn projected_index_keys_match_owned_values_and_errors() {
        let row = [
            Value::Null,
            Value::Text("unindexed".into()),
            Value::Integer(i64::MIN),
            Value::Boolean(true),
            Value::Integer(i64::MAX),
        ];
        let bytes = record::encode_record_parts(1, NULL_LINK, NULL_LINK, &row).unwrap();
        let mut fields = Vec::new();
        record::decode_index_fields(&bytes, &mut fields).unwrap();
        for ordinal in [4, 2, 0, 1, 3, 5, u16::MAX] {
            assert_eq!(
                index_field_at(&fields, ordinal).map_err(|e| e.to_string()),
                integer_at(&row, ordinal).map_err(|e| e.to_string())
            );
        }
    }

    #[test]
    fn deletion_validation_keeps_error_order_and_original_positions() {
        for (ids, request, expected) in [
            (vec![1, 3, 7], vec![7, 1], Ok(vec![2, 0])),
            (vec![7, 1, 3], vec![7, 1], Ok(vec![1, 0])),
            (
                vec![1, 3, 1],
                vec![0],
                Err("stored table 'users' repeats row 1"),
            ),
            (
                vec![1, 3, 7],
                vec![3, 3],
                Err("delete lists row 3 twice in 'users'"),
            ),
            (
                vec![1, 3, 7],
                vec![9, 9],
                Err("deleted row 9 is not stored in 'users'"),
            ),
            (
                vec![1, 3, 7],
                vec![0],
                Err("deleted row 0 is outside the counter for table 'users'"),
            ),
            (
                vec![1, 3, 7],
                vec![10],
                Err("deleted row 10 is outside the counter for table 'users'"),
            ),
            (
                vec![],
                vec![1],
                Err("deleted row 1 is not stored in 'users'"),
            ),
        ] {
            let live = LiveTable {
                table_id: 1,
                catalog_page: 1,
                catalog_slot: 0,
                head: NULL_LINK,
                tail: NULL_LINK,
                next_row_id: 10,
                links: vec![],
                row_ids: ids,
            };
            for mapped in [false, true] {
                let _guard = mapped.then(ForceRowMap::new);
                let actual = deleted_positions(&live, "users", &request);
                match &expected {
                    Ok(positions) => assert_eq!(&actual.unwrap(), positions),
                    Err(message) => assert_eq!(
                        actual.unwrap_err().to_string(),
                        DbError::Internal((*message).to_string()).to_string()
                    ),
                }
            }
        }
    }
}
