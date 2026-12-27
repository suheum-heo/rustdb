# Storage benchmark

Two release runs are recorded here. They use the same example and the same row shape. They are not a paired control: the Milestone 3 numbers are from an earlier session that rewrote the whole file, and the Milestone 4 numbers are from a later session that checkpoints dirty pages. Do not subtract one table from the other and call the difference a speedup measured in one sitting.

## Reproduce

```bash
cargo run --release --example storage_bench
```

The example opens a fresh file under the process temporary directory for each size. It prints the hardware lines and the measurements below.

## Setup

Both runs used this machine and this harness.

| Item | Value |
| --- | --- |
| Machine | Apple M5, 16 GiB RAM, `arm64` |
| OS | macOS (`darwin` 25.2.0) |
| Compiler | `rustc 1.100.0 (0ef1bc386 2026-11-09)` |
| Build | `cargo run --release --example storage_bench` |
| Schema | `bench (id INT, email TEXT, note TEXT, active BOOLEAN)` |
| Row shape | `user#####@example.com`, a 64-byte `note`, and a boolean |
| Location | Process temporary directory |

The timer for the load starts after `CREATE TABLE`. Each insert, update, and scan is one SQL statement. Scans read the in-memory table and do not write the file.

One discarded database of 20 rows runs first. Each measured size then uses a new file:

1. Insert `N` rows, one statement at a time, and record the total. The mean is that total divided by `N`.
2. Record the file length after those `N` rows.
3. Run `SELECT id, email, note, active FROM bench` five times.
4. Run `UPDATE bench SET active = ... WHERE id = 1` five times, flipping the boolean each time. Each update matches one row.
5. Insert five more rows. Those samples see `N`, then `N + 1`, through `N + 4` rows. The file length above is from before these five inserts.

For five samples, the median is the middle value after sorting.

The Milestone 3 publisher synced a temporary file, synced the parent directory, renamed the file, and synced the parent directory again. The Milestone 4 publisher syncs the redo log, syncs the database, and syncs the truncated log. Both are wall times for a durable statement, not CPU time.

## Milestone 3, historical full-file run

Measured on 13 November 2026. This is the run that was current when Milestone 3 shipped. It is kept so the later incremental run has something to sit next to. It is not a rerun from the Milestone 4 session.

| Rows | File size | Load | Mean insert during load | Scan min / median / max | Update min / median / max | Later insert min / median / max |
| --- | ---: | ---: | ---: | --- | --- | --- |
| 100 | 45,056 bytes (11 pages) | 1,051 ms | 10.5 ms | 0.036 / 0.041 / 0.130 ms | 9.1 / 9.8 / 12.9 ms | 8.8 / 12.0 / 13.1 ms |
| 1,000 | 290,816 bytes (71 pages) | 11,771 ms | 11.8 ms | 0.045 / 0.046 / 0.106 ms | 11.7 / 13.2 / 14.0 ms | 12.8 / 13.1 / 14.0 ms |
| 10,000 | 2,748,416 bytes (671 pages) | 264,912 ms | 26.5 ms | 0.351 / 0.372 / 0.465 ms | 44.8 / 44.9 / 45.2 ms | 43.7 / 43.8 / 44.2 ms |

Page size is 4,096 bytes. The microsecond samples from that run are:

| Rows | Scan (µs) | Update (µs) | Later insert (µs) |
| --- | --- | --- | --- |
| 100 | 130, 52, 39, 36, 41 | 9,615, 9,957, 9,821, 9,139, 12,869 | 9,140, 8,755, 13,125, 13,020, 11,963 |
| 1,000 | 106, 48, 45, 46, 46 | 11,683, 12,877, 13,985, 13,987, 13,184 | 12,835, 14,011, 13,121, 12,799, 13,069 |
| 10,000 | 465, 400, 364, 372, 351 | 44,832, 44,821, 45,118, 45,161, 44,886 | 44,235, 43,731, 43,817, 44,234, 43,764 |

## Milestone 4, incremental checkpoint

Measured on 13 November 2026, after the redo-log checkpoint replaced ordinary full-file publishes. Same harness, same machine model, a different process and a later clock time. Each mutating statement synced the log, synced the database, and synced the truncated log.

| Rows | File size | Load | Mean insert during load | Scan min / median / max | Update min / median / max | Later insert min / median / max |
| --- | ---: | ---: | ---: | --- | --- | --- |
| 100 | 24,576 bytes (6 pages) | 1,245 ms | 12.5 ms | 0.059 / 0.065 / 0.148 ms | 11.0 / 12.0 / 13.4 ms | 12.2 / 14.0 / 15.0 ms |
| 1,000 | 147,456 bytes (36 pages) | 12,683 ms | 12.7 ms | 0.116 / 0.117 / 0.207 ms | 13.0 / 14.9 / 15.0 ms | 11.9 / 12.0 / 12.0 ms |
| 10,000 | 1,376,256 bytes (336 pages) | 140,412 ms | 14.0 ms | 0.495 / 0.577 / 0.626 ms | 23.3 / 25.8 / 27.7 ms | 13.9 / 14.8 / 15.2 ms |

The microsecond samples from this run are:

| Rows | Scan (µs) | Update (µs) | Later insert (µs) |
| --- | --- | --- | --- |
| 100 | 148, 80, 62, 65, 59 | 13,401, 11,973, 11,018, 12,091, 11,743 | 12,214, 13,930, 14,038, 14,023, 14,979 |
| 1,000 | 207, 120, 116, 117, 116 | 14,862, 14,950, 14,947, 13,985, 13,023 | 11,993, 11,863, 11,983, 12,034, 12,027 |
| 10,000 | 602, 626, 495, 577, 567 | 27,744, 27,136, 25,818, 24,934, 23,312 | 13,907, 14,776, 15,154, 13,987, 14,899 |

At 100 and 1,000 rows the mutation times sit next to the older run. The fixed cost is the three syncs, and the files are small enough that rewriting them was not yet the dominant part of that older run. At 10,000 rows the incremental file is 336 pages instead of 671, the load finished in 140 s instead of 265 s, and a single-row insert after the load had a median of 14.8 ms instead of 43.8 ms. The median update was 25.8 ms instead of 44.9 ms. The scan median was 0.577 ms. Scans still read memory. The first sample in each scan series is the slow one, same as before.

These two runs do not isolate the checkpoint from the rest of the machine. Background activity was not controlled, and the older run was not repeated in this session.

## One-row update profile

This is a separate release run on the same machine, on 13 November 2026. It is not part of `storage_bench`. The command is:

```bash
cargo test --release --lib profile_single_row_update_on_ten_thousand_rows -- --ignored --nocapture
```

The test is ignored, so `cargo test` does not run it. It builds 10,000 rows with one publish, then runs one SQL `UPDATE` that changes a single boolean. The row text is 64 bytes. Every sample compared all 10,000 rows and wrote 2 frames: page 0 and the heap page that holds the row.

An in-memory database, with no file, ran the same update five times. Those times are parse, the `WHERE` scan of the in-memory vector, and the in-memory row replace:

`538, 544, 546, 549, 716` µs. Median `546` µs.

The file update, five samples sorted by total wall time, in microseconds:

| Total | Row compare | Editor apply | WAL write | WAL sync | DB write | DB sync | WAL clear |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 13,625 | 862 | 1,437 | 44 | 3,822 | 7 | 2,968 | 3,202 |
| 20,746 | 7,703 | 8,278 | 47 | 3,708 | 6 | 4,085 | 2,751 |
| 21,003 | 7,715 | 8,283 | 39 | 3,760 | 7 | 4,000 | 3,015 |
| 21,011 | 7,657 | 8,233 | 36 | 4,082 | 9 | 3,999 | 2,781 |
| 21,102 | 7,761 | 8,344 | 65 | 3,684 | 11 | 3,937 | 3,029 |

Editor apply includes the row compare. On the median sample the rest of the editor is `8,283 − 7,715 = 568` µs. That is page serialization and the in-place cell write. The WAL write is 39 µs and the database page write is 7 µs. The three syncs are `3,760 + 4,000 + 3,015 = 10,775` µs, about half of the 21.0 ms statement. The remainder, about 1.9 ms, is SQL parsing, the in-memory scan, and the handoff into the editor.

The fast sample spent 0.86 ms comparing rows. The other four spent 7.7–7.8 ms. A checkpoint clears the pager cache, so an update after that cache is gone re-reads every heap page while it compares every row. The open that precedes the first update leaves the cache warm, which is why one sample is much faster. The compare is O(N) in the number of rows even when one row changes. On a cold cache that work is real, and it is still smaller than the three syncs together. This run did not change the update algorithm.

## Milestone 5 index measurements

These numbers are from one release run on the same machine. They are not a claim that `SELECT` got faster. In that run, `SELECT` still scanned the in-memory table. The indexed file was migrated to version 3 before `CREATE INDEX idx_bench_age ON bench(age)`. The plain file stayed version 2 and has no index. Each disk time is one sample and includes `fsync`.

Reproduce the standalone tree with:

```bash
cargo test --release --lib storage::btree::tests::profile_standalone_tree -- --ignored --nocapture
```

The tree is an in-memory page store using the production fanout (254 leaf entries, 203 internal separators). Equality is the mean of one lookup per key. The range is the inclusive prefix from `0` through `count / 10`.

| Keys | Height | Build | Equality | Range |
| --- | --- | --- | --- | --- |
| 100 | 1 | 181 µs | 778 ns | 1 µs, 11 rows |
| 1,000 | 2 | 1,476 µs | 1,025 ns | 3 µs, 101 rows |
| 10,000 | 2 | 15,170 µs | 842 ns | 10 µs, 1,001 rows |
| 100,000 | 3 | 154,714 µs | 729 ns | 46 µs, 10,001 rows |

Reproduce the file measurements with:

```bash
cargo test --release --lib database::tests::profile_index_maintenance -- --ignored --nocapture
```

The schema is `bench (id INT, age INT, email TEXT, note TEXT, active BOOLEAN)`. `N` rows are inserted before the timed statements. Build is `CREATE INDEX` on `age` for the migrated file, and an empty step for the plain file. The timed insert, update, and delete each change one row. The update sets `age` to 42, which is not the value that row already held. `select_rows` was `N` after the extra insert and the delete, which is the full remaining table.

| N | Index build | Insert, plain | Insert, indexed | Update, plain | Update, indexed | Delete, plain | Delete, indexed | Bytes, plain | Bytes, indexed |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | 12.2 ms | 12,349 µs | 12,960 µs | 11,785 µs | 12,005 µs | 11,253 µs | 12,983 µs | 16,384 | 24,576 |
| 1,000 | 17.3 ms | 11,938 µs | 12,303 µs | 13,244 µs | 16,128 µs | 12,029 µs | 12,873 µs | 90,112 | 122,880 |

The extra bytes are 8,192 at 100 rows and 32,768 at 1,000 rows. The statement times are dominated by the three checkpoint syncs. They do not show a query improvement, because nothing in that run asked `SELECT` to walk the tree.

## Milestone 6 SQL SELECT

These times are end-to-end `SELECT` latency. They are not standalone B+ tree lookups. Each sample is `Database::execute` of one statement, then a sum of the returned `id` values. `std::hint::black_box` keeps that sum and the row count. The indexed and sequential runs had to return the same ids, and the row count had to match the predicate. A mismatch fails the run.

Two release runs used this harness. The first used an index for every integer range. The second is the current planner: a range that covers every stored key becomes a sequential scan, and `EXPLAIN` reports that path after the timed samples.

Reproduce it with:

```bash
cargo test --release --lib database::tests::profile_index_select -- --ignored --nocapture
```

| Item | Value |
| --- | --- |
| Machine | Apple M5, 16 GiB RAM (`hw.memsize` 17,179,869,184), `arm64` |
| OS | macOS (`darwin` 25.2.0) |
| Compiler | `rustc 1.100.0 (0ef1bc386 2026-11-09)` |
| Build | `cargo test --release --lib database::tests::profile_index_select -- --ignored --nocapture` |
| Schema | `bench (id INT, age INT, note TEXT)` |
| Rows | `id` from 1 through N, `age = id % 100`, `note = 'n'` |
| Load | `INSERT` batches of 500 rows. Not included in the times |
| Indexed file | Migrated to version 3, then `CREATE INDEX idx_bench_age ON bench(age)` |
| Sequential file | Version 2, no index |
| Cold sample | One `SELECT` immediately after `clear_page_cache` |
| Warm sample | Median of the next 9 `SELECT`s on that same open database |

Opening the file already copies the heap into the row vector and, for the indexed file, walks the tree while checking it. The cache clear drops those pages. A sequential `SELECT` still does not read the file: the rows are in memory. An indexed `SELECT` reads B+ tree pages. The cold sample pays for that read and for the page checksum. The warm samples reuse the cache. The heap stays in memory either way.

Speedup is the sequential time divided by the indexed time. A number above 1 means the index plan was faster. `eq` is `WHERE age = 7` (1% of the rows). `range10` is `WHERE age >= 0 AND age <= 9` (10%). `range50` is `WHERE age >= 50` (50%). `all` is `WHERE age >= 0` (every row, because `age` is 0 through 99). In this data the stored ages are 0 through 99, so `all` covers every index key. `range50` does not: keys below 50 remain.

### Before the stored-key guard

Every range used `IndexScan`.

| N | Query | Rows | Selectivity | Indexed cold | Indexed warm | Seq cold | Seq warm | Cold speedup | Warm speedup |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1,000 | eq | 10 | 0.0100 | 346 µs | 10 µs | 17 µs | 16 µs | 0.049 | 1.600 |
| 1,000 | range10 | 100 | 0.1000 | 114 µs | 18 µs | 37 µs | 38 µs | 0.325 | 2.111 |
| 1,000 | range50 | 500 | 0.5000 | 216 µs | 36 µs | 26 µs | 25 µs | 0.120 | 0.694 |
| 1,000 | all | 1,000 | 1.0000 | 380 µs | 88 µs | 40 µs | 28 µs | 0.105 | 0.318 |
| 10,000 | eq | 100 | 0.0100 | 311 µs | 12 µs | 90 µs | 84 µs | 0.289 | 7.000 |
| 10,000 | range10 | 1,000 | 0.1000 | 379 µs | 75 µs | 227 µs | 220 µs | 0.599 | 2.933 |
| 10,000 | range50 | 5,000 | 0.5000 | 1,312 µs | 294 µs | 180 µs | 142 µs | 0.137 | 0.483 |
| 10,000 | all | 10,000 | 1.0000 | 2,525 µs | 564 µs | 206 µs | 194 µs | 0.082 | 0.344 |
| 100,000 | eq | 1,000 | 0.0100 | 590 µs | 56 µs | 627 µs | 601 µs | 1.063 | 10.732 |
| 100,000 | range10 | 10,000 | 0.1000 | 2,782 µs | 632 µs | 1,777 µs | 1,730 µs | 0.639 | 2.737 |
| 100,000 | range50 | 50,000 | 0.5000 | 12,350 µs | 3,185 µs | 1,232 µs | 1,218 µs | 0.100 | 0.382 |
| 100,000 | all | 100,000 | 1.0000 | 24,517 µs | 7,003 µs | 1,815 µs | 1,729 µs | 0.074 | 0.247 |

On a warm cache, equality was faster with the index: 1.6x at 1,000 rows, 7.0x at 10,000, and 10.7x at 100,000. The 10% range was also faster when warm (2.1x to 2.9x). The 50% and 100% ranges were slower. Those plans read a large part of the tree, checked every candidate against the heap, and sorted the positions back into insertion order.

The checksums of the returned ids matched across the two files. For equality they were 4,570, 495,700, and 49,957,000. For every row they were 500,500, 50,005,000, and 5,000,050,000.

### After the stored-key guard

`all` is `SeqScan` because every stored age is at least 0. `eq`, `range10`, and `range50` stay `IndexScan`. The cold `all` sample still reads the index's minimum and maximum key before the memory scan, which is why its cold time is higher than the file that has no index. The warm times then sit next to the sequential scan. At 100,000 rows the warm `all` time fell from 7,003 µs to 1,783 µs. The 50% range is unchanged on purpose: keys below 50 exist, so the planner cannot prove that the range returns most of the table without assuming how the keys are distributed.

| N | Query | Path | Rows | Selectivity | Indexed cold | Indexed warm | Seq cold | Seq warm | Cold speedup | Warm speedup |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1,000 | eq | IndexScan | 10 | 0.0100 | 216 µs | 9 µs | 19 µs | 18 µs | 0.088 | 2.000 |
| 1,000 | range10 | IndexScan | 100 | 0.1000 | 176 µs | 23 µs | 42 µs | 41 µs | 0.239 | 1.783 |
| 1,000 | range50 | IndexScan | 500 | 0.5000 | 340 µs | 51 µs | 22 µs | 20 µs | 0.065 | 0.392 |
| 1,000 | all | SeqScan | 1,000 | 1.0000 | 160 µs | 36 µs | 34 µs | 33 µs | 0.212 | 0.917 |
| 10,000 | eq | IndexScan | 100 | 0.0100 | 246 µs | 13 µs | 98 µs | 90 µs | 0.398 | 6.923 |
| 10,000 | range10 | IndexScan | 1,000 | 0.1000 | 422 µs | 81 µs | 247 µs | 246 µs | 0.585 | 3.037 |
| 10,000 | range50 | IndexScan | 5,000 | 0.5000 | 1,475 µs | 300 µs | 162 µs | 150 µs | 0.110 | 0.500 |
| 10,000 | all | SeqScan | 10,000 | 1.0000 | 369 µs | 205 µs | 349 µs | 196 µs | 0.946 | 0.956 |
| 100,000 | eq | IndexScan | 1,000 | 0.0100 | 615 µs | 49 µs | 771 µs | 625 µs | 1.254 | 12.755 |
| 100,000 | range10 | IndexScan | 10,000 | 0.1000 | 3,034 µs | 617 µs | 1,791 µs | 1,783 µs | 0.590 | 2.890 |
| 100,000 | range50 | IndexScan | 50,000 | 0.5000 | 12,721 µs | 3,472 µs | 1,329 µs | 1,205 µs | 0.104 | 0.347 |
| 100,000 | all | SeqScan | 100,000 | 1.0000 | 2,085 µs | 1,783 µs | 1,804 µs | 1,736 µs | 0.865 | 0.974 |

The same checksums matched again. Warm equality is 2.0x, 6.9x, and 12.8x. The warm 10% range is 1.8x to 3.0x. The warm 50% range remains slower, at 0.35x for 100,000 rows.

## Milestone 7 nested-loop join

Measured on 14 November 2026. The database is in memory. Each input is `lhs (id INT, note INT)` and `rhs (id INT, note INT)`. Identity rows use `id = note = 0..N-1` on both sides, so an equality join examines `N × N` pairs and returns `N` rows. The duplicate shape uses the same left ids and sets each right id to `id % 50`, which still returns 1,000 rows: keys `0..49` match 20 times each, and keys `50..999` match nothing. The timed statement is `SELECT lhs.id, rhs.note FROM lhs JOIN rhs ON lhs.id = rhs.id`. Load time is not included. The checksum is the sum of the returned left ids, and the run checks it. `std::hint::black_box` consumes that sum and the row count.

```bash
cargo test --release --test milestone7 profile_nested_loop_join -- --ignored --nocapture
```

| Item | Value |
| --- | --- |
| Machine | Apple M5, 16 GiB RAM (`hw.memsize` 17,179,869,184), `arm64` |
| Compiler | `rustc 1.100.0 (0ef1bc386 2026-11-09)` |
| Build | `cargo test --release --offline --test milestone7 profile_nested_loop_join -- --ignored --nocapture` |
| Algorithm | Nested loop. Every pair is tested. No index is read. |

`Value` and `Vec<Value>` were each 24 bytes. A returned row is two integers, so the result byte count is `matches × 72`. The copy byte count is one input: `N × 72` after the review, and both inputs (`(N + M) × 72`) before it. These counts are the row vectors, not process RSS. A failed pair is not stored. With no `ORDER BY`, a match is projected immediately, so this statement does not keep a wider joined row. `ORDER BY` still does.

The same harness was run immediately before and after that copy change. The tables have equal size, so the change copies one input instead of two. The warm time is the median of five repeats. The cold time is the first sample.

| Shape | N | Pairs | Matches | Before cold | Before warm | After cold | After warm | Copied bytes before | Copied bytes after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| identity | 100 | 10,000 | 100 | 596 µs | 69 µs | 315 µs | 98 µs | 14,400 | 7,200 |
| identity | 1,000 | 1,000,000 | 1,000 | 5,626 µs | 5,774 µs | 8,248 µs | 6,673 µs | 144,000 | 72,000 |
| identity | 4,000 | 16,000,000 | 4,000 | 90,260 µs | 90,669 µs | 94,148 µs | 93,058 µs | 576,000 | 288,000 |
| duplicate | 1,000 | 1,000,000 | 1,000 | 5,734 µs | 5,735 µs | 5,980 µs | 5,957 µs | 144,000 | 72,000 |

The 4,000-row identity still copies 288,000 bytes after the change because only one of the two equal inputs is copied; before the change that case copied 576,000 bytes. Result bytes stayed 7,200, 72,000, and 288,000. From 1,000 to 4,000 rows the pair count grows by 16× and the later warm time grows from 6,673 µs to 93,058 µs, about 14×. That is the `N × M` term. Halving the copied input does not move the time in a consistent direction: the 4,000-row warm sample went from 90,669 µs to 93,058 µs. Pair evaluation dominates the copy. Nothing in these numbers is an index lookup.

## Milestone 8 index nested-loop join

Measured on 14 November 2026. The database is a file. Rows are loaded, the file is migrated, and the nested-loop samples run before `CREATE INDEX idx_rhs_id ON rhs(id)`. The index samples run after that statement. Index build time is not included. Each input is `lhs (id INT, note INT)` and `rhs (id INT, note INT)`. Identity rows use `id = note = 0..N-1` on both sides, so the join returns `N` rows. The duplicate shape sets each right id to `id % 50`. Keys `0..49` match, and the other left keys match nothing. Both shapes return `N` rows. The timed statement is `SELECT lhs.id, rhs.note FROM lhs JOIN rhs ON lhs.id = rhs.id`. The checksum is the sum of the returned left ids, and the run checks that both paths produce it. `std::hint::black_box` consumes that sum and the row count.

```bash
cargo test --release --test milestone8 profile_index_nested_loop_join -- --ignored --nocapture
```

| Item | Value |
| --- | --- |
| Machine | Apple M5, 16 GiB RAM (`hw.memsize` 17,179,869,184), `arm64` |
| Compiler | `rustc 1.100.0 (0ef1bc386 2026-11-09)` |
| Build | `cargo test --release --offline --test milestone8 profile_index_nested_loop_join -- --ignored --nocapture` |
| Algorithm | Nested loop, then one equality probe per outer row. No cost comparison. |

The warm time is the median of five repeats. The cold time is the first sample. Speedup is nested warm divided by index warm. Result bytes are the returned rows, `matches × 72`. Both paths copy one input of `N` rows before comparing. These counts are not process RSS.

| Shape | N | Pairs | Matches | Nested cold | Nested warm | Index cold | Index warm | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| identity | 100 | 10,000 | 100 | 428 µs | 111 µs | 196 µs | 76 µs | 1.46× |
| duplicate | 100 | 10,000 | 100 | 193 µs | 112 µs | 262 µs | 98 µs | 1.14× |
| identity | 1,000 | 1,000,000 | 1,000 | 9,490 µs | 8,735 µs | 1,077 µs | 805 µs | 10.85× |
| duplicate | 1,000 | 1,000,000 | 1,000 | 8,493 µs | 6,558 µs | 1,160 µs | 904 µs | 7.25× |
| identity | 4,000 | 16,000,000 | 4,000 | 108,798 µs | 98,952 µs | 3,627 µs | 2,966 µs | 33.36× |
| duplicate | 4,000 | 16,000,000 | 4,000 | 101,350 µs | 97,905 µs | 4,380 µs | 3,750 µs | 26.11× |
| identity | 10,000 | 100,000,000 | 10,000 | 616,276 µs | 622,670 µs | 10,341 µs | 7,982 µs | 78.01× |
| duplicate | 10,000 | 100,000,000 | 10,000 | 639,049 µs | 614,805 µs | 12,746 µs | 11,404 µs | 53.91× |

From 1,000 to 10,000 identity rows the pair count grows by 100× and the nested warm time grows from 8,735 µs to 622,670 µs, about 71×. The index warm time grows from 805 µs to 7,982 µs, about 10×, which tracks the outer row count rather than `N × M`. Both shapes return `N` rows. On this run the index warm time is lower at every measured point, including 100 identity rows (76 µs against 111 µs). An earlier run on this machine measured that same 100-row identity case at 125 µs against 99 µs, a 0.79× speedup. The planner still chooses the index. There is no cost model.

## Milestone 9 in-memory hash join

Measured on 14 November 2026. The database is a file. Rows are loaded and migrated before timing. The statement is `SELECT lhs.id, rhs.note FROM lhs JOIN rhs ON lhs.id = rhs.id`. Nested-loop samples run first, with the planner forced onto `NestedLoopJoin`. Hash samples run next, before any index exists. Index samples run after `CREATE INDEX idx_rhs_id ON rhs(id)`. Index build time is not included. Cold is the first sample. Warm is the median of the next five. All three paths must return the same row count and the same sum of left ids. `std::hint::black_box` consumes that sum and the row count.

Identity rows use `id = note = 0..N-1` on both sides, so the join returns `N` rows. The duplicate shape sets each right id to `id % 50` and still returns `N` rows. The null shape stores `NULL` for every even id on both sides and returns `N / 2` rows. `skew-outer` is 100 left rows against 10,000 right rows whose ids are `id % 100`, returning 10,000 rows. `skew-inner` is 10,000 left rows whose ids are `id % 100` against 100 right rows, returning 10,000 rows. `skew-outer-wide` is 100 left rows against 40,000 right rows whose ids are `id % 100`. `skew-outer-mid` is 1,000 left rows against 20,000 right rows whose ids are `id % 1000`. Equal sizes build the right table. The skew shapes build the smaller side.

`hash_bytes` is `positions * size_of::<usize>() + groups * (size_of::<usize>() + size_of::<Vec<usize>>()) + groups * (size_of::<u64>() + size_of::<Vec<KeyGroup>>())`. On this machine that is `positions * 8 + groups * 64`. `positions` is the number of non-NULL build keys. `groups` is the number of distinct build keys. A hash collision shares one map entry and adds another key group, so this count is an upper bound on map entries and the payload of one group per key. It does not include allocator slack, the copied build rows, or the probed table, and it is not process RSS.

```bash
cargo test --release --lib profile_hash_join -- --ignored --nocapture
```

| Item | Value |
| --- | --- |
| Machine | Apple M5, 16 GiB RAM (`hw.memsize` 17,179,869,184), `arm64` |
| Compiler | `rustc 1.100.0 (0ef1bc386 2026-11-09)` |
| Build | `cargo test --release --offline --lib profile_hash_join -- --ignored --nocapture` |
| Algorithm | Nested loop, then hash join, then one equality probe per outer row. The index sample forces the index path. The planner chooses hash unless the inner table is empty-probed or more than 64 times the outer table. |

Speedup is the nested warm time divided by the other warm time.

| Shape | Outer | Inner | Chosen | Matches | Build | Hash bytes | Nested warm | Hash warm | Index warm | Hash speedup | Index speedup |
| --- | ---: | ---: | --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| identity | 100 | 100 | HashJoin | 100 | rhs | 7,200 | 124 µs | 34 µs | 94 µs | 3.65× | 1.32× |
| duplicate | 100 | 100 | HashJoin | 100 | rhs | 4,000 | 102 µs | 25 µs | 132 µs | 4.08× | 0.77× |
| nulls | 100 | 100 | HashJoin | 50 | rhs | 3,600 | 150 µs | 33 µs | 64 µs | 4.55× | 2.34× |
| identity | 1,000 | 1,000 | HashJoin | 1,000 | rhs | 72,000 | 8,191 µs | 144 µs | 846 µs | 56.88× | 9.68× |
| duplicate | 1,000 | 1,000 | HashJoin | 1,000 | rhs | 11,200 | 6,811 µs | 102 µs | 952 µs | 66.77× | 7.15× |
| nulls | 1,000 | 1,000 | HashJoin | 500 | rhs | 36,000 | 6,030 µs | 76 µs | 400 µs | 79.34× | 15.07× |
| identity | 4,000 | 4,000 | HashJoin | 4,000 | rhs | 288,000 | 92,453 µs | 465 µs | 2,819 µs | 198.82× | 32.80× |
| duplicate | 4,000 | 4,000 | HashJoin | 4,000 | rhs | 35,200 | 91,343 µs | 343 µs | 3,742 µs | 266.31× | 24.41× |
| nulls | 4,000 | 4,000 | HashJoin | 2,000 | rhs | 144,000 | 89,085 µs | 278 µs | 1,425 µs | 320.45× | 62.52× |
| identity | 10,000 | 10,000 | HashJoin | 10,000 | rhs | 720,000 | 570,614 µs | 1,157 µs | 7,669 µs | 493.18× | 74.41× |
| duplicate | 10,000 | 10,000 | HashJoin | 10,000 | rhs | 83,200 | 589,898 µs | 831 µs | 10,896 µs | 709.87× | 54.14× |
| nulls | 10,000 | 10,000 | HashJoin | 5,000 | rhs | 360,000 | 543,034 µs | 698 µs | 3,780 µs | 777.99× | 143.66× |
| skew-outer | 100 | 10,000 | IndexNestedLoopJoin | 10,000 | lhs | 7,200 | 6,783 µs | 572 µs | 524 µs | 11.86× | 12.94× |
| skew-inner | 10,000 | 100 | HashJoin | 10,000 | rhs | 7,200 | 6,616 µs | 413 µs | 4,835 µs | 16.02× | 1.37× |
| skew-outer-wide | 100 | 40,000 | IndexNestedLoopJoin | 40,000 | lhs | 7,200 | 24,409 µs | 2,289 µs | 2,054 µs | 10.66× | 11.88× |
| skew-outer-mid | 1,000 | 20,000 | HashJoin | 20,000 | lhs | 72,000 | 117,962 µs | 1,177 µs | 1,850 µs | 100.22× | 63.76× |

Hash is faster than the nested loop at every point. It is also faster than the index except when the inner table is much larger than the outer table: 100× is 572 µs against 524 µs, and 400× is 2,289 µs against 2,054 µs. At 20× the hash scan is still faster, 1,177 µs against 1,850 µs. The planner therefore hashes a same-type equality unless the outer table is empty or the inner table has more than 64 times as many rows. There is no cost model and no histogram. The index column is the cost of forcing that path; it is not the path chosen for the equal-size rows.

## Milestone 10 single-table aggregation

Measured on 14 November 2026. The database is in memory, so the times are the query and not `fsync`. Each size builds `samples(id INT, bucket INT, amount INT, flag BOOLEAN)` with one `INSERT` per row. `bucket` is `id % 10`. `amount` is `NULL` when `id` is even and `id` otherwise. `flag` is `FALSE` when `id % 3 = 0` and `TRUE` otherwise. Insert time is not included.

Each query runs six times. Cold is the first sample. Warm is the median of the next five. The harness adds every returned integer into a checksum, counts the rows, and passes both to `std::hint::black_box`. `returned` matched `groups` on every sample.

`bytes` is an estimate of the grouping state, not process RSS. A hash group stores a key vector (`size_of::<Vec<Value>>() + key_cells * size_of::<Value>()`), an accumulator vector (`size_of::<Vec<Value>>() + 16` bytes per aggregate), and one map entry (`size_of::<u64>() + size_of::<Vec<usize>>() + size_of::<usize>()`). On this machine one integer key and one aggregate cost 128 bytes. `AccValue` is 16 bytes: one `i64` and a tag that also represents `Sum(None)`. A scalar aggregate has no key vector and no map entry. Its 40 bytes are one accumulator vector. The estimate does not include allocator slack, empty hash slots, the input table, or the rows returned to the caller. An earlier draft of this section omitted the accumulator vector header, so its grouped sizes were 24 bytes per group smaller.

```bash
cargo test --release --offline --test milestone10 profile_aggregation -- --ignored --nocapture
```

| Item | Value |
| --- | --- |
| Machine | Apple M5, 16 GiB RAM (`hw.memsize` 17,179,869,184), `arm64` |
| Compiler | `rustc 1.100.0 (0ef1bc386 2026-11-09)` |
| Build | `cargo test --release --offline --test milestone10 profile_aggregation -- --ignored --nocapture` |
| Algorithm | Filter, then one hash table of groups, then sort and limit. No spill. |

| Shape | Rows | Groups | Bytes | Cold | Warm | Earlier warm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `COUNT(*)` | 1,000 | 1 | 40 | 280 µs | 8 µs | 8 µs |
| few keys | 1,000 | 10 | 1,280 | 46 µs | 40 µs | 37 µs |
| many keys | 1,000 | 1,000 | 128,000 | 294 µs | 254 µs | 203 µs |
| `SUM` with NULLs | 1,000 | 1 | 40 | 14 µs | 9 µs | 8 µs |
| filtered | 1,000 | 10 | 1,280 | 61 µs | 45 µs | 42 µs |
| `COUNT(*)` | 10,000 | 1 | 40 | 30 µs | 26 µs | 26 µs |
| few keys | 10,000 | 10 | 1,280 | 215 µs | 210 µs | 209 µs |
| many keys | 10,000 | 10,000 | 1,280,000 | 1,791 µs | 1,525 µs | 1,438 µs |
| `SUM` with NULLs | 10,000 | 1 | 40 | 42 µs | 33 µs | 30 µs |
| filtered | 10,000 | 10 | 1,280 | 251 µs | 241 µs | 234 µs |
| `COUNT(*)` | 100,000 | 1 | 40 | 246 µs | 204 µs | 189 µs |
| few keys | 100,000 | 10 | 1,280 | 2,015 µs | 1,930 µs | 1,919 µs |
| many keys | 100,000 | 100,000 | 12,800,000 | 16,699 µs | 14,591 µs | 16,067 µs |
| `SUM` with NULLs | 100,000 | 1 | 40 | 304 µs | 267 µs | 242 µs |
| filtered | 100,000 | 10 | 1,280 | 2,313 µs | 2,256 µs | 2,320 µs |

Few keys is `SELECT bucket, COUNT(*) FROM samples GROUP BY bucket`. Many keys is `SELECT id, SUM(amount) FROM samples GROUP BY id`. Filtered is `SELECT bucket, SUM(amount) FROM samples WHERE flag = TRUE GROUP BY bucket`. Even `amount` values are NULL, so the scalar `SUM` adds half of the rows. The earlier warm column is the first release run, taken before this review. The operator is the same. The review build reads one test-only thread-local before hashing a group, so a collision test can put every tuple in one bucket.

From 10,000 to 100,000 rows every shape grows by about 8× to 10×. `COUNT(*)` goes from 26 µs to 204 µs. The 10-group queries go from 210 µs and 241 µs to 1,930 µs and 2,256 µs. The 100,000-group query goes from 1,525 µs to 14,591 µs. Its grouping state grows with the input, from 1,280,000 bytes to 12,800,000 bytes. Against the earlier run, the 100,000-row scalar shapes differ by 15 µs and 25 µs, the 10-group shapes differ by 11 µs and 64 µs, and the 100,000-group shape is 1,476 µs faster. That spread is two runs of the same operator. The 1,000-row samples are too small for a slope.

## Milestone 11 join aggregation

Measured on 14 November 2026 and retaken in the pre-merge review, after a failing aggregate row stopped changing accumulators that earlier aggregates in that row had already updated. Each size builds `users(id INT, name TEXT, bucket INT)` and `orders(user_id INT, amount INT)`. `bucket` is `id % 10`. There are four orders per user. An order whose id is divisible by 3 points at user 0; every other order points at `id % users`. `amount` is `NULL` when the order id is even and the order id otherwise. Every order matches a user, so the match count is the order count. Insert time is not included.

The query is `SELECT u.bucket, COUNT(*), SUM(o.amount) FROM users u JOIN orders o ON u.id = o.user_id GROUP BY u.bucket`, or the same query grouped by `u.id`. The `HAVING` form adds `HAVING COUNT(*) >= users * 4 / 10`. Each query runs six times. Cold is the first sample. Warm is the median of the next five. The harness adds every returned `COUNT(*)` into a checksum and passes the rows to `std::hint::black_box`.

Nested-loop samples are forced through the nested-loop executor on an in-memory database. Hash samples use the planner's hash join on an in-memory database. Index samples open a file, migrate it, create `idx_orders_user` on `orders(user_id)`, and force the index probe. The inner table is four times the outer table, which is below the planner's 64× rule, so the forced index is the only reason those samples probe. The hash join builds the smaller side. Here that is the outer table, so it buffers one pair of `usize` positions per match and then emits pairs in outer-then-inner order. That buffer is 16 bytes per match. It is not included in `bytes`.

`bytes` estimates the grouping state after every pair has been accumulated, before `HAVING` drops groups. A group stores a key vector (`size_of::<Vec<Value>>() + size_of::<Value>()`), an accumulator vector (`size_of::<Vec<AccValue>>() + 32` for `COUNT` and `SUM`), and one map entry (`size_of::<u64>() + size_of::<Vec<usize>>() + size_of::<usize>()`). On this machine that is 144 bytes per group. `AccValue` is 16 bytes. The bucket queries accumulate 10 groups even when `HAVING` returns one of them. `pair_bytes` is the joined rows a materialized aggregate would store and the streaming path does not: one 24-byte vector header plus five 24-byte cells per match. It is not process RSS. The materialized samples collect those rows, then group them. The streaming samples hand each pair to the accumulators.

```bash
cargo test --release --offline --lib profile_join_aggregation -- --ignored --nocapture
```

| Item | Value |
| --- | --- |
| Machine | Apple M5, 16 GiB RAM (`hw.memsize` 17,179,869,184), `arm64` |
| Compiler | `rustc 1.100.0 (0ef1bc386 2026-11-09)` |
| Build | `cargo test --release --offline --lib profile_join_aggregation -- --ignored --nocapture` |
| Algorithm | Join, then one hash table of groups, then `HAVING`. No spill. |

| Algorithm | Mode | Users | Orders | Matches | Key | Returned | Groups | Bytes | Pair bytes | Cold | Warm |
| --- | --- | ---: | ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Nested loop | stream | 200 | 800 | 800 | bucket | 10 | 10 | 1,440 | 115,200 | 1,679 µs | 1,361 µs |
| Hash | stream | 200 | 800 | 800 | bucket | 10 | 10 | 1,440 | 115,200 | 143 µs | 117 µs |
| Nested loop | stream | 200 | 800 | 800 | id | 200 | 200 | 28,800 | 115,200 | 1,236 µs | 1,196 µs |
| Hash | stream | 200 | 800 | 800 | id | 200 | 200 | 28,800 | 115,200 | 179 µs | 140 µs |
| Nested loop | stream | 200 | 800 | 800 | bucket | 1 | 10 | 1,440 | 115,200 | 1,121 µs | 1,062 µs |
| Hash | stream | 200 | 800 | 800 | bucket | 1 | 10 | 1,440 | 115,200 | 109 µs | 99 µs |
| Index | stream | 200 | 800 | 800 | bucket | 10 | 10 | 1,440 | 115,200 | 553 µs | 289 µs |
| Index | stream | 200 | 800 | 800 | id | 200 | 200 | 28,800 | 115,200 | 318 µs | 290 µs |
| Index | stream | 200 | 800 | 800 | bucket | 1 | 10 | 1,440 | 115,200 | 261 µs | 254 µs |
| Nested loop | stream | 1,000 | 4,000 | 4,000 | bucket | 10 | 10 | 1,440 | 576,000 | 23,401 µs | 22,797 µs |
| Hash | stream | 1,000 | 4,000 | 4,000 | bucket | 10 | 10 | 1,440 | 576,000 | 408 µs | 399 µs |
| Nested loop | stream | 1,000 | 4,000 | 4,000 | id | 1,000 | 1,000 | 144,000 | 576,000 | 23,063 µs | 23,007 µs |
| Hash | stream | 1,000 | 4,000 | 4,000 | id | 1,000 | 1,000 | 144,000 | 576,000 | 527 µs | 506 µs |
| Nested loop | stream | 1,000 | 4,000 | 4,000 | bucket | 1 | 10 | 1,440 | 576,000 | 22,886 µs | 22,877 µs |
| Hash | stream | 1,000 | 4,000 | 4,000 | bucket | 1 | 10 | 1,440 | 576,000 | 398 µs | 412 µs |
| Index | stream | 1,000 | 4,000 | 4,000 | bucket | 10 | 10 | 1,440 | 576,000 | 2,355 µs | 1,349 µs |
| Index | stream | 1,000 | 4,000 | 4,000 | id | 1,000 | 1,000 | 144,000 | 576,000 | 1,431 µs | 1,428 µs |
| Index | stream | 1,000 | 4,000 | 4,000 | bucket | 1 | 10 | 1,440 | 576,000 | 1,189 µs | 1,113 µs |
| Nested loop | materialized | 1,000 | 4,000 | 4,000 | bucket | 10 | 10 | 1,440 | 576,000 | 23,799 µs | 23,190 µs |
| Hash | materialized | 1,000 | 4,000 | 4,000 | bucket | 10 | 10 | 1,440 | 576,000 | 597 µs | 600 µs |
| Nested loop | materialized | 1,000 | 4,000 | 4,000 | id | 1,000 | 1,000 | 144,000 | 576,000 | 23,126 µs | 23,804 µs |
| Hash | materialized | 1,000 | 4,000 | 4,000 | id | 1,000 | 1,000 | 144,000 | 576,000 | 692 µs | 667 µs |
| Nested loop | stream | 4,000 | 16,000 | 16,000 | bucket | 10 | 10 | 1,440 | 2,304,000 | 365,024 µs | 362,340 µs |
| Hash | stream | 4,000 | 16,000 | 16,000 | bucket | 10 | 10 | 1,440 | 2,304,000 | 1,589 µs | 1,575 µs |
| Nested loop | stream | 4,000 | 16,000 | 16,000 | id | 4,000 | 4,000 | 576,000 | 2,304,000 | 362,432 µs | 364,137 µs |
| Hash | stream | 4,000 | 16,000 | 16,000 | id | 4,000 | 4,000 | 576,000 | 2,304,000 | 2,137 µs | 2,028 µs |
| Nested loop | stream | 4,000 | 16,000 | 16,000 | bucket | 1 | 10 | 1,440 | 2,304,000 | 363,090 µs | 370,212 µs |
| Hash | stream | 4,000 | 16,000 | 16,000 | bucket | 1 | 10 | 1,440 | 2,304,000 | 1,647 µs | 1,583 µs |
| Index | stream | 4,000 | 16,000 | 16,000 | bucket | 10 | 10 | 1,440 | 2,304,000 | 6,830 µs | 4,269 µs |
| Index | stream | 4,000 | 16,000 | 16,000 | id | 4,000 | 4,000 | 576,000 | 2,304,000 | 4,863 µs | 4,867 µs |
| Index | stream | 4,000 | 16,000 | 16,000 | bucket | 1 | 10 | 1,440 | 2,304,000 | 4,355 µs | 4,287 µs |
| Nested loop | materialized | 4,000 | 16,000 | 16,000 | bucket | 10 | 10 | 1,440 | 2,304,000 | 372,850 µs | 373,546 µs |
| Hash | materialized | 4,000 | 16,000 | 16,000 | bucket | 10 | 10 | 1,440 | 2,304,000 | 2,327 µs | 2,217 µs |
| Nested loop | materialized | 4,000 | 16,000 | 16,000 | id | 4,000 | 4,000 | 576,000 | 2,304,000 | 371,215 µs | 374,993 µs |
| Hash | materialized | 4,000 | 16,000 | 16,000 | id | 4,000 | 4,000 | 576,000 | 2,304,000 | 2,726 µs | 2,719 µs |

Rows whose `Returned` column is 1 are the `HAVING` samples. The threshold keeps the one bucket that received the extra orders. Its `COUNT(*)` checksum is 320, 1,600, and 6,400 at 200, 1,000, and 4,000 users. The other bucket samples return all 10 groups. Grouping by `id` returns one group per user. Checksums match across the three join algorithms and both execution modes.

At 4,000 users the streaming hash join takes 1,575 µs for 10 groups and 2,028 µs for 4,000 groups. The nested loop takes 362,340 µs and 364,137 µs. Both of those paths stream, so that gap is the join algorithm. The index probe takes 4,269 µs and 4,867 µs, also streaming. Storing the joined rows before grouping adds 642 µs on the 10-group hash path (2,217 µs) and 691 µs on the 4,000-group hash path (2,719 µs). The nested-loop materialized times are 373,546 µs and 374,993 µs. The stored pairs would be 2,304,000 bytes. The grouping state is 1,440 bytes for 10 groups and 576,000 bytes for 4,000 groups. `HAVING` warm times are 1,583 µs for the hash join and 370,212 µs for the nested loop. The filter drops nine groups after they have been accumulated, so the 10-group estimate still applies. The outer-build hash path also keeps 256,000 bytes of match positions at this size. That buffer is separate from `bytes` and from `pair_bytes`.

## Milestone 12 AVG, MIN, MAX

One release run on an in-memory database, 15 November 2026. The comparison fast path is the `i128` product. These queries do not overflow it.

```text
cargo test --release --offline --lib profile_milestone12 -- --ignored --nocapture
```

`milestone12 cpu=Apple M5 mem_bytes=17179869184 rustc=rustc 1.100.0 (0ef1bc386 2026-11-09) acc_bytes=48 value_bytes=32`

`staff` has `id`, `name`, `bucket = id % 10`, `salary = id`, and `active`. `users` has the same ids and buckets. `orders` has four rows per user; even order ids store `NULL` and odd ids store the order id. The timer starts after the inserts. Each shape runs six times. Cold is the first sample. Warm is the median of the other five. A scalar `bytes` value is one accumulator vector. A grouped `bytes` value is the key vector, the accumulator vector, and one hash-map entry per accumulated group, including groups that `HAVING` later drops. Neither figure is process RSS.

`SUM(salary)` of `0 .. rows-1` is `(rows-1)*rows/2`. The printed checksums match that integer: 499,500, 49,995,000, and 4,999,950,000. `AVG` of the same column is `(rows-1)/2`. The checksum adds the reduced numerator to the denominator, which is 1,001, 10,001, and 100,001. `sum_avg` adds those two checksums.

| Shape | Rows | Returned | Groups | Aggs | Bytes | Checksum | Cold | Warm |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `SUM` | 1,000 | 1 | 1 | 1 | 72 | 499,500 | 240 µs | 40 µs |
| `AVG` | 1,000 | 1 | 1 | 1 | 72 | 1,001 | 41 µs | 39 µs |
| `SUM` and `AVG` | 1,000 | 1 | 1 | 2 | 120 | 500,501 | 48 µs | 46 µs |
| 10 groups, four aggregates | 1,000 | 10 | 10 | 4 | 3,120 | 15,076 | 183 µs | 94 µs |
| one group per row | 1,000 | 1,000 | 1,000 | 1 | 168,000 | 1,000,000 | 257 µs | 225 µs |
| `HAVING AVG > rows/2` | 1,000 | 4 | 10 | 1 | 1,680 | 2,044 | 102 µs | 71 µs |
| hash join, 10 groups | 1,000 | 10 | 10 | 3 | 2,640 | 30,050 | 674 µs | 546 µs |
| `SUM` | 10,000 | 1 | 1 | 1 | 72 | 49,995,000 | 267 µs | 228 µs |
| `AVG` | 10,000 | 1 | 1 | 1 | 72 | 10,001 | 252 µs | 221 µs |
| `SUM` and `AVG` | 10,000 | 1 | 1 | 2 | 120 | 50,005,001 | 277 µs | 259 µs |
| 10 groups, four aggregates | 10,000 | 10 | 10 | 4 | 3,120 | 150,084 | 529 µs | 513 µs |
| one group per row | 10,000 | 10,000 | 10,000 | 1 | 1,680,000 | 100,000,000 | 1,771 µs | 1,548 µs |
| `HAVING AVG > rows/2` | 10,000 | 4 | 10 | 1 | 1,680 | 20,044 | 469 µs | 461 µs |
| hash join, 10 groups | 10,000 | 10 | 10 | 3 | 2,640 | 300,050 | 4,156 µs | 4,087 µs |
| `SUM` | 100,000 | 1 | 1 | 1 | 72 | 4,999,950,000 | 3,396 µs | 2,513 µs |
| `AVG` | 100,000 | 1 | 1 | 1 | 72 | 100,001 | 2,351 µs | 2,506 µs |
| `SUM` and `AVG` | 100,000 | 1 | 1 | 2 | 120 | 5,000,050,001 | 2,655 µs | 2,725 µs |
| 10 groups, four aggregates | 100,000 | 10 | 10 | 4 | 3,120 | 1,500,092 | 5,432 µs | 5,060 µs |
| one group per row | 100,000 | 100,000 | 100,000 | 1 | 16,800,000 | 10,000,000,000 | 18,391 µs | 16,969 µs |
| `HAVING AVG > rows/2` | 100,000 | 4 | 10 | 1 | 1,680 | 200,044 | 4,549 µs | 4,494 µs |
| hash join, 10 groups | 100,000 | 10 | 10 | 3 | 2,640 | 3,000,050 | 48,172 µs | 46,507 µs |

At 100,000 rows the scalar `SUM` warm time is 2,513 µs and the scalar `AVG` warm time is 2,506 µs. Running both in one statement is 2,725 µs. The `i128` sum does not show up as its own cost beside the scan on this run. These averages fit in the `i128` cross product, so the 256-bit comparison path is not on this timer. The 1,000-row `SUM` cold sample is 240 µs because it is the first query after the load; its warm time is 40 µs, next to `AVG` at 39 µs. Ten groups with `AVG`, `MIN`, `MAX`, and `MIN` of text take 5,060 µs warm at 100,000 rows. One group per row takes 16,969 µs and the estimate is 16,800,000 bytes. `HAVING` returns 4 of the 10 groups and the byte estimate still counts all 10.

The join builds 4 rows in `orders` per user and keeps 10 groups. Warm time is 546 µs, 4,087 µs, and 46,507 µs at 1,000, 10,000, and 100,000 users. Milestone 11's streaming hash of `COUNT` and `SUM` at 4,000 users and 16,000 matches was 1,575 µs warm. That statement, the row counts, and the aggregates are different, so the two tables are not a before-and-after for `AVG`.

`AccValue` is 48 bytes and `Value` is 32 bytes. Milestone 10's published byte column assumed a 16-byte accumulator. A new run of that profile would print a larger `bytes` number for the same groups. The Milestone 10 table was not remeasured.

## Limitations

- One machine and one load per size in each session. The five scan, update, and insert samples are repeats on that same file, so they share cache and allocator state.
- The five later inserts grow the table by five rows. They are not five rebuilds of an identical `N`-row file.
- The load mean mixes the early inserts with the later ones.
- Times include `fsync`. They are wall times for a durable statement, not CPU time. They are not a power-loss measurement.
- The temporary directory is on the local system volume. The disk model was not identified separately from the Apple M5.
- The Milestone 3 table and the Milestone 4 table were collected in different sessions. Comparing them describes the two runs. It is not a controlled before-and-after on one idle machine.
- The example checks that each statement touches the expected number of rows, so a wrong result fails the run instead of reporting a time.
- The Milestone 5 disk times are one sample each. The difference between a plain statement and an indexed statement is smaller than the spread of `fsync`, so it is not a stable overhead measurement.
- The standalone tree times use an in-memory page map. They do not include the pager, the redo log, or `fsync`.
- The Milestone 6 tables are one release run each. The warm time is the median of nine repeats on one open file. The cold time is one sample after clearing the pager cache. A sequential `SELECT` does not read heap pages, because open has already loaded the heap into memory. The later `all` plan still reads the index endpoints on the cold sample before scanning memory.
- The Milestone 7 rows are two release runs on one in-memory database, taken immediately before and after the scan stopped copying both inputs. The warm time is the median of five repeats. The cold time is the first sample. The copied-byte column counts the row vectors that the scan clones. It is not process RSS. The join does not read an index, so the pair count is `N × M` for every shape. The 4,000-row times differ by a few percent between the runs; that spread is larger than the cost of the removed copy.
- The Milestone 8 rows are one release run on a file database, retaken after the sibling-link check. The nested-loop samples run before the index exists. The index samples run after `CREATE INDEX`, with the tree in the pager cache after the cold sample. The warm time is the median of five repeats. The cold time is the first sample. Both paths are checked against the same checksum. On this run the index is faster at every measured point. An earlier run on the same machine measured the 100-row identity join slower on the index path (125 µs against 99 µs).
- The Milestone 9 rows are one release run on a file database, retaken after key groups replaced the bare fingerprint. Nested-loop samples are forced through the nested-loop executor. Hash samples run before the index exists. Index samples force the index path after `CREATE INDEX`. The warm time is the median of five repeats. The cold time is the first sample. `hash_bytes` counts positions, key-group headers, and map entries. It is not process RSS. The planner hashes unless the inner table is more than 64 times the outer table.
- The Milestone 10 table is a second release run on an in-memory database. The warm time is the median of five repeats. The cold time is the first sample. `bytes` counts the key vector, the accumulator vector, and one hash-map entry per group. It is not process RSS. A scalar aggregate has no hash map. The input table and the returned rows are not included. The earlier warm column is the first run of the same operator. The 100,000-group sample moved by 1,476 µs between those runs.
- The Milestone 11 table is the pre-merge review run. Nested-loop and hash samples are in memory. Index samples are on a file after `CREATE INDEX`, with the probe forced because the inner table is only four times the outer table. The warm time is the median of five repeats. The cold time is the first sample. `bytes` is the grouping state before `HAVING`. `pair_bytes` is the joined rows the streaming path does not store. The hash path still stores 16 bytes of match positions per pair when it builds the outer table. None of those figures are process RSS.
- The Milestone 12 table is one release run on an in-memory database. The warm time is the median of five repeats. The cold time is the first sample. Scalar `bytes` is the accumulator vector. Grouped `bytes` also counts key cells and one hash-map entry per accumulated group. `HAVING` still charges the groups it drops. The join is the in-memory hash join. None of those figures are process RSS. The Milestone 10 byte formula in code now uses the 48-byte accumulator; the published Milestone 10 table still shows the earlier 16-byte estimate.
- The Milestone 13 table is the pre-merge review run on an in-memory database. The warm time is the median of five repeats. The cold time is the first sample. `acc_bytes` is the numeric accumulator state. `set_bytes` counts, per group, the `seen` vector header and the `Option` that owns the map, then one hash, one bucket header, and one `Value` per stored cell, plus the inserted text lengths. `Option<DistinctSet>` is 48 bytes, the same as the map. It does not include hash-table control bytes, spare capacity, or process RSS. A plain aggregate has `set_bytes` 0. Low-cardinality `SUM DISTINCT` and `AVG DISTINCT` are not slower than the plain forms on this run because they stop adding after 17 values.
- The Milestone 14 table is the pre-merge review run. Plain shapes are in memory and examine every stored row. The sequential range and the indexed range are the same migrated file and the same rows, measured before and after `CREATE INDEX`. The index examines the 30 keys in `id >= 10 AND id < 40`. The warm time is the median of five repeats. The cold time is the first sample. `bytes` counts one projected row header and one `Value` per output column, plus text lengths. `SELECT DISTINCT` also counts one hash and one bucket slot per unique row. `ORDER BY` / `LIMIT` still charges every unique label, not the three returned rows. It is not process RSS. An earlier run of the same operator on this machine recorded warm `DISTINCT id` at 15,667 µs; this run is 13,725 µs. That spread is run-to-run variation.

## Milestone 13 HAVING aliases and DISTINCT

Release profile `profile_milestone13`, pre-merge review, 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `AccValue` is 48 bytes, `Value` is 32 bytes, `DistinctSet` is 48 bytes, and `Option<DistinctSet>` is also 48 bytes. The per-group `seen` vector header is 24 bytes. Each size is one in-memory load. The warm time is the median of the next five samples. The cold time is the first sample. Checksums are the printed wrapping sums, and a wrong result fails the run.

`items` has `id`, a one-character `label` (`a` through `h`), a unique `tag` (`n` plus the id), `bucket = id % 10`, and `amount = id % 17` except when `id` is divisible by 11, where `amount` is NULL. `users` has one row per id. `orders` has four rows per user. Even order ids store NULL. Odd order ids store `id % 17`. The join keeps 10 groups. Its distinct count is the sum of the per-group set sizes, 85 at every measured size.

| Shape | Rows | Returned | Groups | Distinct | Text bytes | Acc bytes | Set bytes | Checksum | Cold | Warm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `COUNT(*)` | 1,000 | 1 | 1 | 0 | 0 | 72 | 0 | 1,000 | 378 µs | 37 µs |
| `COUNT(DISTINCT bucket)` | 1,000 | 1 | 1 | 10 | 0 | 72 | 712 | 10 | 63 µs | 38 µs |
| `COUNT(DISTINCT id)` | 1,000 | 1 | 1 | 1,000 | 0 | 72 | 64,072 | 1,000 | 176 µs | 162 µs |
| `COUNT(DISTINCT label)` | 1,000 | 1 | 1 | 8 | 8 | 72 | 592 | 8 | 40 µs | 37 µs |
| `COUNT(DISTINCT tag)` | 1,000 | 1 | 1 | 1,000 | 3,890 | 72 | 67,962 | 1,000 | 187 µs | 184 µs |
| `SUM(amount)` | 1,000 | 1 | 1 | 0 | 0 | 72 | 0 | 7,253 | 40 µs | 37 µs |
| `SUM(DISTINCT amount)` | 1,000 | 1 | 1 | 17 | 0 | 72 | 1,160 | 136 | 36 µs | 35 µs |
| `AVG(amount)` | 1,000 | 1 | 1 | 0 | 0 | 72 | 0 | 8,162 | 37 µs | 36 µs |
| `AVG(DISTINCT amount)` | 1,000 | 1 | 1 | 17 | 0 | 72 | 1,160 | 9 | 36 µs | 34 µs |
| `HAVING` alias | 1,000 | 10 | 10 | 1,000 | 0 | 1,680 | 64,720 | 1,045 | 257 µs | 182 µs |
| join `COUNT(DISTINCT amount)` | 1,000 | 10 | 10 | 85 | 0 | 1,680 | 6,160 | 130 | 617 µs | 535 µs |
| `COUNT(*)` | 10,000 | 1 | 1 | 0 | 0 | 72 | 0 | 10,000 | 245 µs | 218 µs |
| `COUNT(DISTINCT bucket)` | 10,000 | 1 | 1 | 10 | 0 | 72 | 712 | 10 | 311 µs | 217 µs |
| `COUNT(DISTINCT id)` | 10,000 | 1 | 1 | 10,000 | 0 | 72 | 640,072 | 10,000 | 1,190 µs | 1,121 µs |
| `COUNT(DISTINCT label)` | 10,000 | 1 | 1 | 8 | 8 | 72 | 592 | 8 | 242 µs | 218 µs |
| `COUNT(DISTINCT tag)` | 10,000 | 1 | 1 | 10,000 | 48,890 | 72 | 688,962 | 10,000 | 1,292 µs | 1,291 µs |
| `SUM(amount)` | 10,000 | 1 | 1 | 0 | 0 | 72 | 0 | 72,693 | 240 µs | 223 µs |
| `SUM(DISTINCT amount)` | 10,000 | 1 | 1 | 17 | 0 | 72 | 1,160 | 136 | 207 µs | 201 µs |
| `AVG(amount)` | 10,000 | 1 | 1 | 0 | 0 | 72 | 0 | 9,087 | 332 µs | 280 µs |
| `AVG(DISTINCT amount)` | 10,000 | 1 | 1 | 17 | 0 | 72 | 1,160 | 9 | 207 µs | 201 µs |
| `HAVING` alias | 10,000 | 10 | 10 | 10,000 | 0 | 1,680 | 640,720 | 10,045 | 1,585 µs | 1,525 µs |
| join `COUNT(DISTINCT amount)` | 10,000 | 10 | 10 | 85 | 0 | 1,680 | 6,160 | 130 | 4,107 µs | 4,008 µs |
| `COUNT(*)` | 100,000 | 1 | 1 | 0 | 0 | 72 | 0 | 100,000 | 2,669 µs | 2,842 µs |
| `COUNT(DISTINCT bucket)` | 100,000 | 1 | 1 | 10 | 0 | 72 | 712 | 10 | 3,218 µs | 2,330 µs |
| `COUNT(DISTINCT id)` | 100,000 | 1 | 1 | 100,000 | 0 | 72 | 6,400,072 | 100,000 | 14,500 µs | 13,642 µs |
| `COUNT(DISTINCT label)` | 100,000 | 1 | 1 | 8 | 8 | 72 | 592 | 8 | 3,205 µs | 2,431 µs |
| `COUNT(DISTINCT tag)` | 100,000 | 1 | 1 | 100,000 | 588,890 | 72 | 6,988,962 | 100,000 | 17,443 µs | 16,443 µs |
| `SUM(amount)` | 100,000 | 1 | 1 | 0 | 0 | 72 | 0 | 727,233 | 3,544 µs | 2,575 µs |
| `SUM(DISTINCT amount)` | 100,000 | 1 | 1 | 17 | 0 | 72 | 1,160 | 136 | 2,344 µs | 2,203 µs |
| `AVG(amount)` | 100,000 | 1 | 1 | 0 | 0 | 72 | 0 | 20,978 | 2,460 µs | 2,507 µs |
| `AVG(DISTINCT amount)` | 100,000 | 1 | 1 | 17 | 0 | 72 | 1,160 | 9 | 2,141 µs | 2,180 µs |
| `HAVING` alias | 100,000 | 10 | 10 | 100,000 | 0 | 1,680 | 6,400,720 | 100,045 | 15,883 µs | 15,711 µs |
| join `COUNT(DISTINCT amount)` | 100,000 | 10 | 10 | 85 | 0 | 1,680 | 6,160 | 130 | 48,624 µs | 44,821 µs |

At 100,000 rows, warm `COUNT(*)` is 2,842 µs. Warm `COUNT(DISTINCT bucket)` over 10 values is 2,330 µs. Warm `COUNT(DISTINCT id)` over 100,000 values is 13,642 µs, and the set estimate is 6,400,072 bytes. Warm `COUNT(DISTINCT label)` over 8 one-byte strings is 2,431 µs. Warm `COUNT(DISTINCT tag)` over 100,000 strings, 588,890 inserted text bytes, is 16,443 µs and the set estimate is 6,988,962 bytes. Warm `SUM(amount)` is 2,575 µs and warm `SUM(DISTINCT amount)` over 17 values is 2,203 µs. Warm `AVG(amount)` is 2,507 µs and warm `AVG(DISTINCT amount)` is 2,180 µs. The `HAVING total > rows/20` alias query keeps all 10 groups, each holding its share of the 100,000 ids, in 15,711 µs warm. The hash join of 100,000 users and 400,000 orders, 10 groups and 85 distinct memberships, is 44,821 µs warm. The distinct set on that join is 6,160 bytes. The earlier table on this machine recorded 13,982 µs for `COUNT(DISTINCT id)` and 63,413 µs for the join. This run's distinct shape is 13,642 µs. The join sample is 44,821 µs here, and plain `COUNT(*)` is 2,842 µs against 2,271 µs earlier. Those two moved by more than the distinct-set change, in opposite directions, so that spread is run-to-run variation. The Milestone 12 join time is a different statement and is not a before-and-after for this one. `set_bytes` is 24 bytes per group higher than that earlier table because this run counts the `seen` vector header.

## Milestone 14 SELECT DISTINCT

Release profile `profile_milestone14`, 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes and a row vector header is 24 bytes. A distinct map entry is 40 bytes: one `u64`, one bucket header, and one position. Each size is one in-memory load. The warm time is the median of the next five samples. The cold time is the first sample. Checksums are the printed wrapping sums of the returned cells, and a wrong result fails the run.

`items` has `id`, a one-character `label` (`a` through `h`), a unique `tag` of 24 spaces plus the id, `bucket = id % 10`, and `flag` true on even ids. Plain and `DISTINCT` forms read that same in-memory table and examine every stored row. The pair shape is `bucket, label` and has 40 unique pairs. `WHERE flag = TRUE` keeps buckets 0, 2, 4, 6, and 8. `ORDER BY label LIMIT 3` returns `a`, `b`, and `c` after the set has stored all 8 labels. The range is `id >= 10 AND id < 40` on one migrated file. `EXPLAIN` reports `SeqScan` before `CREATE INDEX idx_items_id` and `IndexScan` after it. Both return the same 10 buckets. The sequential scan examines every stored row. The index scan examines 30 keys. `COUNT(*)` for that predicate is 30.

| Shape | Rows | Examined | Returned | Unique | Width | Text bytes | Bytes | Checksum | Cold | Warm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| plain `bucket` | 1,000 | 1,000 | 1,000 | 1,000 | 1 | 0 | 56,000 | 4,500 | 249 µs | 21 µs |
| `DISTINCT bucket` | 1,000 | 1,000 | 10 | 10 | 1 | 0 | 960 | 45 | 56 µs | 51 µs |
| plain `id` | 1,000 | 1,000 | 1,000 | 1,000 | 1 | 0 | 56,000 | 499,500 | 21 µs | 19 µs |
| `DISTINCT id` | 1,000 | 1,000 | 1,000 | 1,000 | 1 | 0 | 96,000 | 499,500 | 192 µs | 208 µs |
| plain pair | 1,000 | 1,000 | 1,000 | 1,000 | 2 | 1,000 | 89,000 | 5,500 | 45 µs | 31 µs |
| `DISTINCT` pair | 1,000 | 1,000 | 40 | 40 | 2 | 40 | 5,160 | 220 | 79 µs | 77 µs |
| plain `tag` | 1,000 | 1,000 | 1,000 | 1,000 | 1 | 26,890 | 82,890 | 26,890 | 32 µs | 30 µs |
| `DISTINCT tag` | 1,000 | 1,000 | 1,000 | 1,000 | 1 | 26,890 | 122,890 | 26,890 | 201 µs | 195 µs |
| `DISTINCT` where | 1,000 | 1,000 | 5 | 5 | 1 | 0 | 480 | 20 | 66 µs | 36 µs |
| `DISTINCT` order limit | 1,000 | 1,000 | 3 | 8 | 1 | 8 | 776 | 3 | 102 µs | 66 µs |
| file seq range | 1,000 | 1,000 | 10 | 10 | 1 | 0 | 960 | 45 | 39 µs | 37 µs |
| file index range | 1,000 | 30 | 10 | 10 | 1 | 0 | 960 | 45 | 18 µs | 16 µs |
| plain `bucket` | 10,000 | 10,000 | 10,000 | 10,000 | 1 | 0 | 560,000 | 45,000 | 212 µs | 129 µs |
| `DISTINCT bucket` | 10,000 | 10,000 | 10 | 10 | 1 | 0 | 960 | 45 | 365 µs | 362 µs |
| plain `id` | 10,000 | 10,000 | 10,000 | 10,000 | 1 | 0 | 560,000 | 49,995,000 | 128 µs | 124 µs |
| `DISTINCT id` | 10,000 | 10,000 | 10,000 | 10,000 | 1 | 0 | 960,000 | 49,995,000 | 1,496 µs | 1,429 µs |
| plain pair | 10,000 | 10,000 | 10,000 | 10,000 | 2 | 10,000 | 890,000 | 55,000 | 285 µs | 228 µs |
| `DISTINCT` pair | 10,000 | 10,000 | 40 | 40 | 2 | 40 | 5,160 | 220 | 528 µs | 513 µs |
| plain `tag` | 10,000 | 10,000 | 10,000 | 10,000 | 1 | 278,890 | 838,890 | 278,890 | 228 µs | 208 µs |
| `DISTINCT tag` | 10,000 | 10,000 | 10,000 | 10,000 | 1 | 278,890 | 1,238,890 | 278,890 | 1,468 µs | 1,440 µs |
| `DISTINCT` where | 10,000 | 10,000 | 5 | 5 | 1 | 0 | 480 | 20 | 254 µs | 234 µs |
| `DISTINCT` order limit | 10,000 | 10,000 | 3 | 8 | 1 | 8 | 776 | 3 | 462 µs | 449 µs |
| file seq range | 10,000 | 10,000 | 10 | 10 | 1 | 0 | 960 | 45 | 205 µs | 198 µs |
| file index range | 10,000 | 30 | 10 | 10 | 1 | 0 | 960 | 45 | 13 µs | 11 µs |
| plain `bucket` | 100,000 | 100,000 | 100,000 | 100,000 | 1 | 0 | 5,600,000 | 450,000 | 2,192 µs | 1,219 µs |
| `DISTINCT bucket` | 100,000 | 100,000 | 10 | 10 | 1 | 0 | 960 | 45 | 3,283 µs | 3,295 µs |
| plain `id` | 100,000 | 100,000 | 100,000 | 100,000 | 1 | 0 | 5,600,000 | 4,999,950,000 | 1,356 µs | 1,201 µs |
| `DISTINCT id` | 100,000 | 100,000 | 100,000 | 100,000 | 1 | 0 | 9,600,000 | 4,999,950,000 | 14,365 µs | 13,725 µs |
| plain pair | 100,000 | 100,000 | 100,000 | 100,000 | 2 | 100,000 | 8,900,000 | 550,000 | 2,420 µs | 2,172 µs |
| `DISTINCT` pair | 100,000 | 100,000 | 40 | 40 | 2 | 40 | 5,160 | 220 | 5,078 µs | 5,097 µs |
| plain `tag` | 100,000 | 100,000 | 100,000 | 100,000 | 1 | 2,888,890 | 8,488,890 | 2,888,890 | 2,422 µs | 2,278 µs |
| `DISTINCT tag` | 100,000 | 100,000 | 100,000 | 100,000 | 1 | 2,888,890 | 12,488,890 | 2,888,890 | 15,341 µs | 15,142 µs |
| `DISTINCT` where | 100,000 | 100,000 | 5 | 5 | 1 | 0 | 480 | 20 | 2,437 µs | 2,306 µs |
| `DISTINCT` order limit | 100,000 | 100,000 | 3 | 8 | 1 | 8 | 776 | 3 | 4,644 µs | 4,533 µs |
| file seq range | 100,000 | 100,000 | 10 | 10 | 1 | 0 | 960 | 45 | 2,020 µs | 1,849 µs |
| file index range | 100,000 | 30 | 10 | 10 | 1 | 0 | 960 | 45 | 12 µs | 11 µs |

At 100,000 rows, warm plain `bucket` is 1,219 µs and warm `DISTINCT bucket` over 10 values is 3,295 µs. Warm plain `id` is 1,201 µs and warm `DISTINCT id` over 100,000 values is 13,725 µs, with a 9,600,000-byte estimate. Warm plain `tag` is 2,278 µs and warm `DISTINCT tag` is 15,142 µs. The hash table is the extra cost: a plain scan only copies the projection. Low-cardinality `DISTINCT` still hashes every input row, so it is slower than the plain scan on this run. `WHERE`, `ORDER BY`, and `LIMIT` do not remove that scan. On the same file, the sequential range examines 100,000 rows and is 1,849 µs warm. After `CREATE INDEX` the same statement examines 30 keys and is 11 µs warm. Both return the same 10 buckets. `SELECT DISTINCT` does not add a skip scan.

## Milestone 16 SELECT DISTINCT JOIN

Release profile `profile_milestone16`, 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes and a row vector header is 24 bytes. A hash-join position pair is 16 bytes. The warm time is the median of the next five samples. The cold time is the first sample. A wrong row count fails the run. Checksums are the printed wrapping sums of the returned cells.

Each size is a keyed join, `users.id = orders.user_id`, not a Cartesian product. A 10,000 by 10,000 nested loop was not run. On the equal input every order matches one user, `amount` is NULL on even ids and `id % 5` on odd ids, `name` is one of `a` through `h`, and `tag` is the id printed in 64 characters. The duplicate input uses the same row counts and sets `user_id = id % 10`, so ten users own every order. The skewed input has `max(n / 100, 1)` users and `n` orders.

Equal sizes build the inner table, so the hash position buffer is empty. The planner selects `HashJoin` for those equalities. `NestedLoopJoin` and `IndexNestedLoopJoin` on the equal input are forced, so those rows compare the operators rather than the planner. The skewed index is the planner's choice: the inner table is more than 64 times the outer table and `orders.user_id` is indexed. The skewed hash row is the same data with no index. It builds the outer table and keeps one position pair per match. Nested loop and index nested loop do not keep that pair buffer. `Bytes` is the projected-row estimate for a plain select and the distinct-set estimate for `SELECT DISTINCT`. `ORDER BY` / `LIMIT` still charges all 24 unique pairs, not the five returned rows. Neither figure is process RSS.

| Strategy | Shape | Users | Orders | Matches | Returned | Unique | Bytes | Pair bytes | Cold | Warm |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| HashJoin | plain `name` | 100 | 100 | 100 | 100 | 100 | 5,700 | 0 | 106 µs | 30 µs |
| HashJoin | `DISTINCT name` | 100 | 100 | 100 | 8 | 8 | 776 | 0 | 37 µs | 33 µs |
| HashJoin | plain ids | 100 | 100 | 100 | 100 | 100 | 8,800 | 0 | 28 µs | 27 µs |
| HashJoin | `DISTINCT` ids | 100 | 100 | 100 | 100 | 100 | 12,800 | 0 | 45 µs | 45 µs |
| HashJoin | `DISTINCT amount` | 100 | 100 | 100 | 6 | 6 | 576 | 0 | 30 µs | 28 µs |
| HashJoin | `DISTINCT tag` | 100 | 100 | 100 | 100 | 100 | 16,000 | 0 | 44 µs | 43 µs |
| HashJoin | `DISTINCT` order limit | 100 | 100 | 100 | 5 | 24 | 3,096 | 0 | 66 µs | 40 µs |
| HashJoin | duplicate plain `name` | 100 | 100 | 100 | 100 | 100 | 5,700 | 0 | 24 µs | 22 µs |
| HashJoin | duplicate `DISTINCT name` | 100 | 100 | 100 | 8 | 8 | 776 | 0 | 27 µs | 27 µs |
| HashJoin | skewed `DISTINCT name` | 1 | 100 | 100 | 1 | 1 | 97 | 1,600 | 22 µs | 19 µs |
| NestedLoopJoin | `DISTINCT name` | 100 | 100 | 100 | 8 | 8 | 776 | 0 | 111 µs | 109 µs |
| NestedLoopJoin | `DISTINCT` ids | 100 | 100 | 100 | 100 | 100 | 12,800 | 0 | 123 µs | 122 µs |
| IndexNestedLoopJoin | `DISTINCT name` | 100 | 100 | 100 | 8 | 8 | 776 | 0 | 210 µs | 107 µs |
| IndexNestedLoopJoin | `DISTINCT` ids | 100 | 100 | 100 | 100 | 100 | 12,800 | 0 | 125 µs | 134 µs |
| IndexNestedLoopJoin | skewed `DISTINCT name` | 1 | 100 | 100 | 1 | 1 | 97 | 0 | 87 µs | 26 µs |
| HashJoin | plain `name` | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 | 57,000 | 0 | 256 µs | 210 µs |
| HashJoin | `DISTINCT name` | 1,000 | 1,000 | 1,000 | 8 | 8 | 776 | 0 | 256 µs | 225 µs |
| HashJoin | plain ids | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 | 88,000 | 0 | 238 µs | 186 µs |
| HashJoin | `DISTINCT` ids | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 | 128,000 | 0 | 442 µs | 393 µs |
| HashJoin | `DISTINCT amount` | 1,000 | 1,000 | 1,000 | 6 | 6 | 576 | 0 | 215 µs | 213 µs |
| HashJoin | `DISTINCT tag` | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 | 160,000 | 0 | 383 µs | 371 µs |
| HashJoin | `DISTINCT` order limit | 1,000 | 1,000 | 1,000 | 5 | 24 | 3,096 | 0 | 234 µs | 226 µs |
| HashJoin | duplicate plain `name` | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 | 57,000 | 0 | 127 µs | 118 µs |
| HashJoin | duplicate `DISTINCT name` | 1,000 | 1,000 | 1,000 | 8 | 8 | 776 | 0 | 153 µs | 153 µs |
| HashJoin | skewed `DISTINCT name` | 10 | 1,000 | 1,000 | 8 | 8 | 776 | 16,000 | 141 µs | 123 µs |
| NestedLoopJoin | `DISTINCT name` | 1,000 | 1,000 | 1,000 | 8 | 8 | 776 | 0 | 7,698 µs | 6,911 µs |
| NestedLoopJoin | `DISTINCT` ids | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 | 128,000 | 0 | 6,703 µs | 6,604 µs |
| IndexNestedLoopJoin | `DISTINCT name` | 1,000 | 1,000 | 1,000 | 8 | 8 | 776 | 0 | 1,519 µs | 1,169 µs |
| IndexNestedLoopJoin | `DISTINCT` ids | 1,000 | 1,000 | 1,000 | 1,000 | 1,000 | 128,000 | 0 | 1,250 µs | 1,183 µs |
| IndexNestedLoopJoin | skewed `DISTINCT name` | 10 | 1,000 | 1,000 | 8 | 8 | 776 | 0 | 493 µs | 161 µs |
| HashJoin | plain `name` | 4,000 | 4,000 | 4,000 | 4,000 | 4,000 | 228,000 | 0 | 715 µs | 629 µs |
| HashJoin | `DISTINCT name` | 4,000 | 4,000 | 4,000 | 8 | 8 | 776 | 0 | 769 µs | 718 µs |
| HashJoin | plain ids | 4,000 | 4,000 | 4,000 | 4,000 | 4,000 | 352,000 | 0 | 620 µs | 579 µs |
| HashJoin | `DISTINCT` ids | 4,000 | 4,000 | 4,000 | 4,000 | 4,000 | 512,000 | 0 | 1,284 µs | 1,174 µs |
| HashJoin | `DISTINCT amount` | 4,000 | 4,000 | 4,000 | 6 | 6 | 576 | 0 | 602 µs | 600 µs |
| HashJoin | `DISTINCT tag` | 4,000 | 4,000 | 4,000 | 4,000 | 4,000 | 640,000 | 0 | 1,275 µs | 1,140 µs |
| HashJoin | `DISTINCT` order limit | 4,000 | 4,000 | 4,000 | 5 | 24 | 3,096 | 0 | 671 µs | 661 µs |
| HashJoin | duplicate plain `name` | 4,000 | 4,000 | 4,000 | 4,000 | 4,000 | 228,000 | 0 | 387 µs | 348 µs |
| HashJoin | duplicate `DISTINCT name` | 4,000 | 4,000 | 4,000 | 8 | 8 | 776 | 0 | 547 µs | 457 µs |
| HashJoin | skewed `DISTINCT name` | 40 | 4,000 | 4,000 | 8 | 8 | 776 | 64,000 | 396 µs | 370 µs |
| NestedLoopJoin | `DISTINCT name` | 4,000 | 4,000 | 4,000 | 8 | 8 | 776 | 0 | 102,725 µs | 101,808 µs |
| IndexNestedLoopJoin | `DISTINCT name` | 4,000 | 4,000 | 4,000 | 8 | 8 | 776 | 0 | 4,368 µs | 3,320 µs |
| IndexNestedLoopJoin | `DISTINCT` ids | 4,000 | 4,000 | 4,000 | 4,000 | 4,000 | 512,000 | 0 | 3,589 µs | 3,511 µs |
| IndexNestedLoopJoin | skewed `DISTINCT name` | 40 | 4,000 | 4,000 | 8 | 8 | 776 | 0 | 1,586 µs | 538 µs |
| HashJoin | plain `name` | 10,000 | 10,000 | 10,000 | 10,000 | 10,000 | 570,000 | 0 | 1,406 µs | 1,299 µs |
| HashJoin | `DISTINCT name` | 10,000 | 10,000 | 10,000 | 8 | 8 | 776 | 0 | 1,511 µs | 1,435 µs |
| HashJoin | plain ids | 10,000 | 10,000 | 10,000 | 10,000 | 10,000 | 880,000 | 0 | 1,213 µs | 1,195 µs |
| HashJoin | `DISTINCT` ids | 10,000 | 10,000 | 10,000 | 10,000 | 10,000 | 1,280,000 | 0 | 2,752 µs | 2,598 µs |
| HashJoin | `DISTINCT amount` | 10,000 | 10,000 | 10,000 | 6 | 6 | 576 | 0 | 1,377 µs | 1,402 µs |
| HashJoin | `DISTINCT tag` | 10,000 | 10,000 | 10,000 | 10,000 | 10,000 | 1,600,000 | 0 | 2,640 µs | 2,681 µs |
| HashJoin | `DISTINCT` order limit | 10,000 | 10,000 | 10,000 | 5 | 24 | 3,096 | 0 | 1,550 µs | 1,555 µs |
| HashJoin | duplicate plain `name` | 10,000 | 10,000 | 10,000 | 10,000 | 10,000 | 570,000 | 0 | 870 µs | 852 µs |
| HashJoin | duplicate `DISTINCT name` | 10,000 | 10,000 | 10,000 | 8 | 8 | 776 | 0 | 1,120 µs | 1,088 µs |
| HashJoin | skewed `DISTINCT name` | 100 | 10,000 | 10,000 | 8 | 8 | 776 | 160,000 | 954 µs | 918 µs |
| IndexNestedLoopJoin | `DISTINCT name` | 10,000 | 10,000 | 10,000 | 8 | 8 | 776 | 0 | 10,679 µs | 8,573 µs |
| IndexNestedLoopJoin | `DISTINCT` ids | 10,000 | 10,000 | 10,000 | 10,000 | 10,000 | 1,280,000 | 0 | 9,574 µs | 9,535 µs |
| IndexNestedLoopJoin | skewed `DISTINCT name` | 100 | 10,000 | 10,000 | 8 | 8 | 776 | 0 | 3,126 µs | 1,063 µs |

At 10,000 by 10,000, warm hash plain `name` is 1,299 µs and warm `DISTINCT name` over 8 values is 1,435 µs. The distinct set is 776 bytes. Warm hash plain ids is 1,195 µs and warm `DISTINCT` ids over 10,000 pairs is 2,598 µs, with a 1,280,000-byte estimate. Warm `DISTINCT tag` over 10,000 strings, 640,000 text bytes, is 2,681 µs and the estimate is 1,600,000 bytes. Warm `DISTINCT amount` over 6 values, half of them NULL, is 1,402 µs. Warm `ORDER BY name, amount LIMIT 5` is 1,555 µs and still stores 24 pairs. The duplicate-key hash, ten distinct `user_id` values, is 852 µs warm for the plain name list and 1,088 µs warm for `DISTINCT name`. Forced nested loop of the 4,000 by 4,000 name query is 101,808 µs warm against 718 µs for the hash join of the same statement. Forced index nested loop of the 10,000 by 10,000 id query is 9,535 µs warm against 2,598 µs for hash. The planner still uses hash for that equal input. On the skewed 100 by 10,000 input the hash join is 918 µs warm and holds a 160,000-byte position buffer. The index probe the planner selects there is 1,063 µs warm and does not hold that buffer.

## Milestone 18 LEFT JOIN

Release profile `profile_milestone18`, re-run 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes and a row vector header is 24 bytes. The warm time is the median of the next five samples. The cold time is the first sample. A wrong row count fails the run. Checksums are the printed wrapping sums of the returned cells.

Every plan is `LeftNestedLoopJoin`. The loop compares each left row with each right row, so the examined count is `users * orders`. It is not an O(N) or O(N log N) join. `LIMIT` does not stop the comparisons. `matched` counts `ON` results that are TRUE. `null-extended` counts left rows with no TRUE `ON` result, before `WHERE`. A 10,000 by 10,000 run was not taken.

`matched` gives every order `user_id = id`, so a user matches only when an order has that same id. `none` sets every `user_id` to -1. `few` points every order at user 0. `duplicates` uses `user_id = id % 10`. `where` is the matched input with `amount > orders / 2`. `order_limit` is the matched input with `ORDER BY amount ASC LIMIT 5`. Bytes estimate the rows held before the result is returned: projected pairs for the unsorted shapes, and the full four-column joined rows for the sort. That estimate is not process RSS.

| Shape | Users | Orders | Examined | Matched | Null-extended | Returned | Bytes | Cold | Warm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| matched | 100 | 100 | 10,000 | 100 | 0 | 100 | 8,800 | 162 µs | 114 µs |
| none | 100 | 100 | 10,000 | 0 | 100 | 100 | 8,800 | 111 µs | 110 µs |
| few | 100 | 100 | 10,000 | 100 | 99 | 199 | 17,512 | 114 µs | 112 µs |
| duplicates | 100 | 100 | 10,000 | 100 | 90 | 190 | 16,720 | 111 µs | 111 µs |
| where | 100 | 100 | 10,000 | 100 | 0 | 49 | 4,312 | 125 µs | 111 µs |
| order limit | 100 | 100 | 10,000 | 100 | 0 | 5 | 15,200 | 139 µs | 112 µs |
| matched | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 88,000 | 8,537 µs | 6,817 µs |
| none | 1,000 | 1,000 | 1,000,000 | 0 | 1,000 | 1,000 | 88,000 | 6,389 µs | 6,490 µs |
| few | 1,000 | 1,000 | 1,000,000 | 1,000 | 999 | 1,999 | 175,912 | 6,525 µs | 6,513 µs |
| duplicates | 1,000 | 1,000 | 1,000,000 | 1,000 | 990 | 1,990 | 175,120 | 6,437 µs | 6,517 µs |
| where | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 499 | 43,912 | 6,417 µs | 6,516 µs |
| order limit | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 5 | 152,000 | 6,406 µs | 6,449 µs |
| matched | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 352,000 | 101,294 µs | 100,684 µs |
| none | 4,000 | 4,000 | 16,000,000 | 0 | 4,000 | 4,000 | 352,000 | 100,705 µs | 100,338 µs |
| few | 4,000 | 4,000 | 16,000,000 | 4,000 | 3,999 | 7,999 | 703,912 | 99,428 µs | 99,781 µs |
| duplicates | 4,000 | 4,000 | 16,000,000 | 4,000 | 3,990 | 7,990 | 703,120 | 101,003 µs | 100,507 µs |
| where | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 1,999 | 175,912 | 100,776 µs | 100,624 µs |
| order limit | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 5 | 608,000 | 101,710 µs | 101,379 µs |
| matched | 100 | 4,000 | 400,000 | 100 | 0 | 100 | 8,800 | 2,623 µs | 2,562 µs |
| none | 100 | 4,000 | 400,000 | 0 | 100 | 100 | 8,800 | 2,568 µs | 2,525 µs |
| duplicates | 100 | 4,000 | 400,000 | 4,000 | 90 | 4,090 | 359,920 | 2,580 µs | 2,679 µs |
| where | 100 | 4,000 | 400,000 | 100 | 0 | 0 | 0 | 2,539 µs | 2,533 µs |
| order limit | 100 | 4,000 | 400,000 | 100 | 0 | 5 | 15,200 | 2,496 µs | 2,518 µs |
| matched | 4,000 | 100 | 400,000 | 100 | 3,900 | 4,000 | 352,000 | 2,606 µs | 2,693 µs |
| none | 4,000 | 100 | 400,000 | 0 | 4,000 | 4,000 | 352,000 | 2,662 µs | 2,622 µs |
| duplicates | 4,000 | 100 | 400,000 | 100 | 3,990 | 4,090 | 359,920 | 2,669 µs | 2,669 µs |
| where | 4,000 | 100 | 400,000 | 100 | 3,900 | 49 | 4,312 | 2,681 µs | 2,627 µs |
| order limit | 4,000 | 100 | 400,000 | 100 | 3,900 | 5 | 608,000 | 2,684 µs | 2,720 µs |
| matched | 1,000 | 4,000 | 4,000,000 | 1,000 | 0 | 1,000 | 88,000 | 25,560 µs | 25,146 µs |
| none | 1,000 | 4,000 | 4,000,000 | 0 | 1,000 | 1,000 | 88,000 | 25,077 µs | 25,278 µs |
| duplicates | 1,000 | 4,000 | 4,000,000 | 4,000 | 990 | 4,990 | 439,120 | 25,783 µs | 25,525 µs |
| where | 1,000 | 4,000 | 4,000,000 | 1,000 | 0 | 0 | 0 | 25,483 µs | 25,530 µs |
| order limit | 1,000 | 4,000 | 4,000,000 | 1,000 | 0 | 5 | 152,000 | 25,275 µs | 25,349 µs |
| matched | 4,000 | 1,000 | 4,000,000 | 1,000 | 3,000 | 4,000 | 352,000 | 25,218 µs | 25,663 µs |
| none | 4,000 | 1,000 | 4,000,000 | 0 | 4,000 | 4,000 | 352,000 | 25,700 µs | 25,561 µs |
| duplicates | 4,000 | 1,000 | 4,000,000 | 1,000 | 3,990 | 4,990 | 439,120 | 25,772 µs | 25,333 µs |
| where | 4,000 | 1,000 | 4,000,000 | 1,000 | 3,000 | 499 | 43,912 | 25,234 µs | 25,411 µs |
| order limit | 4,000 | 1,000 | 4,000,000 | 1,000 | 3,000 | 5 | 608,000 | 25,410 µs | 25,507 µs |

At 4,000 by 4,000 the six shapes take about 101 ms warm and still examine all 16,000,000 pairs. The 4,000,000-pair runs take about 25 ms warm, about four times the 1,000 by 1,000 matched run and about a quarter of the square 4,000 run. The 100 by 4,000 and 4,000 by 100 runs examine the same 400,000 pairs and take about 2.6 ms warm in either orientation. Copying the smaller input does not change that cost.

`where` on 100 by 4,000 returns 0 rows. Every user matched an order, those amounts are 0 through 99, and `amount > 2000` removes them. It does not add a null-extended row. `where` on 4,000 by 100 keeps 49 matches and drops the 3,900 null-extended rows. The 4,000 by 100 sort still holds all 4,000 joined rows, 608,000 bytes, and returns 5. The nested loop is the bottleneck. Neither a hash table nor an index is used.

## Milestone 19 hash LEFT JOIN

Release profile `profile_milestone19`, 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes and a row vector header is 24 bytes. The warm time is the median of the next five samples. The cold time is the first sample. A wrong row count or a checksum mismatch between the hash path and `LeftNestedLoopJoin` fails the run. Both paths produced the printed checksum.

The hash path builds the right table. Before that, it checks that every `ON` cell is NULL or the column's declared type. A mismatched cell uses `LeftNestedLoopJoin` for that execution, so a type error is not skipped. Schema-valid rows stay on the hash path. `examined` counts exact-key hits, including hits that the residual `ON` later rejects. It is not `users * orders`, and it is not a claim that the join is linear. The nested column is the same statement forced through `LeftNestedLoopJoin`, so that examined count is `users * orders`. `LIMIT` does not stop either scan. `matched` counts `ON` results that are TRUE. `null-extended` counts left rows with no TRUE `ON` result, before `WHERE`. Speedup is nested warm divided by hash warm.

`matched` gives every order `user_id = id`. `none` sets every `user_id` to -1. `few` points every order at user 0. `duplicates` uses `user_id = id % 10`. `residual` is the matched input with `ON u.id = o.user_id AND o.amount > orders / 2`. `where` puts that same threshold in `WHERE`. `order_limit` is the matched input with `ORDER BY amount ASC LIMIT 5`.

Hash bytes are `8 * positions + 64 * groups` on this machine: one word per build position, one group header (`usize` plus `Vec<usize>`), and one map entry (`u64` plus `Vec` of groups) per distinct non-NULL key. Colliding fingerprints share a map entry, so the map term is then an upper bound. The figure excludes the hash map's bucket array, allocator slack, the copied input, and process RSS. Text keys are borrowed from the row and are not copied into the table. Copy bytes are the smaller input, or the right table when the two sides have the same number of rows. These two-column rows are 88 bytes each. The hash path stores no pair-position buffer. Match status is one boolean. The null-extended right row is one reused vector. `ORDER BY` still materializes the joined rows before sorting, the same way the nested path does. On `order_limit` that buffer is `(matched + null-extended) * 152` bytes: 15,200; 152,000; 608,000; and 1,520,000 for 100, 1,000, 4,000, and 10,000 fully matched left rows, and the same 608,000 and 1,520,000 when the larger left side is 4,000 or 10,000. That estimate is not RSS. Rust's `HashMap` still aborts the process if allocation fails.

| Shape | Users | Orders | Hash examined | Nested examined | Matched | Null-extended | Returned | Hash bytes | Copy bytes | Hash cold | Hash warm | Nested cold | Nested warm | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| matched | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 7,200 | 8,800 | 33 µs | 23 µs | 78 µs | 79 µs | 3.4× |
| few | 100 | 100 | 100 | 10,000 | 100 | 99 | 199 | 864 | 8,800 | 19 µs | 19 µs | 73 µs | 72 µs | 3.8× |
| none | 100 | 100 | 0 | 10,000 | 0 | 100 | 100 | 864 | 8,800 | 16 µs | 15 µs | 73 µs | 73 µs | 4.9× |
| duplicates | 100 | 100 | 100 | 10,000 | 100 | 90 | 190 | 1,440 | 8,800 | 20 µs | 18 µs | 75 µs | 76 µs | 4.2× |
| residual | 100 | 100 | 100 | 10,000 | 49 | 51 | 100 | 7,200 | 8,800 | 30 µs | 23 µs | 229 µs | 167 µs | 7.3× |
| where | 100 | 100 | 100 | 10,000 | 100 | 0 | 49 | 7,200 | 8,800 | 24 µs | 21 µs | 76 µs | 76 µs | 3.6× |
| order limit | 100 | 100 | 100 | 10,000 | 100 | 0 | 5 | 7,200 | 8,800 | 53 µs | 24 µs | 79 µs | 79 µs | 3.3× |
| matched | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 72,000 | 88,000 | 137 µs | 127 µs | 6,458 µs | 6,435 µs | 50.7× |
| few | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 999 | 1,999 | 8,064 | 88,000 | 110 µs | 103 µs | 6,139 µs | 6,130 µs | 59.5× |
| none | 1,000 | 1,000 | 0 | 1,000,000 | 0 | 1,000 | 1,000 | 8,064 | 88,000 | 84 µs | 81 µs | 6,529 µs | 6,717 µs | 82.9× |
| duplicates | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 990 | 1,990 | 8,640 | 88,000 | 119 µs | 112 µs | 6,873 µs | 6,424 µs | 57.4× |
| residual | 1,000 | 1,000 | 1,000 | 1,000,000 | 499 | 501 | 1,000 | 72,000 | 88,000 | 141 µs | 138 µs | 14,480 µs | 14,184 µs | 102.8× |
| where | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 499 | 72,000 | 88,000 | 130 µs | 127 µs | 7,077 µs | 6,777 µs | 53.4× |
| order limit | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 5 | 72,000 | 88,000 | 167 µs | 150 µs | 6,492 µs | 6,466 µs | 43.1× |
| matched | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 288,000 | 352,000 | 526 µs | 489 µs | 101,673 µs | 104,518 µs | 213.7× |
| few | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 3,999 | 7,999 | 32,064 | 352,000 | 439 µs | 406 µs | 102,663 µs | 102,419 µs | 252.3× |
| none | 4,000 | 4,000 | 0 | 16,000,000 | 0 | 4,000 | 4,000 | 32,064 | 352,000 | 319 µs | 301 µs | 105,941 µs | 103,993 µs | 345.5× |
| duplicates | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 3,990 | 7,990 | 32,640 | 352,000 | 496 µs | 434 µs | 100,894 µs | 107,314 µs | 247.3× |
| residual | 4,000 | 4,000 | 4,000 | 16,000,000 | 1,999 | 2,001 | 4,000 | 288,000 | 352,000 | 546 µs | 538 µs | 230,594 µs | 231,784 µs | 430.8× |
| where | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 1,999 | 288,000 | 352,000 | 508 µs | 490 µs | 105,201 µs | 102,395 µs | 209.0× |
| order limit | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 5 | 288,000 | 352,000 | 611 µs | 574 µs | 101,435 µs | 102,736 µs | 179.0× |
| matched | 10,000 | 10,000 | 10,000 | 100,000,000 | 10,000 | 0 | 10,000 | 720,000 | 880,000 | 1,371 µs | 1,222 µs | 633,526 µs | 656,625 µs | 537.3× |
| few | 10,000 | 10,000 | 10,000 | 100,000,000 | 10,000 | 9,999 | 19,999 | 80,064 | 880,000 | 1,033 µs | 955 µs | 651,224 µs | 637,961 µs | 668.0× |
| none | 10,000 | 10,000 | 0 | 100,000,000 | 0 | 10,000 | 10,000 | 80,064 | 880,000 | 720 µs | 724 µs | 652,621 µs | 643,457 µs | 888.8× |
| duplicates | 10,000 | 10,000 | 10,000 | 100,000,000 | 10,000 | 9,990 | 19,990 | 80,640 | 880,000 | 1,110 µs | 1,042 µs | 632,001 µs | 638,652 µs | 612.9× |
| residual | 10,000 | 10,000 | 10,000 | 100,000,000 | 4,999 | 5,001 | 10,000 | 720,000 | 880,000 | 1,458 µs | 1,334 µs | 1,393,199 µs | 1,390,726 µs | 1,042.5× |
| where | 10,000 | 10,000 | 10,000 | 100,000,000 | 10,000 | 0 | 4,999 | 720,000 | 880,000 | 1,286 µs | 1,206 µs | 654,363 µs | 637,130 µs | 528.3× |
| order limit | 10,000 | 10,000 | 10,000 | 100,000,000 | 10,000 | 0 | 5 | 720,000 | 880,000 | 1,959 µs | 1,469 µs | 631,098 µs | 652,332 µs | 444.1× |
| matched | 100 | 4,000 | 100 | 400,000 | 100 | 0 | 100 | 288,000 | 8,800 | 357 µs | 396 µs | 3,267 µs | 3,073 µs | 7.8× |
| none | 100 | 4,000 | 0 | 400,000 | 0 | 100 | 100 | 32,064 | 8,800 | 148 µs | 110 µs | 2,640 µs | 2,575 µs | 23.4× |
| duplicates | 100 | 4,000 | 4,000 | 400,000 | 4,000 | 90 | 4,090 | 32,640 | 8,800 | 256 µs | 228 µs | 2,741 µs | 2,709 µs | 11.9× |
| where | 100 | 4,000 | 100 | 400,000 | 100 | 0 | 0 | 288,000 | 8,800 | 235 µs | 229 µs | 2,590 µs | 2,576 µs | 11.2× |
| order limit | 100 | 4,000 | 100 | 400,000 | 100 | 0 | 5 | 288,000 | 8,800 | 245 µs | 233 µs | 2,550 µs | 2,576 µs | 11.1× |
| matched | 4,000 | 100 | 100 | 400,000 | 100 | 3,900 | 4,000 | 7,200 | 8,800 | 188 µs | 203 µs | 2,613 µs | 2,714 µs | 13.4× |
| none | 4,000 | 100 | 0 | 400,000 | 0 | 4,000 | 4,000 | 864 | 8,800 | 147 µs | 140 µs | 2,698 µs | 2,687 µs | 19.2× |
| duplicates | 4,000 | 100 | 100 | 400,000 | 100 | 3,990 | 4,090 | 1,440 | 8,800 | 151 µs | 148 µs | 2,710 µs | 2,682 µs | 18.1× |
| where | 4,000 | 100 | 100 | 400,000 | 100 | 3,900 | 49 | 7,200 | 8,800 | 136 µs | 143 µs | 2,699 µs | 2,622 µs | 18.3× |
| order limit | 4,000 | 100 | 100 | 400,000 | 100 | 3,900 | 5 | 7,200 | 8,800 | 280 µs | 277 µs | 2,770 µs | 2,775 µs | 10.0× |
| matched | 1,000 | 10,000 | 1,000 | 10,000,000 | 1,000 | 0 | 1,000 | 720,000 | 88,000 | 653 µs | 640 µs | 63,641 µs | 66,058 µs | 103.2× |
| none | 1,000 | 10,000 | 0 | 10,000,000 | 0 | 1,000 | 1,000 | 80,064 | 88,000 | 284 µs | 243 µs | 65,704 µs | 66,530 µs | 273.8× |
| duplicates | 1,000 | 10,000 | 10,000 | 10,000,000 | 10,000 | 990 | 10,990 | 80,640 | 88,000 | 673 µs | 593 µs | 65,520 µs | 66,994 µs | 113.0× |
| where | 1,000 | 10,000 | 1,000 | 10,000,000 | 1,000 | 0 | 0 | 720,000 | 88,000 | 746 µs | 672 µs | 65,255 µs | 65,385 µs | 97.3× |
| order limit | 1,000 | 10,000 | 1,000 | 10,000,000 | 1,000 | 0 | 5 | 720,000 | 88,000 | 772 µs | 671 µs | 63,525 µs | 66,091 µs | 98.5× |
| matched | 10,000 | 1,000 | 1,000 | 10,000,000 | 1,000 | 9,000 | 10,000 | 72,000 | 88,000 | 446 µs | 438 µs | 63,204 µs | 66,560 µs | 152.0× |
| none | 10,000 | 1,000 | 0 | 10,000,000 | 0 | 10,000 | 10,000 | 8,064 | 88,000 | 381 µs | 375 µs | 63,012 µs | 62,890 µs | 167.7× |
| duplicates | 10,000 | 1,000 | 1,000 | 10,000,000 | 1,000 | 9,990 | 10,990 | 8,640 | 88,000 | 460 µs | 406 µs | 63,157 µs | 63,317 µs | 156.0× |
| where | 10,000 | 1,000 | 1,000 | 10,000,000 | 1,000 | 9,000 | 499 | 72,000 | 88,000 | 357 µs | 345 µs | 63,726 µs | 64,405 µs | 186.7× |
| order limit | 10,000 | 1,000 | 1,000 | 10,000,000 | 1,000 | 9,000 | 5 | 72,000 | 88,000 | 683 µs | 628 µs | 63,281 µs | 65,892 µs | 104.9× |

At 10,000 by 10,000 the matched hash join is 1,222 µs warm and examines 10,000 key hits. The nested loop of the same statement is 656,625 µs warm and examines 100,000,000 pairs, 537.3× slower. The unmatched shape is 888.8× because the hash probe finds no key and still emits one null-extended row per left row. The residual shape is 1,042.5×: the hash still examines 10,000 candidates, and the nested loop evaluates the extra comparison on every pair. A duplicate key that matches every left row still walks that whole bucket, so this is not a linear worst case under a forced collision or extreme multiplicity. Hashing the larger right side is the cost of keeping left order without a pair buffer. On 100 by 4,000 matched, the hash table is 288,000 bytes for 4,000 right keys while the copied input is only the 100 left rows, 8,800 bytes, and the speedup is 7.8×. On 4,000 by 100 the same 400,000 nested pairs become a 7,200-byte hash of 100 right keys and the speedup is 13.4×. `where` on 100 by 4,000 and 1,000 by 10,000 returns 0 rows: every left row had an `ON` match, and `WHERE` removed those pairs without adding a null-extended row. Checksums for the square matched runs are 5,050; 500,500; 8,002,000; and 50,005,000. The 100 by 4,000 `where` checksum is 0. The 4,000 by 100 `where` checksum is 3,724.

## Milestone 20 aggregation over LEFT JOIN

Release profile `profile_milestone20`, 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes, one aggregate accumulator is 48 bytes, and a row vector header is 24 bytes. The warm time is the median of the next five samples. The cold time is the first sample. A checksum mismatch between `HashLeftJoin` and the same statement forced through `LeftNestedLoopJoin` fails the run. Both paths produced the printed checksum.

`plain` is the join without an aggregate. `count_star` is `COUNT(*)`. `count_amount` is `COUNT(o.amount)`. `group` is `GROUP BY u.name` with `COUNT(*)`. User names are eight repeating letters, so that query has at most eight groups. `multi` is `SUM`, `AVG`, `MIN`, and `MAX` of `amount` with no `GROUP BY`. `matched` sets `user_id = id` and `amount = id`. `none` sets every `user_id` to -1. `duplicates` uses `user_id = id % 10`. `nulls` is the matched key with a NULL amount. `where` puts `amount > orders / 2` in `WHERE`. `residual` puts that comparison in `ON`. The 10,000 by 10,000 `plain` join is not in this run. The four aggregate forms are.

`examined` is the hash path's exact-key hits, including hits a residual `ON` later rejects. It is not `users * orders`. The nested column examines every pair. `matched` counts `ON` results that are TRUE. `null-extended` counts left rows with no TRUE `ON` result, before `WHERE`. `inputs` is the logical rows that reach the aggregate, or the returned rows for `plain`. `groups` is the result row count. A scalar aggregate with no surviving input still has one group. `GROUP BY` over no surviving input has zero. Aggregate-state bytes are `groups * (24 + 32 + aggregates * 48)`: one vector header, one key cell, and one 48-byte accumulator per aggregate. A scalar query has no group key, so that 32-byte term is an upper bound. The figure excludes the hash table, the copied input, allocator slack, and process RSS. The joined pairs are not stored. Speedup is nested warm divided by hash warm.

| Kind | Shape | Users | Orders | Hash examined | Nested examined | Matched | Null-extended | Inputs | Groups | Acc bytes | Hash cold | Hash warm | Nested cold | Nested warm | Speedup | Checksum |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| plain | matched | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 100 | 0 | 51 µs | 32 µs | 111 µs | 109 µs | 3.4× | 5,050 |
| count_star | matched | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 1 | 104 | 46 µs | 28 µs | 107 µs | 106 µs | 3.8× | 100 |
| count_amount | matched | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 1 | 104 | 30 µs | 29 µs | 109 µs | 107 µs | 3.7× | 100 |
| group | matched | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 8 | 832 | 49 µs | 34 µs | 106 µs | 107 µs | 3.1× | 108 |
| multi | matched | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 1 | 248 | 46 µs | 37 µs | 113 µs | 113 µs | 3.1× | 5,150 |
| plain | none | 100 | 100 | 0 | 10,000 | 0 | 100 | 100 | 100 | 0 | 23 µs | 20 µs | 100 µs | 99 µs | 5.0× | 100 |
| count_star | none | 100 | 100 | 0 | 10,000 | 0 | 100 | 100 | 1 | 104 | 21 µs | 20 µs | 99 µs | 99 µs | 5.0× | 100 |
| count_amount | none | 100 | 100 | 0 | 10,000 | 0 | 100 | 100 | 1 | 104 | 19 µs | 18 µs | 96 µs | 96 µs | 5.3× | 0 |
| group | none | 100 | 100 | 0 | 10,000 | 0 | 100 | 100 | 8 | 832 | 30 µs | 26 µs | 102 µs | 101 µs | 3.9× | 108 |
| multi | none | 100 | 100 | 0 | 10,000 | 0 | 100 | 100 | 1 | 248 | 28 µs | 25 µs | 100 µs | 98 µs | 3.9× | 0 |
| plain | duplicates | 100 | 100 | 100 | 10,000 | 100 | 90 | 190 | 190 | 0 | 25 µs | 23 µs | 94 µs | 94 µs | 4.1× | 5,140 |
| count_star | duplicates | 100 | 100 | 100 | 10,000 | 100 | 90 | 190 | 1 | 104 | 24 µs | 23 µs | 95 µs | 96 µs | 4.2× | 190 |
| count_amount | duplicates | 100 | 100 | 100 | 10,000 | 100 | 90 | 190 | 1 | 104 | 23 µs | 22 µs | 93 µs | 93 µs | 4.2× | 100 |
| group | duplicates | 100 | 100 | 100 | 10,000 | 100 | 90 | 190 | 8 | 832 | 34 µs | 33 µs | 106 µs | 105 µs | 3.2× | 198 |
| multi | duplicates | 100 | 100 | 100 | 10,000 | 100 | 90 | 190 | 1 | 248 | 33 µs | 32 µs | 103 µs | 103 µs | 3.2× | 5,150 |
| plain | nulls | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 100 | 0 | 25 µs | 24 µs | 93 µs | 93 µs | 3.9× | 100 |
| count_star | nulls | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 1 | 104 | 25 µs | 22 µs | 87 µs | 87 µs | 4.0× | 100 |
| count_amount | nulls | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 1 | 104 | 22 µs | 21 µs | 84 µs | 84 µs | 4.0× | 0 |
| group | nulls | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 8 | 832 | 30 µs | 30 µs | 95 µs | 95 µs | 3.2× | 108 |
| multi | nulls | 100 | 100 | 100 | 10,000 | 100 | 0 | 100 | 1 | 248 | 30 µs | 29 µs | 91 µs | 91 µs | 3.1× | 0 |
| plain | where | 100 | 100 | 100 | 10,000 | 100 | 0 | 49 | 49 | 0 | 26 µs | 24 µs | 89 µs | 89 µs | 3.7× | 3,724 |
| count_star | where | 100 | 100 | 100 | 10,000 | 100 | 0 | 49 | 1 | 104 | 25 µs | 24 µs | 88 µs | 88 µs | 3.7× | 49 |
| count_amount | where | 100 | 100 | 100 | 10,000 | 100 | 0 | 49 | 1 | 104 | 25 µs | 24 µs | 87 µs | 85 µs | 3.5× | 49 |
| group | where | 100 | 100 | 100 | 10,000 | 100 | 0 | 49 | 8 | 832 | 29 µs | 28 µs | 89 µs | 89 µs | 3.2× | 57 |
| multi | where | 100 | 100 | 100 | 10,000 | 100 | 0 | 49 | 1 | 248 | 33 µs | 31 µs | 92 µs | 91 µs | 2.9× | 3,901 |
| plain | residual | 100 | 100 | 100 | 10,000 | 49 | 51 | 100 | 100 | 0 | 27 µs | 24 µs | 166 µs | 167 µs | 7.0× | 3,775 |
| count_star | residual | 100 | 100 | 100 | 10,000 | 49 | 51 | 100 | 1 | 104 | 25 µs | 24 µs | 165 µs | 166 µs | 6.9× | 100 |
| count_amount | residual | 100 | 100 | 100 | 10,000 | 49 | 51 | 100 | 1 | 104 | 25 µs | 24 µs | 166 µs | 165 µs | 6.9× | 49 |
| group | residual | 100 | 100 | 100 | 10,000 | 49 | 51 | 100 | 8 | 832 | 43 µs | 31 µs | 173 µs | 173 µs | 5.6× | 108 |
| multi | residual | 100 | 100 | 100 | 10,000 | 49 | 51 | 100 | 1 | 248 | 33 µs | 32 µs | 172 µs | 169 µs | 5.3× | 3,901 |
| plain | matched | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 1,000 | 0 | 148 µs | 135 µs | 6,702 µs | 6,355 µs | 47.1× | 500,500 |
| count_star | matched | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 1 | 104 | 142 µs | 135 µs | 6,348 µs | 6,286 µs | 46.6× | 1,000 |
| count_amount | matched | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 1 | 104 | 141 µs | 135 µs | 6,405 µs | 6,436 µs | 47.7× | 1,000 |
| group | matched | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 8 | 832 | 173 µs | 163 µs | 6,345 µs | 6,334 µs | 38.9× | 1,008 |
| multi | matched | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 1 | 248 | 160 µs | 152 µs | 6,262 µs | 6,313 µs | 41.5× | 501,500 |
| plain | none | 1,000 | 1,000 | 0 | 1,000,000 | 0 | 1,000 | 1,000 | 1,000 | 0 | 84 µs | 78 µs | 6,213 µs | 6,278 µs | 80.5× | 1,000 |
| count_star | none | 1,000 | 1,000 | 0 | 1,000,000 | 0 | 1,000 | 1,000 | 1 | 104 | 85 µs | 82 µs | 6,198 µs | 6,248 µs | 76.2× | 1,000 |
| count_amount | none | 1,000 | 1,000 | 0 | 1,000,000 | 0 | 1,000 | 1,000 | 1 | 104 | 65 µs | 64 µs | 6,202 µs | 6,231 µs | 97.4× | 0 |
| group | none | 1,000 | 1,000 | 0 | 1,000,000 | 0 | 1,000 | 1,000 | 8 | 832 | 115 µs | 108 µs | 6,454 µs | 6,357 µs | 58.9× | 1,008 |
| multi | none | 1,000 | 1,000 | 0 | 1,000,000 | 0 | 1,000 | 1,000 | 1 | 248 | 87 µs | 80 µs | 6,206 µs | 6,210 µs | 77.6× | 0 |
| plain | duplicates | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 990 | 1,990 | 1,990 | 0 | 123 µs | 110 µs | 6,271 µs | 6,343 µs | 57.7× | 501,490 |
| count_star | duplicates | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 990 | 1,990 | 1 | 104 | 118 µs | 114 µs | 6,237 µs | 6,358 µs | 55.8× | 1,990 |
| count_amount | duplicates | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 990 | 1,990 | 1 | 104 | 103 µs | 99 µs | 6,396 µs | 6,275 µs | 63.4× | 1,000 |
| group | duplicates | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 990 | 1,990 | 8 | 832 | 169 µs | 166 µs | 6,394 µs | 6,334 µs | 38.2× | 1,998 |
| multi | duplicates | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 990 | 1,990 | 1 | 248 | 127 µs | 123 µs | 6,466 µs | 6,304 µs | 51.3× | 501,500 |
| plain | nulls | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 1,000 | 0 | 133 µs | 126 µs | 6,457 µs | 6,386 µs | 50.7× | 1,000 |
| count_star | nulls | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 1 | 104 | 138 µs | 134 µs | 6,461 µs | 6,355 µs | 47.4× | 1,000 |
| count_amount | nulls | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 1 | 104 | 119 µs | 116 µs | 6,248 µs | 6,350 µs | 54.7× | 0 |
| group | nulls | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 8 | 832 | 171 µs | 165 µs | 6,430 µs | 6,473 µs | 39.2× | 1,008 |
| multi | nulls | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 1,000 | 1 | 248 | 133 µs | 129 µs | 6,386 µs | 6,362 µs | 49.3× | 0 |
| plain | where | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 499 | 499 | 0 | 132 µs | 127 µs | 6,395 µs | 6,409 µs | 50.5× | 374,749 |
| count_star | where | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 499 | 1 | 104 | 136 µs | 129 µs | 6,311 µs | 6,421 µs | 49.8× | 499 |
| count_amount | where | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 499 | 1 | 104 | 133 µs | 133 µs | 6,264 µs | 6,404 µs | 48.2× | 499 |
| group | where | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 499 | 8 | 832 | 151 µs | 148 µs | 6,263 µs | 6,298 µs | 42.6× | 507 |
| multi | where | 1,000 | 1,000 | 1,000 | 1,000,000 | 1,000 | 0 | 499 | 1 | 248 | 145 µs | 143 µs | 6,285 µs | 6,454 µs | 45.1× | 376,501 |
| plain | residual | 1,000 | 1,000 | 1,000 | 1,000,000 | 499 | 501 | 1,000 | 1,000 | 0 | 141 µs | 135 µs | 14,778 µs | 14,542 µs | 107.7× | 375,250 |
| count_star | residual | 1,000 | 1,000 | 1,000 | 1,000,000 | 499 | 501 | 1,000 | 1 | 104 | 149 µs | 143 µs | 15,016 µs | 14,473 µs | 101.2× | 1,000 |
| count_amount | residual | 1,000 | 1,000 | 1,000 | 1,000,000 | 499 | 501 | 1,000 | 1 | 104 | 143 µs | 136 µs | 14,440 µs | 14,675 µs | 107.9× | 499 |
| group | residual | 1,000 | 1,000 | 1,000 | 1,000,000 | 499 | 501 | 1,000 | 8 | 832 | 181 µs | 176 µs | 14,418 µs | 14,690 µs | 83.5× | 1,008 |
| multi | residual | 1,000 | 1,000 | 1,000 | 1,000,000 | 499 | 501 | 1,000 | 1 | 248 | 160 µs | 151 µs | 15,079 µs | 14,823 µs | 98.2× | 376,501 |
| plain | matched | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 4,000 | 0 | 583 µs | 488 µs | 102,126 µs | 102,074 µs | 209.2× | 8,002,000 |
| count_star | matched | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 1 | 104 | 530 µs | 519 µs | 101,132 µs | 105,378 µs | 203.0× | 4,000 |
| count_amount | matched | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 1 | 104 | 535 µs | 529 µs | 105,534 µs | 110,331 µs | 208.6× | 4,000 |
| group | matched | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 8 | 832 | 644 µs | 634 µs | 104,717 µs | 109,448 µs | 172.6× | 4,008 |
| multi | matched | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 1 | 248 | 581 µs | 587 µs | 109,894 µs | 109,460 µs | 186.5× | 8,006,000 |
| plain | none | 4,000 | 4,000 | 0 | 16,000,000 | 0 | 4,000 | 4,000 | 4,000 | 0 | 515 µs | 332 µs | 141,173 µs | 112,498 µs | 338.8× | 4,000 |
| count_star | none | 4,000 | 4,000 | 0 | 16,000,000 | 0 | 4,000 | 4,000 | 1 | 104 | 329 µs | 376 µs | 107,863 µs | 109,187 µs | 290.4× | 4,000 |
| count_amount | none | 4,000 | 4,000 | 0 | 16,000,000 | 0 | 4,000 | 4,000 | 1 | 104 | 243 µs | 226 µs | 104,434 µs | 103,794 µs | 459.3× | 0 |
| group | none | 4,000 | 4,000 | 0 | 16,000,000 | 0 | 4,000 | 4,000 | 8 | 832 | 435 µs | 397 µs | 101,505 µs | 101,427 µs | 255.5× | 4,008 |
| multi | none | 4,000 | 4,000 | 0 | 16,000,000 | 0 | 4,000 | 4,000 | 1 | 248 | 268 µs | 258 µs | 102,031 µs | 110,488 µs | 428.2× | 0 |
| plain | duplicates | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 3,990 | 7,990 | 7,990 | 0 | 974 µs | 421 µs | 109,381 µs | 109,853 µs | 260.9× | 8,005,990 |
| count_star | duplicates | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 3,990 | 7,990 | 1 | 104 | 493 µs | 435 µs | 104,053 µs | 109,156 µs | 250.9× | 7,990 |
| count_amount | duplicates | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 3,990 | 7,990 | 1 | 104 | 408 µs | 416 µs | 105,879 µs | 109,330 µs | 262.8× | 4,000 |
| group | duplicates | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 3,990 | 7,990 | 8 | 832 | 772 µs | 654 µs | 112,128 µs | 111,976 µs | 171.2× | 7,998 |
| multi | duplicates | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 3,990 | 7,990 | 1 | 248 | 545 µs | 575 µs | 120,298 µs | 110,316 µs | 191.9× | 8,006,000 |
| plain | nulls | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 4,000 | 0 | 557 µs | 502 µs | 103,585 µs | 105,023 µs | 209.2× | 4,000 |
| count_star | nulls | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 1 | 104 | 526 µs | 516 µs | 102,359 µs | 105,137 µs | 203.8× | 4,000 |
| count_amount | nulls | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 1 | 104 | 459 µs | 447 µs | 103,619 µs | 104,354 µs | 233.5× | 0 |
| group | nulls | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 8 | 832 | 647 µs | 619 µs | 106,583 µs | 112,148 µs | 181.2× | 4,008 |
| multi | nulls | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 4,000 | 1 | 248 | 586 µs | 493 µs | 113,084 µs | 106,260 µs | 215.5× | 0 |
| plain | where | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 1,999 | 1,999 | 0 | 559 µs | 510 µs | 108,150 µs | 104,061 µs | 204.0× | 5,998,999 |
| count_star | where | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 1,999 | 1 | 104 | 525 µs | 525 µs | 104,766 µs | 105,523 µs | 201.0× | 1,999 |
| count_amount | where | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 1,999 | 1 | 104 | 781 µs | 526 µs | 106,256 µs | 106,128 µs | 201.8× | 1,999 |
| group | where | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 1,999 | 8 | 832 | 648 µs | 580 µs | 109,973 µs | 112,408 µs | 193.8× | 2,007 |
| multi | where | 4,000 | 4,000 | 4,000 | 16,000,000 | 4,000 | 0 | 1,999 | 1 | 248 | 569 µs | 569 µs | 126,939 µs | 111,726 µs | 196.4× | 6,006,001 |
| plain | residual | 4,000 | 4,000 | 4,000 | 16,000,000 | 1,999 | 2,001 | 4,000 | 4,000 | 0 | 615 µs | 607 µs | 672,123 µs | 308,305 µs | 507.9× | 6,001,000 |
| count_star | residual | 4,000 | 4,000 | 4,000 | 16,000,000 | 1,999 | 2,001 | 4,000 | 1 | 104 | 604 µs | 562 µs | 246,692 µs | 234,098 µs | 416.5× | 4,000 |
| count_amount | residual | 4,000 | 4,000 | 4,000 | 16,000,000 | 1,999 | 2,001 | 4,000 | 1 | 104 | 591 µs | 544 µs | 243,313 µs | 239,512 µs | 440.3× | 1,999 |
| group | residual | 4,000 | 4,000 | 4,000 | 16,000,000 | 1,999 | 2,001 | 4,000 | 8 | 832 | 692 µs | 649 µs | 233,063 µs | 229,442 µs | 353.5× | 4,008 |
| multi | residual | 4,000 | 4,000 | 4,000 | 16,000,000 | 1,999 | 2,001 | 4,000 | 1 | 248 | 606 µs | 565 µs | 229,568 µs | 231,596 µs | 409.9× | 6,006,001 |
| count_star | matched | 10,000 | 10,000 | 10,000 | 100,000,000 | 10,000 | 0 | 10,000 | 1 | 104 | 1,462 µs | 1,308 µs | 640,773 µs | 653,345 µs | 499.5× | 10,000 |
| count_amount | matched | 10,000 | 10,000 | 10,000 | 100,000,000 | 10,000 | 0 | 10,000 | 1 | 104 | 1,758 µs | 1,393 µs | 704,503 µs | 667,798 µs | 479.4× | 10,000 |
| group | matched | 10,000 | 10,000 | 10,000 | 100,000,000 | 10,000 | 0 | 10,000 | 8 | 832 | 1,719 µs | 1,667 µs | 701,759 µs | 673,588 µs | 404.1× | 10,008 |
| multi | matched | 10,000 | 10,000 | 10,000 | 100,000,000 | 10,000 | 0 | 10,000 | 1 | 248 | 1,714 µs | 1,444 µs | 658,048 µs | 669,125 µs | 463.4× | 50,015,000 |
| count_star | none | 10,000 | 10,000 | 0 | 100,000,000 | 0 | 10,000 | 10,000 | 1 | 104 | 755 µs | 721 µs | 652,647 µs | 663,952 µs | 920.9× | 10,000 |
| count_amount | none | 10,000 | 10,000 | 0 | 100,000,000 | 0 | 10,000 | 10,000 | 1 | 104 | 563 µs | 548 µs | 678,312 µs | 663,659 µs | 1211.1× | 0 |
| group | none | 10,000 | 10,000 | 0 | 100,000,000 | 0 | 10,000 | 10,000 | 8 | 832 | 1,010 µs | 995 µs | 648,193 µs | 675,839 µs | 679.2× | 10,008 |
| multi | none | 10,000 | 10,000 | 0 | 100,000,000 | 0 | 10,000 | 10,000 | 1 | 248 | 890 µs | 620 µs | 650,953 µs | 671,627 µs | 1083.3× | 0 |
| count_star | matched | 100 | 4,000 | 100 | 400,000 | 100 | 0 | 100 | 1 | 104 | 261 µs | 226 µs | 2,634 µs | 2,588 µs | 11.5× | 100 |
| group | matched | 100 | 4,000 | 100 | 400,000 | 100 | 0 | 100 | 8 | 832 | 235 µs | 238 µs | 2,544 µs | 2,531 µs | 10.6× | 108 |
| multi | matched | 100 | 4,000 | 100 | 400,000 | 100 | 0 | 100 | 1 | 248 | 239 µs | 229 µs | 2,460 µs | 2,499 µs | 10.9× | 5,150 |
| count_star | none | 100 | 4,000 | 0 | 400,000 | 0 | 100 | 100 | 1 | 104 | 96 µs | 87 µs | 2,545 µs | 2,533 µs | 29.1× | 100 |
| group | none | 100 | 4,000 | 0 | 400,000 | 0 | 100 | 100 | 8 | 832 | 99 µs | 93 µs | 2,543 µs | 2,575 µs | 27.7× | 108 |
| multi | none | 100 | 4,000 | 0 | 400,000 | 0 | 100 | 100 | 1 | 248 | 100 µs | 90 µs | 2,508 µs | 2,539 µs | 28.2× | 0 |
| count_star | duplicates | 100 | 4,000 | 4,000 | 400,000 | 4,000 | 90 | 4,090 | 1 | 104 | 253 µs | 224 µs | 2,669 µs | 2,635 µs | 11.8× | 4,090 |
| group | duplicates | 100 | 4,000 | 4,000 | 400,000 | 4,000 | 90 | 4,090 | 8 | 832 | 318 µs | 313 µs | 2,772 µs | 2,710 µs | 8.7× | 4,098 |
| multi | duplicates | 100 | 4,000 | 4,000 | 400,000 | 4,000 | 90 | 4,090 | 1 | 248 | 277 µs | 272 µs | 2,688 µs | 2,690 µs | 9.9× | 8,006,000 |
| count_star | where | 100 | 4,000 | 100 | 400,000 | 100 | 0 | 0 | 1 | 104 | 225 µs | 219 µs | 2,540 µs | 2,529 µs | 11.5× | 0 |
| group | where | 100 | 4,000 | 100 | 400,000 | 100 | 0 | 0 | 0 | 0 | 239 µs | 221 µs | 2,490 µs | 2,623 µs | 11.9× | 0 |
| multi | where | 100 | 4,000 | 100 | 400,000 | 100 | 0 | 0 | 1 | 248 | 263 µs | 238 µs | 2,701 µs | 2,574 µs | 10.8× | 0 |
| count_star | matched | 4,000 | 100 | 100 | 400,000 | 100 | 3,900 | 4,000 | 1 | 104 | 201 µs | 193 µs | 2,614 µs | 2,884 µs | 14.9× | 4,000 |
| group | matched | 4,000 | 100 | 100 | 400,000 | 100 | 3,900 | 4,000 | 8 | 832 | 303 µs | 315 µs | 3,257 µs | 2,852 µs | 9.1× | 4,008 |
| multi | matched | 4,000 | 100 | 100 | 400,000 | 100 | 3,900 | 4,000 | 1 | 248 | 156 µs | 160 µs | 2,968 µs | 2,696 µs | 16.9× | 5,150 |
| count_star | none | 4,000 | 100 | 0 | 400,000 | 0 | 4,000 | 4,000 | 1 | 104 | 170 µs | 155 µs | 2,637 µs | 2,911 µs | 18.8× | 4,000 |
| group | none | 4,000 | 100 | 0 | 400,000 | 0 | 4,000 | 4,000 | 8 | 832 | 271 µs | 281 µs | 2,832 µs | 2,900 µs | 10.3× | 4,008 |
| multi | none | 4,000 | 100 | 0 | 400,000 | 0 | 4,000 | 4,000 | 1 | 248 | 127 µs | 122 µs | 2,965 µs | 2,685 µs | 22.0× | 0 |
| count_star | duplicates | 4,000 | 100 | 100 | 400,000 | 100 | 3,990 | 4,090 | 1 | 104 | 169 µs | 163 µs | 2,732 µs | 2,729 µs | 16.7× | 4,090 |
| group | duplicates | 4,000 | 100 | 100 | 400,000 | 100 | 3,990 | 4,090 | 8 | 832 | 274 µs | 269 µs | 2,992 µs | 2,945 µs | 10.9× | 4,098 |
| multi | duplicates | 4,000 | 100 | 100 | 400,000 | 100 | 3,990 | 4,090 | 1 | 248 | 134 µs | 130 µs | 2,806 µs | 2,848 µs | 21.9× | 5,150 |
| count_star | where | 4,000 | 100 | 100 | 400,000 | 100 | 3,900 | 49 | 1 | 104 | 146 µs | 175 µs | 2,895 µs | 2,606 µs | 14.9× | 49 |
| group | where | 4,000 | 100 | 100 | 400,000 | 100 | 3,900 | 49 | 8 | 832 | 139 µs | 152 µs | 2,608 µs | 2,600 µs | 17.1× | 57 |
| multi | where | 4,000 | 100 | 100 | 400,000 | 100 | 3,900 | 49 | 1 | 248 | 160 µs | 160 µs | 2,805 µs | 3,015 µs | 18.8× | 3,901 |

At 10,000 by 10,000, matched `COUNT(*)` is 1,308 µs warm on the hash path and 653,345 µs warm on the nested loop, 499.5×. It examines 10,000 key hits against 100,000,000 pairs and the checksum is 10,000. `COUNT(o.amount)` is 479.4×, `GROUP BY` name is 404.1×, and the four-aggregate query is 463.4×. The unmatched `COUNT(*)` is 920.9×: the hash probe finds no key, and each of the 10,000 null-extended rows still increments `COUNT(*)`. `COUNT(o.amount)` on that input checksums to 0. Square matched `COUNT(*)` speedups are 3.8×, 46.6×, 203.0×, and 499.5× at 100, 1,000, 4,000, and 10,000. The nested loop still examines every pair. A duplicate key that matches every left row still walks that bucket, so this is not a linear worst case.

`where` on 100 by 4,000 feeds 0 logical rows. `COUNT(*)` returns one row whose checksum is 0, and `GROUP BY` returns no groups. Every user had an `ON` match, and `WHERE` removed those pairs without adding a null-extended row. `residual` on 4,000 by 4,000 keeps 1,999 matches and 2,001 null-extended rows, 4,000 aggregate inputs, and `COUNT(*)` is 416.5×. The hash table is unchanged from Milestone 19: the right table is the build side, and aggregation does not add a pair buffer. Checksums for square matched `COUNT(*)` are 100, 1,000, 4,000, and 10,000. Square matched `SUM`/`AVG`/`MIN`/`MAX` checksums are 5,150; 501,500; 8,006,000; and 50,015,000.

## Milestone 21 INNER JOIN schema check

Release profile `profile_milestone21`, 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes and a row vector header is 24 bytes. The statement is `SELECT u.id, o.amount FROM users u JOIN orders o ON u.id = o.user_id`. User ids are `0..users`. An order id `n` stores `user_id = n % user_mod` and `amount = NULL` when `n` is even, otherwise `n % 5`. `equal` uses `user_mod = users`. `duplicates` uses `user_mod = 10`. `build_outer` uses `users = rows / 100` and `orders = rows`, so the hash table is built from the outer table. `build_inner` uses `orders = rows / 100`. The index rows are the same data with `CREATE INDEX` on `orders(user_id)` and the test forcing the index probe.

`check` is the production path, which walks each input once for row width and then once per `ON` column before hashing or probing. `skip` is the same binary with that walk disabled. Both returned the same checksum and the same row count. The checksum is an independent sum of the matched user id and the non-NULL amount. It is not taken from the hash table. Square `equal` checksums are 5,050; 500,500; 8,002,000; and 50,005,000. `hits` is that match count. `hash_bytes` is the existing position-and-group estimate for the hash table. It is not process RSS, and the schema walk does not add a pair buffer. The walk allocates the column-index list and the declared-type vectors. Overhead is `check` warm minus `skip` warm. A negative number means the checked sample was faster. That is ordinary timer noise, not a speedup from the extra walk.

| Strategy | Shape | Users | Orders | Hits | Hash bytes | Check cold | Check warm | Skip cold | Skip warm | Overhead |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| HashJoin | equal | 100 | 100 | 100 | 7,200 | 52 µs | 31 µs | 28 µs | 29 µs | 2 µs |
| HashJoin | duplicates | 100 | 100 | 100 | 1,440 | 25 µs | 24 µs | 22 µs | 22 µs | 2 µs |
| HashJoin | build_outer | 1 | 100 | 100 | 72 | 31 µs | 16 µs | 16 µs | 17 µs | -1 µs |
| HashJoin | build_inner | 100 | 1 | 1 | 72 | 13 µs | 12 µs | 11 µs | 11 µs | 1 µs |
| IndexNestedLoopJoin | equal | 100 | 100 | 100 | 0 | 226 µs | 117 µs | 110 µs | 111 µs | 6 µs |
| IndexNestedLoopJoin | duplicates | 100 | 100 | 100 | 0 | 225 µs | 143 µs | 146 µs | 142 µs | 1 µs |
| HashJoin | equal | 1,000 | 1,000 | 1,000 | 72,000 | 271 µs | 241 µs | 237 µs | 235 µs | 6 µs |
| HashJoin | duplicates | 1,000 | 1,000 | 1,000 | 8,640 | 167 µs | 151 µs | 129 µs | 131 µs | 20 µs |
| HashJoin | build_outer | 10 | 1,000 | 1,000 | 720 | 127 µs | 95 µs | 93 µs | 110 µs | -15 µs |
| HashJoin | build_inner | 1,000 | 10 | 10 | 720 | 35 µs | 34 µs | 32 µs | 32 µs | 2 µs |
| IndexNestedLoopJoin | equal | 1,000 | 1,000 | 1,000 | 0 | 1,624 µs | 1,232 µs | 1,129 µs | 992 µs | 240 µs |
| IndexNestedLoopJoin | duplicates | 1,000 | 1,000 | 1,000 | 0 | 1,914 µs | 1,442 µs | 1,419 µs | 1,268 µs | 174 µs |
| HashJoin | equal | 4,000 | 4,000 | 4,000 | 288,000 | 625 µs | 559 µs | 660 µs | 529 µs | 30 µs |
| HashJoin | duplicates | 4,000 | 4,000 | 4,000 | 32,640 | 413 µs | 362 µs | 336 µs | 328 µs | 34 µs |
| HashJoin | build_outer | 40 | 4,000 | 4,000 | 2,880 | 289 µs | 242 µs | 243 µs | 242 µs | 0 µs |
| HashJoin | build_inner | 4,000 | 40 | 40 | 2,880 | 92 µs | 90 µs | 81 µs | 85 µs | 5 µs |
| IndexNestedLoopJoin | equal | 4,000 | 4,000 | 4,000 | 0 | 4,205 µs | 3,160 µs | 2,920 µs | 2,912 µs | 248 µs |
| IndexNestedLoopJoin | duplicates | 4,000 | 4,000 | 4,000 | 0 | 5,500 µs | 4,529 µs | 4,227 µs | 4,294 µs | 235 µs |
| HashJoin | equal | 10,000 | 10,000 | 10,000 | 720,000 | 1,304 µs | 1,201 µs | 1,156 µs | 1,171 µs | 30 µs |
| HashJoin | duplicates | 10,000 | 10,000 | 10,000 | 80,640 | 842 µs | 778 µs | 748 µs | 751 µs | 27 µs |
| HashJoin | build_outer | 100 | 10,000 | 10,000 | 7,200 | 621 µs | 579 µs | 564 µs | 551 µs | 28 µs |
| HashJoin | build_inner | 10,000 | 100 | 100 | 7,200 | 268 µs | 243 µs | 260 µs | 234 µs | 9 µs |
| IndexNestedLoopJoin | equal | 10,000 | 10,000 | 10,000 | 0 | 9,994 µs | 7,837 µs | 7,817 µs | 7,835 µs | 2 µs |
| IndexNestedLoopJoin | duplicates | 10,000 | 10,000 | 10,000 | 0 | 13,558 µs | 11,551 µs | 11,470 µs | 11,418 µs | 133 µs |

On the 10,000 by 10,000 hash join the schema walk added 30 µs to a 1,201 µs warm run. The same shape's index probe differed by 2 µs. Several smaller shapes were faster with the walk enabled, including -15 µs on the 10 by 1,000 hash join. The 240 µs and 248 µs index gaps at 1,000 and 4,000 do not continue at 10,000, so they are not a stable cost of the walk. The hash table size is unchanged from the earlier estimate. Valid rows stay on the planned path.

## Milestone 22 DISTINCT aggregates over LEFT JOIN

Release profile `profile_milestone22`, 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes, `AccValue` is 48 bytes, and `HashMap<u64, Vec<Value>>` is 48 bytes. Both queries run on the same inserted tables. The ordinary query is `COUNT(*)`, `COUNT(o.amount)`, `SUM(o.amount)`, `AVG(o.amount)`. The distinct query is `COUNT(DISTINCT o.amount)`, `SUM(DISTINCT o.amount)`, `AVG(DISTINCT o.amount)`. User ids are `0..rows` and names are one letter. An order's `user_id` and `amount` depend on the shape: `matched` uses `id % rows` and `id % 97`, with NULL amounts when `id % 11 == 0`; `few` uses amounts `id % 3`; `duplicates` uses `user_id = id % 10` and amounts `id % 5`, with NULL when `id % 4 == 0`; `none` stores `user_id = -1`; `nulls` matches every user and stores NULL amounts. There is no `GROUP BY`, so the result is one scalar group. `hits` counts orders whose `user_id` is in `0..rows`. `null-extended` counts left rows with no such order. `inputs` is `hits + null-extended`. The nested loop examines `users × orders` pairs. The hash path builds the right table; this profile does not count its probes. Nested times are omitted where the run was not performed. Checksums are independent sums of the result cells, including a locally reduced average. They matched the hash path and, where it ran, the nested path.

`ordinary_acc_bytes` is four accumulator values. `distinct_bytes` is three accumulator values, three stored copies of each unique amount, and three map headers. It is not process RSS and does not include hash-bucket growth. A `HashMap` that cannot grow aborts the process.

| Shape | Rows | Hits | Null-extended | Inputs | Uniques | Ordinary acc | Distinct bytes | Ord hash cold | Ord hash warm | Dist hash cold | Dist hash warm | Ord nested cold | Ord nested warm | Dist nested cold | Dist nested warm | Ord checksum | Dist checksum |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| matched | 100 | 100 | 0 | 100 | 89 | 192 | 8,832 | 127 µs | 54 µs | 112 µs | 72 µs | 103 µs | 123 µs | 165 µs | 159 µs | 8,802 | 8,698 |
| few | 100 | 100 | 0 | 100 | 3 | 192 | 576 | 43 µs | 32 µs | 37 µs | 35 µs | 96 µs | 97 µs | 118 µs | 116 µs | 498 | 8 |
| duplicates | 100 | 100 | 90 | 190 | 5 | 192 | 768 | 34 µs | 30 µs | 32 µs | 31 µs | 98 µs | 97 µs | 98 µs | 98 µs | 418 | 18 |
| none | 100 | 0 | 100 | 100 | 0 | 192 | 288 | 28 µs | 26 µs | 22 µs | 22 µs | 93 µs | 92 µs | 90 µs | 90 µs | 100 | 0 |
| nulls | 100 | 100 | 0 | 100 | 0 | 192 | 288 | 31 µs | 29 µs | 28 µs | 27 µs | 95 µs | 95 µs | 108 µs | 111 µs | 100 | 0 |
| matched | 1,000 | 1,000 | 0 | 1,000 | 97 | 192 | 9,600 | 189 µs | 172 µs | 248 µs | 280 µs | 7,972 µs | 7,342 µs | 6,745 µs | 6,729 µs | 59,132 | 4,802 |
| few | 1,000 | 1,000 | 0 | 1,000 | 3 | 192 | 576 | 159 µs | 161 µs | 182 µs | 176 µs | 6,508 µs | 6,766 µs | 7,001 µs | 6,682 µs | 4,998 | 8 |
| duplicates | 1,000 | 1,000 | 990 | 1,990 | 5 | 192 | 768 | 141 µs | 133 µs | 130 µs | 140 µs | 6,919 µs | 6,701 µs | 6,548 µs | 6,609 µs | 4,243 | 18 |
| none | 1,000 | 0 | 1,000 | 1,000 | 0 | 192 | 288 | 103 µs | 91 µs | 75 µs | 74 µs | 6,598 µs | 6,641 µs | 6,443 µs | 6,809 µs | 1,000 | 0 |
| nulls | 1,000 | 1,000 | 0 | 1,000 | 0 | 192 | 288 | 169 µs | 153 µs | 127 µs | 124 µs | 6,468 µs | 6,693 µs | 6,630 µs | 6,644 µs | 1,000 | 0 |
| matched | 4,000 | 4,000 | 0 | 4,000 | 97 | 192 | 9,600 | 972 µs | 590 µs | 702 µs | 713 µs | 104,680 µs | 104,735 µs | 104,839 µs | 105,611 µs | 196,205 | 4,802 |
| few | 4,000 | 4,000 | 0 | 4,000 | 3 | 192 | 576 | 622 µs | 618 µs | 826 µs | 684 µs | 105,377 µs | 106,485 µs | 106,006 µs | 107,262 µs | 19,998 | 8 |
| duplicates | 4,000 | 4,000 | 3,990 | 7,990 | 5 | 192 | 768 | 512 µs | 494 µs | 516 µs | 476 µs | 105,928 µs | 104,828 µs | 106,829 µs | 104,166 µs | 16,993 | 18 |
| none | 4,000 | 0 | 4,000 | 4,000 | 0 | 192 | 288 | 328 µs | 307 µs | 256 µs | 276 µs | 107,627 µs | 105,326 µs | 104,151 µs | 104,733 µs | 4,000 | 0 |
| nulls | 4,000 | 4,000 | 0 | 4,000 | 0 | 192 | 288 | 552 µs | 521 µs | 547 µs | 476 µs | 104,510 µs | 105,195 µs | 104,886 µs | 104,527 µs | 4,000 | 0 |
| matched | 10,000 | 10,000 | 0 | 10,000 | 97 | 192 | 9,600 | 1,796 µs | 1,499 µs | 1,712 µs | 1,770 µs | 662,741 µs | 659,336 µs | 670,233 µs | 669,491 µs | 499,599 | 4,802 |
| few | 10,000 | 10,000 | 0 | 10,000 | 3 | 192 | 576 | 1,603 µs | 1,518 µs | 1,916 µs | 1,779 µs | — | — | — | — | 49,998 | 8 |
| duplicates | 10,000 | 10,000 | 9,990 | 19,990 | 5 | 192 | 768 | 1,246 µs | 1,257 µs | 1,157 µs | 1,200 µs | — | — | — | — | 42,493 | 18 |
| none | 10,000 | 0 | 10,000 | 10,000 | 0 | 192 | 288 | 818 µs | 762 µs | 691 µs | 643 µs | — | — | — | — | 10,000 | 0 |
| nulls | 10,000 | 10,000 | 0 | 10,000 | 0 | 192 | 288 | 1,552 µs | 1,404 µs | 1,205 µs | 1,232 µs | — | — | — | — | 10,000 | 0 |

At 10,000 by 10,000 matched rows, the ordinary hash warm time is 1,499 µs and the nested warm time is 659,336 µs, 439.9×. The distinct hash warm time is 1,770 µs and the nested warm time is 669,491 µs, 378.2×. The nested loop still examines 100,000,000 pairs. Square matched ordinary checksums are 8,802; 59,132; 196,205; and 499,599. Square matched distinct checksums are 8,698; 4,802; 4,802; and 4,802. The distinct checksum stops changing once every `id % 97` residue has been seen.

The distinct query is not uniformly slower than the ordinary query. At 10,000 duplicates the distinct hash warm time is 1,200 µs and the ordinary hash warm time is 1,257 µs. At 10,000 unmatched rows (`none`) those times are 643 µs and 762 µs. Three distinct amounts and 97 distinct amounts do not separate the 10,000 hash times by more than a few hundred microseconds, while the distinct-set estimate grows from 576 bytes to 9,600 bytes. NULL amounts (`nulls`) still match every left row, so that hash run stays near the matched run. These samples do not support a claim that distinct admission dominates the join.

## Milestone 23 SELECT DISTINCT over LEFT JOIN

Release profile `profile_milestone23`, 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes. The three queries share each inserted table. `plain` is `SELECT u.name, o.amount`. `distinct` is `SELECT DISTINCT u.name, o.amount`. `limit` is that distinct query with `ORDER BY u.name ASC, o.amount ASC LIMIT 10`. User ids are `0..users`. An order follows the Milestone 22 shapes, with `user_id = id % users` for `matched` and `few`. `hits` counts ON-true orders. `null-extended` counts left rows with no such order. `inputs` is the logical row count. `nested candidates` is `users × orders`, the comparisons the nested loop performs. The hash path builds the right table and does not publish a probe counter. Nested times are omitted where the run was not performed. `distinct bytes` estimates one stored tuple per unique projection, its hash entry, and one text byte per name. `join bytes` is 0: the distinct path does not buffer pairs. Neither figure is process RSS. A `HashMap` that cannot grow aborts the process. Checksums are independent sums of the projected cells. They matched the hash path and, where it ran, the nested path.

| Shape | Users | Orders | Hits | Null-extended | Inputs | Uniques | Distinct bytes | Plain hash warm | Distinct hash warm | Limit hash warm | Plain nested warm | Distinct nested warm | Limit nested warm | Plain checksum | Distinct checksum | Limit checksum |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| matched | 100 | 100 | 100 | 0 | 100 | 98 | 12,642 | 32 µs | 35 µs | 42 µs | 105 µs | 95 µs | 100 µs | 4,361 | 4,359 | 450 |
| few | 100 | 100 | 100 | 0 | 100 | 24 | 3,096 | 21 µs | 27 µs | 31 µs | 95 µs | 91 µs | 90 µs | 199 | 48 | 19 |
| duplicates | 100 | 100 | 100 | 90 | 190 | 18 | 2,322 | 21 µs | 29 µs | 32 µs | 83 µs | 91 µs | 94 µs | 340 | 38 | 23 |
| none | 100 | 100 | 0 | 100 | 100 | 8 | 1,032 | 16 µs | 22 µs | 24 µs | 80 µs | 85 µs | 87 µs | 100 | 8 | 8 |
| nulls | 100 | 100 | 100 | 0 | 100 | 8 | 1,032 | 21 µs | 25 µs | 27 µs | 83 µs | 85 µs | 132 µs | 100 | 8 | 8 |
| matched | 1,000 | 1,000 | 1,000 | 0 | 1,000 | 734 | 94,686 | 141 µs | 244 µs | 305 µs | 7,181 µs | 7,521 µs | 7,345 µs | 43,690 | 35,461 | 55 |
| few | 1,000 | 1,000 | 1,000 | 0 | 1,000 | 24 | 3,096 | 137 µs | 167 µs | 179 µs | 7,192 µs | 7,225 µs | 7,207 µs | 1,999 | 48 | 19 |
| duplicates | 1,000 | 1,000 | 1,000 | 990 | 1,990 | 18 | 2,322 | 146 µs | 189 µs | 190 µs | 6,936 µs | 7,197 µs | 7,175 µs | 3,490 | 38 | 23 |
| none | 1,000 | 1,000 | 0 | 1,000 | 1,000 | 8 | 1,032 | 85 µs | 116 µs | 119 µs | 6,927 µs | 7,058 µs | 7,309 µs | 1,000 | 8 | 8 |
| nulls | 1,000 | 1,000 | 1,000 | 0 | 1,000 | 8 | 1,032 | 158 µs | 178 µs | 163 µs | 7,155 µs | 7,266 µs | 7,318 µs | 1,000 | 8 | 8 |
| matched | 4,000 | 4,000 | 4,000 | 0 | 4,000 | 784 | 101,136 | 588 µs | 740 µs | 875 µs | 114,306 µs | 115,135 µs | 124,793 µs | 177,784 | 38,032 | 55 |
| few | 4,000 | 4,000 | 4,000 | 0 | 4,000 | 24 | 3,096 | 590 µs | 724 µs | 775 µs | 114,713 µs | 114,591 µs | 114,234 µs | 7,999 | 48 | 19 |
| duplicates | 4,000 | 4,000 | 4,000 | 3,990 | 7,990 | 18 | 2,322 | 515 µs | 696 µs | 798 µs | 116,857 µs | 113,329 µs | 114,072 µs | 13,990 | 38 | 23 |
| none | 4,000 | 4,000 | 0 | 4,000 | 4,000 | 8 | 1,032 | 305 µs | 423 µs | 441 µs | 114,712 µs | 114,846 µs | 116,407 µs | 4,000 | 8 | 8 |
| nulls | 4,000 | 4,000 | 4,000 | 0 | 4,000 | 8 | 1,032 | 532 µs | 736 µs | 652 µs | 114,905 µs | 116,133 µs | 115,238 µs | 4,000 | 8 | 8 |
| matched | 10,000 | 10,000 | 10,000 | 0 | 10,000 | 784 | 101,136 | 1,400 µs | 1,810 µs | 1,845 µs | 715,496 µs | 731,256 µs | 738,961 µs | 446,000 | 38,032 | 55 |
| few | 10,000 | 10,000 | 10,000 | 0 | 10,000 | 24 | 3,096 | 1,344 µs | 1,608 µs | 1,632 µs | — | — | — | 19,999 | 48 | 19 |
| duplicates | 10,000 | 10,000 | 10,000 | 9,990 | 19,990 | 18 | 2,322 | 1,236 µs | 1,713 µs | 1,748 µs | — | — | — | 34,990 | 38 | 23 |
| none | 10,000 | 10,000 | 0 | 10,000 | 10,000 | 8 | 1,032 | 739 µs | 1,025 µs | 1,031 µs | — | — | — | 10,000 | 8 | 8 |
| nulls | 10,000 | 10,000 | 10,000 | 0 | 10,000 | 8 | 1,032 | 1,259 µs | 1,711 µs | 1,605 µs | — | — | — | 10,000 | 8 | 8 |
| matched | 100 | 4,000 | 4,000 | 0 | 4,000 | 784 | 101,136 | 251 µs | 542 µs | 574 µs | 3,123 µs | 3,413 µs | 3,615 µs | 177,784 | 38,032 | 55 |
| matched | 4,000 | 100 | 100 | 3,900 | 4,000 | 98 | 12,642 | 211 µs | 340 µs | 385 µs | 3,121 µs | 3,020 µs | 3,091 µs | 8,261 | 4,359 | 450 |

At 10,000 by 10,000 matched rows, plain hash warm is 1,400 µs and nested warm is 715,496 µs, 511.1×. Distinct hash warm is 1,810 µs and nested warm is 731,256 µs, 404.0×. The plain hash cold time is 2,275 µs and the distinct hash cold time is 2,195 µs. The nested loop examines 100,000,000 pairs. Square matched plain checksums are 4,361; 43,690; 177,784; and 446,000. Square matched distinct checksums are 4,359; 35,461; 38,032; and 38,032. The distinct checksum stops changing once all eight names and the `id % 97` residues, including NULL, have been seen: 784 tuples.

Distinct admission is visible and small next to the join. At 10,000 matched rows the distinct hash warm time is 410 µs above the plain query. Twenty-four unique tuples and 784 unique tuples differ by 202 µs at that size, while the estimate grows from 3,096 bytes to 101,136 bytes. The unmatched `none` hash run is the cheapest distinct sample at 10,000, 1,025 µs. `ORDER BY` plus `LIMIT 10` stays near the full distinct time because the scan still admits every tuple before the sort. These samples do not support a claim that the distinct set dominates a hash left join.

## Milestone 24 index nested-loop LEFT JOIN

Release profile `profile_milestone24`, rerun 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes. Hash times are taken before `CREATE INDEX`. Index times force the probe on that index, including sizes the 64× rule would hash. Nested times force the loop. A zero nested time was not run. `probes` counts left rows with a non-NULL integer key: one B+ tree lookup each. `entries` counts right rows stored under those keys, before the residual `ON`. Every returned entry is one `ON` comparison, so the `ON` evaluation count equals `entries`. `nested candidates` is `users × orders`, which is a different count. `hash bytes` estimates the right-side hash table. `index bytes` is 0: the probe does not keep a pair buffer or a hash table. Neither figure is process RSS, and neither includes the on-disk tree. Checksums matched across hash, index, and, where it ran, the nested loop.

| Shape | Users | Orders | Probes | Entries | Hash bytes | Plain hash warm | Plain index warm | Plain nested warm | Distinct hash warm | Distinct index warm | Plain checksum |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| matched | 100 | 100 | 100 | 100 | 7,200 | 26 µs | 111 µs | 125 µs | 37 µs | 80 µs | 4,361 |
| none | 100 | 100 | 100 | 0 | 864 | 17 µs | 68 µs | 85 µs | 22 µs | 73 µs | 100 |
| duplicates | 100 | 100 | 100 | 100 | 1,440 | 48 µs | 140 µs | 86 µs | 71 µs | 164 µs | 390 |
| selective | 100 | 100 | 100 | 1 | 928 | 38 µs | 131 µs | 185 µs | 48 µs | 142 µs | 100 |
| residual | 100 | 100 | 100 | 100 | 7,200 | 66 µs | 131 µs | 370 µs | 84 µs | 165 µs | 4,354 |
| matched | 1,000 | 1,000 | 1,000 | 1,000 | 72,000 | 339 µs | 887 µs | 7,430 µs | 589 µs | 1,243 µs | 43,690 |
| none | 1,000 | 1,000 | 1,000 | 0 | 8,064 | 99 µs | 1,188 µs | 6,766 µs | 136 µs | 1,230 µs | 1,000 |
| duplicates | 1,000 | 1,000 | 1,000 | 1,000 | 8,640 | 128 µs | 1,403 µs | 6,956 µs | 218 µs | 1,341 µs | 3,990 |
| selective | 1,000 | 1,000 | 1,000 | 10 | 8,128 | 109 µs | 1,149 µs | 6,891 µs | 142 µs | 1,152 µs | 1,089 |
| residual | 1,000 | 1,000 | 1,000 | 1,000 | 72,000 | 175 µs | 953 µs | 15,201 µs | 311 µs | 1,024 µs | 43,630 |
| matched | 4,000 | 4,000 | 4,000 | 4,000 | 288,000 | 589 µs | 3,144 µs | 107,887 µs | 813 µs | 3,247 µs | 177,784 |
| none | 4,000 | 4,000 | 4,000 | 0 | 32,064 | 382 µs | 4,316 µs | 108,536 µs | 471 µs | 4,314 µs | 4,000 |
| duplicates | 4,000 | 4,000 | 4,000 | 4,000 | 32,640 | 505 µs | 4,770 µs | 108,299 µs | 769 µs | 5,148 µs | 15,990 |
| selective | 4,000 | 4,000 | 4,000 | 40 | 32,128 | 407 µs | 5,090 µs | 107,820 µs | 520 µs | 4,601 µs | 4,366 |
| residual | 4,000 | 4,000 | 4,000 | 4,000 | 288,000 | 707 µs | 3,041 µs | 244,810 µs | 836 µs | 3,313 µs | 177,556 |
| matched | 10,000 | 10,000 | 10,000 | 10,000 | 720,000 | 1,333 µs | 8,492 µs | 685,743 µs | 1,682 µs | 9,463 µs | 446,000 |
| none | 10,000 | 10,000 | 10,000 | 0 | 80,064 | 779 µs | 12,160 µs | — | 1,075 µs | 12,361 µs | 10,000 |
| duplicates | 10,000 | 10,000 | 10,000 | 10,000 | 80,640 | 1,122 µs | 12,360 µs | — | 1,700 µs | 13,130 µs | 39,990 |
| selective | 10,000 | 10,000 | 10,000 | 100 | 80,128 | 770 µs | 11,717 µs | — | 1,122 µs | 12,035 µs | 10,909 |
| residual | 10,000 | 10,000 | 10,000 | 10,000 | 720,000 | 1,409 µs | 8,901 µs | — | 1,838 µs | 10,033 µs | 445,432 |
| matched | 100 | 10,000 | 100 | 10,000 | 86,400 | 681 µs | 750 µs | 7,035 µs | 1,136 µs | 1,161 µs | 446,000 |
| matched | 10,000 | 100 | 10,000 | 100 | 7,200 | 525 µs | 5,812 µs | 6,923 µs | 1,002 µs | 6,055 µs | 14,261 |

At 10,000 by 10,000 matched rows, plain hash warm is 1,333 µs, plain index warm is 8,492 µs, and plain nested warm is 685,743 µs. The nested loop is 514.4× the hash and 80.8× the index. The index is 6.4× the hash. Plain hash cold is 1,364 µs and plain index cold is 10,539 µs. The aggregate warm times are 1,460 µs, 8,702 µs, and 690,447 µs. The distinct `ORDER BY` plus `LIMIT 10` warm times are 1,728 µs, 9,064 µs, and 687,710 µs. The index makes 10,000 probes and visits 10,000 entries, and those 10,000 entries are the `ON` comparisons. The nested loop examines 100,000,000 pairs. Square matched plain checksums are 4,361; 43,690; 177,784; and 446,000.

The index is not uniformly faster than the hash. Equal sizes stay on the hash: at 10,000 by 10,000 the hash warm time is lower for every shape in this run. At 10,000 by 100, outside the size rule, hash warm is 525 µs and index warm is 5,812 µs. That is 10,000 probes visiting 100 entries.

The 100 by 10,000 case is inside the size rule: 100 probes visit 10,000 entries. One sample in the table has hash warm 681 µs and index warm 750 µs. Seven fresh databases, each reporting the median of five warm runs, gave hash medians 656, 706, 708, 781, 834, 906, and 1,109 µs, and index medians 755, 771, 804, 809, 827, 834, and 882 µs. The median of those medians is 781 µs for the hash and 809 µs for the index. The index was faster on 4 of the 7 databases and slower on 3. The ranges overlap. This does not support treating the index as faster than the hash at 100 by 10,000. It does support keeping the hash when the right table is not much larger than the left, and it does not support replacing every hash left join with an index probe.

## Milestone 25 indexed UPDATE and DELETE

Release profile `profile_milestone25`, rerun 15 Nov 2026 after the heap equality check. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes. Each size loads `id` from 0 through `rows - 1`, name `n{id}`, `active` TRUE, and `bucket = id % 10`, then creates `idx_users_bucket` and `idx_users_id` in that catalog order. The index database uses the mutation planner, including the heap walk that requires every row with the chosen integer to have a posting. The scan database runs the same SQL with the heap scan forced. The checksum is `SELECT id, name, active, bucket` after the untimed statement and, where the workload has one, its restore. The two databases matched on every row below. Loading the tables is outside the timer.

Below 100,000 rows there are six timed samples. At 100,000 there are three. Cold is the first sample. Warm is the median of the rest: the middle of five, or the upper of two. `point`, `duplicates`, and `residual` assign `name`. The untimed statement assigns `'n'`. Timed samples alternate `'m'` and `'n'`, so every timed sample changes a cell and writes the WAL. `key` sets `id = -1` and then restores `id = 1` outside the timer. `delete_one` deletes `id = 1` and reinserts that row outside the timer. `delete_many` deletes `bucket = 1` (10% of the rows) and reinserts those rows outside the timer. `miss` matches nothing.

`probe`, `validate`, `filter`, `stage`, and `apply` come from that untimed index execution, not from the timed median. `probe` is the B+ tree lookup. `validate` is the heap walk that builds the equality set and compares it with the index. `filter` is the original `WHERE` on that set. `stage` builds the replacement. `apply` is only the in-memory `rewrite_all` or `retain_indexes`. `discover` in the profile log is `probe + validate + filter`. `staged_bytes` is `modified * 8 + staged_rows * 4 * 32`: one `u64` per matched row id, plus the staged image at 32 bytes per cell. `UPDATE` stages every heap row. `DELETE` stages the survivors. The equality walk does not copy rows. It keeps one `usize` per matching position until the comparison finishes. None of these figures is process RSS.

`wal` is WAL write, WAL sync, database write, database sync, and WAL clear on the indexed database. `publish` is `Editor::apply`, which includes the heap compare and index maintenance. `compare` is the `same_values` time inside that apply. Index maintenance is not a separate timer; for an `UPDATE`, `publish - compare` is the remainder and includes the changed record plus any index edit. A `DELETE` takes the unlink path, so `compare` and `compares` stay 0 and `publish` is the unlink plus index maintenance. `compares` is the last indexed sample. An `UPDATE` compares every heap row, including a miss that writes nothing.

| Workload | Rows | Index cold | Index warm | Scan cold | Scan warm | WAL warm | Publish warm | Compare warm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| point | 100 | 11,575 µs | 12,008 µs | 11,050 µs | 10,048 µs | 11,443 µs | 277 µs | 102 µs |
| miss | 100 | 99 µs | 83 µs | 87 µs | 79 µs | 0 µs | 30 µs | 21 µs |
| duplicates | 100 | 10,815 µs | 12,013 µs | 9,837 µs | 10,984 µs | 11,365 µs | 294 µs | 91 µs |
| residual | 100 | 10,804 µs | 11,000 µs | 11,112 µs | 11,088 µs | 10,489 µs | 230 µs | 92 µs |
| key | 100 | 11,921 µs | 9,022 µs | 8,924 µs | 10,108 µs | 8,515 µs | 285 µs | 89 µs |
| delete_one | 100 | 12,963 µs | 12,022 µs | 12,841 µs | 11,947 µs | 11,249 µs | 417 µs | 0 µs |
| delete_many | 100 | 12,933 µs | 12,288 µs | 13,039 µs | 11,996 µs | 11,500 µs | 435 µs | 0 µs |
| point | 1,000 | 12,757 µs | 12,926 µs | 11,952 µs | 11,836 µs | 10,820 µs | 956 µs | 743 µs |
| miss | 1,000 | 984 µs | 456 µs | 452 µs | 450 µs | 0 µs | 176 µs | 113 µs |
| duplicates | 1,000 | 9,810 µs | 11,078 µs | 11,048 µs | 12,911 µs | 9,126 µs | 1,680 µs | 654 µs |
| residual | 1,000 | 12,598 µs | 12,914 µs | 12,055 µs | 12,205 µs | 11,354 µs | 887 µs | 683 µs |
| key | 1,000 | 13,046 µs | 13,991 µs | 13,032 µs | 13,900 µs | 11,386 µs | 995 µs | 664 µs |
| delete_one | 1,000 | 11,989 µs | 13,113 µs | 11,455 µs | 13,012 µs | 11,355 µs | 620 µs | 0 µs |
| delete_many | 1,000 | 13,020 µs | 13,920 µs | 12,993 µs | 13,170 µs | 11,358 µs | 1,547 µs | 0 µs |
| point | 10,000 | 15,913 µs | 17,022 µs | 16,817 µs | 17,919 µs | 9,980 µs | 4,941 µs | 4,489 µs |
| miss | 10,000 | 2,890 µs | 2,872 µs | 3,022 µs | 2,913 µs | 0 µs | 1,141 µs | 732 µs |
| duplicates | 10,000 | 29,091 µs | 28,016 µs | 25,872 µs | 27,976 µs | 11,002 µs | 11,475 µs | 4,284 µs |
| residual | 10,000 | 16,026 µs | 16,800 µs | 17,033 µs | 17,080 µs | 9,695 µs | 4,921 µs | 4,466 µs |
| key | 10,000 | 17,104 µs | 17,974 µs | 15,804 µs | 16,959 µs | 10,548 µs | 5,245 µs | 4,598 µs |
| delete_one | 10,000 | 13,059 µs | 14,170 µs | 15,027 µs | 15,097 µs | 10,499 µs | 906 µs | 0 µs |
| delete_many | 10,000 | 24,876 µs | 23,931 µs | 23,988 µs | 24,059 µs | 10,768 µs | 9,218 µs | 0 µs |
| point | 100,000 | 75,998 µs | 76,878 µs | 75,191 µs | 74,061 µs | 10,749 µs | 47,188 µs | 43,834 µs |
| miss | 100,000 | 31,276 µs | 31,297 µs | 31,990 µs | 32,726 µs | 0 µs | 12,093 µs | 7,976 µs |
| duplicates | 100,000 | 187,950 µs | 187,826 µs | 183,442 µs | 183,723 µs | 14,774 µs | 115,422 µs | 43,599 µs |
| residual | 100,000 | 74,597 µs | 77,898 µs | 79,551 µs | 76,550 µs | 10,781 µs | 47,205 µs | 43,657 µs |
| key | 100,000 | 76,440 µs | 77,103 µs | 76,836 µs | 75,282 µs | 10,756 µs | 46,413 µs | 42,052 µs |
| delete_one | 100,000 | 32,944 µs | 34,327 µs | 34,809 µs | 34,083 µs | 9,561 µs | 2,971 µs | 0 µs |
| delete_many | 100,000 | 306,258 µs | 298,810 µs | 295,015 µs | 294,386 µs | 13,669 µs | 243,863 µs | 0 µs |

| Workload | Rows | Probe | Validate | Filter | Stage | Apply | Staged bytes | Checksum |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| point | 100 | 75 µs | 0 µs | 0 µs | 21 µs | 4 µs | 12,808 | 5,789 |
| miss | 100 | 56 µs | 0 µs | 0 µs | 6 µs | 4 µs | 12,800 | 5,790 |
| duplicates | 100 | 47 µs | 0 µs | 1 µs | 10 µs | 4 µs | 12,880 | 5,771 |
| residual | 100 | 47 µs | 0 µs | 1 µs | 8 µs | 4 µs | 12,808 | 5,789 |
| key | 100 | 44 µs | 0 µs | 1 µs | 7 µs | 4 µs | 12,808 | 5,788 |
| delete_one | 100 | 54 µs | 0 µs | 1 µs | 5 µs | 12 µs | 12,680 | 5,785 |
| delete_many | 100 | 59 µs | 1 µs | 1 µs | 5 µs | 10 µs | 11,600 | 5,281 |
| point | 1,000 | 83 µs | 2 µs | 1 µs | 71 µs | 40 µs | 128,008 | 508,889 |
| miss | 1,000 | 76 µs | 1 µs | 0 µs | 56 µs | 38 µs | 128,000 | 508,890 |
| duplicates | 1,000 | 59 µs | 1 µs | 2 µs | 47 µs | 16 µs | 128,800 | 508,601 |
| residual | 1,000 | 82 µs | 1 µs | 1 µs | 71 µs | 33 µs | 128,008 | 508,889 |
| key | 1,000 | 118 µs | 1 µs | 1 µs | 58 µs | 36 µs | 128,008 | 508,888 |
| delete_one | 1,000 | 95 µs | 3 µs | 1 µs | 29 µs | 117 µs | 127,880 | 508,885 |
| delete_many | 1,000 | 90 µs | 3 µs | 6 µs | 28 µs | 100 µs | 116,000 | 458,701 |
| point | 10,000 | 59 µs | 13 µs | 0 µs | 278 µs | 182 µs | 1,280,008 | 50,098,889 |
| miss | 10,000 | 64 µs | 16 µs | 0 µs | 247 µs | 186 µs | 1,280,000 | 50,098,890 |
| duplicates | 10,000 | 292 µs | 23 µs | 37 µs | 379 µs | 198 µs | 1,288,000 | 50,095,001 |
| residual | 10,000 | 75 µs | 15 µs | 0 µs | 290 µs | 175 µs | 1,280,008 | 50,098,889 |
| key | 10,000 | 61 µs | 10 µs | 0 µs | 276 µs | 184 µs | 1,280,008 | 50,098,888 |
| delete_one | 10,000 | 62 µs | 15 µs | 0 µs | 61 µs | 532 µs | 1,279,880 | 50,098,885 |
| delete_many | 10,000 | 290 µs | 16 µs | 17 µs | 86 µs | 452 µs | 1,160,000 | 45,096,001 |
| point | 100,000 | 100 µs | 254 µs | 0 µs | 3,627 µs | 1,938 µs | 12,800,008 | 5,001,088,889 |
| miss | 100,000 | 108 µs | 309 µs | 0 µs | 2,345 µs | 2,044 µs | 12,800,000 | 5,001,088,890 |
| duplicates | 100,000 | 3,171 µs | 442 µs | 277 µs | 3,854 µs | 1,860 µs | 12,880,000 | 5,001,040,001 |
| residual | 100,000 | 555 µs | 307 µs | 1 µs | 2,704 µs | 2,571 µs | 12,800,008 | 5,001,088,889 |
| key | 100,000 | 98 µs | 173 µs | 0 µs | 2,695 µs | 2,049 µs | 12,800,008 | 5,001,088,888 |
| delete_one | 100,000 | 126 µs | 448 µs | 1 µs | 523 µs | 5,570 µs | 12,799,880 | 5,001,088,885 |
| delete_many | 100,000 | 3,133 µs | 503 µs | 290 µs | 948 µs | 5,165 µs | 11,600,000 | 4,501,050,001 |

At 100,000 rows a point update is 76,878 µs indexed and 74,061 µs scanned. The probe is 100 µs and the heap equality check is 254 µs. The WAL warm time is 10,749 µs. Publish warm is 47,188 µs, of which the heap compare is 43,834 µs, and that compare visits all 100,000 rows. Staging the replacement is 3,627 µs. A miss writes no WAL: indexed warm 31,297 µs, scanned warm 32,726 µs, probe 108 µs, validate 309 µs. Changing the indexed key is 77,103 µs indexed and 75,282 µs scanned. The index edit sits in the few milliseconds of publish that remain after the compare.

Deleting one row at 100,000 is 34,327 µs indexed and 34,083 µs scanned. The value compare is 0. Publish warm is 2,971 µs, the WAL warm time is 9,561 µs, and the equality check is 448 µs. Deleting the 10,000 rows with `bucket = 1` is 298,810 µs indexed and 294,386 µs scanned. Publish warm is 243,863 µs and the WAL warm time is 13,669 µs. The probe for those 10,000 candidates is 3,133 µs and the equality check is 503 µs. Updating the same 10,000 rows is 187,826 µs indexed and 183,723 µs scanned.

The equality check is visible and small next to publish and the WAL. At 100,000 rows it stays under 510 µs on every workload in this run. The index and the forced scan stay within a few percent. This run does not support a claim that indexed candidate selection makes `UPDATE` or `DELETE` faster. The statement still stages a full replacement, and the WAL plus the publish walk dominate both the probe and the completeness check. The staged image at 100,000 rows is 12,800,008 bytes for one changed row and 11,600,000 bytes after deleting 10,000 rows. Those figures are the estimate above, not process RSS.

## Milestone 26 selective UPDATE publishing

Release profile `profile_milestone26`, 15 Nov 2026. Apple M5, 17179869184 bytes of memory, `rustc 1.100.0 (0ef1bc386 2026-11-09)`. `Value` is 32 bytes. The table is the Milestone 25 table: `id` from 0 through `rows - 1`, name `n{id}`, `active` TRUE, `bucket = id % 10`, then `idx_users_bucket` and `idx_users_id`. One database is built per size and copied. The selective database publishes only the matched row ids. The full database runs the same SQL through the full-rewrite guard, which still builds a replacement of every row and compares every stored value. Checksums of `SELECT id, name, active, bucket` matched after the untimed statement. Loading is outside the timer.

Below 100,000 rows there are six timed samples. At 100,000 there are three. Cold is the first sample. Warm is the median of the rest. `one`, `ten`, `many`, and `duplicates` assign `name`, alternating `'m'` and `'n'` after an untimed `'n'`, so every timed sample writes. `fixed` assigns `active = FALSE` before the timer, so its cold sample assigns `FALSE` again and can skip the write. Its warm samples alternate `TRUE` and `FALSE` and do write. `key` sets `id = -1` and restores `id = 1` outside the timer. `grow` assigns a 200-character name and restores `n1`. `shrink` starts from that 200-character name, assigns `n`, and restores the long name outside the timer. `miss` matches nothing. `ten` is `id < 10`, a heap scan of exactly 10 rows. `many` is `active = TRUE`, a heap scan of every row. `duplicates` is `bucket = 1`, about 10% of the rows, through the index.

`probe`, `validate`, `filter`, `stage`, and `apply` are the untimed selective execution. `discover` in the log is `probe + validate + filter`. `staged_bytes` is `modified * 8 + staged_rows * 4 * 32`. On the selective path `staged_rows` is the match count. The full guard stages every heap row, so a one-row update of 100,000 rows is 12,800,008 bytes there and 136 bytes here. A miss is 12,800,000 bytes there and 0 here. An update of every row is 13,600,000 bytes on both. None of this is process RSS. The pre-statement undo still clones the table on both paths and is not included.

`wal` is WAL write, WAL sync, database write, database sync, and WAL clear. `publish` is the editor apply. `compare` is `same_values` inside that apply. `compares` is the last sample. WAL bytes and the heap, index, and other page counts were the same on both paths for every workload in this run. Other pages are page 0 and any catalog page. Frames are the sum. A name change dirties no index page. A key change does. Growing the text onto a new heap page adds a heap page. Shrinking it back fits the old slot and does not.

| Workload | Rows | Selective cold | Selective warm | Full cold | Full warm | WAL sel | WAL full | Publish sel | Publish full | Compare sel | Compare full |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| one | 100 | 10,653 µs | 10,988 µs | 11,028 µs | 12,016 µs | 10,602 µs | 11,433 µs | 185 µs | 341 µs | 39 µs | 129 µs |
| miss | 100 | 53 µs | 24 µs | 69 µs | 66 µs | 0 µs | 0 µs | 0 µs | 23 µs | 0 µs | 16 µs |
| ten | 100 | 10,935 µs | 10,986 µs | 10,024 µs | 11,944 µs | 10,605 µs | 11,327 µs | 225 µs | 352 µs | 53 µs | 130 µs |
| many | 100 | 11,695 µs | 11,839 µs | 12,814 µs | 11,271 µs | 11,206 µs | 10,638 µs | 360 µs | 359 µs | 95 µs | 98 µs |
| key | 100 | 11,954 µs | 11,919 µs | 12,960 µs | 12,911 µs | 11,424 µs | 12,295 µs | 230 µs | 292 µs | 38 µs | 90 µs |
| fixed | 100 | 151 µs | 11,774 µs | 290 µs | 10,968 µs | 11,385 µs | 10,511 µs | 167 µs | 227 µs | 37 µs | 89 µs |
| grow | 100 | 9,949 µs | 11,833 µs | 9,969 µs | 10,933 µs | 11,235 µs | 10,502 µs | 257 µs | 233 µs | 34 µs | 84 µs |
| shrink | 100 | 11,062 µs | 11,164 µs | 12,012 µs | 11,125 µs | 10,776 µs | 10,582 µs | 229 µs | 280 µs | 46 µs | 125 µs |
| duplicates | 100 | 12,868 µs | 11,978 µs | 11,064 µs | 11,962 µs | 11,445 µs | 11,252 µs | 269 µs | 303 µs | 72 µs | 95 µs |
| one | 1,000 | 12,345 µs | 10,062 µs | 11,044 µs | 11,852 µs | 9,481 µs | 10,214 µs | 193 µs | 863 µs | 38 µs | 660 µs |
| miss | 1,000 | 137 µs | 122 µs | 688 µs | 662 µs | 0 µs | 0 µs | 1 µs | 270 µs | 0 µs | 200 µs |
| ten | 1,000 | 12,668 µs | 11,938 µs | 11,062 µs | 12,032 µs | 11,408 µs | 10,592 µs | 212 µs | 888 µs | 51 µs | 678 µs |
| many | 1,000 | 15,531 µs | 14,939 µs | 15,205 µs | 15,003 µs | 10,979 µs | 11,212 µs | 2,895 µs | 2,628 µs | 836 µs | 789 µs |
| key | 1,000 | 12,965 µs | 12,040 µs | 13,249 µs | 13,041 µs | 11,088 µs | 11,323 µs | 503 µs | 1,009 µs | 55 µs | 671 µs |
| fixed | 1,000 | 427 µs | 11,938 µs | 2,028 µs | 12,931 µs | 11,203 µs | 11,412 µs | 283 µs | 860 µs | 45 µs | 657 µs |
| grow | 1,000 | 12,999 µs | 12,040 µs | 13,090 µs | 13,063 µs | 11,297 µs | 11,350 µs | 285 µs | 996 µs | 35 µs | 731 µs |
| shrink | 1,000 | 10,936 µs | 11,943 µs | 13,109 µs | 12,937 µs | 11,360 µs | 11,359 µs | 191 µs | 890 µs | 37 µs | 688 µs |
| duplicates | 1,000 | 14,641 µs | 13,956 µs | 14,094 µs | 13,998 µs | 11,591 µs | 11,130 µs | 1,480 µs | 1,697 µs | 479 µs | 657 µs |
| one | 10,000 | 12,487 µs | 12,001 µs | 19,360 µs | 18,855 µs | 10,897 µs | 10,798 µs | 246 µs | 5,575 µs | 31 µs | 5,029 µs |
| miss | 10,000 | 536 µs | 527 µs | 2,872 µs | 2,733 µs | 0 µs | 0 µs | 3 µs | 1,085 µs | 0 µs | 754 µs |
| ten | 10,000 | 12,822 µs | 11,884 µs | 18,484 µs | 18,161 µs | 10,691 µs | 10,502 µs | 236 µs | 5,460 µs | 31 µs | 4,950 µs |
| many | 10,000 | 34,975 µs | 29,110 µs | 30,083 µs | 28,774 µs | 10,714 µs | 9,453 µs | 13,674 µs | 13,249 µs | 4,065 µs | 4,144 µs |
| key | 10,000 | 12,556 µs | 12,076 µs | 22,726 µs | 20,085 µs | 10,840 µs | 11,448 µs | 447 µs | 5,751 µs | 38 µs | 5,108 µs |
| fixed | 10,000 | 864 µs | 12,794 µs | 8,483 µs | 18,179 µs | 11,721 µs | 10,412 µs | 232 µs | 5,462 µs | 29 µs | 4,949 µs |
| grow | 10,000 | 11,555 µs | 12,016 µs | 22,682 µs | 19,069 µs | 10,633 µs | 10,883 µs | 378 µs | 5,786 µs | 34 µs | 5,201 µs |
| shrink | 10,000 | 11,641 µs | 12,075 µs | 23,606 µs | 18,977 µs | 10,699 µs | 11,101 µs | 339 µs | 5,539 µs | 41 µs | 5,005 µs |
| duplicates | 10,000 | 26,582 µs | 25,908 µs | 28,391 µs | 27,065 µs | 11,063 µs | 10,828 µs | 10,286 µs | 11,093 µs | 3,468 µs | 4,166 µs |
| one | 100,000 | 18,804 µs | 18,006 µs | 74,766 µs | 72,221 µs | 10,549 µs | 11,276 µs | 1,080 µs | 43,555 µs | 28 µs | 40,209 µs |
| miss | 100,000 | 6,490 µs | 6,065 µs | 29,031 µs | 29,485 µs | 0 µs | 0 µs | 27 µs | 11,352 µs | 0 µs | 8,017 µs |
| ten | 100,000 | 19,178 µs | 18,140 µs | 74,075 µs | 72,658 µs | 10,503 µs | 11,020 µs | 1,061 µs | 43,448 µs | 32 µs | 40,109 µs |
| many | 100,000 | 206,349 µs | 208,142 µs | 211,218 µs | 211,072 µs | 16,004 µs | 16,336 µs | 139,142 µs | 133,290 µs | 41,205 µs | 41,449 µs |
| key | 100,000 | 18,305 µs | 19,039 µs | 75,112 µs | 72,829 µs | 11,384 µs | 11,283 µs | 1,229 µs | 43,543 µs | 30 µs | 40,041 µs |
| fixed | 100,000 | 7,307 µs | 19,057 µs | 61,696 µs | 72,169 µs | 11,752 µs | 10,908 µs | 1,046 µs | 43,536 µs | 28 µs | 40,213 µs |
| grow | 100,000 | 18,846 µs | 19,177 µs | 73,438 µs | 73,929 µs | 11,501 µs | 12,009 µs | 1,301 µs | 43,849 µs | 33 µs | 40,411 µs |
| shrink | 100,000 | 19,787 µs | 20,141 µs | 73,795 µs | 72,878 µs | 12,300 µs | 10,330 µs | 1,102 µs | 43,800 µs | 30 µs | 40,470 µs |
| duplicates | 100,000 | 156,462 µs | 155,849 µs | 179,198 µs | 177,187 µs | 15,883 µs | 15,310 µs | 98,527 µs | 108,111 µs | 33,401 µs | 41,497 µs |

| Workload | Rows | Access | Candidates | Modified | Probe | Validate | Filter | Staged bytes | Compares sel | Compares full | WAL bytes | Heap | Index | Frames | Checksum |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| one | 100 | IndexLookup | 1 | 1 | 13 µs | 0 µs | 0 µs | 136 | 1 | 100 | 8,296 | 1 | 0 | 2 | 5,789 |
| miss | 100 | IndexLookup | 0 | 0 | 2 µs | 0 µs | 0 µs | 0 | 0 | 100 | 0 | 0 | 0 | 0 | 5,790 |
| ten | 100 | HeapScan | 100 | 10 | 0 µs | 0 µs | 4 µs | 1,360 | 10 | 100 | 8,296 | 1 | 0 | 2 | 5,780 |
| many | 100 | HeapScan | 100 | 100 | 0 µs | 0 µs | 18 µs | 13,600 | 100 | 100 | 12,396 | 2 | 0 | 3 | 5,600 |
| key | 100 | IndexLookup | 1 | 1 | 3 µs | 0 µs | 1 µs | 136 | 1 | 100 | 12,396 | 1 | 1 | 3 | 5,788 |
| fixed | 100 | IndexLookup | 1 | 1 | 3 µs | 0 µs | 1 µs | 136 | 1 | 100 | 8,296 | 1 | 0 | 2 | 5,789 |
| grow | 100 | IndexLookup | 1 | 1 | 3 µs | 0 µs | 1 µs | 136 | 1 | 100 | 12,396 | 2 | 0 | 3 | 5,988 |
| shrink | 100 | IndexLookup | 1 | 1 | 31 µs | 0 µs | 0 µs | 136 | 1 | 100 | 8,296 | 1 | 0 | 2 | 5,789 |
| duplicates | 100 | IndexLookup | 10 | 10 | 4 µs | 0 µs | 2 µs | 1,360 | 10 | 100 | 12,396 | 2 | 0 | 3 | 5,771 |
| one | 1,000 | IndexLookup | 1 | 1 | 2 µs | 0 µs | 0 µs | 136 | 1 | 1,000 | 8,296 | 1 | 0 | 2 | 508,889 |
| miss | 1,000 | IndexLookup | 0 | 0 | 4 µs | 1 µs | 0 µs | 0 | 0 | 1,000 | 0 | 0 | 0 | 0 | 508,890 |
| ten | 1,000 | HeapScan | 1,000 | 10 | 0 µs | 0 µs | 18 µs | 1,360 | 10 | 1,000 | 8,296 | 1 | 0 | 2 | 508,880 |
| many | 1,000 | HeapScan | 1,000 | 1,000 | 0 µs | 0 µs | 154 µs | 136,000 | 1,000 | 1,000 | 61,596 | 14 | 0 | 15 | 506,000 |
| key | 1,000 | IndexLookup | 1 | 1 | 10 µs | 1 µs | 1 µs | 136 | 1 | 1,000 | 16,496 | 1 | 2 | 4 | 508,888 |
| fixed | 1,000 | IndexLookup | 1 | 1 | 4 µs | 2 µs | 0 µs | 136 | 1 | 1,000 | 8,296 | 1 | 0 | 2 | 508,889 |
| grow | 1,000 | IndexLookup | 1 | 1 | 3 µs | 2 µs | 1 µs | 136 | 1 | 1,000 | 12,396 | 2 | 0 | 3 | 509,088 |
| shrink | 1,000 | IndexLookup | 1 | 1 | 79 µs | 1 µs | 0 µs | 136 | 1 | 1,000 | 8,296 | 1 | 0 | 2 | 508,889 |
| duplicates | 1,000 | IndexLookup | 100 | 100 | 11 µs | 4 µs | 5 µs | 13,600 | 100 | 1,000 | 61,596 | 14 | 0 | 15 | 508,601 |
| one | 10,000 | IndexLookup | 1 | 1 | 3 µs | 11 µs | 0 µs | 136 | 1 | 10,000 | 8,296 | 1 | 0 | 2 | 50,098,889 |
| miss | 10,000 | IndexLookup | 0 | 0 | 2 µs | 11 µs | 0 µs | 0 | 0 | 10,000 | 0 | 0 | 0 | 0 | 50,098,890 |
| ten | 10,000 | HeapScan | 10,000 | 10 | 0 µs | 0 µs | 74 µs | 1,360 | 10 | 10,000 | 8,296 | 1 | 0 | 2 | 50,098,880 |
| many | 10,000 | HeapScan | 10,000 | 10,000 | 0 µs | 0 µs | 812 µs | 1,360,000 | 10,000 | 10,000 | 574,096 | 139 | 0 | 140 | 50,060,000 |
| key | 10,000 | IndexLookup | 1 | 1 | 2 µs | 10 µs | 0 µs | 136 | 1 | 10,000 | 16,496 | 1 | 2 | 4 | 50,098,888 |
| fixed | 10,000 | IndexLookup | 1 | 1 | 2 µs | 10 µs | 0 µs | 136 | 1 | 10,000 | 8,296 | 1 | 0 | 2 | 50,098,889 |
| grow | 10,000 | IndexLookup | 1 | 1 | 2 µs | 10 µs | 0 µs | 136 | 1 | 10,000 | 12,396 | 2 | 0 | 3 | 50,099,088 |
| shrink | 10,000 | IndexLookup | 1 | 1 | 62 µs | 12 µs | 0 µs | 136 | 1 | 10,000 | 8,296 | 1 | 0 | 2 | 50,098,889 |
| duplicates | 10,000 | IndexLookup | 1,000 | 1,000 | 34 µs | 14 µs | 15 µs | 136,000 | 1,000 | 10,000 | 574,096 | 139 | 0 | 140 | 50,095,001 |
| one | 100,000 | IndexLookup | 1 | 1 | 6 µs | 136 µs | 0 µs | 136 | 1 | 100,000 | 8,296 | 1 | 0 | 2 | 5,001,088,889 |
| miss | 100,000 | IndexLookup | 0 | 0 | 5 µs | 165 µs | 0 µs | 0 | 0 | 100,000 | 0 | 0 | 0 | 0 | 5,001,088,890 |
| ten | 100,000 | HeapScan | 100,000 | 10 | 0 µs | 0 µs | 886 µs | 1,360 | 10 | 100,000 | 8,296 | 1 | 0 | 2 | 5,001,088,880 |
| many | 100,000 | HeapScan | 100,000 | 100,000 | 0 µs | 0 µs | 6,731 µs | 13,600,000 | 100,000 | 100,000 | 5,772,896 | 1,407 | 0 | 1,408 | 5,000,600,000 |
| key | 100,000 | IndexLookup | 1 | 1 | 5 µs | 198 µs | 0 µs | 136 | 1 | 100,000 | 20,596 | 1 | 3 | 5 | 5,001,088,888 |
| fixed | 100,000 | IndexLookup | 1 | 1 | 5 µs | 166 µs | 0 µs | 136 | 1 | 100,000 | 8,296 | 1 | 0 | 2 | 5,001,088,889 |
| grow | 100,000 | IndexLookup | 1 | 1 | 5 µs | 189 µs | 0 µs | 136 | 1 | 100,000 | 12,396 | 2 | 0 | 3 | 5,001,089,088 |
| shrink | 100,000 | IndexLookup | 1 | 1 | 102 µs | 175 µs | 0 µs | 136 | 1 | 100,000 | 8,296 | 1 | 0 | 2 | 5,001,088,889 |
| duplicates | 100,000 | IndexLookup | 10,000 | 10,000 | 903 µs | 409 µs | 243 µs | 1,360,000 | 10,000 | 100,000 | 5,768,796 | 1,406 | 0 | 1,407 | 5,001,040,001 |

At 100,000 rows a one-row name update is 18,006 µs selective and 72,221 µs on the full-rewrite guard. The compare is 28 µs against one row, versus 40,209 µs against all 100,000. Publish is 1,080 µs versus 43,555 µs. WAL time is 10,549 µs versus 11,276 µs, and both logs are 8,296 bytes: page 0 and one heap page. WAL sync on those warm samples is 3,609 µs and 4,124 µs. The durable write did not get smaller. The CPU compare and the full-image publish did. The equality check is 136 µs. Staging the matched row is 136 bytes, against 12,800,008 bytes for the guard. The undo clone is extra on both and is not in that figure.

A miss at 100,000 rows is 6,065 µs selective and 29,485 µs full. Both write 0 WAL bytes. The selective path compares 0 rows. The full path compares 100,000 and spends 8,017 µs in that compare and 11,352 µs in publish. The selective validate walk is 165 µs. The statement is not free: the equality check and the rest of execution remain.

Ten rows at 100,000, found by a heap scan, are 18,140 µs versus 72,658 µs. The scan's filter is 886 µs. The publish compare is 32 µs versus 40,109 µs. WAL bytes stay 8,296 because those ten ids share one heap page. Changing the indexed key is 19,039 µs versus 72,829 µs, with 20,596 WAL bytes, one heap page, and three index pages on both paths. Growing a name to 200 characters is 19,177 µs versus 73,929 µs, 12,396 WAL bytes, and two heap pages: the record moved to a new page. Shrinking it is 20,141 µs versus 72,878 µs, 8,296 WAL bytes, and one heap page. Neither growth nor shrinkage fell back to a full-table image. A boolean update has the same shape as the one-row name update once the warm samples actually change the bit. Its cold sample is the no-op described above.

Updating every row at 100,000 is 208,142 µs selective and 211,072 µs full. Both compare 100,000 rows, dirty 1,407 heap pages, and write 5,772,896 WAL bytes. WAL sync is 6,000 µs and 5,760 µs. This path still rewrites the table. The 10,000 duplicate-key rows are 155,849 µs versus 177,187 µs. WAL bytes match at 5,768,796, heap pages match at 1,406, and the compare drops from 41,497 µs to 33,401 µs. That is less CPU, not less durable I/O.

At 100 rows the warm times sit inside the WAL and neither path is consistently faster. At 1,000 rows a one-row update is 10,062 µs versus 11,852 µs, and the compare is 38 µs versus 660 µs. The gap is real and still smaller than one sync. At 10,000 rows the one-row update is 12,001 µs versus 18,855 µs. Updating every row at 10,000 is 29,110 µs versus 28,774 µs, the same 574,096 WAL bytes, so the full-table case does not get faster.

The selective path reduces the rows decoded during publish and the bytes staged for the replacement. It does not reduce WAL bytes when the same pages are dirty, and it does not remove the pre-statement undo clone or the equality walk. An update of every row still rewrites those heap pages. Injected errors are not a power-loss test.

## Milestone 27 selective UPDATE undo

16 Nov 2026, Apple M5, 17179869184 bytes of memory, rustc 1.100.0. `Value` is 32 bytes and `Vec<Value>` is 24 bytes. The ignored test is `profile_milestone27`. It copies one database per size and runs three paths: the row journal, the Milestone 26 full-table undo snapshot, and the full-rewrite publish guard. The journal and the snapshot use the same selective publish. The rewrite guard is checked for the same affected-row count, checksum, WAL bytes, and page counts. It is not timed. Samples are 6 below 100,000 rows and 3 at 100,000. Cold is the first sample. Warm is the median of the rest. Rollback is one injected failure, not a median. Injected errors are not a power-loss test.

`undo_bytes` is `entries * 8 + entries * columns * 32`. `snapshot_bytes` is that cell array for every heap row, plus `rows * 8` for the row-id vector and `rows * 24` for the per-row `Vec` headers. Neither figure is process RSS. Neither includes the heap bytes of a `TEXT` value or the row-id map. Allocation counts were not instrumented, and peak RSS was not measured. A zero-match update stores no journal entries. An update of every row stores one entry per row. On this schema the all-row journal is `rows * 136` bytes and the snapshot estimate is `rows * 160` bytes. The 2,400,000 byte gap at 100,000 rows is those `Vec` headers. The real snapshot also clones the position map, which this estimate leaves out.

| Rows | Workload | Entries | Undo bytes | Snapshot bytes | WAL bytes | Heap | Index | Frames | Checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | miss | 0 | 0 | 16,000,000 | 0 | 0 | 0 | 0 | 5,001,088,890 |
| 100,000 | one | 1 | 136 | 16,000,000 | 8,296 | 1 | 0 | 2 | 5,001,088,889 |
| 100,000 | ten | 10 | 1,360 | 16,000,000 | 8,296 | 1 | 0 | 2 | 5,001,088,880 |
| 100,000 | duplicates | 10,000 | 1,360,000 | 16,000,000 | 5,768,796 | 1,406 | 0 | 1,407 | 5,001,040,001 |
| 100,000 | key | 1 | 136 | 16,000,000 | 20,596 | 1 | 3 | 5 | 5,001,088,888 |
| 100,000 | grow | 1 | 136 | 16,000,000 | 12,396 | 2 | 0 | 3 | 5,001,089,088 |
| 100,000 | shrink | 1 | 136 | 16,000,000 | 8,296 | 1 | 0 | 2 | 5,001,088,889 |
| 100,000 | relocate | 1 | 136 | 16,000,000 | 12,396 | 2 | 0 | 3 | 5,001,092,088 |
| 100,000 | many | 100,000 | 13,600,000 | 16,000,000 | 5,772,896 | 1,407 | 0 | 1,408 | 5,000,600,000 |
| 100,000 | noop | 1 | 136 | 16,000,000 | 0 | 0 | 0 | 0 | 5,001,088,890 |
| 100,000 | rollback | 1 | 136 | 16,000,000 | 0 durable | 0 | 0 | 0 | 5,001,088,890 restored |

The journal and the snapshot wrote the same WAL and the same heap and index pages on every workload, at every size. Checksums matched across the journal, the snapshot, and the full-rewrite guard. Rollback left the database file unchanged. Its encoded log was 8,264 bytes and was not synced. The checksum above is the 100,000-row database before that failed statement. The retry then matches the one-row update, checksum 5,001,088,889. The indexed-key update dirties fewer index pages on the smaller trees: 1 page at 100 rows (12,396 WAL bytes) and 2 pages at 1,000 and 10,000 (16,496 WAL bytes).

Warm latency, journal then snapshot, in microseconds:

| Rows | Workload | Journal | Snapshot | Undo capture | Snapshot clone | Discover | Validate | Stage | Apply |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | miss | 2,452 | 6,215 | 0 | 2,725 | 160 | 155 | 0 | 0 |
| 100,000 | one | 14,943 | 20,115 | 0 | 2,329 | 151 | 146 | 0 | 0 |
| 100,000 | ten | 15,815 | 17,366 | 3 | 2,332 | 909 | 0 | 0 | 1 |
| 100,000 | duplicates | 153,223 | 155,685 | 782 | 2,691 | 1,227 | 287 | 1,150 | 499 |
| 100,000 | key | 15,944 | 19,200 | 0 | 3,024 | 171 | 165 | 0 | 0 |
| 100,000 | grow | 16,166 | 20,042 | 1 | 2,523 | 165 | 159 | 0 | 0 |
| 100,000 | shrink | 16,027 | 20,070 | 0 | 2,618 | 273 | 159 | 0 | 0 |
| 100,000 | relocate | 14,996 | 20,821 | 0 | 2,529 | 189 | 182 | 0 | 0 |
| 100,000 | many | 211,227 | 207,646 | 5,975 | 2,668 | 6,499 | 0 | 0 | 4,203 |
| 100,000 | noop | 3,335 | 7,110 | 1 | 2,334 | 521 | 511 | 0 | 0 |
| 100,000 | rollback | 3,502 | 7,584 | 5 | 2,433 | 147 | 142 | 0 | 0 |

Discover, validate, stage, apply, and the two capture times are the untimed statement. Rollback's total is that one sample. At 100,000 rows a miss is 2,452 µs with the journal and 6,215 µs with the snapshot. Both write 0 WAL bytes. The snapshot clone is 2,725 µs and the journal stores nothing. A no-op assignment is 3,335 µs versus 7,110 µs, again with 0 WAL bytes, and the journal is 136 bytes against a 16,000,000 byte snapshot estimate. The precommit failure is 3,502 µs versus 7,584 µs. A one-row name change is 14,943 µs versus 20,115 µs, and both logs are 8,296 bytes. The durable write did not get smaller. Ten rows stay on that same 8,296 byte log.

Updating every row is 211,227 µs with the journal and 207,646 µs with the snapshot. Both dirty 1,407 heap pages and write 5,772,896 WAL bytes. Capturing 100,000 images took 5,975 µs. Cloning the table took 2,668 µs. The journal is smaller by the estimate above and slower to build, and the statement does not get faster. The 10,000 duplicate-key rows are 153,223 µs versus 155,685 µs with the same 5,768,796 WAL bytes. Growing a name onto another page and relocating a 3,200 character name both dirty 2 heap pages and write 12,396 WAL bytes. The indexed-key change writes 20,596 bytes and 3 index pages on both paths.

At 100 rows the warm updates sit inside the WAL, about 10–12 ms, and neither undo path is consistently faster. A miss is 7 µs versus 11 µs. At 1,000 rows a miss is 45 µs versus 126 µs and a no-op is 43 µs versus 98 µs. A one-row update is 11,926 µs versus 11,027 µs, inside the noise of one sync. At 10,000 rows a miss is 165 µs versus 537 µs, a no-op is 250 µs versus 590 µs, and a one-row update is 10,978 µs versus 12,063 µs. Updating every row at 10,000 is 30,042 µs versus 29,847 µs with the same 574,096 WAL bytes.

The journal removes the full-table clone from a selective `UPDATE` that does not match every row. It does not reduce WAL bytes when the same pages are dirty, and it does not remove the equality walk. An update of every row still journals the table and still rewrites those heap pages. `DELETE` and `INSERT` still snapshot the table. Peak RSS was not measured, so this run does not claim a smaller process.

## Milestone 28 selective DELETE undo

16 Nov 2026, Apple M5, 17179869184 bytes of memory, rustc 1.100.0. `Value` is 32 bytes, `Vec<Value>` is 24 bytes, and `usize` is 8 bytes. The ignored test is `profile_milestone28`. It copies one database per size and runs the row journal against the previous full-table undo snapshot. Publish is the existing unlink path on both. Samples are 6 below 100,000 rows and 3 at 100,000 for a miss, a one-row delete, a ten-row delete, and a duplicate-key delete. Cold is the first sample. Warm is the median of the rest. Deleting half the rows, every row, one row after an indexed key change, one wide text value, and the precommit failure are one sample each, so cold and warm match. Injected errors are not a power-loss test.

`undo_bytes` is `entries * 8 + entries * 8 + entries * columns * 32`: one `usize` position, one row id, and the value slots. `snapshot_bytes` is the Milestone 27 estimate, `rows * 160` on this schema. Neither figure is process RSS. Neither includes the heap bytes of a `TEXT` value or the row-id map. Allocation counts were not instrumented, and peak RSS was not measured. A miss stores no journal entries. Deleting every row stores one entry per row. On this schema that journal is `rows * 144` bytes and the snapshot estimate is `rows * 160`. The 1,600,000 byte gap at 100,000 rows is the snapshot's per-row `Vec` header, which the journal does not keep for survivors.

| Rows | Workload | Entries | Undo bytes | Snapshot bytes | WAL bytes | Heap | Index | Frames | Checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | miss | 0 | 0 | 16,000,000 | 0 | 0 | 0 | 0 | 5,001,088,890 |
| 100,000 | one | 1 | 144 | 16,000,000 | 36,996 | 1 | 6 | 9 | 5,001,088,887 |
| 100,000 | ten | 10 | 1,440 | 16,000,000 | 94,396 | 1 | 20 | 23 | 5,001,088,770 |
| 100,000 | duplicates | 10,000 | 1,440,000 | 16,000,000 | 7,749,096 | 1,407 | 403 | 1,890 | 4,501,070,001 |
| 100,000 | half | 50,000 | 7,200,000 | 16,000,000 | 6,314,096 | 1 | 42 | 1,540 | 3,750,550,000 |
| 100,000 | all | 100,000 | 14,400,000 | 16,000,000 | 12,275,496 | 0 | 1 | 2,994 | 0 |
| 100,000 | updated | 1 | 144 | 16,000,000 | 45,196 | 1 | 7 | 11 | 5,001,088,887 |
| 100,000 | wide | 1 | 144 | 16,000,000 | 61,596 | 1 | 8 | 15 | 5,001,088,887 |
| 100,000 | rollback | 1 | 144 | 16,000,000 | 0 durable | 0 | 0 | 0 | 5,001,088,890 restored |

The journal and the snapshot wrote the same WAL and the same heap, index, and frame counts on every workload, at every size. Checksums matched. Rollback left the logical table unchanged. Its encoded log was 49,264 bytes and was not a synced commit. The checksum above is the 100,000-row database before that failed statement. The retry then matches the one-row delete, checksum 5,001,088,885. A delete of every row frees the heap pages, so the heap counter is 0 and those pages are included in the 2,994 frames as free pages. The half delete likewise frees pages: one heap page remains in the counter, 42 index pages are dirty, and the frame count is 1,540.

Warm latency, journal then snapshot, in microseconds. `positions` is the in-memory row-id map rebuild on the untimed statement. `apply` includes that rebuild and the survivor move.

| Rows | Workload | Journal | Snapshot | Undo capture | Snapshot clone | Discover | Validate | Apply | Positions |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | miss | 23,765 | 29,774 | 0 | 2,679 | 318 | 312 | 23 | 0 |
| 100,000 | one | 31,000 | 35,448 | 28 | 2,580 | 468 | 448 | 2,809 | 1,074 |
| 100,000 | ten | 38,919 | 43,107 | 36 | 2,644 | 1,995 | 0 | 2,721 | 1,012 |
| 100,000 | duplicates | 3,438,808 | 3,477,783 | 1,237 | 3,049 | 1,864 | 515 | 3,024 | 745 |
| 100,000 | half | 20,420,738 | 20,388,899 | 3,757 | 2,989 | 1,126 | 0 | 2,102 | 513 |
| 100,000 | all | 1,454,122 | 1,454,278 | 7,298 | 2,695 | 1,356 | 0 | 1,627 | 0 |
| 100,000 | updated | 30,758 | 35,885 | 1 | 2,728 | 455 | 358 | 2,570 | 867 |
| 100,000 | wide | 31,382 | 35,399 | 1 | 2,766 | 427 | 316 | 2,752 | 910 |
| 100,000 | rollback | 23,417 | 23,639 | 44 | 2,584 | 206 | 199 | 2,537 | 885 |

At 100,000 rows a miss is 23,765 µs with the journal and 29,774 µs with the snapshot. Both write 0 WAL bytes. The snapshot clone is 2,679 µs and the journal stores nothing. Publish still builds a table image, about 12,200 µs on the journal and 12,933 µs on the snapshot, because a miss does not change row ids and the editor compares the stored rows. A one-row delete is 31,000 µs versus 35,448 µs, and both logs are 36,996 bytes: one heap page, six index pages, and nine frames. Rebuilding the row-id map for the survivors is 1,074 µs. The durable write did not get smaller. The wide-text delete journals the original short name in the byte estimate, 144 bytes, while the 200-character value is real heap memory outside that estimate. Its log is 61,596 bytes on both paths. Deleting the row after an indexed key change is 30,758 µs versus 35,885 µs, with 45,196 WAL bytes and seven index pages.

Deleting 10,000 duplicate keys is 3,438,808 µs versus 3,477,783 µs. Both write 7,749,096 WAL bytes. Capturing the journal is 1,237 µs and the clone is 3,049 µs. Publish is about 3.35 seconds on both, which is the unlink, not the undo. Deleting half the rows is 20,420,738 µs versus 20,388,899 µs. Publish is about 20.3 seconds on both. The journal is larger to capture, 3,757 µs versus 2,989 µs, and the statement does not get faster. Deleting every row is 1,454,122 µs versus 1,454,278 µs, both writing 12,275,496 WAL bytes. Capturing 100,000 images took 7,298 µs. Cloning the table took 2,695 µs. The journal is smaller by the estimate above and slower to build.

At 100 rows the warm deletes sit inside the WAL, about 9–13 ms, and neither undo path is consistently faster. A miss is 26 µs versus 29 µs. At 1,000 rows a miss is 505 µs versus 275 µs, inside the noise of a statement that writes nothing, and the clone is 63 µs. A one-row delete is 12,056 µs versus 11,999 µs. At 10,000 rows a miss is 2,248 µs versus 2,581 µs and a one-row delete is 13,005 µs versus 11,999 µs, the same 28,796 WAL bytes. Deleting every row at 10,000 is 66,102 µs versus 66,058 µs with the same 1,205,496 WAL bytes.

The journal removes the full-table clone from a `DELETE` that does not remove every row. It does not reduce WAL bytes when the same pages are dirty, and it does not remove the equality walk or the per-row unlink. A miss still pays for a table image. `INSERT` still snapshots the table. Peak RSS was not measured, so this run does not claim a smaller process.

## Milestone 29 selective DELETE publication

16 Nov 2026, Apple M5, 17179869184 bytes of memory, rustc 1.100.0. `Value` is 32 bytes, `Vec<Value>` is 24 bytes, and `usize` is 8 bytes. The ignored test is `profile_milestone29`. It copies one database per size and runs selective publication against the previous full table image. Both sides use the Milestone 28 row journal. Samples are 6 below 100,000 rows and 3 at 100,000 for a miss, a one-row delete, a ten-row delete, and a duplicate-key delete. Cold is the first sample. Warm is the median of the rest. Deleting half the rows, every row, one row after an indexed key change, one wide text value, and the precommit failure are one sample each, so cold and warm match. Injected errors are not a power-loss test.

`id_bytes` is the deleted row-id list, `count * 8`. `image_bytes` is the Milestone 27 survivor estimate, `survivors * 160` on this schema, which is what the full-image path clones. Neither figure is process RSS. Neither includes the heap bytes of a `TEXT` value. Allocation counts were not instrumented, and peak RSS was not measured. A miss has an empty id list and still decodes every stored row. Deleting every row has no survivors, so `image_bytes` is 0 and `id_bytes` is `rows * 8`.

The durable results below are the selective path. The full-image path wrote the same WAL, the same heap, index, and frame counts, and the same checksum on every workload, at every size.

| Rows | Workload | Id bytes | Image bytes | WAL bytes | Heap | Index | Frames | Checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | miss | 0 | 16,000,000 | 0 | 0 | 0 | 0 | 5,001,088,890 |
| 100,000 | one | 8 | 15,999,840 | 36,996 | 1 | 6 | 9 | 5,001,088,887 |
| 100,000 | ten | 80 | 15,998,400 | 94,396 | 1 | 20 | 23 | 5,001,088,770 |
| 100,000 | duplicates | 80,000 | 14,400,000 | 7,749,096 | 1,407 | 403 | 1,890 | 4,501,070,001 |
| 100,000 | half | 400,000 | 8,000,000 | 6,314,096 | 1 | 42 | 1,540 | 3,750,550,000 |
| 100,000 | all | 800,000 | 0 | 12,275,496 | 0 | 1 | 2,994 | 0 |
| 100,000 | updated | 8 | 15,999,840 | 45,196 | 1 | 7 | 11 | 5,001,088,887 |
| 100,000 | wide | 8 | 15,999,840 | 61,596 | 1 | 8 | 15 | 5,001,088,887 |
| 100,000 | rollback | 8 | 15,999,840 | 0 durable | 0 | 0 | 0 | 5,001,088,890 restored |

Those WAL byte counts, page counts, and checksums are the Milestone 28 numbers. Rollback's encoded log was 49,264 bytes and was not a synced commit. The retry then matches the one-row delete, checksum 5,001,088,885. A delete of every row frees the heap pages, so the heap counter is 0 and those pages are included in the 2,994 frames as free pages.

Warm latency, selective publication then the full image, in microseconds. `prepare` is the in-memory audit, or the table-image clone on the full path. `publish` is the editor. `compare` is the stored-row decode. A real delete compares nothing. A miss compares every row.

| Rows | Workload | Selective | Full image | Prepare | Full prepare | Publish | Full publish | Compare | WAL bytes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | miss | 15,751 | 21,733 | 1,854 | 4,388 | 12,674 | 12,024 | 8,028 | 0 |
| 100,000 | one | 19,952 | 28,929 | 1,900 | 5,075 | 1,517 | 3,650 | 0 | 36,996 |
| 100,000 | ten | 21,855 | 36,821 | 1,771 | 4,596 | 2,919 | 11,548 | 0 | 94,396 |
| 100,000 | duplicates | 416,074 | 3,144,914 | 1,699 | 3,641 | 333,987 | 3,057,729 | 0 | 7,749,096 |
| 100,000 | half | 1,176,450 | 17,688,489 | 900 | 2,304 | 1,106,131 | 17,616,282 | 0 | 6,314,096 |
| 100,000 | all | 1,396,383 | 1,383,504 | 0 | 2 | 1,279,153 | 1,271,095 | 0 | 12,275,496 |
| 100,000 | updated | 18,832 | 28,958 | 1,917 | 4,536 | 1,631 | 3,716 | 0 | 45,196 |
| 100,000 | wide | 19,742 | 28,031 | 1,821 | 4,427 | 1,917 | 3,958 | 0 | 61,596 |
| 100,000 | rollback | 12,048 | 20,894 | — | — | — | — | — | 0 durable |

At 100,000 rows a miss is 15,751 µs selective and 21,733 µs with the full image. Both write 0 WAL bytes and both decode all 100,000 stored rows, about 8,028 µs. Building the image is 4,388 µs against an audit of 1,854 µs. The estimated image is 16,000,000 bytes. The selective path does not allocate it. The id list is empty. The decode remains.

A one-row delete is 19,952 µs versus 28,929 µs, and both logs are 36,996 bytes: one heap page, six index pages, and nine frames. The editor is 1,517 µs versus 3,650 µs. The durable write did not get smaller. The statement is still mostly the log sync. Rebuilding the row-id map is 952 µs on the untimed statement. The wide-text delete journals 144 bytes by the estimate while the 200-character value sits outside that estimate. Its log is 61,596 bytes on both paths.

Deleting 10,000 duplicate keys is 416,074 µs versus 3,144,914 µs. Both write 7,749,096 WAL bytes, 1,407 heap pages, 403 index pages, and 1,890 frames. The editor is 333,987 µs versus 3,057,729 µs. The image estimate is 14,400,000 bytes and preparing it is only 3,641 µs, so that gap is not the clone. The full-image editor searches the keep set from the end once per removed row. The selective path resolves each stored id once and unlinks from the highest index. The 334 ms that remains is unlink and index maintenance.

Deleting half the rows is 1,176,450 µs versus 17,688,489 µs. Both write 6,314,096 WAL bytes, one heap page, 42 index pages, and 1,540 frames. Prepare is 900 µs versus 2,304 µs. Publish is 1,106,131 µs versus 17,616,282 µs. The same keep-set search explains the full-image time. The selective publish is still 1.1 seconds, and that is the per-row unlink.

Deleting every row is 1,396,383 µs versus 1,383,504 µs. Both write 12,275,496 WAL bytes. There are no survivors to clone, and both editors unlink from the end, so the times match. Publish is about 1.28 seconds on both. That is the remaining bottleneck: one heap unlink and its index updates per row, then the same dirty pages as before.

At 100 rows the warm deletes sit inside the WAL, about 10–12 ms, and the image clone is a few microseconds. A miss is 30 µs versus 38 µs and compares all 100 rows. At 1,000 rows a miss is 387 µs versus 396 µs. A one-row delete is 12,066 µs versus 12,957 µs with the same 28,796 WAL bytes. At 10,000 rows a miss is 1,460 µs versus 2,102 µs. A one-row delete is 11,783 µs versus 12,086 µs with the same 28,796 WAL bytes. Deleting half of 10,000 rows is 47,323 µs versus 194,636 µs with the same 758,596 WAL bytes. Deleting every row at 10,000 is 61,803 µs versus 61,917 µs with the same 1,205,496 WAL bytes.

The selective path removes the survivor-image clone and the repeated keep-set scan. It does not reduce WAL bytes when the same pages are dirty. A miss still decodes every stored row. Deleting every row still unlinks every row. `INSERT` still snapshots the table. Peak RSS was not measured, so this run does not claim a smaller process.

## Milestone 30 batched DELETE unlinking

16 Nov 2026, Apple M5, 17179869184 bytes of memory, rustc 1.100.0. The ignored test is `profile_milestone30`. It copies one database per size and runs the batched unlink against the Milestone 29 per-row loop. Both sides use the same deleted-id list, the same undo journal, and the same page-image WAL. Samples are 6 below 100,000 rows and 3 at 100,000 for a miss, a one-row delete, a ten-row delete, and a duplicate-key delete. Cold is the first sample. Warm is the median of the rest. Deleting half the rows, every row, one row after an indexed key change, one wide text value, and the precommit failure are one sample each. Injected errors are not a power-loss test.

`id_bytes` is the deleted row-id list, `count * 8`. `temp_bytes` for two or more deleted rows is `rows * 17 + count * 32`: a one-byte mark per stored row, 16 bytes of cloned id and link, and 32 bytes of key scratch per deleted row for two indexes. A miss and a one-row delete do not clone those chains, so their estimate is `count * 32` (0 for a miss, 32 for one row). It does not include the next-survivor index, a decoded value after its key is taken, allocator slack, or process RSS. `batched_postings` is the number of index pairs removed in one leaf rewrite. `singles` is the number removed by the single-entry delete. Their sum is `count` times the number of indexes that store a key for that row. The per-row path reports every posting as a single. One deleted row uses that path.

The sealed database matched on every workload: same WAL bytes, same heap, index, and frame counts, and same checksum. Those durable figures are the Milestone 29 numbers.

| Rows | Workload | Id bytes | Temp bytes | WAL bytes | Heap | Index | Frames | Checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | miss | 0 | 0 | 0 | 0 | 0 | 0 | 5,001,088,890 |
| 100,000 | one | 8 | 32 | 36,996 | 1 | 6 | 9 | 5,001,088,887 |
| 100,000 | ten | 80 | 1,700,320 | 94,396 | 1 | 20 | 23 | 5,001,088,770 |
| 100,000 | duplicates | 80,000 | 2,020,000 | 7,749,096 | 1,407 | 403 | 1,890 | 4,501,070,001 |
| 100,000 | half | 400,000 | 3,300,000 | 6,314,096 | 1 | 42 | 1,540 | 3,750,550,000 |
| 100,000 | all | 800,000 | 4,900,000 | 12,275,496 | 0 | 1 | 2,994 | 0 |
| 100,000 | updated | 8 | 32 | 45,196 | 1 | 7 | 11 | 5,001,088,887 |
| 100,000 | wide | 8 | 32 | 61,596 | 1 | 8 | 15 | 5,001,088,887 |
| 100,000 | rollback | 8 | — | 0 durable | 0 | 0 | 0 | 5,001,088,890 restored |

Rollback's encoded log was not a synced commit. The retry checksum is 5,001,088,885, the same one-row result as Milestone 29.

Warm latency, batched unlink then the per-row loop, in microseconds. `heap` is slot removal, link repair, the catalog head, and releasing empty pages. `index` is posting removal. `publish` is the whole editor, including those two and sealing dirty pages. `compare` is the stored-row decode. A real delete compares nothing. A miss compares every row.

| Rows | Workload | Batch | Per row | Heap | Per-row heap | Index | Per-row index | Publish | Per-row publish | Batched postings | Singles | WAL bytes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | miss | 16,112 | 16,130 | 0 | 0 | 0 | 0 | 12,917 | 13,191 | 0 | 0 | 0 |
| 100,000 | one | 18,862 | 19,968 | 48 | 52 | 105 | 110 | 1,496 | 1,616 | 0 | 2 | 36,996 |
| 100,000 | ten | 20,853 | 22,182 | 680 | 263 | 653 | 650 | 3,404 | 2,981 | 10 | 10 | 94,396 |
| 100,000 | duplicates | 206,318 | 393,425 | 2,905 | 161,384 | 21,450 | 50,908 | 138,069 | 323,068 | 18,666 | 1,334 | 7,749,096 |
| 100,000 | half | 395,651 | 1,152,486 | 17,759 | 782,024 | 248,161 | 232,694 | 337,589 | 1,092,107 | 34,786 | 65,214 | 6,314,096 |
| 100,000 | all | 539,959 | 1,371,010 | 16,512 | 757,180 | 287,613 | 365,429 | 443,491 | 1,273,094 | 100,648 | 99,352 | 12,275,496 |
| 100,000 | updated | 19,982 | 19,969 | 49 | 47 | 128 | 129 | 1,623 | 1,661 | 0 | 2 | 45,196 |
| 100,000 | wide | 22,706 | 20,997 | 93 | 91 | 212 | 208 | 2,066 | 1,945 | 0 | 2 | 61,596 |
| 100,000 | rollback | 13,427 | 13,612 | — | — | — | — | — | — | — | — | 0 durable |

At 100,000 rows the per-row half delete spends 782,024 µs in the heap editor and 232,694 µs in the index. The heap time is the repeated `Vec::remove` on the id and link vectors and the scan of every remaining link inside each page-free check. The batched path does that work once: 17,759 µs. The index time stays 248,161 µs because 65,214 of the 100,000 postings still go through the single-entry delete. Those are the postings that would drop a leaf below its minimum, so each one still borrows or merges. Grouping the other 34,786 does not move the total. Publish falls from 1,092,107 µs to 337,589 µs. The statement falls from 1,152,486 µs to 395,651 µs. The log is still 6,314,096 bytes.

Deleting 10,000 duplicate keys is the case the leaf group helps. 18,666 postings share a leaf and stay at the minimum, and 1,334 still delete one at a time. Index time falls from 50,908 µs to 21,450 µs. Heap time falls from 161,384 µs to 2,905 µs. Publish falls from 323,068 µs to 138,069 µs. Both logs are 7,749,096 bytes.

Deleting every row falls from 1,371,010 µs to 539,959 µs. Heap time falls from 757,180 µs to 16,512 µs. Index time falls from 365,429 µs to 287,613 µs, with 99,352 postings still on the single-entry path because emptying a leaf merges it. The log stays 12,275,496 bytes.

A miss is 16,112 µs on the batched path and 16,130 µs on the per-row path. It still decodes all 100,000 stored rows, about 8,504 µs, and writes no log. A one-row delete stays on the per-row unlink, so there is no chain clone and no grouped posting. It is 18,862 µs versus 19,968 µs, and the heap pass is 48 µs versus 52 µs. Both remove 2 postings one at a time. The log sync is about 12 ms on both. Ten rows are 20,853 µs versus 22,182 µs, both logs 94,396 bytes. The ten-row heap pass is 680 µs versus 263 µs: cloning both chains shows up before the repeated shifts dominate.

At 10,000 rows a half delete is 46,248 µs versus 45,985 µs, and publish is 30,630 µs versus 31,509 µs. The per-row heap pass is 8,834 µs there, so the vector shift has not yet dominated. Deleting every row is 50,439 µs versus 63,027 µs. The duplicate-key delete is 30,788 µs versus 33,019 µs. A miss decodes all 10,000 rows and writes nothing. At 1,000 rows and at 100 rows the warm deletes sit inside the log sync, about 11–17 ms, on both paths.

The batched path removes the repeated vector shift and the repeated free-page scan, and it rewrites a leaf once when several postings can leave without a borrow. One deleted row keeps the per-row unlink. The batched path does not reduce WAL bytes. It does not skip the no-match decode. A unique-key delete that empties leaves is still limited by one borrow or merge per posting. Peak RSS was not measured.

## Milestone 31 bulk B+ tree deletion

16 Nov 2026, Apple M5, 17179869184 bytes of memory, rustc 1.100.0. The ignored test is `profile_milestone31`. It builds one database per size with seed `0x3100`: ids `1..=rows`, `active` true on even ids, `bucket` NULL when `(seed + id)` is divisible by 5 and otherwise that value modulo 4, and an 80-byte name when `id` is divisible by 11. Indexes are `idx_users_id` and `idx_users_bucket`. At 100,000 rows each workload is the median of three fresh database copies. Smaller sizes are one sample. `bulk` is the new delete. `grouped` forces the Milestone 30 path, which still rewrites a safe leaf once and deletes an underflowing posting one at a time. Both use the same heap unlink. This is not a power-loss test.

`scratch` is the key-vector bytes the span rebuild records. It is not the heap estimate from Milestone 30 and it is not RSS. `descents` counts root-to-leaf walks. A one-row delete never rebuilds a span. At 100 rows the tree is one leaf, so the span rebuild does not run and the two paths seal the same log.

Times are microseconds. Index time is posting removal. The log size is the bytes appended for that statement. Structural counters matched on every 100,000-row sample.

| rows | workload | bulk | grouped | bulk index | grouped index | bulk singles | grouped singles | spans | merges | bulk WAL | grouped WAL |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | one | 20,174 | 19,892 | 14 | 12 | 1 | 1 | 0 | 0 | 36,996 | 36,996 |
| 100,000 | sparse | 202,760 | 221,556 | 16,296 | 36,191 | 0 | 10,265 | 1 | 471 | 9,581,796 | 9,565,396 |
| 100,000 | duplicates | 231,225 | 238,731 | 31,279 | 40,149 | 0 | 10,459 | 2 | 628 | 10,262,396 | 10,237,796 |
| 100,000 | half | 232,966 | 354,010 | 68,162 | 206,559 | 0 | 55,603 | 2 | 825 | 7,101,296 | 6,170,596 |
| 100,000 | all | 387,365 | 482,039 | 132,146 | 227,037 | 246 | 80,255 | 2 | 1,414 | 12,168,896 | 12,168,896 |
| 100,000 | alternating | 295,703 | 405,097 | 65,986 | 183,745 | 61 | 50,133 | 2 | 982 | 11,537,496 | 10,897,896 |
| 100,000 | consecutive | 147,911 | 174,085 | 35,396 | 87,274 | 0 | 24,096 | 2 | 529 | 4,555,196 | 3,136,596 |
| 100,000 | wide | 245,363 | 270,558 | 17,280 | 41,492 | 69 | 12,146 | 2 | 768 | 12,181,196 | 12,164,796 |

At 100,000 rows the half delete is the case Milestone 30 left on the single-entry path. The grouped run still removes 55,603 postings one at a time and spends 206,559 µs in the index. The span rebuild removes those with 0 single-entry deletes, 2 span repacks, 825 leaf merges, 11 internal merges, and 1 root contraction. Index time is 68,162 µs. The statement is 232,966 µs versus 354,010 µs. Heap time stays about 16.6 ms on both, because the heap unlink did not change. The log grows from 6,170,596 bytes to 7,101,296 bytes: the repacked leaves and the new internal pages are dirty. That extra 930,700 bytes does not cancel the index saving. The id index stays height 3, 396 pages versus 397. The half delete allocates 4 index pages and frees 840.

The half delete still walks from the root 89,911 times. That check is what keeps a missing posting ordered before a later corrupt page. The scratch for the span is 1,924,176 bytes. The grouped path does not build it.

Alternating keys drop the id index from height 3 and 397 pages to height 2 and 198 pages, because the survivors are packed to the leaf maximum instead of the 127-entry split shape. Index time is 65,986 µs versus 183,745 µs. The log grows from 10,897,896 bytes to 11,537,496 bytes. The statement is 295,703 µs versus 405,097 µs. Consecutive keys keep height 3 and 594 pages. Index time is 35,396 µs versus 87,274 µs, and the log grows from 3,136,596 bytes to 4,555,196 bytes. The statement is 147,911 µs versus 174,085 µs, so the larger log gives back about half of the index saving and the statement is still faster.

Deleting every row spends 132,146 µs in the index versus 227,037 µs. Both logs are 12,168,896 bytes and both trees are empty. 246 postings still use the single-entry delete, against 80,255 on the grouped path. Those are the postings left after the verified prefix stops at the last entries of a leaf. The rebuild frees 1,429 pages and allocates none. Sparse NULL-bucket rows and duplicate bucket 1 are faster in the index and write a slightly larger log. The wide-name delete is 17,280 µs versus 41,492 µs in the index.

A one-row delete does not rebuild a span. At 100,000 rows it is 20,174 µs versus 19,892 µs, with the same 36,996-byte log. The difference is the log sync, not the tree. At 100 rows every workload is inside that sync, about 11–13 ms, and the logs match. At 1,000 rows the half index is 1,005 µs versus 1,787 µs. At 10,000 rows it is 5,204 µs versus 18,251 µs, and the statement is 30,381 µs versus 41,899 µs.

The span rebuild is not faster on every workload. A one-row delete and a 100-row tree do not use it. On a consecutive delete the extra log is large enough to return part of the index saving, and the statement is still faster. No cost heuristic was added to skip the rebuild. Peak RSS was not measured. The no-match decode is unchanged.

## Milestone 32 ordered posting-run verification

16 Nov 2026, Apple M5, 17179869184 bytes of memory, rustc 1.100.0. The ignored test is `profile_milestone32`. It uses the same seed `0x3100` database as Milestone 31. `ordered` checks a run that only moves forward or only backward along the leaf chain after one root descent. `descent` forces the Milestone 31 check, one root descent per posting, and then the same span rebuild. `grouped` is still the Milestone 30 path. At 100,000 rows each workload is the median of three fresh copies. Smaller sizes are one sample. This is not a power-loss test.

Publish hands the editor postings in descending stored order. An `id` delete is therefore strictly decreasing and takes the leaf-chain walk. A `bucket` delete in that same row order is not monotonic, so it still descends once per posting. The walk does not sort the request. A repeated pair or a change of direction stops the ordered prefix and uses the older check, so the first rejected posting stays the one the older check would reject.

The log, the span count, the page counts, and the checksum match the Milestone 31 bulk column. The chain walk does not allocate a second rebuild and does not change the scratch vector. `descents` is the root-to-leaf count. `verified` is the postings accepted by the chain walk. `fallback` is the postings accepted by a descent. Times are microseconds.

| rows | workload | ordered | descent | ordered index | descent index | descents | old descents | verified | fallback | WAL | checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | one | 20,100 | 19,708 | 14 | 15 | 1 | 1 | 0 | 0 | 36,996 | 5001482560 |
| 100,000 | sparse | 200,463 | 209,251 | 5,521 | 17,831 | 2 | 19,941 | 19,965 | 0 | 9,581,796 | 4001250051 |
| 100,000 | duplicates | 217,071 | 239,117 | 9,219 | 33,832 | 4 | 39,755 | 39,903 | 0 | 10,262,396 | 4001190051 |
| 100,000 | half | 210,462 | 242,871 | 41,517 | 72,273 | 40,000 | 89,911 | 49,999 | 39,999 | 7,101,296 | 3750796338 |
| 100,000 | all | 342,302 | 408,081 | 77,901 | 142,550 | 80,248 | 180,070 | 99,949 | 79,754 | 12,168,896 | 0 |
| 100,000 | alternating | 362,133 | 354,937 | 72,767 | 81,206 | 40,032 | 89,943 | 49,949 | 39,877 | 11,537,496 | 2500711280 |
| 100,000 | consecutive | 149,283 | 163,974 | 23,965 | 40,398 | 20,000 | 44,892 | 24,999 | 19,999 | 4,555,196 | 4688644540 |
| 100,000 | wide | 268,277 | 274,075 | 15,204 | 20,503 | 7,343 | 16,406 | 9,074 | 7,203 | 12,181,196 | 4546235365 |

The half delete is the number Milestone 31 left at 89,911 descents. The id index is one decreasing run, so those 49,999 postings are accepted after one descent and 1,335 sibling steps. The bucket index is not in posting order, and its 39,999 postings still descend. Index time falls from 72,273 µs to 41,517 µs. The statement falls from 242,871 µs to 210,462 µs. The log stays 7,101,296 bytes, the id index stays height 3 and 396 pages, and the checksum stays 3750796338. The span rebuild is unchanged: 2 spans, 825 leaf merges, 11 internal merges, 1 root contraction, 4 pages allocated, 840 freed, and 1,924,176 scratch bytes.

Sparse NULL-bucket rows and duplicate bucket 1 are monotonic on both indexes. Their descents fall to 2 and 4. Index time falls from 17,831 µs to 5,521 µs, and from 33,832 µs to 9,219 µs. The statements are faster by about 9 ms and 22 ms. The logs are unchanged.

Delete-all still has 246 single-entry removals, the same tail the span rebuild left. Its descents fall from 180,070 to 80,248, and index time falls from 142,550 µs to 77,901 µs. The statement falls from 408,081 µs to 342,302 µs. Both logs stay 12,168,896 bytes.

Consecutive keys cut index time from 40,398 µs to 23,965 µs and the statement from 163,974 µs to 149,283 µs. Alternating keys cut the index from 81,206 µs to 72,767 µs, and the statement in this run is 362,133 µs against 354,937 µs, so the statement does not get faster. The wide-name delete cuts the index from 20,503 µs to 15,204 µs and the statement from 274,075 µs to 268,277 µs. A one-row delete never walks a chain. At 100,000 rows it is 20,100 µs against 19,708 µs, with the same 36,996-byte log.

At 100 rows the tree is one leaf. The chain walk does not run, the two verifiers seal the same log, and the statement is the log sync, about 11–13 ms. At 1,000 rows the half index is 463 µs against 706 µs, and the statement is 15,010 µs against 13,609 µs, so the statement does not get faster at that size. At 10,000 rows the half index is 3,130 µs against 5,387 µs, and the statement is 30,068 µs against 31,719 µs.

The chain walk is not a cost heuristic. It does not choose between the span rebuild and the grouped path. Peak RSS was not measured. A request that is not monotonic still pays one descent per posting, and that is the remaining index cost on a half delete.

## Milestone 33 posting presence map

16 Nov 2026, Apple M5, 17179869184 bytes of memory, rustc 1.100.0. The ignored test is `profile_milestone33`. It uses seed `0x3100`. `presence` is the default verifier. `chain` forces the Milestone 32 leaf-chain check and one descent per posting when the request changes direction. At 100,000 rows each workload is the median of three fresh copies. Smaller sizes are one sample. This is not a power-loss test.

The map is a hash table of every live `(key, row id)` pair and the leaf that holds it. It is built only when the request is not one monotonic run and the postings that would each descend would read more pages than the largest tree of this height. An internal page has at most 204 children, so a height-3 tree is bounded at 41,821 pages. A monotonic run still uses the Milestone 32 walk. One posting, ten postings, and the wide-name delete at height 3 stay on that walk. The map is dropped before the rebuild writes, and the rebuild validates the tree again. `map_bytes` is the payload of those pairs, `size_of<(i64, u64)>() + size_of<u32>()` times the posting count. It is not peak resident memory. Times are microseconds.

| rows | workload | presence | chain | presence index | chain index | descents | chain descents | map bytes | WAL | checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100,000 | one | 20,509 | 19,368 | 16 | 15 | 1 | 1 | 0 | 36,996 | 5001482560 |
| 100,000 | ten | 59,567 | 59,104 | 3,675 | 3,670 | 9 | 9 | 0 | 2,045,996 | 5001482470 |
| 100,000 | buckets | 236,435 | 260,198 | 16,145 | 39,951 | 155 | 40,032 | 1,597,580 | 10,906,096 | 3000897535 |
| 100,000 | half | 182,812 | 206,933 | 17,502 | 42,195 | 2 | 40,000 | 1,600,000 | 7,101,296 | 3750796338 |
| 100,000 | sparse | 193,519 | 194,329 | 5,640 | 5,719 | 2 | 2 | 0 | 9,581,796 | 4001250051 |
| 100,000 | alternating | 250,558 | 272,233 | 16,588 | 40,051 | 156 | 40,032 | 1,597,540 | 11,537,496 | 2500711280 |
| 100,000 | consecutive | 123,084 | 133,875 | 11,194 | 21,934 | 2 | 20,000 | 1,600,000 | 4,555,196 | 4688644540 |
| 100,000 | all | 287,960 | 338,207 | 29,585 | 79,774 | 495 | 80,248 | 1,595,080 | 12,168,896 | 0 |
| 100,000 | wide | 244,867 | 243,935 | 13,469 | 13,762 | 7,343 | 7,343 | 0 | 12,181,196 | 4546235365 |

The half delete is the case Milestone 32 left at 40,000 descents. The `id` index is one decreasing run. The `bucket` index is not. One map of the 80,000 live bucket postings accepts the 39,999 requested pairs after the initial descent. Descents fall from 40,000 to 2. Index time falls from 42,195 µs to 17,502 µs, of which 2,037 µs builds the map and 1,303 µs looks the requests up. The statement falls from 206,933 µs to 182,812 µs. The log stays 7,101,296 bytes, the checksum stays 3750796338, and the span rebuild is unchanged. Leaf decodes fall from 46,761 to 8,644 even though the rebuild validates the tree a second time.

`bucket = 0 OR bucket = 1` and the alternating delete also build one map. Their descents fall from about 40,000 to 155 and 156. The statements fall by about 24 ms and 22 ms. The remaining descents are same-leaf groups that finish before the request underflows a leaf and reaches the map. Delete-all falls from 80,248 descents to 495, and index time from 79,774 µs to 29,585 µs. The statement falls from 338,207 µs to 287,960 µs. The log stays 12,168,896 bytes. Consecutive keys fall from 20,000 descents to 2, and the statement from 133,875 µs to 123,084 µs.

Sparse NULL-bucket rows stay on the monotonic walk. Descents stay at 2, and the statement is 193,519 µs against 194,329 µs. A one-row delete does not build a map. At 100,000 rows it is 20,509 µs against 19,368 µs, with the same 36,996-byte log. Ten keys stay at 9 descents on both paths. The wide-name delete at height 3 is below the fanout bound, so it does not build a map. Its statement is 244,867 µs against 243,935 µs. At 10,000 rows that same delete is height 2, the map runs, and the statement is 32,226 µs against 34,224 µs.

At 100 rows the tree is one leaf. The map does not run, and the statement is the log sync, about 10–14 ms. At 1,000 rows the half index is 241 µs against 470 µs, and the statement is 15,313 µs against 13,741 µs, so the statement does not get faster at that size. The 1,000-row `bucket = 0 OR bucket = 1` index is 698 µs against 681 µs. The map's build cost is visible there, and the statement is not faster.

The map does not change the log or the scratch vector of the span rebuild. Peak RSS was not measured. A request below the fanout bound still descends once per posting.

## Milestone 34 early presence-map planning

16 Nov 2026, Apple M5, 17179869184 bytes of memory, rustc 1.100.0. The ignored test is `profile_milestone34`. It uses seed `0x3100`, the same rows as Milestone 33. `early` is the default planner. `late` keeps Milestone 33's map, which starts only after the first underflow and still uses the full-fanout ceiling. `chain` forces the Milestone 32 leaf-chain check. At 100,000 rows each workload is the median of three fresh copies. Smaller sizes are one sample. Page counters below are from the first copy. Statement time includes the log sync. This is not a power-loss test.

The planner runs before the per-leaf loop. It reads the root. A height-2 tree costs one plus the root's child count. A height-3 tree reads each of those children and adds their child counts. Both counts are exact, and neither reads a leaf to make the decision. On every 100,000-row plan the estimate was 634 pages and the later walk read 634 pages. A height of four or more fills the unseen levels to this tree's fanout; that ceiling was not the production shape in this profile. A height-1 tree is one page and stays on the grouping loop. A monotonic run stays on the Milestone 32 walk. An exact estimate also requires the request to be longer than the page count, so ten keys against 634 pages estimate the tree and then decline.

`build_us` is one structural walk plus filling the map. The walk records each leaf's parent path and entry count. `path_us` is the in-memory reserve and insert after that walk, and it is included in `build_us`. `member_us` is the request lookup. `validations` counts calls to the structural walk, including the check of the rebuilt tree. `map_bytes` is `size_of<(i64, u64)>() + size_of<u32>()` times the live posting count of the planned index. It is not peak resident memory. Peak RSS was not measured.

| workload | early | late | chain | early index | late index | descents | late descents | build | validations | late validations | map bytes | WAL | checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| one | 20,082 | 21,469 | 21,140 | 18 | 16 | 1 | 1 | 0 | 0 | 0 | 0 | 36,996 | 5001482560 |
| ten | 62,409 | 62,786 | 61,832 | 3,998 | 4,009 | 9 | 9 | 0 | 4 | 4 | 0 | 2,045,996 | 5001482470 |
| buckets | 244,513 | 247,121 | 269,690 | 16,264 | 16,702 | 63 | 155 | 1,645 | 5 | 5 | 1,600,000 | 10,906,096 | 3000897535 |
| half | 191,538 | 191,849 | 218,727 | 17,835 | 18,239 | 1 | 2 | 2,109 | 4 | 5 | 1,600,000 | 7,101,296 | 3750796338 |
| sparse | 206,033 | 203,781 | 204,019 | 6,056 | 5,884 | 2 | 2 | 0 | 2 | 2 | 0 | 9,581,796 | 4001250051 |
| alternating | 261,541 | 261,253 | 286,092 | 17,274 | 17,446 | 63 | 156 | 2,007 | 5 | 5 | 1,600,000 | 11,537,496 | 2500711280 |
| consecutive | 128,108 | 127,675 | 139,302 | 10,928 | 11,395 | 1 | 2 | 1,878 | 4 | 5 | 1,600,000 | 4,555,196 | 4688644540 |
| all | 305,296 | 306,560 | 350,484 | 32,399 | 31,247 | 248 | 495 | 2,151 | 5 | 5 | 1,600,000 | 12,168,896 | 0 |
| wide | 252,550 | 256,334 | 252,718 | 10,874 | 13,995 | 71 | 7,343 | 2,120 | 5 | 4 | 1,600,000 | 12,181,196 | 4546235365 |

Times are microseconds. Chain descents at 100,000 rows stay 1, 9, 40,032, 40,000, 2, 40,032, 20,000, 80,248, and 7,343.

The wide-name delete is the case the old ceiling missed. The bucket index is height 3 and holds 634 pages, under the 41,821-page fanout bound, so the late path builds no map and descends 7,343 times. The early plan accepts 7,272 pairs from the one structural walk. Descents fall to 71. Sixty-nine of those are single-entry deletes, and `delete` still walks from the root for each one. Index time falls from 13,995 µs to 10,874 µs. The build is 2,120 µs, of which 1,542 µs inserts the pairs, and the lookups are 160 µs. The statement is 252,550 µs against 256,334 µs. The log stays 12,181,196 bytes and the checksum stays 4546235365. The map payload is 1,600,000 bytes. The rebuild allocates 6 pages, frees 783, and uses 2,876,048 scratch bytes. Early validation count is 5 against the late path's 4, because the plan adds one walk and the late path never built a map.

Buckets, half, alternating, and consecutive already had a late map. With one walk, their index time is now level with that path or a few hundred microseconds under it: buckets 16,264 µs against 16,702 µs, half 17,835 µs against 18,239 µs, alternating 17,274 µs against 17,446 µs, consecutive 10,928 µs against 11,395 µs. Descents still fall: buckets 155 to 63, half 2 to 1, alternating 156 to 63, consecutive 2 to 1. Half and consecutive skip the pre-write validation (`validations` 4 against 5). The rebuilt tree is still validated after the write. Half still allocates 4 pages, frees 840, and uses 1,924,176 scratch bytes. Logs and checksums match the late path and the chain path.

Delete-all is the remaining index regression against the late map: 32,399 µs against 31,247 µs. Both paths validate 5 times, because 246 single-entry deletes write pages before the rebuild, so the pre-write check still runs. The early build is 2,151 µs against 1,761 µs, and 1,386 µs of that is inserting the full posting set and the parent paths. The statement is 305,296 µs against 306,560 µs. The chain index is 79,947 µs. The log stays 12,168,896 bytes.

Ten keys at 100,000 rows estimate 634 pages and decline. Descents stay at 9. Index time is 3,998 µs against 4,009 µs late and 3,904 µs on the chain path. One row never estimates. Sparse NULL-bucket rows stay on the monotonic walk: 2 descents, no map, log 9,581,796 bytes, checksum 4001250051. Its index time is 6,056 µs against 5,858 µs on the chain path.

At 100 rows the tree is one leaf and no plan runs. At 1,000 rows ten keys see 6 pages and do plan. Index time is 135 µs against 85 µs late and 92 µs on the chain path, on a statement of about 14 ms. That is a map the fanout ceiling would have refused, and it does not pay for itself at that size. The 1,000-row bucket index is 421 µs against 409 µs late. At 10,000 rows ten keys estimate 62 pages and decline. The wide delete plans, and its index time is 1,021 µs against 1,062 µs late.

A monotonic run, one posting, a request that is not longer than an exact page count, a one-leaf tree, and a validation or reservation failure stay on the older check. The late map remains available as a test force. The early plan is the default because the extra internal-page walk is gone, and the wide delete is faster for it.

## Milestone 35 validated-path reuse

16 Nov 2026, 4:01 PM CST, Apple M5, 17179869184 bytes of memory, rustc 1.100.0. The ignored test is `profile_milestone35`. It uses seed `0x3100`. `current` removes a non-underflow single through the parent path already in hand. `prior` restores Milestone 34: the older map bound, and `delete` for that single. `late` keeps Milestone 33's map. `chain` forces the Milestone 32 leaf-chain check. At 100,000 rows each workload is the median of three fresh copies. Smaller sizes are one sample. Counters below are from the first copy. Statement time includes the log sync. These are process-local timings.

The work unit is one page read. A map is planned when `postings * height` exceeds the largest tree of that height, which is the same point the late map would be built. An exact smaller tree is planned when `postings > pages * height`, one full walk per level. An inexact ceiling still plans when `postings * height` exceeds that ceiling. Ten keys on the 1,000-row tree see 6 pages. Eight indexed bucket postings are not longer than `6 * 2`, so the map stays unbuilt. Milestone 34 planned it. The statement is 12,547 µs against 12,557 µs, and the index is 132 µs against 142 µs. Descents are 9 against 1. The log is 61,596 bytes on both, and `map_bytes` is 0. At 10,000 rows the same ten keys see 62 pages and also decline. At 100,000 rows they see 634 pages and decline, as they did in Milestone 34.

A cached path is used only after the live leaf is decoded and the posting is found in it. A grouped rewrite and that single keep every other path: child indexes and the other leaf ids stay put, and a separator key may change. A span rebuild, a merge, a borrow, a root contraction, and a freed page drop the whole plan. The next posting descends from the new root. `reused` counts singles applied through a path already in hand. `invalidations` counts plans dropped for a structural change. `map_bytes` is `size_of<(i64, u64)>() + size_of<u32>()` times the live postings of the planned index, 20 bytes each. It leaves out the hash-table buckets and the parent-path vectors. Peak RSS was not measured.

| workload | current | prior | late | chain | index | prior index | descents | prior descents | reused | plans | map bytes | WAL | checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| one | 20,985 | 20,560 | 22,064 | 20,927 | 19 | 17 | 1 | 1 | 0 | 0 | 0 | 36,996 | 5001482560 |
| ten | 67,963 | 65,393 | 65,564 | 63,728 | 4,455 | 4,560 | 9 | 9 | 0 | 0 | 0 | 2,045,996 | 5001482470 |
| buckets | 256,639 | 270,934 | 274,831 | 282,657 | 18,033 | 19,367 | 2 | 63 | 61 | 1 | 1,600,000 | 10,906,096 | 3000897535 |
| half | 201,259 | 198,214 | 199,086 | 224,699 | 18,947 | 19,062 | 1 | 1 | 0 | 1 | 1,600,000 | 7,101,296 | 3750796338 |
| sparse | 211,623 | 212,952 | 212,848 | 210,884 | 6,080 | 6,250 | 2 | 2 | 0 | 0 | 0 | 9,581,796 | 4001250051 |
| alternating | 271,544 | 273,780 | 273,138 | 296,004 | 18,276 | 18,763 | 2 | 63 | 61 | 1 | 1,600,000 | 11,537,496 | 2500711280 |
| consecutive | 133,956 | 131,435 | 132,385 | 145,790 | 11,635 | 11,472 | 1 | 1 | 0 | 1 | 1,600,000 | 4,555,196 | 4688644540 |
| all | 312,501 | 312,774 | 312,429 | 366,687 | 33,799 | 32,377 | 2 | 248 | 246 | 1 | 1,600,000 | 12,168,896 | 0 |
| wide | 262,996 | 261,099 | 267,243 | 266,024 | 11,513 | 11,197 | 2 | 71 | 69 | 1 | 1,600,000 | 12,181,196 | 4546235365 |

Times are microseconds. The log and the checksum match Milestone 34 on every 100,000-row workload. A non-underflow rewrite seals the same pages as one `delete` that does not merge.

Buckets and alternating are the mixed grouped and single deletes. Each reuses 61 paths, drops the plan once, and descends twice. Bucket index time is 18,033 µs against 19,367 µs, and the statement is 256,639 µs against 270,934 µs. Alternating index time is 18,276 µs against 18,763 µs. Half, consecutive, and sparse have no reused path. Their statements stay within a few milliseconds of the prior path, and the logs are unchanged: half 7,101,296 bytes, consecutive 4,555,196 bytes, sparse 9,581,796 bytes.

Delete-all reuses 246 paths. Descents fall from 248 to 2. The index timer rises from 32,377 µs to 33,799 µs. The statement stays 312,501 µs against 312,774 µs. The log stays 12,168,896 bytes. Each reused single still reads the ancestors before it writes the leaf, including ancestors whose separator did not change. That probe is the remaining index cost. Wide reuses 69 paths and descends twice, against 71 prior descents and 7,274 late descents. Its index time is 11,513 µs against 11,197 µs prior. The statement is 262,996 µs against 261,099 µs prior and 267,243 µs late. The log stays 12,181,196 bytes and the checksum stays 4546235365. The map payload stays 1,600,000 bytes wherever a plan is built.

One row never enters the multi-posting path, so `reused` stays 0 and the log stays 36,996 bytes. At 100 rows every tree is one leaf and no path is reused. At 1,000 rows the bucket, half, alternating, consecutive, delete-all, and wide statements do plan: half reuses 1 path, buckets 73, alternating 9, consecutive 6, delete-all 37, and wide 29. Their logs match the prior path.

## Milestone 36 selective ancestor maintenance

16 Nov 2026, 5:32 PM CST, Apple M5, 17179869184 bytes of memory, rustc 1.100.0. The ignored test is `profile_milestone36`. It uses seed `0x3100`. `current` rewrites a non-underflow leaf and seals an ancestor only when that ancestor's separator changes. `sealed` restores Milestone 35 and rewrites every ancestor on that path. At 100,000 rows each workload is the median of three fresh copies. Smaller sizes are one sample. Counters and the log are from the first copy and agreed on a second run. Statement time includes the log sync. These are process-local timings. Peak RSS was not measured.

`reads` counts ancestor pages decoded by that rewrite, plus the leftmost spine walked from each ancestor. It does not count a second read of the leaf after that walk, and it is not WAL I/O. `writes` counts ancestors sealed by the rewrite. `sealed writes` is the Milestone 35 count. `index pages` is the commit's dirty index-page set, counted once per page. A separator change and the leaf write are one commit.

| workload | current | sealed | index | sealed index | reads | writes | sealed writes | separators | index pages | WAL | checksum |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| one | 20,615 | 20,653 | 19 | 16 | 0 | 0 | 0 | 0 | 4 | 36,996 | 5001482560 |
| ten | 65,009 | 64,262 | 4,243 | 4,192 | 0 | 0 | 0 | 0 | 249 | 2,045,996 | 5001482470 |
| buckets | 257,643 | 256,130 | 17,672 | 17,896 | 460 | 0 | 184 | 0 | 246 | 10,906,096 | 3000897535 |
| half | 200,432 | 202,886 | 18,845 | 19,093 | 0 | 0 | 0 | 0 | 127 | 7,101,296 | 3750796338 |
| sparse | 214,742 | 213,409 | 6,258 | 6,316 | 5 | 0 | 2 | 0 | 320 | 9,581,796 | 4001250051 |
| alternating | 273,511 | 272,842 | 18,053 | 18,524 | 465 | 0 | 186 | 0 | 282 | 11,537,496 | 2500711280 |
| consecutive | 133,730 | 132,602 | 11,557 | 11,326 | 0 | 0 | 0 | 0 | 189 | 4,555,196 | 4688644540 |
| all | 314,659 | 314,867 | 31,981 | 33,001 | 1,235 | 0 | 494 | 0 | 1 | 12,168,896 | 0 |
| wide | 263,162 | 263,074 | 11,129 | 11,322 | 350 | 0 | 140 | 0 | 653 | 12,181,196 | 4546235365 |

Times are microseconds. Checksums and log lengths match Milestone 35 on every 100,000-row workload. Dirty index pages match the sealed path on every size that was measured.

Buckets, alternating, delete-all, and wide are the cases with reused non-underflow paths. At 100,000 rows they seal 0 ancestors against 184, 186, 494, and 140. None of those deletions changed a separator. The reads remain: 460, 465, 1,235, and 350. Delete-all's index timer falls from 33,001 µs to 31,981 µs. The statement stays 314,659 µs against 314,867 µs. Bucket index time is 17,672 µs against 17,896 µs, and the statement is 257,643 µs against 256,130 µs. Wide index time is 11,129 µs against 11,322 µs. Alternating index time is 18,053 µs against 18,524 µs. Those statement gaps are smaller than the run-to-run spread. A second run of alternating was 342,152 µs against 285,758 µs with the same log and the same 282 dirty index pages.

The log does not shrink. The commit records each dirty page once. The ancestors this rewrite skips are written later in the same statement by a span rebuild or by a single-entry delete, so they stay in the dirty set. Delete-all still dirties 1 index page. Buckets still dirties 246. Wide still dirties 653. Sparse reads 5 ancestor pages and seals 0 against 2, and both paths dirty 320 index pages. Half and consecutive have no reused path at this size, so both arms seal nothing and the logs stay 7,101,296 and 4,555,196 bytes.

At 100 rows every tree is one leaf. Ancestor reads and writes are 0, and both logs match. At 1,000 rows buckets reuses 73 paths, reads 220 ancestors, and seals 0 against 110. Wide reuses 29, reads 60, seals 1 separator against 30 ancestor writes, and both paths dirty 10 index pages. The logs match: buckets 131,296 bytes, wide 135,396 bytes. At 10,000 rows buckets seals 1 separator and 1 ancestor against 144 sealed writes, and both paths dirty 30 index pages. Delete-all seals 0 against 128 and dirties 1 index page. The log is 1,213,696 bytes either way.

Fewer ancestor seals do not reduce the log on these statements, and they do not move statement time outside timer noise. The remaining index cost on a reused path is the ancestor read and the leftmost-spine walk, which still run when no separator changes.

## Milestone 37 statement-local spine checks

16 Nov 2026, Apple M5. A local experiment reused a statement-local proof of a validated leftmost spine. Correctness and recovery checks passed, including the comparison with the Milestone 36 reread and the existing WAL injection points. On the 100,000-row delete-all, spine validation reads fell from 1,235 to 16, with 487 reuses. Four release passes of `profile_milestone37`, seed `0x3100`, three samples at 100,000 rows, from 5:59 PM to 6:10 PM CST, did not establish a repeatable statement-time or index-time benefit. WAL length, checksums, ancestor writes, dirty index pages, and scratch matched Milestone 36. The implementation was reverted. It was not committed and it has no pull request. Milestone 36 remains the production baseline.

## Milestone 38 deferred leaf rewrites

16 Nov 2026, 7:01 PM to 7:03 PM CST, Apple M5. A local experiment skipped a non-underflow leaf rewrite when a later span rebuild in the same deletion covered that leaf. Correctness and recovery checks passed, including the comparison with the Milestone 36 path and the existing WAL injection points. On the 100,000-row delete-all, intermediate leaf encodes fell from 247 to 0. Two release passes of `profile_milestone38`, seed `0x3100`, three samples at 100,000 rows, showed a slower index timer. Delete-all index time rose from about 30.2 ms to about 35.0 ms: 30,308 µs to 35,438 µs, then 30,095 µs to 34,503 µs. Half and consecutive eliminated no rewrites and still paid the planning walk. WAL lengths and dirty index-page counts matched Milestone 36. The implementation was reverted. It was not committed and it has no pull request. Milestone 36 remains the production baseline.

## Milestone 39 end-to-end statement profile

16 Nov 2026, 7:49–7:50 PM CST, Apple M5, 17,179,869,184 bytes of memory, Darwin 25.2.0 arm64, rustc 1.100.0 (`0ef1bc386 2026-11-09`). The ignored test is `profile_milestone39`. Build mode is `cargo test --release --locked`. The binary is a `cfg(test)` release build, so the recorder exists. Production `cargo build --release` has no recorder and does not sample the clock. Seed `0x3100`. One warm-up per copy. At 10,000 and 100,000 rows each delete is the median of three fresh copies. At 100 and 1,000 rows each delete is one copy, so those sizes have no dispersion. Reads at 100,000 rows are one measured repeat after one discarded run of the same statement. Smaller reads use the same sample count as the deletes. Mutation copies warm up with `SELECT COUNT(*) FROM users`, so the measured statement is the first mutation. The workload order is fixed. The durable and non-durable arms, and the recorder-off and recorder-on arms, alternate with the sample index. This is not a power-loss test. The whole process, including every copy, had a maximum resident set of 1,098,792,960 bytes from `/usr/bin/time -l`. That figure is not a per-statement peak.

The table is `users(id INT, name TEXT, active BOOLEAN, bucket INT)` with `idx_users_id` and `idx_users_bucket`. `active` is true for even ids. `bucket` is NULL when `(seed + id)` is divisible by 5, and `(seed + id) % 4` otherwise. Every 11th name is 80 `w` characters. File sizes were 28,672, 131,072, 1,212,416, and 12,156,928 bytes at 100, 1,000, 10,000, and 100,000 rows.

| kind | SQL |
| --- | --- |
| one | `DELETE FROM users WHERE id = 1` |
| ten | `DELETE FROM users WHERE id >= 1 AND id <= 10` |
| buckets | `DELETE FROM users WHERE bucket = 0 OR bucket = 1` |
| half | `DELETE FROM users WHERE id < rows/2` |
| alternating | `DELETE FROM users WHERE active = TRUE` |
| consecutive | `DELETE FROM users WHERE id >= 1 AND id < rows/4` |
| sparse | `DELETE FROM users WHERE bucket IS NULL` |
| all | `DELETE FROM users WHERE TRUE OR id = 0` |
| wide | `DELETE FROM users WHERE name =` 80 `w` characters |
| select-index | `SELECT id, name FROM users WHERE id = 1` |
| select-scan | `SELECT id, name FROM users WHERE active = TRUE` |
| update-index | `UPDATE users SET name = 'edited' WHERE id = 1` |
| update-scan | `UPDATE users SET name = 'edited' WHERE active = TRUE` |
| insert-one | one row at `id = rows + 1` |
| insert-batch | 32 rows at `id = rows + 1` through `rows + 32` |
| join | `SELECT users.id, labels.tag FROM users JOIN labels ON users.bucket = labels.bucket` after four label rows |
| group | `SELECT bucket, COUNT(*) FROM users GROUP BY bucket` |

`wall` is the statement. `gather` seals dirty pages and collects them, and it sits inside `apply`. `seal` and `verify` sit inside `gather` and are not added again. `plan` and `undo` sit inside `memory`. `index` is index maintenance on the delete path. `encode` builds the redo-log bytes, including the trailer checksum, and is outside the log write. `sync` is the log `sync_all` plus the database `sync_all`. `clear` truncates the log. `gap` is wall time minus the exclusive sum. The exclusive sum is parse, plan, undo, the rest of memory, prepare, the delete sub-stages, the rest of apply, encode, log write, log sync, database write, database sync, and log truncate. A few hundred microseconds of gap is clock-boundary noise. A large gap is work this recorder does not name. `SELECT` planning and expression evaluation stay inside `memory`. Recovery is not on the measured statement. There is no asynchronous checkpoint: the statement returns after the log is cleared.

### Recorder overhead

At 1,000 rows, delete-all, five fresh copies with the recorder off and five with it on. Sample index alternates which arm runs first. Off median 14,927 µs (14,287–15,764). On median 14,838 µs (13,281–16,029). The ranges overlap, so this comparison does not resolve an overhead above the spread of a 15 ms statement. The 100,000-row figures below are from the enabled recorder. An earlier pass of the same test, before the per-page seal and verify samples, measured delete-all at 303,344 µs (300,626–305,914). The pass below is 306,447 µs (305,198–309,751). That difference sits inside the spread of the two passes.

### 100,000-row medians

Times are microseconds. Counts are from the median-wall copy. `pages` is heap + index + other dirty pages. `gap` is unattributed.

| kind | wall | min | max | gather | seal | verify | encode | index | heap | sync | clear | gap | WAL | pages | deleted |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| one | 20,626 | 20,249 | 21,614 | 444 | 205 | 234 | 214 | 16 | 28 | 6,528 | 4,015 | 706 | 36,996 | 9 | 1 |
| ten | 65,628 | 60,517 | 65,951 | 23,212 | 11,530 | 11,483 | 13,977 | 4,145 | 643 | 8,411 | 3,975 | 1,122 | 2,045,996 | 499 | 10 |
| buckets | 253,014 | 249,066 | 253,572 | 122,480 | 60,657 | 61,056 | 61,772 | 17,270 | 10,387 | 8,517 | 4,060 | 2,506 | 10,906,096 | 2,660 | 40,000 |
| half | 194,515 | 194,126 | 195,029 | 79,776 | 39,616 | 39,617 | 40,437 | 17,900 | 17,584 | 12,273 | 4,060 | 3,062 | 7,101,296 | 1,732 | 49,999 |
| alternating | 268,248 | 264,284 | 268,744 | 129,412 | 64,167 | 64,482 | 65,135 | 17,248 | 12,619 | 10,707 | 3,103 | 3,010 | 11,537,496 | 2,814 | 50,000 |
| consecutive | 131,156 | 127,263 | 131,716 | 51,104 | 25,429 | 25,342 | 25,789 | 10,860 | 9,868 | 13,047 | 4,060 | 2,151 | 4,555,196 | 1,111 | 24,999 |
| sparse | 209,516 | 207,265 | 209,585 | 109,530 | 54,079 | 54,780 | 54,521 | 6,096 | 5,565 | 10,210 | 3,937 | 1,679 | 9,581,796 | 2,337 | 20,000 |
| all | 306,447 | 305,198 | 309,751 | 136,039 | 67,551 | 67,699 | 68,709 | 31,127 | 19,264 | 11,199 | 3,993 | 4,932 | 12,168,896 | 2,968 | 100,000 |
| wide | 255,824 | 252,966 | 258,813 | 136,699 | 67,801 | 68,082 | 69,044 | 10,750 | 3,150 | 8,997 | 4,046 | 1,152 | 12,181,196 | 2,971 | 9,090 |

Delete-all's median copy also spent 10,033 µs decoding removed records, 7,192 µs copying the undo journal, 4,550 µs checking deleted ids, 5,145 µs writing pages into the database, and 1,192 µs writing the log. Parse was 17 µs. The mutation planner was 0 µs. `compare` was 0 because the deleted table is not decoded again when the id list matches. Candidate filtering inside memory was 1,312 µs. Root descents were 2, leaf decodes 8,440, span rebuilds 2, indexes touched 2, ancestor reads 1,235, ancestor writes 0, dirty heap pages 0, dirty index pages 1, and other dirty pages 2,967. The checksum was 0. Those counters match the Milestone 36 delete-all log of 12,168,896 bytes and its 1 dirty index page.

`seal` and `verify` match on every large delete. `verify` copies each page `seal` just checksummed and checksums it again, then runs the structural checks. The equal times are the evidence that the second checksum, not the structural walk, fills `verify`. The log encoder then checksums the concatenated frames. Those three passes are 67.6 ms, 67.7 ms, and 68.7 ms, about two thirds of the 306 ms statement. Index maintenance is 31.1 ms, about 10%. The two syncs plus the log truncate are 15.2 ms, about 5%.

### Other statements at 100,000 rows

One sample each. Times are microseconds.

| kind | wall | memory | prepare | gather | encode | sync | clear | gap | WAL | rows |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| select-index | 11 | 3 | 0 | 0 | 0 | 0 | 0 | 1 | 0 | 1 |
| select-scan | 2,208 | 2,181 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 50,000 |
| update-index | 16,216 | 769 | 0 | 136 | 71 | 7,597 | 3,978 | 1,784 | 12,396 | 1 |
| update-scan | 184,219 | 10,684 | 0 | 71,588 | 36,073 | 15,276 | 3,295 | 5,941 | 6,309,996 | 50,000 |
| insert-one | 27,263 | 51 | 5,826 | 405 | 222 | 6,613 | 3,935 | 9,349 | 36,996 | 1 |
| insert-batch | 26,580 | 103 | 5,215 | 467 | 247 | 7,501 | 2,973 | 9,131 | 41,096 | 32 |
| join | 4,417 | 4,378 | 0 | 0 | 0 | 0 | 0 | 3 | 0 | 80,000 |
| group | 4,604 | 4,575 | 0 | 0 | 0 | 0 | 0 | 2 | 0 | 5 |

`SELECT`, the join, and `GROUP BY` do not publish. Their time is in-memory execution, which includes planning and expression evaluation. The indexed point select is one leaf decode and is 11 µs. The heap scan of 50,000 rows is 2.2 ms. The join returns 80,000 pairs in 4.4 ms. `GROUP BY` returns 5 groups in 4.6 ms.

The indexed update is one row and is mostly the two syncs and the log truncate. The scan update rewrites 1,538 heap pages and no index page. `heap` and `index` stay 0 because those timers belong to the delete unlink. The rewrite itself is inside `apply`: 71,588 µs gathering pages, of which seal and verify are 35,258 and 35,922, plus 32,990 µs of apply time that this recorder does not split. That unnamed remainder is a limitation of the update path.

`INSERT` publishes a full table image. `prepare` clones that image: 5.8 ms for one row into a 100,000-row table. The 9.3 ms gap is not a named stage. The full-image path validates every row id before the store timer starts. That walk is the likely contents of the gap. It was not timed on its own, so this is a hypothesis. The same gap is 50 µs at 100 rows, 137 µs at 1,000, and 878 µs at 10,000 on the earlier pass. `indexes` on the 32-row insert reads 64 because the per-row index path counts one touch per row per tree. Two indexes were updated. The bulk delete path counts a tree once.

### Delete-all scaling

| rows | wall | gather | seal | verify | encode | index | sync | frames | WAL |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 10,756 | 614 | 305 | 305 | 310 | 75 | 6,482 | 7 | 28,796 |
| 1,000 | 15,862 | 2,022 | 1,008 | 1,004 | 954 | 416 | 7,552 | 32 | 131,296 |
| 10,000 | 37,580 | 13,624 | 6,753 | 6,814 | 6,882 | 2,506 | 6,696 | 296 | 1,213,696 |
| 100,000 | 306,447 | 136,039 | 67,551 | 67,699 | 68,709 | 31,127 | 11,199 | 2,968 | 12,168,896 |

At 100 rows the statement is the syncs. From 10,000 to 100,000 rows the frame count, the gather time, and the encode time each grow by about ten. The sync pair grows from 6.7 ms to 11.2 ms. A one-row delete at 100,000 rows is still sync-heavy: 6.5 ms of sync and 4.0 ms of log truncate inside a 20.6 ms statement, with 4.6 ms of in-memory work before publish.

### WAL sync, isolated and non-durable

Three fresh 100,000-row delete-all copies, alternating which arm runs first. The suspended arm skips `sync_all` on the log and on the database. It still writes both files and still truncates the log. Production builds have no such branch. These numbers are not a safe setting.

| arm | samples (µs) | median |
| --- | --- | ---: |
| durable | 306,447, 312,563, 308,416 | 308,416 |
| suspended, `NON_DURABLE` | 296,752, 297,870, 302,648 | 297,870 |

The median gap is about 10 ms. That matches the log sync plus the database sync on the durable copies, and it is much smaller than the checksum work. The suspended copies were not reopened and are not a durability result.

### Ranked bottlenecks

Ranked for the 100,000-row deletes, by share of wall time, then by how many of those deletes show it, then by growth from 10,000 to 100,000 rows. Instruction counts are not the ranking.

1. **Second page checksum inside page gathering.** `verify` is 67.7 ms, 22% of delete-all, and it matches `seal` on every large delete. It grows with the dirty-page count. The likely cause is `page::verify` copying a page `page::seal` just checksummed and checksumming it again. Estimated saving if that second checksum goes away and the structural checks remain: about 60–68 ms on this statement, roughly 20%. That range is an estimate. Risk: a bad seal would no longer be caught before the log write. Open and recovery still verify pages. Validation: same WAL bytes, same page checksum, same recovery tests, and a repeat of this profile.
2. **Redo-log checksum and byte assembly.** `encode` is 68.7 ms, 22% of delete-all, and it tracks the frame count the same way `seal` does. The likely cause is a third checksum, over the concatenated frames, plus building that buffer. Estimated saving from reusing the seal checksums: up to about 69 ms. That is an estimate, and it changes the commit-checksum construction, so the risk is higher than item 1. The bytes on disk would still have to match.
3. **First page checksum.** `seal` is 67.6 ms. Some checksum of the dirty image has to exist for the current format. Removing it would weaken durability. Fewer dirty pages would shrink it. Delete-all dirties 2,967 non-index pages because freed pages are part of the commit. Changing that set is a storage change, not a timer change.
4. **Index maintenance.** 31.1 ms on delete-all, about 10%, and 6–11 ms on the other large deletes except the one-row and ten-row cases. Milestones 37 and 38 cut internal index work and did not move the statement. Another index micro-optimization is not the next target.
5. **Heap unlink and row decode.** 19.3 ms and 10.0 ms on delete-all. Real, smaller than the checksum passes, and specific to the delete editor.
6. **Log sync, database sync, and log truncate.** 5.5 ms, 5.7 ms, and 4.0 ms on delete-all. Together about 5%. They dominate the 100-row deletes and the one-row delete. They do not dominate a large delete. The non-durable arm confirms the large-delete gap is about 10 ms.
7. **Full-image insert validation and image clone.** On one insert into 100,000 rows, 9.3 ms is unattributed and 5.8 ms clones the image, out of 27.3 ms. The unattributed part is a hypothesis, named above. It matters for insert and not for the selective delete path.

Parsing, mutation planning, candidate filtering, and the in-memory scan of a `SELECT` are under a few milliseconds at this size. They are not the mutation bottleneck.

### Milestone 40

The estimate in this note is measured in the Milestone 40 section below. The 100,000-row delete-all median fell by 65.6 ms. The WAL length stayed 12,168,896 and the checksum stayed 0.

## Milestone 40 fresh-seal validation

16 Nov 2026, 8:14–8:16 PM CST, Apple M5, 17,179,869,184 bytes of memory, Darwin 25.2.0 arm64, rustc 1.100.0 (`0ef1bc386 2026-11-09`). The ignored test is `profile_milestone40`. Build mode is `cargo test --release --locked`. Seed `0x3100`. The table and the SQL are the Milestone 39 workloads, without the read-only statements. `fresh` is the commit that seals a page and checks its structure. `full` forces the Milestone 39 checksum after that seal, then runs the same structural checks. Sample index alternates which arm runs first. Each arm uses a new copy of the same seeded file. At 10,000 and 100,000 rows each statement is the median of three copies. At 100 and 1,000 rows it is one copy. This is not a power-loss test.

`structure` is the header, type, slotted-directory, and index-node checks. `recheck` is the second checksum. It is zero on `fresh` and about the size of `seal` on `full`. `seal` and `encode` still checksum. The log trailer is unchanged. `scratch_bytes` is the recorder's scratch counter, not process RSS.

The first pass wrapped `cargo test`, so its resident set includes the compiler. The second pass ran the test binary alone. `/usr/bin/time -l` reported a maximum resident set of 434,044,928 bytes and a peak memory footprint of 419,611,536 bytes for that whole process. Those figures cover every size and both arms. They are not a per-statement peak. On the 100,000-row delete-all, `scratch_bytes` was 2,875,248 on both arms.

### 100,000-row medians, first pass

Times are microseconds. `structure` is the fresh median-wall copy. `recheck` is the full median-wall copy. The two arms wrote the same log length, the same frame count, and the same result checksum on every copy.

| kind | fresh | fresh range | full | full range | structure | recheck | WAL | frames | checksum |
| --- | ---: | --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |
| one | 19,801 | 19,098–19,862 | 21,190 | 20,666–21,471 | 1 | 204 | 36,996 | 9 | 5001482560 |
| ten | 51,921 | 51,302–52,009 | 62,841 | 61,725–63,965 | 11 | 11,312 | 2,045,996 | 499 | 5001482470 |
| buckets | 190,509 | 188,702–210,440 | 259,630 | 248,209–273,277 | 397 | 63,183 | 10,906,096 | 2,660 | 3000897535 |
| half | 153,416 | 152,539–153,942 | 192,795 | 189,846–197,289 | 37 | 39,412 | 7,101,296 | 1,732 | 3750796338 |
| alternating | 199,421 | 198,513–200,882 | 262,709 | 262,098–263,174 | 311 | 63,611 | 11,537,496 | 2,814 | 2500711280 |
| consecutive | 104,055 | 102,725–105,774 | 127,506 | 126,254–128,928 | 24 | 25,322 | 4,555,196 | 1,111 | 4688644540 |
| sparse | 152,259 | 151,753–153,604 | 205,121 | 204,572–209,038 | 347 | 53,023 | 9,581,796 | 2,337 | 4001250051 |
| all | 237,281 | 237,217–237,498 | 302,843 | 302,307–303,339 | 57 | 67,405 | 12,168,896 | 2,968 | 0 |
| wide | 188,185 | 186,398–188,590 | 254,021 | 253,996–257,934 | 393 | 67,277 | 12,181,196 | 2,971 | 4546235365 |
| update-index | 16,583 | 15,102–16,737 | 16,161 | 16,093–16,512 | 1 | 87 | 12,396 | 3 | 5001482567 |
| update-scan | 139,137 | 136,921–140,786 | 172,140 | 172,023–174,621 | 461 | 34,889 | 6,309,996 | 1,539 | 5001151280 |
| insert-one | 28,508 | 27,474–29,160 | 29,450 | 27,265–29,464 | 2 | 249 | 36,996 | 9 | 5001582569 |

Delete-all's median fresh copy sealed in 67,355 µs and encoded the log in 68,314 µs. Structure was 57 µs. The matching full copy rechecked in 67,405 µs, sealed in 67,101 µs, and encoded in 68,128 µs. Log write was 1,045 µs and 1,182 µs. Log sync was 6,500 µs and 6,422 µs. Database sync was 4,918 µs and 5,028 µs. The fresh wall is 65,562 µs under the full wall. The fresh range ends 64,809 µs before the full range starts. The log, the frame count, and the checksum match Milestone 36 and Milestone 39.

The same gap appears on the other large writes. Ten rows, buckets, half, alternating, consecutive, sparse, wide, and the scan update each have a fresh maximum below the full minimum. The recheck on those median copies is 11.3 ms to 67.3 ms, and the structure check stays under half a millisecond. The indexed update and the one-row insert stay near 16 ms and 28 ms. Their recheck is 87 µs and 249 µs. The indexed-update ranges overlap. The one-row delete is still the two syncs and the log truncate: its fresh copies were faster in this pass, and the recheck itself is about 200 µs.

### Delete-all scaling, first pass

| rows | fresh | full | structure | recheck | WAL | frames |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 13,123 | 11,982 | 1 | 205 | 28,796 | 7 |
| 1,000 | 15,049 | 14,336 | 0 | 731 | 131,296 | 32 |
| 10,000 | 34,254 | 39,896 | 6 | 7,278 | 1,213,696 | 296 |
| 100,000 | 237,281 | 302,843 | 57 | 67,405 | 12,168,896 | 2,968 |

At 100 and 1,000 rows there is one copy, and the fresh wall is about 1 ms slower. The recheck is 205 µs and 731 µs. The rest is sync variation on a statement that is mostly `sync_all`. At 10,000 rows the medians differ by 5.6 ms. One fresh copy took 42,867 µs because its seal and encode stalled at 9,997 µs and 12,989 µs. That copy overlaps the full range. The other two fresh copies were 32,711 µs and 34,254 µs, both under the full minimum of 38,633 µs.

### Second pass

8:16 PM CST, the test binary alone, same seed and the same three copies at 100,000 rows. Delete-all fresh median 238,363 µs (237,790–255,317). Full median 303,552 µs (302,450–310,691). The slow fresh copy spent 80,777 µs in log encoding. Its wall, 255,317 µs, is still 47,133 µs under the fastest full copy. The median gap is 65,189 µs. Structure on the median fresh copy was 56 µs. Recheck on the median full copy was 67,717 µs. WAL length stayed 12,168,896, the frame count stayed 2,968, and the checksum stayed 0. Buckets, half, alternating, consecutive, sparse, wide, and the scan update again kept the fresh maximum under the full minimum. The one-row delete stayed near 21 ms. The indexed update's fresh copies were about 1 ms slower, and that gap is the database sync, not the 70 µs recheck.

The structural check is measurable and small. The statement time falls by about the old second checksum, outside the spread of the large deletes. Small statements stay in the sync-dominated band. The page format and the WAL record are unchanged.

## Milestone 41 streaming redo-log checksum

16 Nov 2026, 10:48 PM to 10:49 PM CST, Apple M5. A local experiment folded the redo-log trailer CRC into frame serialization. The streaming CRC and the finished-buffer CRC produced identical WAL bytes. Corruption and recovery tests passed. Two release passes of `profile_milestone41`, seed `0x3100`, three samples at 100,000 rows, did not establish a repeatable latency benefit. The 100,000-row delete-all medians were 228.979 ms streaming versus 235.621 ms one-shot, then 225.265 ms versus 225.861 ms. The measured ranges overlapped. The CRC bit loop still took about 64–69 ms, and the frame copy stayed under about 1.1 ms. The implementation was reverted. It was not committed and it has no pull request. Milestone 40 remains the production baseline.

## Milestone 42 slicing-by-8 checksum

16 Nov 2026, 11:34–11:36 PM CST, Apple M5, 17,179,869,184 bytes of memory, Darwin 25.2.0 arm64, rustc 1.100.0 (`0ef1bc386 2026-11-09`). The checksum is still CRC-32/ISO-HDLC: reflected polynomial `0xEDB88320`, initial state `0xFFFFFFFF`, final invert. Empty input is `0x00000000`. ASCII `123456789` is `0xCBF43926`. Tables are generated from that polynomial. A commit folds eight bytes per step. The one-byte table and the original bit loop stay in the tests. ARM CRC32 and SSE4.2 CRC32 are a different polynomial and are not used. The page format and the WAL record are unchanged. This is not a power-loss test.

### CRC microbenchmark

`profile_crc32_implementations`, release, one buffer per length, five warm repetitions after one cold call. The timed region is the checksum. `std::hint::black_box` keeps the result. Warm time is the median nanoseconds per call. Throughput is that median.

| bytes | bitwise | one-byte table | slicing-by-8 |
| ---: | ---: | ---: | ---: |
| 24 | 105 ns, 218 MiB/s | 12 ns, 1,907 MiB/s | 3 ns, 7,629 MiB/s |
| 64 | 336 ns, 182 MiB/s | 58 ns, 1,052 MiB/s | 11 ns, 5,549 MiB/s |
| 4,096 | 24,623 ns, 159 MiB/s | 7,578 ns, 516 MiB/s | 1,590 ns, 2,457 MiB/s |
| 65,536 | 420,556 ns, 149 MiB/s | 122,185 ns, 512 MiB/s | 25,800 ns, 2,423 MiB/s |
| 1,048,576 | 6,378,986 ns, 157 MiB/s | 1,992,725 ns, 502 MiB/s | 434,334 ns, 2,302 MiB/s |
| 12,582,912 | 77,293,171 ns, 155 MiB/s | 23,122,468 ns, 519 MiB/s | 4,923,942 ns, 2,437 MiB/s |

On a 4 KiB page and on a 12 MiB buffer, slicing-by-8 is about 15 times the bit loop and about 4.7 times the one-byte table. The one-byte table already beats the bit loop by about 3.3 times. The extra factor is large on the buffer sizes a commit checksums, and the extra code is the eight generated tables. That is the implementation a commit uses.

The cold call is slower on the large buffers and agrees with the warm checksum. At 12 MiB the cold times were 78.3 ms, 22.1 ms, and 5.0 ms.

### End-to-end profile

`profile_milestone42`, the release test binary alone, seed `0x3100`. `slice8` is the commit checksum. `bitwise` forces the original bit loop through the same seal and the same trailer. Sample index alternates which arm runs first. Each arm uses a new copy. At 10,000 and 100,000 rows each statement is the median of three copies. At 100 and 1,000 rows it is one copy. Both arms wrote the same log length, the same frame count, and the same result checksum on every copy.

Pass 1 took 22.95 seconds. Its maximum resident set was 308,789,248 bytes and its peak memory footprint was 259,490,464 bytes. Pass 2 took 22.22 seconds, with 312,000,512 and 253,280,928 bytes. Those figures cover every size and both arms. On the 100,000-row delete-all, `scratch_bytes` was 2,875,248 on both arms. The log was 12,168,896 bytes, 2,968 frames, result checksum 0. Dirty pages were 0 heap, 1 index, and 2,967 other.

### 100,000-row medians, pass 1

Times are microseconds.

| kind | slice8 | slice8 range | bitwise | bitwise range | WAL | frames |
| --- | ---: | --- | ---: | --- | ---: | ---: |
| all | 113,615 | 108,341–115,348 | 234,528 | 232,205–234,918 | 12,168,896 | 2,968 |
| buckets | 73,702 | 73,493–75,861 | 186,355 | 186,174–196,218 | 10,906,096 | 2,660 |
| half | 84,912 | 78,798–94,456 | 154,472 | 152,596–176,074 | 7,101,296 | 1,732 |
| alternating | 92,708 | 89,175–97,675 | 212,086 | 208,052–213,023 | 11,537,496 | 2,814 |
| sparse | 56,127 | 55,389–59,730 | 161,401 | 152,026–165,400 | 9,581,796 | 2,337 |
| wide | 68,493 | 66,248–97,068 | 228,807 | 208,009–281,479 | 12,181,196 | 2,971 |
| update-scan | 73,908 | 73,365–80,198 | 142,379 | 141,506–145,164 | 6,309,996 | 1,539 |
| one | 20,213 | 19,475–20,507 | 20,872 | 19,364–21,749 | 36,996 | 9 |
| update-index | 16,002 | 15,881–16,048 | 16,188 | 14,236–19,393 | 12,396 | 3 |
| insert-one | 26,834 | 26,485–27,118 | 26,235 | 26,199–27,993 | 36,996 | 9 |

Delete-all's slicing-by-8 copies sealed in 4,861 µs, 4,977 µs, and 4,849 µs. The trailer CRC was 4,896 µs, 4,911 µs, and 4,942 µs, inside an encode of 5,829 µs, 5,893 µs, and 5,668 µs. The bitwise copies sealed in 66,910 µs, 66,900 µs, and 66,809 µs. The trailer CRC was 66,985 µs, 66,947 µs, and 66,955 µs, inside an encode of 67,838 µs, 67,975 µs, and 67,758 µs. Log sync stayed about 4.5–6.7 ms and database sync about 2.5–5.2 ms on both arms. The median gap is 120.9 ms. The fastest bitwise copy, 232,205 µs, is 116.9 ms above the slowest slicing-by-8 copy.

Buckets, half, alternating, sparse, wide, and the scan update keep the same shape: the slicing-by-8 maximum is below the bitwise minimum. The one-row delete, the indexed update, and the one-row insert stay near 16–27 ms, and their ranges overlap. Structure checks stay under 70 µs.

### 100,000-row medians, pass 2

| kind | slice8 | slice8 range | bitwise | bitwise range |
| --- | ---: | --- | ---: | --- |
| all | 120,404 | 109,621–133,784 | 249,266 | 244,942–256,433 |
| buckets | 76,737 | 73,102–84,183 | 190,514 | 186,052–203,170 |
| half | 78,969 | 77,524–83,186 | 153,747 | 153,097–159,039 |
| alternating | 82,103 | 80,220–87,490 | 198,975 | 198,497–199,646 |
| sparse | 56,174 | 51,146–60,582 | 158,254 | 154,755–159,837 |
| wide | 59,095 | 58,469–59,456 | 184,610 | 184,384–188,766 |
| update-scan | 71,287 | 69,917–72,478 | 137,225 | 135,843–142,420 |
| one | 21,186 | 20,917–21,380 | 20,982 | 20,685–21,027 |
| update-index | 15,904 | 15,686–17,345 | 16,488 | 16,006–16,605 |
| insert-one | 26,107 | 25,565–26,885 | 26,873 | 26,641–27,093 |

The delete-all median gap is 128.9 ms. The slowest slicing-by-8 copy, 133,784 µs, is 111.2 ms under the fastest bitwise copy. Seal on the slicing-by-8 copies was 5,119 µs, 4,874 µs, and 5,783 µs. The trailer CRC was 5,270 µs, 4,905 µs, and 5,007 µs. The bitwise seal was 67,779 µs, 69,483 µs, and 72,539 µs, and the trailer CRC was 67,406 µs, 67,795 µs, and 73,198 µs. WAL length, frame count, and the result checksum stayed 12,168,896, 2,968, and 0.

At 10,000 rows the delete-all medians were 19,207 µs versus 32,026 µs on pass 1 and 20,087 µs versus 33,192 µs on pass 2. Those ranges do not overlap. At 100 and 1,000 rows the statement is still mostly `sync_all`, and the two arms differ by about 1–2 ms.

The persisted checksum matches the bit loop. The large deletes move by about the old checksum time, outside the spread of the copies. Small statements stay in the sync-dominated band. Milestone 41's folded checksum remains rejected. The Milestone 40 rule still applies: a page the editor just sealed is not checksummed a second time, and open, recovery, and migration still recompute the CRC.

## Milestone 43 doomed-page heap patches

16 Nov 2026, 11:52–11:57 PM CST, Apple M5, 17,179,869,184 bytes of memory, Darwin 25.2.0 arm64, rustc 1.100.0 (`0ef1bc386 2026-11-09`). The checksum is the Milestone 42 slicing-by-8 CRC. `profile_milestone43` uses seed `0x3100` and fresh copies. `freed` skips link patches on a heap page that this batch replaces with a free-page image. `patched` is the Milestone 42 batch, which still writes those links and then frees the page. Sample index alternates which arm runs first. At 10,000 and 100,000 rows each statement is three copies. At 1,000 rows it is one copy. This is not a power-loss test.

### Stage split before the heap change

One 100,000-row delete-all on the Milestone 42 path, wall 106,067 µs. Nested stages are not added to their parents. The exclusive sum leaves a 4,526 µs gap.

| stage | µs |
| --- | ---: |
| index mutation after the presence check | 26,447 |
| heap unlink | 18,411 |
| decode of removed rows | 9,650 |
| undo journal | 6,380 |
| trailer CRC | 5,038 |
| page seal | 4,786 |
| log sync | 5,357 |
| database write | 4,731 |
| deleted-id check | 4,381 |
| log truncate | 3,916 |
| database sync | 3,278 |
| presence-map build | 1,867 |
| presence-map lookup | 1,941 |
| candidate filter | 1,112 |

Index maintenance is the largest named stage, about 30 ms including the presence map. The heap unlink is the next CPU stage that the free-page rewrite can avoid. Leaf decodes were 8,440, bulk spans 2, and the log was 12,168,896 bytes with 2,968 frames. The result checksum was 0. Dirty pages were 0 heap, 1 index, and 2,967 other.

### Comparison

Both arms of every copy wrote the same log length, frame count, dirty-page counts, and result checksum. The 100,000-row delete-all stayed at 12,168,896 bytes, 2,968 frames, and checksum 0.

| pass | kind | freed | freed range | patched | patched range |
| --- | --- | ---: | --- | ---: | --- |
| 1 | all | 96,817 | 93,744–101,293 | 105,770 | 105,291–114,764 |
| 2 | all | 103,732 | 100,196–108,180 | 116,474 | 114,604–117,946 |
| 1 | half | 72,032 | 70,511–75,113 | 76,674 | 76,234–79,194 |
| 2 | half | 72,938 | 70,684–73,811 | 78,354 | 77,660–82,005 |

Those four ranges do not overlap. On the first delete-all copy the heap stage was 5,944 µs versus 18,555 µs. On the second pass it was 6,518 µs versus 19,437 µs. Index maintenance stayed near 30 ms on both arms. Half-table heap time on the second pass was 10,969 µs versus 16,913 µs, with the same 7,101,296-byte log.

Buckets, alternating, sparse, and the one-row delete stay inside overlapping ranges. A ten-row delete is about 1 ms apart and is still dominated by `sync_all`. The page format and the WAL record are unchanged.

### Independent M43 closeout, 17 Nov 2026

The final isolated release rerun used the same profile and alternating arm order.
At 100,000 rows, delete-all was 94,964 µs (94,664–96,401) versus
107,680 µs (106,388–108,242); half-table was 71,049 µs
(70,125–71,322) versus 79,051 µs (77,251–79,761). The ranges do not
 overlap. One-row, bucket, alternating, sparse, and wide-delete ranges overlap.
An earlier rerun overlapped concurrent validation and had noisy storage times;
it is not used as the acceptance measurement. The isolated delete-all kept
12,168,896 WAL bytes, 2,968 frames, and result checksum 0.

Review added a four-workload, two-implementation recovery matrix: half-table,
alternating rows, buckets, and delete-all. WAL bytes match exactly. Before-log-sync
rollback, after-log-sync recovery, failed commit sync, and partial checkpoint
recovery pass, including fencing, both indexes, page checksums, and repeated open.
Formatting, strict Clippy, all-target build, and the full test suite passed:
600 passed, 0 failed, 38 ignored, including one doctest. A separate
PROPTEST_CASES=256 storage reliability run passed all 17 tests. These injected
faults are not a physical power-loss test.

## Milestone 44: retained validation leaves — rejected

17 Nov 2026, same Apple M5 environment as the M43 closeout. The production
baseline is the M43 merge `2514ff6`. Structural validation decoded each leaf
in its recursive walk and again in its sibling-link pass. The experiment
retained the first decoded leaf until the link pass, with no cache surviving
validation and no writes during that interval. All occupancy, separator,
ordering, ownership, and sibling-link checks remained. A test-only guard
restored the second read and decode.

Two sequential release runs compared fresh database copies with alternating
arm order: five samples per arm at 10,000 and 100,000 rows, one at 1,000.
The workload matrix covered one row, ten rows, buckets, half, alternating,
consecutive, sparse, all, and wide deletes. All syncs remained enabled.

100,000-row statement times in microseconds:

| pass | workload | retained median | retained range | M43 median | M43 range |
| --- | --- | ---: | --- | ---: | --- |
| 1 | all | 94,213 | 92,849–95,845 | 93,751 | 92,198–95,233 |
| 2 | all | 95,533 | 92,937–100,940 | 97,144 | 95,631–98,425 |
| 1 | half | 70,475 | 68,747–74,903 | 70,525 | 70,106–72,725 |
| 2 | half | 70,524 | 69,755–72,644 | 72,835 | 69,133–76,342 |

All nine 100,000-row workload ranges overlap in both passes. Delete-all leaf
decodes fall from 8,440 to 6,399, but median index time moves only from
29,520 to 29,135 µs in pass 1 and 30,376 to 30,190 µs in pass 2.
Delete-all WAL stays 12,168,896 bytes, 2,968 frames, result checksum 0.
The existing scratch counter does not include the new retained leaf vectors;
this experiment adds temporary memory and allocation lifetime, so its unchanged
scratch counter is not evidence of unchanged peak memory.

Formatting, strict Clippy, all-target build, and the full experimental suite
passed: 603 passed, 0 failed, 39 ignored, including one doctest. All 17 storage
reliability tests passed separately with PROPTEST_CASES=256. Differential tests
compared database bytes, WAL bytes, row IDs, both indexes, and reopening. Both
arms passed pre-sync rollback, post-sync recovery, failed commit sync, partial
checkpoint recovery, fencing, repeated reopening, preexisting B+ tree corruption,
and reconstruction allocation/write/free fault tests. These are injected faults,
not physical power-loss tests.

Decision: do not merge the implementation. Fewer decodes did not demonstrate a
repeatable end-to-end benefit. This rejects this validation-retention variant,
not every possible bulk-tree optimization. Production remains M43. The full
experiment is preserved locally on `experiment/milestone-44-leaf-retention`,
commit `e3ab50b09dc21f84541b156a4e2c37e17d6af161`; it is not pushed or merged.
The archived patch SHA-256 is
`a30df9bd4a7e6442dbd3bb5cead2bb3bc8d3491893dc1490cf96782185887846`.
Only this measurement and rejection note belongs in the M44 pull request.


## Milestone 45: decode an updated heap record once

17 Nov 2026, Apple M5, release tests, seed `0x3100`, durable syncs enabled.
The starting point is M44 merge `fa1adeb`, whose production source is M43.
A fresh `profile_milestone39` measured a 50,000-row non-indexed update at
69,929 µs, including 37,438 µs in apply and 5,103 µs in comparison.
The editor decoded each changed record once for comparison, again for old
index values, and again for links. The new path retains the first complete
decoded record until that row is rewritten. No page changes between comparison
and use. Each subsequent row reads its current slot, so earlier relocation
and neighbor-link edits are observed. Unchanged rows still decode and compare.
No cross-row or cross-statement record cache is introduced.

`ForceRepeatedUpdateDecode` restores the old three-decode path in tests only.
`profile_milestone45` uses fresh copies, one read warmup, five samples per arm
at 10,000 and 100,000 rows, one at 1,000, alternating arm order. All syncs
remain enabled. Two isolated runs measured the following microseconds for
`UPDATE users SET name = 'edited' WHERE active = TRUE` at 100,000 rows:

| pass | single decode median | range | repeated median | range |
| --- | ---: | --- | ---: | --- |
| 1 | 61,937 | 59,323–62,946 | 69,505 | 67,211–71,624 |
| 2 | 62,699 | 59,725–66,337 | 69,566 | 67,110–71,228 |

The reduction is 9.9–10.9%, with non-overlapping ranges in both passes.
Pass 2 explicitly drops the comparison record before the repeated decodes,
matching the old allocation lifetime. One-row updates, inserts, and delete-all
have overlapping ranges; no improvement is claimed for those controls.
Both arms retain 6,309,996 WAL bytes and 1,539 frames for the large update,
with result checksum 5,001,151,280. Page and WAL formats are unchanged.

Validation: formatting, strict Clippy, all-target build, full suite (602 passed,
0 failed, 39 ignored, including one doctest), and all 17 storage reliability
tests with `PROPTEST_CASES=256`. Expanded differential tests also pass for
no-op/no-match updates, NULL and duplicate index keys, growing/shrinking text,
neighbor relocation, database bytes, row IDs/counters, both indexes, and reopen.
The four-workload recovery matrix compares exact WAL bytes in both modes,
pre-sync rollback, post-sync recovery, ambiguous commit-sync failure, partial
checkpoint, fencing, checksums, and repeated reopen. These are injected faults,
not physical power-loss tests. An initially added arithmetic SQL case was
corrected to supported constant assignment before the targeted tests passed.

Decision: merge. The next candidate is repeated whole-vector free-list sorting
on page release; it has not been optimized in this milestone. Rejected M37,
M38, M41, and M44 implementations remain absent.

## Milestone 46: maintain sorted free-page IDs by insertion

17 Nov 2026, Apple M5, starting at M45 merge `2104d04`. The M43-style
profile attributed about 6 ms of delete-all to heap edits and 30 ms to index
edits. Both paths release pages through `free_page`, which appended an ID,
sorted the whole free vector, and deduplicated it on every release.

Open already validates unique free IDs and sorts them; relayout sorts and
deduplicates its output; allocation pops the largest ID. Binary search and
insertion therefore preserve the exact list after every release, including
repeated IDs, without sorting the existing prefix again. The free-page image,
dirty-page check, relayout, allocation order, and durability path are unchanged.
Insertion can still move O(n) IDs; this is not a claim of constant-time release.
There is no additional persistent or temporary index of free IDs.

`profile_milestone46` compares this path with test-only `ForceFreeListSort`.
Fresh copies, read warmup, alternating arm order, five durable samples per arm
at 10,000/100,000 rows and one at 1,000, nine deletion patterns, seed `0x3100`.
Two isolated release passes measured 100,000-row delete-all in microseconds:

| pass | insertion median | range | whole sort median | range |
| --- | ---: | --- | ---: | --- |
| 1 | 82,292 | 80,953–85,406 | 94,451 | 93,724–95,807 |
| 2 | 82,221 | 81,797–82,794 | 94,134 | 89,577–95,375 |

Delete-all improves 12.7–12.9%, with non-overlapping ranges in both passes.
Pass 1 median heap editing is 1,286 versus 5,952 µs, and index editing is
22,875 versus 29,692 µs. Decode, seal, and WAL CRC are essentially unchanged.
The log stays 12,168,896 bytes / 2,968 frames, result checksum 0. Half-table
medians improve from 70,761 to 67,079 µs and 70,289 to 67,022 µs, but pass 1
ranges overlap. Other workloads generally overlap; no broad improvement claim
is based on those. The measured benefit is not a WAL-size reduction.

Validation: formatting, strict Clippy, all-target build, full suite 607 passed,
0 failed, 40 ignored, including one doctest. All 17 storage reliability tests
pass with `PROPTEST_CASES=256`; both new free-list tests pass separately with
`PROPTEST_CASES=512`. A BTreeSet reference checks randomized release/reallocate
sequences; descending and duplicate releases cover 8,192 IDs. Differential SQL
checks exact database/WAL bytes, results, IDs, indexes, and delete/insert/relocate
reuse sequences. A 1,100-row fixture with 3,000-byte values crosses inline
free-list capacity, deletes, reinserts 1,050 wide rows, deletes again, and
reopens each step. Partial-checkpoint recovery also matches across the overflow
case. The four-workload two-mode matrix retains pre-sync rollback, post-sync
recovery, commit-sync ambiguity, fencing, and repeated reopen. Fault injection
is not a physical power-loss test.

Decision: merge. Page/WAL formats are unchanged, as are the rejected experiments.
The next small candidate is the temporary raw-byte copy before heap decoding;
its statement-level benefit has not yet been established.

## Milestone 47: borrowed heap-record bytes — not adopted

17 Nov 2026, Apple M5, starting at M46 merge `0ac7115`. A fresh M39 profile
measured delete-all at 80,022 µs, including 9,422 µs of record decoding and
22,283 µs of index editing. The experiment removed the temporary raw-cell
`Vec<u8>` before the existing owned record decoder in comparison, old-value,
and link reads. The same decoder and error mapping ran; no borrowed value
survived a page edit. Test-only `ForceRecordCopy` restored the byte copy.

`profile_milestone47` compared fresh database copies, alternating arm order,
one read warmup, seed `0x3100`, with all durable syncs enabled. Two passes used
five samples per arm at 10,000 and 100,000 rows. A third pass used fifteen via
`RUSTDB_PROFILE_SAMPLES=15` to investigate the smaller-workload timing concern.
Each pass also covered indexed update, insert, half delete, and bucket delete.
The profile labels `single` and `repeated` mean borrowed and copied bytes here.

Statement medians in microseconds:

| workload | pass | borrowed | copied | observation |
| --- | --- | ---: | ---: | --- |
| 100,000-row delete-all | 1 | 79,878 | 81,958 | ranges overlap |
| 100,000-row delete-all | 2 | 79,746 | 81,937 | ranges overlap |
| 100,000-row delete-all | 3 | 79,124 | 81,389 | 14/15 pairs faster; ranges overlap |
| 100,000-row bucket delete | 1 | 70,553 | 72,889 | ranges disjoint |
| 100,000-row bucket delete | 2 | 71,351 | 73,548 | ranges overlap narrowly |
| 100,000-row bucket delete | 3 | 71,609 | 73,408 | 15/15 pairs faster |
| update 5,000 of 10,000 rows | 1 | 24,313 | 23,564 | borrowed median slower |
| update 5,000 of 10,000 rows | 2 | 24,147 | 24,156 | effectively equal |
| update 5,000 of 10,000 rows | 3 | 23,582 | 22,614 | borrowed slower in 13/15 pairs |

The large-delete benefit is real evidence, not simply fewer allocations:
pass 3 paired median savings were 2,224 µs for all and 2,096 µs for buckets.
However, the smaller update's pass 3 paired median difference was -972 µs.
Its median WAL sync was 4,165 versus 3,559 µs; apply-rest was 9,041 versus
9,128 µs. Much of the wall-time difference therefore appears in sync timing,
not extra decode CPU. These measurements cannot establish that borrowing itself
causes the slowdown, but neither do they justify dismissing the tradeoff.
No improvement is claimed for small statements. Delete-all retained
12,168,896 WAL bytes / 2,968 frames / checksum 0 throughout.

Experimental formatting, strict Clippy, all-target build, full suite
(610 passed, 0 failed, 41 ignored, including one doctest), and all 17 storage
reliability tests with `PROPTEST_CASES=256` passed. Update and delete comparisons
covered database/WAL bytes, IDs, indexes, relocation, no-op/no-match, NULL and
duplicate keys, rollback, recovery, sync ambiguity, partial checkpoint, fencing,
and repeated reopen. The final change after that full suite only made the
ignored benchmark sample count configurable; Clippy and the release profile
passed again. These are injected faults, not physical power-loss tests.

Decision: do not adopt this experiment in production. Its modest large-workload
benefit comes with an unresolved smaller-update wall-time concern. This is not
a claim that the optimization is incorrect or never worthwhile. Production
remains M46; this milestone commits only this report. The full implementation
and tests are preserved locally on `experiment/milestone-47-borrowed-records`,
commit `aa58aa32ecbe7bfc782f57ac96891149f5a54b8e`, not pushed or merged.
Patch and raw logs are archived at
`/private/tmp/rustdb-milestone-47-backup-20261117-uGmx6T`.
Patch SHA-256: `56be13c59eef3164d683a8b0883da86a0c7c29a923ebcc17088fc5c4540b0024`.

This engineering pass stops after the two accepted improvements and this
measured tradeoff. Further work should resolve the small-update sync interaction
or independently profile the remaining index-edit/full-image INSERT costs
before introducing another optimization. Existing M37/M38/M41/M44 archives and
rejections remain intact; no page/WAL format or recovery guarantee changed.

## Milestone 48: ordered stored-row lookup

17 Nov 2026, Apple M5, baseline M47 report merge `984cad1` (M46 production
source). `rewrite_changes` and `deleted_positions` built a complete row-ID map
before resolving even a single requested row. The new `RowPositions` first
checks strict increasing order. That proves uniqueness and permits binary search
without allocating the map. Unordered vectors use the original map construction
and first-duplicate error. Nothing sorts or renumbers stored IDs.

The plan is local to one editor operation. Update rewrites change values and
links but never the stored row-ID vector; delete resolves all positions before
compaction. Request validation remains interleaved with update edits, preserving
an earlier corrupt-record error over a later missing ID. Zero/counter checks,
duplicate requests, original positions, and the order of errors are unchanged.
The ordered check is still O(n), not constant time. The lookup map is avoided,
but snapshot cloning and other validation allocations remain.

`ForceRowMap` restores the original lookup in test builds. `profile_milestone48`
uses release tests, seed `0x3100`, one read warmup per fresh copy, alternating arm
order, durable syncs, five samples per arm at 10,000/100,000 rows and three at
1,000. Two isolated passes measured these statement medians in microseconds at
100,000 stored rows:

| workload | pass | ordered | map | ordered range | map range |
| --- | --- | ---: | ---: | --- | --- |
| single delete | 1 | 17,963 | 20,327 | 17,022–18,304 | 19,546–20,803 |
| single delete | 2 | 18,250 | 19,252 | 18,011–19,301 | 16,719–19,651 |
| indexed update | 1 | 13,681 | 15,521 | 13,092–14,079 | 13,651–15,683 |
| indexed update | 2 | 14,007 | 15,778 | 13,272–14,307 | 14,903–16,151 |
| half delete | 1 | 64,394 | 66,208 | 63,191–65,500 | 65,439–66,690 |
| half delete | 2 | 64,895 | 66,577 | 63,231–65,450 | 65,586–68,027 |
| delete-all | 1 | 82,919 | 85,224 | 82,212–88,494 | 84,166–86,544 |
| delete-all | 2 | 83,333 | 84,806 | 80,780–85,103 | 81,167–86,547 |

Indexed update improves 11.2–11.9%; single delete improves 5.2–11.6% by median.
Each is faster in 9/10 paired copies across the two passes; paired median savings
are 1,734 and 1,799 µs respectively. Some ranges overlap because storage timing
varies; no claim is made that every statement is faster. Pass 1 single-delete
validation falls from 1,443 to 23 µs, and indexed-update apply from 1,408 to
65 µs. Delete-all validation falls from 3,543 to 1,802 µs. Small updates and
unchanged INSERT controls have overlapping ranges. Ten-row-delete medians move
in opposite directions between passes, so no gain is claimed there.

Both arms retain results, checksum, WAL size, and frames. Single delete writes
36,996 bytes / 9 frames; indexed update 12,396 / 3; delete-all 12,168,896 /
2,968 with checksum 0. Page/WAL formats, checksums, and syncs are unchanged.

Validation: formatting, strict Clippy, all-target build, 615 tests passed,
0 failed, 41 ignored, including a doctest. Three lookup tests pass with
`PROPTEST_CASES=512`, including randomized ordered/unordered/duplicate IDs checked
against a linear reference, extreme u64 IDs, and explicit error priority. All
17 storage reliability tests pass with `PROPTEST_CASES=256`. Actual persisted
unordered-ID fixtures retain order, indexes, failed-update rollback, exact WAL,
post-sync recovery, deletion, and a subsequent update. A corrupt first record
still wins over a later missing requested ID in both modes. SQL differential
and two-mode update/delete recovery matrices retain exact database/WAL bytes,
row counters, both indexes, relocation, no-op/no-match, rollback, sync ambiguity,
partial checkpoint, fencing, and repeated reopen. A fixture initially omitted
the explicit migration needed for indexes; its setup was corrected before the
final passing suite. Fault injection is not a physical power-loss test.

Decision: merge. M47's borrowed-record experiment remains archived. A separate
INSERT candidate is the redundant full-table image clone in `publish_indexes`;
this milestone does not change that path.

## Milestone 49: borrow validated publish images

17 Nov 2026, Apple M5, baseline M48 merge `44c2dc8`. A fresh M39 profile
measured one INSERT into a 100,000-row table at 26,424 µs and a 32-row INSERT
at 26,023 µs. Their preparation timers were 5,524 and 4,860 µs. This timer
combines `Table::image` construction in `Database::publish` with the second deep
copy in `Store::publish_indexes`; it is not a measurement of the second copy
alone. The implementation review found that the editor only reads the supplied
images and returns owned pages/snapshot, so the second copy is unnecessary.

`Editor::apply` now accepts ordered references to the validated table images.
The original image construction, full validation, ordering, incremental editing,
WAL serialization, syncs, and recovery path are unchanged. Rust keeps the input
images borrowed for the synchronous call; no reference is stored in `Prepared`.
A test-only `ForcePublishImageCopy` restores deep copies before editing.
This removes one full image copy, not all cloning or all O(n) INSERT work.
Peak RSS was not measured.

`profile_milestone49` uses fresh database copies, one read warmup, alternating
arm order, durable syncs, seed `0x3100`, five samples per arm at 10,000 and
100,000 rows, three at 1,000. Two isolated release passes measured microseconds
for inserting into 100,000 existing rows:

| workload | pass | borrowed median | copied median | borrowed range | copied range |
| --- | --- | ---: | ---: | --- | --- |
| one row | 1 | 21,366 | 24,886 | 20,218–22,567 | 23,559–26,465 |
| one row | 2 | 22,037 | 27,025 | 20,907–24,613 | 24,994–29,721 |
| 32 rows | 1 | 20,614 | 25,070 | 19,597–22,065 | 24,686–26,299 |
| 32 rows | 2 | 20,957 | 26,117 | 20,384–27,948 | 24,016–37,497 |

One-row INSERT improves 14.1–18.5%; 32-row INSERT improves 17.8–19.8% by median.
Each workload is faster in all 10 paired copies across the two passes. Paired
median savings are 4,208.5 and 4,144.5 µs. The second batch run has overlapping
ranges and a large outlier; paired results are reported rather than claiming
all ranges are disjoint. Pass 1 preparation falls from 4,830 to 2,472 µs for
one row and 4,773 to 2,443 µs for a batch. Initial image creation remains.
Indexed-update and delete-all controls overlap; no speedup is claimed for them.
The runs differ in absolute control times, so comparisons are within each run.
Pass 1's inherited labels `ordered`/`mapped` mean borrowed/copied images; pass 2
and the committed benchmark use explicit `borrowed`/`copied` and `copy` labels.

One row retains WAL 36,996 bytes / 9 frames / checksum 5,001,582,569. The batch
retains 41,096 bytes / 10 frames / checksum 5,004,683,315. Page/WAL formats,
checksums, full-image validation, and durability guarantees are unchanged.

Validation: formatting, strict Clippy, all-target build, 617 tests passed,
0 failed, 42 ignored, including a doctest; all 17 storage reliability tests pass
with `PROPTEST_CASES=256`. New differential tests compare results, IDs/counters,
exact database/WAL bytes, and reopened tables for one/batch/other-table inserts,
CREATE/DROP TABLE, CREATE/DROP INDEX, and an update control. Both modes pass
single/batch/wide/other-table insert rollback, after-log-sync recovery,
commit-sync ambiguity, partial checkpoint, fencing, and repeated reopen.
The final benchmark-label cleanup was checked with formatting and strict Clippy;
it changes no production or correctness-test behavior. These injected faults
are not physical power-loss tests.

Decision: merge. M37/M38/M41/M44/M47 experiments remain absent. This completes
the targeted row-lookup and duplicate-image-copy improvements. Further INSERT
work would need to address the first image construction and full-image validation
with their correctness boundaries explicitly preserved; neither is bypassed here.

## Milestone 50: account for INSERT preparation and cleanup

17 Nov 2026, Apple M5, Darwin 25.2.0 arm64, Rust 1.100.0, baseline M49
merge `cd1f5c4`. This is a measurement milestone, with no claimed speedup.
The M49 follow-up left roughly 7 ms of a 100,000-row INSERT outside the
existing timers. The gap was not all validation: durable rollback preparation
copies the table before `memory` starts, and both that copy and the original
publish image are destroyed outside the old intervals.

New optional timers cover durable preparation, undo cleanup, image construction,
full image validation, image cleanup, reference ordering, store snapshot cloning,
snapshot installation, and the enclosing publish call. Validation counters count
full-image calls and rows; selective update/delete audits are deliberately not
included. No validation, allocation, persistence, or recovery check is removed.
The cleanup wrappers exist only in tests, drop at the original scope exit, and
give ownership back to rollback without an early drop. The other timers use the
existing optional recorder, adding no production clock samples. The preexisting
durable-snapshot diagnostic clock is unchanged.

Accounting adds only disjoint intervals. `image_build` is inside `prepare`,
`snapshot_clone` is inside `apply`, and `publish_total` encloses publish work;
none is added again. Existing planning/undo timers remain inside `memory`.
Signed residuals are reported, with integer-microsecond rounding. Tests check
the accounting with synthetic durations rather than timing thresholds.

Run `cargo test --release --locked --lib profile_milestone50 -- --ignored --nocapture`.
Two isolated passes use seed `0x3100`, durable syncs, fresh database copies,
one read warmup, and five alternating recorder-off/on pairs for each of one-row
INSERT, 32-row INSERT, and indexed UPDATE at 1,000/10,000/100,000 rows.
Each pair compares results, result checksum, and exact database bytes outside
the timed statement. The table below reports individual phase medians in µs
at 100,000 existing rows; medians of components need not sum to a median total.

| phase | one row, pass 1 | one row, pass 2 | 32 rows, pass 1 | 32 rows, pass 2 |
| --- | ---: | ---: | ---: | ---: |
| statement wall | 20,693 | 21,122 | 20,975 | 20,817 |
| old unexplained gap | 7,146 | 6,756 | 7,106 | 6,772 |
| durable undo preparation | 2,476 | 2,229 | 2,423 | 2,298 |
| undo cleanup | 1,580 | 1,558 | 1,584 | 1,546 |
| full image validation | 1,553 | 1,473 | 1,562 | 1,432 |
| image cleanup | 1,541 | 1,426 | 1,496 | 1,415 |
| new unexplained gap | 85 | 95 | 102 | 91 |
| image build (inside prepare) | 2,447 | 2,122 | 2,402 | 2,225 |
| store snapshot clone (inside apply) | 23 | 24 | 24 | 23 |
| snapshot installation | 1 | 1 | 1 | 1 |

The new residual is about 1.2–1.4% of the old gap for one row and 1.3–1.4%
for a batch. The large costs are the rollback copy and disposal, full validation,
and original-image disposal; store snapshot cloning is comparatively small.
The original image build costs another 2.1–2.4 ms already inside preparation.
Exactly one full validation visits 100,001 or 100,032 rows. WAL output stays
36,996 bytes / 9 frames for one row and 41,096 bytes / 10 frames for a batch.
The indexed UPDATE control records zero full-image validations and retains a
1.57–1.66 ms residual; M50 does not claim to explain that separate selective path.

Recorder-off/on statement medians and ranges at 100,000 rows, in µs:

| workload | pass | off median (range) | on median (range) |
| --- | --- | --- | --- |
| one row | 1 | 21,415 (20,388–22,361) | 20,693 (20,223–22,387) |
| one row | 2 | 21,597 (19,457–24,771) | 21,122 (19,834–21,969) |
| 32 rows | 1 | 21,479 (20,604–22,270) | 20,975 (20,648–21,037) |
| 32 rows | 2 | 21,051 (20,651–21,586) | 20,817 (19,070–21,246) |
| indexed update | 1 | 12,700 (12,457–13,324) | 13,822 (13,437–14,091) |
| indexed update | 2 | 13,978 (12,216–14,513) | 13,439 (12,916–14,095) |

These durable timings are noisy: the update effect changes sign across passes,
and the 10,000-row batch in pass 2 measures 11,074 µs off versus 13,042 on.
Do not interpret recorder-on wins as optimizations or claim a tight overhead
bound. Both arms use the same test binary and test-only cleanup wrappers;
this comparison measures enabling the entire recorder, not the wrappers'
structural effect or the new timers in isolation. Attribution is repeatable,
but a future optimization needs its own paired baseline comparison.

Validation: formatting, strict Clippy, all-target build, and the full locked
test suite pass: 621 passed, 0 failed, 43 ignored, including one doctest.
All 17 storage reliability tests also pass with `PROPTEST_CASES=256`.
New tests compare recording on/off results, row IDs/counters, exact file bytes,
reopened rows and both indexes, plus exact WAL bytes. Single/batch/other-table/
wide INSERTs cover precommit rollback, after-log-sync recovery, ambiguous sync,
partial checkpoint, fencing, repeated reopen, and application type errors.
The ownership wrapper is checked for scope exit, consumed ownership, and unwind.
These are injected failures, not physical power-loss tests.

Decision: merge the diagnostic improvement. Page/WAL formats, checksums, and
recovery guarantees stay unchanged; M37/M38/M41/M44/M47 experiments remain absent.
The next candidate is an INSERT-specific rollback journal replacing the whole
table snapshot, subject to atomic batch insertion, row-ID/counter restoration,
index restoration, failure tests, and fresh measured benefit. M50 establishes
the evidence for investigating that change; it does not implement it.

## Milestone 51: restore INSERT from its append boundary

18 Nov 2026, Apple M5, Rust 1.100.0. Baseline M50 merge `b776baf`.
M50 measured the full-table rollback copy and its disposal at roughly 4 ms
for INSERT into 100,000 existing rows. INSERT appends values and stable IDs;
it does not alter existing rows, schema, or the database's index definitions.
The store builds and commits changed index pages independently.

The durable INSERT undo now retains the table name, original row count, and
original next-row-ID counter. Before-commit failure checks the appended suffix's
length, consecutive IDs, counter, and position-map entries before removing any
memory. It then removes those positions, truncates rows/IDs, and restores the
counter. Restore costs scale with appended rows, with no new allocation in the
successful restore path. The original vector/map capacities may remain enlarged
after a failed insert; logical state is restored. If restoration cannot be
confirmed, the database is fenced until reopen. After-commit/ambiguous failures
retain the existing recovery behavior and never apply the undo.

The old full-table snapshot remains behind `ForceFullUndo` for differential
tests and benchmarks. INSERT validation and application order are unchanged.
The first publish image construction, full-image validation, index maintenance,
page/WAL encoding, checksums, and durability barriers remain unchanged. This
does not make the entire INSERT path constant-time or eliminate its O(n) image
work. M37/M38/M41/M44/M47 rejected experiments remain absent.

New tests compare snapshot and append undo for repeated rollback/retry sequences
with deletion gaps, row IDs/counters/positions, exact database bytes, and both
indexes. Single/batch/other-table/wide INSERTs cover exact WAL equality, pre-sync
rollback, after-log-sync recovery, ambiguous commit sync, partial checkpoint,
fencing and repeated reopen. A forced undo failure must fence until reopen.
Boundary tests cover malformed restore metadata/positions, an empty table, and
row IDs near u64::MAX. Existing atomic batch/type/overflow tests remain in the
full suite. Injected failures are not physical power-loss testing.

`cargo test --release --locked --lib profile_milestone51 -- --ignored --nocapture`
uses fresh copies, durable syncs, one read warmup, seed `0x3100`, and five pairs
per workload at 1,000/10,000/100,000 rows, alternating execution order. Both arms
have recording enabled. The indexed UPDATE control deliberately uses the same
implementation in both arms. Results, checksums, exact database bytes, WAL byte
counts and frame counts are compared outside the timed statement. Exact WAL
content is additionally checked by the recovery tests. No peak RSS measurement
or timing assertion is used.

Two isolated release passes measured µs at 100,000 existing rows:

| workload | pass | append median (range) | snapshot median (range) | median improvement |
| --- | --- | --- | --- | --- |
| one row | 1 | 18,648 (16,690–20,217) | 23,464 (21,798–31,077) | 20.5% |
| one row | 2 | 17,575 (16,417–18,310) | 21,918 (21,414–22,223) | 19.8% |
| 32 rows | 1 | 17,831 (17,004–18,077) | 22,011 (21,334–23,053) | 19.0% |
| 32 rows | 2 | 16,282 (15,497–17,610) | 20,858 (19,773–21,947) | 21.9% |

Both INSERT workloads improve in all ten paired copies across both passes.
Paired median savings are 5,108/3,839 µs for one row and 4,330/4,337 µs for
32 rows in passes 1/2. Pass 1 durable preparation/undo disposal medians fall
from 3,180/1,613 µs to below the timer's 1 µs reporting resolution for one row,
and from 2,490/1,534 µs to below 1 µs for the batch. Sub-microsecond reports
are not zero execution cost.

Small tables do not show a reliable wall-time improvement. At 1,000 rows,
one-row medians are 12,122 vs 11,300 µs in pass 1 and 10,766 vs 10,192 in
pass 2 (append vs snapshot). At 10,000 rows, one-row medians are 11,793 vs
12,400 and 12,140 vs 11,997; batch medians are 13,215 vs 12,443 and 12,150
vs 12,102. The identical-path UPDATE control also shows substantial timing
variation: at 100,000 rows its two arms measure 13,316 vs 14,507 µs in pass 1
and 13,025 vs 13,165 in pass 2. No control speedup or small-table speedup is
claimed. Durable sync noise and allocator/cache effects limit precision; the
large-table benefit is supported by both disjoint ranges and paired results.

At 100,000 rows, one-row INSERT retains WAL 36,996 bytes / 9 frames / result
checksum 5,001,582,569; the batch retains 41,096 bytes / 10 frames / checksum
5,004,683,315. Every paired database file is byte-identical.

Validation: formatting, strict Clippy, all-target build, full locked suite
625 passed / 0 failed / 44 ignored (including a doctest), and all 17 storage
reliability tests with `PROPTEST_CASES=256`. Both release profile passes pass.
An existing test's snapshot-count expectation for ordinary INSERT changes from
one to zero; its row-ID expectations are unchanged.

Decision: merge. The requested INSERT rollback-copy optimization has measured
benefit with recovery checks preserved. Further INSERT work still needs to
address the first publish image and its cleanup/validation. A next milestone
should profile that remaining path and establish whether borrowing live table
rows can preserve its validation and ownership boundaries before implementation.

## Milestone 52: borrow live tables during full publish

18 Nov 2026, Apple M5, Rust 1.100.0. Baseline M51 merge `829fe84`.
After removing INSERT's rollback snapshot, the remaining publish path still
deep-copied all row values into `TableImage` and destroyed those copies after
commit. The editor only needs read-only access during its synchronous call.

Full publish now constructs a small view per table, borrowing the name, schema,
row-ID slice, and row-value slice. It does not allocate a per-row reference list
or clone row values. Owned images and live views share the same validation and
editor logic through a row-view adapter. The editor returns owned prepared
pages and a snapshot, with no references to the input. Rust's borrows keep the
tables immutable while the separate store field is being changed.

Validation still checks table names, counters, duplicate/out-of-range IDs,
row width/types, and record size in the same order for aligned inputs. Live
views additionally reject mismatched row-ID/value lengths before iteration;
the old image-building zip could otherwise truncate inconsistent internal
vectors. Store fences are checked before editing. Page/WAL formats, encoding,
checksums, index maintenance and commit/recovery boundaries are unchanged.
The selected UPDATE/DELETE paths are unchanged. Full publish for schema changes
also uses the borrowed views and is covered by differential tests.

`ForceOwnedPublish` retains the M51 image-construction path for comparison.
The earlier forced second-copy guard also selects owned input, preserving that
reference path. The existing `publish_images` test counter now explicitly counts
tables supplied to full publish, whether views or owned images; it is not an
allocation counter. The storage snapshot and row-ID scratch vectors remain,
and validation still visits every row: this is not an O(1) INSERT claim.

New tests check that views point at the original schema/value storage, compare
validation errors for valid/invalid owned and borrowed input, and reject both
directions of row-ID/value length mismatch. Differential statements include
one/batch/other-table INSERT, CREATE/DROP TABLE, CREATE/DROP INDEX and an UPDATE
control, comparing results, IDs/counters, exact database/WAL bytes and reopened
queries. Single/batch/wide/other-table INSERT recovery covers pre-sync rollback,
after-log-sync recovery, ambiguous commit sync, partial checkpoint, fencing and
repeated reopen. These are injected failures, not physical power-loss tests.

Run `cargo test --release --locked --lib profile_milestone52 -- --ignored --nocapture`.
Two isolated release passes use fresh database copies, durable syncs, seed
`0x3100`, one read warmup, and five alternating borrowed/owned pairs per workload
at 1,000/10,000/100,000 rows. Both arms use the common validator/editor and have
recording enabled; the owned arm adds the original image construction and
disposal. The UPDATE control uses the unchanged selective path in both arms.
Each pair compares results, checksums, exact database bytes, WAL byte counts,
and frame counts outside the timed statement. No timing assertions or peak RSS
measurements are used.

Two isolated release passes measured µs at 100,000 existing rows:

| workload | pass | borrowed median (range) | owned median (range) | median improvement |
| --- | --- | --- | --- | --- |
| one row | 1 | 13,050 (11,856–13,185) | 17,616 (16,370–18,097) | 25.9% |
| one row | 2 | 13,672 (12,481–14,320) | 18,347 (15,761–18,761) | 25.5% |
| 32 rows | 1 | 13,790 (12,777–14,324) | 17,365 (16,124–25,334) | 20.6% |
| 32 rows | 2 | 13,737 (13,103–14,440) | 18,088 (15,090–19,366) | 24.1% |

Both INSERT workloads improve in all ten paired copies across both passes.
Paired median savings are 4,566/4,460 µs for one row and 4,129/4,360 µs for
32 rows in passes 1/2. Pass 1 owned-image preparation/disposal medians are
2,550/1,571 µs for one row and 2,507/1,530 µs for the batch. Borrowed-view
preparation reports below 1 µs; there are no owned row images to dispose.
A sub-microsecond report is not zero execution cost. Full validation remains.

Small-table results do not establish a benefit. At 1,000 rows, one-row medians
are 11,244 vs 10,261 µs in pass 1 and 11,281 vs 10,415 in pass 2 (borrowed vs
owned), so both small-table runs are slower. Batch medians are 11,990 vs 11,620
and 10,031 vs 11,449. At 10,000 rows, one-row medians are 12,171 vs 11,886 and
11,065 vs 13,559; batch medians are 12,521 vs 12,250 and 10,576 vs 11,104.
These mixed results are reported without a small-table speedup claim.
The unchanged UPDATE control at 100,000 rows measures 14,508 vs 17,434 µs
in pass 1 and 14,874 vs 13,299 in pass 2. Pass 1 includes control outliers
of 71,533 and 37,584 µs; they are retained, not discarded. Sync/host noise
limits precision. The large-table INSERT result has disjoint ranges and wins
every pair in both runs, while the control changes sign.

One-row INSERT retains WAL 36,996 bytes / 9 frames / result checksum
5,001,582,569; the batch retains 41,096 bytes / 10 frames / checksum
5,004,683,315. Every paired database file is byte-identical. Exact WAL bytes
also match in the new INSERT and schema-change differential tests.

Validation: formatting, strict Clippy, all-target build, full locked suite
629 passed / 0 failed / 45 ignored (including a doctest), all 17 storage
reliability tests with `PROPTEST_CASES=256`, and both release profile passes.
The validation fixture was strengthened to include valid full-width rows and
an oversized record after the initial focused run; the full suite covers that
final fixture. Production code is identical in both profile passes.

Decision: merge. The remaining full publish deep copy is removed with measured
large-table benefit and recovery checks preserved. M37/M38/M41/M44/M47 rejected
experiments remain absent. Further work should re-profile the remaining
validation and durable I/O costs before selecting another optimization; this
milestone does not bypass validation or weaken syncing to chase lower timings.

## Milestone 53: prove ordered row-ID uniqueness before validation

19 Nov 2026, Apple M5, Rust 1.100.0, baseline M52 merge `17dae09`.
Fresh `profile_milestone50` on M52 found full-image validation at 1,520–1,622 µs
for one INSERT into 100,000 existing rows. Durable syncs dominate the rest;
this milestone does not weaken them. M52's PR was merged, its feature-head
manual CI had passed, and its later main push run was cancelled. M53 runs the
complete local checks and requires its own exact-head CI before merging.

Full validation previously allocated a HashSet of every row ID. It now checks
whether IDs are strictly increasing, for both owned images and live views.
Strict increase proves uniqueness, allowing the per-row loop to omit the set.
Unordered or duplicate IDs use the original hash-set path. The prepass reports
no errors and runs only after length alignment is checked, so a later duplicate
cannot mask an earlier value/type/size error. Every row still gets its counter,
width, type and record-size checks. Names and table ordering are unchanged.
No page/WAL format, checksum, index, commit or recovery behavior changes.

The checked property is not assumed from the table representation. Empty,
single-row, gapped, reversed, duplicate, zero and near-u64::MAX IDs are covered.
`ForceValidationHash` restores the original duplicate-ID algorithm for tests.
A property test compares exact errors on owned and live representations with
random IDs, counters, value types and row widths, including sorted/deduplicated
cases. 1,024 extended cases pass. Fixed tests ensure an earlier type error wins
over a later duplicate. Differential INSERT/schema-edit tests compare results,
row IDs/counters, database/WAL bytes and reopened queries. Single/batch/wide/
other-table INSERT tests cover rollback, after-log-sync recovery, ambiguous
sync, partial checkpoint, fencing and repeated reopen. Injected faults do not
substitute for physical power-loss tests.

`profile_milestone53` uses fresh copies, seed `0x3100`, durable syncs, one read
warmup, and five alternating ordered/hash pairs at 1,000/10,000/100,000 rows.
Both arms record phases and compare results, checksums, exact database bytes,
WAL byte counts and frames outside timing. UPDATE is an unchanged-path control.
Two isolated release passes measured µs at 100,000 existing rows:

| workload | pass | ordered median (range) | hash median (range) | observed median improvement |
| --- | --- | --- | --- | --- |
| one row | 1 | 13,313 (12,839–13,621) | 14,301 (13,978–14,436) | 6.9% |
| one row | 2 | 11,902 (11,312–13,622) | 14,558 (13,392–14,931) | 18.2% |
| 32 rows | 1 | 13,333 (11,362–14,778) | 14,469 (12,484–14,932) | 7.9% |
| 32 rows | 2 | 12,575 (12,044–14,557) | 14,692 (12,296–14,987) | 14.4% |

Single-row INSERT wins all ten pairs; the batch wins eight of ten. Paired median
savings are 1,073/2,620 µs for one row and 1,122/430 µs for the batch in passes
1/2. Validation medians are 654/671 vs 1,551/1,583 µs for one row and 658/669 vs
1,575/1,603 µs for the batch: about 58% less validation time in either pass.
The larger wall-time differences are not all attributable to validation:
sync/host noise varies, and ranges overlap except the first one-row run.
The unchanged UPDATE control measures 13,652 vs 13,212 µs in pass 1 and
14,255 vs 13,722 in pass 2. No UPDATE speedup is claimed.

Small-table durable results are mixed. At 1,000 rows, one-row medians are
11,616 vs 11,531 and 11,311 vs 12,004 µs (ordered vs hash); batch medians are
12,264 vs 10,380 and 12,389 vs 12,810. At 10,000 rows, one-row medians are
10,581 vs 12,050 and 11,222 vs 11,290; batch medians are 11,645 vs 11,832 and
11,104 vs 11,130. No consistent small-table wall-time benefit is claimed.

`profile_validation53` separately isolates complete validation, with recording
disabled, four-column rows, reused warm input, five alternating pairs and 20
calls per timed sample. It tests increasing IDs, an inversion at the start,
and an inversion at the end. Both passes use black-boxed inputs/results and
require validation success. Median µs per call at 100,000 rows:

| order | pass 1 new / hash | pass 2 new / hash |
| --- | --- | --- |
| increasing | 551.0 / 1,737.1 | 559.4 / 1,709.3 |
| early inversion | 1,726.8 / 1,733.1 | 1,710.0 / 1,710.7 |
| late inversion | 1,755.3 / 1,731.5 | 1,733.2 / 1,700.6 |

The increasing-ID microbenchmark improves 67.3–68.3%; its fixture, cache reuse
and disabled recorder differ from the statement benchmark. Early fallback is
within 0.4%; late fallback adds 23.7–32.7 µs (1.4–1.9%) for the additional scan.
No peak RSS measurement is claimed, although the ordered path does not allocate
the per-row-ID hash set. Validation remains O(n), with a second ID-only scan.

At 100,000 rows, WAL remains 36,996 bytes / 9 frames / checksum 5,001,582,569
for one row and 41,096 bytes / 10 frames / checksum 5,004,683,315 for a batch.
Every paired database file is byte-identical.

Validation: formatting, strict Clippy, all-target build, full locked suite
633 passed / 0 failed / 47 ignored (including a doctest), all 17 reliability
tests with `PROPTEST_CASES=256`, the validation property with
`PROPTEST_CASES=1024`, two durable profiles and two validation microbenchmark
passes. Final test-name cleanup and the late-fallback benchmark extension were
rechecked with formatting/strict Clippy and compiled in release; production
code is identical across the profile passes. No timing assertions are used.

Decision: merge the checked uniqueness fast path. M37/M38/M41/M44/M47 experiments
remain absent. Durable I/O now dominates this INSERT workload. Further work
should profile a broader workload before selecting another optimization rather
than relaxing sync or validation guarantees for another timing reduction.

## Milestone 54: broader read/write performance survey

19 Nov 2026, Apple M5, Rust 1.100.0, baseline M53 merge `bdedae9`.
M53 is merged, its feature CI and subsequent main CI succeeded, and the local
checkout was clean and matched origin/main. This milestone adds a test-only
survey and report. It makes no production optimization or speedup claim.

`profile_milestone54` covers 17 workloads: indexed-predicate point/range reads,
a Boolean scan, COUNT, grouped COUNT, a four-row lookup-table join, descending
ORDER BY/LIMIT, point/half-table UPDATE, one/32-row INSERT, and one/ten/half/
alternating/all-row DELETE. A ten-row DELETE control drops only the bucket index
on its temporary copy before warmup and timing. It keeps the ID index and the
same heap rows; its result is compared with the same independent row model.
The control's database bytes are compared between recorder arms, not against a
database with a different index catalog.

Each fixture has 1,000, 10,000 or 100,000 users, two user indexes, four label rows
and an index on labels.bucket. Data generation uses seed `0x3100`, nullable
buckets, alternating Boolean values and an 80-character name every eleventh row.
The control removes one of the user indexes; all other workloads keep both.

Every timed statement uses a fresh database copy and an open database. Reads
warm the query once; writes warm COUNT once. Five recorder-off/on pairs alternate
execution order. The survey reports nanosecond wall durations and microsecond
phases, medians and full sample ranges. Durable syncs remain enabled. Open,
fixture creation, the control's DROP INDEX, warmup, result cleanup, independent
checks, reopen, file reads and page-checksum verification are outside timing.
These are warm statement measurements, not cold-start or concurrency results.

A small normal test runs the same matrix at 24 users. A separate handwritten
model constructs expected values without SQL or engine predicates/aggregators.
It checks returned row values (canonicalized by key for GROUP BY), statement
result variants/counts, final user rows, stable IDs and next-ID counters.
Writes are reopened and both remaining user indexes are compared with reference
postings; page checksums and cleared WAL are checked. Reads must leave exact
database bytes unchanged. Each recorder pair must return identical complete
results and database bytes; the disabled recorder must stay empty. Recorded
reads must emit no WAL, and every selected write must emit frames.

Run `cargo test --release --locked --lib profile_milestone54 -- --ignored --nocapture`.
One exploratory pass identified a ten-row delete WAL jump. The final survey
adds the index control and page/tree counters; two complete final passes each
contain 510 timed statements. The final tables use those two passes. Recording
overhead is assessed against the same binary with recording disabled; existing
test-only instrumentation remains in both arms. No timing thresholds are used.

### Warm statement timings

Recorder-off medians at 100,000 users, in milliseconds. Each cell is five fresh
copies; all observations, including outliers, remain in the raw logs and CSV.
These workloads perform different amounts of useful work; this is a census,
not a claim that one operation is interchangeable with another.

| workload | final pass 1 | final pass 2 |
| --- | ---: | ---: |
| Point SELECT | 0.008 | 0.008 |
| Ten-row range SELECT | 0.012 | 0.012 |
| Boolean scan (50,000 rows returned) | 1.843 | 1.836 |
| COUNT(*) | 2.015 | 2.181 |
| GROUP BY bucket | 4.701 | 5.446 |
| Four-label JOIN (80,000 rows returned) | 4.069 | 4.072 |
| Descending ORDER BY / LIMIT 10 | 0.585 | 0.561 |
| One-row UPDATE | 14.634 | 14.761 |
| 50,000-row UPDATE | 59.775 | 58.574 |
| One-row INSERT | 13.022 | 14.208 |
| 32-row INSERT | 13.551 | 13.785 |
| One-row DELETE | 18.457 | 17.262 |
| Ten-row DELETE | 25.358 | 26.460 |
| Ten-row DELETE, ID index only | 22.881 | 23.656 |
| 49,999-row DELETE | 65.921 | 64.974 |
| 50,000 alternating-row DELETE | 73.447 | 91.882 |
| 100,000-row DELETE | 79.155 | 93.120 |

The warm reads range from about 8 µs for a point lookup to 4.7–5.4 ms for grouped
COUNT. Point UPDATE and INSERT are mostly durable-commit latency. Broad UPDATE
and DELETE have substantial storage-edit CPU work as well as durable I/O.
For 50,000-row UPDATE, recorded apply medians are 27.0/26.8 ms and memory work
8.8/8.8 ms. Delete-all records 42.6/41.9 ms apply, including 23.9/23.3 ms index
editing and about 9–10 ms record decoding. Index time is nested inside apply;
it must not be added to apply again. Individual component medians need not
sum to the wall median.

The second pass's last two workloads experienced higher sync time. Delete-all
WAL sync rose from a 6.6 ms median to 13.6 ms and database sync from 4.9 to
11.5 ms, while its apply median stayed near 42 ms. Alternating DELETE similarly
shows increased sync time. Its second-pass recorder-off range is 90.7–133.3 ms,
and delete-all ranges are 77.8–82.2 ms and 92.6–96.1 ms across the two passes.
These observations are retained; they do not indicate an engine regression.
Workload order is fixed, so host/time drift can affect cross-workload comparisons.

Recorder-on/off comparisons also limit precision. At 100,000 rows point SELECT
is about 8.5 µs on vs 8.1 µs off; the ten-row range is 12.3 vs 11.9 µs in pass 1
and 13.2 vs 11.6 in pass 2. Delete-all measures 81.6 vs 79.2 ms and 96.6 vs
93.1 ms. Several reads and writes have on medians below off due to noise.
There is no universal overhead correction. Use off medians for wall-time
ranking and on phases for approximate attribution. Remaining signed accounting
gaps include about 5.2 ms for broad UPDATE and 4.4–4.6 ms for delete-all; the
survey does not claim to explain every CPU/cleanup interval.

### Selected next investigation: sparse multi-key index deletion

The most actionable new observation is write amplification for just ten deleted
rows. It is deterministic in both final passes and every recorded copy:

| 100,000-user workload | WAL bytes | frames | heap images | index images | other images | bulk spans | leaf merges |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| one-row DELETE, both user indexes | 36,996 | 9 | 1 | 4 | 4 | 0 | 0 |
| ten-row DELETE, both user indexes | 2,045,996 | 499 | 1 | 249 | 249 | 2 | 235 |
| ten-row DELETE, bucket index removed | 82,096 | 20 | 1 | 8 | 11 | 1 | 1 |

The control removes 479 frames / 1,963,900 bytes (96.0% of WAL bytes), but its
wall median only falls from 25.4 to 22.9 ms and from 26.5 to 23.7 ms. Index-edit
medians remain roughly 3.5–3.7 ms in both configurations. This isolates the
bucket index's contribution to written pages; it is not a measured optimization
that preserves both indexes and does not predict a 96% latency reduction.
The control intentionally has a different index catalog. User data, deletion
count, remaining-index results, and recovery by reopen are checked independently.

Page classes describe final dirty images. Freed index pages appear under
"other", not "index"; delete-all's one final index image therefore does not
mean it avoided index work. The ten-row case records 250 freed pages with both
indexes versus 9 without the bucket index, and 7 versus 3 internal merges.
Code inspection of bulk deletion shows a span of affected leaves being packed
and internal levels rebuilt. Together with the spread of bucket keys and the
control, this supports investigating span selection for sparse multi-key
requests. It is not yet proof that a narrower rebuild is correct or faster:
compaction frees pages, and occupancy, links, separators, corruption checks,
page reuse, error order and recovery must all remain valid.

Recommended M55: investigate whether sparse multi-key deletion can avoid broad
leaf repacking while retaining both indexes and existing corruption validation.
Require a paired baseline with exact results/pages or explicitly justified page
differences, WAL/recovery tests, sorted-map reference checks, and measured
end-to-end benefit. Do not reinstate M37 spine caching, M38 deferred leaf writes,
M41 streaming checksums, or the rejected M44/M47 experiments. No such experiment
was reintroduced in this milestone.

Validation: formatting, strict Clippy, all-target build and the full locked suite
pass: 634 passed / 0 failed / 48 ignored, including one doctest. The normal
reference-model test covers all 17 workloads at 24 users; both final release
passes cover them at all three larger sizes, with 1,020 timed statements total.
Both passes verify recorder-off/on result and database-byte identity, read
immutability, write reopen/index consistency, cleared WAL and page checksums.
The final passes add counters/control absent from the exploratory log. All new
code is inside the test module; page/WAL formats and recovery guarantees are
unchanged.

Decision: merge the diagnostic benchmark and report. This completes the broader
survey and identifies a concrete next candidate. There is no production speedup
in M54; implementation of the candidate remains separate pending evidence.

## Milestone 55 — sparse local deletion experiment (rejected)

Decision: retain the M54 production implementation. A conservative sparse-delete
candidate reduces the first transaction's WAL but regresses consecutive deletes,
including with phase recording disabled. This milestone merges only this report.

Baseline: M54 merge `2510ebc11f238decdc87ba85a51c82f56c87be3e` (PR #50).
The complete rejected source, tests and benchmarks are preserved on the local
branch `experiment/milestone-55-sparse-local`, commit
`e7bac6ddb13079f2c0ce6a16bd4be7dffebfb42b`. It is not part of main.

### Candidate and correctness boundary

For at most 32 verified postings spanning more than four times as many leaves,
use existing single-entry B-tree deletion instead of packing the entire span.
Keep both user indexes, request ordering, the existing initial validation or
validated presence plan, and final whole-tree validation. Other cases retain
bulk rebuilding. The old path is selectable by a test-only RAII guard.

Page and WAL formats, commit syncs and recovery protocol are unchanged. Valid
B-tree layouts and free-page sets intentionally differ between implementations,
so cross-mode comparisons check logical rows and both indexes, not identical
page or WAL bytes. Recovery checks compare each mode against its own clean
committed image. No rejected M37/M38/M41/M44/M47 experiment was restored.

Tests cover sorted reference results, duplicate keys, reversed requests, the
32/33-posting boundary, free/live-page separation, reinsertion and delete-all,
corruption outside the target span, request errors, injected storage failures,
rollback before log sync, recovery after log sync, failed commit sync, interrupted
checkpoint, repeated reopen, page checksums, and subsequent INSERT/UPDATE/DELETE.

Candidate validation passed formatting, strict Clippy, all-target locked build,
and the full suite: 640 passed, 0 failed, 49 ignored (including one doctest).
The subsequently added sequence benchmark raises the ignored count to 50;
formatting and strict Clippy passed on the final archived source. The added
property test passed 256 cases, and the reliability filter passed 17 tests with
PROPTEST_CASES=256. Both release benchmark families passed their correctness
checks. Production source remains the already-validated M54 baseline.

### Measurements

Apple M5, rustc 1.100.0, release, durable storage, seed 0x3100. Fresh-copy runs
use five paired samples per workload and size (1k/10k/100k), alternating arm
order and warming with COUNT. Phase recording is enabled in both arms.
Two isolated passes measured the 100k ten-row DELETE median as:

| Pass | Local candidate | Existing wide rebuild |
| --- | ---: | ---: |
| 1 | 24.321 ms | 26.484 ms |
| 2 | 23.030 ms | 25.841 ms |

That first transaction writes 139,496 bytes / 34 frames versus 2,045,996 bytes /
499 frames, a 93.2% WAL reduction. This does not establish a sustained benefit.
Other 100k pass-2 medians (candidate / baseline, ms) are one-row 17.048 / 18.205,
half 65.417 / 64.100, alternating 72.462 / 73.525, all 76.065 / 75.853.
Controls that do not select the new path vary too; do not interpret these as
independent production improvements. Timing ranges and raw samples are retained.

The decisive follow-up performs 50 consecutive ten-row deletes on one 100k-row
connection, three fresh paired copies, alternating arm order. Every copy checks
99,500 remaining rows, reopen, both indexes and page checksums.

| Pair | Candidate, recorder off | Baseline, recorder off | Slowdown |
| --- | ---: | ---: | ---: |
| 0 | 1,138.502 ms | 993.840 ms | 14.6% |
| 1 | 1,137.610 ms | 1,012.554 ms | 12.3% |
| 2 | 1,131.974 ms | 1,005.175 ms | 12.6% |

With recording enabled, the same sequence regresses 15.5–27.3%. Total recorded
WAL falls from 4,900,200 to 3,153,600 bytes (35.6%). The last transaction writes
14 frames versus 9; the enabled log's `frames` field means last-statement frames,
not aggregate frames (renamed `last_frames` in the final harness). Recorder-off
counters are zero by design. Compaction changing subsequent tree work is a
plausible explanation, not an independently isolated causal measurement.

One exploratory invocation accidentally selected both benchmark tests by prefix
and ran them concurrently. Its timing log is explicitly excluded. Final runs
use exact test names and run the families sequentially. Host noise and three
sequence pairs limit precision, but every recorder-off pair is slower; the
first-transaction win does not justify merging this candidate.

Reproduce from the archived experiment commit:

```sh
cargo test --release --locked --lib executor::tests::profile_milestone55 -- --ignored --nocapture --exact
cargo test --release --locked --lib executor::tests::profile_milestone55_sequence -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=0 cargo test --release --locked --lib executor::tests::profile_milestone55_sequence -- --ignored --nocapture --exact
```

Next investigation: attribute repeated-delete validation and tree-layout costs
before designing another optimization. Any successor must preserve compaction's
later-transaction benefits and demonstrate a sustained workload improvement.
Do not simply loosen this candidate's threshold to favor the first transaction.

## Milestone 56 — consecutive-delete cost attribution

Decision: merge test-only instrumentation and a reproducible sustained-workload
benchmark. Do not change the production index algorithm. M55's rejected local
sparse deletion is not restored. Baseline is M55 merge
`a4609fcbdbbf93876c77a8c4d6616199fe4ccab5` (PR #51).

A test-only scope timer measures whole-tree validation, including error returns.
It is nested within index editing or presence building; never add it to those
parent times. The timer and its new field compile out of production. The new
benchmark runs 50 successive ten-row DELETEs on each fresh database, retaining
both indexes and normal durable syncs. It resets counters before every statement,
so WAL bytes and frames both refer to that statement, not mixed aggregate/last
values. Recording is alternated on/off across three paired copies at 10k and
100k rows (seed 0x3100). Every copy warms with COUNT. Each pair checks identical
final database bytes, both indexes and rows. Remaining rows are also compared
with an independently filtered seed snapshot; reopen and all page checksums
are checked outside timing. A normal 100-row, five-delete test exercises the
same harness. This is a diagnostic milestone, not a claimed production speedup.

### Two isolated release passes

Apple M5, rustc 1.100.0. Each pass contains 600 timed durable statements. First
medians pool three samples per configuration; later medians pool the 147
remaining statements across three copies. These are correlated sequence samples,
not 147 independent fresh databases. Later phases include occasional rebuilds.

| Rows | Pass | First wall, recording off | Later wall, recording off |
| --- | --- | ---: | ---: |
| 10,000 | 1 | 16.055 ms | 12.733 ms |
| 10,000 | 2 | 13.454 ms | 12.263 ms |
| 100,000 | 1 | 25.270 ms | 18.990 ms |
| 100,000 | 2 | 25.855 ms | 18.966 ms |

At 100k, recorded first index-edit medians are 3.706 / 3.683 ms, of which
whole-tree validation is 2.033 / 2.076 ms (four calls). The first statement
performs two span rebuilds, 235 leaf merges, 7,085 leaf decodes and writes
2,045,996 WAL bytes / 499 frames, reproducing M54's observation.

Later median index editing is only 0.069 ms in both passes. In each pass,
135 of 147 later statements have zero whole-tree validations and zero bulk
spans; twelve perform one bulk span and two validations. Median WAL is 32,896
bytes / eight frames. One later statement in each copy still writes 250 frames;
this is not a claim that every later transaction is cheap. Raw per-statement
logs retain the outliers and exact positions.

| 100k recorded phase, later median | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| Memory execution | 4.518 ms | 4.469 ms |
| Prepare | 2.022 ms | 1.934 ms |
| Storage apply, includes index editing | 0.935 ms | 0.915 ms |
| WAL sync | 3.670 ms | 3.599 ms |
| Database sync | 2.993 ms | 2.986 ms |
| Index editing, nested in apply | 0.069 ms | 0.069 ms |

These per-phase medians must not be added to reconstruct a median statement;
nested stages overlap and this table is not complete wall-time accounting.
Recording-on later wall medians are 18.970 / 18.960 ms versus recording-off
18.990 / 18.966 ms. That does not imply zero overhead: on/off copies execute
at different times, and storage noise is visible at 10k (later on 12.943 /
12.936 ms versus off 12.733 / 12.263 ms). No universal overhead correction is
applied. An initial exploratory run overlapped build/test activity and used an
earlier harness; its timing is excluded. Both reported passes use the final
source and execute sequentially after all other build/test jobs finish.

### Consequence and next work

The current compaction path makes most subsequent index edits inexpensive.
Optimizing whole-tree validation alone cannot remove the typical later-delete
cost observed here, because most later statements do not invoke it. This gives
stronger evidence for preserving M55's rejection, without claiming to isolate
every cause of that candidate's slowdown (the candidate was not rerun here).

Next investigate the roughly 4.5 ms memory execution and 2 ms preparation at
100k, breaking down row scanning, survivor movement, undo and consistency checks
before selecting a change. Preserve sync/recovery guarantees; sync time is not
permission to remove durability. Require sustained paired measurements as well
as fresh-copy measurements for any production successor. Do not restore the
previously rejected M37/M38/M41/M44/M47/M55 implementations.

Validation: formatting, strict Clippy, all-target locked build and full locked
tests passed: 635 passed, 0 failed, 49 ignored, including one doctest. Both final
release passes passed their reference, recording identity, reopen/index and page
checksum checks (1,200 timed statements total). Only test code is added; page
and WAL formats, error behavior and recovery guarantees remain unchanged.

Reproduce:

```sh
cargo test --locked --lib milestone56_sequence_preserves_results_and_recording_identity
cargo test --release --locked --lib executor::tests::profile_milestone56 -- --ignored --nocapture --exact
```

## Milestone 57 — combine survivor validation with position-map construction

Decision: merge. Build the replacement row-id position map before moving DELETE
survivors, using failed insertion to detect duplicate IDs. This removes the
separate survivor HashSet and its full pass while preserving the pre-mutation
validation boundary. Baseline: M56 merge
`9750fd3e884b26b527450c4abc5f09a0ba5162f3` (PR #52).

### Selection and implementation

The unmodified baseline's 100k consecutive-delete memory medians were 1.802 ms
filtering, 2.606 ms installing survivors (including 0.913 ms constructing the
position map), and 0.002 ms capturing undo. Inspection found that installation
hashed every surviving ID twice: once into a temporary uniqueness set, then
again into the permanent position map. The new path does the latter first and
uses HashMap::insert's previous-value result for the same uniqueness check.

All selected positions are validated before allocation or mutation, as before.
Replacement vectors and map capacity are reserved before any rows move. A
repeated surviving ID returns the same corruption error and leaves the table
untouched. All-survivor/no-match early returns are unchanged. Row order, stable
IDs, next_row_id, position mappings and undo restoration are unchanged. There
is no new assumption that IDs are sorted. Allocation failures still occur
before mutation; the now-unneeded temporary set allocation is removed.

The old implementation remains selectable only by a test guard. The positions
timer still measures map construction, now before survivor movement. No page,
WAL, B-tree, sync or recovery protocol changes are made. No previously rejected
experiment is restored.

### Correctness

A new exhaustive differential test checks all 256 survivor subsets for four ID
patterns (ordered, reversed, duplicate and boundary IDs), plus out-of-range,
reversed and repeated position requests. It compares errors, rows, IDs, maps,
counters and unchanged state on failure. Existing compaction/undo restoration,
corruption, publish, fault-injection and recovery tests run on the new default.
The sequence harness independently filters the seed rows and compares both
implementations' results, both indexes and exact final database bytes; it also
checks reopen and every page checksum. Fresh controls do the same for each
statement's result and final database. A normal small sequence test exercises
the paired path in CI. The candidate uses no extra production clock sampling;
the existing map-construction timer moves with that work.

### Measurements

Apple M5, rustc 1.100.0, release, durable syncs enabled, seed 0x3100. Sequence
runs use 50 successive ten-row deletes on each copy, three paired copies per
size (10k and 100k), alternating arm order and COUNT warmup. Two isolated passes
have phase recording disabled; a separate recorded pass supplies attribution.
Each pass contains 600 statements. Timings within a sequence are correlated.
No benchmark overlaps builds or other tests. Pass 1 preceded the addition of
an extra ignored fresh-control harness; production code is identical across
all candidate passes.

| 100k sequence pair | Pass 1 candidate / baseline | Pass 2 candidate / baseline |
| --- | ---: | ---: |
| 0 | 901.832 / 969.451 ms | 906.356 / 966.491 ms |
| 1 | 862.481 / 935.394 ms | 879.956 / 981.095 ms |
| 2 | 897.938 / 947.635 ms | 882.092 / 978.356 ms |

All six large-table pairs improve: 5.2–7.8% in pass 1 and 6.2–10.3% in pass 2.
At 10k, pass 1 has two wins and one 3.1% slowdown; pass 2 improves in all pairs
by 2.4–5.0%. The smaller effect competes with durable-storage noise; this is
not a universal latency guarantee.

Recorded 100k survivor-install medians fall from 2.660 to 1.289 ms. Map building
itself is 0.923 ms before versus 0.996 ms after, so the saving is removal of the
extra validation allocation/pass, not a faster hash-map algorithm. Filter time
is 1.718 versus 1.809 ms and undo 0.002 versus 0.003 ms. These phase medians
are descriptive, not additive wall-time accounting. Preparation still audits
survivors and is intentionally unchanged.

Fresh-copy controls at 100k, five alternating pairs, recording disabled:

| DELETE workload | Candidate median | Baseline median |
| --- | ---: | ---: |
| One row | 16.633 ms | 17.900 ms |
| Ten rows | 24.493 ms | 24.414 ms |
| Half | 64.168 ms | 64.760 ms |
| Alternating | 71.687 ms | 73.610 ms |
| All | 76.443 ms | 77.122 ms |
| No match | 14.960 ms | 15.124 ms |

The fresh ten-row median is effectively flat (+0.3%); the first compaction and
sync costs dominate it. Delete-all and no-match do little or none of the
removed work, so their small differences should be treated as noise. The
merge decision rests on the consistently improved sustained large-table
pairs and reduced measured survivor-install work, with no changed bytes.

Validation: formatting, strict Clippy, all-target locked build and full locked
test suite pass: 637 passed, 0 failed, 51 ignored, including one doctest.
All three candidate sequence runs and the 60-statement fresh-control run pass
correctness checks. The baseline profiling pass is retained separately.

Reproduce:

```sh
cargo test --locked
cargo test --release --locked --lib executor::tests::profile_milestone57 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone57 -- --ignored --nocapture --exact
cargo test --release --locked --lib executor::tests::profile_milestone57_fresh -- --ignored --nocapture --exact
```

Next: investigate filtering and the unchanged survivor audit only after
profiling their internal costs. Preserve the current corruption checks and
require paired sustained-workload evidence for any further change.

## Milestone 58 — ordered uniqueness proof for survivor audits

Decision: merge. Prove uniqueness with a strict-order check for ordered in-memory
row IDs, retaining the original HashSet audit for every unordered sequence.
Baseline: M57 merge `b1954299657d5277b0074ac226c9989d654f1eda` (PR #53).

### Independent attribution and change

Before changing the production algorithm, a paired baseline profile measured
100k-row survivor ID/type audits at 1.779 / 1.766 ms and record-size checks at
0.313 / 0.316 ms (two identical baseline arms). This identifies the audit as
the larger preparation cost. Test-only scope timers distinguish the two and
include error returns. Both are nested in preparation, not additional stages.

The candidate checks whether every adjacent ID is strictly increasing. If so,
uniqueness is proven without allocating a HashSet. Otherwise the original hash
membership check runs. No data is sorted, and no assumption about row order is
trusted. Empty and single-row inputs still receive the original counter, ID,
shape and type checks. This applies the established M53 proof pattern to the
in-memory selective-publish audit, rather than to full-image validation.

Counter and vector-length checks still happen first. The order prepass reports
no errors, so the original row walk retains the same ID-versus-shape error
precedence. Bounds checks, runtime types, survivor record sizes and all recovery
checks remain intact. The old algorithm can be forced only in tests. New phase
timers compile out of production. No page/WAL formats, index layouts, commit
syncs or recovery protocol change. No rejected experiment is restored.

### Correctness

The differential audit test enumerates all 2,401 four-ID sequences over 0..6,
each with valid rows and four early/late malformed-width/type variants (12,005
combinations). It compares exact errors from both audit entry points against
the original hash path. Additional cases cover length mismatches, empty tables,
zero/max counters, max IDs, reversed IDs, oversized records and error precedence
between oversized records and invalid IDs. Unordered unique IDs remain valid;
duplicates still fail. The ordinary paired sequence test compares independently
filtered seed rows, both indexes, exact database bytes, reopen and page checksums.

Formatting, strict Clippy, all-target locked build and the full locked test
suite pass: 639 passed, 0 failed, 53 ignored, including one doctest. Existing
corruption, rollback, fault-injection and recovery tests run on the candidate.
The final ignored fresh-control harness additionally exercises three UPDATE
workloads, then passes its release run and final strict Clippy compilation.

### Sustained measurements

Apple M5, rustc 1.100.0, release, durable syncs, seed 0x3100. Each sequence is
50 ten-row deletes on one database; three paired fresh copies at 10k and 100k,
alternating arm order, COUNT warmup. Two isolated passes disable phase recording;
a third records phases. Each pass contains 600 timed statements. No builds or
tests overlap measurements. `separate=true` in logs means forced original hash
audit; false means the candidate. Sequence statements are correlated samples.

| 100k sequence pair | Pass 1 candidate / hash | Pass 2 candidate / hash |
| --- | ---: | ---: |
| 0 | 855.444 / 906.394 ms | 897.619 / 1,047.497 ms |
| 1 | 851.818 / 919.613 ms | 831.260 / 922.980 ms |
| 2 | 967.645 / 950.906 ms | 856.147 / 918.497 ms |

Five of six totals improve. Pass 1 pair 2 is 1.8% slower: candidate statement
21 took 132.573 ms, versus a typical candidate statement around 17 ms. Pass 2
also contains large baseline outliers (73.340 and 48.679 ms). These samples
are retained in totals; their cause was not isolated. Do not treat the largest
total improvement as a guaranteed gain. All six candidate per-sequence medians
are lower: 16.216–16.973 ms versus 17.888–18.009 ms. At 10k all six totals
improve, with smaller effects. Raw logs retain every transaction and its order.

The recorded 100k audit median is 0.359 ms candidate versus 1.836 ms hash
(about 80% less audit time). Record-size checks remain 0.317 versus 0.289 ms.
Memory filtering and survivor installation are essentially unchanged work;
their medians fluctuate (filter 1.904 / 1.797 ms; install 1.384 / 1.363 ms).
All three recorded 100k sequence totals improve. Nested phase medians must not
be summed to reconstruct median wall time. The attribution supports the removed
hash work; recorder-off measurements establish end-to-end behavior.

### Fresh DELETE and UPDATE controls

100k rows, five alternating pairs per workload, recording disabled. Every pair
checks statement results, rows, both indexes, exact final database bytes,
reopen and all page checksums.

| Workload | Candidate median | Hash median |
| --- | ---: | ---: |
| DELETE one | 14.453 ms | 16.867 ms |
| DELETE ten | 23.297 ms | 23.754 ms |
| DELETE half | 61.361 ms | 61.223 ms |
| DELETE alternating | 72.480 ms | 72.811 ms |
| DELETE all | 75.264 ms | 75.715 ms |
| DELETE no match | 13.497 ms | 14.926 ms |
| UPDATE one, indexed bucket | 12.021 ms | 14.136 ms |
| UPDATE half, active flag | 38.127 ms | 39.817 ms |
| UPDATE no match | 1.179 ms | 2.421 ms |

Half-delete is effectively flat (+0.2%). Delete-all has no survivors to audit,
so its small difference is not evidence of a benefit from this change. These
results do not promise identical gains for unordered IDs, which use the hash
fallback. The merge is justified by preserved correctness, consistent median
sustained improvements and direct reduction of the profiled audit cost, while
retaining the adverse total and small control differences.

Candidate release checks cover 1,890 timed statements (three sequence passes
plus 90 fresh controls); the independent baseline pass adds 600. All pass.

```sh
cargo test --locked
cargo test --release --locked --lib executor::tests::profile_milestone58 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone58 -- --ignored --nocapture --exact
cargo test --release --locked --lib executor::tests::profile_milestone58_fresh -- --ignored --nocapture --exact
```

Next: investigate predicate filtering only after breaking down expression and
row-walk costs. The remaining record-size audit stays intact; do not trade
corruption detection or durable syncs for timing gains.

## Milestone 59 — borrow binary expression operands

Decision: merge for the repeatable text-comparison benefit. Integer SQL results
are mixed and are not presented as a universal speedup. Baseline: M58 merge
`4a828a72b0325e1a07336669fdc1fa4a388e7531` (PR #54).

### Attribution and implementation

Before changing evaluation, a release probe of 100k rows measured medians of
0.969 ms for integer comparisons and 5.216 ms for 64-byte text comparisons.
A row-iteration control summing row widths took 0.032 ms. This control does
less work and is not an exact subtraction-based CPU attribution. Code inspection
showed each binary operation cloning both leaf operands, allocating even for
text comparisons that only need references.

The candidate borrows column and literal operands with Cow<Value>. Recursive
expressions still return owned intermediate values. FlatRow exposes references
with the lifetime of its input slices, including joined inputs, without copying
or flattening rows. Public/internal scalar evaluation results remain owned.

Both operands are evaluated left-to-right before the binary operation, exactly
as before. There is no boolean short-circuit, skipped invalid column, reordered
error, altered SQL NULL logic, changed collation or unchecked type assumption.
Unary operators are unchanged. The old evaluator is retained behind a test-only
guard. Page/WAL formats, index layouts, publication, durable syncs and recovery
protocol are unchanged. No rejected experiment is restored.

### Correctness and validation

A differential test covers 8,192 binary-expression/row combinations across all
eight operators, NULL/booleans/extreme integers/text (including Unicode, NUL and
4 KiB strings), columns, invalid columns, and nested unary/binary expressions.
It compares values and exact errors with the owned evaluator. Another 26,624
joined-row splits are checked against both flat evaluation and the old joined
evaluator, including empty sides and out-of-range references. These cases also
exercise eager logical evaluation and left-before-right errors.

Formatting, strict Clippy, all-target locked build and the full locked suite
pass: 641 passed, 0 failed, 56 ignored, including one doctest. Existing join,
query, mutation, corruption, rollback and recovery tests run on the candidate.
The sequence harness independently filters seed rows and compares both indexes,
exact database bytes, reopen and all page checksums. Fresh SQL controls compare
results, rows, indexes, bytes and reopen/checksums in both arms.

### Paired expression probe

Apple M5, rustc 1.100.0, release-test build. Five paired samples per expression,
alternating arm order, 100k rows and checked match counts. Black-box inputs
prevent constant-folding the workload. No build/test jobs overlap timing.

| Expression | Borrowed median | Owned median |
| --- | ---: | ---: |
| Integer comparison | 0.803 ms | 1.074 ms |
| 64-byte text equality | 0.871 ms | 4.700 ms |

These are expression costs, not whole-query latencies. The independent baseline
probe and this paired probe are retained separately; cross-run differences are
not attributed entirely to the code change.

### Durable sustained integer DELETE controls

Three fresh paired copies per size (10k/100k), 50 consecutive ten-row deletes,
COUNT warmup and alternating arm order. Two isolated passes disable phase
recording. A third records phases. `separate=true` in SQL logs selects owned
operands; false selects borrowed operands. Sequence statements are correlated.

| 100k pair | Pass 1 borrowed / owned | Pass 2 borrowed / owned |
| --- | ---: | ---: |
| 0 | 824.446 / 816.812 ms | 804.579 / 844.550 ms |
| 1 | 832.754 / 870.999 ms | 819.259 / 872.903 ms |
| 2 | 828.887 / 841.390 ms | 824.533 / 809.443 ms |

Four totals improve, two worsen by 0.9% and 1.9%. 10k results are also mixed;
one first-pass owned total is 920.578 ms versus 629.470 ms borrowed, while two
second-pass pairs favor owned slightly. Raw samples are retained, without
outlier removal or claims about their cause. The recorded 100k filter median
falls from 2.323 to 1.950 ms; survivor installation is 1.293 versus 1.298 ms.
Recorded phases support reduced expression work but are not substituted for
recorder-off end-to-end evidence. Integer-delete gains remain modest/variable.

### Fresh SQL controls, two passes

100k-row mixed-width user fixture (most names short, every eleventh name 80
bytes), normal durable syncs for writes, five alternating pairs per workload,
recording off. Table entries are borrowed / owned medians in milliseconds.

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| DELETE one | 15.767 / 15.958 | 15.551 / 15.698 |
| DELETE ten | 23.398 / 24.412 | 23.278 / 24.342 |
| DELETE half | 62.555 / 64.125 | 65.523 / 64.722 |
| DELETE alternating | 77.276 / 72.775 | 73.946 / 73.308 |
| DELETE all | 77.676 / 80.592 | 76.607 / 75.427 |
| DELETE no match (integer) | 13.841 / 14.102 | 14.392 / 14.315 |
| UPDATE one | 12.692 / 12.600 | 13.285 / 12.778 |
| UPDATE half | 36.942 / 38.797 | 39.784 / 39.197 |
| UPDATE no match (integer) | 1.159 / 1.325 | 1.273 / 1.286 |
| COUNT with text predicate | 2.893 / 6.208 | 2.913 / 6.152 |
| DELETE no match (text) | 14.062 / 17.051 | 13.932 / 16.805 |
| UPDATE no match (text) | 1.300 / 4.246 | 1.272 / 4.254 |

The repeat was prompted by the first alternating-delete regression (6.2%); it
narrows to 0.9% but is retained, not declared eliminated. Several other controls
change direction. Do not claim zero regression for every workload. Delete-all
uses `TRUE OR id = 0`: eager evaluation still evaluates its integer comparison,
although storage work dominates this workload. Point UPDATE
shows small slower medians in both passes. Additional workloads or hosts may
have different tradeoffs.

The decisive repeatable wins are text COUNT (~53%), text no-match DELETE
(~17%), and text no-match UPDATE (~69–70%), with unchanged results and bytes.
The scope and merge rationale are avoiding text operand copies, not replacing
the planner or promising broad mutation acceleration. Three sequence passes
cover 1,800 timed statements; two fresh passes add 240. All correctness checks
pass, as do baseline and paired expression probes.

```sh
cargo test --locked
cargo test --release --locked --lib expr::tests::profile_milestone59_expression -- --ignored --nocapture --exact
cargo test --release --locked --lib executor::tests::profile_milestone59 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone59 -- --ignored --nocapture --exact
cargo test --release --locked --lib executor::tests::profile_milestone59_fresh -- --ignored --nocapture --exact
```

Next: broaden workload profiling before further tuning. Preserve eager error
semantics and test joined expressions whenever changing the shared evaluator;
do not chase small storage-timing differences by weakening validation or syncs.

## Milestone 60 — broader post-M59 workload survey

Decision: merge diagnostic coverage and select a scoped sorting investigation.
There is no production performance change in M60. Baseline is M59 merge
`ace3470434efa01cdc4b2eebcd33b8dadc2f3038` (PR #55).

### Coverage and methodology

Rerun M54's 17-workload read/write matrix on the current baseline, adding eight
reads: text-filter COUNT, text ORDER BY/LIMIT, high-cardinality text grouping,
DISTINCT bucket, join COUNT, join grouping, NULL-filter COUNT and grouped HAVING.
The log's `milestone54` labels identify the reused harness, not historical M54
measurements. The new entry point prints the current baseline SHA.

The added reads have independently computed expected results from the seed
model: ordered maps for group counts, explicit row sorting, and counted matching
rows. DISTINCT and HAVING queries explicitly request NULLS FIRST. A normal
24-row test covers all eight models. Reads verify unchanged database bytes,
empty WAL, unchanged rows, page checksums and zero recorded WAL work. Recorder
on/off results independently match the same model and initial database bytes.
The reused write matrix also checks row IDs/counters, reopen, both remaining
indexes, page checksums and recorder-on/off result/database-byte identity.
Its no-bucket-index control remains diagnostic only.

Apple M5, rustc 1.100.0, release-test build, durable syncs, seed 0x3100, both user
indexes and four indexed label rows. Two isolated passes cover 25 workloads at
1k/10k/100k rows, three paired fresh copies per workload/size, alternating
recorder order. Reads warm with their own query; writes warm with COUNT. Each
pass times 450 statements (900 total), with correctness work outside timing.
These are warm runs and only three samples per arm, not cold-start or tail
latency estimates. Workload order is fixed, so host/time drift can affect
cross-workload comparisons. Do not subtract historical M54 results to claim a
cumulative optimization gain.

### Current 100k-row medians

Recorder-off medians in milliseconds; all sizes, ranges and raw samples are
retained with the evidence.

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| DELETE all | 79.723 | 76.741 |
| DELETE alternating | 74.279 | 72.770 |
| DELETE half | 64.585 | 63.669 |
| UPDATE scan | 57.190 | 58.798 |
| DELETE ten | 24.347 | 23.317 |
| Text GROUP BY | 23.060 | 22.456 |
| DELETE ten, bucket index removed | 20.596 | 19.497 |
| DELETE one | 14.519 | 14.974 |
| UPDATE indexed | 13.684 | 12.482 |
| INSERT one | 13.146 | 13.410 |
| INSERT batch | 13.064 | 12.889 |
| Text ORDER BY/LIMIT 10 | 6.997 | 7.069 |
| Join GROUP BY | 6.387 | 6.527 |
| GROUP BY/HAVING | 4.467 | 4.473 |
| GROUP BY bucket | 4.437 | 4.574 |
| Join COUNT | 4.395 | 4.531 |
| Materialized join | 3.953 | 3.984 |
| DISTINCT bucket | 3.227 | 3.238 |
| Text-filter COUNT | 2.846 | 2.822 |
| COUNT all | 2.104 | 2.113 |
| SELECT scan | 1.762 | 1.735 |
| NULL-filter COUNT | 0.861 | 0.894 |
| ID ORDER BY/LIMIT 10 | 0.538 | 0.580 |
| Indexed ten-row range | 0.012 | 0.013 |
| Indexed point SELECT | 0.009 | 0.009 |

Result cardinalities differ: text grouping returns 90,911 groups at 100k,
whereas text sort returns ten rows. The slowest wall time alone is not proof of
waste. Broad writes include durable storage costs; those costs do not authorize
weakening syncs. The second-pass scan UPDATE has a retained 148.801 ms outlier
(range 55.893–148.801 ms). No samples were removed.

### Selected investigation: bounded selection for text ORDER BY/LIMIT

New test-only timers split plain single-table SELECT into row-reference
collection, sorting and projection. They are nested in memory execution and
compile out of production. They do not instrument aggregate, DISTINCT or join
implementations; zero fields for those paths do not mean no sorting occurred.
Binding/index-path setup and final result construction are outside these stages.

For `SELECT id, name FROM users ORDER BY name, id LIMIT 10` at 100k:

| Recorded median | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| Wall | 6.944 ms | 7.152 ms |
| Collect row references | 0.161 ms | 0.162 ms |
| Sort references | 6.756 ms | 6.958 ms |
| Project ten rows | 0.0011 ms | 0.0015 ms |

Sorting is about 97% of recorded wall time. These are separate medians, not an
exact additive accounting identity. Recorder-off text-sort ranges are
6.967–7.104 ms and 6.903–7.245 ms. The close on/off values do not establish zero
instrumentation overhead; other workload pairs show variability in both directions.

Source inspection confirms that query_table collects borrowed references to all
matching rows, performs a full stable sort, truncates to LIMIT, then projects.
It already avoids projecting the discarded rows. The next candidate should
reduce sorting work for a small limit, not claim to remove nonexistent full-row
projection copies. An ID sort on the already ordered fixture is much cheaper,
so it must remain a control rather than a promised winner.

Recommended next step: compare bounded top-N selection with the original full
stable sort for plain single-table ORDER BY/LIMIT. Require exact tie order,
multiple keys, ASC/DESC, NULLS FIRST/LAST, duplicate keys, small/zero/oversized
limits, and existing error behavior (including evaluating later predicates).
Retain a full-sort fallback where equivalence is not proven, and compare small
and large limits before merging. This survey does not prove a speedup or the
correctness of such an implementation; no selection algorithm is changed here.

### Validation and report correction

Formatting, strict Clippy, all-target locked build and full locked tests pass:
642 passed, 0 failed, 57 ignored, including one doctest. Both release passes
pass all model, immutability, recording, reopen/index and page checks. No page or
WAL format, mutation algorithm or recovery guarantee changes.

The M59 report's delete-all description is corrected: its SQL is
`DELETE FROM users WHERE TRUE OR id = 0`, not an absent predicate. Eager
evaluation still evaluates the integer comparison. The original timing samples
and the text-comparison merge rationale are unchanged; this corrects only the
prior workload interpretation.

```sh
cargo test --locked --lib milestone60_read_models_match_engine
cargo test --release --locked --lib executor::tests::profile_milestone60 -- --ignored --nocapture --exact
```

## Milestone 61 — bounded text top-N selection

Decision: merge the scoped selector. Baseline: M60 merge
`9ccb1a1f738e6fd077665e80ec0f695613e03d2b` (PR #56). M60 independently measured
about 7 ms for text ORDER BY/LIMIT 10 at 100k rows, with roughly 97% in full
stable sorting. The implementation targets that measured case.

### Scope and semantics

Only plain single-table SELECT is eligible; DISTINCT, aggregation and joins
retain their existing paths. Selection runs after the complete predicate walk
and row-reference collection. It requires at least 1,024 matching rows, a limit
from 1 through 64, and a non-null text primary key found in the first 33 rows.
A monotone primary-text prefix (including equal keys) keeps the full stable sort.
This is a conservative eligibility heuristic: it may decline useful cases, but
never changes results. An all-NULL leading window also falls back without a
full-table type-discovery scan.

Before selecting, every sort-key cell is checked for presence and homogeneous
non-null scalar type. Missing, mixed-type or ratio sort cells use the untouched
full-sort path because the legacy comparator need not be total on such inputs.
This precheck emits no new errors and does not mutate the reference vector.
Other limits, integer primary keys and small tables also retain full sorting.

A max-heap holds at most LIMIT candidates. Each candidate carries its original
position in the collected sequence. Comparisons use the existing key comparator,
then that ordinal, preserving the original stable sort's tie order regardless
of ASC/DESC or NULL placement. The final retained candidates are sorted with
the same total comparison before projection. Row IDs are not used as tie-breakers.

The existing vector of all matching references remains allocated; only selection
scratch is bounded. This is not an O(LIMIT) total-memory claim or a streaming
scan. Every predicate is still evaluated, including later errors with LIMIT 0.
Projection remains after ordering/truncation. Page/WAL formats, mutation paths,
commit syncs and recovery protocol are unchanged. No rejected experiment returns.

### Correctness

Differential tests compare against the original stable sort for text ties,
NULLS FIRST/LAST, ASC/DESC, secondary keys and limits 0, 1, 2, 10, 32, 64, 65,
row count and u64::MAX. The 72 fixed combinations are supplemented by 64 seeded
shuffles with varying limits and directions. Seven fallback cases verify that
mixed types, missing cells, ratios, small input, ascending/descending prefixes
and all-NULL input return without modifying the reference sequence.

SQL tests compare complete results with the forced original sort, covering
NULL names, descending ties, multiple keys, indexed filtering, zero/large limits,
integer sorting and DISTINCT. Late malformed predicate values produce the same
error for limits 0, 1 and 10. Database bytes/WAL remain unchanged. The original
sort is selectable only with a test guard.

Final formatting, strict Clippy, all-target locked build and full locked suite
pass: 644 passed, 0 failed, 58 ignored, including one doctest. Existing query,
join, mutation, corruption and recovery tests also pass on the new default.

### Final isolated release measurements

Apple M5, rustc 1.100.0, release-test build, phase recording disabled. Two
sequential passes cover ten workloads at 1k/10k/100k rows with five paired fresh
copies, alternating arm order and one warmup query. Equal-key and all-NULL
controls update names before timing and capture their resulting baseline bytes.
Every pair checks complete query results against full sorting; every read
checks unchanged database bytes, empty WAL and page checksums. There are 300
timed queries per pass, 600 total. Setup writes are outside timing.

At 100k rows, milliseconds (candidate / original stable sort):

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| Text + ID, LIMIT 10 | 0.783 / 7.098 | 0.924 / 7.365 |
| Text, LIMIT 1 | 0.770 / 6.732 | 0.779 / 6.557 |
| Text DESC, LIMIT 64 | 0.709 / 7.587 | 0.749 / 7.646 |
| Text with active filter, LIMIT 10 | 0.906 / 3.880 | 0.888 / 3.789 |
| Text, LIMIT 65 (fallback) | 6.619 / 6.742 | 6.703 / 6.963 |
| Text, no LIMIT (fallback) | 8.769 / 8.807 | 9.358 / 9.209 |
| Integer ID DESC, LIMIT 10 (fallback) | 0.619 / 0.586 | 0.620 / 0.622 |
| Equal text keys (fallback) | 0.673 / 0.665 | 0.690 / 0.659 |
| All-NULL keys (fallback) | 0.496 / 0.534 | 0.457 / 0.501 |
| LIMIT 0 (fallback) | 6.440 / 6.721 | 6.630 / 6.550 |

The primary target improves 87.5–89.0%; the 64-row descending case improves
90.2–90.7%. Filtered text improves 76.6–76.7%. At 10k, text top-10 improves
84.4–84.9%, and the filtered case 68.2–69.6%. These wins are not extrapolated to
larger limits, other query paths or arbitrary distributions.

Fallback controls are not universally faster. For example the 100k integer
control is 5.6% slower in pass 1 and roughly flat in pass 2; equal text is
1.3–4.7% slower. At 1k, where selection is disabled, text top-10 measures
0.098 / 0.084 ms and 0.065 / 0.058 ms. Those slower samples are retained; their
cause was not isolated, and no zero-overhead claim is made for fallback checks.
Other controls change direction between passes. All sizes, ranges and raw
samples are retained rather than selecting only wins.

Initial passes preceded the bounded 33-row type probe and all-NULL control;
they are labeled initial in the evidence and excluded from the final table.
The final passes use identical finished source and run after all other builds
and tests. Warm queries and five samples do not establish cold-cache or tail
latency behavior. The merge is justified by large, repeatable gains in the
measured text cases, conservative eligibility and exact-result comparisons,
not by claiming every sorting workload improves.

```sh
cargo test --locked --lib top_n_
cargo test --release --locked --lib executor::tests::profile_milestone61 -- --ignored --nocapture --exact
```

Next: profile high-cardinality grouping from M60 before choosing another change.
Do not broaden top-N eligibility or replace the full-sort fallback without new
correctness and performance evidence for the additional cases.

## Milestone 62 — reuse owned rows for complete result projections

Decision: merge. When an owned aggregation/join result projects every column in
its original order, return those rows directly instead of cloning every value
into another row vector. Baseline: M61 merge
`c5a5bc608876aa095d1ab9b4c55d54f3905e6586` (PR #57).

### Independent attribution

Before changing projection, test-only timers split single-table grouping
collection, group materialization, result sorting and final projection. The
100k text grouping baseline measured about 23.445 ms overall, with medians of
11.972 ms collection, 5.300 ms materialization, 1.878 ms sorting and 2.029 ms
projection. The result contains 90,911 groups. Final projection was cloning
already-owned rows even for `SELECT name, COUNT(*) ... GROUP BY name`.

These are separate nested measurements, not complete additive wall accounting.
Some teardown lies outside the phase guards. Collection instrumentation covers
the single-table collector; zero collection time on other paths does not imply
zero work. All new timers compile out of production.

### Change and semantic boundary

After the existing sort and LIMIT truncation, check that output indexes are
exactly 0..width and every retained row has that width. If so, trim unused outer-vector capacity and move the owned
row vector into QueryResult. This prevents a small LIMIT result from retaining
the large collection buffer. Otherwise execute the original projection loop.
Output names, ordering and values are unchanged. Reordered/duplicated columns,
subsets and hidden aggregate columns retain the copying path.

The shape proof happens after LIMIT, matching which rows the original code
projects. It emits no errors. A malformed retained row falls back to the
original loop, preserving the original first projection error; malformed rows
excluded by LIMIT still do not introduce an error. NULLs, ratios, empty results,
empty projections and zero limits retain their existing semantics. Ordinary
single-table SELECT borrows table rows through another path and is unchanged;
this optimization only reuses rows already owned by finish_rows.

Removing the duplicate buffer also removes its in-function destruction. Final
result cleanup remains outside the query timer in both benchmark arms. This is
not a zero-copy claim for aggregation or joins as a whole: collection and
materialization still allocate/copy their intermediate data.

No page/WAL format, index layout, mutation, sync or recovery protocol changes.
No rejected experiment is restored. The old copying projection is selectable
with a test-only guard.

### Validation

A direct differential test covers 96 combinations of row shapes, projection
indexes and limits. It checks full/reordered/duplicated/subset/out-of-range
projections, empty rows/results, NULLs, 4 KiB text, ratios, malformed later rows
and LIMIT error boundaries, comparing complete results or exact errors. Three
additional capacity cases verify compact outer buffers for full, one-row and
zero-row results starting from an oversized allocation.

The SQL matrix includes high-cardinality text groups, limited groups, reordered
and aliased duplicate columns, low-cardinality groups, HAVING with visible or
hidden aggregates, scalar COUNT/SUM/AVG/MIN/MAX, and full-row inner/left joins.
The primary text-group result also matches the independent M60 seed model.
Every timed pair compares complete results, unchanged database bytes, empty WAL
and page checksums. The left-join control covers NULL-padded unmatched rows.

Formatting, strict Clippy, all-target locked build and the full locked suite
pass: 646 passed, 0 failed, 59 ignored, including one doctest. Existing query,
join, mutation, corruption and recovery coverage also passes.

### Paired release results

Apple M5, rustc 1.100.0, release-test build. Two isolated passes disable phase
recording; a third records phases. Each covers ten workloads at 1k/10k/100k rows,
five paired fresh copies per workload, alternating arm order, with one warmup
query. No builds or other tests overlap timing. Each candidate pass times 300
queries (900 total); the independent eight-workload baseline adds 240.
`copy=true` selects the old projection. Baseline arms both used the old code.

100k-row wall medians, milliseconds (reuse / copy):

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| Text GROUP BY, full output | 19.752 / 22.706 | 19.784 / 23.010 |
| Text GROUP BY, LIMIT 10 | 20.946 / 22.451 | 20.937 / 21.194 |
| Reordered grouped columns | 23.477 / 23.345 | 22.814 / 22.979 |
| Duplicated grouped columns | 23.858 / 23.648 | 23.744 / 24.114 |
| Bucket GROUP BY | 4.705 / 4.702 | 4.380 / 4.363 |
| HAVING, visible COUNT | 19.551 / 19.399 | 19.258 / 19.335 |
| HAVING, hidden COUNT | 19.076 / 19.001 | 18.504 / 18.673 |
| Scalar aggregates | 3.757 / 3.759 | 3.791 / 3.782 |
| Full-row inner join | 6.054 / 10.524 | 5.764 / 10.171 |
| Full-row left join | 6.863 / 12.307 | 6.744 / 12.084 |

High-cardinality grouping improves 13.0–14.0%; full-row inner joins improve
42.5–43.3%, and left joins 44.2% in both passes. The benefit scales with returned owned
rows, not just input cardinality. LIMIT 10 and five-group results save little.

Recorded 100k text-group projection falls from 1.877 ms to 0.033 ms. Collection
is 11.764 / 11.742 ms, materialization 5.170 / 4.982 ms, and sorting 1.808 /
1.803 ms. These other phases are essentially unchanged work; their measurements
vary. Recorded wall is 19.771 / 22.576 ms. Projection time alone does not account
for the whole gain because duplicate source-row destruction also disappears.

Small-result controls are not universally faster. Bucket grouping is 0.1–0.4%
slower in the two unrecorded passes; scalar and other controls show smaller
mixed differences. The independent baseline's identical text-group arms also
varied (23.581 / 23.038 ms), illustrating measurement variability without proving
the cause of any later difference. All samples and ranges are retained, and no
zero-overhead fallback claim is made. Warm queries and five samples do not
establish cold-cache or tail latency behavior.

Initial candidate logs preceded the outer-buffer capacity fix and are retained
with an initial label. The final table uses only the completed implementation;
all final runs followed the final full test suite. The limited-result timing
variation is not attributed solely to copying a handful of rows.

The merge is justified by repeatable large-result gains, the narrow ownership
proof and exact-result/error comparisons, not by claiming every aggregate is
faster. Collection remains the largest measured text-group phase, followed by
materialization; those costs were not optimized here.

```sh
cargo test --locked --lib identity_projection_matches_copying_shapes_and_errors
cargo test --locked --lib milestone62_queries_match_copied_projection
cargo test --release --locked --lib executor::tests::profile_milestone62 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone62 -- --ignored --nocapture --exact
```

Next: investigate the remaining group-materialization cost, including whether
owned group keys can be moved safely, and benchmark it independently before
changing accumulator or grouping semantics.

## Milestone 63 — move owned group keys and aggregate extrema

Decision: merge. M62 was verified merged as PR #58 at
`b260bd933879538be5067ce6a18876cc375a5554` before starting from clean main.
M62's remaining group-materialization cost motivated this change; the current
M63 benchmark compares directly with the M62 copying path in the same binary.

GroupSink now consumes its completed group keys and accumulator values to build
result rows. Text keys and MIN/MAX text values move instead of cloning. The key
vector reserves room for aggregate values and shrinks before return, avoiding
retention of spare key capacity. Scalar aggregates use the same conversion.
COUNT, SUM, AVG and NULL conversion are unchanged. Hashing, equality, DISTINCT,
accumulation and overflow checks still execute before materialization. HAVING,
sorting and projection remain downstream. No page/WAL format, recovery or
synchronization changes; no previously rejected experiment was reintroduced.

A test-only scoped guard forces the original cloning implementation. Tests
compare all contiguous slices of 14 representative accumulator states across
three key shapes (360 comparisons), including empty groups, NULL, signed
extremes, fractional AVG, long Unicode/NUL text and oversized key capacity.
Twelve SQL workloads compare complete results, with an independent model for
the primary text-group query. Every benchmark copy checks unchanged database
bytes, page checksums and empty WAL outside the timed interval.

Validation: formatting, strict all-target Clippy, locked all-target build, and
full locked tests pass: **648 passed, 0 failed, 60 ignored**, including the
doctest. The ignored release benchmark passed four times.

Apple M5, rustc 1.100.0, release-test build. Three phase-disabled passes and one
phase-recorded pass each cover 12 workloads at 1k/10k/100k input rows, five pairs
of fresh database copies per workload, alternating arm order and warming each
query once. Total: 1,440 timed queries. Builds/tests did not overlap timing.
The third unrecorded pass was added to investigate inconsistent projection
results; all passes are reported. These are warm-query measurements, not cold
cache or tail-latency claims.

100k-row wall medians in milliseconds, owned / copying:

| Workload | Pass 1 | Pass 2 | Pass 3 |
| --- | ---: | ---: | ---: |
| text-extrema-distinct | 55.121 / 58.508 | 56.050 / 59.637 | 60.740 / 67.350 |
| empty-scalar | 0.017 / 0.018 | 0.018 / 0.018 | 0.019 / 0.018 |
| hidden-having | 18.755 / 19.484 | 20.521 / 20.797 | 18.887 / 19.947 |
| left-join-all | 6.463 / 6.497 | 7.216 / 7.038 | 6.661 / 6.649 |
| text-group | 19.245 / 20.050 | 20.129 / 21.705 | 19.648 / 20.070 |
| text-group-limit | 20.786 / 21.551 | 21.448 / 22.018 | 20.519 / 21.180 |
| text-group-reordered | 25.829 / 24.114 | 22.597 / 23.330 | 21.752 / 22.412 |
| text-group-duplicate | 24.730 / 25.177 | 26.169 / 24.536 | 23.117 / 23.761 |
| bucket-group | 5.097 / 4.949 | 4.515 / 4.474 | 4.691 / 4.767 |
| having | 20.243 / 21.768 | 19.555 / 19.973 | 19.021 / 19.734 |
| scalar | 3.814 / 3.878 | 3.849 / 3.816 | 3.831 / 3.784 |
| join-all | 5.775 / 5.783 | 5.877 / 5.877 | 5.835 / 5.877 |

Text extrema with DISTINCT aggregates improve 5.8–9.8%; ordinary text grouping
improves 2.1–7.3%; LIMIT 10 grouping improves 2.6–3.6%. Reordered and duplicated
projections have mixed results, including 7.1% and 6.7% slower medians in one
pass each; the third pass improves both by roughly 3%. Bucket, scalar and join
controls show small mixed differences. This does not establish universal gains
or zero overhead for small results. In particular, scalar aggregation saves
little, and its last two pass medians are 0.9–1.2% slower.

Recorded text-group materialization is 4.467 / 5.192 ms (14.0% lower). Collection
is 12.059 / 12.385 ms, sorting 1.799 / 1.820 ms, and projection 0.033 / 0.033 ms.
Wall is 19.251 / 20.288 ms. Phase medians are attribution evidence, not an
additive accounting of the wall median. Collection remains the dominant cost.

The narrow ownership change, exact comparisons and repeated target-workload
gains justify merging despite the limited and noisy control results. Raw
samples and all-size median/range summaries accompany the external report.

```sh
cargo test --locked --lib owned_materialization_matches_clones_for_all_accumulators
cargo test --locked --lib milestone63_queries_match_cloned_materialization
cargo test --release --locked --lib executor::tests::profile_milestone63 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone63 -- --ignored --nocapture --exact
```

Next: profile high-cardinality group collection separately, including key
construction and hash lookup, before choosing another optimization. Do not
change group equality or aggregate semantics merely to reduce allocations.

## Milestone 64 — inline singleton group buckets

Decision: merge the inline bucket change. Baseline M63 was verified merged as
PR #59 at `6c11fe42000dc50e07738b14dee91f55f8fa8567`; local main was clean and
matched origin/main. M63 measured collection as the largest remaining text-group
phase. Inspection identified a separate Vec allocation for every fingerprint,
even when it identifies only one group.

Store a singleton group index inline. Promote it to a Vec only when another
unequal key has the same fingerprint, preserving insertion order. Full key
comparison remains mandatory on every lookup. Group keys, hashing, aggregates,
DISTINCT, error staging and output ordering are unchanged. Scalar aggregates
bypass buckets. Page/WAL formats and recovery guarantees are unchanged; no
rejected storage experiment is reintroduced.

A test-only scoped guard selects the original HashMap<u64, Vec<usize>>, including
its original entry size and allocations, in the same binary. Production has
only the inline implementation. Twelve SQL workloads compare complete results
with both normal and forced-collision hashing. Existing collision tests cover
multi-column keys, NULLs, booleans, repeated keys and encounter ordering;
existing allocation-budget/overflow tests still exercise failure staging.
The benchmark checks its primary text-group query against an independent model.
Each copy verifies unchanged database bytes, valid page checksums and empty WAL
outside timing.

Validation: formatting, strict all-target Clippy, locked all-target build and
full locked tests passed: **649 passed, 0 failed, 61 ignored**, including the
doctest. All three ignored release benchmark runs passed.

Apple M5, rustc 1.100.0, release-test build. Two phase-disabled passes and one
recorded pass each run 12 workloads at 1k/10k/100k inputs, five alternating pairs
of fresh database copies, one warmup per copy: 1,080 timed queries. No build or
other test overlaps measurements. The old arm is the directly paired current
baseline; the prior milestone's timing is not used to calculate improvement.

100k-row wall medians in milliseconds, inline / original:

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| text-extrema-distinct | 54.819 / 81.354 | 52.070 / 54.128 |
| empty-scalar | 0.020 / 0.021 | 0.019 / 0.019 |
| hidden-having | 17.278 / 18.795 | 17.243 / 19.971 |
| left-join-all | 6.741 / 6.589 | 6.966 / 6.999 |
| text-group | 16.962 / 20.052 | 17.872 / 19.555 |
| text-group-limit | 18.966 / 21.031 | 20.012 / 23.179 |
| text-group-reordered | 22.138 / 24.072 | 21.282 / 23.465 |
| text-group-duplicate | 23.415 / 24.451 | 21.909 / 24.156 |
| bucket-group | 4.545 / 4.616 | 4.379 / 4.570 |
| having | 17.216 / 19.379 | 17.320 / 19.389 |
| scalar | 4.324 / 4.472 | 3.958 / 3.896 |
| join-all | 6.498 / 6.380 | 5.863 / 5.971 |

Text grouping improves 8.6–15.4%, LIMIT 10 grouping 9.8–13.7%, reordered output
8.0–9.3%, and duplicated output 4.2–9.3%. The first text-extrema/DISTINCT pass
shows an unusually large 32.6% difference versus 3.8% in pass two; this noisy
result is not the basis for the merge or a reliable estimate of that workload's
gain. Scalar and full-row join controls show mixed differences, including slower
candidate medians. Small/control queries have no guaranteed speedup.

Recorded text-group collection is 11.124 / 13.146 ms (15.4% lower), materialization
4.586 / 4.832 ms, sorting 1.853 / 1.957 ms and projection 0.036 / 0.037 ms.
Wall is 17.654 / 21.392 ms. Phase medians do not add to the wall median, and
bucket destruction occurs outside collection timing. The experiment isolates
bucket representation, not every source of collection cost. Reduced collection
time and repeatable target-workload wall improvements justify the narrow change.
Map representation and allocation layout differ; no total-memory or tail-latency
claim is made. Raw samples and all-size ranges accompany the external report.

```sh
cargo test --locked --lib milestone64_queries_match_original_buckets
cargo test --release --locked --lib executor::tests::profile_milestone64 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone64 -- --ignored --nocapture --exact
```

Next: attribute remaining collection cost between key construction, map lookup
and staged accumulator updates. Preserve row-update atomicity and DISTINCT
failure guarantees in any subsequent experiment.

## Milestone 65 — local staging for one ordinary aggregate

Decision: merge. M64 was verified merged as PR #60 at
`67732e622547ecf44a284d674e37e158613a7e9b`; local main was clean and matched
origin/main before creating this branch.

### Measurement and choice

Test-only timers split collection into hashing, candidate lookup/full-key
comparison, new-key/accumulator preparation, accumulator update, and publication
of new groups into the vector/map. The unchanged baseline was measured first;
both labels ran the same M64 implementation. At 100k text-group rows, pooled
medians were 2.731 ms hashing, 3.534 lookup, 4.060 preparation, 3.873 update and
5.286 publication. Collection was 30.441 ms and wall 37.124 ms.

Per-row clocks materially perturb this workload: these are instrumented
attribution measurements, not estimates of production time or additive phase
accounting. This profile and inspection identified per-row staging allocation
as a narrow opportunity: even one COUNT allocates a temporary Vec. Publication
is another sizable phase, but changing it would require a separate experiment.

### Change and correctness

For exactly one non-DISTINCT aggregate, compute the replacement locally through
the existing next_acc validation and publish it only after success. No later
aggregate or DISTINCT reservation can fail in this case. Keep the existing
vector staging for multiple aggregates and all DISTINCT aggregates. Width
validation still occurs first. COUNT, SUM, AVG, MIN/MAX, NULL handling, overflow
checks and text ownership are unchanged. No page/WAL format, recovery, grouping
hash/equality or synchronization changes; no rejected experiment is restored.

A scoped test guard forces the original vector staging. New tests make 960
comparisons across six aggregate forms, ten valid/invalid accumulator states,
eight input shapes and both single/joined row views. They compare exact error
messages, final state and unchanged state on failure. Twelve SQL shapes compare
complete results with normal and forced-collision hashing, with an independent
model for the primary text-group query. Existing multi-aggregate atomicity,
DISTINCT allocation failures, overflow and recovery tests remain in the suite.

Formatting, strict all-target Clippy, locked all-target build and the full locked
test suite passed: **651 passed, 0 failed, 62 ignored**, including the doctest.
The baseline and three candidate release benchmark runs passed.

### Paired results

Apple M5, rustc 1.100.0, release-test build. Each run covers twelve workloads at
1k/10k/100k inputs, five alternating pairs of fresh database copies and one
warmup per copy. Two candidate runs disable recording; a third records phases.
The separate instrumented baseline adds another run: 1,440 timed queries total.
No builds or other tests overlap timing. Every copy verifies database bytes,
page checksums and an empty WAL outside timing. `copy=true` selects original
vector staging only in candidate runs; baseline labels both used original code.

100k-row wall medians in milliseconds, local / vector staging:

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| text-extrema-distinct | 53.721 / 53.623 | 53.239 / 52.917 |
| empty-scalar | 0.018 / 0.018 | 0.017 / 0.017 |
| hidden-having | 15.297 / 17.573 | 15.537 / 17.585 |
| left-join-all | 6.815 / 6.835 | 6.821 / 6.817 |
| text-group | 15.510 / 17.839 | 15.615 / 18.208 |
| text-group-limit | 17.003 / 19.259 | 16.977 / 19.103 |
| text-group-reordered | 18.882 / 20.931 | 19.048 / 21.354 |
| text-group-duplicate | 19.849 / 22.095 | 19.860 / 21.603 |
| bucket-group | 3.014 / 5.049 | 3.016 / 4.854 |
| having | 15.942 / 18.227 | 15.563 / 17.669 |
| scalar | 4.253 / 4.266 | 4.238 / 4.214 |
| join-all | 5.980 / 6.058 | 6.068 / 5.960 |

Text grouping improves 13.1–14.2%, LIMIT grouping 11.1–11.7%, reordered output
9.8–10.8%, duplicate output 8.1–10.2%, and bucket grouping 37.9–40.3%. The latter
still updates one aggregate per input even though few groups are returned.
Multi-aggregate and join controls show mixed differences, including small slower
candidate medians; there is no universal speedup claim. Five warm samples do not
establish cold-cache performance or tail latency. All samples and ranges are
retained in the evidence archive.

Recorded text-group update falls from 4.073 to 2.611 ms; collection is 31.006 /
29.501 ms (vector / local). Hashing, lookup, preparation and publication remain
similar (local: 2.771, 3.590, 4.132, 5.300 ms; vector: 2.793, 3.583, 4.116,
5.371 ms). Recorded wall is 35.886 / 37.575 ms (local / vector). These clocks
inflate total runtime substantially; the main speed claims use only recording-off
pairs. Production contains neither these timers nor the comparison guard.

The repeatable unrecorded gains, update-phase reduction and narrow atomicity
proof justify merging. This does not remove staging allocations from multiple
aggregates or DISTINCT and does not change how extrema themselves own text.

```sh
cargo test --locked --lib single_aggregate_staging_matches_errors_and_preserves_state
cargo test --locked --lib milestone65_queries_match_vec_staging
cargo test --release --locked --lib executor::tests::profile_milestone65 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone65 -- --ignored --nocapture --exact
```

Next: investigate new-group publication/map growth with recording-off paired
measurements. Avoid extrapolating instrumented per-row timer percentages into
production speedups or weakening multi-aggregate/DISTINCT failure guarantees.

## Milestone 66 — retain the group-map entry through insertion

Decision: merge. M65 was verified merged as PR #61 at
`bcc10365bfa0003fec5d8f9691c123cda6c5746e`. Local main was clean and matched
origin/main. M65 identified new-group publication as a remaining cost; inspection
showed a map get followed by a second entry lookup when publishing a new group.

The candidate obtains one map entry, checks all candidate keys through it,
and retains it while preparing the key and validating the aggregate update.
Only after success does it publish the new group and index through that entry.
It does not estimate cardinality or preallocate from input row count. Existing
map growth policy remains in use, but obtaining a vacant entry can grow capacity
before aggregate validation rather than after it. A failure may therefore leave
different transient capacity; it leaves no published group or map membership.

Full key comparisons, collision-list order, encounter order, scalar execution,
aggregate error semantics, DISTINCT staging and M65's single-aggregate fast path
are preserved. Page/WAL formats, recovery and synchronization are unchanged.
No rejected experiment is reintroduced.

### Validation

A test-only scoped guard runs the unchanged double-lookup absorb_row path.
Twelve SQL shapes compare complete results with normal and forced-collision
hashing. The primary text-group query also uses an independent result model.
Existing failed joined DISTINCT admission tests now explicitly assert that the
failed new key has no map entry, both on an empty map and after a successful
prior group. Existing collision, ordering, overflow and recovery tests pass.

Formatting, strict all-target Clippy, locked all-target build and full locked
tests passed: **652 passed, 0 failed, 63 ignored**, including the doctest.
All three ignored release benchmark runs passed. Each database copy checks
unchanged database bytes, page checksums and an empty WAL outside timing.

### Measurements

Apple M5, rustc 1.100.0, release-test build. Two recording-off passes and one
recorded pass cover 12 workloads at 1k/10k/100k inputs, five alternating pairs of
fresh copies and one warmup query per copy: 1,080 timed queries. No builds or
other tests overlap timing. The paired old arm is the current M65 path; prior
milestone measurements are motivation, not the denominator for speed claims.

100k-row wall medians in milliseconds, single / double lookup:

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| text-extrema-distinct | 51.814 / 52.539 | 51.974 / 52.031 |
| empty-scalar | 0.017 / 0.017 | 0.017 / 0.016 |
| hidden-having | 14.861 / 15.461 | 14.548 / 15.076 |
| left-join-all | 6.415 / 6.569 | 6.787 / 6.871 |
| text-group | 14.725 / 15.833 | 14.664 / 16.130 |
| text-group-limit | 16.107 / 17.347 | 16.165 / 17.063 |
| text-group-reordered | 17.968 / 19.046 | 18.194 / 18.769 |
| text-group-duplicate | 18.877 / 19.938 | 19.311 / 19.982 |
| bucket-group | 3.069 / 3.064 | 2.965 / 2.929 |
| having | 14.891 / 15.512 | 15.042 / 15.610 |
| scalar | 4.187 / 4.148 | 4.218 / 4.193 |
| join-all | 5.793 / 6.053 | 6.048 / 5.951 |

Text grouping improves 7.0–9.1%, LIMIT grouping 5.3–7.1%, reordered output
3.1–5.7%, duplicate output 3.4–5.3%, and visible/hidden HAVING roughly 3.5–4.0%.
Text extrema with DISTINCT gains little. Bucket grouping is 0.2–1.2% slower;
scalar and join controls are mixed, including regressions. The merge rests on
repeatable gains for many-group workloads and a narrow correctness boundary,
not a claim that every query benefits. Five warm samples do not establish
cold-cache behavior or tail latency. Raw samples and all-size ranges accompany
the external report.

Recorded text-group lookup rises from 3.333 to 4.593 ms while publication falls
from 5.684 to 2.636 ms. Map-entry acquisition and possible growth moved into the
lookup interval, so the publication drop alone overstates the saved work.
The median of each sample's lookup-plus-publication is 7.246 / 9.011 ms
(single / double). Collection is 27.521 / 29.263 ms, and wall 33.635 / 35.478 ms.
Hashing, preparation and update remain similar. Per-row clock recording inflates
runtime substantially; the headline comparisons use recording-off pairs, and
phase medians are not an additive accounting of the wall median. Production has
no recorder or reference-path guard.

```sh
cargo test --locked --lib milestone66_queries_match_double_lookup
cargo test --release --locked --lib executor::tests::profile_milestone66 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone66 -- --ignored --nocapture --exact
```

Next: investigate new-group key/accumulator preparation with allocation evidence.
Do not reserve for an entire input table without measuring the memory cost on
low-cardinality, filtered and joined workloads.

## Milestone 67 — omit absent DISTINCT state for one ordinary aggregate

Decision: merge the narrowed implementation. M66 was verified merged as PR #62
at `e65fde0dbc21971ccd21dbce5327150a71e24650`; main was clean and synced.
Inspection of the remaining new-group preparation cost found one allocation per
group for a Vec containing only None, even for a single ordinary COUNT.

### Final scope and correctness

For exactly one non-DISTINCT aggregate, fresh_seen returns an empty Vec. Its
capacity is zero, eliminating the absent-set allocation and its later free.
Multiple aggregates and all DISTINCT plans retain the existing ordinal-aligned
layout. update_acc accepts an empty seen slice only for that single ordinary
aggregate; accumulator width still must match. Optional reads replace indexing,
and all DISTINCT mutation paths retain validated, full-width state.

Key ownership, group hashing/equality, update staging, NULLs, arithmetic checks,
encounter order and results are unchanged. No page/WAL format, recovery or
synchronization changes; no rejected experiment is restored. This proves one
omitted vector allocation per eligible group, not a measured total-memory/RSS
reduction. Scalar queries have only one such vector, so little benefit is expected.

New tests compare omitted and dense state across ordinary aggregate types,
NULL/integer/text/boolean/invalid rows, single and joined row views, overflow
and late failure. They check exact errors, final state and no mutation on error.
They assert zero capacity only for eligible plans, retained full-width state for
multi-aggregate/DISTINCT plans, and rejection of missing DISTINCT or partial
state. Twelve SQL shapes compare full results with normal and forced collisions;
the primary text-group query also checks an independent model. Existing atomicity,
allocation-failure, collision and recovery tests remain in the full suite.

Final validation: formatting, strict all-target Clippy, locked all-target build
and full locked tests pass: **654 passed, 0 failed, 64 ignored**, including the
doctest. Three final ignored release benchmarks passed. Each copy verifies
unchanged database bytes, checksums and empty WAL outside timing.

### Rejected broader scope

The initial candidate omitted state for every all-ordinary plan. Its scalar
multi-aggregate control regressed 3.8% and 5.3% in the two recording-off runs,
with 2.2% in the recorded run. Rechecking the aggregate list per row bought
little for one scalar group. That broader implementation was narrowed before
commit. Its logs are preserved with a broad label; none of the final table uses
them. The final implementation was fully retested and rebenchmarked.

### Final measurements

Apple M5, rustc 1.100.0, release-test build. Two recording-off passes and one
recorded pass each cover 12 workloads at 1k/10k/100k input rows, five alternating
pairs of fresh copies and one warmup per copy. There are 1,080 final timed queries
plus 1,080 exploratory broad-scope queries. Builds/tests did not overlap timing.
The dense-state arm uses a scoped guard in the same binary, retaining the prior
allocation layout; both arms share the final update validation/access code.
Thus this comparison isolates state representation rather than a separately
compiled old executable. `copy=true` means dense state.

100k-row wall medians in milliseconds, omitted / dense state:

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| text-extrema-distinct | 52.180 / 52.310 | 52.543 / 52.741 |
| empty-scalar | 0.018 / 0.019 | 0.019 / 0.019 |
| hidden-having | 13.212 / 14.868 | 13.614 / 15.247 |
| left-join-all | 6.700 / 6.729 | 6.981 / 6.913 |
| text-group | 13.470 / 15.219 | 14.238 / 16.097 |
| text-group-limit | 14.675 / 16.463 | 14.517 / 16.239 |
| text-group-reordered | 16.650 / 18.121 | 16.797 / 18.113 |
| text-group-duplicate | 17.896 / 19.335 | 17.682 / 19.286 |
| bucket-group | 2.969 / 2.983 | 2.885 / 2.895 |
| having | 13.542 / 15.100 | 13.678 / 15.074 |
| scalar | 4.186 / 4.188 | 4.319 / 4.235 |
| join-all | 5.839 / 5.784 | 6.081 / 5.929 |

Text grouping improves 11.5–11.6%, LIMIT grouping 10.6–10.9%, reordered output
7.3–8.1%, and duplicated output 7.4–8.3%. Bucket grouping changes little.
Scalar controls are essentially tied in one pass and 2.0% slower in the other;
join controls also vary, including a 2.6% slower median. No universal speedup or
zero-overhead claim is made. Five warm samples do not establish cold-cache or
tail performance; all raw samples and ranges are retained.

Recorded text-group preparation is 3.272 / 4.157 ms; materialization is 3.702 /
4.475 ms (omitted / dense). The latter interval also includes destruction of
consumed group state. Collection is 27.466 / 28.423 ms and wall 33.156 / 35.268 ms.
Update is similar at 2.575 / 2.593 ms. Per-row clocks substantially inflate runtime;
headline gains use recording-off pairs. Phase medians are not additive wall-time
accounting. Production has neither the recorder nor the comparison guard.

Repeatable many-group gains, explicit allocation evidence and the narrowly
validated state representation justify the final change.

```sh
cargo test --locked --lib omitted_seen_matches_dense_state_and_rejects_missing_distinct_sets
cargo test --locked --lib milestone67_queries_match_dense_seen
cargo test --release --locked --lib executor::tests::profile_milestone67 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone67 -- --ignored --nocapture --exact
```

Next: reassess remaining key/accumulator allocations and query mix before
extending this representation. Do not reapply the rejected all-ordinary scope
without new evidence addressing the multi-aggregate scalar regression.

## Milestone 68 — inline ordinary COUNT accumulators in groups

Decision: merge. M67 was verified merged as PR #63 at
`d8c62cee774b5e63db93dbd5d0680bca9b8f535b`; main was clean and synced.
The remaining group-preparation path still allocated a Vec<AccValue> for one
COUNT value. This experiment removes that allocation rather than preallocating
space for estimated groups or broadening M67's rejected all-ordinary scope.

### Change and correctness boundary

GroupAcc holds either one inline i64 count or the existing accumulator vector.
Only grouped plans with exactly one ordinary COUNT(*) or COUNT(column) select
the inline form. COUNT(DISTINCT), other aggregate types, multiple aggregates and
scalar execution retain their existing accumulator storage. The inline update
uses a local one-element array and the same update_acc validation, publishing
the new count only after success. NULL handling, overflow, error propagation,
DISTINCT reservation guarantees and collision/encounter ordering are unchanged.

Owned materialization accepts an exact-size iterator, allowing the inline count
to become an output cell without constructing an intermediate heap vector.
Existing vector-backed and scalar paths use the same conversion as before;
compact result capacity is retained. No page/WAL format, recovery or
synchronization changes and no rejected experiment is restored.

Tests confirm the GroupAcc field is no larger than the previous Vec field on
the tested target. They compare inline/vector count updates for COUNT(*) and
COUNT(column), ordinary and near-overflow states, NULL/missing/text/integer
inputs and single/joined row views. Exact errors, state preservation after
failure, result equality and compact output capacity are checked. Constructor
tests keep DISTINCT, other and multiple aggregates on the vector path.

Twelve SQL shapes compare full results with normal and forced-collision hashing;
the primary text-group query also checks an independent model. Every benchmark
copy verifies unchanged database bytes, checksums and empty WAL outside timing.
The existing overflow, atomicity, collision, materialization and recovery tests
pass. Final validation: formatting, strict all-target Clippy, locked all-target
build, and **656 passed, 0 failed, 65 ignored**, including the doctest. All three
ignored release benchmark runs passed.

### Measurements

Apple M5, rustc 1.100.0, release-test build. Two recording-off runs and one
recorded run each cover 12 workloads at 1k/10k/100k inputs, five alternating pairs
of fresh copies with one warmup per copy: 1,080 timed queries. No builds or other
tests overlap timing. A test-only guard forces vector-backed grouped counts;
both arms share the final wrapper and iterator-based materialization. This
isolates representation rather than comparing separately compiled executables.
`copy=true` denotes the heap-count arm. Production has no comparison guard.

100k-row wall medians in milliseconds, inline / heap count:

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| text-extrema-distinct | 56.288 / 55.809 | 54.115 / 54.327 |
| empty-scalar | 0.019 / 0.019 | 0.017 / 0.016 |
| hidden-having | 12.344 / 14.137 | 11.894 / 13.463 |
| left-join-all | 7.432 / 7.455 | 7.008 / 7.003 |
| text-group | 11.952 / 14.124 | 12.756 / 15.686 |
| text-group-limit | 13.748 / 15.607 | 14.806 / 16.506 |
| text-group-reordered | 16.413 / 18.294 | 16.336 / 18.404 |
| text-group-duplicate | 16.548 / 18.425 | 17.024 / 18.921 |
| bucket-group | 2.955 / 2.962 | 3.177 / 3.094 |
| having | 12.511 / 14.575 | 12.474 / 14.566 |
| scalar | 4.357 / 4.496 | 4.299 / 4.332 |
| join-all | 6.371 / 6.425 | 6.104 / 6.216 |

Text grouping improves 15.4–18.7%, LIMIT grouping 10.3–11.9%, reordered output
10.3–11.2%, duplicated output 10.0–10.2%, and HAVING workloads 11.7–14.4%.
Bucket grouping is nearly tied in pass one and 2.7% slower in pass two; its
recorded run is also 2.7% slower. It saves few allocations and still pays the
inline update path on every row. Other controls are mixed; no universal speedup
or zero-overhead claim is made. The repeatable many-group benefit justifies the
change despite this small-result tradeoff.

Recorded text-group preparation is 2.710 / 3.344 ms and materialization (including
consumed state destruction) is 3.029 / 4.077 ms. Collection is 27.166 / 27.918 ms,
update 2.635 / 2.621 ms and wall 32.445 / 34.111 ms (inline / heap). Per-row clock
recording substantially inflates runtime, so headline gains use recording-off
pairs. Phase medians do not sum to wall medians. Five warm samples do not
establish cold-cache behavior or tail latency; raw samples and all-size ranges
are retained. The layout/constructor tests establish an eliminated per-group
accumulator allocation without a larger field, not measured peak RSS savings.

```sh
cargo test --locked --lib inline_group_count_matches_heap_errors_and_layout
cargo test --locked --lib milestone68_queries_match_heap_count
cargo test --release --locked --lib executor::tests::profile_milestone68 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone68 -- --ignored --nocapture --exact
```

Next: reassess grouping-key allocation/materialization and the broader query
mix. Do not generalize inline state to larger accumulator variants without
checking group layout, repeated-update controls and failure behavior.

## Milestone 69 — prepare single-key COUNT buffers for materialization

Decision: merge with the explicit transient-capacity tradeoff below. M68 was
verified merged as PR #64 at `19d9dd4737e97c35733cf180e262bbe1197231d4`;
local main was clean and synced. Its remaining materialization path reserves
space when appending the count to each one-cell key vector.

### Change and capacity tradeoff

For exactly one grouping key and one ordinary COUNT(*) or COUNT(column), reserve
two Value slots when constructing the key. Its logical length remains one until
materialization appends the count. Other aggregate shapes, DISTINCT, multiple
keys and scalar queries retain existing capacity behavior. Hashing, equality,
key values, aggregate updates, collision order and error behavior are unchanged.
No page/WAL format, recovery or synchronization changes; no rejected experiment
is restored. This is a per-observed-group reservation, not preallocation from
input table size or a guessed group count.

On the measured build Value is 32 bytes. Before materialization, each eligible
group therefore requests 32 additional bytes of key capacity compared with the
compact-key path: 3,200,000 bytes (about 3.05 MiB) per 100,000 eligible groups.
This capacity is used by the count cell during materialization, and final
capacity/length are both two. It does not enlarge returned results or retained
LIMIT results. This calculation concerns requested vector capacity, not measured
peak RSS or allocator overhead. Earlier capacity can increase live memory during
collection; no claim of lower total memory or lower peak allocation is made.

### Correctness and validation

Tests cover both COUNT forms with NULL, integer, boolean and long Unicode text
keys. They compare complete materialized values, assert compact final capacity,
and verify that materialization preserves the buffer pointer (no growth).
Constructor tests retain compact keys for DISTINCT, other/multiple aggregates,
zero keys and composite keys. A scoped test guard forces original compact-key
capacity for paired comparisons.

Twelve SQL shapes compare full results under normal and forced-collision hashing;
the primary text-group query also checks an independent model. Each benchmark
copy verifies unchanged database bytes, page checksums and empty WAL outside
timing. Existing error, collision, ordering, materialization and recovery tests
pass. Formatting, strict all-target Clippy, locked all-target build and full
locked tests passed: **658 passed, 0 failed, 66 ignored**, including the doctest.
All three ignored release benchmark runs passed.

### Measurements

Apple M5, rustc 1.100.0, release-test build. Two recording-off passes and one
recorded pass each cover twelve workloads at 1k/10k/100k input rows, five
alternating pairs of fresh copies with one warmup per copy: 1,080 timed queries.
No builds or other tests overlap timing. Both arms share final code and differ
only in initial key capacity; `copy=true` selects the old compact capacity.

100k-input-row wall medians in milliseconds, prepared / compact keys:

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| text-extrema-distinct | 57.385 / 55.153 | 54.583 / 53.298 |
| empty-scalar | 0.020 / 0.020 | 0.020 / 0.018 |
| hidden-having | 11.309 / 13.274 | 10.211 / 12.523 |
| left-join-all | 7.327 / 7.356 | 6.653 / 7.123 |
| text-group | 10.091 / 12.645 | 10.829 / 12.451 |
| text-group-limit | 11.514 / 14.150 | 11.405 / 14.447 |
| text-group-reordered | 14.306 / 16.826 | 14.408 / 16.714 |
| text-group-duplicate | 14.706 / 16.520 | 14.964 / 16.601 |
| bucket-group | 3.097 / 3.081 | 3.143 / 3.134 |
| having | 10.207 / 12.102 | 10.296 / 12.339 |
| scalar | 4.220 / 4.227 | 4.119 / 4.164 |
| join-all | 5.706 / 5.671 | 5.714 / 5.779 |

Text grouping improves 13.0–20.2%, LIMIT grouping 18.6–21.1%, reordered output
13.8–15.0% and duplicated output 9.9–11.0%. Bucket grouping is 0.5–0.6% slower;
it avoids very few reallocations. Controls are mixed: text extrema/DISTINCT is
2.4–4.0% slower even though its capacity policy is unchanged, while some join
medians are faster. These measurements do not establish universal gains or
zero overhead. Five warm samples do not establish cold-cache or tail behavior.
All raw samples and all-size median/range summaries are retained.

Recorded text-group materialization falls from 3.124 to 0.963 ms. Preparation
is similar at 2.677 / 2.642 ms (prepared / compact), collection 26.602 / 26.956 ms,
and wall 29.557 / 31.876 ms. Per-row clock instrumentation inflates runtime;
headline gains use recording-off pairs. Phase medians are not additive wall
accounting. Production has no timing recorder or comparison guard.

Repeatable large-result gains and eliminated per-group buffer growth justify
the narrowly scoped extra collection-time capacity. Do not generalize this to
wide keys or many aggregates without measuring their much larger memory tradeoff.

```sh
cargo test --locked --lib prepared_group_keys_preserve_values_and_avoid_growth
cargo test --locked --lib milestone69_queries_match_compact_keys
cargo test --release --locked --lib executor::tests::profile_milestone69 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone69 -- --ignored --nocapture --exact
```

Next: refresh the broader read/write workload profile before another grouping
specialization. Materialization is now much smaller; use new measurements to
choose the next bottleneck rather than extending the capacity policy by default.

## Milestone 70 — broad post-M69 read/write profile

Decision: merge the reproducible survey and report; no production behavior
changes. M69 was verified merged as PR #65 at
`eb69bbef4aa1cef760b3077448b54a371b41913e`; local main was clean and synced.
The new ignored profile_milestone70 entry point explicitly identifies this
baseline and reuses the established M54 write/read and M60 extended-read models.
Their output labels are retained and denote reruns, not historical measurements.

### Method and validation

Apple M5, rustc 1.100.0, release-test build. Two independent passes each cover
25 workloads at 1k/10k/100k input rows, three fresh-copy pairs per workload,
alternating recording off/on: **900 timed statements** total. The fixture uses
seed 0x3100, two user indexes and four indexed label rows. Durability is enabled.
Reads warm their own query once; writes warm with COUNT, so their timed operation
is the first mutation of each copy. Builds and other tests do not overlap timing.

Independent models check query results and affected rows, table values, row IDs
and next IDs. Writes reopen the database and compare both applicable indexes
with reference postings; checksums and an empty WAL are verified. Read queries
must leave database bytes unchanged. Recording-off and recording-on write arms
must produce identical results and database bytes. This is not a new power-loss
experiment; existing recovery/failure tests remain part of full validation.

Both release passes completed all 450 samples and passed. Formatting, strict
all-target Clippy, locked all-target build and the full locked suite passed:
**658 passed, 0 failed, 67 ignored**, including the doctest. Only an ignored test
entry point and documentation are added. No page/WAL formats, durability rules,
error precedence or recovery guarantees change, and no rejected experiment is
reintroduced.

### Current statement times

100k-input-row wall medians in milliseconds, recording disabled:

| Workload | Pass 1 | Pass 2 |
| --- | ---: | ---: |
| select-index | 0.009 | 0.008 |
| select-range | 0.013 | 0.012 |
| select-scan | 1.732 | 1.720 |
| count | 0.439 | 0.465 |
| group | 2.967 | 2.937 |
| join | 3.956 | 3.951 |
| sort-limit | 0.532 | 0.537 |
| update-index | 12.729 | 13.492 |
| update-scan | 57.179 | 57.885 |
| insert-one | 12.480 | 12.562 |
| insert-batch | 12.221 | 12.644 |
| one | 15.521 | 15.972 |
| ten | 22.449 | 22.754 |
| ten-no-bucket | 20.392 | 21.455 |
| half | 63.521 | 62.113 |
| alternating | 73.457 | 74.144 |
| all | 77.956 | 78.400 |
| text-count | 1.150 | 1.114 |
| text-sort | 0.743 | 0.803 |
| text-group | 9.778 | 9.906 |
| distinct-bucket | 3.142 | 3.112 |
| join-count | 3.198 | 3.252 |
| join-group | 5.570 | 5.551 |
| null-count | 0.632 | 0.598 |
| group-having | 2.982 | 3.050 |

These are current-baseline measurements, not before/after speedups. Three samples
per arm and two runs support workload selection, not tail-latency guarantees.
All-size medians/ranges and raw samples accompany the external report. No cold
cache, concurrent load, multi-device, production percentile or peak-memory claim
is made. Sync latency depends on the host/filesystem and can vary substantially.

### Findings and next engineering target

1. Large writes now dominate this matrix. Delete-all is 77.956–78.400 ms;
   alternating deletes 73.457–74.144 ms; half deletes 62.113–63.521 ms; scan-based
   updates 57.179–57.885 ms. The most expensive measured read is text grouping
   at 9.778–9.906 ms. Continuing grouping specializations is not the default
   priority after this refresh.
2. Small writes are substantially durability-bound. The recorded indexed update
   spends roughly 11 ms across WAL sync, database sync and WAL clearing, against
   about 12 ms recorded wall. These phase medians are illustrative, not additive
   accounting. Do not weaken synchronization or recovery to improve these numbers.
3. The next focused target is scan-update application. Its recorded apply phase
   repeats at 26.739 and 26.666 ms. Source inspection places this timer around
   snapshot cloning plus Editor::rewrite_changes, including request validation,
   row lookup, row rewriting and preparation of dirty pages. The matrix updates
   names where active=TRUE, retaining indexed keys. Memory execution is 8.468 /
   8.540 ms; compare is 4.485 / 4.550 ms; WAL encode is 2.870 / 2.909 ms. Finer
   attribution is required before choosing which part of application to change.
4. Large-delete index editing is the secondary target: delete-all records 23.918 /
   23.784 ms, half deletes about 15.3 ms and alternating about 16 ms. This does
   not justify restoring rejected M37/M38 validation/rewrite experiments or M55
   sparse deletion. Ten-row deletion still emits 499 frames/2,045,996 WAL bytes;
   changing it needs new evidence, not repetition of the rejected strategy.

Representative durable outputs agree in both passes:

| Workload | WAL bytes | Frames |
| --- | ---: | ---: |
| Indexed name update | 12,396 | 3 |
| Scan name update | 6,309,996 | 1,539 |
| Delete one | 36,996 | 9 |
| Delete ten | 2,045,996 | 499 |
| Delete half | 7,101,296 | 1,732 |
| Delete alternating | 11,537,496 | 2,814 |
| Delete all | 12,168,896 | 2,968 |

### Instrumentation limits

The newer per-row group timers materially inflate recording-on reads. Text
GROUP BY is roughly 29.7–29.9 ms recorded versus 9.8–9.9 ms off; bucket GROUP BY
is about 16 ms recorded versus 3 ms off. Never interpret the recording-on wall
as production performance. Write subphase coverage also differs by path: zero
heap/index subphase fields on scan updates mean these fields do not expose that
path's work, not that no heap work occurred. Nested timers and median summaries
must not be summed as disjoint wall-time components.

Milestone 70 stops at an evidence-backed profiling checkpoint because the
broad apply interval does not yet identify a safe optimization. Next: separately
measure snapshot cloning, request validation/lookup, record decoding/encoding,
page/slot rewrites and dirty-page preparation for scan updates, with paired
recording-off controls. Preserve interleaved request/error precedence and all
recovery checks. No speculative production change is bundled with this report.

```sh
cargo test --release --locked --lib executor::tests::profile_milestone70 -- --ignored --nocapture --exact
```

## Milestone 71 — snapshot-backed slotted-page compaction

Decision: merge. M70 was verified merged as PR #66 at
`78643d30e0cb3b7da12ea90a0d40bc3c4d8dbaec`; the worktree was clean. Its scan
UPDATE apply phase was about 26.7 ms, motivating detailed attribution before
selecting an optimization.

### Profile and implementation

New test-only timers separate snapshot cloning, request validation/lookup, record
encoding, in-place overwrites, index maintenance, relocation, dirty-page
preparation and compaction. Two instrumented unchanged-baseline runs preceded
the candidate. The second recorded scan-update relocation at a pooled median
8.642 ms; snapshot cloning was only 0.028 ms. Per-row timers materially increase
runtime, so these figures select work, not predict production latency.

Inspection found that slotted-page compaction copied every live payload into a
separate allocated vector. The new implementation retains checked slot/offset/
length metadata, copies the fixed 4096-byte page once to a stack array, and packs
payloads from that stable snapshot in the exact same reverse-slot order.
Metadata remains vector-backed: this is not allocation-free compaction. It
removes per-payload allocations while using 4 KiB of bounded stack scratch.

All slot-entry checks still complete before mutation. Packing bounds checks,
slot-directory writes, header updates and untouched bytes follow the original
order. A test-only guard retains the old per-cell-copy implementation. No page
or WAL format, checksum policy, synchronization, recovery, request/error order
or index-validation rules change. The rejected borrowed-record experiment is
not restored: rewrite_row still owns its decoded old record as before.

### Correctness and validation

A new differential test uses 64 fragmented-page fixtures with varied payload
sizes, deletion holes and shortened cells, each tested intact and under four
slot/header corruptions. All 320 cases compare exact errors and the entire page
image, including any partial mutation on error. Update integration tests and
benchmarks compare results, affected counts, database bytes, row IDs/counters,
reopened table rows and both index postings against the independent model.
Checksums and an empty WAL are verified outside timing.

Formatting, strict all-target Clippy, locked all-target build and full tests
passed: **660 passed, 0 failed, 68 ignored**, including the doctest. Existing
storage corruption, crash/recovery and commit-failure tests run on the candidate.
The final diagnostic flag is test-only; strict all-target Clippy was rerun after
adding it. Final-head CI reruns the complete suite.

### Paired measurements

Apple M5, rustc 1.100.0, release-test build. The update-index workload changes
one row's name; update-scan changes names where active=TRUE. Both retain indexed
keys. Each pass covers 1k/10k/100k input rows, five alternating fresh-copy pairs
per workload, warming with COUNT before the first mutation. Candidate and
reference use identical clocks/recording settings. Two durable recording-off
passes, one durable recorded pass and two sync-suspended diagnostic passes
contain 300 timed statements; the two earlier baselines add 120. Builds/tests
do not overlap timing. Baseline labels both ran unchanged compaction.

Durable wall medians in milliseconds, snapshot / per-cell copies:

| Input rows | Workload | Pass 1 | Pass 2 |
| ---: | --- | ---: | ---: |
| 1000 | update-index | 12.207 / 11.570 | 13.128 / 12.137 |
| 1000 | update-scan | 11.899 / 13.181 | 12.154 / 13.159 |
| 10000 | update-index | 13.470 / 13.780 | 13.138 / 13.412 |
| 10000 | update-scan | 22.963 / 25.142 | 22.116 / 25.347 |
| 100000 | update-index | 15.623 / 15.675 | 14.777 / 14.667 |
| 100000 | update-scan | 54.401 / 57.731 | 54.569 / 57.166 |

Scan updates improve 7.6–9.7% at 1k inputs, 8.7–12.7% at 10k, and 4.5–5.8% at
100k. Small indexed updates are mixed, including 5.5–8.2% slower medians at 1k;
this is not a universal speedup. No attribution of all those differences to
sync noise is claimed. Three sizes and five samples do not establish tail
latency, cold-cache behavior, every update shape or sparse-page performance.

At 100k inputs, recorded compaction falls from 3.644 to 1.245 ms and relocation
from 8.630 to 6.208 ms. Total rewrite falls from 28.209 to 25.605 ms. Encoding,
overwrite, index maintenance and finishing remain similar. Compaction is nested
inside relocation, which is inside rewrite/apply; do not sum these timers.
Recorded wall is 67.920 / 70.031 ms, versus the recording-off table above.

The diagnostic RUSTDB_SUSPEND_SYNC=1 uses the existing test-only switch to skip
commit WAL and database syncs. It does not remove all filesystem I/O or the
WAL-clearing sync and is neither a pure CPU benchmark nor a durability result.
Its 100k scan medians are 45.805 / 47.981 ms and 43.667 / 46.567 ms (4.5–6.2%
faster). Point-update diagnostics remain mixed, including a slower 1k sample
median; no zero-overhead fallback claim is made. Production cannot enable the
switch, and all headline gains use normal durable commits.

Full database images match within every candidate/reference pair. The recorded
100k scan writes 6,309,996 WAL bytes in 1,539 frames in both arms; indexed update
writes 12,396 bytes in three frames. No recovery guarantees were traded for the
speedup. Raw baseline, final and diagnostic samples and ranges are archived.

The repeatable durable scan benefit, compaction-phase reduction and exact
byte/error equivalence justify this narrow change. The remaining relocation
cost is not assumed to be another compaction opportunity.

```sh
cargo test --locked --lib snapshot_compaction_matches_cell_copies_and_corruption
cargo test --locked --lib milestone71_updates_match_per_cell_compaction
cargo test --release --locked --lib executor::tests::profile_milestone71 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone71 -- --ignored --nocapture --exact
# Diagnostic only; not durable:
RUSTDB_SUSPEND_SYNC=1 cargo test --release --locked --lib executor::tests::profile_milestone71 -- --ignored --nocapture --exact
```

Next: use the new breakdown to examine record encoding and remaining relocation
work, with growing/shrinking/no-op and indexed-key-change controls before
selecting another optimization. Preserve all record validation and error order.

## Milestone 72 — encode updated records from borrowed values

Decision: merge the narrow encoder change. M71 was verified merged as PR #67
at `95b7f51ab1c56315fb168743d3cf5fa7f9dbf653`; local worktree was clean.
Its remaining encoding interval included cloning the new row into a temporary
StoredRecord solely to call the encoder.

### Change and correctness

Add an internal encode_record_parts function taking row id, links and a borrowed
value slice. The original encode_record API delegates to the same codec. Only
rewrite_row switches from constructing an owned temporary to passing its new
values directly. Record-fit checks, length computation, value-count validation,
field order, tags, endianness and error order remain unchanged. The encoded byte
vector is still owned. Old stored record bytes are still copied and fully
decoded before editing: this does not revive the rejected borrowed-read path.

This removes a temporary value-vector allocation and cloned text payloads per
changed row. It does not remove old-record decoding, encoded-output allocation,
page validation or index checks. No page/WAL formats, checksum rules, recovery,
synchronization or commit ordering change; no rejected experiment is restored.

A test-only reference preserves the original codec body. Tests compare exact
bytes across NULL, signed integer extremes, empty/Unicode/NUL text, booleans,
row-id/link extremes and value slices. They also compare exact errors for record
size/count overflow, unsupported ratios and boundary-sized text. Existing codec,
update error/rollback and recovery tests remain in the suite.

### Expanded integration coverage

The six workload shapes are:

- update-index: change one indexed-ID-selected row's name to 'edited'.
- update-scan: change every active row's name to 'edited'.
- update-grow: active rows with id <= 2000 get a longer relocation-test name.
- update-shrink: the same bounded rows get empty names.
- update-noop: those rows assign name to itself and must write no WAL/database bytes.
- update-key: those rows set indexed bucket to 10, including NULL-to-key changes.

The bounded controls affect up to 1,000 rows, not half of every table size.
Independent models check affected counts, full rows, row IDs/counters, reopened
tables and both indexes. Candidate/reference database bytes must match exactly;
checksums and empty WAL after completion are verified. Formatting, strict
all-target Clippy, locked all-target build and full locked tests passed:
**662 passed, 0 failed, 69 ignored**, including the doctest. All five release
benchmark runs passed. The initially attempted arithmetic expression in the
indexed-key benchmark was unsupported SQL and was corrected before final
validation; it was not a production failure.

### Measurements

Apple M5, rustc 1.100.0, release-test build. Two durable recording-off runs, one
durable recorded run and two explicitly non-durable diagnostics each cover
six workloads at 1k/10k/100k inputs, five alternating fresh-copy pairs, warmed
with COUNT before the first mutation: **900 timed statements**. Builds/tests do
not overlap timing. A scoped test guard restores the temporary owned clone;
both arms use the same final codec core. The independent original-codec test
checks that this refactoring preserves bytes/errors.

Durable wall medians in milliseconds, borrowed / cloned values:

| Input rows | Workload | Pass 1 | Pass 2 |
| ---: | --- | ---: | ---: |
| 1000 | update-index | 10.949 / 11.346 | 11.754 / 13.258 |
| 1000 | update-scan | 13.319 / 13.115 | 12.645 / 11.888 |
| 1000 | update-grow | 16.771 / 17.484 | 16.988 / 16.559 |
| 1000 | update-shrink | 13.619 / 12.961 | 13.419 / 14.017 |
| 1000 | update-noop | 0.294 / 0.294 | 0.266 / 0.276 |
| 1000 | update-key | 15.490 / 15.614 | 15.121 / 15.559 |
| 10000 | update-index | 12.067 / 12.878 | 14.110 / 13.331 |
| 10000 | update-scan | 22.151 / 21.840 | 23.831 / 22.454 |
| 10000 | update-grow | 18.116 / 17.398 | 18.134 / 17.895 |
| 10000 | update-shrink | 13.605 / 14.423 | 14.521 / 13.442 |
| 10000 | update-noop | 0.561 / 0.544 | 0.560 / 0.540 |
| 10000 | update-key | 17.255 / 16.498 | 17.277 / 17.201 |
| 100000 | update-index | 13.960 / 14.383 | 14.000 / 14.389 |
| 100000 | update-scan | 54.333 / 56.095 | 54.324 / 55.391 |
| 100000 | update-grow | 19.602 / 20.556 | 19.437 / 19.218 |
| 100000 | update-shrink | 16.641 / 16.352 | 16.625 / 16.707 |
| 100000 | update-noop | 2.524 / 2.498 | 2.514 / 2.407 |
| 100000 | update-key | 22.666 / 22.397 | 21.290 / 22.229 |

At 100k inputs, scan updates improve 3.1% and 1.9%. Smaller workloads are mixed,
including scan regressions of 1.4–6.4% at 1k/10k, and some growing/shrinking/key
controls regress as well. No-op controls also vary despite bypassing encoding;
that illustrates variability without proving the cause of every difference.
There is no universal speedup or zero-overhead claim. The benefit scales with
changed-row encoding work and is modest in durable wall time.

The recorded 100k scan encoding interval falls from 3.579 to 1.980 ms (44.7%).
Rewrite falls from 26.274 to 24.726 ms; relocation is 6.354 / 6.377 ms and
compaction 1.249 / 1.253 ms (borrowed / cloned). Other page/update work is similar.
Recorded wall is 66.275 / 67.498 ms. Timers are nested, and per-row recording
adds overhead; do not sum medians or use recorded wall as production latency.

The test-only RUSTDB_SUSPEND_SYNC=1 diagnostics skip commit WAL/database syncs,
but still include filesystem writes and WAL-clearing sync. They are not pure
CPU measurements or durability results. Their 100k scan medians are 42.547 /
44.170 ms and 43.488 / 45.336 ms (3.7–4.1% faster). Smaller diagnostic controls
remain mixed. Production cannot enable this switch; headline gains use normal
durable commits. Five samples per arm do not establish cold-cache, tail or
concurrent-workload performance. All samples and ranges are archived.

Both recorded 100k scan arms write 6,309,996 WAL bytes in 1,539 frames; no-op
writes zero. Full database images and reopened results/indexes match for every
pair. The original-codec proof, removed transient allocations and repeatable
large-update/encoding gains justify the narrow change despite limited gains
and variability in the controls.

```sh
cargo test --locked --lib borrowed_record_parts_match_original_bytes_and_errors
cargo test --locked --lib milestone72_updates_match_cloned_values
cargo test --release --locked --lib executor::tests::profile_milestone72 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone72 -- --ignored --nocapture --exact
# Diagnostic only; not durable:
RUSTDB_SUSPEND_SYNC=1 cargo test --release --locked --lib executor::tests::profile_milestone72 -- --ignored --nocapture --exact
```

Next: investigate the remaining relocation and per-row bookkeeping costs using
the expanded controls. Do not remove stored-record validation or generalize
this result into a durability or small-update performance claim.
## Milestone 73 — direct index traversal experiment (not adopted)

Decision: retain the M72 production implementation. Removing the temporary list
of matching index positions reduces recorded bookkeeping, but these measurements
do not establish a repeatable durable end-to-end benefit. This milestone merges
only this report; the experiment and its harness are preserved on
`feat/milestone-73`, commit `ae77225833ef9b5e7f73f532a75949acd271f954`.
Baseline: M72 merge `2a802b591a023b11b3c50afc90a72e74c6f5fb3f`.

The candidate walks the existing index array directly, filtering by table ID,
instead of collecting positions into a fresh vector for each row. Inspection of
`mutate_index` and `rewrite_index_cell` confirms they update roots and catalog
cells without changing array membership, ordering, table IDs, or ordinals.
The original visitation, old/new key checks, delete-before-insert order and error
propagation are retained. This affects inserts, updates and individual deletes;
the focused performance evidence here is for updates only. No storage format,
WAL encoding, synchronization, or recovery change is proposed.

Validation on the preserved experiment: formatting, strict all-target Clippy,
locked all-target build, and locked tests passed: **663 passed, 0 failed,
70 ignored**, including the doctest. Five release passes each cover six update
shapes, three input sizes, five alternating-order pairs: 900 timed statements.
Each pair checks full database byte equality, statement counts, independent row
values and IDs, next row ID, reopened index postings, page checksums and empty
post-commit WAL. No-op updates leave the file unchanged. Fixtures include two
user indexes and an unrelated table index. The benchmark restores the original
collected-position path through a test-only thread-local guard.

Normal durable wall medians, candidate / original in milliseconds:

| Input rows | Workload | Pass 1 | Pass 2 |
| ---: | --- | ---: | ---: |
| 1000 | update-index | 11.919 / 11.843 | 13.239 / 12.830 |
| 1000 | update-scan | 12.670 / 13.110 | 14.153 / 14.158 |
| 1000 | update-grow | 14.982 / 13.749 | 15.371 / 16.617 |
| 1000 | update-shrink | 13.235 / 12.533 | 11.763 / 11.882 |
| 1000 | update-noop | 0.296 / 0.301 | 0.285 / 0.295 |
| 1000 | update-key | 14.376 / 14.296 | 15.653 / 14.318 |
| 10000 | update-index | 12.846 / 13.097 | 12.394 / 12.053 |
| 10000 | update-scan | 21.148 / 21.432 | 22.249 / 21.486 |
| 10000 | update-grow | 16.793 / 17.368 | 17.035 / 17.430 |
| 10000 | update-shrink | 13.583 / 12.706 | 12.588 / 14.492 |
| 10000 | update-noop | 0.585 / 0.579 | 0.556 / 0.535 |
| 10000 | update-key | 16.116 / 15.689 | 15.003 / 15.146 |
| 100000 | update-index | 13.479 / 13.662 | 13.849 / 14.995 |
| 100000 | update-scan | 52.955 / 52.392 | 52.628 / 53.403 |
| 100000 | update-grow | 18.060 / 18.440 | 18.808 / 19.000 |
| 100000 | update-shrink | 16.291 / 16.292 | 15.823 / 15.098 |
| 100000 | update-noop | 2.473 / 2.434 | 2.510 / 2.539 |
| 100000 | update-key | 19.226 / 18.988 | 20.136 / 20.512 |

The 100k scan update is 1.1% slower in pass 1 and 1.5% faster in pass 2.
Smaller controls are mixed, including differences on no-op operations that
bypass this work. These samples do not prove that every regression is caused
by the change, nor do they establish a reliable gain.

With phase recording enabled, 100k scan index bookkeeping falls from 1.693 to
1.121 ms (33.8%); wall medians are 65.660 / 66.291 ms. Relocation remains
6.065 / 6.417 ms and compaction 1.267 / 1.262 ms. Nested timers and per-row
clock overhead mean these are diagnostic intervals, not additive costs or
production latency estimates.

Two test-only `RUSTDB_SUSPEND_SYNC=1` diagnostic passes produce 100k scan medians
43.815 / 44.039 ms and 42.190 / 42.226 ms (0.5% and 0.1% gains). This switch
skips commit WAL/database synchronization but retains filesystem writes and
WAL-clearing synchronization. These are neither durable nor pure CPU results;
production cannot enable the switch. Other diagnostic controls remain mixed.
Five samples per arm do not establish tail, concurrent or cold-cache behavior.
Raw samples and ranges are retained with the milestone evidence.

Reproduce on the preserved experiment branch:

```sh
cargo test --locked --lib milestone73_updates_match_collected_positions
cargo test --release --locked --lib executor::tests::profile_milestone73 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone73 -- --ignored --nocapture --exact
# Diagnostic only; not durable:
RUSTDB_SUSPEND_SYNC=1 cargo test --release --locked --lib executor::tests::profile_milestone73 -- --ignored --nocapture --exact
```

Next: profile relocation's page search, payload movement, and link maintenance
separately before selecting another optimization. Preserve stored-record
validation and page/WAL formats. Do not revive rejected storage experiments
or generalize the bookkeeping interval reduction into a production speedup.
## Milestone 74 — avoid empty-page scans after same-page growth

Starting from M73 merge `9be0913d632e66d4925c2b039cc253cba02d0eda`,
profile relocation before choosing an optimization. The M73 direct index traversal
experiment remains unmerged. No rejected experiment is restored.

Two initial survey passes compared recording on/off for six update shapes at
1k/10k/100k inputs, five alternating pairs each. In the first recorded 100k
scan update, relocation took 7.031 ms: deletion 0.193 ms, placement 1.836 ms,
link repair 1.257 ms, and the empty-page check 2.819 ms. There were 4,545 growth
rewrites, of which 4,489 returned to the identical page/slot and 56 changed
location. The original function scans table links before deciding whether to
free the old page, even after a replacement has been installed on that page.

The change skips `maybe_free_heap` only when the replacement page equals the
old page. The installed `snapshot.tables[name].links[index]` then proves
`still_used` is true: the original function would return without mutation or
error. Cross-page moves retain the full scan and free-page behavior. Every
record read/validation, delete/reinsert, neighbor patch, catalog patch, index
update, WAL operation and sync remains in its original order. No page or WAL
format changes. Test-only `ForceRelocationFreeScan` restores the original call.
New timers separate deletion, placement, link repair and empty-page checking;
all added measurement code and fields are excluded from production builds.

Validation: formatting, strict all-target Clippy, locked all-target build and
locked tests pass (664 passed, zero failed, 70 ignored, including the doctest).
The focused recovery test compares exact database and WAL bytes, error strings,
and reopened data/indexes for original/candidate paths before log sync, after
log sync, and during checkpoint; it asserts same-slot growth actually occurs.
These are injected failures, not physical power-loss tests. Existing relocation,
rollback and recovery suites also pass.

Three comparison passes use fresh database copies, alternating arm order, five
pairs for each of six shapes and three sizes (540 timed statements). Together
with the two initial surveys this is 900 timed statements. Both arms have phase
recording disabled in the two headline passes; one separate recorded pass
explains the result. All commits are durable; no sync-suspension diagnostics
are used. Each pair checks complete database bytes, independent expected rows,
counts, row IDs, next ID, reopened index postings, checksums and empty final WAL.
No-op updates preserve the original file bytes. Fixtures have two user indexes
and an unrelated table index. Growth/shrink/key controls affect at most 1,000
rows; scan updates match half the input rows. NULL-to-integer key updates may
grow records and therefore exercise relocation too.

Durable wall medians, candidate / original in milliseconds:

| Input rows | Workload | Pass 1 | Pass 2 |
| ---: | --- | ---: | ---: |
| 1000 | update-index | 11.440 / 12.743 | 12.302 / 13.211 |
| 1000 | update-scan | 13.607 / 13.831 | 13.639 / 14.387 |
| 1000 | update-grow | 16.527 / 16.910 | 16.762 / 16.591 |
| 1000 | update-shrink | 13.108 / 11.616 | 12.953 / 14.099 |
| 1000 | update-noop | 0.280 / 0.274 | 0.297 / 0.301 |
| 1000 | update-key | 14.297 / 14.751 | 13.339 / 14.176 |
| 10000 | update-index | 12.268 / 12.114 | 12.427 / 12.242 |
| 10000 | update-scan | 18.028 / 21.426 | 18.120 / 21.249 |
| 10000 | update-grow | 17.026 / 17.896 | 16.617 / 16.326 |
| 10000 | update-shrink | 13.674 / 12.637 | 12.591 / 12.478 |
| 10000 | update-noop | 0.557 / 0.570 | 0.581 / 0.572 |
| 10000 | update-key | 16.391 / 16.323 | 16.858 / 16.470 |
| 100000 | update-index | 13.661 / 14.812 | 14.357 / 13.952 |
| 100000 | update-scan | 51.583 / 54.712 | 51.560 / 54.808 |
| 100000 | update-grow | 18.671 / 18.363 | 18.007 / 18.174 |
| 100000 | update-shrink | 16.179 / 15.715 | 16.471 / 15.565 |
| 100000 | update-noop | 2.400 / 2.454 | 2.428 / 2.316 |
| 100000 | update-key | 19.600 / 19.332 | 20.021 / 20.282 |

The 100k scan improves 5.7–5.9%; the 10k scan improves 14.7–15.9%.
The gain depends on same-page growth and how far the old occupancy scan walks,
not merely the input row count. Other controls are mixed, including regressions:
100k shrink is 3.0–5.8% slower and key updates vary from 1.4% slower to 1.3%
faster. Shrink and no-op bypass this change, illustrating run variability but
not proving the cause of every difference. There is no universal speedup claim.

In the recorded 100k scan, the empty-page interval falls from 3.458 to 0.158 ms;
relocation falls from 7.643 to 4.332 ms. Placement is 1.828 / 1.822 ms and link
repair 1.265 / 1.264 ms (candidate / original). Location counts remain 4,489
identical and 56 changed. Each arm writes 6,309,996 WAL bytes in 1,539 frames.
The timers are nested and add per-row clock overhead; their medians must not
be summed or interpreted as production latency. Recorded wall is 66.529 /
68.072 ms. All raw samples and ranges are archived. Five samples per arm do
not establish tail, concurrent, or cold-cache performance.

```sh
cargo test --locked --lib milestone74_updates_match_full_free_scan
cargo test --locked --lib milestone74_free_scan_preserves_wal_and_recovery
cargo test --release --locked --lib executor::tests::profile_milestone74 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone74 -- --ignored --nocapture --exact
```

The direct occupied-page proof, byte/recovery equivalence and repeatable durable
scan-update improvement justify this narrow change. Next: investigate placement
and link-repair work with the new measurements, retaining all stored-record
validation and measuring cross-page growth separately from same-page growth.
## Milestone 75 — insertion-local slot scan reuse (not adopted)

Decision: retain the M74 production implementation. The experiment is preserved
on `feat/milestone-75`, commit `85a2002222b3a5b646b0145ebf802f3613c16b62`.
This milestone merges only the findings. Baseline is M74 merge
`94003e41c273e88a3e49f5b88ea8df7ff3b211f7`.

M74's recorded large-update placement cost was about 1.8 ms and link repair
about 1.3 ms. Inspection found that insertion finds the lowest free slot in
both capacity checks and again when choosing the destination slot. The candidate
reuses the first result within the call and refreshes it after compaction.
It retains payload limits, capacity arithmetic, compaction, error ordering and
all page writes. The original insertion body is retained behind a test-only
reference switch. This is local reuse inside insertion, not a persistent cache
or any of the rejected validation/borrowed-record experiments.

Local validation of the preserved experiment passed formatting, strict Clippy,
all-target locked build and **667 tests, zero failures, 71 ignored**, including
the doctest. A page-level differential test covers 64 fragmented layouts,
six normal/corrupt variants and six payload lengths (2,304 cases), comparing
return values and complete post-operation page bytes. Payloads include zero,
maximum and oversized lengths; corruption covers upper/lower bounds, excessive
slot count and invalid entries. Separate tests compare original/candidate WAL
and database bytes, errors, reopened rows and indexes before log sync, after
log sync and during checkpoint. These injected failures are not power-loss tests.

Three release passes cover six update shapes at 1k/10k/100k inputs, five
alternating-order pairs per shape/size: 540 timed statements. Fresh copies,
independent expected data/counts, row IDs/next ID, full database bytes, reopened
indexes, checksums and empty final WAL are checked. Both headline passes disable
phase recording for both arms; the third records phases. All commits retain
normal synchronization. No-op updates preserve the input file.

Durable wall medians, candidate / original in milliseconds:

| Input rows | Workload | Pass 1 | Pass 2 |
| ---: | --- | ---: | ---: |
| 1000 | update-index | 11.430 / 11.397 | 13.738 / 13.079 |
| 1000 | update-scan | 11.546 / 13.046 | 13.208 / 12.902 |
| 1000 | update-grow | 16.058 / 14.452 | 16.923 / 16.660 |
| 1000 | update-shrink | 11.113 / 10.780 | 14.137 / 13.055 |
| 1000 | update-noop | 0.325 / 0.323 | 0.264 / 0.309 |
| 1000 | update-key | 13.308 / 13.374 | 15.160 / 17.018 |
| 10000 | update-index | 11.902 / 11.217 | 12.388 / 14.099 |
| 10000 | update-scan | 17.930 / 17.851 | 20.565 / 19.250 |
| 10000 | update-grow | 16.407 / 15.950 | 18.281 / 18.781 |
| 10000 | update-shrink | 11.997 / 12.601 | 12.908 / 13.522 |
| 10000 | update-noop | 0.568 / 0.586 | 0.569 / 0.572 |
| 10000 | update-key | 15.501 / 14.556 | 16.956 / 17.062 |
| 100000 | update-index | 13.025 / 13.565 | 13.586 / 14.270 |
| 100000 | update-scan | 53.272 / 54.195 | 65.444 / 58.822 |
| 100000 | update-grow | 17.903 / 19.002 | 18.480 / 18.219 |
| 100000 | update-shrink | 15.325 / 15.188 | 15.509 / 14.362 |
| 100000 | update-noop | 2.695 / 2.673 | 2.450 / 2.417 |
| 100000 | update-key | 20.573 / 21.873 | 18.652 / 19.077 |

The 100k scan update improves 1.7% in pass 1 but regresses 11.3% in pass 2.
The 10k scan regresses 0.4% and 6.8%. Other controls are mixed, with sizable
variation even for no-op/shrink operations that bypass relocation. This does
not prove that every regression comes from slot reuse, but it does not support
shipping a performance optimization either. No speedup is claimed.

In the recorded 100k scan, placement is 1.695 / 1.780 ms and link repair is
1.216 / 1.223 ms (candidate / original). Relocation is 4.043 / 4.132 ms;
recorded wall is 68.206 / 69.201 ms. Both arms have 4,489 identical-location
and 56 changed-location growth rewrites. The approximately 0.086 ms placement
reduction is too small to resolve the inconsistent durable results. Timers
are nested and add overhead; do not sum medians or interpret recorded wall
as production latency. All raw samples/ranges are archived. Five pairs per
workload do not establish tail, cold-cache or concurrent performance.

Reproduce on the preserved experiment branch:

```sh
cargo test --locked --lib insertion_scan_reuse_matches_original_pages_and_errors
cargo test --locked --lib milestone75_updates_match_repeated_slot_scan
cargo test --locked --lib milestone75_slot_scan_preserves_wal_and_recovery
cargo test --release --locked --lib executor::tests::profile_milestone75 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone75 -- --ignored --nocapture --exact
```

Production code, storage formats and recovery remain M74. Next: broaden the
profile to insert-heavy and cross-page growth workloads before spending more
work on the small same-page placement interval. Do not adopt this experiment
without new end-to-end evidence; preserve all validation checks.
## Milestone 76 — insert batches and cross-page growth survey

Baseline: M75 merge `b9a89be65fdc9c7b01f1fe1c9279601351119879` (production
behavior remains M74). This milestone adds reproducible workload models and a
test-only cross-page relocation counter; it does not change production placement,
page/WAL formats, synchronization, validation or recovery. M75's slot-scan
experiment remains unadopted.

The survey covers insert batches of 32 and 512 rows, each with 16-byte and
1,024-byte text values, plus growth updates to 256-byte and 1,800-byte text.
Growth updates match even IDs up to 2,000: 500 affected rows at 1k inputs and
1,000 at 10k/100k. Inserts append fresh IDs with bucket 1. Fixtures use the
existing deterministic 0x3100 model, two user indexes and an unrelated table
index. SQL construction and expected-model construction are outside timing;
SQL parsing, execution and the durable commit are inside timing.

Two sequential release passes run five alternating recording-off/on pairs for
six shapes at 1k/10k/100k: 360 timed statements in the final survey. Both arms
run identical production behavior. Each fresh database copy is warmed with
COUNT; the measured statement is executed once. Every pair checks complete
database byte equality, statement kind/count, independent row values, IDs and
next ID, reopened index postings, page checksums and an empty post-commit WAL.
Recording-disabled profiles must remain entirely zero. Normal synchronization
is enabled throughout. This is a survey, not a candidate/reference speedup test.

Formatting, strict all-target Clippy, locked all-target build and locked tests
pass: **665 passed, zero failures, 71 ignored**, including the doctest. The
new normal test runs the entire workload matrix at 128 input rows; the release
survey remains ignored by default. Existing failure/recovery tests pass; no new
physical power-loss claim is made.

Durable wall medians with recording disabled, milliseconds:

| Input rows | Workload | Pass 1 | Pass 2 |
| ---: | --- | ---: | ---: |
| 1000 | insert-32 | 11.963 | 13.974 |
| 1000 | insert-512 | 17.251 | 15.933 |
| 1000 | insert-wide-32 | 14.011 | 13.883 |
| 1000 | insert-wide-512 | 18.111 | 18.675 |
| 1000 | update-grow-1800 | 16.757 | 18.357 |
| 1000 | update-grow-256 | 17.451 | 17.115 |
| 10000 | insert-32 | 13.636 | 13.783 |
| 10000 | insert-512 | 15.946 | 16.154 |
| 10000 | insert-wide-32 | 14.083 | 14.098 |
| 10000 | insert-wide-512 | 17.625 | 17.381 |
| 10000 | update-grow-1800 | 21.564 | 21.626 |
| 10000 | update-grow-256 | 21.690 | 19.677 |
| 100000 | insert-32 | 15.710 | 14.748 |
| 100000 | insert-512 | 18.191 | 18.049 |
| 100000 | insert-wide-32 | 15.759 | 15.079 |
| 100000 | insert-wide-512 | 19.943 | 19.087 |
| 100000 | update-grow-1800 | 24.426 | 25.964 |
| 100000 | update-grow-256 | 22.713 | 22.324 |

Recorded pass-2 diagnostics at 100k input rows (milliseconds except counts):

| Workload | Parse | Apply | Placement | Link repair | Cross-page moves | WAL frames | WAL bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| insert-32 | 0.062 | 0.348 | 0.000 | 0.000 | 0 | 10 | 41096 |
| insert-512 | 0.757 | 2.346 | 0.000 | 0.000 | 0 | 27 | 110796 |
| insert-wide-32 | 0.117 | 0.368 | 0.000 | 0.000 | 0 | 20 | 82096 |
| insert-wide-512 | 1.618 | 2.807 | 0.000 | 0.000 | 0 | 189 | 774996 |
| update-grow-1800 | 0.019 | 3.748 | 0.826 | 0.286 | 970 | 1002 | 4108296 |
| update-grow-256 | 0.015 | 3.392 | 0.808 | 0.262 | 820 | 852 | 3493296 |

The growth cases each report 1,000 changed-location rewrites at 100k inputs,
but only 820 (256-byte) and 970 (1,800-byte) moves cross page boundaries.
The rest change slots on their original page. The new counter avoids treating
all changed locations as cross-page moves. Both passes have the same counts.
Placement takes about 0.81–0.83 ms and link repair 0.26–0.29 ms in these cases;
optimizing only these intervals has limited potential on roughly 22–26 ms
durable statements. Insert application ranges from about 0.35 ms for 32 rows
to 2.35–2.81 ms for 512 rows. Durable WAL/database sync and WAL clearing remain
substantial costs. Timers are nested and medians are not additive; recorded
wall differs from unrecorded wall, sometimes in either direction due to noise.
Do not interpret recording overhead as an optimization result.

Code inspection gives a stronger next hypothesis: when reinsertion into the
source page fails, `rewrite_row` allocates a fresh heap page for that row. It
does not attempt reuse of pages allocated for earlier relocations in the same
statement. The 256-byte case therefore writes 3,493,296 WAL bytes in 852 frames
for 1,000 updates, while the 1,800-byte case writes 4,108,296 bytes in 1,002
frames. This is evidence of a placement opportunity, not proof that an alternate
policy is faster or correct. Packing relocated rows could reduce newly allocated
pages and full-page WAL volume, but would intentionally change database bytes.

Next: prototype statement-local reuse of relocation destination pages, retaining
record/link validation and error/commit ordering. Compare logical data, indexes,
free-page accounting, failure rollback and redo recovery against the current
path; measure allocation, WAL volume and durable latency across same-page,
cross-page, small and no-op controls. Require evidence before adopting a new
placement policy. No prior rejected experiment is revived by this survey.

```sh
cargo test --locked --lib milestone76_write_survey_matches_independent_models
cargo test --release --locked --lib executor::tests::profile_milestone76 -- --ignored --nocapture --exact
```

All final raw logs, samples and ranges are archived. Five samples per arm do
not establish cold-cache, tail or concurrent-workload performance. This milestone
ends with a measured next hypothesis rather than a production speedup claim.
## Milestone 77 — reuse the current relocation destination

Baseline: M76 merge `6891d927e58b1e0ba9b977083cfcedc9f1ad835d`.
M76 showed that growth updates allocate many nearly empty heap pages. When
reinsertion into the source page fails, this change first tries the most recent
relocation destination allocated by the current editor for the same table.
A full destination falls back to the existing allocation path. The hint is one
(table ID, page ID) pair, is cleared when that page is freed, and does not survive
the editor. It cannot target another table or the just-failed source page.

This intentionally changes physical placement, database file bytes and WAL
volume. It does not change page/WAL formats or introduce a persistent free-space
map. Original record decoding and validation, source-page insertion, neighbor
patches, catalog/index maintenance, sealing, WAL commit and recovery remain.
Destination pages were allocated and dirtied by this editor; failed insertion
may compact them, and they remain in the dirty set. On failure the existing
precommit undo/recovery mechanism applies. No old rejected experiment is restored.

Validation: formatting, strict all-target Clippy, locked all-target build and
locked tests pass: **667 passed, zero failures, 72 ignored**, including doctest.
New recovery coverage uses indexed growth at both 256 and 1,800 bytes, comparing
candidate/reference across BeforeLogSync, CommitSyncFailed, AfterLogSync,
DuringCheckpoint(1), AfterDbSync and BeforeLogClear. Before-log failure preserves
original memory rows and database bytes; reopen verifies the expected old or new
rows, IDs, next ID, indexes, checksums and cleared WAL. Each case then deletes
all rows and reinserts, verifying restart and reuse without file extension.
These injected failures are not a physical power-loss test.

Three release passes compare fresh copies of six M76 workloads at 1k/10k/100k
inputs, five alternating pairs each: 540 timed statements. Two headline passes
have recording disabled for both arms; one diagnostic pass records phases.
`ForceFreshRelocationPage` restores allocation for each source-page failure.
Both paths are checked independently against expected data, counts, IDs, next ID,
reopened indexes, checksums and empty final WAL. Result objects match, but file
byte equality is deliberately not required because packing is the change under
test. Growth affects even IDs up to 2,000; inserts are unchanged-path controls.
All measurements retain normal durable sync behavior.

Durable wall medians, reused destination / fresh destination in milliseconds:

| Input rows | Workload | Pass 1 | Pass 2 |
| ---: | --- | ---: | ---: |
| 1000 | insert-32 | 11.646 / 12.876 | 12.597 / 12.557 |
| 1000 | insert-512 | 14.907 / 15.194 | 13.781 / 13.637 |
| 1000 | insert-wide-32 | 12.028 / 12.209 | 13.584 / 13.036 |
| 1000 | insert-wide-512 | 15.947 / 16.109 | 17.725 / 17.212 |
| 1000 | update-grow-1800 | 15.580 / 16.088 | 15.067 / 15.914 |
| 1000 | update-grow-256 | 12.262 / 17.147 | 12.862 / 17.216 |
| 10000 | insert-32 | 12.150 / 12.467 | 11.877 / 10.738 |
| 10000 | insert-512 | 14.800 / 13.876 | 14.779 / 14.772 |
| 10000 | insert-wide-32 | 13.224 / 12.733 | 12.903 / 12.182 |
| 10000 | insert-wide-512 | 16.864 / 17.140 | 16.600 / 16.689 |
| 10000 | update-grow-1800 | 18.653 / 20.721 | 16.713 / 20.296 |
| 10000 | update-grow-256 | 13.429 / 19.236 | 14.147 / 19.006 |
| 100000 | insert-32 | 14.103 / 12.773 | 12.914 / 13.956 |
| 100000 | insert-512 | 16.892 / 17.481 | 16.388 / 16.806 |
| 100000 | insert-wide-32 | 14.215 / 14.582 | 14.503 / 13.507 |
| 100000 | insert-wide-512 | 18.688 / 19.129 | 17.994 / 19.080 |
| 100000 | update-grow-1800 | 19.878 / 22.605 | 19.324 / 22.065 |
| 100000 | update-grow-256 | 16.290 / 21.918 | 16.396 / 21.566 |

At 100k inputs, 256-byte growth improves 25.7% and 24.0%; 1,800-byte growth
improves 12.1% and 12.4%. Insert controls remain mixed, including a 10.4%
regression for insert-32 in pass 1 and a 7.5% gain in pass 2. This is not a
universal speedup claim. Five samples per arm do not establish tail, cold-cache
or concurrent performance. All sample ranges and raw logs are archived.

Recorded 100k growth write volume, candidate / original:

| Workload | WAL frames | WAL bytes |
| --- | ---: | ---: |
| 256-byte growth | 96 / 852 | 393,696 / 3,493,296 |
| 1,800-byte growth | 517 / 1,002 | 2,119,796 / 4,108,296 |

That is 88.7% and 48.4% fewer frames respectively, without weakening durability.
Insert frame/byte counts remain identical in the recorded arms. Nested diagnostic
timers include instrumentation overhead and must not be added or treated as
production latency. The repeatable durable growth gains, substantially smaller
WAL, independent logical checks and recovery/reuse coverage justify this narrow
placement-policy change despite mixed controls.

```sh
cargo test --locked --lib milestone77_write_survey_matches_independent_models
cargo test --locked --lib milestone77_relocation_recovery_and_reuse
cargo test --release --locked --lib executor::tests::profile_milestone77 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib executor::tests::profile_milestone77 -- --ignored --nocapture --exact
```

Next: stress mixed-width repeated growth/shrink cycles and multiple table
workloads before extending the one-destination policy. Re-profile after this
packing improvement; do not infer that a broader free-space search is worthwhile.
## Milestone 78 — repeated mixed-width multi-table relocation stress

Baseline: M77 merge `6e418e96daedf985a39bd6af25de1315fbee0ad9`.
This milestone adds tests and measurements; production behavior remains M77.
The one-destination reuse policy is not broadened. Page/WAL formats, validation,
commit ordering and recovery are unchanged.

The new store-level workload publishes two indexed tables together through one
editor, exercising the table-owner guard inside a publish rather than merely
alternating independent SQL statements. Each 12-step history has two rounds of
four mixed-width/key-changing updates, subset deletion and refill with fresh
monotonic row IDs. Text widths exercised include 8, 12, 32, 256, 1,024 and 1,800
bytes. About one third of rows stay at 12 bytes during update phases; duplicate
integer index keys rotate modulo seven. Delete removes IDs divisible by three;
refill restores the original row count without reusing deleted IDs.

Fixture setup explicitly migrates the low-level store before creating indexes.
Update, delete and append phases are separate: the store's row-set delete/append
paths do not also rewrite surviving row values in the same publish. An early
model combined those operations and failed its expected-data check; the final
workload follows the supported statement mutation paths. No production fix is
claimed for that test-model mismatch.

After every commit the store is closed and reopened. Tests compare independently
constructed rows, columns, row IDs and next IDs, all seven index-key postings,
stable table identities, disjoint heap-page ownership across tables, unique free
IDs, and live/free-page separation. Store open also performs its normal on-disk
validation. Physical byte equality is not required between packed/fresh layouts.

A separate recovery test grows both tables with changed index keys and injects
BeforeLogSync, CommitSyncFailed, AfterLogSync, DuringCheckpoint(1), AfterDbSync,
and BeforeLogClear, under both placement policies. Pre-log failure preserves
the original database bytes. Reopen checks the expected old/new models and
indexes, then another update commits and reopens successfully. These injected
failures are not physical power-loss tests or exhaustive random histories.

Formatting, strict all-target Clippy, locked all-target build and locked tests
pass: **669 passed, zero failures, 73 ignored**, including the doctest. The two
new normal tests cover 48-row cycles and 96-row recovery fixtures. The ignored
release survey covers 128, 512 and 2,048 rows **per table**, three alternating-order
history pairs per size. Two unrecorded passes and one recorded pass execute
648 timed publishes (216 per pass). Models, setup, migration, reopen and checks
are outside timing; each durable publish is timed. Histories retain their own
previous layout, so this measures accumulated churn rather than a fresh-copy
single statement. `ForceFreshRelocationPage` provides the original policy.

Median sum of the 12 publish durations per history, reused / fresh destination,
in milliseconds (median of three complete histories):

| Rows per table | Pass 1 | Pass 2 |
| ---: | ---: | ---: |
| 128 | 162.832 / 160.444 | 151.592 / 153.963 |
| 512 | 192.420 / 214.618 | 191.080 / 209.066 |
| 2048 | 338.458 / 463.450 | 355.655 / 462.947 |

At 2,048 rows per table, reuse improves history time by 27.0% and 23.2%; at
512 rows, 10.3% and 8.6%. The 128-row case is mixed: 1.5% slower in pass 1 and
1.5% faster in pass 2. There is no universal gain or tail-latency claim.

Recorded cumulative volume and final file size, reused / fresh:

| Rows per table | WAL frames over 12 publishes | WAL bytes | Final database bytes | Final free pages |
| ---: | ---: | ---: | ---: | ---: |
| 128 | 1108 / 2135 | 4543952 / 8754652 | 618496 / 1024000 | 2 / 29 |
| 512 | 4330 / 8674 | 17754152 / 35564552 | 2420736 / 4128768 | 9 / 122 |
| 2048 | 17134 / 34694 | 70250552 / 142246552 | 9588736 / 16461824 | 24 / 476 |

The 2,048-row histories reduce cumulative WAL frames by 50.6% and final database
size by 41.8%. Smaller free lists are consistent with fewer pages allocated;
they are not by themselves a leak check. Ownership/free-list checks and reopened
logical results provide the accompanying correctness evidence. All raw statement
samples, complete-history totals, and min/max ranges are archived. Recorded
wall time includes instrumentation overhead and is not a production latency
estimate. Three histories per arm do not establish concurrent, cold-cache,
long-duration or tail behavior.

```sh
cargo test --locked --lib milestone78_
cargo test --release --locked --lib storage::store::tests::profile_milestone78 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib storage::store::tests::profile_milestone78 -- --ignored --nocapture --exact
```

No supported-path correctness failure was found. Keep M77's bounded destination
hint. Next: profile index maintenance during these key-changing growth histories
before selecting another optimization; do not extend destination search merely
because the current policy passes this stress matrix.
## Milestone 79 — index mutation breakdown during growth histories

Baseline: M78 merge `06bafbbd1249f7d9b8aa7dbee8aaaea5dd858418`.
This milestone adds test-only insertion/deletion/catalog timers and mutation
counters, plus stable-key controls for the M78 histories. Production behavior,
page/WAL formats, validation and recovery remain unchanged. No rejected
experiment is restored.

Both controls use the production M77 destination-reuse policy. One history
rotates indexed integer keys as in M78; the other preserves each surviving row's
prior key while applying the same text-width, deletion and refill model. Newly
appended rows receive the same initial keys in both. These are intentionally
different workloads, not two implementations of the same request: their time
difference identifies work associated with key changes, not a shippable speedup.
Both publish two indexed tables in one editor and reopen after every commit,
checking independent expected rows, columns, IDs, next IDs, all index postings,
stable table identities, separate heap ownership and live/free-page separation.

The new timers wrap single-entry `btree::insert`, `btree::delete`, and root-catalog
cell rewriting inside the editor. They do not claim to measure every bulk-delete
path. Analysis below isolates the eight update phases (cycles 0–3 and 6–9);
the four delete/refill phases are included only in whole-history wall totals.
Stable-key recorded update phases assert zero insert/delete calls. Profiling-off
runs assert the entire profile remains zero. Timers and counters are compiled
only for tests, with no production clock sampling introduced.

Formatting, strict all-target Clippy, locked all-target build and locked tests
pass: **670 passed, zero failures, 74 ignored**, including the doctest. The new
normal test exercises both models at 48 rows per table. Two unrecorded release
passes and one recorded pass use 128, 512 and 2,048 rows per table, three
alternating-order pairs of 12-step histories per size: 648 timed publishes.
Setup, migration, model preparation, reopen and verification are outside timing.
All publishes retain normal durable synchronization.

Median sum of 12 publish durations, changing keys / stable keys, milliseconds:

| Rows per table | Pass 1 | Pass 2 |
| ---: | ---: | ---: |
| 128 | 146.589 / 148.263 | 161.880 / 158.120 |
| 512 | 208.649 / 176.622 | 211.496 / 194.920 |
| 2048 | 351.991 / 295.393 | 341.510 / 284.101 |

Recorded sums over eight update phases, changing-key history only, milliseconds
(median of three complete histories):

| Rows per table | Apply | Index maintenance | B-tree insert | B-tree delete | Catalog rewrite | Insert calls | Delete calls |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 128 | 20.948 | 7.683 | 3.392 | 3.296 | 0.000 | 1792 | 1792 |
| 512 | 43.988 | 21.988 | 10.271 | 10.313 | 0.000 | 7168 | 7168 |
| 2048 | 130.234 | 67.441 | 29.325 | 34.178 | 0.000 | 28672 | 28672 |

At 2,048 rows/table, index maintenance is 67.441 ms within 130.234 ms of apply,
about 51.8%. B-tree insert/delete account for 29.325 and 34.178 ms, with 28,672
calls each. Root-catalog rewriting and the existing whole-tree-validation timer
are zero for these update phases. That does not mean node/record validation is
absent; their existing checks remain in the mutation paths.

The stable-key update phases record 64.314 ms of apply and 1.338 ms of index
maintenance, with zero B-tree insert/delete calls. Unrecorded update-only totals
are 279.972 / 221.880 ms in pass 1 and 269.463 / 210.676 ms in pass 2 (changing /
stable). Recorded update WAL volume is 59,946,868 / 58,983,368 bytes in 14,621 /
14,386 frames. Changed keys also alter index layout and writes, so this control
difference is not an exact isolated CPU measurement or an optimization ceiling.

Timers are nested. In particular, `update_relocate` includes index maintenance
for relocated rows; its changing/stable difference must not be called a heap
placement gain. Insert/delete intervals sit inside index maintenance, which sits
inside apply; do not add them together. Per-row clocks/counters add overhead.
All samples, whole-history totals, update-only totals and ranges are archived.
Three histories per arm do not establish tail, cold-cache or concurrent behavior.

```sh
cargo test --locked --lib milestone79_stable_and_changing_key_models
cargo test --release --locked --lib storage::store::tests::profile_milestone79 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib storage::store::tests::profile_milestone79 -- --ignored --nocapture --exact
```

Next: inspect and measure leaf decoding, mutation and encoding within single-entry
B-tree insert/delete before selecting a narrow optimization. Root-catalog writes,
whole-tree validation and the rejected per-row index-list experiment are not
supported as priorities by this workload. Preserve every validation and error
check; do not infer that batching or broader caching is safe from timing alone.
This milestone ships measurement coverage, not a production speedup.
## Milestone 80 — insertion leaf capacity and codec investigation (not adopted)

Decision: keep the M79 production baseline. The tested implementation, reference
switch, codec timers and differential tests are preserved on `feat/milestone-80`,
commit `ed717f5f6daaa1e19c746458c631bce727024f9e`. This milestone merges only
the findings. Baseline: `d8345557a67f4a45efe9b34bf95aecc76d458d65`.

Code inspection found that insertion decoded a leaf into a vector with capacity
equal to its current entry count, then inserted another entry. The candidate
reserved one additional entry only for that insertion target. Ordinary reads,
deletions and neighboring-leaf updates retained exact-count capacity. Count,
type, reserved-byte and other validation stayed in the same decoder; no page
or WAL layout changed. A test-only guard restored exact capacity. This did not
revive retained validation leaves, borrowed heap-record bytes, or persistent
node caching from rejected experiments.

Local validation of the experiment passed formatting, strict all-target Clippy,
locked all-target build and **672 tests, zero failures, 75 ignored**, including
the doctest. A differential tree test inserts 1,024 entries under both production
and small split/merge limits, checking every page byte, root, allocator state and
free list after each insertion. It compares duplicate errors, deletes every
third entry, then compares final pages/free lists and validates both trees.
For each leaf occupancy 1–254, it proves one appended entry does not move the
candidate vector allocation and compares errors for three malformed counts.
Existing store/index/recovery tests also pass.

Three release passes use M78's two-table, 12-step mixed-width/key-changing
histories at 128/512/2,048 rows per table, three alternating pairs each: 648 timed
publishes. Both arms retain M77 relocation reuse; only insertion vector capacity
differs. Every commit is followed by reopened model, index, table identity,
ownership and free-list checks. Two headline passes disable profiling; one pass
records leaf/internal decoding and encoding plus mutation intervals. Normal
sync behavior is retained. Setup and reopened checks are outside timing.

Median sum of 12 publish durations, spare capacity / exact capacity, milliseconds:

| Rows per table | Pass 1 | Pass 2 |
| ---: | ---: | ---: |
| 128 | 140.312 / 142.158 | 157.552 / 159.156 |
| 512 | 188.064 / 183.742 | 214.290 / 191.418 |
| 2048 | 363.470 / 374.320 | 527.539 / 482.628 |

The largest history improves 2.9% in pass 1 but regresses 9.3% in pass 2.
The 512-row history regresses 2.4% and 11.9%; the 128-row case improves about
1%. Pass 2 has particularly wide largest-history ranges: candidate 389.918–
576.623 ms and reference 349.026–640.349 ms. These results neither isolate the
cause of every difference nor establish a reliable durable gain. Avoiding a
reallocation alone is insufficient reason to ship this candidate.

Recorded sums over the eight update phases at 2,048 rows/table, milliseconds:

| Interval | Spare capacity | Exact capacity |
| --- | ---: | ---: |
| Leaf decode | 19.323 | 18.765 |
| Leaf encode | 7.807 | 7.560 |
| Internal decode | 3.554 | 3.426 |
| Internal encode | 4.140 | 4.015 |
| B-tree insert | 36.320 | 36.281 |
| B-tree delete | 44.527 | 44.223 |

The insertion interval is essentially unchanged. Leaf decoding is the larger
codec interval, but this measurement combines its checks, allocation and entry
reads and does not identify a safe optimization by itself. Codec timers cover
calls during the publish, not an exclusive breakdown of one mutation path.
Intervals are nested; do not sum them. Extra clocks add overhead, so these
recorded values should not be directly compared to M79's less-instrumented
mutation intervals or treated as production latency.

Both recorded 2,048-row histories write 70,250,552 WAL bytes in 17,134 frames,
finish at 9,588,736 database bytes and retain 24 free pages. Smaller sizes also
match volume/size counts. Physical equivalence is supported by the dedicated
B-tree page comparison; separately created history fixtures have different
nonces and are not compared as full file byte strings. Three histories per arm
do not establish cold-cache, concurrent or tail performance. All raw samples,
history totals and ranges are archived.

Reproduce on the preserved experiment branch:

```sh
cargo test --locked --lib insertion_spare_preserves_pages_and_errors
cargo test --locked --lib milestone80_insertion_capacity_histories
cargo test --release --locked --lib storage::store::tests::profile_milestone80 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib storage::store::tests::profile_milestone80 -- --ignored --nocapture --exact
```

Next: distinguish node-access and repeated leaf-decode costs by call site before
choosing another change. Preserve all validation/error behavior and do not infer
that a persistent decoded-node cache is safe from aggregate timings. Production
code and formats remain M79; no speedup is claimed for M80.

## Milestone 81 — read only the first posting for subtree minima

Baseline `16a3ba10bfec0ccf7dda0be4762274f963bfbe1a`. When insert/delete
maintenance asks for a subtree minimum, the existing leftmost descent and
terminal page read still run in order. The shared leaf header check validates
page type, slots, nonzero bounded count and reserved bytes. The minimum now
reads the first fixed-width pair directly. The old loop only materialized the
remaining pairs and sibling fields. It performed no additional validation.
Full decoding elsewhere, page/WAL formats and recovery ordering are unchanged.

The recorded 2,048-row histories made 60,984 terminal minimum reads per
median history in both arms. Full leaf decodes fell from 136,988 to 76,004.
The minimum interval, including descent and node access, fell from 18.475 to
10.898 ms. These test-only counters attribute work to subtree minima. They
do not count unique pages or isolate disk I/O. Insert and delete intervals
include this work and must not be added to it. Both arms recorded 17,134 WAL
frames and 70,250,552 bytes. Per-call recording adds overhead.

The M78 two-table histories use M77 placement in both arms. A test switch
restores full terminal leaf decoding. Each pass alternates five pairs of
12-publish histories, retaining normal sync and checking both tables, indexes,
IDs, heap ownership and free lists after every reopen. Setup and reopened
checks are outside timing. Median sums of 12 durable publishes in ms follow,
direct / full decode, with recording disabled.

| Rows per table | Pass 1 | Pass 2 |
| ---: | ---: | ---: |
| 128 | 170.71 / 171.86 | 157.54 / 161.96 |
| 512 | 198.07 / 203.88 | 201.67 / 200.24 |
| 2,048 | 335.43 / 341.65 | 342.47 / 342.06 |
| 4,096 | 553.57 / 586.59 | 560.00 / 584.57 |

The first three sizes had two unrecorded passes and one recorded pass.
The 4,096-row extension had two unrecorded passes. The 1,320 completed
timed publishes exclude an initial 8,192-row attempt that exceeded the
existing per-commit page limit. The larger completed case improved 5.6%
and 4.2%. Smaller results are mixed, including a 0.7% regression at 512
in pass 2. Five histories per arm do not establish tail or concurrent gains.

The differential test compares all 254 valid occupancies and malformed
headers with the original lookup. Identical seeded copies also compare
database and WAL bytes before reopen and recovered database bytes at six
injected commit boundaries. Both paths exercise minimum reads and reopen
against independent row and index models. These are simulated failures.
Local locked tests passed 672 with 76 ignored, alongside formatting, strict
Clippy and all-target build. The final large fixture size was verified in
release mode after the full suite. The measured reduction in decoding,
larger-history gains and recovery equivalence support this change.

```sh
cargo test --locked --lib minimum_
cargo test --release --locked --lib storage::store::tests::profile_milestone81 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib storage::store::tests::profile_milestone81 -- --ignored --nocapture --exact
cargo test --release --locked --lib storage::store::tests::profile_milestone81_large -- --ignored --nocapture --exact
```

## Milestone 82 — duplicate terminal reads in subtree minimum lookups

Keep M81 (`890f129e03b49e051b651e926832dc32d4c81dba`). The experiment on
`feat/milestone-82` at `c4bfc01980ceb2573deb637815a78e48131450cc` removed one page clone per
minimum lookup but failed to improve durable time consistently.

M81 reads the terminal page during leftmost descent, then fetches it again
to extract the first posting. The editor already holds the page, so the
second fetch clones a 4 KiB image from memory. The candidate passes the
first image to a callback before the descent returns. Both arms use M81's
header validation and first-pair extraction. No page survives the call.
A multilevel trace checks one read per level and exactly one additional
terminal read in the reference. Missing-leaf errors match. The test does
not promise identical behavior for a synthetic reader that fails only on
the eliminated second read.

The existing occupancy and malformed-header tests passed. Seeded database
copies matched byte for byte before reopen, including the WAL, and after
recovery at all six injected commit boundaries. Each history also checks
reopened rows, indexes, table identity, ownership and free lists. Formatting,
strict Clippy, locked all-target build and locked tests passed on the
experiment (674 passed, zero failed, 77 ignored). The trace test was added after benchmarking.

Each pass alternates five pairs of 12 durable two-table publishes per size
using the M78 growth, shrink, deletion and refill model. The table gives
median sums of timed publishes in milliseconds, single read / M81 reread.
Setup, reopening and verification are outside timing.

| Rows per table | Pass 1 | Pass 2 |
| ---: | ---: | ---: |
| 128 | 163.91 / 173.68 | 158.70 / 164.88 |
| 512 | 193.47 / 190.73 | 208.21 / 197.65 |
| 2,048 | 356.39 / 352.97 | 360.33 / 356.05 |
| 4,096 | 590.06 / 590.13 | 596.01 / 576.40 |

The smallest histories improved, while both middle sizes were slower in
both passes. The largest was essentially flat then 3.4% slower. These
samples cannot isolate the cause of every difference or establish tail
latency. A third, instrumented pass brings the total to 1,440 publishes.
At 4,096 rows, both paths made 121,968 minimum lookups per median history.
The nested minimum interval fell from 22.464 to 14.162 ms, while full leaf
decodes remained 148,410 and WAL volume remained 140,110,452 bytes in
34,173 frames. The counter measures lookups. The trace establishes the
additional reference read per lookup. Recording adds overhead and the
interval overlaps insertion and deletion timers.

Reproduce on the preserved experiment branch. The shared diagnostic
output retains the M81 label for minimum counters.

```sh
cargo test --locked --lib minimum_
cargo test --release --locked --lib storage::store::tests::profile_milestone82 -- --ignored --nocapture --exact
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib storage::store::tests::profile_milestone82 -- --ignored --nocapture --exact
```

The merged report leaves production code, page and WAL formats, and
recovery unchanged. Future index work should separate mutation and
rebalancing costs on duplicate-heavy deletes before revisiting node reads.

## Milestone 83 — Single-entry deletion under duplicate keys

Parent processing was the largest measured stage in both tree sizes and
all three changing-key store histories. The next experiment should separate
subtree minimum lookup from parent encoding and writing, especially when
the separator stays unchanged. Preserve validation and compare against
the stable-key control before changing production code.

### Method

Run the following first command twice with recording off, then record once.

```sh
RUSTDB_PROFILE_ENABLED=0 cargo test --release --locked --lib profile_milestone83 -- --ignored --nocapture --test-threads=1
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib profile_milestone83 -- --ignored --nocapture --test-threads=1
```

For each tree size, five clones start from identical production-limit
trees with keys equal to row ID modulo seven. Delete the first 75% of
IDs individually in ascending order. Exclude cloning and final checks
against a sorted model and page ownership from timing. The ordinary
suite also runs this check with 2,048 entries and requires a leaf merge.

For each store size in rows per table, run three paired M79 histories
with changing and stable keys. Each history includes two rounds of four
updates, subset deletion and refill. Check all 12 publications against
the model after reopen. Sum only the eight updates per history below.
Stable keys require zero index mutations during these updates.

### Median wall times in milliseconds

| Workload | Recording off 1 | Off 2 | Recorded |
|---|---:|---:|---:|
| Tree 4,096 | 5.15 | 2.68 | 3.74 |
| Tree 65,536 | 67.33 | 67.89 | 88.04 |
| Store 512 changing | 148.87 | 148.04 | 154.44 |
| Store 512 stable | 134.30 | 132.95 | 141.45 |
| Store 2,048 changing | 260.37 | 287.87 | 294.25 |
| Store 2,048 stable | 209.27 | 230.40 | 225.15 |
| Store 4,096 changing | 459.58 | 440.50 | 514.53 |
| Store 4,096 stable | 334.32 | 340.97 | 371.45 |

### Recorded medians in milliseconds

Tree totals cover the deletion loop. Store totals cover index deletion
within changing-key updates. Search includes removal from the vector.
Write includes leaf encoding. Parent time covers subtree minimum lookup
through internal page write on return, excluding collapsed roots.
Rebalance includes sibling work. Timers sit inside totals and omit
some costs such as descent. Medians are independent.

| Workload | Deletes | Total | Decode | Search | Write | Rebalance | Parent |
|---|---:|---:|---:|---:|---:|---:|---:|
| Tree 4,096 | 3,072 | 3.74 | 0.50 | 0.18 | 0.39 | 0.68 | 0.89 |
| Tree 65,536 | 49,152 | 88.04 | 8.51 | 2.91 | 6.30 | 1.13 | 37.96 |
| Store 512 | 7,168 | 10.55 | 1.45 | 0.59 | 1.39 | 0.12 | 2.98 |
| Store 2,048 | 28,672 | 36.56 | 4.01 | 1.58 | 4.09 | 5.56 | 8.91 |
| Store 4,096 | 57,344 | 72.12 | 7.87 | 3.14 | 8.22 | 9.12 | 18.05 |

The larger tree saw 479 leaf borrows, 387 leaf merges and 30 internal
repair calls. The largest store update history saw 10,680 leaf borrows,
four leaf merges and zero internal repairs. Rebalancing cost depends on
the history. Recording adds substantial overhead and the smaller tree
varied considerably between passes. These results establish no speedup.
All instrumentation is test-only. Production logic, page and WAL formats
and recovery are unchanged.

## Milestone 84 — Skip unchanged parents during single-entry deletion

On a normal child return, the only possible local edit is to the
separator for a non-leftmost child. Compare the entire (key, row ID)
pair. Skip encoding and writing if it matches or the child is leftmost.
Still read and propagate the validated subtree minimum. After repair,
always write the surviving parent. Fault injection covers a skipped
write, a required duplicate-key separator write and a failed minimum
read. An unchanged parent can stay out of the dirty set, so frame counts
may differ. Page layout, WAL format and recovery rules are unchanged.

### Release results

Use the M83 commands and histories above. Compare the original unconditional
write on 81ab9b2 with the same extra test timers against the selective path.
Run five pairs with recording disabled, alternating which binary starts
(candidate first in pairs 1, 3 and 5). Values are medians of five run
medians in ms. Each run has five samples per tree size and three histories
per store variant. Store times cover the eight updates only.

| Workload | Before | After | Faster pairs |
|---|---:|---:|---:|
| Tree 4,096 | 2.49 | 2.39 | 4/5 |
| Tree 65,536 | 65.53 | 57.72 | 5/5 |
| Store 512 changing | 145.21 | 155.18 | 1/5 |
| Store 512 stable | 144.39 | 148.22 | 1/5 |
| Store 2,048 changing | 282.19 | 269.68 | 3/5 |
| Store 2,048 stable | 219.87 | 220.14 | 2/5 |
| Store 4,096 changing | 459.44 | 454.53 | 4/5 |
| Store 4,096 stable | 347.96 | 342.59 | 2/5 |

The 49,152-delete loop took 11.9% less time with non-overlapping run
medians (63.62–66.60 vs 56.33–59.24 ms). Store results are mixed.
The 512-row changing median rose 6.9%. Its stable control also slowed
in four pairs despite no update-time index mutations. A small-store
regression remains possible. The decision rests on the repeatable
large-tree benefit and avoiding redundant work.

One recorded pass per binary split parent time into minimum lookup,
encoding and node write. On the large tree these medians moved from
29.15/8.07/3.93 to 37.63/0.51/0.44 ms. Recorded loop time increased
from 100.10 to 114.83 ms. Timers add overhead and their invocation
counts differ between paths. On the 4,096-row changing store the same
stages moved from 13.57/4.60/2.58 to 13.15/1.63/0.63 ms. These are
nested diagnostics. Use the recording-disabled pairs for elapsed time.

## Milestone 85 — Validate leftmost children without allocating vectors

Leftmost descent needs only the first child ID. Share the internal header
and count checks with full decoding, then check every child ID for zero
without constructing separator or child vectors. Preserve the depth bound,
page reads, terminal reread and corruption errors. The shared walk also
serves scans. Page and WAL formats and recovery are unchanged.

The regression test compares the first child against full decoding at
every valid occupancy, corrupts each pointer individually including
off-path children, and checks malformed headers and counts.

### Release comparison

Use the M83 profiles with recording disabled. Reuse M84's two release
binaries (pre-M84 unconditional writes with extra timers, and M84) and
build M85 with the same release test command. Run all six permutations
of the three binaries once each. Each round includes five samples per
tree size and three paired histories per store size per binary. Report
medians of six run medians in ms. Store times cover eight update phases.
Changes and faster rounds compare M85 with M84 using unrounded times.

| Workload | Pre-M84 | M84 | M85 | Time change | Faster rounds |
|---|---:|---:|---:|---:|---:|
| Tree 4,096 | 2.62 | 2.48 | 2.49 | +0.3% | 3/6 |
| Tree 65,536 | 67.24 | 59.59 | 54.44 | -8.6% | 6/6 |
| Store 512 changing | 148.30 | 146.02 | 146.44 | +0.3% | 3/6 |
| Store 512 stable | 133.89 | 134.60 | 136.16 | +1.2% | 1/6 |
| Store 2,048 changing | 267.53 | 270.43 | 280.57 | +3.8% | 2/6 |
| Store 2,048 stable | 213.27 | 218.37 | 227.66 | +4.3% | 2/6 |
| Store 4,096 changing | 457.54 | 471.74 | 456.36 | -3.3% | 4/6 |
| Store 4,096 stable | 347.07 | 358.25 | 346.59 | -3.3% | 3/6 |

The 49,152-delete loop improved in every round. Run medians ranged
from 58.80–60.70 ms on M84 and 53.09–55.55 ms on M85. In one extra
recorded pass per version, the nested minimum interval fell from
30.11 to 24.31 ms. Recorded borrow, merge and internal repair medians
matched. The 4,096-entry tree showed little change.

M84's earlier 512-row changing-key slowdown did not repeat against
pre-M84. Store results remain mixed. At 2,048 rows both changing and
stable keys slowed, while at 4,096 both improved. The stable control
does no index mutation during updates. These measurements cannot rule
out a store regression or establish a general store speedup. The reason
to retain the change is the consistent gain on deep-tree deletes.

## Milestone 86 — Avoid unchanged parent writes on fitting inserts

A child returning Fit leaves its parent's child list intact. Compare the
full separator (key and row ID) for non-leftmost children. Encode and write
only when it changes. Keep the validated minimum read even when a leftmost
change only propagates upward. Split handling and the page and WAL formats
are unchanged. Fault injection checks both leftmost and duplicate-key
inserts, a failed minimum read and a required split write.

### Release comparison

Compare 7423b42 plus the insertion benchmark against M86. Run four pairs,
alternating the first binary starting with M86. Run once more per version
with recording enabled for the store diagnostics.

```sh
RUSTDB_PROFILE_ENABLED=0 cargo test --release --locked --lib profile_milestone83_store profile_milestone86_insert -- --ignored --nocapture --test-threads=1
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib profile_milestone83_store profile_milestone86_insert -- --ignored --nocapture --test-threads=1
```

Tree runs insert ascending row IDs with keys modulo seven into an empty
in-memory tree using production limits. Check sorted contents and page
ownership outside the timer. Store runs use M83's paired histories with
reopen checks after each publication. Report median of four run medians
in ms with recording off. Each run uses five builds per tree size and
three histories per store variant, summing only the eight updates per
history. Percent changes use unrounded times.

| Workload | M85 | M86 | Time change | Faster pairs |
|---|---:|---:|---:|---:|
| Tree 4,096 | 2.87 | 2.59 | -9.5% | 3/4 |
| Tree 65,536 | 76.60 | 68.12 | -11.1% | 4/4 |
| Store 512 changing | 143.66 | 142.18 | -1.0% | 2/4 |
| Store 512 stable | 129.50 | 132.76 | +2.5% | 2/4 |
| Store 2,048 changing | 307.04 | 309.02 | +0.6% | 3/4 |
| Store 2,048 stable | 249.07 | 247.03 | -0.8% | 1/4 |
| Store 4,096 changing | 547.14 | 454.39 | -17.0% | 3/4 |
| Store 4,096 stable | 414.79 | 414.04 | -0.2% | 3/4 |

Large-tree run medians ranged from 75.55–77.18 ms before and 67.19–69.61
after. Store timing varied substantially. At 4,096 rows the changing
baseline ranged from 429 to 634 ms. Avoid extrapolating that store gain.

At 2,048 rows the recorded 28,672 inserts fell from 27.95 to 24.18 ms,
delete time moved from 38.94 to 38.62 ms and relocation from 54.58 to
54.07 ms. The nested index interval fell from 71.01 to 67.00 ms. Update
totals still varied widely (255–343 ms before and 264–331 after with
recording off). This does not isolate the cause of M85's store slowdown.
The repeatable tree result supports keeping the change.

Across 216 recorded publications per version, six stable-key final refills
saved two WAL frames each (8,200 bytes). At 2,048 rows frames fell from
25 to 23 and at 4,096 from 31 to 29 in all three samples. Other frame
counts matched. File sizes, free-page counts and cross-page relocation
counts matched throughout. Unchanged parents can stay out of the dirty
set. Recovery follows the same protocol.

## Milestone 87 — Separate relocation, index maintenance and checkpoint time

The relocation timer includes index maintenance after installing the row.
A nested timer now isolates that call. All added measurements and tests
are test-only. No production code, format, durability or recovery changes.

### Reproduction

Run the M79 two-table indexed history at 2,048 rows per table with eight
pairs per pass. Alternate stable and changing key order within the pass.
Run the following in order off, on, on, off. All syncs remain enabled.

```sh
RUSTDB_PROFILE_ENABLED=0 cargo test --release --locked --lib profile_milestone87 -- --ignored --nocapture --test-threads=1
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib profile_milestone87 -- --ignored --nocapture --test-threads=1
```

Each of 64 histories reopens and checks the model, indexes, table IDs and
page ownership after 12 publications. Sum the eight updates per history,
excluding subset deletes and refills. The ordinary test runs a smaller
recorded pair, requires relocation and checks nested timing bounds.
The release tests also check that disabled counters stay zero.

### Results

Medians in ms over 16 histories per key mode per recording setting.
With recording off, changing keys took 271.33 (262.27–341.82) and stable
keys 219.44 (210.02–338.77). Use recorded times only for attribution.
Stages are nested. Compute totals per history before taking medians.

| Recorded interval | Changing | Stable |
|---|---:|---:|
| Wall | 315.00 | 236.03 |
| Apply including page sealing | 139.70 | 69.68 |
| All index maintenance within apply | 69.08 | 1.38 |
| Relocation including index work | 57.01 | 23.42 |
| Index call within relocation | 34.64 | 1.81 |
| Heap deletion, placement, links and free checks combined | 19.30 | 18.40 |
| Checkpoint stages combined | 170.11 | 165.66 |
| WAL encoding | 31.88 | 30.48 |
| WAL write | 6.00 | 6.00 |
| WAL sync | 34.79 | 32.12 |
| Database write | 31.88 | 32.17 |
| Database sync | 33.64 | 31.77 |
| WAL clear including truncate and sync | 31.89 | 32.20 |

The outer index-call timer includes instrumentation overhead around the
inner maintenance timer. Stable keys still require comparisons. Both
modes had median counts of 8,036 same-slot replacements and 9,712 moves
including 6,466 cross-page moves. Median frame counts were 14,621 and
14,386 respectively.

Sort recorded histories by wall time within each mode. For changing keys,
the fastest four vs slowest four had median walls of 298.33 vs 399.99 ms.
Apply rose from 137.15 to 185.51 and checkpoint stages from 159.78 to
213.17. Heap relocation rose from 18.47 to 24.16. Database writes rose
from 27.31 to 53.97. With stable keys, database writes rose from 26.21
to 37.35 while heap relocation moved from 18.32 to 19.21.

These groups describe variation within one build. They cannot establish
why M85 varied relative to M84. The next experiment should measure
contiguous dirty-page runs and the cost of seeking before every database
page write. Preserve checkpoint ordering, failure boundaries and syncs.

## Milestone 88 — Skip redundant seeks within checkpoint page runs

A successful full-page write advances the private database file cursor by
one page. Track the next ID only inside the checkpoint write loop. Seek
before the first page and after any gap, repeat or backward jump. Checked
addition prevents wraparound. No sorting, buffering or combining writes.
Keep the injection check before each page, the same write_all error path,
all syncs, WAL encoding and recovery's explicit seek per page.

The new test starts at a deliberately unaligned offset, interrupts before
each of eight writes and checks every database byte against an independent
image, including untouched pages. It also checks the completed image and
five seeks across the deliberately irregular sequence. The existing
partial-checkpoint replay and recovery suites pass. These are injected
failures, not physical power-loss tests.

### Release comparison

Use M87's profile_milestone87 commands on 5895aaa and this change with
syncs enabled. Run four pairs, candidate first on odd pairs. Record phases
in pairs 2 and 3 only. Each pass has eight changing and eight stable
histories of 12 publications with reopen checks. Sum eight updates per
history as in M87. All 1,536 publications passed. The 384 matched pairs
with counters enabled agreed on WAL byte counts, frame counts and
relocation counts. This compares volumes, not full file contents.

| Eight updates at 2,048 rows/table | M87 | M88 |
|---|---:|---:|
| Changing seeks | 14,621 | 16 |
| Stable seeks | 14,386 | 48 |
| Changing database write interval, recorded ms | 30.85 | 28.92 |
| Stable database write interval, recorded ms | 31.79 | 26.31 |
| Changing wall, recording off, pair 1 ms | 271.35 | 265.91 |
| Changing wall, recording off, pair 4 ms | 332.29 | 328.50 |
| Stable wall, recording off, pair 1 ms | 220.02 | 217.78 |
| Stable wall, recording off, pair 4 ms | 281.79 | 281.53 |

M87 seeks once per frame by construction. M88 counts explicit seek calls
in test builds. Counts held across all 16 recorded histories per mode.
Database write medians pool those histories and exclude the subsequent
database sync. Wall medians use eight histories per mode per pair.
Both recorded pairs favored M88 for the write interval in both modes.
Elapsed time varied substantially between passes. The repeatable benefit
is removing over 99% of seek calls here, with modest wall improvements
in these pairs. Sparse writes may have no adjacent pages to exploit.

## Milestone 89 — Batch contiguous checkpoint writes

Walk dirty pages in their supplied order, seek at each discontinuity and
submit up to 64 adjacent pages as borrowed I/O slices. This bounds each
request to 256 KiB of page data without copying payloads. Single pages use
write_all. Retry interruptions and advance by the exact byte count after
a short vectored write, including a partial page. Zero progress fails.
Batch counts describe logical requests. Actual syscall counts depend on
platform support and short writes.

Keep log encoding, sync order, error classification and recovery's explicit
page seeks. A batch is not atomic. The synced redo log still covers partial
database writes. Cap the submitted prefix before an injected interruption.
Tests cover short writes, interruption, zero progress, discontinuities and
the exact file prefix after 63, 64 and 65 pages. Indexed growth interrupted
at those counts reopens twice with row, index and ownership checks. These
are fault injections, not physical power-loss tests.

### Release comparison

Run M87's profile_milestone87 commands on the M88 release test binary
(34f0735 main) and M89. Keep syncs enabled. Alternate order across four
pairs, M89 first on odd pairs. Enable profiling for pairs 2 and 3 only.
Each pass has eight changing and eight stable histories at 2,048 rows
per table. Check all 12 publications after reopen and sum just the eight
update times for each history. All 1,536 publications passed. All 384
recorded publication pairs matched on frame counts, WAL bytes, seeks and
relocation counts. This checks WAL volume, not bytewise log identity.

| Eight updates | M88 | M89 |
|---|---:|---:|
| Changing logical writes | 14,621 | 232 |
| Stable logical writes | 14,386 | 252 |
| Changing seeks | 16 | 16 |
| Stable seeks | 48 | 48 |
| Changing database write interval, recorded ms | 22.84 | 6.39 |
| Stable database write interval, recorded ms | 23.41 | 5.25 |
| Changing wall, profiling off, pair 1 ms | 270.33 | 232.60 |
| Changing wall, profiling off, pair 4 ms | 320.21 | 305.15 |
| Stable wall, profiling off, pair 1 ms | 210.52 | 189.23 |
| Stable wall, profiling off, pair 4 ms | 278.21 | 258.44 |

M88 issues one logical write per frame. Recorded rows are medians over
16 histories per mode. Database write time excludes database sync and
fell by 72% and 78% respectively. Each wall row is a median of eight
histories. Both profiling-off pairs favored batching. Total times varied
substantially and the first recorded pair was slower overall despite
faster writes. Sparse workloads without adjacent pages cannot batch.

## Milestone 90 — Reserve the final redo-log buffer size

Compute the required header, frame and optional trailer space before
serializing. Initialize only the header. Keep the finished-buffer CRC,
frame order, trailer, syncs, checkpoints and recovery unchanged. A new
test constructs both log layouts independently with the bitwise CRC and
checks every byte at 0, 1, 2, 63, 64, 65 and 257 frames.

### Encoder

Compare M89 (6c6fbea plus the same test instrumentation) and M90. Run
four passes per version, alternating which starts first. The first two
individual runs were separated by the candidate build and tests.

```sh
cargo test --release --locked --lib profile_milestone90 -- --ignored --nocapture --test-threads=1
```

Each pass records nine samples per size. Divide elapsed time by 1,024,
32, 2 and 2 encodes respectively. Include buffer destruction and exclude
fixture construction and bitwise-reference checks. Medians below pool
36 samples per size per version. Capacity is reported by Vec, not RSS.

| Frames | M89 capacity B | M90 capacity B | M89 µs | M90 µs |
|---:|---:|---:|---:|---:|
| 1 | 8,328 | 4,196 | 1.81 | 1.97 |
| 64 | 266,496 | 262,496 | 108.41 | 114.39 |
| 2,048 | 8,527,872 | 8,396,896 | 3,902.61 | 3,429.72 |
| 2,968 | 17,055,744 | 12,168,896 | 5,775.92 | 4,956.16 |

Both large sizes improved in all four pass medians. At 2,968 frames,
the median interval outside CRC fell from 927 to 267 µs. This includes
allocation, copying and other overhead. The two smallest pooled medians
rose, although their non-CRC intervals improved and total time varied
between passes. The change targets large logs.

### Durable updates

Repeat M89's four pairs of profile_milestone87 with M90 first in pairs
1 and 3. Enable recording in pairs 2 and 3 only. Each run includes eight
paired histories at 2,048 rows per table. Reopen all 12 publications
per history. Sum the eight updates for timing. All 1,536 publications
passed. Across 384 recorded pairs WAL lengths, frames, seeks, batches
and relocation counts matched.

| Recorded median over 16 histories, ms | M89 | M90 |
|---|---:|---:|
| Changing keys, WAL encoding | 29.06 | 26.17 |
| Changing keys, CRC within encoding | 23.85 | 23.55 |
| Changing keys, encoding excluding CRC | 5.24 | 2.62 |
| Stable keys, WAL encoding | 28.44 | 25.52 |
| Stable keys, CRC within encoding | 23.46 | 23.27 |
| Stable keys, encoding excluding CRC | 5.14 | 2.17 |

Subtract CRC per publication before aggregation. Both recorded pairs
improved encoding in both modes. With recording off, pooled median
wall times moved from 274.07 to 275.28 ms for changing keys and 228.40
to 229.07 ms for stable keys. No general end-to-end speedup is established.

## Milestone 91 — Accelerate IEEE CRC-32 for page seals and redo logs

Call crc32fast 1.5.6 through its safe hash API. RustDB still forbids
unsafe code. The dependency handles CPU detection, specialized intrinsics
and portable fallback. The checksum stays CRC-32/ISO-HDLC. The previous
M42 note incorrectly grouped ARM's IEEE CRC32 instructions with CRC32C.
CRC32C uses a different polynomial and cannot replace this checksum.

Keep slicing-by-8, the byte table and the bit loop in tests. Compare the
active implementation against slicing-by-8 at 32 offsets and 272 lengths
per offset. Existing tests check published answers, exact sealed pages,
committed and uncommitted log bytes, damaged logs and interrupted recovery.
The checksum still covers the completed frame buffer. Page and log layouts,
sync order and recovery protocol are unchanged.

### Release measurements on aarch64-apple-darwin

Run the following single-threaded with the M90 and M91 release builds.
The first command includes both implementations on M91.

```sh
cargo test --release --locked --lib profile_crc32_implementations -- --ignored --nocapture --test-threads=1
cargo test --release --locked --lib profile_milestone90 -- --ignored --nocapture --test-threads=1
RUSTDB_PROFILE_ENABLED=0 cargo test --release --locked --lib profile_milestone87 -- --ignored --nocapture --test-threads=1
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib profile_milestone87 -- --ignored --nocapture --test-threads=1
```

Warm checksum medians across five timed loops on the same buffers fell
from 1,574 to 38 ns for 4 KiB and 4.869 to 0.129 ms for 12 MiB. The
checksums matched (0x7f87da95 and 0x6e86b9af respectively). These are
hot-buffer measurements. CPU and memory behavior affect throughput.

| Committed WAL frames | M90 encoding µs | M91 encoding µs |
|---|---:|---:|
| 1 | 1.69 | 0.14 |
| 64 | 107.68 | 8.48 |
| 2,048 | 3,426.07 | 260.09 |
| 2,968 | 4,971.29 | 377.22 |

Each size pools 36 samples over four passes per binary using M90's
repetition counts. Compare against M90 merge fb73c90. For the M87
histories alternate which binary starts each pair, M91 first on odd
pairs. Keep syncs enabled throughout. Check all 12 publications per
history after reopen. Sum the eight update intervals per history.
The 384 paired recorded publications matched on frame counts, WAL
lengths, seeks, batches and relocation counts. All 1,536 publications
passed their model checks.

| Eight updates at 2,048 rows per table, ms | M90 | M91 |
|---|---:|---:|
| Changing keys, wall, pair 1 | 234.49 | 195.78 |
| Changing keys, wall, pair 4 | 319.02 | 288.22 |
| Stable keys, wall, pair 1 | 188.24 | 148.14 |
| Stable keys, wall, pair 4 | 277.86 | 230.84 |
| Changing keys, recorded page sealing | 24.03 | 2.22 |
| Changing keys, recorded WAL encoding | 26.51 | 2.67 |
| Changing keys, recorded CRC inside WAL encoding | 23.76 | 0.71 |
| Stable keys, recorded page sealing | 24.21 | 2.62 |
| Stable keys, recorded WAL encoding | 27.18 | 3.35 |

Wall rows use eight histories each with profiling off. Recorded rows
pool 16 histories per mode in pairs 2 and 3. Recorded wall times were
mixed despite lower sealing and encoding times. With profiling off both
pairs improved in both modes. No speedup is assumed on other CPUs.

## Milestone 92 — Copy surviving index leaf entries on single deletion

On the terminal leaf, validate the same header and count as decode_leaf.
Find the first matching key and row ID in physical order. Copy the live
prefix and suffix to a fresh leaf, rebuilding the header and sibling
links and leaving unused bytes zero. This avoids the temporary entry
vector. Empty-root handling, underflow, parent work and repair are
unchanged. Page and WAL formats and recovery are unchanged.

Compare the entire output page with the old encoder for all 32,384
combinations of occupancy 2 through 254 and removal slot. Inputs include
extreme keys, duplicate keys, large row IDs, sibling links and nonzero
unused bytes. Also check malformed headers leave the page untouched and
an unsorted leaf with a repeated pair retains first-match behavior.

### Release comparison

Run on M91 (867a951) and M92 with syncs enabled. Alternate which build
starts the first four pairs, M92 first in pair 1. Add two profiling-off
pairs, M91 first then M92 first, to check run variation. Use recording
only for pairs 2 and 3.

```sh
RUSTDB_PROFILE_ENABLED=0 cargo test --release --locked --lib profile_milestone87 profile_milestone83_tree -- --ignored --nocapture --test-threads=1
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib profile_milestone87 profile_milestone83_tree -- --ignored --nocapture --test-threads=1
```

M83 trees delete 75% of ascending row IDs with keys modulo seven.
M87 histories use 2,048 rows per table and time eight updates. Reopen and
validate all 12 publications per history. Across both builds 120 tree
samples and 2,304 publications passed. Recorded frame counts, WAL lengths,
seeks, batches, relocation counts and repair counts matched pairwise.

| Profiling off, pooled median ms | M91 | M92 | Faster run medians |
|---|---:|---:|---:|
| Tree 4,096 | 2.736 | 2.241 | 4/4 |
| Tree 65,536 | 52.669 | 46.042 | 4/4 |
| Store changing keys | 204.865 | 194.897 | 4/4 |
| Store stable keys | 154.129 | 150.881 | 2/4 |

Each tree median pools 20 samples and each store median pools 32 histories.
The large-tree loop took 12.6% less time. Run medians ranged from 51.89
to 52.86 ms before and 45.54 to 46.17 ms after. Changing-key store gains
varied from 0.10 to 17.80 ms per pair.

With recording on, the large-tree decode interval fell from 8.44 to
1.28 ms. It now covers header validation. Search reads encoded entries
and the write interval includes copying survivors and reading the new
minimum. Recorded changing-key deletion fell from 39.51 to 38.59 ms,
while overall index maintenance rose from 68.38 to 69.49 ms. Recorded
wall time rose in both changing (245.89 to 286.09 ms) and stable
(179.61 to 214.09 ms) histories. Stable updates have no index mutations.
The repeatable tree gain supports the change. Store results remain noisy.

## Milestone 93 — Avoid temporary entry vectors on fitting index inserts

Validate the terminal leaf header and count, then binary-search fixed-size
slots using the existing signed key and unsigned row ID comparison. If
there is room, build a fresh page with the live prefix, new pair, suffix
and both sibling links. Rebuild the header and clear unused bytes as in
encode_leaf. Full leaves still decode the vector for splitting. Parent
updates, page and WAL formats, synchronization and recovery are unchanged.

Exercise insert_at for every resulting leaf size from 2 through 254 and
every insertion slot. All 32,384 cases compare the returned minimum and
the complete page with the reference encoder. Inputs include extreme
keys, repeated keys, high row IDs, nonzero padding and sibling links.
Check duplicate errors and corrupt headers leave the page untouched at
one entry, one short of full and full occupancy.

### Release measurements

Compare M92 (1975106) with M93 using the M86 tree and M87 store tests.
Run six pairs, M93 first in pairs 1, 3 and 6. Enable store recording
only in pairs 2 and 3. Keep all durable syncs enabled.

```sh
RUSTDB_PROFILE_ENABLED=0 cargo test --release --locked --lib profile_milestone86_insert profile_milestone87 -- --ignored --nocapture --test-threads=1
RUSTDB_PROFILE_ENABLED=1 cargo test --release --locked --lib profile_milestone86_insert profile_milestone87 -- --ignored --nocapture --test-threads=1
```

Time tree construction with ascending IDs and keys modulo seven. Check
sorted contents and page ownership after timing. At 2,048 rows per table,
sum eight updates per store history and reopen after all 12 publications.
All 120 trees and 2,304 publications passed. Tree page counts matched.
The 384 paired recorded publications matched on WAL volume, frames, seeks,
batches, relocation counts and repair counts.

| Profiling off, pooled median ms | M92 | M93 | Faster run medians |
|---|---:|---:|---:|
| Build 4,096-entry tree | 2.642 | 1.916 | 3/4 |
| Build 65,536-entry tree | 65.401 | 52.235 | 4/4 |
| Store changing keys | 264.327 | 266.624 | 2/4 |
| Store stable keys | 214.464 | 220.755 | 2/4 |

Each tree median pools 20 samples and each store median pools 32
histories per version. Large-tree run medians ranged from 64.20 to
68.42 ms before and 50.88 to 53.57 ms after. The pooled median fell
20.1%. With recording enabled, changing-key index insertion fell from
26.55 to 17.77 ms in pair 2 and 25.42 to 17.45 ms in pair 3. Across
16 recorded histories per build the insertion median fell from 26.16 to
17.71 ms. Profiling-off store wall medians rose 0.9% with changing keys
and 2.9% with stable keys. Stable updates do no index mutation. These
results support faster insertion without establishing an overall store gain.

## Milestone 94 — Route probes without allocating internal-node vectors

Read separators directly for equality and lower-bound range descent and
for the path recorded by bulk deletion. Validate the header and every
child ID before choosing a child. Keep the first-greater comparison of
signed key and unsigned row ID, including on unsorted input. Rightmost
and height walks use the same pointer checks. The recorded path still
owns its path vector. Structural edits still use full decoding. Page and
WAL formats, checkpointing and recovery are unchanged.

Compare against full decoding at every internal occupancy with ordered
and reversed separators, probes on both sides of each separator and
exact matches. Check every zero child position and malformed headers.

### Release comparison

Add the profile_milestone94 harness to M93 (4595462) for the baseline.
Run six pairs with M94 first in pairs 1, 3 and 6. Use the third command
only in the first two pairs, with syncs enabled.

```sh
cargo test --release --locked --lib profile_milestone94 -- --ignored --nocapture --test-threads=1
cargo test --release --locked --lib profile_milestone83_tree profile_milestone86_insert -- --ignored --nocapture --test-threads=1
RUSTDB_PROFILE_ENABLED=0 cargo test --release --locked --lib profile_milestone87 -- --ignored --nocapture --test-threads=1
```

Each in-memory tree has four rows per even key. Use 16,384 deterministic
probes per sample with equal numbers of hits and misses. Time descent,
complete equality and inclusive ranges from key to key + 3 independently.
Check complete results against the sorted input outside the timer. Leaf ID
sums matched across builds. Each median pools five samples per run across
six runs. Complete lookups include result collection. They exclude SQL,
disk access and tree construction.

| Entries | Operation | M93 ms | M94 ms | Reduction |
|---:|---|---:|---:|---:|
| 4,096 | Descent | 3.495 | 2.527 | 27.7% |
| 4,096 | Equality | 8.251 | 7.334 | 11.1% |
| 4,096 | Range | 8.816 | 8.098 | 8.1% |
| 65,536 | Descent | 7.122 | 4.742 | 33.4% |
| 65,536 | Equality | 11.547 | 9.410 | 18.5% |
| 65,536 | Range | 12.385 | 10.187 | 17.7% |

All six paired run medians improved for each row. An initial version
reread the first child after validation and showed a 1.7% large-tree
delete slowdown. The final helper returns the first pointer with the
separator count. Repeating all six pairs gave 47.16 vs 46.94 ms for
large-tree deletion, with three pairs favoring each build. Large-tree
insertion moved from 54.18 to 53.11 ms. The two M87 pairs checked 768
durable publications after reopen. Changing-key update medians were
202.21 vs 193.32 ms and stable-key medians 162.52 vs 153.31 ms.
These controls do not establish a durable write speedup.

## Milestone 95 — Borrow leaf slots for equality and range scans

Use the validated live slots in a borrowed page instead of building a
temporary vector of all entries. Validate strict order across the entire
leaf before a bounded scan can finish. Preserve sibling reads, backlinks,
boundary comparisons, cycle detection and the rightmost check. Result
vectors and visited sets still allocate. No page, WAL or recovery changes.

At all 254 legal occupancies compare entries and sibling IDs with full
decoding, including nonzero padding. Check duplicate and decreasing
entries beyond the upper bound are rejected while an unvisited sibling
remains uninspected. Existing broken-link and recovery tests pass.

### Release comparison

Compare M94 (a68960d plus the wide-scan harness) with M95. Run six pairs,
M95 first in pairs 1, 3 and 6. Medians pool five samples per run across
six runs. Time in-memory B-tree operations including result collection.
Validate the results against sorted entries outside the timed intervals.

```sh
cargo test --release --locked --lib profile_milestone94 profile_milestone95 -- --ignored --nocapture --test-threads=1
```

The M94 workloads use 16,384 probes, four rows per key and equal numbers
of hits and misses. M95 uses 65,536 entries with 512 rows per key.
Each wide workload returns all rows across 128 equality queries, 16
eight-key ranges or one unbounded scan.

| Operation | M94 ms | M95 ms | Reduction |
|---|---:|---:|---:|
| Equality, 4,096 entries | 7.041 | 5.901 | 16.2% |
| Range, 4,096 entries | 7.692 | 6.757 | 12.2% |
| Equality, 65,536 entries | 9.153 | 8.088 | 11.6% |
| Range, 65,536 entries | 9.877 | 9.133 | 7.5% |
| Wide equality | 0.363 | 0.304 | 16.3% |
| Wide range | 0.291 | 0.240 | 17.3% |
| Full scan | 0.253 | 0.193 | 24.0% |

Every row improved in all six paired run medians. The unchanged
descent-only control slowed 2.9% and 3.7% respectively. Leaf ID sums
matched. These results support faster in-memory reads.

### Durable control

Run profile_milestone87 separately, eight pairs with syncs enabled,
M95 first in pairs 1, 4, 6 and 7. All 3,072 publications passed reopen
and model checks. The timed interval covers publication. The changed
equality lookup runs during verification outside that interval.

With profiling off, pooled medians over 48 histories per build and mode
rose from 201.68 to 265.68 ms for changing keys and 162.78 to 219.09 ms
for stable keys. Four of six run medians were slower in each mode.
With recording enabled in pairs 5 and 6, changing-key apply time was
111.03 vs 110.87 ms and stable apply 51.60 vs 52.41 ms. The combined
WAL sync, database sync and log clear medians were 179.01 vs 177.25 ms
and 180.91 vs 169.48 ms respectively. The uninstrumented slowdown
remains unexplained. These runs cannot establish its cause or a durable
performance benefit. The decision rests on the direct read comparisons.

## Milestone 96 — Investigate the M95 publication slowdown

The earlier 56–64 ms gap in pooled publication medians did not reproduce
under closer pairing. Keep M95. This milestone adds a test-only checkpoint
profile and makes no change to production storage behavior.

### Method

The M95 timing window ends before reopen and verification exercise the
changed equality scan. To reduce drift between binaries, run just one
changing and one stable history per invocation. Use M94 (a68960d) and
M95 (9139b33) with the same M96 src/storage/store.rs test harness. This
file was identical across those two revisions before instrumentation.
The M96 checkout supplies the instrumented M95 version. To reproduce the
baseline, copy its store.rs into a separate M94 source export.

```sh
RUSTDB_SAMPLE=0 RUSTDB_CHECKPOINT_PROFILE=1 cargo test --release --locked --lib profile_milestone96 -- --ignored --nocapture --test-threads=1
```

Build both binaries before timing. For sample i from 0 through 23, run
mode i modulo 2 then the opposite mode. Mode 0 disables profiling.
Mode 1 enables timers only around Pager::checkpoint, excluding per-row
instrumentation. Both modes keep all syncs enabled. Run M95 first when
(floor(i / 2) + mode) is odd. Within each invocation stable keys run
first for odd samples. When i modulo 4 is 0 or 3, repeat the pair using
M95 for both labels as a control. All runs are sequential.

For each history at 2,048 rows per table, sum the eight updates and
exclude subset deletes and refills. All 3,456 publications across 144
invocations passed reopen and model checks. All 864 checkpoint-profiled
pairs matched on WAL lengths, frame counts, seeks and batches.

### Results

Times in ms. Compute the difference within each pair before taking the
median. Positive values mean M95 was slower. Individual version medians
do not necessarily subtract to the paired median.

| Mode and keys | M94 | M95 | Paired difference | M95 slower |
|---|---:|---:|---:|---:|
| Off, changing | 257.27 | 254.33 | +0.35 | 13/24 |
| Off, stable | 216.50 | 218.58 | −0.52 | 12/24 |
| Checkpoint, changing | 258.25 | 263.16 | −0.08 | 12/24 |
| Checkpoint, stable | 220.36 | 215.94 | −2.48 | 9/24 |

With profiling off, the median absolute difference across identical M95
runs was 9.15 ms changing and 6.52 ms stable (12 pairs each). Between
versions it was 6.91 and 9.69 ms. Large individual differences remained.

In checkpoint mode, subtract the combined WAL sync, database sync and
WAL clear interval from each history. WAL clear includes truncate and
sync. The median absolute paired difference fell from 9.48 to 3.82 ms
changing and from 10.27 to 2.18 ms stable. These stages explain much
of the variation in this experiment. The original uninstrumented runs
cannot identify their own cause. This sample does not rule out smaller
effects or establish tail latency on other storage devices.

The ordinary regression test exercises the checkpoint-only mode with
48 rows per table. It requires nonempty measured logs, zero apply and
index timers, and disjoint checkpoint stages within publication time.

## Milestone 97 — Separate checkpoint overhead from durable sync time

Keep the existing checkpoint protocol. Reopening the WAL consumed less
than 0.7% of median checkpoint time in every workload. Reusing the file
handle would address only that small interval. The three syncs dominate,
and skipping or deferring them would change durability guarantees.

### Method

Use M96 checkpoint-only profiling with all syncs enabled. Measure the
entire pager checkpoint call, including cleanup. Split creation of the
WAL from the rest of its write interval. Split WAL clear into reopening,
truncating and syncing the empty file. All new timers are test-only.
The outer publication clock includes the editor and snapshot install.
The checkpoint clock excludes both. No page or WAL layout changes.

```sh
for pass in 0 1 2 3
do
    RUSTDB_SAMPLE=$pass cargo test --release --locked --lib profile_milestone97 -- --ignored --nocapture --test-threads=1
done
```

Each pass runs four paired histories per size, alternating key order.
Odd passes reverse size order. Each history checks the reopened model,
indexes and page ownership after 12 publications. All 1,152 passed.
Sum only the eight update phases for each history. Report medians over
16 histories per size and key mode. Compute shares within each history
before taking medians. Columns are independently aggregated.

| Rows per table | Keys | Publish ms | Checkpoint ms | Three syncs ms | Sync share |
|---:|---|---:|---:|---:|---:|
| 48 | Changing | 96.18 | 93.24 | 87.87 | 94.2% |
| 48 | Stable | 98.03 | 95.71 | 90.19 | 93.6% |
| 512 | Changing | 126.54 | 96.75 | 89.53 | 92.2% |
| 512 | Stable | 111.97 | 100.22 | 92.44 | 91.2% |
| 2,048 | Changing | 190.99 | 121.15 | 101.99 | 83.9% |
| 2,048 | Stable | 150.66 | 117.26 | 99.20 | 84.5% |

At 2,048 rows with changing keys the log sync took 35.92 ms, database
sync 34.61 ms and cleared-log sync 29.92 ms. The last interval sits
inside 32.92 ms of WAL clearing, including 0.35 ms to reopen the log
and 2.58 ms to truncate it. WAL encoding took 3.37 ms, WAL writing
4.85 ms including 0.36 ms for creation, and database writes 7.13 ms.
The median time outside the six top-level checkpoint stages was 0.89 ms.
It includes cleanup and measurement overhead. Timing depends on storage
and system load. These measurements establish no production speedup.

The ordinary suite checks nested interval bounds. A regression test
injects AfterDbSync and BeforeLogClear separately with profiling enabled.
Both leave the full log length on disk, skip the clear stages and
recover the committed row with commit ID 1 across two reopens. These
are injected failures, not physical power-loss tests.

## Milestone 98 — Single-column UPDATE preparation

For each matched row, the executor previously allocated a vector of evaluated
assignments and cloned every cell before replacing the target. For one assignment
it now evaluates against the original row, checks the target and persistence,
then copies the prefix and suffix around the new value. Multiple assignments
still use the original staging logic. Undo, index maintenance, page encoding,
WAL and recovery are unchanged.

Run `cargo test --release --locked --lib profile_milestone98 -- --ignored --nocapture`
on this change and on 0379123 with the same ignored test added.
Each process updates 8,192 in-memory rows per case, alternating literal values
after one warmup. Integer updates retain an 8-byte string. Short and wide
updates replace 8-byte and 1,024-byte strings respectively. The harness checks
the affected count and every resulting row outside the timers.

Times are microseconds, taking the median of six process medians with 12
samples each. Baseline ran first in odd pairs and candidate first in even pairs.
Stage measures row construction separately before executing the full SQL
statement. The two measurements cannot be added.

| Case | Measurement | Baseline | M98 | Reduction | Faster pairs |
| --- | --- | ---: | ---: | ---: | ---: |
| integer | stage | 346.25 | 192 | 44.5% | 6/6 |
| integer | statement | 1097.25 | 909.25 | 17.1% | 6/6 |
| short | stage | 481.25 | 200.75 | 58.3% | 6/6 |
| short | statement | 1206.25 | 915 | 24.1% | 6/6 |
| wide | stage | 790.25 | 382.25 | 51.6% | 6/6 |
| wide | statement | 2106 | 1590.5 | 24.5% | 6/6 |

All six pairs improved for each statement. These full-table measurements
exclude disk synchronization. Selective indexed mutations and durable
transactions may see smaller gains.

## Milestone 99 — Multi-column UPDATE preparation

For rows up to 64 columns, a target mask lets the executor clone only
untouched cells and evaluate assignments directly into the output vector.
Each expression reads the original row in SET order. Persistence checks
follow all evaluations. Binding rejects duplicate targets. Single assignments
keep the M98 path and wider rows retain the general multi-assignment path.
The regression test swaps NULL and text at widths 3, 63, 64, 65 and 129.

Run `cargo test --release --locked --lib profile_milestone99 -- --ignored --nocapture`
on M99 and on a8deb52 with the same ignored test added. Each case swaps
columns in 8,192 four-column rows. Integer swaps retain two 8-byte strings.
Short and wide swap two strings of 8 and 1,024 bytes respectively. All swaps
both pairs in mixed target order with 8-byte strings. The harness verifies
all staged and installed rows and the affected count outside the timers.

Times in microseconds are medians of six process medians, each with one
warmup and 12 measured rounds. Baseline ran first in odd pairs and M99 first
in even pairs. Stage times separate row construction before each full
in-memory SQL statement. The timings are independent and should not be added.

| Case | Measurement | Baseline | M99 | Reduction | Faster pairs |
| --- | --- | ---: | ---: | ---: | ---: |
| integer | stage | 451 | 314.75 | 30.2% | 6/6 |
| integer | statement | 1416.75 | 1290.5 | 8.9% | 6/6 |
| short | stage | 710 | 298 | 58.0% | 6/6 |
| short | statement | 1650 | 1254.75 | 24.0% | 6/6 |
| wide | stage | 1394.25 | 749 | 46.3% | 6/6 |
| wide | statement | 3382.25 | 2770.75 | 18.1% | 6/6 |
| all | stage | 769.25 | 336 | 56.3% | 6/6 |
| all | statement | 1714 | 1286 | 25.0% | 6/6 |

All paired statement medians improved. These measurements cover full-table
updates in memory. They do not estimate durable commit latency, indexed
point updates or performance near the mask width limit. No storage, WAL
or recovery code changed.

## Milestone 100 — Read and durable write survey after M99

Run on Apple M5 with Rust 1.100.0, based on f6289b6. Use
`cargo test --release --locked --lib profile_milestone100 -- --ignored --nocapture --test-threads=1`
with RUSTDB_SUSPEND_SYNC unset. The M54 and M60 log prefixes identify the
reused measurement helpers. The survey covers 15 reads and 14 writes at
three sizes. Each write is a single durable statement. The 32-row insert
is one statement. There is no multi-statement transaction in this test.

Each cell reports the median of five recorder-off statement times in ms.
Five additional recorder-on copies supply diagnostic phases and WAL frames.
Open, warmup, setup, and verification are outside the timer. Reads warm up
with the query and writes with COUNT. Independent models check results.
Writes are reopened and checked for row contents, IDs, next ID, retained
index postings, checksums and an empty WAL. Reads must leave bytes unchanged.

The one, ten, half, alternating and all cases delete rows. Each no-bucket
control drops the secondary bucket index before warmup and retains the ID
index. The timing difference includes physical layout and sync variation.
Dropping an index is a diagnostic control only.

| Workload | 1k ms | 10k ms | 100k ms | 100k WAL frames |
| --- | ---: | ---: | ---: | ---: |
| select-index | 0.0205 | 0.0079 | 0.0079 | 0 |
| select-range | 0.0152 | 0.0093 | 0.0105 | 0 |
| select-scan | 0.0312 | 0.1648 | 1.7646 | 0 |
| count | 0.0104 | 0.0464 | 0.4273 | 0 |
| group | 0.0387 | 0.2886 | 2.8748 | 0 |
| join | 0.0472 | 0.3674 | 3.8334 | 0 |
| sort-limit | 0.0090 | 0.0443 | 0.5603 | 0 |
| update-index | 13.5562 | 12.9510 | 13.4693 | 3 |
| update-scan | 14.0634 | 18.3769 | 43.3500 | 1538 |
| insert-one | 14.2102 | 13.6260 | 15.0663 | 5 |
| insert-batch | 12.3881 | 13.5782 | 15.6215 | 6 |
| one | 12.0561 | 14.1820 | 17.7087 | 9 |
| ten | 13.6630 | 14.4173 | 25.2775 | 499 |
| ten-no-bucket | 13.8725 | 14.8244 | 21.4213 | 20 |
| half | 12.6140 | 15.4886 | 55.3954 | 1732 |
| alternating | 13.3495 | 17.9036 | 62.7458 | 2814 |
| all | 12.8560 | 18.9689 | 65.4518 | 2968 |
| one-no-bucket | 10.9364 | 12.8780 | 15.5248 | 9 |
| half-no-bucket | 13.8389 | 16.0316 | 47.3760 | 1178 |
| alternating-no-bucket | 13.0424 | 17.2620 | 56.0669 | 2336 |
| all-no-bucket | 13.9883 | 17.1848 | 55.8507 | 2336 |
| text-count | 0.0405 | 0.1112 | 1.2019 | 0 |
| text-sort | 0.0749 | 0.0742 | 0.7605 | 0 |
| text-group | 0.1429 | 0.9481 | 10.1319 | 0 |
| distinct-bucket | 0.0415 | 0.3118 | 3.0652 | 0 |
| join-count | 0.0408 | 0.5571 | 3.1608 | 0 |
| join-group | 0.0658 | 0.5508 | 5.3534 | 0 |
| null-count | 0.0110 | 0.0560 | 0.6261 | 0 |
| group-having | 0.0399 | 0.2999 | 2.9281 | 0 |

### Priorities at 100k rows

1. Profile bulk index deletion next. Delete-all was the slowest statement
   (65.45 ms, range 65.08–67.35). Its recorded index median was 24.03 ms
   with both indexes and 13.89 ms with only ID. Half and alternating deletes
   showed 15.35 and 15.89 ms of index work. Separate presence checks,
   leaf decoding, span rebuilding and page reclamation before changing code.
   Keep validation and recovery guarantees intact. The ten-row contrast
   (499 vs 20 frames) reproduces the first-delete effect seen in M55.
   It provides no evidence of a sustained gain from the rejected strategy.
2. Scanned updates took 43.35 ms for 50,000 matched rows. Recording raised
   the median to 58.52 ms. The recorded 30.98 ms apply phase merits more
   study, but profiler overhead makes direct savings estimates unreliable.
3. Text grouping was the slowest read (10.13 ms, 90,911 result rows).
   Recording increased this to 33.95 ms. Use uninstrumented comparisons
   when testing changes. Indexed point reads took about 8 microseconds.
4. A single insert took 15.07 ms and a 32-row statement took 15.62 ms.
   Both pay for WAL sync, database sync and WAL clearing. These results
   support batching when statement semantics allow it.

Phase medians come from separate instrumented runs, with nested timers.
They cannot be summed or subtracted from recorder-off timings. This survey
ranks costs for these fixtures without assuming a production workload mix.

## Milestone 101 — Filter ordered B-tree postings in one pass

Bulk deletion previously built a hash set of hits for every leaf span.
Strictly ordered (key, row ID) targets now use a cursor, reading descending requests backward. A
smaller entry cannot be a pending target, equality consumes exactly one
posting, and passing a pending target restarts the original set algorithm.
This last case preserves behavior even on a damaged span with misplaced
duplicates. Missing hits at end retain the same first-page corruption error.
Duplicate and unordered requests still use the set. No tree validation,
page packing, WAL or recovery rules changed.

The differential test compares output and errors with the set implementation
for every subset of five postings in both request orders across four layouts,
including missing, reversed and duplicate entries.

Run `cargo test --release --locked --lib profile_milestone101 -- --ignored --nocapture`
with RUSTDB_SUSPEND_SYNC unset. Compare e48980b with just the test harness
and timer added against M101. Four paired processes per version alternate
which version runs first. Each workload has three samples per process per
recording mode on fresh 100,000-row copies. Statement medians use recording
off. The other medians use separate recorded copies. Survivor filtering and
tree validation are nested in index work. All times are milliseconds,
baseline → M101. The all-no-bucket control retains only the ID index.

| Delete | Survivor filtering | Index work | Durable statement | Validation | WAL frames |
| --- | ---: | ---: | ---: | ---: | ---: |
| half | 4.337 → 1.475 | 16.561 → 13.122 | 62.668 → 57.958 | 1.978 → 1.817 | 1732 |
| alternating | 3.661 → 1.373 | 17.320 → 14.106 | 64.074 → 60.413 | 2.165 → 1.923 | 2814 |
| all | 5.286 → 2.342 | 26.416 → 22.084 | 70.571 → 66.674 | 1.854 → 1.643 | 2968 |
| all-no-bucket | 2.946 → 0.095 | 15.733 → 11.732 | 58.062 → 57.338 | 0.748 → 0.635 | 2336 |
| ten | 0.447 → 0.414 | 4.076 → 3.859 | 24.474 → 24.093 | 2.269 → 2.151 | 499 |

An ascending-only prototype missed the descending ID requests produced by
deleted_positions. Its delete-all survivor median was 5.143 ms versus 5.101 ms
for the baseline. With both directions supported, the filtering median fell
in each of four process pairs for each large delete. The ID-only control
isolates the ordered case. The bucket postings can still require hashing.

Durable statement medians fell 7.5% for half, 5.7% for alternating and
5.5% for all. Alternating won four pairs, half and all three each. In one
half-delete pair the candidate median was 78.82 ms slower. All observations
are included. Differences in validation times despite unchanged validation
code also indicate noise. The clearest result is the reduction in filtering
work. No reliable small-delete improvement is claimed.

Recorded frame counts, WAL lengths, page counts, merge counts and leaf
decodes matched across versions. Each run checks the model, reopened row IDs,
index postings, checksums and empty WAL. These checks do not compare raw
WAL bytes across binaries.

## Milestone 102 — Read only leaf minima during bulk repacking

The old-chain pass reserves all live leaf IDs and obtains the minimum
posting of each leaf outside the replacement span. It previously allocated
a vector of all postings on every leaf. The pass now retains one ID and
one posting per leaf. It shares the chain walker with the full presence
check and the first-posting reader with subtree minimum lookup. The latter
checks the same header as full decoding. Other entries are fixed-width
integer pairs with no extra decode-time checks.

The page read sequence, cycle and backlink checks, whole-tree validation,
reservation order, page formats and recovery protocol are unchanged.
The regression test compares results and errors against full decoding for
a valid chain, bad backlink, cycle, missing page and invalid counts.

Run `cargo test --release --locked --lib profile_milestone101 -- --ignored --nocapture`
with RUSTDB_SUSPEND_SYNC unset. Compare c0b61c5 with the chain timer added
against M102. Four process pairs alternate the starting version. Each runs
three samples per mode and workload on fresh 100,000-row copies. Medians
below use 12 samples per version. The chain timing is nested inside index
editing. Full leaf decode counts cover the entire recorded statement.
Durable statement times use separate recorder-off samples. Times are in
milliseconds, baseline → M102. The ID-only control drops the bucket index
before timing.

| Delete | Chain ms | Full leaf decodes | Index ms | Statement ms | WAL frames |
| --- | ---: | ---: | ---: | ---: | ---: |
| half | 0.418 → 0.206 | 6763 → 5349 | 13.756 → 13.636 | 56.572 → 55.436 | 1732 |
| alternating | 0.467 → 0.200 | 8501 → 7087 | 15.986 → 14.232 | 63.300 → 60.811 | 2814 |
| all | 0.485 → 0.199 | 7946 → 6532 | 23.486 → 22.736 | 66.533 → 64.495 | 2968 |
| all-no-bucket | 0.256 → 0.109 | 3937 → 3150 | 12.062 → 11.683 | 55.646 → 54.645 | 2336 |
| ten | 0.396 → 0.168 | 7085 → 5671 | 3.913 → 3.643 | 22.070 → 22.270 | 499 |

The chain median improved in all 20 workload pairs. Delete-all avoided
1,414 full leaf decodes and cut chain time by 59%. This is a CPU and
allocation saving. The same pages are still visited. Recorder-off times
were noisier. Delete-all and alternating improved in three pairs each,
half in two and ten in one. The ten-row median increased 0.20 ms. The
statement differences are larger than the direct chain savings in several
cases, so they cannot reliably be attributed to this change alone.

Affected counts, WAL lengths and frame counts, dirty page counts, bulk spans,
merges and freed page counts matched between builds. The survey checks
reopened rows, IDs, next ID, index postings, checksums and empty WAL.
It does not compare raw WAL bytes across binaries.

## Milestone 103 — Reuse verified uniqueness during bulk deletion

For unordered posting requests the early presence plan checks membership
and uniqueness before mutation. Previously, preparing a bulk suffix built
another hash set to check the same pairs. The plan now records whether the
first pass verified every (key, row ID) pair. Every suffix of a unique list
is unique, so a complete pass avoids those second insertions and allocations.
The suffix still looks up leaf IDs and checks the seed. Missing or repeated
pairs retain the original duplicate handling. Rebuilds still invalidate the
plan. Tree validation, page layout, WAL and recovery are unchanged.

The focused regression compares suffix results against the original check
for a complete request, a late duplicate and a late missing posting. It
also checks invalid seeds and invalidated plans.

Run `cargo test --release --locked --lib profile_milestone101 -- --ignored --nocapture`
with RUSTDB_SUSPEND_SYNC unset. Compare 8bb46c9 with the same diagnostics
against M103. Four process pairs alternate which version runs first. Each
process measures three fresh 100,000-row copies per workload per recording
mode. Times below are medians of 12 samples in milliseconds, baseline → M103.
Map build, membership and bulk hit preparation are nested in recorded index
work. Durable statements are timed separately with recording off.

| Delete | Map build | Membership | Hit preparation | Index | Statement | WAL frames |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| half | 1.707 → 1.695 | 0.895 → 0.897 | 1.862 → 0.657 | 13.108 → 11.587 | 54.348 → 52.775 | 1732 |
| alternating | 1.662 → 1.569 | 0.910 → 0.904 | 1.839 → 0.579 | 14.111 → 12.614 | 60.545 → 58.498 | 2814 |
| all | 1.709 → 1.673 | 1.853 → 1.842 | 3.758 → 1.193 | 22.216 → 19.524 | 65.200 → 62.259 | 2968 |
| all-no-bucket | 0.000 → 0.000 | 0.000 → 0.000 | 0.000 → 0.000 | 11.444 → 11.348 | 53.128 → 51.564 | 2336 |
| ten | 0.000 → 0.000 | 0.000 → 0.000 | 0.000 → 0.000 | 3.614 → 3.505 | 22.757 → 23.119 | 499 |

Bulk hit preparation improved in all 12 pairs across the three affected
workloads. Delete-all verified 80,000 bucket postings, cut hit preparation
by 68.3% and reduced median durable time by 4.5%, improving in four pairs.
Half and alternating statement medians improved in two and three pairs
respectively. The fourth alternating baseline pair was unusually slow
(118.8 ms gap in process medians). All samples remain included. Neither
the ID-only nor ten-row control uses the early plan. Their timing changes
illustrate noise in the durable comparisons.

The analyzer checks equal affected counts, verified counts, WAL lengths,
frame counts, dirty page counts, bulk spans, merges, freed pages and leaf
decodes. The fixture checks reopened rows, IDs, next ID, index postings,
checksums and empty WAL. Raw WAL bytes were not compared across builds.

## Milestone 104 — Check membership and duplicates with one map lookup

The early bulk-delete plan already maps each validated (key, row ID) pair
to its leaf. Each location now starts with a clear request flag. The first
lookup marks it. A missing pair or a second visit stops verification in
request order. Keeping the location intact preserves path and suffix lookups.
Only complete verification enables M103's shortcut. Tree validation, page
allocation, WAL and recovery are unchanged.

The new regression injects duplicates and misses at 45 positions each in
a nonmonotonic request with repeated keys. It checks the exact prefix marked,
the incomplete flag and continued availability of every posting.

This removes the early membership set and its reservation. For 80,000
distinct requested postings that set held 1,280,000 bytes of keys alone.
On the benchmark target, size_of for (Entry, u32) and (Entry, PostingLocation)
is 24 bytes in both cases. This is a layout estimate, not a peak memory
measurement. The existing map_bytes counter reports key, row ID and leaf
payload only.

Run `cargo test --release --locked --lib profile_milestone101 -- --ignored --nocapture`
with RUSTDB_SUSPEND_SYNC unset on 40822fb and M104. Eight process pairs in two blocks of four
alternate the starting version within each block, reversing order in block two. Each process measures three fresh 100,000-row
copies per workload per mode. Times are medians of 24 samples in milliseconds,
baseline → M104. Map construction, membership and hit preparation are nested in
recorded index time. Durable statements use separate recorder-off samples.

| Delete | Map build | Membership | Hit preparation | Index | Statement | WAL frames |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| half | 1.670 → 1.602 | 0.855 → 0.454 | 0.617 → 0.625 | 11.191 → 10.904 | 52.362 → 53.347 | 1732 |
| alternating | 1.587 → 1.665 | 0.898 → 0.479 | 0.619 → 0.634 | 12.713 → 13.145 | 58.902 → 63.060 | 2814 |
| all | 1.742 → 1.790 | 1.990 → 1.036 | 1.282 → 1.426 | 21.364 → 21.282 | 65.923 → 72.495 | 2968 |
| all-no-bucket | 0.000 → 0.000 | 0.000 → 0.000 | 0.000 → 0.000 | 13.850 → 13.665 | 57.559 → 61.778 | 2336 |
| ten | 0.000 → 0.000 | 0.000 → 0.000 | 0.000 → 0.000 | 4.006 → 4.125 | 24.128 → 24.724 | 499 |

Membership took 47–48% less time and improved in 23 of 24 affected
process pairs. Map construction and later hit preparation showed no
consistent improvement. All five durable medians increased, including
both controls that bypass the early plan. One ID-only control pair differed
by more than 500 ms. All observations are included.

A temporary release harness then compared the two membership loops in
one process using the same new map layout. It alternated order on identical
fresh copies with recording off. Each pair checked equal results and final
database bytes as well as the usual reopen, postings, row IDs, checksum and
empty WAL checks. The difference column is the median of paired differences
in ms, positive when the flag version was faster.

| Delete | Separate set ms | Flag ms | Paired saving ms | Flag faster |
| --- | ---: | ---: | ---: | ---: |
| half | 56.391 | 56.240 | +0.151 | 11/20 |
| alternating | 73.768 | 72.421 | +0.197 | 10/20 |
| all | 78.737 | 78.919 | +0.253 | 10/20 |
| all-no-bucket | 65.400 | 66.317 | -0.099 | 10/20 |
| ten | 23.483 | 26.768 | -0.302 | 10/20 |

The 100 paired comparisons show no reliable durable speedup. Keep the
change for the eliminated allocation and lower membership cost. The
separate-build survey also matched affected counts, verified counts,
frame counts, WAL lengths, page counts, merges and leaf decodes. It did
not compare raw WAL bytes.

## Milestone 105 — Reuse leaf IDs from posting verification

A complete early presence check now records leaf IDs in request order
and releases the posting map before mutation. The live plan receives only
suffixes of the original immutable request. The suffix length selects the
corresponding tail of the ID vector. Bulk hit preparation checks the seed
IDs and pairs the remaining IDs with postings without hashing them again.
The exact-length iterator also allows one allocation for the hit vector.

Missing and duplicate pairs retain the map and the original duplicate
checks. The ID vector reservation is bounded by the smaller of the request
and the map. Reservation failure falls back to ordinary verification. The
validated flat entries are dropped before reserving the IDs. Rebuilds still
invalidate the plan. Tree validation, page layout, WAL and recovery rules
are unchanged.

For 80,000 verified bucket postings, 320,000 bytes of IDs replace a map
containing 1,600,000 bytes of logical key, row ID and leaf ID payload
after verification. The map is still built. These numbers exclude capacity,
allocator overhead and paths and do not measure peak memory.

Run `cargo test --release --locked --lib profile_milestone101 -- --ignored --nocapture`
with RUSTDB_SUSPEND_SYNC unset on f217e61 and M105. Four process pairs
alternate the starting version. Each process measures three fresh 100,000-row
copies per workload per mode. Times are medians of 12 samples in milliseconds,
baseline → M105. Recorded build, membership and hit times are nested in
index work. Durable statements use separate recorder-off samples.

| Delete | Map build | Membership | Hit preparation | Index | Statement | WAL frames |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| half | 1.603 → 1.771 | 0.465 → 0.551 | 0.638 → 0.023 | 11.728 → 11.904 | 53.995 → 54.613 | 1732 |
| alternating | 1.568 → 1.620 | 0.507 → 0.546 | 0.634 → 0.024 | 13.119 → 13.396 | 61.121 → 67.394 | 2814 |
| all | 1.611 → 1.719 | 0.992 → 1.110 | 1.297 → 0.045 | 19.683 → 19.474 | 64.872 → 67.655 | 2968 |
| all-no-bucket | 0.000 → 0.000 | 0.000 → 0.000 | 0.000 → 0.000 | 12.338 → 12.369 | 56.844 → 59.927 | 2336 |
| ten | 0.000 → 0.000 | 0.000 → 0.000 | 0.000 → 0.000 | 3.947 → 3.740 | 23.634 → 22.281 | 499 |

Hit preparation improved in all 12 affected process pairs. Membership cost
rose as the check also saved the IDs. The three affected durable statement
medians were slower in separate builds, particularly alternating deletes.
The ID-only control also slowed despite bypassing this path.

A temporary release harness therefore compared retaining the verified map
and reusing the vector in one binary. It alternated the first arm on 20
identical fresh-copy pairs per workload with recording off. The baseline
arm used the original map lookups and skipped ID vector allocation and
population. Positive paired savings favor the vector. This comparison
isolates the two paths within the candidate build.

| Delete | Map ms | Vector ms | Median paired saving ms | Vector faster |
| --- | ---: | ---: | ---: | ---: |
| half | 56.211 | 54.850 | +1.083 | 12/20 |
| alternating | 63.291 | 61.760 | +0.211 | 10/20 |
| all | 66.544 | 68.445 | -2.244 | 9/20 |
| all-no-bucket | 75.315 | 75.408 | -1.190 | 9/20 |
| ten | 27.402 | 26.065 | -0.283 | 8/20 |

All 100 paired results and final database files matched. Reopen checks
covered row contents, IDs, counters, postings, checksums and empty WAL.
Separate builds also matched frame and WAL byte counts, page counts, merges,
leaf decodes and verified posting counts. Raw WAL contents were not compared.

Keep the change for reduced retained data and lower preparation costs.
Summing the three disjoint recorded phases (map construction, membership,
hit preparation) within each sample gives medians of 2.652 → 2.331 ms
for half, 2.784 → 2.194 ms for alternating and 3.862 → 2.985 ms for all.
That sum improved in 11 of 12 affected process pairs. It excludes map
destruction and other index work. Durable latency remains inconclusive,
with delete-all slower in both comparisons. No end-to-end gain is claimed.

## Milestone 106 — Avoid repeated survivor scans during batch heap release

On aad513f, the first survey of 100,000 rows showed a 4.49 ms median
heap release phase for DELETE WHERE id < 50000. Repacking and rebuilding
the indexes took 0.17 ms and releasing old index pages took 0.24 ms.
The batch already collects every page referenced by a surviving row,
including rows of other tables. The old release loop then searched all
retained links again for every candidate page. A contiguous partial delete
can have many empty pages and many retained rows at the same time.

The batch now relies on the existing survivor set. Link patching and
catalog updates do not relocate surviving rows. Release still deduplicates
page IDs, loads each candidate and checks its ID and heap type. Other
callers still check the snapshot for live references. B-tree changes are
test timers only. Page encoding, WAL and recovery logic are unchanged.

Run `cargo test --release --locked --lib profile_milestone106 -- --ignored --nocapture`
with RUSTDB_SUSPEND_SYNC unset. Each pair alternates the starting path
on fresh copies of the same 100,000-row database with two indexes. Both
paths warm up with COUNT. The reference forces the per-page link scan.
Setup, reopen and comparison are outside the timer. Times in ms show
reference → M106. Heap release uses six recorded pairs. Durable statement
medians and median paired savings use 20 separate recorder-off pairs.
Positive savings favor M106.

| Delete | Heap release | Durable statement | Paired saving | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| half | 4.536 → 0.752 | 49.941 → 45.854 | +4.098 | 20/20 |
| alternating | 0.208 → 0.207 | 55.844 → 55.868 | -0.062 | 10/20 |
| all | 1.099 → 1.081 | 57.667 → 57.542 | -0.977 | 7/20 |
| ten | 0.000 → 0.000 | 22.669 → 22.430 | +0.058 | 10/20 |

The contiguous half case deletes 49,999 rows. Its statement median fell
8.2% and the paired saving was positive in all 20 comparisons. Alternating
deletion keeps rows on the pages. Delete-all leaves no users to scan.
Neither showed a consistent benefit. Delete-all was slower in 13 pairs
despite similar aggregate medians. Ten-row heap release rounded to zero.

All 104 pairs matched final database bytes and reopened the expected rows
with valid checksums and an empty WAL. Recorded WAL lengths and frame
counts matched. A separate two-table regression forces failure after log
sync and compares WAL bytes, recovered rows and database bytes for partial,
alternating and complete deletion, checking the retained table count.

## Milestone 107 — Validate neighbor links without allocating row values

During an alternating delete, a surviving neighbor can be visited from
both sides. Reading its links previously copied the cell and materialized
all values, including owned text. The editor now borrows the page cell.
Both full and links-only reads use the same parser. The links-only mode
skips value storage but still checks the record header, value count,
tags, lengths, UTF-8, Boolean encoding and exact end of input. Other editor
operations using read_links also use this path. Page writes, patch order,
WAL and recovery logic are unchanged.

Run `cargo test --release --locked --lib profile_milestone107 -- --ignored --nocapture`
with RUSTDB_SUSPEND_SYNC unset. The test compares copied cells and owned
decoding with borrowed link reads in one binary on fresh 100,000-row
copies with two indexes. The first arm alternates. Both arms warm up with
COUNT. Setup, reopen and verification are outside the timer. The heap edit
phase includes all heap work on the batch. Phase times use six instrumented
pairs. Whole-statement times and paired savings use 20 separate recorder-off
pairs. Times in milliseconds show owned → borrowed. Positive paired savings
favor borrowed reads.

| Delete | Heap edit | Durable statement | Paired saving | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| half | 6.880 → 3.489 | 49.117 → 45.273 | +2.863 | 19/20 |
| alternating | 13.353 → 8.149 | 56.435 → 51.742 | +4.566 | 20/20 |
| all | 1.182 → 1.168 | 57.947 → 57.984 | +0.371 | 11/20 |
| ten | 0.650 → 0.652 | 23.292 → 23.697 | -0.608 | 9/20 |

Deleting 50,000 alternating rows reduced median heap editing by 39.0%
and durable statement time by 8.3%. The contiguous half case deletes
49,999 rows and repeatedly patches the first survivor after the deleted
range. Its statement median fell 7.8%. Delete-all skips doomed links.
Neither delete-all nor ten-row deletion showed a consistent improvement.

All 104 pairs produced equal database files, the expected reopened rows,
valid checksums and an empty WAL. Recorded WAL lengths and frame counts
matched. An injected failure after log sync also produced identical WAL
bytes, recovered rows and database files on two-table partial, alternating
and full deletes. Parser tests cover truncation, byte mutations, trailing
data, invalid UTF-8 and malformed Boolean payloads.

## Milestone 108 — Patch surviving neighbors once per batch

Batch deletion processes row positions in descending order. Previously,
each deletion in a contiguous range patched the same right survivor.
A survivor between two ranges was also patched from both sides.

At the first visit to a right survivor, the editor scans backward across
the deleted range to find the final predecessor. A survivor between two
ranges gets both final links on its first visit as the left neighbor of
the higher range. Each range is scanned at most once, using the existing
deletion marks. The first read still validates the record. Writes to
deleted cells on retained pages are preserved because clearing a slot leaves
its old payload bytes in the page. Free-page handling and index edits are
unchanged.

Run `cargo test --release --locked --lib profile_milestone108 -- --ignored --nocapture`
with RUSTDB_SUSPEND_SYNC unset. A test guard restores M107's repeated
patches. Each pair alternates which path runs first on fresh copies of
a 100,000-row database with two indexes. Both paths warm up with COUNT.
Setup, reopening and verification are outside the timer. Heap editing
uses six recorded pairs. The durable statement medians and median paired
savings use 20 separate recorder-off pairs. Times in ms show repeated
patches → M108. Positive paired savings favor M108.

| Delete | Heap edit | Durable statement | Paired saving | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| half | 3.512 → 1.488 | 44.167 → 42.010 | +2.297 | 17/20 |
| alternating | 8.000 → 5.151 | 49.910 → 46.695 | +3.114 | 19/20 |
| all | 1.336 → 1.365 | 57.240 → 56.656 | +0.620 | 13/20 |
| ten | 0.632 → 0.628 | 22.981 → 22.830 | +0.740 | 13/20 |

Alternating deletion reduced median heap editing by 35.6% and durable
statement time by 6.4%. Deleting the first 49,999 rows reduced the
statement median by 4.9%. The ten-row and delete-all controls showed
little change in heap work, so no speedup is claimed for those cases.

All 104 pairs produced identical database files, expected reopened rows,
valid checksums and an empty WAL. Recorded frame counts and WAL lengths
matched. The two-table recovery regression injects failure after WAL sync
and compares WAL bytes, recovered rows and final database bytes across
five deletion patterns, including separated runs and a long interior range.

## Milestone 109 — Decode bulk-delete index keys without owned rows

Batch deletion previously copied the cell and decoded an owned row for
every deleted record. The editor now reads the page cell directly. A
single buffer reused across the batch holds one integer, NULL or other
marker per field. This avoids copying strings and supports repeated or
out-of-order index ordinals. Tables without indexes use the validation-only
link reader. The full parser still checks every field, including UTF-8 and
Boolean encoding, before any ordinal checks in catalog order. Index errors
and the mapping of malformed records to corrupt pages are unchanged.

Run `cargo test --release --locked --lib profile_milestone109 -- --ignored --nocapture`
with RUSTDB_SUSPEND_SYNC unset. The test guard restores the copied-cell,
owned-row approach in the same binary. Both paths use the shared parser.
Each pair alternates the starting version on fresh copies of 100,000 rows
with two indexes and a COUNT warmup. Setup and verification are outside the
timer. Decode includes batch setup and posting collection. Six recorded
pairs measure this phase. Twenty separate recorder-off pairs measure durable
statement medians and median paired savings. Times in ms show owned →
projected. Positive savings favor projection.

| Delete | Decode | Durable statement | Paired saving | Faster pairs |
| --- | ---: | ---: | ---: | ---: |
| half | 4.890 → 2.331 | 43.259 → 42.160 | +1.877 | 14/20 |
| alternating | 5.232 → 2.694 | 50.790 → 47.653 | +3.228 | 20/20 |
| all | 9.738 → 4.550 | 58.347 → 52.528 | +5.635 | 20/20 |
| ten | 0.065 → 0.066 | 23.814 → 24.429 | -0.441 | 7/20 |

These results use the isolated run. A preliminary run overlapped with
local tests and was excluded from latency estimates. In isolation the
delete-all decode phase fell 53.3% and durable time fell 10.0%.
Alternating deletes improved 6.2% end to end. Both won 20/20 pairs.
Half improved in 14 pairs. Ten-row deletion was slower in 13 pairs
with essentially flat decoding time. No small-delete gain is claimed.

All 104 isolated pairs produced identical final database files, expected
reopened rows, valid checksums and an empty WAL. Recorded WAL lengths
and frame counts matched. Five post-log-sync failure cases also matched
WAL bytes, recovered rows and database bytes. Focused tests cover NULL,
integer extremes, wrong types, missing ordinals, truncated inputs,
invalid UTF-8 in an unindexed field and reuse after failed parsing.
Page formats, mutation order, WAL and recovery rules are unchanged.

## Milestone 110 — Cumulative survey and small-delete costs

Compare M100 (e48980b) with M109 (c0b8584) on the same Apple M5 using
Rust 1.100.0. This milestone changes tests and documentation only.
Run `cargo test --release --locked --lib profile_milestone100 -- --ignored --nocapture`
and repeat with `profile_milestone110` for the small-delete survey.
Apply the M110 executor test diff to M100 to enable the new cases.
Leave RUSTDB_SUSPEND_SYNC unset. The first broad M100 run used the original
test before applying the extra cases. Production code was unchanged in both
builds. Broad survey order was M100, M109, M109, M100. Small-delete order
was M109, M100, M100, M109 between the two broad passes.

Each table cell uses ten recorder-off samples across two processes.
Each process also runs five instrumented copies for diagnostics. All
3,960 statements use fresh copies. Queries warm up with the same SQL,
writes with COUNT. Only statement execution is timed. The harness checks
independent results, unchanged read files and reopened write state including
IDs, index postings, checksums and cleared WAL. No-bucket controls drop the
secondary index before warmup. They keep the ID index. Fsync remains enabled.

### Broad survey

Medians in ms. Positive percentages indicate lower latency at 100k.
Small differences, especially for microsecond queries and sync-heavy
writes, are sensitive to machine and filesystem noise.

| Workload | 1k M100 | 1k M109 | 10k M100 | 10k M109 | 100k M100 | 100k M109 | Reduction |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| select-index | 0.0107 | 0.0172 | 0.0076 | 0.0080 | 0.0077 | 0.0071 | +7.8% |
| select-range | 0.0119 | 0.0145 | 0.0092 | 0.0094 | 0.0105 | 0.0108 | -2.6% |
| select-scan | 0.0257 | 0.0279 | 0.1654 | 0.1653 | 1.7034 | 1.7195 | -0.9% |
| count | 0.0093 | 0.0098 | 0.0482 | 0.0500 | 0.4380 | 0.4327 | +1.2% |
| group | 0.0367 | 0.0383 | 0.3083 | 0.3065 | 3.0660 | 2.9413 | +4.1% |
| join | 0.0460 | 0.0463 | 0.3721 | 0.3784 | 3.8682 | 3.8106 | +1.5% |
| sort-limit | 0.0090 | 0.0089 | 0.0453 | 0.0433 | 0.5165 | 0.4918 | +4.8% |
| update-index | 13.3714 | 13.1412 | 13.3618 | 13.3116 | 13.6059 | 14.2366 | -4.6% |
| update-scan | 14.7063 | 14.9111 | 18.3033 | 18.4756 | 48.0041 | 43.9255 | +8.5% |
| insert-one | 12.5598 | 12.6026 | 13.8798 | 14.1010 | 14.6579 | 14.9355 | -1.9% |
| insert-batch | 13.1673 | 12.8483 | 13.6882 | 13.7026 | 14.7669 | 15.4115 | -4.4% |
| one | 12.6252 | 12.5858 | 14.0476 | 13.8722 | 17.6164 | 17.5088 | +0.6% |
| ten | 13.2053 | 13.5361 | 14.4935 | 14.3793 | 23.2321 | 24.4477 | -5.2% |
| ten-no-bucket | 13.8100 | 14.8793 | 14.8939 | 13.9066 | 19.8686 | 21.4767 | -8.1% |
| half | 13.6836 | 13.1046 | 17.8627 | 15.3455 | 61.2660 | 42.4587 | +30.7% |
| alternating | 13.4597 | 13.7112 | 18.2375 | 17.2925 | 69.0696 | 48.0304 | +30.5% |
| all | 13.9883 | 13.2738 | 17.7906 | 17.8733 | 75.1384 | 56.0226 | +25.4% |
| one-no-bucket | 13.2641 | 14.8165 | 13.8606 | 13.9054 | 17.4005 | 17.4732 | -0.4% |
| half-no-bucket | 15.8354 | 15.4268 | 17.9904 | 15.9516 | 50.7513 | 37.1738 | +26.8% |
| alternating-no-bucket | 15.8288 | 15.4136 | 18.0488 | 17.0029 | 63.8755 | 49.8709 | +21.9% |
| all-no-bucket | 14.3694 | 15.9931 | 18.2070 | 18.0704 | 63.4603 | 55.1158 | +13.1% |
| text-count | 0.0422 | 0.0408 | 0.1291 | 0.1476 | 1.1280 | 1.0973 | +2.7% |
| text-sort | 0.0733 | 0.0724 | 0.0707 | 0.0738 | 0.7591 | 0.7723 | -1.7% |
| text-group | 0.1368 | 0.1370 | 0.9311 | 0.9445 | 10.1911 | 10.4208 | -2.3% |
| distinct-bucket | 0.0411 | 0.0409 | 0.3047 | 0.3148 | 3.0907 | 3.0916 | 0.0% |
| join-count | 0.0416 | 0.0418 | 0.3185 | 0.3176 | 3.1615 | 3.1766 | -0.5% |
| join-group | 0.0675 | 0.0676 | 0.5374 | 0.5542 | 5.3420 | 5.4613 | -2.2% |
| null-count | 0.0102 | 0.0101 | 0.0564 | 0.0559 | 0.5814 | 0.6004 | -3.3% |
| group-having | 0.0385 | 0.0371 | 0.3105 | 0.3013 | 3.0389 | 2.9514 | +2.9% |

The three large two-index deletes improved in both passes at 100k rows.
Observed median reductions were 30.7% for half, 30.5% for alternating
and 25.4% for all. Sync times varied across runs. For example, delete-all
WAL sync medians were 9.79 and 6.20 ms. The entire difference cannot be
attributed to code. Recorded apply time also fell from 38.77 to 27.52 ms
for all, 31.81 to 16.11 ms for half and 36.25 to 22.47 ms for alternating.
Nested timers are diagnostic only. Scanned UPDATE remains expensive
at 43.93 ms, including a separately recorded 32.48 ms apply phase.
Text grouping remains the slowest read at 10.42 ms.

### Small deletes on 100,000 rows

The first four sizes start at ID 1. Middle uses IDs 50,001–50,010 and
last uses 99,991–100,000. Index time is the M109 recorded median in ms.
Bulk spans, WAL frame counts and lengths matched across both versions.

| Delete | M100 ms | M109 ms | Index ms | Bulk spans | Frames | WAL bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| one | 17.608 | 17.998 | 0.013 | 0 | 9 | 36996 |
| one-no-bucket | 17.440 | 17.424 | 0.015 | 0 | 9 | 36996 |
| two | 21.802 | 21.389 | 1.576 | 1 | 26 | 106696 |
| two-no-bucket | 21.565 | 20.960 | 2.299 | 1 | 20 | 82096 |
| five | 24.569 | 23.289 | 3.554 | 2 | 499 | 2045996 |
| five-no-bucket | 21.891 | 20.467 | 2.277 | 1 | 20 | 82096 |
| ten | 24.241 | 24.149 | 3.597 | 2 | 499 | 2045996 |
| ten-no-bucket | 21.448 | 21.417 | 2.314 | 1 | 20 | 82096 |
| middle-ten | 24.836 | 24.174 | 3.586 | 2 | 500 | 2050096 |
| middle-ten-no-bucket | 21.966 | 21.458 | 2.271 | 1 | 20 | 82096 |
| last-ten | 19.068 | 18.649 | 0.040 | 0 | 8 | 32896 |
| last-ten-no-bucket | 18.912 | 18.392 | 0.015 | 0 | 4 | 16496 |

The first ten took 5.2% longer in the broad survey but 0.4% less time
in the dedicated survey. The data do not establish a repeatable regression.
The first and middle ranges triggered two span rebuilds. The last ten
triggered none. With the bucket index the first five already wrote the
same 499 frames as the first ten. Removing that index before timing
reduced the first ten to 20 frames. This describes this fixture and its
initial tree occupancy. It does not predict successive deletes.

Next, profile repeated short deletes across different positions on one
connection. Track span frequency, latency, page reuse and cumulative WAL
bytes. M55's local rebuild experiment slowed repeated deletes despite
improving the first operation. Keep that experiment reverted and require
sustained measurements before choosing any production change.
