//! Catalog, heap images, and incremental commits.
//!
//! A statement edits only the pages it changes. Those pages are written to a
//! redo log and synced before the database file is modified. The log is
//! cleared only after the database file itself has been synced.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use crate::error::DbError;
use crate::schema::{Column, Schema};
use crate::storage::btree::{self, Nodes};
use crate::storage::edit::{Editor, LiveIndex, LiveTable, Prepared, Snapshot};
use crate::storage::page::{self, InsertError, PAGE_SIZE, Page};
use crate::storage::pager::{Image, Pager};
use crate::storage::profile;
use crate::storage::record::{
    self, CatalogEntry, Link, NULL_LINK, StoredRecord, ensure_record_fits,
};
use crate::storage::wal::{self, Inject, StepError};
use crate::value::{DataType, Value};

const FREE_DIRECTORY_CAPACITY: usize = (PAGE_SIZE - 28) / 4;

/// One integer index the editor should keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IndexImage {
    pub name: String,
    pub table: String,
    pub column: String,
}

/// Borrowed rows of one table.
///
/// `DELETE` publish uses this so a no-match can compare stored records without
/// cloning the values into a [`TableImage`]. A real delete does not include
/// the table it is unlinking: those survivors are not value-compared.
pub(crate) struct MemoryRows<'a> {
    pub name: &'a str,
    pub rows: &'a [Vec<Value>],
}

/// One table, in the order its rows should be stored.
#[derive(Clone, Debug)]
pub(crate) struct TableImage {
    pub name: String,
    pub columns: Vec<Column>,
    /// Zero asks a full rewrite to assign `index + 1`. A loaded table keeps
    /// the id stored in its catalog cell.
    pub table_id: u32,
    pub next_row_id: u64,
    pub rows: Vec<(u64, Vec<Value>)>,
}

/// Read-only publish input. Rows stay owned by the caller for the synchronous
/// validation/edit call; Prepared contains no references to this view.
#[derive(Clone, Copy)]
pub(crate) struct TableView<'a> {
    pub name: &'a str,
    pub columns: &'a [Column],
    pub next_row_id: u64,
    pub rows: ViewRows<'a>,
}

#[derive(Clone, Copy)]
pub(crate) enum ViewRows<'a> {
    Image(&'a [(u64, Vec<Value>)]),
    Memory {
        ids: &'a [u64],
        values: &'a [Vec<Value>],
    },
}
impl ViewRows<'_> {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Image(rows) => rows.len(),
            Self::Memory { values, .. } => values.len(),
        }
    }
    fn strictly_ordered(&self) -> bool {
        match self {
            Self::Image(rows) => rows.windows(2).all(|pair| pair[0].0 < pair[1].0),
            Self::Memory { ids, .. } => ids.windows(2).all(|pair| pair[0] < pair[1]),
        }
    }
    fn aligned(&self) -> bool {
        match self {
            Self::Image(_) => true,
            Self::Memory { ids, values } => ids.len() == values.len(),
        }
    }
    pub(crate) fn iter(&self) -> impl ExactSizeIterator<Item = (u64, &[Value])> {
        (0..self.len()).map(|i| match self {
            Self::Image(rows) => (rows[i].0, rows[i].1.as_slice()),
            Self::Memory { ids, values } => (ids[i], values[i].as_slice()),
        })
    }
}
impl TableImage {
    fn view(&self) -> TableView<'_> {
        TableView {
            name: &self.name,
            columns: &self.columns,
            next_row_id: self.next_row_id,
            rows: ViewRows::Image(&self.rows),
        }
    }
}

pub(crate) struct Store {
    pager: Pager,
    state: Snapshot,
    fence: Option<DbError>,
    inject: Option<Inject>,
    #[cfg(test)]
    profile_checkpoint: bool,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Store")
            .field("path", &self.pager.path())
            .finish()
    }
}

impl Store {
    pub(crate) fn open(path: &Path) -> Result<(Self, Vec<TableImage>), DbError> {
        let mut pager = Pager::open(path)?;
        let (images, state) = load(&mut pager, true)?;
        Ok((
            Self {
                pager,
                state,
                fence: None,
                inject: None,
                #[cfg(test)]
                profile_checkpoint: false,
            },
            images,
        ))
    }

    /// Replace a version 1 file with version 2, or a version 2 file with version 3.
    ///
    /// The source version selects the target. A version 3 file is left unchanged
    /// and this returns an error. Migration copies the bytes through a temporary
    /// file and renames it only after the new image is checked.
    pub(crate) fn migrate(path: &Path) -> Result<(), DbError> {
        if !path.exists() {
            return Err(DbError::Storage(format!(
                "database file '{}' is not format version 1",
                path.display()
            )));
        }
        refuse_migration_wal(path)?;
        let version = file_version(path)?;
        match version {
            page::FORMAT_VERSION_V1 => migrate_v1(path),
            page::FORMAT_VERSION => migrate_v2(path),
            page::FORMAT_VERSION_V3 => Err(DbError::Storage(
                "database file is already format version 3".to_string(),
            )),
            other => Err(DbError::Storage(format!(
                "unsupported database format version {other}"
            ))),
        }
    }

    pub(crate) fn fenced(&self) -> Option<DbError> {
        self.fence.clone()
    }

    /// Remember an outcome that must not be treated as a confirmed rollback.
    ///
    /// The first fence wins. A later undo failure does not replace a commit
    /// fence, and a commit fence is not cleared by rollback.
    pub(crate) fn fence_with(&mut self, error: DbError) {
        if self.fence.is_none() {
            self.fence = Some(error);
        }
    }

    pub(crate) fn format_version(&self) -> u32 {
        self.state.version
    }

    pub(crate) fn path(&self) -> &Path {
        self.pager.path()
    }

    pub(crate) fn indexes(&self) -> Vec<IndexImage> {
        self.state
            .indexes
            .iter()
            .filter_map(|index| {
                let table = self
                    .state
                    .tables
                    .iter()
                    .find(|(_, table)| table.table_id == index.table_id)?
                    .0
                    .clone();
                Some(IndexImage {
                    name: index.name.clone(),
                    table,
                    column: index.column_name.clone(),
                })
            })
            .collect()
    }

    pub(crate) fn index_root(&self, name: &str) -> Result<u32, DbError> {
        self.state
            .indexes
            .iter()
            .find(|index| index.name == name)
            .map(|index| index.root)
            .ok_or_else(|| DbError::Storage("database file is corrupt".to_string()))
    }

    /// Height and reachable page count of one index. Height 0 is an empty tree.
    #[cfg(test)]
    pub(crate) fn index_shape(&mut self, name: &str) -> Result<(u32, usize), DbError> {
        let root = self.index_root(name)?;
        let mut nodes = PagerNodes {
            pager: &mut self.pager,
        };
        let height = btree::height(&mut nodes, root)?;
        let pages = btree::owned_pages(&mut nodes, root)?.len();
        Ok((height, pages))
    }

    pub(crate) fn read_index_equal(
        &mut self,
        root: u32,
        key: i64,
    ) -> Result<Vec<(i64, u64)>, DbError> {
        if root == 0 {
            return Ok(Vec::new());
        }
        let mut nodes = PagerNodes {
            pager: &mut self.pager,
        };
        let ids = btree::find_equal(&mut nodes, root, key)?;
        Ok(ids.into_iter().map(|id| (key, id)).collect())
    }

    pub(crate) fn index_key_span(&mut self, name: &str) -> Result<Option<(i64, i64)>, DbError> {
        let root = self.index_root(name)?;
        if root == 0 {
            return Ok(None);
        }
        let mut nodes = PagerNodes {
            pager: &mut self.pager,
        };
        btree::stored_key_span(&mut nodes, root)
    }

    pub(crate) fn read_index_range(
        &mut self,
        root: u32,
        low: Option<i64>,
        high: Option<i64>,
    ) -> Result<Vec<(i64, u64)>, DbError> {
        if root == 0 {
            return Ok(Vec::new());
        }
        let mut nodes = PagerNodes {
            pager: &mut self.pager,
        };
        btree::find_range(&mut nodes, root, low, high)
    }

    #[cfg(test)]
    pub(crate) fn set_inject(&mut self, inject: Inject) {
        self.inject = Some(inject);
    }

    #[cfg(test)]
    pub(crate) fn patch_root_leaf_entry(
        &mut self,
        name: &str,
        slot: usize,
        key: Option<i64>,
        row_id: Option<u64>,
    ) -> Result<(), DbError> {
        let root = self.index_root(name)?;
        let page = self.pager.cached_page_mut(root)?;
        btree::patch_leaf_entry(page, slot, key, row_id)
    }

    #[cfg(test)]
    pub(crate) fn drop_root_leaf_entry(&mut self, name: &str, slot: usize) -> Result<(), DbError> {
        let root = self.index_root(name)?;
        let page = self.pager.cached_page_mut(root)?;
        btree::drop_leaf_entry(page, slot)
    }

    #[cfg(test)]
    pub(crate) fn zero_leftmost_leaf_right(&mut self, name: &str) -> Result<(), DbError> {
        let root = self.index_root(name)?;
        let leaf_id = {
            let mut nodes = PagerNodes {
                pager: &mut self.pager,
            };
            btree::leftmost_leaf_id(&mut nodes, root)?
        };
        let page = self.pager.cached_page_mut(leaf_id)?;
        crate::storage::page::set_next_page(page, 0);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn clear_page_cache(&mut self) {
        self.pager.clear_cache_for_test();
    }

    #[cfg(test)]
    pub(crate) fn corrupt_index_root_type(&mut self, name: &str) -> Result<(), DbError> {
        let root = self.index_root(name)?;
        if root == 0 {
            return Err(DbError::Storage("database file is corrupt".to_string()));
        }
        self.pager.corrupt_cached_type(root)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn publish(&mut self, tables: &[TableImage]) -> Result<(), StepError> {
        self.publish_indexes(tables, &[])
    }

    pub(crate) fn publish_indexes(
        &mut self,
        tables: &[TableImage],
        indexes: &[IndexImage],
    ) -> Result<(), StepError> {
        if let Some(error) = &self.fence {
            return Err(StepError::AfterCommit(error.clone()));
        }
        let mut ordered = {
            let _order = profile::Timer::new(|p| &mut p.publish_order);
            let mut ordered: Vec<&TableImage> = tables.iter().collect();
            ordered.sort_by(|left, right| left.name.cmp(&right.name));
            ordered
        };
        validate(&ordered).map_err(StepError::BeforeCommit)?;
        let prepare = profile::start();
        // The editor reads these images synchronously and retains no references
        // in Prepared. Validation and table ordering already happened above.
        // Keep the former deep copy only for differential tests.
        let owned;
        if copy_publish_images_forced() {
            owned = ordered
                .iter()
                .map(|image| (**image).clone())
                .collect::<Vec<_>>();
            ordered = owned.iter().collect();
        }
        profile::add_prepare(prepare);
        let views: Vec<_> = ordered.iter().map(|table| table.view()).collect();
        self.apply_views(&views, indexes)
    }

    pub(crate) fn publish_views(
        &mut self,
        tables: &mut [TableView<'_>],
        indexes: &[IndexImage],
    ) -> Result<(), StepError> {
        if let Some(error) = &self.fence {
            return Err(StepError::AfterCommit(error.clone()));
        }
        {
            let _order = profile::Timer::new(|p| &mut p.publish_order);
            tables.sort_by(|left, right| left.name.cmp(right.name));
        }
        validate_views(tables).map_err(StepError::BeforeCommit)?;
        self.apply_views(tables, indexes)
    }

    fn apply_views(
        &mut self,
        tables: &[TableView<'_>],
        indexes: &[IndexImage],
    ) -> Result<(), StepError> {
        let base_commit = self.state.commit_id;
        let nonce = self.state.nonce;
        let apply_mark = profile::start();
        let snapshot = {
            let _clone = profile::Timer::new(|p| &mut p.snapshot_clone);
            self.state.clone()
        };
        let prepared = Editor::new(snapshot)
            .apply(&mut self.pager, tables, indexes)
            .map_err(StepError::BeforeCommit)?;
        profile::add_apply(apply_mark);
        self.commit_prepared(prepared, nonce, base_commit)
    }

    /// True when `table` still has the row ids and counter stored on disk.
    pub(crate) fn matches_row_identity(
        &self,
        table: &str,
        row_ids: &[u64],
        next_row_id: u64,
    ) -> bool {
        self.state.tables.get(table).is_some_and(|live| {
            live.next_row_id == next_row_id && live.row_ids.as_slice() == row_ids
        })
    }

    /// Publish one table's changed rows through the existing page-image commit.
    ///
    /// Unlisted rows are not read. Index pages change only when a key changes.
    /// The WAL record type is unchanged: the commit is the dirty page images.
    pub(crate) fn publish_row_changes(
        &mut self,
        table: &str,
        changes: &[(u64, Vec<Value>)],
    ) -> Result<(), StepError> {
        if let Some(error) = &self.fence {
            return Err(StepError::AfterCommit(error.clone()));
        }
        let base_commit = self.state.commit_id;
        let nonce = self.state.nonce;
        let apply_mark = profile::start();
        let snapshot = {
            #[cfg(test)]
            let _timer = profile::Timer::new(|p| &mut p.snapshot_clone);
            self.state.clone()
        };
        let prepared = Editor::new(snapshot)
            .rewrite_changes(&mut self.pager, table, changes)
            .map_err(StepError::BeforeCommit)?;
        profile::add_apply(apply_mark);
        self.commit_prepared(prepared, nonce, base_commit)
    }

    /// Row ids stored for `table`, in insertion order.
    pub(crate) fn stored_row_ids(&self, table: &str) -> Option<&[u64]> {
        self.state
            .tables
            .get(table)
            .map(|live| live.row_ids.as_slice())
    }

    /// Row-id counter stored for `table`.
    pub(crate) fn stored_next_row_id(&self, table: &str) -> Option<u64> {
        self.state.tables.get(table).map(|live| live.next_row_id)
    }

    /// Unlink `deleted` row ids and compare `scans` without a table image.
    ///
    /// `deleted` is the original id set, not a position in the compacted
    /// vector. The editor removes those stored rows from the high index down
    /// and drops their index postings. `next_row_id` is not changed. An empty
    /// set writes a log only when a scanned row differs from memory. The page
    /// format and the WAL record are the ones `publish_indexes` already uses.
    pub(crate) fn publish_deletes(
        &mut self,
        table: &str,
        deleted: &[u64],
        scans: &[MemoryRows<'_>],
        indexes: &[IndexImage],
    ) -> Result<(), StepError> {
        if let Some(error) = &self.fence {
            return Err(StepError::AfterCommit(error.clone()));
        }
        let base_commit = self.state.commit_id;
        let nonce = self.state.nonce;
        let apply_mark = profile::start();
        let prepared = Editor::new(self.state.clone())
            .unlink_deleted(&mut self.pager, table, deleted, scans, indexes)
            .map_err(StepError::BeforeCommit)?;
        profile::add_apply(apply_mark);
        self.commit_prepared(prepared, nonce, base_commit)
    }

    fn commit_prepared(
        &mut self,
        prepared: Option<Prepared>,
        nonce: u64,
        base_commit: u64,
    ) -> Result<(), StepError> {
        let Some(prepared) = prepared else {
            return Ok(());
        };
        // M96 excludes per-row instrumentation while timing durable I/O.
        #[cfg(test)]
        let checkpoint_profile = self.profile_checkpoint.then(profile::enable);
        #[cfg(test)]
        let checkpoint_timer = profile::Timer::new(|p| &mut p.checkpoint_total);
        let result = self.pager.checkpoint(
            prepared.pages,
            prepared.page_count,
            nonce,
            base_commit,
            self.inject.take(),
        );
        #[cfg(test)]
        drop(checkpoint_timer);
        #[cfg(test)]
        drop(checkpoint_profile);
        match result {
            Ok(()) => {
                let _install = profile::Timer::new(|p| &mut p.snapshot_install);
                self.state = prepared.snapshot;
                Ok(())
            }
            Err(StepError::BeforeCommit(error)) => Err(StepError::BeforeCommit(error)),
            Err(StepError::AfterCommit(error)) => {
                let fenced = DbError::Storage(format!(
                    "database checkpoint did not finish; the outcome is unknown and this is not a confirmed rollback. Reopen the file before running another statement. A retry after recovery can duplicate a row ({error})"
                ));
                self.fence = Some(fenced.clone());
                Err(StepError::AfterCommit(fenced))
            }
        }
    }
}

fn refuse_migration_wal(path: &Path) -> Result<(), DbError> {
    let wal_path = wal::path_for(path);
    if wal_path.exists()
        && fs::metadata(&wal_path)
            .map(|metadata| metadata.len() > 0)
            .unwrap_or(true)
    {
        return Err(DbError::Storage(
            "refusing to migrate a database that has a redo log".to_string(),
        ));
    }
    Ok(())
}

fn file_version(path: &Path) -> Result<u32, DbError> {
    let mut file = fs::File::open(path).map_err(|error| {
        DbError::Storage(format!(
            "failed to read database file '{}': {error}",
            path.display()
        ))
    })?;
    let mut page = Page::new();
    std::io::Read::read_exact(&mut file, page.as_mut_slice()).map_err(|error| {
        DbError::Storage(format!(
            "failed to read database file '{}': {error}",
            path.display()
        ))
    })?;
    Ok(page::read_meta(&page)?.version)
}

fn migrate_v1(path: &Path) -> Result<(), DbError> {
    let mut pager = Pager::open_v1(path)?;
    let (images, _) = load(&mut pager, false)?;
    let mut ordered: Vec<&TableImage> = images.iter().collect();
    ordered.sort_by(|left, right| left.name.cmp(&right.name));
    validate(&ordered)?;
    let pages = build_v2_image(&ordered, crate::storage::pager::fresh_nonce())?;
    crate::storage::pager::replace_file(path, &pages)?;
    drop(pager);
    Ok(())
}

fn migrate_v2(path: &Path) -> Result<(), DbError> {
    let mut pager = Pager::open(path)?;
    let (_images, snapshot) = load(&mut pager, true)?;
    if snapshot.version != page::FORMAT_VERSION {
        return Err(DbError::Storage(
            "database file is not format version 2".to_string(),
        ));
    }
    let mut pages = Vec::with_capacity(usize::try_from(snapshot.page_count).unwrap_or(0));
    for id in 0..snapshot.page_count {
        let mut page = Page::new();
        pager.read_into(id, &mut page)?;
        pages.push(page);
    }
    let capacity = page::META_FREE_CAPACITY_V3;
    let mut inline = snapshot.inline_free.clone();
    let mut page_count = snapshot.page_count;
    let mut freelist_root = snapshot.freelist_root;
    if inline.len() > capacity {
        let overflow = inline.split_off(capacity);
        let directory_id = page_count;
        page_count = page_count
            .checked_add(1)
            .ok_or_else(|| DbError::Storage("database page id space is exhausted".to_string()))?;
        let mut directory = Page::new();
        page::write_free_directory(&mut directory, directory_id, freelist_root, &overflow)?;
        page::seal(&mut directory);
        page::verify(&directory, directory_id)?;
        pages.push(directory);
        freelist_root = directory_id;
    }
    let mut meta = Page::new();
    page::write_meta(
        &mut meta,
        page::Meta {
            version: page::FORMAT_VERSION_V3,
            page_count,
            catalog_root: snapshot.catalog_root,
            freelist_root,
            nonce: snapshot.nonce,
            commit_id: snapshot.commit_id,
            next_table_id: snapshot.next_table_id,
            index_catalog_root: 0,
        },
        &inline,
    )?;
    page::seal(&mut meta);
    page::verify(&meta, 0)?;
    let checked = page::read_meta(&meta)?;
    if checked.version != page::FORMAT_VERSION_V3
        || checked.nonce != snapshot.nonce
        || checked.commit_id != snapshot.commit_id
        || checked.index_catalog_root != 0
        || checked.page_count != page_count
    {
        return Err(page::corrupt_file());
    }
    pages[0] = meta;
    for (id, page) in pages.iter().enumerate() {
        page::verify(page, u32::try_from(id).unwrap_or(u32::MAX))?;
    }
    crate::storage::pager::replace_file(path, &pages)?;
    drop(pager);
    Ok(())
}

fn validate(tables: &[&TableImage]) -> Result<(), DbError> {
    let views: Vec<_> = tables.iter().map(|table| table.view()).collect();
    validate_views(&views)
}

fn validate_views(tables: &[TableView<'_>]) -> Result<(), DbError> {
    let _validate = profile::Timer::new(|p| &mut p.image_validate);
    #[cfg(test)]
    profile::note_full_image_validation(tables.iter().map(|t| t.rows.len()).sum());
    let mut names = HashSet::with_capacity(tables.len());
    for table in tables {
        if table.name.is_empty() || !names.insert(table.name) {
            return Err(DbError::Internal(
                "cannot publish a catalog with a missing or duplicate table name".to_string(),
            ));
        }
        if table.next_row_id == 0 {
            return Err(DbError::Internal(
                "table row-id counter must start at 1".to_string(),
            ));
        }
        if !table.rows.aligned() {
            return Err(DbError::Internal(format!(
                "table '{}' has mismatched row ids and values",
                table.name
            )));
        }
        // Prove uniqueness without allocating for increasing IDs. The prepass
        // reports no errors: fallback retains per-row validation/error order.
        let mut ids = (force_validation_hash() || !table.rows.strictly_ordered())
            .then(|| HashSet::with_capacity(table.rows.len()));
        for (row_id, values) in table.rows.iter() {
            if row_id == 0
                || row_id >= table.next_row_id
                || ids.as_mut().is_some_and(|ids| !ids.insert(row_id))
            {
                return Err(DbError::Internal(format!(
                    "row id {row_id} is outside the counter for table '{}'",
                    table.name
                )));
            }
            if values.len() != table.columns.len() {
                return Err(DbError::Internal(format!(
                    "row in '{}' does not match its schema",
                    table.name
                )));
            }
            for (value, column) in values.iter().zip(table.columns) {
                if let Some(actual) = value.data_type()
                    && actual != column.data_type()
                {
                    return Err(DbError::Internal(format!(
                        "row in '{}' has a value that does not match its column",
                        table.name
                    )));
                }
            }
            ensure_record_fits(values)?;
        }
    }
    Ok(())
}

fn write_heaps(image: &mut Image, tables: &[&TableImage]) -> Result<Vec<Link>, DbError> {
    let mut heads = Vec::with_capacity(tables.len());
    for table in tables {
        if table.rows.is_empty() {
            heads.push(NULL_LINK);
            continue;
        }
        let mut placed = Vec::with_capacity(table.rows.len());
        let mut page_id = image.allocate()?;
        let mut page = heap_page(page_id);
        for (row_id, values) in &table.rows {
            let bytes = record::encode_record(&StoredRecord {
                row_id: *row_id,
                prev: NULL_LINK,
                next: NULL_LINK,
                values: values.clone(),
            })?;
            match page::insert_cell(&mut page, &bytes) {
                Ok(slot) => placed.push((page_id, slot)),
                Err(InsertError::Full) => {
                    image.write(page_id, page)?;
                    page_id = image.allocate()?;
                    page = heap_page(page_id);
                    let slot = insert_on_empty_page(&mut page, &bytes)?;
                    placed.push((page_id, slot));
                }
                Err(InsertError::TooBig) => return Err(record_too_big()),
            }
        }
        image.write(page_id, page)?;
        for index in 0..placed.len() {
            let prev = if index == 0 {
                NULL_LINK
            } else {
                link(placed[index - 1])
            };
            let next = if index + 1 == placed.len() {
                NULL_LINK
            } else {
                link(placed[index + 1])
            };
            let (page_id, slot) = placed[index];
            let cell = page::cell_mut(image.page_mut(page_id)?, slot)?;
            record::patch_links(cell, prev, next)?;
        }
        heads.push(link(placed[0]));
    }
    Ok(heads)
}

fn write_catalog(
    image: &mut Image,
    tables: &[&TableImage],
    heads: &[Link],
) -> Result<u32, DbError> {
    let mut entries = Vec::with_capacity(tables.len());
    for (index, table) in tables.iter().enumerate() {
        let table_id = if table.table_id != 0 {
            table.table_id
        } else {
            u32::try_from(index + 1).map_err(|_| page::corrupt_file())?
        };
        entries.push(record::encode_catalog(
            table_id,
            table.next_row_id,
            heads[index],
            &table.name,
            &table.columns,
        )?);
    }
    if entries.is_empty() {
        let page_id = image.allocate()?;
        image.write(page_id, catalog_page(page_id))?;
        return Ok(page_id);
    }

    let mut page_id = image.allocate()?;
    let mut page = catalog_page(page_id);
    let root = page_id;
    for entry in &entries {
        match page::insert_cell(&mut page, entry) {
            Ok(_) => {}
            Err(InsertError::Full) => {
                let previous = page_id;
                image.write(previous, page)?;
                page_id = image.allocate()?;
                page = catalog_page(page_id);
                page::set_next_page(image.page_mut(previous)?, page_id);
                insert_on_empty_page(&mut page, entry).map_err(|_| definition_too_big())?;
            }
            Err(InsertError::TooBig) => return Err(definition_too_big()),
        }
    }
    image.write(page_id, page)?;
    Ok(root)
}

fn write_freelist(image: &mut Image) -> Result<(u32, Vec<u32>, Vec<u32>), DbError> {
    let mut free_ids = image.free_ids();
    let directory_count = directory_pages_needed(free_ids.len());
    if directory_count > free_ids.len() {
        return Err(DbError::Internal(
            "cannot reserve freelist directory pages".to_string(),
        ));
    }
    let directory_ids: Vec<u32> = free_ids.drain(free_ids.len() - directory_count..).collect();
    let inline_len = free_ids.len().min(page::META_FREE_CAPACITY);
    let inline = free_ids[..inline_len].to_vec();
    let overflow = free_ids[inline_len..].to_vec();
    if directory_ids.is_empty() {
        return Ok((0, inline, free_ids));
    }
    let chunks: Vec<&[u32]> = overflow.chunks(FREE_DIRECTORY_CAPACITY).collect();
    if chunks.len() > directory_ids.len() {
        return Err(DbError::Internal(
            "freelist directory count does not match the free-page list".to_string(),
        ));
    }
    for (index, directory_id) in directory_ids.iter().copied().enumerate() {
        let next = directory_ids.get(index + 1).copied().unwrap_or(0);
        let chunk = chunks.get(index).copied().unwrap_or(&[]);
        let mut page = Page::new();
        page::write_free_directory(&mut page, directory_id, next, chunk)?;
        image.write(directory_id, page)?;
    }
    Ok((directory_ids[0], inline, free_ids))
}

fn directory_pages_needed(free_count: usize) -> usize {
    if free_count <= page::META_FREE_CAPACITY {
        0
    } else {
        let extra = free_count - page::META_FREE_CAPACITY;
        extra.div_ceil(FREE_DIRECTORY_CAPACITY + 1)
    }
}

fn build_v2_image(tables: &[&TableImage], nonce: u64) -> Result<Vec<Page>, DbError> {
    let mut image = Image::fresh();
    let heads = write_heaps(&mut image, tables)?;
    let catalog_root = write_catalog(&mut image, tables, &heads)?;
    let (freelist_root, inline_free, _) = write_freelist(&mut image)?;
    let next_table_id = tables
        .iter()
        .enumerate()
        .map(|(index, table)| {
            if table.table_id != 0 {
                Ok(table.table_id)
            } else {
                u32::try_from(index + 1).map_err(|_| page::corrupt_file())
            }
        })
        .collect::<Result<Vec<_>, DbError>>()?
        .into_iter()
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| DbError::Storage("table id space is exhausted".to_string()))?;
    let mut meta = Page::new();
    page::write_meta(
        &mut meta,
        page::Meta {
            version: page::FORMAT_VERSION,
            page_count: image.next_id(),
            catalog_root,
            freelist_root,
            nonce,
            commit_id: 0,
            next_table_id,
            index_catalog_root: 0,
        },
        &inline_free,
    )?;
    image.write(0, meta)?;
    image.into_pages()
}

fn load(pager: &mut Pager, strict: bool) -> Result<(Vec<TableImage>, Snapshot), DbError> {
    let mut meta_page = Page::new();
    pager.read_into(0, &mut meta_page)?;
    let meta = page::read_meta(&meta_page)?;
    if meta.page_count != pager.page_count()
        || meta.catalog_root == 0
        || meta.catalog_root >= meta.page_count
    {
        return Err(page::corrupt_file());
    }

    let mut free_ids = page::inline_free_ids(&meta_page)?;
    let (directory_pages, more) = read_freelist(pager, meta.freelist_root, meta.page_count)?;
    free_ids.extend(more);
    validate_free_ids(&free_ids, meta.page_count)?;
    let (catalog_pages, entries) = read_catalog(pager, meta.catalog_root, meta.page_count)?;
    let mut images = Vec::with_capacity(entries.len());
    let mut tables = HashMap::with_capacity(entries.len());
    let mut heap_slots: HashMap<u32, HashSet<u16>> = HashMap::new();
    let mut heap_owner: HashMap<u32, u32> = HashMap::new();
    let mut names = HashSet::with_capacity(entries.len());
    let mut table_ids = HashSet::with_capacity(entries.len());
    let mut highest_table_id = 0u32;
    for placed in entries {
        let PlacedCatalog {
            page: catalog_page,
            slot: catalog_slot,
            entry,
        } = placed;
        if entry.name.is_empty()
            || entry.table_id == 0
            || !names.insert(entry.name.clone())
            || !table_ids.insert(entry.table_id)
        {
            return Err(page::corrupt_file());
        }
        highest_table_id = highest_table_id.max(entry.table_id);
        let columns = Schema::try_new(&entry.name, entry.columns.clone())
            .map_err(|_| page::corrupt_file())?
            .columns()
            .to_vec();
        let walked = walk_rows(
            pager,
            entry.head,
            &columns,
            meta.page_count,
            entry.table_id,
            &mut heap_slots,
            &mut heap_owner,
        )?;
        let rows = walked.rows;
        let links = walked.links;
        if entry.next_row_id == 0
            || rows
                .iter()
                .any(|(row_id, _)| *row_id == 0 || *row_id >= entry.next_row_id)
        {
            return Err(page::corrupt_file());
        }
        let mut seen = HashSet::with_capacity(rows.len());
        if rows.iter().any(|(row_id, _)| !seen.insert(*row_id)) {
            return Err(page::corrupt_file());
        }
        let row_ids: Vec<u64> = rows.iter().map(|(row_id, _)| *row_id).collect();
        tables.insert(
            entry.name.clone(),
            LiveTable {
                table_id: entry.table_id,
                catalog_page,
                catalog_slot,
                head: entry.head,
                tail: links.last().copied().unwrap_or(NULL_LINK),
                next_row_id: entry.next_row_id,
                row_ids,
                links,
            },
        );
        images.push(TableImage {
            name: entry.name,
            columns,
            table_id: entry.table_id,
            next_row_id: entry.next_row_id,
            rows,
        });
    }
    for (page_id, slots) in &heap_slots {
        let mut page = Page::new();
        pager.read_into(*page_id, &mut page)?;
        let live = page::live_slots(&page)?;
        if live.len() != slots.len() || live.iter().any(|slot| !slots.contains(slot)) {
            return Err(page::corrupt(*page_id));
        }
    }

    let loaded_indexes = if meta.version >= page::FORMAT_VERSION_V3 {
        load_indexes(
            pager,
            meta.index_catalog_root,
            meta.page_count,
            &images,
            &free_ids,
        )?
    } else if meta.index_catalog_root != 0 {
        return Err(page::corrupt_file());
    } else {
        LoadedIndexes::default()
    };
    let index_pages = loaded_indexes.pages;
    let indexes = loaded_indexes.indexes;
    let mut live = HashSet::new();
    live.insert(0);
    live.extend(catalog_pages.iter().copied());
    live.extend(directory_pages.iter().copied());
    live.extend(heap_slots.keys().copied());
    live.extend(index_pages.iter().copied());
    if catalog_pages.iter().any(|id| heap_slots.contains_key(id))
        || directory_pages
            .iter()
            .any(|id| heap_slots.contains_key(id) || catalog_pages.contains(id))
        || index_pages.iter().any(|id| {
            heap_slots.contains_key(id)
                || catalog_pages.contains(id)
                || directory_pages.contains(id)
                || *id == 0
        })
    {
        return Err(page::corrupt_file());
    }
    let free_set: HashSet<u32> = free_ids.iter().copied().collect();
    if live.iter().any(|id| free_set.contains(id)) {
        return Err(page::corrupt_file());
    }
    if strict {
        for id in 1..meta.page_count {
            if !live.contains(&id) && !free_set.contains(&id) {
                return Err(page::corrupt_file());
            }
        }
        for id in &free_ids {
            let mut page = Page::new();
            pager.read_into(*id, &mut page)?;
            if page::page_type_of(&page) != page::TYPE_FREE {
                return Err(page::corrupt(*id));
            }
        }
    }
    let inline_free = page::inline_free_ids(&meta_page)?;
    let mut data_free = free_ids;
    data_free.sort_unstable();
    let floor = highest_table_id
        .checked_add(1)
        .ok_or_else(|| DbError::Storage("table id space is exhausted".to_string()))?;
    let next_table_id = if meta.next_table_id == 0 {
        floor
    } else if meta.next_table_id < floor {
        return Err(page::corrupt_file());
    } else {
        meta.next_table_id
    };
    let snapshot = Snapshot {
        version: meta.version,
        nonce: meta.nonce,
        commit_id: meta.commit_id,
        page_count: meta.page_count,
        catalog_root: meta.catalog_root,
        freelist_root: meta.freelist_root,
        index_catalog_root: meta.index_catalog_root,
        inline_free,
        free_ids: data_free,
        directory_pages,
        tables,
        indexes,
        catalog_tail: catalog_pages.last().copied().unwrap_or(meta.catalog_root),
        index_catalog_tail: loaded_indexes.catalog_tail,
        next_table_id,
    };
    Ok((images, snapshot))
}

#[derive(Default)]
struct LoadedIndexes {
    pages: Vec<u32>,
    catalog_tail: u32,
    indexes: Vec<LiveIndex>,
}

struct PagerNodes<'a> {
    pager: &'a mut Pager,
}

impl Nodes for PagerNodes<'_> {
    fn read_node(&mut self, id: u32) -> Result<Page, DbError> {
        let mut page = Page::new();
        self.pager.read_into(id, &mut page)?;
        Ok(page)
    }

    fn write_node(&mut self, id: u32, _page: Page) -> Result<(), DbError> {
        Err(DbError::Internal(format!(
            "validation cannot write page {id}"
        )))
    }

    fn alloc_node(&mut self) -> Result<u32, DbError> {
        Err(DbError::Internal(
            "validation cannot allocate a page".to_string(),
        ))
    }

    fn free_node(&mut self, id: u32) -> Result<(), DbError> {
        Err(DbError::Internal(format!(
            "validation cannot free page {id}"
        )))
    }
}

fn load_indexes(
    pager: &mut Pager,
    root: u32,
    page_count: u32,
    images: &[TableImage],
    free_ids: &[u32],
) -> Result<LoadedIndexes, DbError> {
    if root == 0 {
        return Ok(LoadedIndexes::default());
    }
    let (catalog_pages, entries) = read_index_catalog(pager, root, page_count)?;
    let mut seen_pages: HashSet<u32> = catalog_pages.iter().copied().collect();
    let mut loaded = LoadedIndexes {
        pages: catalog_pages.clone(),
        catalog_tail: catalog_pages.last().copied().unwrap_or(0),
        indexes: Vec::with_capacity(entries.len()),
    };
    let mut names = HashSet::new();
    for placed in entries {
        if !names.insert(placed.entry.name.clone()) {
            return Err(page::corrupt_file());
        }
        let Some(image) = images
            .iter()
            .find(|table| table.table_id == placed.entry.table_id)
        else {
            return Err(page::corrupt_file());
        };
        let Some(column) = image.columns.get(usize::from(placed.entry.ordinal)) else {
            return Err(page::corrupt_file());
        };
        if column.name() != placed.entry.column || column.data_type() != DataType::Integer {
            return Err(page::corrupt_file());
        }
        let mut nodes = PagerNodes { pager };
        let found = btree::validate(&mut nodes, placed.entry.root, btree::production())?;
        let owned = btree::owned_pages(&mut nodes, placed.entry.root)?;
        for id in &owned {
            if *id == 0 || *id >= page_count || !seen_pages.insert(*id) || free_ids.contains(id) {
                return Err(page::corrupt(*id));
            }
            loaded.pages.push(*id);
        }
        let mut expected = HashMap::new();
        for (row_id, values) in &image.rows {
            match values.get(usize::from(placed.entry.ordinal)) {
                Some(Value::Null) => {}
                Some(Value::Integer(key)) => {
                    expected.insert(*row_id, *key);
                }
                _ => return Err(page::corrupt_file()),
            }
        }
        if found.len() != expected.len() {
            return Err(page::corrupt_file());
        }
        for (key, row_id) in found {
            match expected.remove(&row_id) {
                Some(stored) if stored == key => {}
                _ => return Err(page::corrupt_file()),
            }
        }
        loaded.indexes.push(LiveIndex {
            name: placed.entry.name,
            table_id: placed.entry.table_id,
            column_ordinal: placed.entry.ordinal,
            column_name: placed.entry.column,
            root: placed.entry.root,
            catalog_page: placed.page,
            catalog_slot: placed.slot,
        });
    }
    Ok(loaded)
}

struct PlacedIndex {
    page: u32,
    slot: u16,
    entry: record::IndexCatalog,
}

fn read_index_catalog(
    pager: &mut Pager,
    root: u32,
    page_count: u32,
) -> Result<(Vec<u32>, Vec<PlacedIndex>), DbError> {
    let mut page_ids = Vec::new();
    let mut entries = Vec::new();
    let mut page_id = root;
    while page_id != 0 {
        if page_id >= page_count
            || page_ids.contains(&page_id)
            || page_ids.len() as u32 >= page_count
        {
            return Err(page::corrupt_file());
        }
        page_ids.push(page_id);
        let mut page = Page::new();
        pager.read_into(page_id, &mut page)?;
        if page::page_type_of(&page) != page::TYPE_INDEX_CATALOG {
            return Err(page::corrupt(page_id));
        }
        for slot in page::live_slots(&page)? {
            let bytes = page::cell(&page, slot)?.to_vec();
            let entry = record::decode_index(&bytes).map_err(|error| {
                if error.to_string().contains("unsupported index format") {
                    error
                } else {
                    page::corrupt(page_id)
                }
            })?;
            entries.push(PlacedIndex {
                page: page_id,
                slot,
                entry,
            });
        }
        page_id = page::next_page_of(&page);
    }
    Ok((page_ids, entries))
}

fn validate_free_ids(ids: &[u32], page_count: u32) -> Result<(), DbError> {
    let mut seen = HashSet::new();
    for id in ids {
        if *id == 0 || *id >= page_count || !seen.insert(*id) {
            return Err(page::corrupt_file());
        }
    }
    Ok(())
}

struct PlacedCatalog {
    page: u32,
    slot: u16,
    entry: CatalogEntry,
}

fn read_catalog(
    pager: &mut Pager,
    root: u32,
    page_count: u32,
) -> Result<(Vec<u32>, Vec<PlacedCatalog>), DbError> {
    let mut page_ids = Vec::new();
    let mut entries = Vec::new();
    let mut page_id = root;
    while page_id != 0 {
        if page_id >= page_count
            || page_ids.contains(&page_id)
            || page_ids.len() as u32 >= page_count
        {
            return Err(page::corrupt_file());
        }
        page_ids.push(page_id);
        let mut page = Page::new();
        pager.read_into(page_id, &mut page)?;
        if page::page_type_of(&page) != page::TYPE_CATALOG {
            return Err(page::corrupt(page_id));
        }
        for slot in page::live_slots(&page)? {
            let bytes = page::cell(&page, slot)?.to_vec();
            let entry = record::decode_catalog(&bytes).map_err(|_| page::corrupt(page_id))?;
            entries.push(PlacedCatalog {
                page: page_id,
                slot,
                entry,
            });
        }
        page_id = page::next_page_of(&page);
    }
    Ok((page_ids, entries))
}

fn read_freelist(
    pager: &mut Pager,
    root: u32,
    page_count: u32,
) -> Result<(Vec<u32>, Vec<u32>), DbError> {
    let mut directories = Vec::new();
    let mut data = Vec::new();
    let mut page_id = root;
    while page_id != 0 {
        if page_id >= page_count
            || directories.contains(&page_id)
            || directories.len() as u32 >= page_count
        {
            return Err(page::corrupt_file());
        }
        directories.push(page_id);
        let mut page = Page::new();
        pager.read_into(page_id, &mut page)?;
        let (next, ids) = page::read_free_directory(&page, page_id)?;
        for id in ids {
            if id == 0 || id >= page_count || data.contains(&id) || directories.contains(&id) {
                return Err(page::corrupt_file());
            }
            data.push(id);
        }
        page_id = next;
    }
    Ok((directories, data))
}

struct WalkedRows {
    rows: Vec<(u64, Vec<Value>)>,
    links: Vec<Link>,
}

fn walk_rows(
    pager: &mut Pager,
    head: Link,
    columns: &[Column],
    page_count: u32,
    table_id: u32,
    heap_slots: &mut HashMap<u32, HashSet<u16>>,
    heap_owner: &mut HashMap<u32, u32>,
) -> Result<WalkedRows, DbError> {
    let mut rows = Vec::new();
    let mut links = Vec::new();
    let mut current = head;
    let mut previous = NULL_LINK;
    let mut seen = HashSet::new();
    while current.page != 0 {
        if current.page >= page_count || !seen.insert((current.page, current.slot)) {
            return Err(page::corrupt_file());
        }
        if let Some(owner) = heap_owner.insert(current.page, table_id)
            && owner != table_id
        {
            return Err(page::corrupt_file());
        }
        let slots = heap_slots.entry(current.page).or_default();
        if !slots.insert(current.slot) {
            return Err(page::corrupt_file());
        }
        let mut page = Page::new();
        pager.read_into(current.page, &mut page)?;
        if page::page_type_of(&page) != page::TYPE_HEAP {
            return Err(page::corrupt(current.page));
        }
        let bytes = page::cell(&page, current.slot)?.to_vec();
        let record = record::decode_record(&bytes).map_err(|_| page::corrupt(current.page))?;
        if record.prev != previous || record.values.len() != columns.len() {
            return Err(page::corrupt_file());
        }
        for (value, column) in record.values.iter().zip(columns) {
            if let Some(actual) = value.data_type()
                && actual != column.data_type()
            {
                return Err(page::corrupt_file());
            }
        }
        links.push(current);
        previous = current;
        current = record.next;
        rows.push((record.row_id, record.values));
    }
    Ok(WalkedRows { rows, links })
}

fn heap_page(page_id: u32) -> Page {
    let mut page = Page::new();
    page::init_slotted(&mut page, page::TYPE_HEAP, page_id);
    page
}

fn catalog_page(page_id: u32) -> Page {
    let mut page = Page::new();
    page::init_slotted(&mut page, page::TYPE_CATALOG, page_id);
    page
}

fn link((page, slot): (u32, u16)) -> Link {
    Link { page, slot }
}

fn insert_on_empty_page(page: &mut Page, payload: &[u8]) -> Result<u16, DbError> {
    match page::insert_cell(page, payload) {
        Ok(slot) => Ok(slot),
        Err(InsertError::TooBig) => Err(record_too_big()),
        Err(InsertError::Full) => Err(record_too_big()),
    }
}

fn record_too_big() -> DbError {
    DbError::Storage(format!(
        "row exceeds the maximum record size of {} bytes",
        page::MAX_RECORD_LEN
    ))
}

fn definition_too_big() -> DbError {
    DbError::Storage(format!(
        "table definition exceeds the maximum record size of {} bytes",
        page::MAX_RECORD_LEN
    ))
}

#[cfg(test)]
thread_local! {
    static FORCE_VALIDATION_HASH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FORCE_OWNED_VIEWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FORCE_PUBLISH_COPY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(test)]
pub(crate) struct ForceValidationHash(bool);
#[cfg(test)]
impl ForceValidationHash {
    pub(crate) fn new() -> Self {
        Self(FORCE_VALIDATION_HASH.with(|flag| flag.replace(true)))
    }
}
#[cfg(test)]
impl Drop for ForceValidationHash {
    fn drop(&mut self) {
        FORCE_VALIDATION_HASH.with(|flag| flag.set(self.0));
    }
}
fn force_validation_hash() -> bool {
    #[cfg(test)]
    {
        FORCE_VALIDATION_HASH.with(|flag| flag.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

#[cfg(test)]
pub(crate) struct ForceOwnedPublish(bool);
#[cfg(test)]
impl ForceOwnedPublish {
    pub(crate) fn new() -> Self {
        Self(FORCE_OWNED_VIEWS.with(|flag| flag.replace(true)))
    }
}
#[cfg(test)]
impl Drop for ForceOwnedPublish {
    fn drop(&mut self) {
        FORCE_OWNED_VIEWS.with(|flag| flag.set(self.0));
    }
}
pub(crate) fn owned_publish_forced() -> bool {
    #[cfg(test)]
    {
        FORCE_OWNED_VIEWS.with(|flag| flag.get()) || copy_publish_images_forced()
    }
    #[cfg(not(test))]
    {
        false
    }
}

#[cfg(test)]
pub(crate) struct ForcePublishImageCopy(bool);
#[cfg(test)]
impl ForcePublishImageCopy {
    pub(crate) fn new() -> Self {
        Self(FORCE_PUBLISH_COPY.with(|flag| flag.replace(true)))
    }
}
#[cfg(test)]
impl Drop for ForcePublishImageCopy {
    fn drop(&mut self) {
        FORCE_PUBLISH_COPY.with(|flag| flag.set(self.0));
    }
}
fn copy_publish_images_forced() -> bool {
    #[cfg(test)]
    {
        FORCE_PUBLISH_COPY.with(|flag| flag.get())
    }
    #[cfg(not(test))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::DataType;
    use std::fs;

    struct TempPath(std::path::PathBuf);

    impl TempPath {
        fn new() -> Self {
            let dir = crate::test_dir::unique_dir("store");
            Self(dir.join("test.db"))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempPath {
        fn drop(&mut self) {
            if let Some(parent) = self.0.parent() {
                let _ = fs::remove_dir_all(parent);
            }
        }
    }

    fn image(name: &str, rows: Vec<(u64, Vec<Value>)>, next_row_id: u64) -> TableImage {
        TableImage {
            name: name.to_string(),
            columns: vec![
                Column::new("id", DataType::Integer),
                Column::new("name", DataType::Text),
                Column::new("active", DataType::Boolean),
            ],
            next_row_id,
            table_id: 0,
            rows,
        }
    }

    fn milestone78_initial(count: u64) -> Vec<TableImage> {
        ["alpha", "beta"]
            .iter()
            .map(|name| {
                image(
                    name,
                    (1..=count)
                        .map(|id| (id, sample((id % 7) as i64, "seed")))
                        .collect(),
                    count + 1,
                )
            })
            .collect()
    }

    fn milestone78_indexes() -> Vec<IndexImage> {
        ["alpha", "beta"]
            .iter()
            .map(|name| IndexImage {
                name: format!("idx_{name}"),
                table: (*name).into(),
                column: "id".into(),
            })
            .collect()
    }

    fn milestone78_next(previous: &[TableImage], cycle: usize, count: u64) -> Vec<TableImage> {
        let mut next = previous.to_vec();
        let widths = [256, 1800, 8, 1024, 32, 2400];
        for (table_number, table) in next.iter_mut().enumerate() {
            if cycle % 6 == 4 {
                table.rows.retain(|(id, _)| id % 3 != 0);
                continue;
            }
            if cycle % 6 == 5 {
                while table.rows.len() < count as usize {
                    let id = table.next_row_id;
                    table.next_row_id += 1;
                    table.rows.push((id, sample((id % 7) as i64, "refill")));
                }
                continue;
            }
            for (id, values) in &mut table.rows {
                let width = if (*id + cycle as u64 + table_number as u64).is_multiple_of(3) {
                    12
                } else {
                    widths[(cycle + table_number) % widths.len()]
                };
                values[0] = Value::Integer(((*id + cycle as u64) % 7) as i64);
                values[1] = Value::Text(
                    char::from(b'a' + table_number as u8)
                        .to_string()
                        .repeat(width),
                );
            }
        }
        next
    }

    fn milestone78_check(store: &mut Store, loaded: &[TableImage], expected: &[TableImage]) {
        assert_eq!(loaded.len(), expected.len());
        for wanted in expected {
            let actual = loaded.iter().find(|t| t.name == wanted.name).unwrap();
            assert_eq!(actual.rows, wanted.rows);
            assert_eq!(actual.columns, wanted.columns);
            assert_eq!(actual.next_row_id, wanted.next_row_id);
            let root = store.index_root(&format!("idx_{}", wanted.name)).unwrap();
            for key in 0..7i64 {
                let ids: Vec<_> = wanted
                    .rows
                    .iter()
                    .filter(|(_, row)| row[0] == Value::Integer(key))
                    .map(|(id, _)| (key, *id))
                    .collect();
                assert_eq!(store.read_index_equal(root, key).unwrap(), ids);
            }
        }
        let mut owned = std::collections::HashSet::new();
        for table in store.state.tables.values() {
            let pages: std::collections::HashSet<_> = table.links.iter().map(|l| l.page).collect();
            assert!(
                pages.iter().all(|id| owned.insert(*id)),
                "tables must not share heap pages"
            );
        }
        let live: std::collections::HashSet<_> = store
            .state
            .tables
            .values()
            .flat_map(|t| t.links.iter().map(|l| l.page))
            .collect();
        assert!(store.state.free_ids.iter().all(|id| !live.contains(id)));
        let free: std::collections::HashSet<_> = store.state.free_ids.iter().copied().collect();
        assert_eq!(free.len(), store.state.free_ids.len());
    }

    fn milestone78_cycles(count: u64, samples: usize) {
        compare_histories(count, samples, false);
    }

    fn compare_histories(count: u64, samples: usize, minimum: bool) {
        let label = if minimum {
            "milestone81"
        } else {
            "milestone78"
        };
        let _phases = profile::enable();
        let recording = std::env::var("RUSTDB_PROFILE_ENABLED").as_deref() == Ok("1");
        let indexes = milestone78_indexes();
        for sample_number in 0..samples {
            for legacy in if sample_number % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            } {
                let _guard =
                    (legacy && !minimum).then(crate::storage::ForceFreshRelocationPage::new);
                let _full = (legacy && minimum).then(btree::FullMinimum::new);
                let file = TempPath::new();
                let (mut store, _) = Store::open(file.path()).unwrap();
                profile::set_enabled(false);
                let mut expected = milestone78_initial(count);
                store.publish(&expected).unwrap();
                drop(store);
                Store::migrate(file.path()).unwrap();
                let (mut store, _) = Store::open(file.path()).unwrap();
                store.publish_indexes(&expected, &indexes).unwrap();
                let table_ids: Vec<_> = expected
                    .iter()
                    .map(|t| store.state.tables[&t.name].table_id)
                    .collect();
                for cycle in 0..12 {
                    expected = milestone78_next(&expected, cycle, count);
                    profile::reset();
                    profile::set_enabled(recording);
                    let start = std::time::Instant::now();
                    store.publish_indexes(&expected, &indexes).unwrap();
                    let wall = start.elapsed().as_nanos();
                    let p = profile::take();
                    profile::set_enabled(false);
                    println!(
                        "{label} rows={count} sample={sample_number} cycle={cycle} legacy={legacy} recording={recording} wall_ns={wall} wal_bytes={} frames={} file_bytes={} free_pages={} cross_page={}",
                        p.wal_bytes,
                        p.frames,
                        fs::metadata(file.path()).unwrap().len(),
                        store.state.free_ids.len(),
                        p.relocate_cross_page
                    );
                    if minimum {
                        println!(
                            "minimum81 rows={count} sample={sample_number} cycle={cycle} legacy={legacy} minimum_ns={} minimum_reads={} full_decodes={} insert_ns={} delete_ns={}",
                            p.minimum_time.as_nanos(),
                            p.minimum_reads,
                            p.leaf_decodes,
                            p.mutation_insert.as_nanos(),
                            p.mutation_delete.as_nanos()
                        );
                    }
                    if !recording {
                        assert_eq!(p, Default::default());
                    }
                    drop(store);
                    let (mut reopened, loaded) = Store::open(file.path()).unwrap();
                    milestone78_check(&mut reopened, &loaded, &expected);
                    for (i, table) in expected.iter().enumerate() {
                        assert_eq!(reopened.state.tables[&table.name].table_id, table_ids[i]);
                    }
                    store = reopened;
                }
            }
        }
    }

    #[test]
    fn minimum_preserves_indexed_growth_wal_and_recovery() {
        let base = TempPath::new();
        let before = milestone78_initial(512);
        let indexes = milestone78_indexes();
        let (mut store, _) = Store::open(base.path()).unwrap();
        store.publish(&before).unwrap();
        drop(store);
        Store::migrate(base.path()).unwrap();
        let (mut store, _) = Store::open(base.path()).unwrap();
        store.publish_indexes(&before, &indexes).unwrap();
        drop(store);
        let after = milestone78_next(&before, 1, 512);
        let _phases = profile::enable();
        for inject in [
            Inject::BeforeLogSync,
            Inject::CommitSyncFailed,
            Inject::AfterLogSync,
            Inject::DuringCheckpoint(1),
            Inject::AfterDbSync,
            Inject::BeforeLogClear,
        ] {
            let run = |legacy: bool| {
                let _guard = legacy.then(btree::FullMinimum::new);
                let file = TempPath::new();
                fs::copy(base.path(), file.path()).unwrap();
                let (mut store, _) = Store::open(file.path()).unwrap();
                store.set_inject(inject);
                profile::reset();
                store.publish_indexes(&after, &indexes).unwrap_err();
                assert!(profile::take().minimum_reads > 0);
                let db = fs::read(file.path()).unwrap();
                let log = fs::read(wal::path_for(file.path())).unwrap();
                drop(store);
                let (mut reopened, loaded) = Store::open(file.path()).unwrap();
                milestone78_check(
                    &mut reopened,
                    &loaded,
                    if inject == Inject::BeforeLogSync {
                        &before
                    } else {
                        &after
                    },
                );
                assert_eq!(fs::metadata(wal::path_for(file.path())).unwrap().len(), 0);
                (db, log, fs::read(file.path()).unwrap())
            };
            let a = run(false);
            let b = run(true);
            assert!(a == b, "different database or WAL bytes at {inject:?}");
        }
    }

    #[test]
    #[ignore = "release large subtree minimum comparison"]
    fn profile_milestone81_large() {
        compare_histories(4096, 5, true);
    }

    #[test]
    #[ignore = "release subtree minimum comparison"]
    fn profile_milestone81() {
        for count in [128, 512, 2048] {
            compare_histories(count, 5, true);
        }
    }

    #[test]
    fn milestone78_mixed_width_multi_table_cycles() {
        milestone78_cycles(48, 1);
    }

    #[test]
    fn milestone78_multi_table_recovery() {
        let indexes = milestone78_indexes();
        for legacy in [false, true] {
            let _guard = legacy.then(crate::storage::ForceFreshRelocationPage::new);
            for inject in [
                Inject::BeforeLogSync,
                Inject::CommitSyncFailed,
                Inject::AfterLogSync,
                Inject::DuringCheckpoint(1),
                Inject::AfterDbSync,
                Inject::BeforeLogClear,
            ] {
                let file = TempPath::new();
                let (mut store, _) = Store::open(file.path()).unwrap();
                let mut before = milestone78_initial(96);
                store.publish(&before).unwrap();
                drop(store);
                Store::migrate(file.path()).unwrap();
                let (mut store, _) = Store::open(file.path()).unwrap();
                store.publish_indexes(&before, &indexes).unwrap();
                before = milestone78_next(&before, 0, 96);
                store.publish_indexes(&before, &indexes).unwrap();
                let after = milestone78_next(&before, 1, 96);
                let bytes = fs::read(file.path()).unwrap();
                store.set_inject(inject);
                assert!(store.publish_indexes(&after, &indexes).is_err());
                if inject == Inject::BeforeLogSync {
                    assert_eq!(fs::read(file.path()).unwrap(), bytes);
                }
                drop(store);
                let (mut reopened, loaded) = Store::open(file.path()).unwrap();
                let expected = if inject == Inject::BeforeLogSync {
                    &before
                } else {
                    &after
                };
                milestone78_check(&mut reopened, &loaded, expected);
                let next = milestone78_next(expected, 2, 96);
                reopened.publish_indexes(&next, &indexes).unwrap();
                drop(reopened);
                let (mut reopened, loaded) = Store::open(file.path()).unwrap();
                milestone78_check(&mut reopened, &loaded, &next);
            }
        }
    }

    #[test]
    #[ignore = "release repeated mixed-width multi-table relocation survey"]
    fn profile_milestone78() {
        println!("milestone78 baseline=6e418e96daedf985a39bd6af25de1315fbee0ad9 durable=true");
        for count in [128, 512, 2048] {
            milestone78_cycles(count, 3);
        }
    }

    fn milestone79_cycles(count: u64, samples: usize) {
        let recording = std::env::var("RUSTDB_PROFILE_ENABLED").as_deref() == Ok("1");
        indexed_cycles(count, 0..samples, CycleProfile::standard(recording), false);
    }

    #[derive(Clone, Copy, PartialEq)]
    enum CycleProfile {
        Off,
        Full,
        Checkpoint,
    }

    impl CycleProfile {
        fn standard(recording: bool) -> Self {
            if recording { Self::Full } else { Self::Off }
        }
    }

    fn indexed_cycles(
        count: u64,
        samples: std::ops::Range<usize>,
        mode: CycleProfile,
        detailed: bool,
    ) {
        let recording = mode == CycleProfile::Full;
        let _phases = profile::enable();
        if detailed {
            assert!(!profile::sync_suspended());
        }
        let mut saw_relocation = false;
        let indexes = milestone78_indexes();
        for sample_number in samples {
            for stable in if sample_number % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            } {
                let file = TempPath::new();
                let (mut store, _) = Store::open(file.path()).unwrap();
                profile::set_enabled(false);
                let mut expected = milestone78_initial(count);
                store.publish(&expected).unwrap();
                drop(store);
                Store::migrate(file.path()).unwrap();
                let (mut store, _) = Store::open(file.path()).unwrap();
                store.publish_indexes(&expected, &indexes).unwrap();
                let table_ids: Vec<_> = expected
                    .iter()
                    .map(|t| store.state.tables[&t.name].table_id)
                    .collect();
                for cycle in 0..12 {
                    let previous = expected;
                    expected = milestone78_next(&previous, cycle, count);
                    if stable {
                        for (old, new) in previous.iter().zip(&mut expected) {
                            let keys: std::collections::HashMap<_, _> = old
                                .rows
                                .iter()
                                .map(|(id, row)| (*id, row[0].clone()))
                                .collect();
                            for (id, row) in &mut new.rows {
                                if let Some(key) = keys.get(id) {
                                    row[0] = key.clone();
                                }
                            }
                        }
                    }
                    store.profile_checkpoint = mode == CycleProfile::Checkpoint;
                    profile::reset();
                    profile::set_enabled(recording);
                    let start = std::time::Instant::now();
                    store.publish_indexes(&expected, &indexes).unwrap();
                    let wall = start.elapsed().as_nanos();
                    let p = profile::take();
                    profile::set_enabled(false);
                    println!(
                        "milestone79 rows={count} sample={sample_number} cycle={cycle} stable={stable} recording={recording} wall_ns={wall} wal_bytes={} frames={} file_bytes={} free_pages={} cross_page={}",
                        p.wal_bytes,
                        p.frames,
                        fs::metadata(file.path()).unwrap().len(),
                        store.state.free_ids.len(),
                        p.relocate_cross_page
                    );
                    println!(
                        "milestone79_phase rows={count} sample={sample_number} cycle={cycle} stable={stable} recording={recording} apply_ns={} indexes_ns={} insert_ns={} delete_ns={} catalog_ns={} insert_calls={} delete_calls={} relocate_ns={} tree_validate_ns={}",
                        p.apply.as_nanos(),
                        p.update_indexes.as_nanos(),
                        p.mutation_insert.as_nanos(),
                        p.mutation_delete.as_nanos(),
                        p.mutation_catalog.as_nanos(),
                        p.mutation_inserts,
                        p.mutation_deletes,
                        p.update_relocate.as_nanos(),
                        p.tree_validate.as_nanos()
                    );
                    println!(
                        "m83_store rows={count} sample={sample_number} cycle={cycle} stable={stable} wall_ns={wall} calls={} delete={} decode={} search={} write={} rebalance={} parent={} minimum={} encode={} publish={} borrows={} merges={} internal={}",
                        p.mutation_deletes,
                        p.mutation_delete.as_nanos(),
                        p.delete_decode.as_nanos(),
                        p.delete_search.as_nanos(),
                        p.delete_write.as_nanos(),
                        p.delete_rebalance.as_nanos(),
                        p.delete_parent.as_nanos(),
                        p.delete_minimum.as_nanos(),
                        p.delete_encode.as_nanos(),
                        p.delete_publish.as_nanos(),
                        p.single_borrows,
                        p.single_merges,
                        p.single_internal_repairs
                    );
                    if detailed {
                        let heap = p.relocate_delete
                            + p.relocate_place
                            + p.relocate_links
                            + p.relocate_free;
                        assert!(heap + p.relocate_indexes <= p.update_relocate);
                        assert!(p.relocate_cross_page <= p.relocate_moved);
                        saw_relocation |= p.relocate_same + p.relocate_moved > 0;
                        println!(
                            "m87 rows={count} sample={sample_number} cycle={cycle} stable={stable} wall={wall} same={} moved={} cross={} frames={} bytes={} apply={} update_indexes={} update_relocate={} relocate_delete={} relocate_place={} relocate_links={} relocate_free={} relocate_indexes={} wal_encode={} wal_write={} wal_sync={} db_write={} db_sync={} wal_clear={} page_seal={} seeks={} batches={} wal_crc={}",
                            p.relocate_same,
                            p.relocate_moved,
                            p.relocate_cross_page,
                            p.frames,
                            p.wal_bytes,
                            p.apply.as_nanos(),
                            p.update_indexes.as_nanos(),
                            p.update_relocate.as_nanos(),
                            p.relocate_delete.as_nanos(),
                            p.relocate_place.as_nanos(),
                            p.relocate_links.as_nanos(),
                            p.relocate_free.as_nanos(),
                            p.relocate_indexes.as_nanos(),
                            p.wal_encode.as_nanos(),
                            p.wal_write.as_nanos(),
                            p.wal_sync.as_nanos(),
                            p.db_write.as_nanos(),
                            p.db_sync.as_nanos(),
                            p.wal_clear.as_nanos(),
                            p.page_seal.as_nanos(),
                            p.checkpoint_seeks,
                            p.checkpoint_batches,
                            p.wal_crc.as_nanos()
                        );
                    }
                    if recording && stable && cycle % 6 < 4 {
                        assert_eq!((p.mutation_inserts, p.mutation_deletes), (0, 0));
                    }
                    if mode == CycleProfile::Checkpoint {
                        assert_eq!(p.apply, std::time::Duration::ZERO);
                        assert_eq!(p.update_indexes, std::time::Duration::ZERO);
                        assert!(p.frames > 0 && p.wal_bytes > 0);
                        let checkpoint = p.wal_encode
                            + p.wal_write
                            + p.wal_sync
                            + p.db_write
                            + p.db_sync
                            + p.wal_clear;
                        assert!(checkpoint <= p.checkpoint_total);
                        assert!(p.checkpoint_total.as_nanos() <= wall);
                        assert!(p.wal_create <= p.wal_write);
                        assert!(p.wal_reopen + p.wal_truncate + p.wal_clear_sync <= p.wal_clear);
                        println!(
                            "m97 rows={count} sample={sample_number} cycle={cycle} stable={stable} total={} create={} reopen={} truncate={} clear_sync={}",
                            p.checkpoint_total.as_nanos(),
                            p.wal_create.as_nanos(),
                            p.wal_reopen.as_nanos(),
                            p.wal_truncate.as_nanos(),
                            p.wal_clear_sync.as_nanos()
                        );
                    }
                    if mode == CycleProfile::Off {
                        assert_eq!(p, Default::default());
                    }
                    drop(store);
                    let (mut reopened, loaded) = Store::open(file.path()).unwrap();
                    milestone78_check(&mut reopened, &loaded, &expected);
                    for (i, table) in expected.iter().enumerate() {
                        assert_eq!(reopened.state.tables[&table.name].table_id, table_ids[i]);
                    }
                    store = reopened;
                }
            }
        }
        if detailed && recording {
            assert!(saw_relocation);
        }
    }

    #[test]
    fn checkpoint_profile_preserves_recovery_before_log_clear() {
        for failure in [Inject::AfterDbSync, Inject::BeforeLogClear] {
            let file = TempPath::new();
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.profile_checkpoint = true;
            store.set_inject(failure);
            let expected = image("users", vec![(1, sample(1, "Ada"))], 2);
            let error = store.publish(std::slice::from_ref(&expected)).unwrap_err();
            assert!(matches!(error, StepError::AfterCommit(_)));
            let p = profile::take();
            assert!(p.wal_bytes > 0);
            assert_eq!(
                p.wal_clear + p.wal_reopen + p.wal_truncate + p.wal_clear_sync,
                std::time::Duration::ZERO
            );
            let log = wal::path_for(file.path());
            assert_eq!(fs::metadata(&log).unwrap().len(), p.wal_bytes);
            drop(store);
            for _ in 0..2 {
                let (_store, loaded) = Store::open(file.path()).unwrap();
                assert_eq!(loaded[0].rows, expected.rows);
                assert_eq!(read_meta(file.path()).commit_id, 1);
                assert_eq!(fs::metadata(&log).unwrap().len(), 0);
            }
        }
    }

    #[test]
    #[ignore = "durable checkpoint phases at three indexed history sizes"]
    fn profile_milestone97() {
        let pass = std::env::var("RUSTDB_SAMPLE").map_or(0, |s| s.parse::<usize>().unwrap());
        let mut sizes = [48, 512, 2048];
        if pass % 2 == 1 {
            sizes.reverse();
        }
        for count in sizes {
            indexed_cycles(
                count,
                pass * 4..pass * 4 + 4,
                CycleProfile::Checkpoint,
                true,
            );
        }
    }

    #[test]
    fn checkpoint_only_profile_excludes_row_timers() {
        indexed_cycles(48, 1..2, CycleProfile::Checkpoint, true);
    }

    #[test]
    #[ignore = "one paired durable history for interleaved build comparisons"]
    fn profile_milestone96() {
        let sample = std::env::var("RUSTDB_SAMPLE").map_or(0, |s| s.parse::<usize>().unwrap());
        let mode = if std::env::var("RUSTDB_CHECKPOINT_PROFILE").as_deref() == Ok("1") {
            CycleProfile::Checkpoint
        } else {
            CycleProfile::Off
        };
        indexed_cycles(2048, sample..sample + 1, mode, true);
    }

    #[test]
    fn relocation_profile_covers_durable_indexed_updates() {
        indexed_cycles(48, 0..1, CycleProfile::Full, true);
    }

    #[test]
    #[ignore = "durable relocation and checkpoint timing across paired indexed histories"]
    fn profile_milestone87() {
        let recording = std::env::var("RUSTDB_PROFILE_ENABLED").as_deref() == Ok("1");
        indexed_cycles(2048, 0..8, CycleProfile::standard(recording), true);
    }

    #[test]
    fn milestone79_stable_and_changing_key_models() {
        milestone79_cycles(48, 1);
    }

    #[test]
    #[ignore = "release index mutation phase survey"]
    fn profile_milestone79() {
        println!("milestone79 baseline=06bafbbd1249f7d9b8aa7dbee8aaaea5dd858418 durable=true");
        for count in [128, 512, 2048] {
            milestone79_cycles(count, 3);
        }
    }

    #[test]
    #[ignore = "release single deletion breakdown in indexed histories"]
    fn profile_milestone83_store() {
        for count in [512, 2048, 4096] {
            milestone79_cycles(count, 3);
        }
    }

    proptest::proptest! {
        #![proptest_config(proptest::test_runner::Config::with_cases(128))]
        #[test]
        fn ordered_validation_matches_hash_error_order(
            mut ids in proptest::collection::vec(0u64..32, 0..64),
            kinds in proptest::collection::vec(0u8..5, 0..64),
            counter in 0u64..36,
            sorted in proptest::bool::ANY,
        ) {
            if sorted { ids.sort_unstable(); ids.dedup(); }
            let columns = vec![Column::new("id", DataType::Integer)];
            let values: Vec<Vec<Value>> = ids.iter().enumerate().map(|(i,_)| match kinds.get(i).copied().unwrap_or(0) {
                0 => vec![Value::Integer(i as i64)],
                1 => vec![Value::Null],
                2 => vec![],
                3 => vec![Value::Text("wrong type".into())],
                _ => vec![Value::Integer(1), Value::Integer(2)],
            }).collect();
            let image = TableImage {name:"t".into(),columns,next_row_id:counter,table_id:0, rows:ids.iter().copied().zip(values.clone()).collect()};
            for rows in [ViewRows::Image(&image.rows), ViewRows::Memory {ids:&ids,values:&values}] {
                let view = TableView {rows,..image.view()};
                let result = validate_views(&[view]).map_err(|e|e.to_string());
                let reference = {let _guard = ForceValidationHash::new();validate_views(&[view]).map_err(|e|e.to_string())};
                proptest::prop_assert_eq!(result,reference);
            }
        }
    }

    #[test]
    fn ordered_validation_extremes_and_late_duplicates_keep_first_error() {
        for ids in [
            vec![],
            vec![1],
            vec![1, 3, u64::MAX - 1],
            vec![3, 1],
            vec![1, 2, 1],
            vec![0, 1],
            vec![1, u64::MAX],
        ] {
            let rows: Vec<_> = ids.iter().map(|_| vec![Value::Integer(1)]).collect();
            let columns = vec![Column::new("id", DataType::Integer)];
            let view = TableView {
                name: "t",
                columns: &columns,
                next_row_id: u64::MAX,
                rows: ViewRows::Memory {
                    ids: &ids,
                    values: &rows,
                },
            };
            assert_eq!(
                view.rows.strictly_ordered(),
                ids.windows(2).all(|p| p[0] < p[1])
            );
            let actual = validate_views(&[view]).map_err(|e| e.to_string());
            let reference = {
                let _guard = ForceValidationHash::new();
                validate_views(&[view]).map_err(|e| e.to_string())
            };
            assert_eq!(actual, reference);
        }
        let ids = [1, 2, 1];
        let rows = vec![
            vec![Value::Text("bad".into())],
            vec![Value::Integer(1)],
            vec![Value::Integer(2)],
        ];
        let columns = vec![Column::new("id", DataType::Integer)];
        let view = TableView {
            name: "t",
            columns: &columns,
            next_row_id: 4,
            rows: ViewRows::Memory {
                ids: &ids,
                values: &rows,
            },
        };
        assert!(
            validate_views(&[view])
                .unwrap_err()
                .to_string()
                .contains("does not match its column")
        );
    }

    #[test]
    #[ignore = "release microbenchmark of full row validation"]
    fn profile_validation53() {
        use std::hint::black_box;
        let columns = vec![
            Column::new("id", DataType::Integer),
            Column::new("name", DataType::Text),
            Column::new("active", DataType::Boolean),
            Column::new("bucket", DataType::Integer),
        ];
        for count in [1_000usize, 10_000, 100_000] {
            let values: Vec<_> = (0..count)
                .map(|i| {
                    vec![
                        Value::Integer(i as i64),
                        Value::Text(format!("row{i}")),
                        Value::Boolean(i % 2 == 0),
                        Value::Integer((i % 10) as i64),
                    ]
                })
                .collect();
            for order in ["sorted", "early", "late"] {
                let mut ids: Vec<u64> = (1..=count as u64).collect();
                if order == "early" {
                    ids.swap(0, 1);
                }
                if order == "late" {
                    ids.swap(count - 2, count - 1);
                }
                let view = TableView {
                    name: "t",
                    columns: &columns,
                    next_row_id: count as u64 + 1,
                    rows: ViewRows::Memory {
                        ids: &ids,
                        values: &values,
                    },
                };
                for hashed in [false, true] {
                    let _guard = hashed.then(ForceValidationHash::new);
                    validate_views(&[view]).unwrap();
                }
                for n in 0..5 {
                    for hashed in if n % 2 == 0 {
                        [false, true]
                    } else {
                        [true, false]
                    } {
                        let _guard = hashed.then(ForceValidationHash::new);
                        let started = std::time::Instant::now();
                        for _ in 0..20 {
                            black_box(validate_views(black_box(&[view]))).unwrap();
                        }
                        println!(
                            "validation53 rows={count} order={order} n={n} hashed={hashed} ns_per_call={}",
                            started.elapsed().as_nanos() / 20
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn live_view_validation_matches_owned_errors_and_rejects_misalignment() {
        for case in 0..9 {
            let mut input = image(
                "users",
                vec![(
                    1,
                    vec![
                        Value::Integer(7),
                        Value::Text("name".into()),
                        Value::Boolean(true),
                    ],
                )],
                2,
            );
            match case {
                0 => {}
                1 => input.name.clear(),
                2 => input.next_row_id = 0,
                3 => input.rows[0].0 = 0,
                4 => input.rows.push(input.rows[0].clone()),
                5 => input.rows[0].1.clear(),
                6 => input.rows[0].1[0] = Value::Text("bad".into()),
                7 => input.rows[0].0 = 2,
                _ => input.rows[0].1[1] = Value::Text("x".repeat(10000)),
            }
            assert_eq!(validate(&[&input]).is_ok(), case == 0);
            let ids: Vec<_> = input.rows.iter().map(|r| r.0).collect();
            let rows: Vec<_> = input.rows.iter().map(|r| r.1.clone()).collect();
            let view = TableView {
                name: &input.name,
                columns: &input.columns,
                next_row_id: input.next_row_id,
                rows: ViewRows::Memory {
                    ids: &ids,
                    values: &rows,
                },
            };
            assert_eq!(
                validate(&[&input]).map_err(|e| e.to_string()),
                validate_views(&[view]).map_err(|e| e.to_string()),
                "case {case}"
            );
        }
        let input = image(
            "users",
            vec![(
                1,
                vec![
                    Value::Integer(7),
                    Value::Text("name".into()),
                    Value::Boolean(true),
                ],
            )],
            2,
        );
        let rows = vec![vec![Value::Integer(7)]];
        let mut views = [TableView {
            rows: ViewRows::Memory {
                ids: &[],
                values: &rows,
            },
            ..input.view()
        }];
        let path = TempPath::new();
        let (mut store, _) = Store::open(path.path()).unwrap();
        let before = fs::read(path.path()).unwrap();
        assert!(matches!(
            store.publish_views(&mut views, &[]),
            Err(StepError::BeforeCommit(_))
        ));
        assert_eq!(fs::read(path.path()).unwrap(), before);
        views[0].rows = ViewRows::Memory {
            ids: &[1, 2],
            values: &rows,
        };
        assert!(validate_views(&views).is_err());
        assert_eq!(
            validate(&[&input, &input]).unwrap_err().to_string(),
            validate_views(&[input.view(), input.view()])
                .unwrap_err()
                .to_string()
        );
    }

    #[test]
    fn row_lookup_keeps_unordered_ids_errors_and_recovery() {
        for ids in [[1_u64, 3, 7], [7, 1, 3]] {
            let base = TempPath::new();
            let indexes = vec![IndexImage {
                name: "idx_users_id".to_string(),
                table: "users".to_string(),
                column: "id".to_string(),
            }];
            let (empty, _) = Store::open(base.path()).unwrap();
            drop(empty);
            Store::migrate(base.path()).unwrap();
            let (mut seed, _) = Store::open(base.path()).unwrap();
            seed.publish_indexes(
                &[image(
                    "users",
                    ids.iter()
                        .map(|id| (*id, sample(*id as i64, "seed")))
                        .collect(),
                    10,
                )],
                &indexes,
            )
            .unwrap();
            drop(seed);
            let fast_file = TempPath::new();
            let old_file = TempPath::new();
            fs::copy(base.path(), fast_file.path()).unwrap();
            fs::copy(base.path(), old_file.path()).unwrap();
            let (mut fast, _) = Store::open(fast_file.path()).unwrap();
            let (mut old, _) = Store::open(old_file.path()).unwrap();
            assert_eq!(fast.stored_row_ids("users"), Some(ids.as_slice()));
            for changes in [
                vec![(3, sample(31, "changed")), (9, sample(9, "missing"))],
                vec![(1, sample(11, "first")), (1, sample(12, "duplicate"))],
            ] {
                let before = fs::read(fast_file.path()).unwrap();
                let fast_error = fast.publish_row_changes("users", &changes).unwrap_err();
                let old_error = {
                    let _guard = crate::storage::ForceRowMap::new();
                    old.publish_row_changes("users", &changes).unwrap_err()
                };
                assert!(matches!(fast_error, StepError::BeforeCommit(_)));
                assert!(matches!(old_error, StepError::BeforeCommit(_)));
                assert_eq!(
                    fast_error.into_db().to_string(),
                    old_error.into_db().to_string()
                );
                assert_eq!(fs::read(fast_file.path()).unwrap(), before);
                assert_eq!(fs::read(old_file.path()).unwrap(), before);
                assert_eq!(fast.stored_row_ids("users"), Some(ids.as_slice()));
            }
            let changes = vec![
                (3, sample(30, &"long".repeat(100))),
                (7, sample(70, "updated")),
            ];
            fast.publish_row_changes("users", &changes).unwrap();
            {
                let _guard = crate::storage::ForceRowMap::new();
                old.publish_row_changes("users", &changes).unwrap();
            }
            assert_eq!(
                fs::read(fast_file.path()).unwrap(),
                fs::read(old_file.path()).unwrap()
            );
            for deleted in [vec![7, 9], vec![3, 3], vec![0]] {
                let before = fs::read(fast_file.path()).unwrap();
                let error = fast
                    .publish_deletes("users", &deleted, &[], &indexes)
                    .unwrap_err();
                let reference = {
                    let _guard = crate::storage::ForceRowMap::new();
                    old.publish_deletes("users", &deleted, &[], &indexes)
                        .unwrap_err()
                };
                assert!(matches!(error, StepError::BeforeCommit(_)));
                assert_eq!(error.into_db().to_string(), reference.into_db().to_string());
                assert_eq!(fs::read(fast_file.path()).unwrap(), before);
                assert_eq!(fs::read(old_file.path()).unwrap(), before);
            }
            fast.inject = Some(Inject::AfterLogSync);
            old.inject = Some(Inject::AfterLogSync);
            assert!(matches!(
                fast.publish_deletes("users", &[3, 7], &[], &indexes),
                Err(StepError::AfterCommit(_))
            ));
            {
                let _guard = crate::storage::ForceRowMap::new();
                assert!(matches!(
                    old.publish_deletes("users", &[3, 7], &[], &indexes),
                    Err(StepError::AfterCommit(_))
                ));
            }
            assert_eq!(
                fs::read(wal::path_for(fast_file.path())).unwrap(),
                fs::read(wal::path_for(old_file.path())).unwrap()
            );
            drop(fast);
            drop(old);
            let (mut fast, fast_rows) = Store::open(fast_file.path()).unwrap();
            let (mut old, old_rows) = Store::open(old_file.path()).unwrap();
            assert_eq!(fast_rows[0].rows, old_rows[0].rows);
            assert_eq!(fast.stored_row_ids("users"), Some([1].as_slice()));
            fast.publish_row_changes("users", &[(1, sample(99, "after recovery"))])
                .unwrap();
            {
                let _guard = crate::storage::ForceRowMap::new();
                old.publish_row_changes("users", &[(1, sample(99, "after recovery"))])
                    .unwrap();
            }
            assert_eq!(
                fs::read(fast_file.path()).unwrap(),
                fs::read(old_file.path()).unwrap()
            );
        }
    }

    #[test]
    fn row_lookup_keeps_corruption_before_a_later_missing_update() {
        for ids in [[1_u64, 3, 7], [7, 1, 3]] {
            for mapped in [false, true] {
                let file = TempPath::new();
                let (mut store, _) = Store::open(file.path()).unwrap();
                store
                    .publish(&[image(
                        "users",
                        ids.iter()
                            .map(|id| (*id, sample(*id as i64, "seed")))
                            .collect(),
                        10,
                    )])
                    .unwrap();
                let before = fs::read(file.path()).unwrap();
                let link = store.state.tables["users"].links[0];
                let page = store.pager.cached_page_mut(link.page).unwrap();
                // An impossible value count corrupts the first requested record.
                page::cell_mut(page, link.slot).unwrap()[20..22]
                    .copy_from_slice(&u16::MAX.to_le_bytes());
                let _guard = mapped.then(crate::storage::ForceRowMap::new);
                let error = store
                    .publish_row_changes(
                        "users",
                        &[
                            (ids[0], sample(99, "first")),
                            (9, sample(9, "missing later")),
                        ],
                    )
                    .unwrap_err();
                assert!(matches!(error, StepError::BeforeCommit(_)));
                assert_eq!(
                    error.into_db().to_string(),
                    page::corrupt(link.page).to_string()
                );
                assert_eq!(fs::read(file.path()).unwrap(), before);
                assert_eq!(store.stored_row_ids("users"), Some(ids.as_slice()));
            }
        }
    }

    #[test]
    fn preserves_row_ids_nulls_and_order_across_reopen() {
        let file = TempPath::new();
        let rows = vec![
            (
                1,
                vec![
                    Value::Integer(1),
                    Value::Text("Ada".to_string()),
                    Value::Boolean(true),
                ],
            ),
            (2, vec![Value::Integer(i64::MIN), Value::Null, Value::Null]),
        ];
        {
            let (mut store, loaded) = Store::open(file.path()).unwrap();
            assert!(loaded.is_empty());
            store.publish(&[image("users", rows.clone(), 3)]).unwrap();
        }
        let (mut store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "users");
        assert_eq!(loaded[0].next_row_id, 3);
        assert_eq!(loaded[0].rows, rows);

        let updated = vec![
            rows[0].clone(),
            (
                2,
                vec![
                    Value::Integer(9),
                    Value::Text("Bea".to_string()),
                    Value::Boolean(false),
                ],
            ),
        ];
        store
            .publish(&[image("users", updated.clone(), 3)])
            .unwrap();
        drop(store);
        let (mut store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows, updated);

        store
            .publish(&[image("users", vec![updated[1].clone()], 3)])
            .unwrap();
        drop(store);
        let (_, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows, vec![updated[1].clone()]);
        assert_eq!(loaded[0].rows[0].0, 2);
    }

    #[test]
    fn spans_pages_and_reuses_freed_pages() {
        let file = TempPath::new();
        let text = "x".repeat(1500);
        let rows: Vec<(u64, Vec<Value>)> = (1..=6)
            .map(|id| {
                (
                    id,
                    vec![
                        Value::Integer(id as i64),
                        Value::Text(text.clone()),
                        Value::Boolean(id % 2 == 0),
                    ],
                )
            })
            .collect();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store.publish(&[image("wide", rows.clone(), 7)]).unwrap();
        let wide_len = fs::metadata(file.path()).unwrap().len();
        assert!(wide_len > u64::try_from(PAGE_SIZE * 3).unwrap());

        store.publish(&[image("wide", Vec::new(), 7)]).unwrap();
        let empty_len = fs::metadata(file.path()).unwrap().len();
        store.publish(&[image("wide", rows.clone(), 7)]).unwrap();
        let reused_len = fs::metadata(file.path()).unwrap().len();
        assert!(reused_len <= empty_len);

        drop(store);
        let (_, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows, rows);
    }

    #[test]
    fn rejects_a_bad_version_and_a_truncated_file() {
        let file = TempPath::new();
        {
            let (store, _) = Store::open(file.path()).unwrap();
            drop(store);
        }
        let mut bytes = fs::read(file.path()).unwrap();
        bytes.truncate(100);
        fs::write(file.path(), &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert_eq!(error.to_string(), "database file is truncated");

        let file = TempPath::new();
        {
            let (store, _) = Store::open(file.path()).unwrap();
            drop(store);
        }
        let mut bytes = fs::read(file.path()).unwrap();
        bytes[32..36].copy_from_slice(&99u32.to_le_bytes());
        let mut page = Page::new();
        page.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        page::seal(&mut page);
        bytes[..PAGE_SIZE].copy_from_slice(page.as_slice());
        fs::write(file.path(), &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert_eq!(error.to_string(), "unsupported database format version 99");

        let file = TempPath::new();
        {
            let (store, _) = Store::open(file.path()).unwrap();
            drop(store);
        }
        let mut bytes = fs::read(file.path()).unwrap();
        bytes[24..32].copy_from_slice(b"NOTRUST!");
        let mut page = Page::new();
        page.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        page::seal(&mut page);
        bytes[..PAGE_SIZE].copy_from_slice(page.as_slice());
        fs::write(file.path(), &bytes).unwrap();
        let error = match Store::open(file.path()) {
            Err(error) => error,
            Ok(_) => panic!("bad magic opened"),
        };
        assert_eq!(error.to_string(), "invalid database header");

        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish(&[image(
                    "users",
                    vec![(
                        1,
                        vec![
                            Value::Integer(1),
                            Value::Text("Ada".to_string()),
                            Value::Boolean(true),
                        ],
                    )],
                    2,
                )])
                .unwrap();
        }
        let mut bytes = fs::read(file.path()).unwrap();
        bytes[80] ^= 0xFF;
        fs::write(file.path(), &bytes).unwrap();
        let error = match Store::open(file.path()) {
            Err(error) => error,
            Ok(_) => panic!("corrupt page opened"),
        };
        assert_eq!(error.to_string(), "database page 0 is corrupt");
    }

    #[test]
    fn rejects_a_duplicated_free_page_id() {
        let file = TempPath::new();
        {
            let (store, _) = Store::open(file.path()).unwrap();
            drop(store);
        }
        let mut bytes = fs::read(file.path()).unwrap();
        bytes[40..44].copy_from_slice(&4u32.to_le_bytes());
        bytes[52..56].copy_from_slice(&2u32.to_le_bytes());
        bytes[72..76].copy_from_slice(&2u32.to_le_bytes());
        bytes[76..80].copy_from_slice(&2u32.to_le_bytes());
        let mut meta = Page::new();
        meta.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        page::seal(&mut meta);
        bytes[..PAGE_SIZE].copy_from_slice(meta.as_slice());
        for id in [2, 3] {
            let mut free = Page::new();
            page::write_free_data(&mut free, id);
            page::seal(&mut free);
            bytes.extend_from_slice(free.as_slice());
        }
        fs::write(file.path(), &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert_eq!(error.to_string(), "database file is corrupt");
    }

    fn sample(id: i64, name: &str) -> Vec<Value> {
        vec![
            Value::Integer(id),
            Value::Text(name.to_string()),
            Value::Boolean(true),
        ]
    }

    fn read_meta(path: &Path) -> page::Meta {
        let bytes = fs::read(path).unwrap();
        let mut page = Page::new();
        page.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        page::read_meta(&page).unwrap()
    }

    fn heap_images(path: &Path) -> Vec<Vec<u8>> {
        fs::read(path)
            .unwrap()
            .chunks(PAGE_SIZE)
            .filter(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_HEAP)
            .map(<[u8]>::to_vec)
            .collect()
    }

    #[test]
    fn leaves_an_unmodified_heap_page_unchanged() {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store
            .publish(&[
                image("notes", vec![(1, sample(1, "note"))], 2),
                image("users", vec![(1, sample(1, "Ada"))], 2),
            ])
            .unwrap();
        let before = heap_images(file.path());
        let before_len = fs::metadata(file.path()).unwrap().len();
        store
            .publish(&[
                image("notes", vec![(1, sample(1, "note"))], 2),
                image("users", vec![(1, sample(1, "Bea"))], 2),
            ])
            .unwrap();
        let after = heap_images(file.path());
        assert_eq!(fs::metadata(file.path()).unwrap().len(), before_len);
        assert_eq!(before.len(), 2);
        assert_eq!(after.len(), 2);
        let unchanged = before.iter().filter(|page| after.contains(page)).count();
        assert_eq!(unchanged, 1);
        assert_eq!(read_meta(file.path()).commit_id, 2);
        assert!(
            wal::path_for(file.path())
                .metadata()
                .map(|m| m.len())
                .unwrap_or(0)
                == 0
        );
    }

    #[test]
    fn reuses_a_freed_page_without_growing_the_file() {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        store.publish(&[image("users", vec![], 2)]).unwrap();
        let after_delete = fs::metadata(file.path()).unwrap().len();
        store
            .publish(&[image("users", vec![(2, sample(2, "Bea"))], 3)])
            .unwrap();
        assert!(fs::metadata(file.path()).unwrap().len() <= after_delete);
        drop(store);
        let (_, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows[0].0, 2);
    }

    #[test]
    fn discards_an_incomplete_log_and_keeps_the_previous_rows() {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        store.set_inject(Inject::BeforeLogSync);
        let error = store
            .publish(&[image(
                "users",
                vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                3,
            )])
            .unwrap_err();
        assert!(matches!(error, StepError::BeforeCommit(_)));
        drop(store);
        let (_, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 1);
        assert_eq!(wal::path_for(file.path()).metadata().unwrap().len(), 0);
    }

    #[test]
    fn replays_a_synced_log_when_the_checkpoint_did_not_start() {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        store.set_inject(Inject::AfterLogSync);
        let error = store
            .publish(&[image(
                "users",
                vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                3,
            )])
            .unwrap_err();
        let StepError::AfterCommit(error) = error else {
            panic!("expected a fenced commit");
        };
        assert!(error.to_string().contains("checkpoint did not finish"));
        let again = store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap_err();
        assert!(
            again
                .into_db()
                .to_string()
                .contains("checkpoint did not finish")
        );
        drop(store);
        let (_, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 2);
        assert_eq!(loaded[0].rows[1].0, 2);
    }

    #[test]
    fn replay_indexed_growth_across_checkpoint_batch_boundaries() {
        let initial = milestone78_initial(512);
        let expected = milestone78_next(&initial, 0, 512);
        let indexes = milestone78_indexes();
        for stop in [63, 64, 65] {
            let file = TempPath::new();
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.publish(&initial).unwrap();
            drop(store);
            Store::migrate(file.path()).unwrap();
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.publish_indexes(&initial, &indexes).unwrap();
            store.set_inject(Inject::DuringCheckpoint(stop));
            let err = store.publish_indexes(&expected, &indexes).unwrap_err();
            assert!(matches!(err, StepError::AfterCommit(_)));
            drop(store);
            for _ in 0..2 {
                let (mut reopened, loaded) = Store::open(file.path()).unwrap();
                milestone78_check(&mut reopened, &loaded, &expected);
            }
        }
    }

    #[test]
    fn replays_a_checkpoint_that_stopped_after_one_page() {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store.set_inject(Inject::DuringCheckpoint(1));
        let error = store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap_err();
        assert!(matches!(error, StepError::AfterCommit(_)));
        drop(store);
        let (_, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 1);
        assert_eq!(read_meta(file.path()).commit_id, 1);
    }

    #[test]
    fn recovery_is_idempotent_and_a_damaged_log_is_not_applied() {
        let committed = [
            Inject::AfterLogSync,
            Inject::DuringCheckpoint(0),
            Inject::DuringCheckpoint(1),
            Inject::AfterDbSync,
            Inject::BeforeLogClear,
            Inject::CommitSyncFailed,
        ];
        for inject in committed {
            let file = TempPath::new();
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
                .unwrap();
            store.set_inject(inject);
            let error = store
                .publish(&[image(
                    "users",
                    vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                    3,
                )])
                .unwrap_err();
            assert!(
                matches!(error, StepError::AfterCommit(_)),
                "{inject:?} {error:?}"
            );
            let message = error.into_db().to_string();
            let expected = match inject {
                Inject::CommitSyncFailed => "durability is unknown",
                Inject::AfterLogSync => "injected failure after the redo log was synced",
                Inject::DuringCheckpoint(_) => "injected failure during checkpoint",
                Inject::AfterDbSync | Inject::BeforeLogClear => {
                    "injected failure before the redo log was cleared"
                }
                Inject::BeforeLogSync => unreachable!("handled below"),
            };
            assert!(message.contains(expected), "{inject:?}: {message}");
            assert!(wal::path_for(file.path()).metadata().unwrap().len() > 0);
            drop(store);
            let (store, first) = Store::open(file.path()).unwrap();
            assert_eq!(first[0].rows.len(), 2, "{inject:?}");
            assert_eq!(first[0].rows[1].0, 2, "{inject:?}");
            drop(store);
            let (store, second) = Store::open(file.path()).unwrap();
            assert_eq!(second[0].rows, first[0].rows, "{inject:?}");
            drop(store);
            assert_eq!(wal::path_for(file.path()).metadata().unwrap().len(), 0);
        }

        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        store.set_inject(Inject::BeforeLogSync);
        assert!(matches!(
            store.publish(&[image(
                "users",
                vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                3,
            )]),
            Err(StepError::BeforeCommit(_))
        ));
        drop(store);
        let (store, first) = Store::open(file.path()).unwrap();
        assert_eq!(first[0].rows.len(), 1);
        drop(store);
        let (_, second) = Store::open(file.path()).unwrap();
        assert_eq!(second[0].rows.len(), 1);
        assert_eq!(wal::path_for(file.path()).metadata().unwrap().len(), 0);

        let file = TempPath::new();
        {
            let (store, _) = Store::open(file.path()).unwrap();
            drop(store);
        }
        let before = fs::read(file.path()).unwrap();
        let meta = read_meta(file.path());
        let mut page = Page::new();
        page.as_mut_slice().copy_from_slice(&before[..PAGE_SIZE]);
        let mut log = wal::encode_committed(&wal::Plan {
            nonce: meta.nonce,
            base_commit: meta.commit_id,
            frames: &[(0, page)],
        })
        .unwrap();
        let checksum_at = log.len() - 32 + 12;
        log[checksum_at] ^= 0xff;
        let wal_path = wal::path_for(file.path());
        fs::write(&wal_path, &log).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("damaged"), "{error}");
        assert_eq!(fs::read(file.path()).unwrap(), before);
        assert!(fs::metadata(&wal_path).unwrap().len() > 0);
    }

    #[test]
    fn a_recovered_page_with_corrupt_bytes_is_not_installed() {
        let file = TempPath::new();
        {
            let (store, _) = Store::open(file.path()).unwrap();
            drop(store);
        }
        let before = fs::read(file.path()).unwrap();
        let meta = read_meta(file.path());
        let mut page = Page::new();
        page.as_mut_slice().copy_from_slice(&before[..PAGE_SIZE]);
        page.as_mut_slice()[PAGE_SIZE - 1] ^= 0xff;
        let log = wal::encode_committed(&wal::Plan {
            nonce: meta.nonce,
            base_commit: meta.commit_id,
            frames: &[(0, page)],
        })
        .unwrap();
        let wal_path = wal::path_for(file.path());
        fs::write(&wal_path, &log).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("corrupt"), "{error}");
        assert_eq!(fs::read(file.path()).unwrap(), before);
        assert!(fs::metadata(&wal_path).unwrap().len() > 0);
    }

    #[test]
    fn a_recovered_heap_insert_keeps_the_matching_index_entry() {
        let visible = [
            Inject::CommitSyncFailed,
            Inject::AfterLogSync,
            Inject::DuringCheckpoint(0),
            Inject::DuringCheckpoint(1),
        ];
        for inject in visible {
            let (file, _, _) = migrated_users(vec![(1, sample(1, "Ada"))], 2);
            {
                let (mut store, _) = Store::open(file.path()).unwrap();
                store
                    .publish_indexes(
                        &[image("users", vec![(1, sample(1, "Ada"))], 2)],
                        &[id_index()],
                    )
                    .unwrap();
                store.set_inject(inject);
                let error = store
                    .publish_indexes(
                        &[image(
                            "users",
                            vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                            3,
                        )],
                        &[id_index()],
                    )
                    .unwrap_err();
                assert!(
                    matches!(error, StepError::AfterCommit(_)),
                    "{inject:?} {error:?}"
                );
            }
            for _ in 0..2 {
                let (mut store, loaded) = Store::open(file.path()).unwrap();
                assert_eq!(loaded[0].rows.len(), 2, "{inject:?}");
                assert_eq!(loaded[0].rows[1].0, 2, "{inject:?}");
                let root = store.index_root("idx_users_id").unwrap();
                assert_eq!(store.read_index_equal(root, 1).unwrap(), vec![(1, 1)]);
                assert_eq!(store.read_index_equal(root, 2).unwrap(), vec![(2, 2)]);
            }
        }

        let (file, _, _) = migrated_users(vec![(1, sample(1, "Ada"))], 2);
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(
                    &[image("users", vec![(1, sample(1, "Ada"))], 2)],
                    &[id_index()],
                )
                .unwrap();
            store.set_inject(Inject::BeforeLogSync);
            let error = store
                .publish_indexes(
                    &[image(
                        "users",
                        vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                        3,
                    )],
                    &[id_index()],
                )
                .unwrap_err();
            assert!(matches!(error, StepError::BeforeCommit(_)));
        }
        let (mut store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 1);
        let root = store.index_root("idx_users_id").unwrap();
        assert_eq!(store.read_index_equal(root, 1).unwrap(), vec![(1, 1)]);
        assert!(store.read_index_equal(root, 2).unwrap().is_empty());
    }

    #[test]
    fn recovery_stress_repeats_checkpoints_and_keeps_duplicate_keys() {
        #[derive(Clone)]
        struct Row {
            id: u64,
            key: i64,
            name: &'static str,
        }
        fn rows(expected: &[Row]) -> Vec<(u64, Vec<Value>)> {
            expected
                .iter()
                .map(|row| (row.id, sample(row.key, row.name)))
                .collect()
        }
        fn keys(expected: &[Row], key: i64) -> Vec<(i64, u64)> {
            expected
                .iter()
                .filter(|row| row.key == key)
                .map(|row| (row.key, row.id))
                .collect()
        }
        fn assert_recovered(path: &Path, expected: &[Row]) {
            for _ in 0..3 {
                let (mut store, loaded) = Store::open(path).unwrap();
                assert_eq!(loaded.len(), 1);
                assert_eq!(loaded[0].rows.len(), expected.len());
                for (got, want) in loaded[0].rows.iter().zip(expected) {
                    assert_eq!(got.0, want.id);
                    assert_eq!(got.1[0], Value::Integer(want.key));
                    assert_eq!(got.1[1], Value::Text(want.name.to_string()));
                    assert_eq!(got.1[2], Value::Boolean(true));
                }
                let root = store.index_root("idx_users_id").unwrap();
                let mut seen = Vec::new();
                for row in expected {
                    if !seen.contains(&row.key) {
                        seen.push(row.key);
                    }
                }
                for key in seen {
                    assert_eq!(
                        store.read_index_equal(root, key).unwrap(),
                        keys(expected, key)
                    );
                }
                drop(store);
            }
            assert_eq!(wal::path_for(path).metadata().unwrap().len(), 0);
        }

        let indexes = [id_index()];
        let (file, _, _) = migrated_users(vec![(1, sample(7, "Ada"))], 2);
        let mut expected = vec![Row {
            id: 1,
            key: 7,
            name: "Ada",
        }];
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(&[image("users", rows(&expected), 2)], &indexes)
                .unwrap();
        }

        for step in 0..4u32 {
            expected.push(Row {
                id: u64::from(step) + 2,
                key: 7,
                name: "Dup",
            });
            let next = expected.last().unwrap().id + 1;
            {
                let (mut store, _) = Store::open(file.path()).unwrap();
                store.set_inject(Inject::DuringCheckpoint(step % 2));
                let error = store
                    .publish_indexes(&[image("users", rows(&expected), next)], &indexes)
                    .unwrap_err();
                let StepError::AfterCommit(error) = error else {
                    panic!("expected a fenced checkpoint");
                };
                assert!(
                    error
                        .to_string()
                        .contains("injected failure during checkpoint"),
                    "{error}"
                );
            }
            assert_recovered(file.path(), &expected);
        }

        expected[0].name = "Ada2";
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.set_inject(Inject::AfterLogSync);
            let error = store
                .publish_indexes(&[image("users", rows(&expected), 6)], &indexes)
                .unwrap_err();
            assert!(matches!(error, StepError::AfterCommit(_)));
        }
        assert_recovered(file.path(), &expected);

        let removed = expected.pop().unwrap();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.set_inject(Inject::CommitSyncFailed);
            let error = store
                .publish_indexes(&[image("users", rows(&expected), removed.id + 1)], &indexes)
                .unwrap_err();
            let StepError::AfterCommit(error) = error else {
                panic!("expected an uncertain commit");
            };
            let message = error.to_string();
            assert!(message.contains("durability is unknown"), "{message}");
            assert!(message.contains("not a confirmed rollback"), "{message}");
            assert!(!message.contains("rolled back"), "{message}");
        }
        assert_recovered(file.path(), &expected);

        expected.push(Row {
            id: 6,
            key: 9,
            name: "Zy",
        });
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(&[image("users", rows(&expected), 7)], &indexes)
                .unwrap();
        }
        assert_recovered(file.path(), &expected);

        {
            let (store, _) = Store::open(file.path()).unwrap();
            let error = Store::open(file.path()).unwrap_err();
            assert!(error.to_string().contains("is locked"), "{error}");
            drop(store);
        }

        let snapshot = fs::read(file.path()).unwrap();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.set_inject(Inject::AfterLogSync);
            let mut extra = expected.clone();
            extra.push(Row {
                id: 8,
                key: 9,
                name: "Gone",
            });
            let error = store
                .publish_indexes(&[image("users", rows(&extra), 9)], &indexes)
                .unwrap_err();
            assert!(matches!(error, StepError::AfterCommit(_)));
        }
        let wal_path = wal::path_for(file.path());
        let log = fs::read(&wal_path).unwrap();
        assert!(log.len() > 120);
        fs::write(&wal_path, &log[..120]).unwrap();
        assert_recovered(file.path(), &expected);
        assert_eq!(fs::read(file.path()).unwrap(), snapshot);

        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.set_inject(Inject::AfterLogSync);
            let mut extra = expected.clone();
            extra.push(Row {
                id: 8,
                key: 9,
                name: "Gone",
            });
            let error = store
                .publish_indexes(&[image("users", rows(&extra), 9)], &indexes)
                .unwrap_err();
            assert!(matches!(error, StepError::AfterCommit(_)));
        }
        let mut damaged = fs::read(&wal_path).unwrap();
        let checksum_at = damaged.len() - 32 + 12;
        damaged[checksum_at] ^= 0xff;
        let wal_len = damaged.len();
        fs::write(&wal_path, &damaged).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("damaged"), "{error}");
        assert_eq!(fs::read(file.path()).unwrap(), snapshot);
        assert_eq!(fs::metadata(&wal_path).unwrap().len(), wal_len as u64);
    }

    #[test]
    fn clears_a_log_that_was_already_applied_to_the_database() {
        for inject in [Inject::AfterDbSync, Inject::BeforeLogClear] {
            let file = TempPath::new();
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.set_inject(inject);
            let error = store
                .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
                .unwrap_err();
            assert!(matches!(error, StepError::AfterCommit(_)));
            assert!(fs::metadata(wal::path_for(file.path())).unwrap().len() > 0);
            drop(store);
            let (_, loaded) = Store::open(file.path()).unwrap();
            assert_eq!(loaded[0].rows.len(), 1);
            assert_eq!(wal::path_for(file.path()).metadata().unwrap().len(), 0);
            let (_, again) = Store::open(file.path()).unwrap();
            assert_eq!(again[0].rows.len(), 1);
        }
    }

    #[test]
    fn refuses_a_log_with_the_wrong_nonce_or_commit_id() {
        let file = TempPath::new();
        {
            let (store, _) = Store::open(file.path()).unwrap();
            drop(store);
        }
        let meta = read_meta(file.path());
        let bytes = fs::read(file.path()).unwrap();
        let mut page = Page::new();
        page.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        let foreign = wal::encode_committed(&wal::Plan {
            nonce: meta.nonce.wrapping_add(1),
            base_commit: meta.commit_id,
            frames: &[(0, page)],
        })
        .unwrap();
        let wal_path = wal::path_for(file.path());
        fs::write(&wal_path, &foreign).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("does not belong"));
        assert!(fs::metadata(&wal_path).unwrap().len() > 0);

        let mut page = Page::new();
        page.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        let conflict = wal::encode_committed(&wal::Plan {
            nonce: meta.nonce,
            base_commit: meta.commit_id.wrapping_add(4),
            frames: &[(0, page)],
        })
        .unwrap();
        fs::write(&wal_path, conflict).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("conflicts"));
        assert!(fs::metadata(&wal_path).unwrap().len() > 0);
    }

    #[test]
    fn rejects_an_orphan_page_and_a_broken_heap_link() {
        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish(&[image(
                    "users",
                    vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                    3,
                )])
                .unwrap();
        }
        let mut bytes = fs::read(file.path()).unwrap();
        let mut extra = Page::new();
        page::init_slotted(&mut extra, page::TYPE_HEAP, 3);
        page::seal(&mut extra);
        bytes.extend_from_slice(extra.as_slice());
        bytes[40..44].copy_from_slice(&4u32.to_le_bytes());
        let mut meta = Page::new();
        meta.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        page::seal(&mut meta);
        bytes[..PAGE_SIZE].copy_from_slice(meta.as_slice());
        fs::write(file.path(), &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("corrupt"), "{error}");

        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish(&[image(
                    "users",
                    vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                    3,
                )])
                .unwrap();
        }
        let mut bytes = fs::read(file.path()).unwrap();
        let heap_index = bytes
            .chunks(PAGE_SIZE)
            .position(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_HEAP)
            .unwrap();
        let start = heap_index * PAGE_SIZE;
        let mut heap = Page::new();
        heap.as_mut_slice()
            .copy_from_slice(&bytes[start..start + PAGE_SIZE]);
        let slot = page::live_slots(&heap).unwrap()[0];
        let cell = page::cell_mut(&mut heap, slot).unwrap();
        cell[14..18].copy_from_slice(&99u32.to_le_bytes());
        page::seal(&mut heap);
        bytes[start..start + PAGE_SIZE].copy_from_slice(heap.as_slice());
        fs::write(file.path(), &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("corrupt"), "{error}");
    }

    #[test]
    fn requires_an_explicit_migration_from_version_1() {
        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
                .unwrap();
        }
        let mut bytes = fs::read(file.path()).unwrap();
        bytes[32..36].copy_from_slice(&1u32.to_le_bytes());
        let mut meta = Page::new();
        meta.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        page::seal(&mut meta);
        bytes[..PAGE_SIZE].copy_from_slice(meta.as_slice());
        fs::write(file.path(), &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("explicit migration"), "{error}");
        Store::migrate(file.path()).unwrap();
        let (mut store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 1);
        assert_eq!(loaded[0].table_id, 1);
        let before = fs::metadata(file.path()).unwrap().len();
        store
            .publish(&[image(
                "users",
                vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                3,
            )])
            .unwrap();
        let after = fs::metadata(file.path()).unwrap().len();
        assert!(after <= before + PAGE_SIZE as u64);
        drop(store);
        Store::migrate(file.path()).unwrap();
        let (store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(store.format_version(), 3);
        assert_eq!(loaded[0].rows.len(), 2);
        drop(store);
        let error = Store::migrate(file.path()).unwrap_err();
        assert!(
            error.to_string().contains("already format version 3"),
            "{error}"
        );
    }

    #[test]
    fn table_ids_are_not_reused_after_drop_and_restart() {
        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
                .unwrap();
            store
                .publish(&[
                    image("notes", vec![(1, sample(1, "n"))], 2),
                    image("users", vec![(1, sample(1, "Ada"))], 2),
                ])
                .unwrap();
            assert_eq!(store.state.tables["users"].table_id, 1);
            assert_eq!(store.state.tables["notes"].table_id, 2);
            store
                .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
                .unwrap();
            assert_eq!(store.state.next_table_id, 3);
        }
        let (mut store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(store.state.next_table_id, 3);
        store
            .publish(&[
                image("notes", vec![(1, sample(1, "again"))], 2),
                image("users", vec![(1, sample(1, "Ada"))], 2),
            ])
            .unwrap();
        assert_eq!(store.state.tables["notes"].table_id, 3);
    }

    #[test]
    fn an_interrupted_create_or_drop_keeps_the_table_id_high_water() {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        store.set_inject(Inject::AfterLogSync);
        let error = store
            .publish(&[
                image("notes", vec![(1, sample(1, "n"))], 2),
                image("users", vec![(1, sample(1, "Ada"))], 2),
            ])
            .unwrap_err();
        assert!(matches!(error, StepError::AfterCommit(_)));
        drop(store);

        let (mut store, loaded) = Store::open(file.path()).unwrap();
        let notes = loaded.iter().find(|table| table.name == "notes").unwrap();
        assert_eq!(notes.table_id, 2);
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        drop(store);

        let (mut store, _) = Store::open(file.path()).unwrap();
        store.set_inject(Inject::AfterLogSync);
        let error = store
            .publish(&[
                image("notes", vec![(1, sample(1, "again"))], 2),
                image("users", vec![(1, sample(1, "Ada"))], 2),
            ])
            .unwrap_err();
        assert!(matches!(error, StepError::AfterCommit(_)));
        drop(store);

        let (store, loaded) = Store::open(file.path()).unwrap();
        let notes = loaded.iter().find(|table| table.name == "notes").unwrap();
        assert_eq!(notes.table_id, 3);
        assert_eq!(store.state.next_table_id, 4);
    }

    #[test]
    fn rejects_an_invalid_or_exhausted_table_id_counter() {
        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
                .unwrap();
        }
        patch_page0(file.path(), |page| {
            page.as_mut_slice()[PAGE_SIZE - 4..PAGE_SIZE].copy_from_slice(&1u32.to_le_bytes());
        });
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("corrupt"), "{error}");

        let file = TempPath::new();
        {
            let (store, _) = Store::open(file.path()).unwrap();
            drop(store);
        }
        patch_page0(file.path(), |page| {
            page.as_mut_slice()[PAGE_SIZE - 4..PAGE_SIZE].copy_from_slice(&u32::MAX.to_le_bytes());
        });
        let (mut store, _) = Store::open(file.path()).unwrap();
        let error = store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap_err();
        let StepError::BeforeCommit(error) = error else {
            panic!("expected a pre-commit failure");
        };
        assert!(
            error.to_string().contains("table id space is exhausted"),
            "{error}"
        );
    }

    #[test]
    fn keeps_a_damaged_commit_record_and_a_foreign_incomplete_log() {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        store.set_inject(Inject::AfterLogSync);
        let error = store
            .publish(&[image(
                "users",
                vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                3,
            )])
            .unwrap_err();
        assert!(matches!(error, StepError::AfterCommit(_)));
        drop(store);
        let wal_path = wal::path_for(file.path());
        let before = fs::metadata(&wal_path).unwrap().len();
        let mut bytes = fs::read(&wal_path).unwrap();
        let checksum = bytes.len() - 32 + 12;
        bytes[checksum] ^= 0xff;
        fs::write(&wal_path, &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("damaged"), "{error}");
        assert_eq!(fs::metadata(&wal_path).unwrap().len(), before);

        let file = TempPath::new();
        {
            let (store, _) = Store::open(file.path()).unwrap();
            drop(store);
        }
        let meta = read_meta(file.path());
        let db = fs::read(file.path()).unwrap();
        let mut page = Page::new();
        page.as_mut_slice().copy_from_slice(&db[..PAGE_SIZE]);
        let foreign = wal::encode_uncommitted(&wal::Plan {
            nonce: meta.nonce.wrapping_add(1),
            base_commit: meta.commit_id,
            frames: &[(0, page)],
        })
        .unwrap();
        let wal_path = wal::path_for(file.path());
        fs::write(&wal_path, &foreign).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("does not belong"), "{error}");
        assert_eq!(fs::metadata(&wal_path).unwrap().len(), foreign.len() as u64);
    }

    #[test]
    fn a_legacy_file_without_a_high_water_mark_can_reuse_a_deleted_id_once() {
        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
                .unwrap();
            store
                .publish(&[
                    image("notes", vec![(1, sample(1, "n"))], 2),
                    image("users", vec![(1, sample(1, "Ada"))], 2),
                ])
                .unwrap();
            store
                .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
                .unwrap();
        }
        patch_page0(file.path(), |page| {
            page.as_mut_slice()[PAGE_SIZE - 4..PAGE_SIZE].copy_from_slice(&0u32.to_le_bytes());
        });
        let (mut store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].table_id, 1);
        assert_eq!(store.state.next_table_id, 2);
        store
            .publish(&[
                image("notes", vec![(1, sample(1, "again"))], 2),
                image("users", vec![(1, sample(1, "Ada"))], 2),
            ])
            .unwrap();
        assert_eq!(store.state.tables["notes"].table_id, 2);
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        drop(store);
        let (mut store, _) = Store::open(file.path()).unwrap();
        assert_eq!(store.state.next_table_id, 3);
        store
            .publish(&[
                image("notes", vec![(1, sample(1, "third"))], 2),
                image("users", vec![(1, sample(1, "Ada"))], 2),
            ])
            .unwrap();
        assert_eq!(store.state.tables["notes"].table_id, 3);
    }

    #[test]
    fn an_ambiguous_sync_leaves_the_database_bytes_unchanged() {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        let before = fs::read(file.path()).unwrap();
        let commit = read_meta(file.path()).commit_id;
        store.set_inject(Inject::CommitSyncFailed);
        let error = store
            .publish(&[image(
                "users",
                vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                3,
            )])
            .unwrap_err();
        assert!(matches!(error, StepError::AfterCommit(_)));
        assert_eq!(fs::read(file.path()).unwrap(), before);
        assert_eq!(read_meta(file.path()).commit_id, commit);
        let wal_path = wal::path_for(file.path());
        assert!(fs::metadata(&wal_path).unwrap().len() > 0);
        let error = store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap_err();
        assert!(matches!(error, StepError::AfterCommit(_)));
        drop(store);

        let (_, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 2);
        assert_eq!(fs::metadata(&wal_path).unwrap().len(), 0);
    }

    #[test]
    fn a_trailer_with_a_bad_length_or_a_disagreeing_meta_frame_is_kept() {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        store.set_inject(Inject::AfterLogSync);
        let error = store
            .publish(&[image(
                "users",
                vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                3,
            )])
            .unwrap_err();
        assert!(matches!(error, StepError::AfterCommit(_)));
        drop(store);
        let wal_path = wal::path_for(file.path());
        let before = fs::metadata(&wal_path).unwrap().len();
        let mut bytes = fs::read(&wal_path).unwrap();
        let count_at = bytes.len() - 32 + 8;
        bytes[count_at] ^= 0x01;
        fs::write(&wal_path, &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("damaged"), "{error}");
        assert_eq!(fs::metadata(&wal_path).unwrap().len(), before);

        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
                .unwrap();
        }
        let before = fs::read(file.path()).unwrap();
        let meta = read_meta(file.path());
        let mut old = Page::new();
        old.as_mut_slice().copy_from_slice(&before[..PAGE_SIZE]);
        let stale = wal::encode_committed(&wal::Plan {
            nonce: meta.nonce,
            base_commit: meta.commit_id,
            frames: &[(0, old)],
        })
        .unwrap();
        let wal_path = wal::path_for(file.path());
        fs::write(&wal_path, &stale).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("conflicts"), "{error}");
        assert_eq!(fs::read(file.path()).unwrap(), before);
        assert_eq!(fs::metadata(&wal_path).unwrap().len(), stale.len() as u64);
    }

    #[test]
    fn a_committed_log_that_repeats_a_page_is_kept() {
        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
                .unwrap();
        }
        let before = fs::read(file.path()).unwrap();
        let meta = read_meta(file.path());
        let mut updated = meta;
        updated.commit_id = meta.commit_id.checked_add(1).expect("commit id fits");
        let mut frame = Page::new();
        page::write_meta(&mut frame, updated, &[]).unwrap();
        page::seal(&mut frame);
        let mut again = Page::new();
        again.as_mut_slice().copy_from_slice(frame.as_slice());
        let bytes = wal::encode_committed(&wal::Plan {
            nonce: meta.nonce,
            base_commit: meta.commit_id,
            frames: &[(0, frame), (0, again)],
        })
        .unwrap();
        let wal_path = wal::path_for(file.path());
        fs::write(&wal_path, &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("conflicts"), "{error}");
        assert_eq!(fs::read(file.path()).unwrap(), before);
        assert_eq!(fs::metadata(&wal_path).unwrap().len(), bytes.len() as u64);
    }

    #[test]
    fn a_failed_open_does_not_keep_the_lock() {
        let file = TempPath::new();
        fs::write(file.path(), [0u8; 100]).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("truncated"), "{error}");
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("truncated"), "{error}");
        assert!(!error.to_string().contains("is locked"), "{error}");
    }

    #[test]
    fn a_single_row_insert_and_update_rewrite_only_the_changed_pages() {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store.publish(&[image("users", Vec::new(), 1)]).unwrap();
        let before = fs::read(file.path()).unwrap();
        let before_len = before.len();
        store
            .publish(&[image("users", vec![(1, sample(1, "Ada"))], 2)])
            .unwrap();
        let inserted = fs::read(file.path()).unwrap();
        assert_eq!(inserted.len(), before_len + PAGE_SIZE);
        assert_eq!(changed_pages(&before, &inserted), 3);

        store
            .publish(&[image("users", vec![(1, sample(1, "Bea"))], 2)])
            .unwrap();
        let updated = fs::read(file.path()).unwrap();
        assert_eq!(updated.len(), inserted.len());
        assert_eq!(changed_pages(&inserted, &updated), 2);

        store.publish(&[image("users", Vec::new(), 2)]).unwrap();
        let deleted = fs::read(file.path()).unwrap();
        assert_eq!(deleted.len(), updated.len());
        let freed = deleted
            .chunks(PAGE_SIZE)
            .filter(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_FREE)
            .count();
        assert_eq!(freed, 1);
        store
            .publish(&[image("users", vec![(2, sample(2, "Bea"))], 3)])
            .unwrap();
        assert_eq!(
            fs::metadata(file.path()).unwrap().len(),
            deleted.len() as u64
        );
    }

    #[test]
    fn a_one_row_update_compares_every_row() {
        let file = TempPath::new();
        let rows: Vec<(u64, Vec<Value>)> =
            (1..=100).map(|id| (id, sample(id as i64, "Ada"))).collect();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store.publish(&[image("users", rows.clone(), 101)]).unwrap();
        let _profile = profile::enable();
        profile::reset();
        let mut updated = rows;
        updated[0].1 = sample(1, "Bea");
        store.publish(&[image("users", updated, 101)]).unwrap();
        assert_eq!(profile::take().row_compares, 100);
    }

    #[test]
    #[ignore = "release profile of one UPDATE on 10000 rows"]
    fn profile_single_row_update_on_ten_thousand_rows() {
        let rows: Vec<(u64, Vec<Value>)> = (1..=10_000)
            .map(|id| (id, sample(id as i64, &"n".repeat(64))))
            .collect();
        let mut memory = crate::Database::new();
        memory
            .execute("CREATE TABLE users (id INT, name TEXT, active BOOLEAN);")
            .unwrap();
        for (id, values) in &rows {
            let Value::Text(name) = &values[1] else {
                panic!("name");
            };
            memory
                .execute(&format!("INSERT INTO users VALUES ({id}, '{name}', true);"))
                .unwrap();
        }
        let mut memory_samples = Vec::new();
        for _ in 0..5 {
            let started = std::time::Instant::now();
            memory
                .execute("UPDATE users SET active = false WHERE id = 1;")
                .unwrap();
            memory_samples.push(started.elapsed());
            memory
                .execute("UPDATE users SET active = true WHERE id = 1;")
                .unwrap();
        }
        memory_samples.sort();
        eprintln!(
            "in-memory update us: {}",
            memory_samples
                .iter()
                .map(|sample| sample.as_micros().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );

        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.publish(&[image("users", rows, 10_001)]).unwrap();
        }
        let mut database = crate::Database::open(file.path()).unwrap();
        let _profile = profile::enable();
        let mut samples = Vec::new();
        for _ in 0..5 {
            profile::reset();
            let started = std::time::Instant::now();
            database
                .execute("UPDATE users SET active = false WHERE id = 1;")
                .unwrap();
            let total = started.elapsed();
            let phases = profile::take();
            samples.push((total, phases));
            database
                .execute("UPDATE users SET active = true WHERE id = 1;")
                .unwrap();
        }
        samples.sort_by_key(|(total, _)| *total);
        for (index, (total, phases)) in samples.iter().enumerate() {
            eprintln!(
                "update profile sample={} memory_median_us={} total_us={} compare_us={} apply_us={} wal_write_us={} wal_sync_us={} db_write_us={} db_sync_us={} wal_clear_us={} frames={} row_compares={}",
                index,
                memory_samples[2].as_micros(),
                total.as_micros(),
                phases.compare.as_micros(),
                phases.apply.as_micros(),
                phases.wal_write.as_micros(),
                phases.wal_sync.as_micros(),
                phases.db_write.as_micros(),
                phases.db_sync.as_micros(),
                phases.wal_clear.as_micros(),
                phases.frames,
                phases.row_compares,
            );
        }
        let (_, phases) = &samples[2];
        assert_eq!(phases.row_compares, 10_000);
        assert!(phases.frames <= 4, "frames {}", phases.frames);
    }

    fn changed_pages(before: &[u8], after: &[u8]) -> usize {
        after
            .chunks(PAGE_SIZE)
            .enumerate()
            .filter(|(index, page)| {
                let start = index * PAGE_SIZE;
                before.get(start..start + PAGE_SIZE) != Some(*page)
            })
            .count()
    }

    fn patch_page0(path: &std::path::Path, edit: impl FnOnce(&mut Page)) {
        let mut bytes = fs::read(path).unwrap();
        let mut page = Page::new();
        page.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        edit(&mut page);
        page::seal(&mut page);
        bytes[..PAGE_SIZE].copy_from_slice(page.as_slice());
        fs::write(path, bytes).unwrap();
    }

    fn migrated_users(rows: Vec<(u64, Vec<Value>)>, next_row_id: u64) -> (TempPath, u64, u64) {
        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.publish(&[image("users", rows, next_row_id)]).unwrap();
        }
        let before = read_meta(file.path());
        Store::migrate(file.path()).unwrap();
        let after = read_meta(file.path());
        assert_eq!(after.version, 3);
        assert_eq!(after.nonce, before.nonce);
        assert_eq!(after.commit_id, before.commit_id);
        assert_eq!(after.index_catalog_root, 0);
        (file, before.nonce, before.commit_id)
    }

    #[test]
    fn builds_an_index_on_existing_rows_and_reopens_it() {
        let rows = vec![
            (1, sample(30, "Ada")),
            (2, sample(30, "Bea")),
            (4, sample(10, "Cy")),
        ];
        let (file, _, _) = migrated_users(rows, 5);
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            let error = store
                .publish_indexes(
                    &[image(
                        "users",
                        vec![
                            (1, sample(30, "Ada")),
                            (2, sample(30, "Bea")),
                            (4, sample(10, "Cy")),
                        ],
                        5,
                    )],
                    &[
                        IndexImage {
                            name: "idx_users_id".to_string(),
                            table: "users".to_string(),
                            column: "id".to_string(),
                        },
                        IndexImage {
                            name: "idx_users_id".to_string(),
                            table: "users".to_string(),
                            column: "id".to_string(),
                        },
                    ],
                )
                .unwrap_err();
            let StepError::BeforeCommit(error) = error else {
                panic!("duplicate index was not rejected before commit");
            };
            assert!(error.to_string().contains("already exists"), "{error}");
            store
                .publish_indexes(
                    &[image(
                        "users",
                        vec![
                            (1, sample(30, "Ada")),
                            (2, sample(30, "Bea")),
                            (4, sample(10, "Cy")),
                        ],
                        5,
                    )],
                    &[IndexImage {
                        name: "idx_users_id".to_string(),
                        table: "users".to_string(),
                        column: "id".to_string(),
                    }],
                )
                .unwrap();
        }
        let (store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 3);
        assert_eq!(store.indexes().len(), 1);
        assert_eq!(store.indexes()[0].column, "id");
    }

    #[test]
    fn maintains_indexes_across_null_update_and_delete() {
        let (file, _, _) = migrated_users(vec![(1, sample(7, "Ada"))], 2);
        let index = IndexImage {
            name: "idx_users_id".to_string(),
            table: "users".to_string(),
            column: "id".to_string(),
        };
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(
                    &[image("users", vec![(1, sample(7, "Ada"))], 2)],
                    std::slice::from_ref(&index),
                )
                .unwrap();
            let mut changed = sample(7, "Ada");
            changed[2] = Value::Null;
            store
                .publish_indexes(
                    &[image("users", vec![(1, changed)], 2)],
                    std::slice::from_ref(&index),
                )
                .unwrap();
            let mut nulled = sample(7, "Ada");
            nulled[0] = Value::Null;
            store
                .publish_indexes(
                    &[image("users", vec![(1, nulled.clone())], 2)],
                    std::slice::from_ref(&index),
                )
                .unwrap();
            nulled[0] = Value::Integer(9);
            store
                .publish_indexes(
                    &[image("users", vec![(1, nulled), (2, sample(9, "Bea"))], 3)],
                    std::slice::from_ref(&index),
                )
                .unwrap();
            store
                .publish_indexes(&[image("users", vec![(2, sample(9, "Bea"))], 3)], &[index])
                .unwrap();
        }
        let (store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 1);
        assert_eq!(loaded[0].rows[0].0, 2);
        assert_eq!(store.indexes().len(), 1);
    }

    #[test]
    fn drop_index_and_drop_table_release_index_pages() {
        let (file, _, _) = migrated_users(vec![(1, sample(1, "Ada"))], 2);
        let index = IndexImage {
            name: "idx_users_id".to_string(),
            table: "users".to_string(),
            column: "id".to_string(),
        };
        let grown = {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(&[image("users", vec![(1, sample(1, "Ada"))], 2)], &[index])
                .unwrap();
            fs::metadata(file.path()).unwrap().len()
        };
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(&[image("users", vec![(1, sample(1, "Ada"))], 2)], &[])
                .unwrap();
            assert!(store.indexes().is_empty());
            store.publish(&[]).unwrap();
        }
        let (store, loaded) = Store::open(file.path()).unwrap();
        assert!(loaded.is_empty());
        assert!(store.indexes().is_empty());
        assert!(fs::metadata(file.path()).unwrap().len() <= grown);
    }

    #[test]
    fn rejects_a_corrupt_index_leaf_and_a_missing_row_reference() {
        let (file, _, _) = migrated_users(vec![(1, sample(4, "Ada")), (2, sample(5, "Bea"))], 3);
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(
                    &[image(
                        "users",
                        vec![(1, sample(4, "Ada")), (2, sample(5, "Bea"))],
                        3,
                    )],
                    &[IndexImage {
                        name: "idx_users_id".to_string(),
                        table: "users".to_string(),
                        column: "id".to_string(),
                    }],
                )
                .unwrap();
        }
        let mut bytes = fs::read(file.path()).unwrap();
        let leaf = bytes
            .chunks(PAGE_SIZE)
            .position(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_INDEX_LEAF)
            .unwrap();
        let start = leaf * PAGE_SIZE;
        let mut page = Page::new();
        page.as_mut_slice()
            .copy_from_slice(&bytes[start..start + PAGE_SIZE]);
        page.as_mut_slice()[24] = 0;
        page::seal(&mut page);
        bytes[start..start + PAGE_SIZE].copy_from_slice(page.as_slice());
        fs::write(file.path(), &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("corrupt"), "{error}");

        let (file, _, _) = migrated_users(vec![(1, sample(4, "Ada"))], 2);
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(
                    &[image("users", vec![(1, sample(4, "Ada"))], 2)],
                    &[IndexImage {
                        name: "idx_users_id".to_string(),
                        table: "users".to_string(),
                        column: "id".to_string(),
                    }],
                )
                .unwrap();
        }
        let mut bytes = fs::read(file.path()).unwrap();
        let leaf = bytes
            .chunks(PAGE_SIZE)
            .position(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_INDEX_LEAF)
            .unwrap();
        let start = leaf * PAGE_SIZE;
        let mut page = Page::new();
        page.as_mut_slice()
            .copy_from_slice(&bytes[start..start + PAGE_SIZE]);
        page.as_mut_slice()[28 + 8..28 + 16].copy_from_slice(&99u64.to_le_bytes());
        page::seal(&mut page);
        bytes[start..start + PAGE_SIZE].copy_from_slice(page.as_slice());
        fs::write(file.path(), &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("corrupt"), "{error}");
    }

    #[test]
    fn reopen_rejects_an_index_that_omits_a_heap_key() {
        let (file, _, _) = migrated_users(vec![(1, sample(4, "Ada")), (2, sample(5, "Bea"))], 3);
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(
                    &[image(
                        "users",
                        vec![(1, sample(4, "Ada")), (2, sample(5, "Bea"))],
                        3,
                    )],
                    &[IndexImage {
                        name: "idx_users_id".to_string(),
                        table: "users".to_string(),
                        column: "id".to_string(),
                    }],
                )
                .unwrap();
        }
        let mut bytes = fs::read(file.path()).unwrap();
        let leaf = bytes
            .chunks(PAGE_SIZE)
            .position(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_INDEX_LEAF)
            .unwrap();
        let start = leaf * PAGE_SIZE;
        let mut page = Page::new();
        page.as_mut_slice()
            .copy_from_slice(&bytes[start..start + PAGE_SIZE]);
        page.as_mut_slice()[28..36].copy_from_slice(&99_i64.to_le_bytes());
        page::seal(&mut page);
        bytes[start..start + PAGE_SIZE].copy_from_slice(page.as_slice());
        fs::write(file.path(), &bytes).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(error.to_string().contains("corrupt"), "{error}");
    }

    #[test]
    fn rejects_an_index_build_that_exceeds_the_commit_frame_limit() {
        let _guard = FrameCapGuard(4);
        let rows: Vec<_> = (1..=40).map(|id| (id, sample(id as i64, "n"))).collect();
        let (file, _, _) = migrated_users(rows.clone(), 41);
        page::TEST_FRAME_CAP.with(|cap| cap.set(2));
        let before = fs::read(file.path()).unwrap();
        let error = {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(
                    &[image("users", rows, 41)],
                    &[IndexImage {
                        name: "idx_users_id".to_string(),
                        table: "users".to_string(),
                        column: "id".to_string(),
                    }],
                )
                .unwrap_err()
        };
        let StepError::BeforeCommit(error) = error else {
            panic!("an oversized index build was not rejected before commit");
        };
        assert!(
            error.to_string().contains("more pages than one commit"),
            "{error}"
        );
        assert_eq!(fs::read(file.path()).unwrap(), before);
        drop(_guard);
        let (store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 40);
        assert!(store.indexes().is_empty());
    }

    #[test]
    fn recovers_an_index_update_after_a_partial_checkpoint() {
        let (file, _, _) = migrated_users(vec![(1, sample(1, "Ada"))], 2);
        let index = IndexImage {
            name: "idx_users_id".to_string(),
            table: "users".to_string(),
            column: "id".to_string(),
        };
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(
                    &[image("users", vec![(1, sample(1, "Ada"))], 2)],
                    std::slice::from_ref(&index),
                )
                .unwrap();
            store.set_inject(Inject::AfterLogSync);
            let error = store
                .publish_indexes(
                    &[image(
                        "users",
                        vec![(1, sample(1, "Ada")), (2, sample(2, "Bea"))],
                        3,
                    )],
                    &[index],
                )
                .unwrap_err();
            assert!(matches!(error, StepError::AfterCommit(_)));
        }
        let (store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 2);
        assert_eq!(store.indexes().len(), 1);
    }

    fn append_free(bytes: &mut Vec<u8>, id: u32, directory: Option<(u32, &[u32])>) {
        let mut page = Page::new();
        if let Some((next, ids)) = directory {
            page::write_free_directory(&mut page, id, next, ids).unwrap();
        } else {
            page::write_free_data(&mut page, id);
        }
        page::seal(&mut page);
        bytes.extend_from_slice(page.as_slice());
    }

    fn write_v2_meta(
        bytes: &mut [u8],
        page_count: u32,
        freelist_root: u32,
        next_table_id: u32,
        inline: &[u32],
    ) {
        let mut meta = Page::new();
        meta.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        let old = page::read_meta(&meta).unwrap();
        page::write_meta(
            &mut meta,
            page::Meta {
                version: page::FORMAT_VERSION,
                page_count,
                catalog_root: old.catalog_root,
                freelist_root,
                nonce: old.nonce,
                commit_id: old.commit_id,
                next_table_id,
                index_catalog_root: 0,
            },
            inline,
        )
        .unwrap();
        page::seal(&mut meta);
        bytes[..PAGE_SIZE].copy_from_slice(meta.as_slice());
    }

    fn fresh_v2() -> TempPath {
        let file = TempPath::new();
        let (mut store, _) = Store::open(file.path()).unwrap();
        store.publish(&[image("users", vec![], 1)]).unwrap();
        file
    }

    #[test]
    fn migration_preserves_one_thousand_six_inline_free_ids() {
        let file = fresh_v2();
        let mut bytes = fs::read(file.path()).unwrap();
        let count = page::META_FREE_CAPACITY_LEGACY;
        let ids: Vec<u32> = (2..2 + count as u32).collect();
        assert_eq!(ids.len(), 1006);
        for id in &ids {
            append_free(&mut bytes, *id, None);
        }
        write_v2_meta(
            &mut bytes,
            2 + count as u32,
            0,
            2,
            &ids[..page::META_FREE_CAPACITY],
        );
        let mut meta = Page::new();
        meta.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
        meta.as_mut_slice()[52..56].copy_from_slice(&(count as u32).to_le_bytes());
        let mark = 72 + (count - 1) * 4;
        assert_eq!(mark, 4092);
        meta.as_mut_slice()[mark..mark + 4].copy_from_slice(&ids[count - 1].to_le_bytes());
        page::seal(&mut meta);
        bytes[..PAGE_SIZE].copy_from_slice(meta.as_slice());
        fs::write(file.path(), &bytes).unwrap();

        let occupied = read_meta(file.path());
        assert_eq!(occupied.version, 2);
        assert_eq!(occupied.next_table_id, 0);
        let inline = {
            let mut page = Page::new();
            page.as_mut_slice().copy_from_slice(&bytes[..PAGE_SIZE]);
            page::inline_free_ids(&page).unwrap()
        };
        assert_eq!(inline, ids);
        {
            let (store, loaded) = Store::open(file.path()).unwrap();
            assert_eq!(store.format_version(), 2);
            assert_eq!(store.state.next_table_id, 2);
            assert_eq!(store.state.free_ids, ids);
            assert_eq!(loaded[0].table_id, 1);
            assert_eq!(store.state.index_catalog_root, 0);
        }

        Store::migrate(file.path()).unwrap();
        let path = file.path().to_path_buf();
        {
            let (store, loaded) = Store::open(&path).unwrap();
            assert_eq!(store.format_version(), 3);
            assert_eq!(store.state.index_catalog_root, 0);
            assert_eq!(store.state.next_table_id, 2);
            assert_eq!(store.state.free_ids, ids);
            assert!(!store.state.free_ids.contains(&store.state.freelist_root));
            assert_eq!(store.state.freelist_root, 1008);
            assert_eq!(loaded[0].table_id, 1);
            assert_eq!(read_meta(&path).index_catalog_root, 0);
        }
        let error = match Pager::open_v1(&path) {
            Ok(_) => panic!("a version 3 file was opened as version 1"),
            Err(error) => error,
        };
        assert!(
            error.to_string().contains("already format version 3"),
            "{error}"
        );

        let mut database = crate::Database::open(&path).unwrap();
        database
            .execute("CREATE INDEX idx_users_id ON users(id);")
            .unwrap();
        database
            .execute("INSERT INTO users VALUES (1, 'Ada', TRUE);")
            .unwrap();
        database
            .execute("UPDATE users SET name = 'Bea' WHERE id = 1;")
            .unwrap();
        database
            .execute("UPDATE users SET id = 4 WHERE id = 1;")
            .unwrap();
        database.execute("DELETE FROM users WHERE id = 4;").unwrap();
        database.execute("CREATE TABLE notes (id INT);").unwrap();
        drop(database);
        let (store, loaded) = Store::open(&path).unwrap();
        assert!(
            loaded
                .iter()
                .find(|table| table.name == "users")
                .unwrap()
                .rows
                .is_empty()
        );
        assert_eq!(
            loaded
                .iter()
                .find(|table| table.name == "notes")
                .unwrap()
                .table_id,
            2
        );
        assert_eq!(store.indexes().len(), 1);
        assert_eq!(store.state.next_table_id, 3);
    }

    #[test]
    fn migration_keeps_the_table_id_mark_and_the_id_in_the_index_root_slot() {
        let file = fresh_v2();
        let mut bytes = fs::read(file.path()).unwrap();
        let inline: Vec<u32> = (2..=1006).collect();
        assert_eq!(inline.len(), page::META_FREE_CAPACITY);
        for id in 2..=1006 {
            append_free(&mut bytes, id, None);
        }
        append_free(&mut bytes, 1007, Some((0, &[1008, 1009])));
        append_free(&mut bytes, 1008, None);
        append_free(&mut bytes, 1009, None);
        write_v2_meta(&mut bytes, 1010, 1007, 9, &inline);
        fs::write(file.path(), &bytes).unwrap();
        let before = read_meta(file.path());
        assert_eq!(before.version, 2);
        assert_eq!(before.next_table_id, 9);
        assert_eq!(before.index_catalog_root, 0);
        let mut expected = inline.clone();
        expected.extend([1008, 1009]);
        expected.sort_unstable();
        {
            let (store, _) = Store::open(file.path()).unwrap();
            assert_eq!(store.state.next_table_id, 9);
            assert_eq!(store.state.free_ids, expected);
            assert!(store.state.free_ids.contains(&1006));
        }
        Store::migrate(file.path()).unwrap();
        let (store, _) = Store::open(file.path()).unwrap();
        assert_eq!(store.format_version(), 3);
        assert_eq!(store.state.next_table_id, 9);
        assert_eq!(store.state.index_catalog_root, 0);
        assert_eq!(store.state.free_ids, expected);
        assert!(store.state.directory_pages.contains(&1007));
        assert!(store.state.directory_pages.contains(&1010));
        assert!(!store.state.free_ids.contains(&1007));
        assert!(!store.state.free_ids.contains(&1010));
        assert_eq!(read_meta(file.path()).next_table_id, 9);
        assert_eq!(read_meta(file.path()).index_catalog_root, 0);
    }

    #[test]
    fn migration_rejects_a_redo_log_and_retries_after_a_leftover_temp() {
        let file = fresh_v2();
        let before = fs::read(file.path()).unwrap();
        let wal = wal::path_for(file.path());
        fs::write(&wal, b"not empty").unwrap();
        let error = Store::migrate(file.path()).unwrap_err();
        assert!(error.to_string().contains("redo log"), "{error}");
        assert_eq!(fs::read(file.path()).unwrap(), before);
        assert_eq!(read_meta(file.path()).version, 2);
        fs::remove_file(&wal).unwrap();

        let junk = file.path().parent().unwrap().join(".test.db.1.1.tmp");
        fs::write(&junk, vec![9u8; 128]).unwrap();
        Store::migrate(file.path()).unwrap();
        assert_eq!(fs::read(&junk).unwrap(), vec![9u8; 128]);
        let (store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(store.format_version(), 3);
        assert_eq!(loaded[0].name, "users");
        assert_eq!(store.state.index_catalog_root, 0);
    }

    #[cfg(unix)]
    #[test]
    fn migration_failure_before_rename_keeps_the_version_2_file() {
        use std::os::unix::fs::PermissionsExt;

        struct Restore(std::path::PathBuf);
        impl Drop for Restore {
            fn drop(&mut self) {
                if let Ok(metadata) = fs::metadata(&self.0) {
                    let mut permissions = metadata.permissions();
                    permissions.set_mode(0o755);
                    let _ = fs::set_permissions(&self.0, permissions);
                }
            }
        }

        let file = fresh_v2();
        let parent = file.path().parent().unwrap().to_path_buf();
        let _restore = Restore(parent.clone());
        let before = fs::read(file.path()).unwrap();
        let mut permissions = fs::metadata(&parent).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(&parent, permissions).unwrap();
        let error = Store::migrate(file.path()).unwrap_err();
        assert_eq!(fs::read(file.path()).unwrap(), before);
        assert_eq!(read_meta(file.path()).version, 2);
        let temps = fs::read_dir(&parent).unwrap().any(|entry| {
            entry
                .ok()
                .and_then(|entry| entry.file_name().into_string().ok())
                .is_some_and(|name| name.contains(".tmp"))
        });
        assert!(!temps, "{error}");
    }

    fn integer_rows(count: u64) -> Vec<(u64, Vec<Value>)> {
        (1..=count).map(|id| (id, sample(id as i64, "n"))).collect()
    }

    fn id_index() -> IndexImage {
        IndexImage {
            name: "idx_users_id".to_string(),
            table: "users".to_string(),
            column: "id".to_string(),
        }
    }

    fn reopen_matches(path: &Path, rows: usize, indexes: usize) {
        let (store, loaded) = Store::open(path).unwrap();
        assert_eq!(loaded[0].rows.len(), rows);
        assert_eq!(store.indexes().len(), indexes);
        drop(store);
        let (store, loaded) = Store::open(path).unwrap();
        assert_eq!(loaded[0].rows.len(), rows);
        assert_eq!(store.indexes().len(), indexes);
    }

    #[test]
    fn recovery_replays_an_index_split_and_is_idempotent() {
        for inject in [Inject::AfterLogSync, Inject::DuringCheckpoint(1)] {
            let rows = integer_rows(255);
            let (file, _, _) = migrated_users(rows.clone(), 256);
            {
                let (mut store, _) = Store::open(file.path()).unwrap();
                store.set_inject(inject);
                let error = store
                    .publish_indexes(&[image("users", rows, 256)], &[id_index()])
                    .unwrap_err();
                assert!(matches!(error, StepError::AfterCommit(_)), "{error:?}");
            }
            reopen_matches(file.path(), 255, 1);
            let bytes = fs::read(file.path()).unwrap();
            let internals = bytes
                .chunks(PAGE_SIZE)
                .filter(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_INDEX_INTERNAL)
                .count();
            assert!(internals >= 1, "the recovered tree did not keep its split");
        }
    }

    #[test]
    fn recovery_replays_an_index_merge() {
        for inject in [Inject::AfterLogSync, Inject::DuringCheckpoint(1)] {
            let rows = integer_rows(255);
            let (file, _, _) = migrated_users(rows.clone(), 256);
            {
                let (mut store, _) = Store::open(file.path()).unwrap();
                store
                    .publish_indexes(&[image("users", rows.clone(), 256)], &[id_index()])
                    .unwrap();
                store.set_inject(inject);
                let kept: Vec<_> = rows.into_iter().filter(|(id, _)| *id > 2).collect();
                let error = store
                    .publish_indexes(&[image("users", kept, 256)], &[id_index()])
                    .unwrap_err();
                assert!(matches!(error, StepError::AfterCommit(_)), "{error:?}");
            }
            reopen_matches(file.path(), 253, 1);
            let bytes = fs::read(file.path()).unwrap();
            let leaves = bytes
                .chunks(PAGE_SIZE)
                .filter(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_INDEX_LEAF)
                .count();
            let internals = bytes
                .chunks(PAGE_SIZE)
                .filter(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_INDEX_INTERNAL)
                .count();
            assert_eq!(leaves, 1, "the recovered delete did not merge the leaves");
            assert_eq!(
                internals, 0,
                "the recovered delete did not contract the root"
            );
        }
    }

    #[test]
    fn recovery_replays_drop_index() {
        let rows = integer_rows(4);
        let (file, _, _) = migrated_users(rows.clone(), 5);
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(&[image("users", rows.clone(), 5)], &[id_index()])
                .unwrap();
            store.set_inject(Inject::AfterLogSync);
            let error = store
                .publish_indexes(&[image("users", rows, 5)], &[])
                .unwrap_err();
            assert!(matches!(error, StepError::AfterCommit(_)), "{error:?}");
        }
        reopen_matches(file.path(), 4, 0);
    }

    fn rich_table(rows: Vec<(u64, Vec<Value>)>, next_row_id: u64) -> TableImage {
        TableImage {
            name: "users".to_string(),
            columns: vec![
                Column::new("id", DataType::Integer),
                Column::new("age", DataType::Integer),
                Column::new("name", DataType::Text),
            ],
            table_id: 0,
            next_row_id,
            rows,
        }
    }

    fn rich_row(id: u64, age: i64, name: &str) -> (u64, Vec<Value>) {
        (
            id,
            vec![
                Value::Integer(id as i64),
                Value::Integer(age),
                Value::Text(name.to_string()),
            ],
        )
    }

    fn tree_pages(bytes: &[u8]) -> Vec<Vec<u8>> {
        bytes
            .chunks(PAGE_SIZE)
            .filter(|page| {
                let kind = u16::from_le_bytes([page[0], page[1]]);
                kind == page::TYPE_INDEX_LEAF || kind == page::TYPE_INDEX_INTERNAL
            })
            .map(<[u8]>::to_vec)
            .collect()
    }

    fn owned_index_pages(store: &mut Store) -> Vec<Vec<u32>> {
        let roots: Vec<u32> = store.state.indexes.iter().map(|index| index.root).collect();
        let mut nodes = PagerNodes {
            pager: &mut store.pager,
        };
        roots
            .into_iter()
            .map(|root| btree::owned_pages(&mut nodes, root).unwrap())
            .collect()
    }

    #[test]
    fn multi_row_updates_keep_every_index_and_a_failed_update_is_not_published() {
        let _guard = FrameCapGuard(0);
        let rows: Vec<_> = (1..=8).map(|id| rich_row(id, id as i64, "a")).collect();
        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.publish(&[rich_table(rows.clone(), 9)]).unwrap();
        }
        Store::migrate(file.path()).unwrap();
        let indexes = [
            IndexImage {
                name: "idx_users_id".to_string(),
                table: "users".to_string(),
                column: "id".to_string(),
            },
            IndexImage {
                name: "idx_users_age".to_string(),
                table: "users".to_string(),
                column: "age".to_string(),
            },
        ];
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(&[rich_table(rows.clone(), 9)], &indexes)
                .unwrap();
            let aged: Vec<_> = rows.iter().map(|(id, _)| rich_row(*id, 5, "a")).collect();
            store
                .publish_indexes(&[rich_table(aged, 9)], &indexes)
                .unwrap();
        }
        let indexed = fs::read(file.path()).unwrap();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            let renamed: Vec<_> = (1..=8).map(|id| rich_row(id, 5, "z")).collect();
            store
                .publish_indexes(&[rich_table(renamed, 9)], &indexes)
                .unwrap();
        }
        let renamed = fs::read(file.path()).unwrap();
        assert_ne!(indexed, renamed);
        assert_eq!(tree_pages(&indexed), tree_pages(&renamed));
        page::TEST_FRAME_CAP.with(|cap| cap.set(2));
        let before = fs::read(file.path()).unwrap();
        let error = {
            let (mut store, _) = Store::open(file.path()).unwrap();
            let changed: Vec<_> = (1..=8).map(|id| rich_row(id, 9, "z")).collect();
            store
                .publish_indexes(&[rich_table(changed, 9)], &indexes)
                .unwrap_err()
        };
        let StepError::BeforeCommit(error) = error else {
            panic!("the oversized update was published");
        };
        assert!(
            error.to_string().contains("more pages than one commit"),
            "{error}"
        );
        assert_eq!(fs::read(file.path()).unwrap(), before);
        drop(_guard);
        let (store, loaded) = Store::open(file.path()).unwrap();
        assert_eq!(loaded[0].rows.len(), 8);
        assert_eq!(store.indexes().len(), 2);
        assert!(
            loaded[0]
                .rows
                .iter()
                .all(|(_, values)| values[1] == Value::Integer(5))
        );
        assert!(
            loaded[0]
                .rows
                .iter()
                .all(|(_, values)| values[2] == Value::Text("z".to_string()))
        );
    }

    #[test]
    fn drop_index_frees_only_that_tree_and_drop_table_frees_the_rest() {
        let rows: Vec<_> = (1..=260).map(|id| rich_row(id, id as i64, "n")).collect();
        let file = TempPath::new();
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.publish(&[rich_table(rows.clone(), 261)]).unwrap();
        }
        Store::migrate(file.path()).unwrap();
        let indexes = [
            IndexImage {
                name: "idx_users_id".to_string(),
                table: "users".to_string(),
                column: "id".to_string(),
            },
            IndexImage {
                name: "idx_users_age".to_string(),
                table: "users".to_string(),
                column: "age".to_string(),
            },
        ];
        let (id_pages, age_pages) = {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(&[rich_table(rows, 261)], &indexes)
                .unwrap();
            let owned = owned_index_pages(&mut store);
            assert_eq!(owned.len(), 2);
            let mut id_pages = owned[0].clone();
            let mut age_pages = owned[1].clone();
            id_pages.sort_unstable();
            age_pages.sort_unstable();
            assert!(id_pages.iter().all(|id| !age_pages.contains(id)));
            assert!(id_pages.iter().all(|id| !store.state.free_ids.contains(id)));
            assert!(
                age_pages
                    .iter()
                    .all(|id| !store.state.free_ids.contains(id))
            );
            (id_pages, age_pages)
        };
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store
                .publish_indexes(
                    &[rich_table(
                        (1..=260).map(|id| rich_row(id, id as i64, "n")).collect(),
                        261,
                    )],
                    &indexes[1..],
                )
                .unwrap();
        }
        {
            let (mut store, loaded) = Store::open(file.path()).unwrap();
            assert_eq!(loaded[0].rows.len(), 260);
            assert_eq!(store.indexes().len(), 1);
            assert_eq!(store.indexes()[0].column, "age");
            let owned = owned_index_pages(&mut store);
            assert!(owned[0].iter().all(|id| !store.state.free_ids.contains(id)));
            assert!(owned[0].iter().all(|id| !id_pages.contains(id)));
            for id in &id_pages {
                let mut page = Page::new();
                store.pager.read_into(*id, &mut page).unwrap();
                assert_eq!(page::page_type_of(&page), page::TYPE_FREE);
                assert!(
                    store.state.free_ids.contains(id) || store.state.directory_pages.contains(id)
                );
            }
            let _ = age_pages;
        }
        {
            let (mut store, _) = Store::open(file.path()).unwrap();
            store.publish(&[]).unwrap();
        }
        let (store, loaded) = Store::open(file.path()).unwrap();
        assert!(loaded.is_empty());
        assert!(store.indexes().is_empty());
        assert!(store.state.indexes.is_empty());
    }

    #[test]
    fn corrupt_index_metadata_and_cycles_fail_on_open() {
        let rows = integer_rows(4);
        let sibling = migrated_users(rows.clone(), 5);
        {
            let (mut store, _) = Store::open(sibling.0.path()).unwrap();
            store
                .publish_indexes(&[image("users", rows.clone(), 5)], &[id_index()])
                .unwrap();
        }
        let mut bytes = fs::read(sibling.0.path()).unwrap();
        let leaf = bytes
            .chunks(PAGE_SIZE)
            .position(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_INDEX_LEAF)
            .unwrap();
        let start = leaf * PAGE_SIZE;
        let mut page = Page::new();
        page.as_mut_slice()
            .copy_from_slice(&bytes[start..start + PAGE_SIZE]);
        page.as_mut_slice()[12..16].copy_from_slice(&(leaf as u32).to_le_bytes());
        page::seal(&mut page);
        bytes[start..start + PAGE_SIZE].copy_from_slice(page.as_slice());
        fs::write(sibling.0.path(), &bytes).unwrap();
        let error = Store::open(sibling.0.path()).unwrap_err();
        assert!(error.to_string().contains("corrupt"), "{error}");

        let catalog = migrated_users(rows.clone(), 5);
        {
            let (mut store, _) = Store::open(catalog.0.path()).unwrap();
            store
                .publish_indexes(&[image("users", rows, 5)], &[id_index()])
                .unwrap();
        }
        let mut bytes = fs::read(catalog.0.path()).unwrap();
        let index_catalog = bytes
            .chunks(PAGE_SIZE)
            .position(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_INDEX_CATALOG)
            .unwrap();
        let start = index_catalog * PAGE_SIZE;
        let mut page = Page::new();
        page.as_mut_slice()
            .copy_from_slice(&bytes[start..start + PAGE_SIZE]);
        let slot_offset = u16::from_le_bytes([page.as_slice()[24], page.as_slice()[25]]) as usize;
        let slot_len = u16::from_le_bytes([page.as_slice()[26], page.as_slice()[27]]) as usize;
        page.as_mut_slice()[slot_offset + slot_len - 3] = 9;
        page::seal(&mut page);
        bytes[start..start + PAGE_SIZE].copy_from_slice(page.as_slice());
        fs::write(catalog.0.path(), &bytes).unwrap();
        let error = Store::open(catalog.0.path()).unwrap_err();
        assert!(
            error.to_string().contains("unsupported index format"),
            "{error}"
        );

        let cycled = migrated_users(integer_rows(255), 256);
        {
            let (mut store, _) = Store::open(cycled.0.path()).unwrap();
            store
                .publish_indexes(&[image("users", integer_rows(255), 256)], &[id_index()])
                .unwrap();
        }
        let mut bytes = fs::read(cycled.0.path()).unwrap();
        let internal = bytes
            .chunks(PAGE_SIZE)
            .position(|page| u16::from_le_bytes([page[0], page[1]]) == page::TYPE_INDEX_INTERNAL)
            .unwrap();
        let start = internal * PAGE_SIZE;
        let mut page = Page::new();
        page.as_mut_slice()
            .copy_from_slice(&bytes[start..start + PAGE_SIZE]);
        page.as_mut_slice()[28..32].copy_from_slice(&(internal as u32).to_le_bytes());
        page::seal(&mut page);
        bytes[start..start + PAGE_SIZE].copy_from_slice(page.as_slice());
        fs::write(cycled.0.path(), &bytes).unwrap();
        let error = Store::open(cycled.0.path()).unwrap_err();
        assert!(error.to_string().contains("corrupt"), "{error}");

        let rooted = migrated_users(integer_rows(3), 4);
        {
            let (mut store, _) = Store::open(rooted.0.path()).unwrap();
            store
                .publish_indexes(&[image("users", integer_rows(3), 4)], &[id_index()])
                .unwrap();
        }
        patch_page0(rooted.0.path(), |page| {
            page.as_mut_slice()[4088..4092].copy_from_slice(&1u32.to_le_bytes());
        });
        let error = Store::open(rooted.0.path()).unwrap_err();
        assert!(error.to_string().contains("corrupt"), "{error}");
    }

    #[test]
    fn an_unknown_format_is_rejected_before_the_redo_log_is_touched() {
        let file = fresh_v2();
        let wal = wal::path_for(file.path());
        fs::write(&wal, b"do-not-touch").unwrap();
        let wal_bytes = fs::read(&wal).unwrap();
        patch_page0(file.path(), |page| {
            page.as_mut_slice()[32..36].copy_from_slice(&4u32.to_le_bytes());
        });
        let patched = fs::read(file.path()).unwrap();
        let error = Store::open(file.path()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("unsupported database format version 4"),
            "{error}"
        );
        assert_eq!(fs::read(file.path()).unwrap(), patched);
        assert_eq!(fs::read(&wal).unwrap(), wal_bytes);
        let migrate_error = Store::migrate(file.path()).unwrap_err();
        assert!(
            migrate_error.to_string().contains("redo log"),
            "{migrate_error}"
        );
        assert_eq!(fs::read(file.path()).unwrap(), patched);
        assert_eq!(fs::read(&wal).unwrap(), wal_bytes);
        fs::remove_file(&wal).unwrap();
        let migrate_error = Store::migrate(file.path()).unwrap_err();
        assert!(
            migrate_error
                .to_string()
                .contains("unsupported database format version 4"),
            "{migrate_error}"
        );
        assert_eq!(fs::read(file.path()).unwrap(), patched);
    }

    struct FrameCapGuard(usize);
    impl Drop for FrameCapGuard {
        fn drop(&mut self) {
            let _ = self.0;
            page::TEST_FRAME_CAP.with(|cap| cap.set(0));
        }
    }
}
