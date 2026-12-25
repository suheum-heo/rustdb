//! Optional phase timer for statement measurements.
//!
//! `start` returns `None` unless a test has enabled recording, so the commit
//! path does not sample the clock in ordinary runs. Nested stages are recorded
//! separately and are not subtracted here. A caller that sums them has to
//! treat an inner stage as included in its outer stage.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Profile {
    /// Full durable undo preparation before memory execution; outside memory.
    pub durable_prepare: Duration,
    /// Dropping an unconsumed durable undo value at its original scope exit.
    pub undo_drop: Duration,
    /// Initial TableImage construction; nested inside prepare.
    pub image_build: Duration,
    /// Full image validation, including its local sets; outside apply.
    pub image_validate: Duration,
    /// Dropping the original TableImage batch at publish scope exit.
    pub image_drop: Duration,
    /// Collecting and sorting image references before full validation.
    pub publish_order: Duration,
    /// Store snapshot cloning on full-image publish; nested inside apply.
    pub snapshot_clone: Duration,
    /// Installing the committed snapshot, including dropping its predecessor.
    pub snapshot_install: Duration,
    /// Entire Database::publish call, including image cleanup; enclosing timer.
    pub publish_total: Duration,
    /// Full-image validation calls (not selective update/delete audits).
    pub full_image_validations: u64,
    /// Total rows supplied to those validations.
    pub full_image_rows: u64,
    pub compare: Duration,
    /// Building the table image, or auditing memory when that image is skipped.
    pub prepare: Duration,
    pub apply: Duration,
    /// Checking deleted ids against the stored row-id vector.
    pub validate_ids: Duration,
    /// Decoding deleted heap records, or the stored rows of a no-match.
    pub decode: Duration,
    /// Heap slot removal, link repair, catalog head, and empty-page release.
    pub heap_edit: Duration,
    /// Removing index postings for a delete.
    pub index_edit: Duration,
    /// Whole-tree validation, nested inside index editing or presence building.
    #[cfg(test)]
    pub tree_validate: Duration,
    #[cfg(test)]
    pub bulk_survivors: Duration,
    #[cfg(test)]
    pub bulk_chain: Duration,
    #[cfg(test)]
    pub heap_release: Duration,
    #[cfg(test)]
    pub index_rebuild: Duration,
    #[cfg(test)]
    pub index_release: Duration,
    #[cfg(test)]
    pub bulk_hits: Duration,
    /// In-memory ID and row-shape audit; nested inside preparation.
    #[cfg(test)]
    pub table_audit: Duration,
    /// Survivor record-size checks; nested inside preparation.
    #[cfg(test)]
    pub table_fits: Duration,
    /// Plain single-table SELECT collection, sorting and projection (nested in memory).
    #[cfg(test)]
    pub select_collect: Duration,
    #[cfg(test)]
    pub select_sort: Duration,
    #[cfg(test)]
    pub select_project: Duration,
    #[cfg(test)]
    pub group_hash: Duration,
    #[cfg(test)]
    pub group_lookup: Duration,
    #[cfg(test)]
    pub group_prepare: Duration,
    #[cfg(test)]
    pub group_update: Duration,
    #[cfg(test)]
    pub group_publish: Duration,
    #[cfg(test)]
    pub update_request: Duration,
    #[cfg(test)]
    pub update_encode: Duration,
    #[cfg(test)]
    pub update_overwrite: Duration,
    #[cfg(test)]
    pub update_indexes: Duration,
    #[cfg(test)]
    pub mutation_insert: Duration,
    #[cfg(test)]
    pub minimum_time: Duration,
    #[cfg(test)]
    pub minimum_reads: u64,
    #[cfg(test)]
    pub mutation_delete: Duration,
    #[cfg(test)]
    pub delete_decode: Duration,
    #[cfg(test)]
    pub delete_search: Duration,
    #[cfg(test)]
    pub delete_write: Duration,
    #[cfg(test)]
    pub delete_rebalance: Duration,
    #[cfg(test)]
    pub delete_parent: Duration,
    pub delete_publish: Duration,
    pub delete_encode: Duration,
    pub delete_minimum: Duration,
    #[cfg(test)]
    pub single_borrows: u64,
    #[cfg(test)]
    pub single_merges: u64,
    #[cfg(test)]
    pub single_internal_repairs: u64,

    #[cfg(test)]
    pub mutation_catalog: Duration,
    #[cfg(test)]
    pub mutation_inserts: u64,
    #[cfg(test)]
    pub mutation_deletes: u64,
    #[cfg(test)]
    pub update_finish: Duration,
    #[cfg(test)]
    pub update_compact: Duration,
    #[cfg(test)]
    pub update_relocate: Duration,
    #[cfg(test)]
    pub relocate_delete: Duration,
    #[cfg(test)]
    pub relocate_place: Duration,
    #[cfg(test)]
    pub relocate_links: Duration,
    #[cfg(test)]
    pub relocate_free: Duration,
    pub relocate_indexes: Duration,
    #[cfg(test)]
    pub relocate_same: u64,
    #[cfg(test)]
    pub relocate_moved: u64,
    #[cfg(test)]
    pub relocate_cross_page: u64,
    #[cfg(test)]
    pub update_rewrite: Duration,
    #[cfg(test)]
    pub group_collect: Duration,
    #[cfg(test)]
    pub group_materialize: Duration,
    #[cfg(test)]
    pub result_sort: Duration,
    #[cfg(test)]
    pub result_project: Duration,
    pub wal_write: Duration,
    pub wal_sync: Duration,
    #[cfg(test)]
    pub checkpoint_seeks: u64,
    #[cfg(test)]
    pub checkpoint_batches: u64,
    pub db_write: Duration,
    pub db_sync: Duration,
    pub wal_clear: Duration,
    #[cfg(test)]
    pub checkpoint_total: Duration,
    #[cfg(test)]
    pub wal_create: Duration,
    #[cfg(test)]
    pub wal_reopen: Duration,
    #[cfg(test)]
    pub wal_truncate: Duration,
    #[cfg(test)]
    pub wal_clear_sync: Duration,

    #[cfg_attr(not(test), allow(dead_code))]
    pub frames: u32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub row_compares: u64,
    #[cfg_attr(not(test), allow(dead_code))]
    pub heap_pages: u32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub index_pages: u32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub other_pages: u32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub wal_bytes: u64,
    /// Postings removed from a leaf in one rewrite.
    #[cfg_attr(not(test), allow(dead_code))]
    pub leaf_batches: u64,
    /// Postings removed by the single-entry index delete.
    #[cfg_attr(not(test), allow(dead_code))]
    pub index_singles: u64,
    /// Root-to-leaf descents during index deletion.
    #[cfg_attr(not(test), allow(dead_code))]
    pub descents: u64,
    /// Leaf spans repacked by bulk deletion.
    #[cfg_attr(not(test), allow(dead_code))]
    pub leaf_redistributions: u64,
    /// Leaves removed by a bulk merge.
    #[cfg_attr(not(test), allow(dead_code))]
    pub leaf_merges: u64,
    /// Internal pages removed when a bulk rebuild shrinks that level.
    #[cfg_attr(not(test), allow(dead_code))]
    pub internal_merges: u64,
    /// Levels lost when a bulk rebuild shortens the tree.
    #[cfg_attr(not(test), allow(dead_code))]
    pub root_contractions: u64,
    /// Index pages allocated during a tree edit.
    #[cfg_attr(not(test), allow(dead_code))]
    pub pages_allocated: u64,
    /// Index pages freed during a tree edit.
    #[cfg_attr(not(test), allow(dead_code))]
    pub pages_freed: u64,
    /// Bulk span rebuilds.
    #[cfg_attr(not(test), allow(dead_code))]
    pub bulk_spans: u64,
    /// Bytes of the posting vectors built for one bulk rebuild.
    #[cfg_attr(not(test), allow(dead_code))]
    pub scratch_bytes: u64,
    /// Leaf pages decoded while checking or editing an index.
    #[cfg_attr(not(test), allow(dead_code))]
    pub leaf_decodes: u64,
    /// Right-sibling steps during ordered verification and span loading.
    #[cfg_attr(not(test), allow(dead_code))]
    pub sibling_steps: u64,
    /// Entry comparisons while matching a delete request to a leaf.
    #[cfg_attr(not(test), allow(dead_code))]
    pub posting_compares: u64,
    /// Checks that a request pair has not already been accepted.
    #[cfg_attr(not(test), allow(dead_code))]
    pub duplicate_checks: u64,
    /// Postings accepted by the ordered leaf-chain check.
    #[cfg_attr(not(test), allow(dead_code))]
    pub ordered_verified: u64,
    /// Postings accepted by a root descent per posting.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fallback_verified: u64,
    /// Validating the tree and building the posting presence map.
    #[cfg_attr(not(test), allow(dead_code))]
    pub presence_build: Duration,
    /// Looking up requested postings in a presence map.
    #[cfg_attr(not(test), allow(dead_code))]
    pub presence_member: Duration,
    /// Payload bytes of `(key, row id, leaf)` pairs stored in the map.
    /// This is not peak resident memory.
    #[cfg_attr(not(test), allow(dead_code))]
    pub map_bytes: u64,
    /// Requested pairs found in the map.
    #[cfg_attr(not(test), allow(dead_code))]
    pub map_hits: u64,
    /// Requested pairs absent from the map.
    #[cfg_attr(not(test), allow(dead_code))]
    pub map_misses: u64,
    /// Postings accepted after a presence-map check, including the seed leaf.
    #[cfg_attr(not(test), allow(dead_code))]
    pub presence_verified: u64,
    /// Successful presence maps built during deletion.
    #[cfg_attr(not(test), allow(dead_code))]
    pub presence_builds: u64,
    /// Pages the structure-aware estimate used for one statement.
    /// This is the sum across indexes, not a peak.
    #[cfg_attr(not(test), allow(dead_code))]
    pub estimated_pages: u64,
    /// Pages read while building an early presence map.
    #[cfg_attr(not(test), allow(dead_code))]
    pub scanned_pages: u64,
    /// Early presence plans that verified a request before the grouping loop.
    #[cfg_attr(not(test), allow(dead_code))]
    pub early_plans: u64,
    /// Rebuild-time validations skipped because this snapshot was already checked.
    #[cfg_attr(not(test), allow(dead_code))]
    pub validations_skipped: u64,
    /// Calls to the B+ tree structural validator.
    #[cfg_attr(not(test), allow(dead_code))]
    pub tree_validations: u64,
    /// Reserving the presence map and inserting pairs and parent paths.
    /// This sits inside `presence_build` and does not read pages.
    #[cfg_attr(not(test), allow(dead_code))]
    pub path_record: Duration,
    /// Non-underflow singles applied through a parent path already in hand.
    #[cfg_attr(not(test), allow(dead_code))]
    pub reused_paths: u64,
    /// Plans discarded because a rebuild, merge, or root change moved pages.
    #[cfg_attr(not(test), allow(dead_code))]
    pub path_invalidations: u64,
    /// Ancestor pages decoded while a non-underflow rewrite checks the path.
    /// This includes the leftmost spine of each ancestor. It is not WAL I/O.
    #[cfg_attr(not(test), allow(dead_code))]
    pub ancestor_reads: u64,
    /// Ancestor pages sealed by a non-underflow rewrite.
    #[cfg_attr(not(test), allow(dead_code))]
    pub ancestor_writes: u64,
    /// Separator keys changed by that rewrite.
    #[cfg_attr(not(test), allow(dead_code))]
    pub separator_updates: u64,
    /// Parsing the SQL text. This is outside planning and execution.
    #[cfg_attr(not(test), allow(dead_code))]
    pub parse: Duration,
    /// Choosing an index or a heap scan for one mutation. Select planning
    /// stays inside `memory` because it is not a separate pass.
    #[cfg_attr(not(test), allow(dead_code))]
    pub plan: Duration,
    /// In-memory statement work after parsing and before publish. This includes
    /// `plan` and `undo`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub memory: Duration,
    /// Copying the undo journal. This sits inside `memory`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub undo: Duration,
    /// Sealing dirty pages and collecting them for the commit. This sits
    /// inside `apply`. `page_seal` and `page_verify` sit inside this stage.
    #[cfg_attr(not(test), allow(dead_code))]
    pub page_gather: Duration,
    /// Checksumming a dirty page during `page_gather`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub page_seal: Duration,
    /// Structural checks of a page just sealed during `page_gather`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub page_verify: Duration,
    /// A second checksum of a page `seal` just wrote. The commit leaves this
    /// at zero unless a test forces the Milestone 39 recheck.
    #[cfg_attr(not(test), allow(dead_code))]
    pub page_recheck: Duration,
    /// Encoding the redo-log bytes. This is outside `wal_write`.
    /// `wal_crc` sits inside it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub wal_encode: Duration,
    /// The trailer CRC of the finished frame bytes. This sits inside `wal_encode`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub wal_crc: Duration,
    /// Index trees that received a posting change.
    #[cfg_attr(not(test), allow(dead_code))]
    pub indexes_updated: u64,
}

#[cfg(test)]
thread_local! {
    static ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DATA: std::cell::Cell<Profile> = const { std::cell::Cell::new(Profile {
        durable_prepare: Duration::ZERO,
        undo_drop: Duration::ZERO,
        image_build: Duration::ZERO,
        image_validate: Duration::ZERO,
        image_drop: Duration::ZERO,
        publish_order: Duration::ZERO,
        snapshot_clone: Duration::ZERO,
        snapshot_install: Duration::ZERO,
        publish_total: Duration::ZERO,
        full_image_validations: 0,
        full_image_rows: 0,
        compare: Duration::ZERO,
        prepare: Duration::ZERO,
        apply: Duration::ZERO,
        validate_ids: Duration::ZERO,
        decode: Duration::ZERO,
        heap_edit: Duration::ZERO,
        index_edit: Duration::ZERO,
        tree_validate: Duration::ZERO,
        bulk_survivors: Duration::ZERO,
        bulk_chain: Duration::ZERO,
        heap_release: Duration::ZERO,
        index_rebuild: Duration::ZERO,
        index_release: Duration::ZERO,
        bulk_hits: Duration::ZERO,
        table_audit: Duration::ZERO,
        table_fits: Duration::ZERO,
        select_collect: Duration::ZERO,
        select_sort: Duration::ZERO,
        select_project: Duration::ZERO,
        group_hash: Duration::ZERO,
        group_lookup: Duration::ZERO,
        group_prepare: Duration::ZERO,
        group_update: Duration::ZERO,
        group_publish: Duration::ZERO,
        update_request: Duration::ZERO,
        update_encode: Duration::ZERO,
        update_overwrite: Duration::ZERO,
        update_indexes: Duration::ZERO,
        mutation_insert: Duration::ZERO,
        minimum_time: Duration::ZERO,
        minimum_reads: 0,
        mutation_delete: Duration::ZERO,
        delete_decode: Duration::ZERO,
        delete_search: Duration::ZERO,
        delete_write: Duration::ZERO,
        delete_rebalance: Duration::ZERO,
        delete_parent: Duration::ZERO,
delete_publish: Duration::ZERO,
delete_encode: Duration::ZERO,
delete_minimum: Duration::ZERO,
        single_borrows: 0,
        single_merges: 0,
        single_internal_repairs: 0,

        mutation_catalog: Duration::ZERO,
        mutation_inserts: 0,
        mutation_deletes: 0,
        update_finish: Duration::ZERO,
        update_compact: Duration::ZERO,
        update_relocate: Duration::ZERO,
        relocate_delete: Duration::ZERO,
        relocate_place: Duration::ZERO,
        relocate_links: Duration::ZERO,
        relocate_free: Duration::ZERO,
relocate_indexes: Duration::ZERO,
        relocate_same: 0,
        relocate_moved: 0,
        relocate_cross_page: 0,
        update_rewrite: Duration::ZERO,
        group_collect: Duration::ZERO,
        group_materialize: Duration::ZERO,
        result_sort: Duration::ZERO,
        result_project: Duration::ZERO,
        wal_write: Duration::ZERO,
        wal_sync: Duration::ZERO,
        checkpoint_seeks: 0,
        checkpoint_batches: 0,
        db_write: Duration::ZERO,
        db_sync: Duration::ZERO,
        wal_clear: Duration::ZERO,
        checkpoint_total: Duration::ZERO,
        wal_create: Duration::ZERO,
        wal_reopen: Duration::ZERO,
        wal_truncate: Duration::ZERO,
        wal_clear_sync: Duration::ZERO,

        frames: 0,
        row_compares: 0,
        heap_pages: 0,
        index_pages: 0,
        other_pages: 0,
        wal_bytes: 0,
        leaf_batches: 0,
        index_singles: 0,
        descents: 0,
        leaf_redistributions: 0,
        leaf_merges: 0,
        internal_merges: 0,
        root_contractions: 0,
        pages_allocated: 0,
        pages_freed: 0,
        bulk_spans: 0,
        scratch_bytes: 0,
        leaf_decodes: 0,
        sibling_steps: 0,
        posting_compares: 0,
        duplicate_checks: 0,
        ordered_verified: 0,
        fallback_verified: 0,
        presence_build: Duration::ZERO,
        presence_member: Duration::ZERO,
        map_bytes: 0,
        map_hits: 0,
        map_misses: 0,
        presence_verified: 0,
        presence_builds: 0,
        estimated_pages: 0,
        scanned_pages: 0,
        early_plans: 0,
        validations_skipped: 0,
        tree_validations: 0,
        path_record: Duration::ZERO,
        reused_paths: 0,
        path_invalidations: 0,
        ancestor_reads: 0,
        ancestor_writes: 0,
        separator_updates: 0,
        parse: Duration::ZERO,
        plan: Duration::ZERO,
        memory: Duration::ZERO,
        undo: Duration::ZERO,
        page_gather: Duration::ZERO,
        page_seal: Duration::ZERO,
        page_verify: Duration::ZERO,
        page_recheck: Duration::ZERO,
        wal_encode: Duration::ZERO,
        wal_crc: Duration::ZERO,
        indexes_updated: 0,
    }) };
    static SUSPEND_SYNC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[inline]
pub(crate) fn start() -> Option<Instant> {
    #[cfg(test)]
    {
        if ENABLED.with(|flag| flag.get()) {
            return Some(Instant::now());
        }
    }
    None
}

pub(crate) fn add_compare(mark: Option<Instant>) {
    add(|profile| &mut profile.compare, mark);
}

pub(crate) fn add_prepare(mark: Option<Instant>) {
    add(|profile| &mut profile.prepare, mark);
}

pub(crate) fn add_apply(mark: Option<Instant>) {
    add(|profile| &mut profile.apply, mark);
}

pub(crate) fn add_validate(mark: Option<Instant>) {
    add(|profile| &mut profile.validate_ids, mark);
}

pub(crate) fn add_decode(mark: Option<Instant>) {
    add(|profile| &mut profile.decode, mark);
}

pub(crate) fn add_heap_edit(mark: Option<Instant>) {
    add(|profile| &mut profile.heap_edit, mark);
}

pub(crate) fn add_index_edit(mark: Option<Instant>) {
    add(|profile| &mut profile.index_edit, mark);
}

pub(crate) fn note_leaf_batch(entries: u64) {
    #[cfg(test)]
    if ENABLED.with(std::cell::Cell::get) {
        DATA.with(|data| {
            let mut profile = data.get();
            profile.leaf_batches = profile.leaf_batches.saturating_add(entries);
            data.set(profile);
        });
    }
    #[cfg(not(test))]
    {
        let _ = entries;
    }
}

pub(crate) fn note_index_single() {
    #[cfg(test)]
    if ENABLED.with(std::cell::Cell::get) {
        DATA.with(|data| {
            let mut profile = data.get();
            profile.index_singles = profile.index_singles.saturating_add(1);
            data.set(profile);
        });
    }
}

pub(crate) fn note_reused_path() {
    note_u64(|profile| &mut profile.reused_paths, 1);
}

pub(crate) fn note_path_invalidation() {
    note_u64(|profile| &mut profile.path_invalidations, 1);
}

pub(crate) fn note_ancestor_read() {
    note_u64(|profile| &mut profile.ancestor_reads, 1);
}

pub(crate) fn note_ancestor_write() {
    note_u64(|profile| &mut profile.ancestor_writes, 1);
}

pub(crate) fn note_separator_update() {
    note_u64(|profile| &mut profile.separator_updates, 1);
}

pub(crate) fn note_descent() {
    note_u64(|profile| &mut profile.descents, 1);
}

pub(crate) fn note_leaf_redistribution() {
    note_u64(|profile| &mut profile.leaf_redistributions, 1);
}

pub(crate) fn note_leaf_merges(count: u64) {
    note_u64(|profile| &mut profile.leaf_merges, count);
}

pub(crate) fn note_internal_merges(count: u64) {
    note_u64(|profile| &mut profile.internal_merges, count);
}

pub(crate) fn note_root_contractions(count: u64) {
    note_u64(|profile| &mut profile.root_contractions, count);
}

pub(crate) fn note_page_alloc() {
    note_u64(|profile| &mut profile.pages_allocated, 1);
}

pub(crate) fn note_page_free() {
    note_u64(|profile| &mut profile.pages_freed, 1);
}

pub(crate) fn note_bulk_span() {
    note_u64(|profile| &mut profile.bulk_spans, 1);
}

pub(crate) fn note_scratch(bytes: u64) {
    note_u64(|profile| &mut profile.scratch_bytes, bytes);
}

pub(crate) fn note_leaf_decode() {
    note_u64(|profile| &mut profile.leaf_decodes, 1);
}

pub(crate) fn note_sibling_step() {
    note_u64(|profile| &mut profile.sibling_steps, 1);
}

pub(crate) fn note_posting_compare_n(count: u64) {
    note_u64(|profile| &mut profile.posting_compares, count);
}

pub(crate) fn note_duplicate_check_n(count: u64) {
    note_u64(|profile| &mut profile.duplicate_checks, count);
}

pub(crate) fn note_ordered_verified(count: u64) {
    note_u64(|profile| &mut profile.ordered_verified, count);
}

pub(crate) fn note_fallback_verified(count: u64) {
    note_u64(|profile| &mut profile.fallback_verified, count);
}

pub(crate) fn add_presence_build(mark: Option<Instant>) {
    add(|profile| &mut profile.presence_build, mark);
}

pub(crate) fn add_presence_member(mark: Option<Instant>) {
    add(|profile| &mut profile.presence_member, mark);
}

pub(crate) fn note_map_bytes(bytes: u64) {
    note_u64(|profile| &mut profile.map_bytes, bytes);
}

pub(crate) fn note_map_hit(count: u64) {
    note_u64(|profile| &mut profile.map_hits, count);
}

pub(crate) fn note_map_miss() {
    note_u64(|profile| &mut profile.map_misses, 1);
}

pub(crate) fn note_presence_verified(count: u64) {
    note_u64(|profile| &mut profile.presence_verified, count);
}

pub(crate) fn note_presence_build_count() {
    note_u64(|profile| &mut profile.presence_builds, 1);
}

pub(crate) fn note_estimated_pages(pages: u64) {
    note_u64(|profile| &mut profile.estimated_pages, pages);
}

pub(crate) fn note_scanned_pages(pages: u64) {
    note_u64(|profile| &mut profile.scanned_pages, pages);
}

pub(crate) fn note_early_plan() {
    note_u64(|profile| &mut profile.early_plans, 1);
}

pub(crate) fn note_validation_skipped() {
    note_u64(|profile| &mut profile.validations_skipped, 1);
}

pub(crate) fn note_tree_validation() {
    note_u64(|profile| &mut profile.tree_validations, 1);
}

pub(crate) fn add_path_record(mark: Option<Instant>) {
    add(|profile| &mut profile.path_record, mark);
}

fn note_u64(slot: fn(&mut Profile) -> &mut u64, amount: u64) {
    #[cfg(test)]
    if ENABLED.with(std::cell::Cell::get) {
        DATA.with(|data| {
            let mut profile = data.get();
            let current = *slot(&mut profile);
            *slot(&mut profile) = current.saturating_add(amount);
            data.set(profile);
        });
    }
    #[cfg(not(test))]
    {
        let _ = (slot, amount);
    }
}

pub(crate) fn add_wal_write(mark: Option<Instant>) {
    add(|profile| &mut profile.wal_write, mark);
}

pub(crate) fn add_wal_sync(mark: Option<Instant>) {
    add(|profile| &mut profile.wal_sync, mark);
}

pub(crate) fn add_db_write(mark: Option<Instant>) {
    add(|profile| &mut profile.db_write, mark);
}

pub(crate) fn add_db_sync(mark: Option<Instant>) {
    add(|profile| &mut profile.db_sync, mark);
}

pub(crate) fn add_wal_clear(mark: Option<Instant>) {
    add(|profile| &mut profile.wal_clear, mark);
}

pub(crate) fn add_parse(mark: Option<Instant>) {
    add(|profile| &mut profile.parse, mark);
}

pub(crate) fn add_plan(mark: Option<Instant>) {
    add(|profile| &mut profile.plan, mark);
}

pub(crate) fn add_memory(mark: Option<Instant>) {
    add(|profile| &mut profile.memory, mark);
}

pub(crate) fn add_page_gather(mark: Option<Instant>) {
    add(|profile| &mut profile.page_gather, mark);
}

pub(crate) fn add_wal_encode(mark: Option<Instant>) {
    add(|profile| &mut profile.wal_encode, mark);
}

pub(crate) fn add_wal_crc(mark: Option<Instant>) {
    add(|profile| &mut profile.wal_crc, mark);
}

pub(crate) fn note_index_updated() {
    note_u64(|profile| &mut profile.indexes_updated, 1);
}

/// Records `slot` when dropped, including on an early return.
pub(crate) struct Timer {
    slot: fn(&mut Profile) -> &mut Duration,
    mark: Option<Instant>,
}

impl Timer {
    pub(crate) fn new(slot: fn(&mut Profile) -> &mut Duration) -> Self {
        Self {
            slot,
            mark: start(),
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        add(self.slot, self.mark.take());
    }
}

/// Benchmark-only suspension of file sync. Production builds cannot set it.
/// A run that uses it is not a durability result.
#[cfg(test)]
pub(crate) struct SuspendSync;

#[cfg(test)]
impl SuspendSync {
    pub(crate) fn new() -> Self {
        SUSPEND_SYNC.with(|flag| flag.set(true));
        Self
    }
}

#[cfg(test)]
impl Drop for SuspendSync {
    fn drop(&mut self) {
        SUSPEND_SYNC.with(|flag| flag.set(false));
    }
}

#[cfg(test)]
pub(crate) fn sync_suspended() -> bool {
    SUSPEND_SYNC.with(|flag| flag.get())
}

#[cfg(test)]
pub(crate) fn note_checkpoint_io(count: u64, batches: u64) {
    note_u64(|p| &mut p.checkpoint_batches, batches);
    note_u64(|p| &mut p.checkpoint_seeks, count);
}

pub(crate) fn note_frames(count: u32) {
    #[cfg(test)]
    {
        if ENABLED.with(|flag| flag.get()) {
            DATA.with(|data| {
                let mut profile = data.get();
                profile.frames = count;
                data.set(profile);
            });
        }
    }
    #[cfg(not(test))]
    {
        let _ = count;
    }
}

pub(crate) fn note_heap_page() {
    note_counter(|profile| &mut profile.heap_pages);
}

pub(crate) fn note_index_page() {
    note_counter(|profile| &mut profile.index_pages);
}

pub(crate) fn note_other_page() {
    note_counter(|profile| &mut profile.other_pages);
}

pub(crate) fn note_wal_bytes(bytes: usize) {
    #[cfg(test)]
    if ENABLED.with(std::cell::Cell::get) {
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        DATA.with(|data| {
            let mut profile = data.get();
            profile.wal_bytes = profile.wal_bytes.saturating_add(bytes);
            data.set(profile);
        });
    }
    #[cfg(not(test))]
    {
        let _ = bytes;
    }
}

fn note_counter(slot: fn(&mut Profile) -> &mut u32) {
    #[cfg(test)]
    if ENABLED.with(std::cell::Cell::get) {
        DATA.with(|data| {
            let mut profile = data.get();
            let current = *slot(&mut profile);
            *slot(&mut profile) = current.saturating_add(1);
            data.set(profile);
        });
    }
    #[cfg(not(test))]
    {
        let _ = slot;
    }
}

pub(crate) fn note_row_compare() {
    #[cfg(test)]
    {
        if ENABLED.with(|flag| flag.get()) {
            DATA.with(|data| {
                let mut profile = data.get();
                profile.row_compares = profile.row_compares.saturating_add(1);
                data.set(profile);
            });
        }
    }
}

#[cfg(test)]
pub(crate) struct Guard;

#[cfg(test)]
impl Drop for Guard {
    fn drop(&mut self) {
        ENABLED.with(|flag| flag.set(false));
    }
}

#[cfg(test)]
pub(crate) fn enable() -> Guard {
    set_enabled(true);
    reset();
    Guard
}

#[cfg(test)]
pub(crate) fn set_enabled(enabled: bool) {
    ENABLED.with(|flag| flag.set(enabled));
}

#[cfg(test)]
pub(crate) fn reset() {
    DATA.with(|data| data.set(Profile::default()));
}

#[cfg(test)]
pub(crate) fn take() -> Profile {
    DATA.with(|data| data.get())
}

fn add(slot: fn(&mut Profile) -> &mut Duration, mark: Option<Instant>) {
    #[cfg(test)]
    {
        let Some(mark) = mark else {
            return;
        };
        DATA.with(|data| {
            let mut profile = data.get();
            *slot(&mut profile) += mark.elapsed();
            data.set(profile);
        });
    }
    #[cfg(not(test))]
    {
        let _ = (slot, mark);
    }
}

/// Test-only ownership wrapper: measure the original scope-exit drop without
/// moving cleanup earlier in the operation. Production retains the plain value.
#[cfg(test)]
pub(crate) struct ProfiledDrop<T> {
    value: Option<T>,
    slot: fn(&mut Profile) -> &mut Duration,
}
#[cfg(test)]
impl<T> ProfiledDrop<T> {
    pub(crate) fn new(value: T, slot: fn(&mut Profile) -> &mut Duration) -> Self {
        Self {
            value: Some(value),
            slot,
        }
    }
    pub(crate) fn into_inner(mut self) -> T {
        self.value.take().expect("owned profiling value")
    }
}
#[cfg(test)]
impl<T> std::ops::Deref for ProfiledDrop<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.value.as_ref().expect("owned profiling value")
    }
}
#[cfg(test)]
impl<T> Drop for ProfiledDrop<T> {
    fn drop(&mut self) {
        if let Some(value) = self.value.take() {
            let _timer = Timer::new(self.slot);
            drop(value);
        }
    }
}
#[cfg(test)]
pub(crate) fn note_full_image_validation(rows: usize) {
    note_u64(|p| &mut p.full_image_validations, 1);
    note_u64(|p| &mut p.full_image_rows, rows as u64);
}

#[cfg(test)]
pub(crate) fn note_relocation(same: bool, same_page: bool) {
    if !same_page {
        note_u64(|p| &mut p.relocate_cross_page, 1);
    }
    if same {
        note_u64(|p| &mut p.relocate_same, 1);
    } else {
        note_u64(|p| &mut p.relocate_moved, 1);
    }
}

#[cfg(test)]
pub(crate) fn note_minimum_read() {
    note_u64(|p| &mut p.minimum_reads, 1);
}
#[cfg(test)]
pub(crate) fn note_index_mutation(insert: bool) {
    if insert {
        note_u64(|p| &mut p.mutation_inserts, 1);
    } else {
        note_u64(|p| &mut p.mutation_deletes, 1);
    }
}

#[cfg(test)]
pub(crate) fn note_single_borrows() {
    note_u64(|p| &mut p.single_borrows, 1);
}
#[cfg(test)]
pub(crate) fn note_single_merges() {
    note_u64(|p| &mut p.single_merges, 1);
}
#[cfg(test)]
pub(crate) fn note_single_internal_repairs() {
    note_u64(|p| &mut p.single_internal_repairs, 1);
}
#[cfg(test)]
mod drop_tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};
    struct Counted(Rc<Cell<usize>>);
    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[test]
    fn profiled_drop_preserves_scope_exit_and_consumed_ownership() {
        let count = Rc::new(Cell::new(0));
        {
            let _value = ProfiledDrop::new(Counted(count.clone()), |p| &mut p.undo_drop);
            assert_eq!(count.get(), 0);
        }
        assert_eq!(count.get(), 1);
        let value = ProfiledDrop::new(Counted(count.clone()), |p| &mut p.undo_drop).into_inner();
        assert_eq!(count.get(), 1);
        drop(value);
        assert_eq!(count.get(), 2);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _value = ProfiledDrop::new(Counted(count.clone()), |p| &mut p.undo_drop);
            panic!("unwind the wrapper");
        }));
        assert!(caught.is_err());
        assert_eq!(count.get(), 3);
    }
}
