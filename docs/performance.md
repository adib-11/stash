# Measuring library performance

Run a release build on an idle machine after npm ci and npm run build.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --release library_scale -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml --locked --release committed_saves_survive_interruption
```

The first command grows one temporary on-disk database through 100, 1k, 10k, 50k and 100k links. All are finished websites with short synthetic metadata, 25 collections, 10% favorites, a one-element placeholder vector and no images. One percent match the keyword. No models or network are involved. Each operation gets a warmup and 21 timed samples. Report median and nearest-rank p95 alongside hardware, OS, revision and database size. Insertion times cover only the newly added rows. The save measurement includes cleanup. The prior queue query forces a table scan to emulate the original schema.

An earlier run with slightly shorter metadata, on an Apple M5 running macOS: 50k rows used 30,908,416 bytes. Warm idle selection measured 6.54 µs median and 7.79 µs p95 versus 3.54 ms and 3.86 ms for the prior scan. At 100k the keyword query returning 1,000 rows took 2.00 ms median and 2.58 ms p95. These are reference observations.

The recovery test exits a child writer without unwinding after ten committed saves and a partial batch. It verifies the reopened library, full-text results and SQLite integrity. It uses a temporary directory.

## Pictures, the interface and the app

`tests/performance.py` runs the same storage benchmark once per size with generated pictures and full-size vectors, then times the built interface in headless Chrome with mocked IPC. It needs Python Playwright, Chrome and about 7 GB of free temporary space at 100k. It writes JSON with the hardware, OS, revision, load average, p50, p95, disk size and peak memory.

```sh
npm run build
python3 tests/performance.py results.json
```

On macOS it can also time launches, idle CPU and memory. Windows open and close about 11 times per size.

```sh
cargo build --manifest-path src-tauri/Cargo.toml --locked --release --features tauri/custom-protocol
python3 tests/performance.py results.json --app src-tauri/target/release/stash
```

The app gets a temporary home, starts offline and runs in a sandbox that denies access to the real library. Use the built binary, not the installed app. Nothing enforces a threshold. See the [first baseline](performance-baseline.md) for results and known gaps.

### Navigation and loading, v0.7.0

Before and after on Apple M5, macOS 27.3 (26C62), headless Chrome 159.0.8154.113. Both builds started with all synthetic links loaded, scrolled 14,400 pixels in 360 animation frames and applied and cleared a kind filter ten times after two warmups. The filter kept 10% of the links. Times run from the filter click handler to the first animation frame with the new count and cards. The baseline is `294ed61`.

| Library | Scroll frame p95, before → after | Apply filter p95 | Clear filter p95 |
| ---: | ---: | ---: | ---: |
| 10,000 | 16.8 → 16.8 ms | 16.9 → 17.4 ms | 16.8 → 17.4 ms |
| 100,000 | 16.8 → 16.7 ms | 27.4 → 21.3 ms | 77.4 → 76.8 ms |

None of the measured scroll frames exceeded 25 ms. The small differences are within the variability of a single run. Clearing the filter on an already fully loaded 100k library still takes about 70 ms at the median in this mock. Normal views load 48 cards per page. These timings cover the browser, mocked IPC and JSON handling. Native database and model times are outside the measurement.

## Preview budgets

```sh
STASH_PHOTO=4000 cargo test --manifest-path src-tauri/Cargo.toml --locked --release bench::preview_budgets -- --exact --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml --locked --release bench::browser_sessions -- --exact --ignored --nocapture
```

Both commands need macOS and use only a local mock server and temporary libraries. The second also needs Google Chrome. The first saves 60 links on different sites and runs each configuration in a new process. Pages take 300 ms, 10% take 3 s, 5% return HTTP 429 and 5% disconnect. Half of the pictures come from three shared hosts. Every picture is a 4000 × 3000 JPEG. Peak memory is the process footprint reported by `/usr/bin/time -l`. Set `STASH_CONFIGS` to choose other values.

Results on an Apple M5 with 10 cores, 16 GB and macOS, on AC power. Other work was running, so small differences are noise. Cells with two values come from two runs. All runs stored the 54 pictures that were available.

| Pages | Downloads | Decoders | Links/s | Peak MiB |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 4 | 1 | 0.86 | 54 |
| 4 | 1 | 1 | 1.82 | 54 |
| 4 | 2 | 1 | 2.93 | 58 |
| **4** | **4** | **1** | 3.05, 3.01 | 54, 59 |
| 8 | 4 | 1 | 4.72, 4.72 | 59, 58 |
| 12 | 2 | 1 | 3.54 | 61 |
| 12 | 4 | 1 | 6.13, 6.02 | 62, 62 |
| 12 | 8 | 1 | 6.35 | 67 |
| 12 | 8 | 2 | 6.36 | 103 |
| 12 | 8 | 4 | 6.43, 6.44 | 182, 180 |

Six mock pages in isolated Chrome 159 sessions, two runs. Memory adds the resident size of every Chrome process, so shared pages count more than once.

| Sessions | Pages/min | Peak MiB |
| ---: | ---: | ---: |
| **1** | 43.0, 43.0 | 877, 883 |
| 2 | 70.8, 78.6 | 1744, 1733 |
| 3 | 83.1, 82.4 | 2608, 2601 |

Bold rows are the defaults. More decoders cost memory without a useful gain. More than four downloads gain little. A second browser session is faster but doubles browser memory. More pages help, so Settings allows up to 12, but the default stays at four until real sites and networks are measured. The mock server has no bandwidth limit. The WebKit helper that macOS uses for previews refuses local addresses, so its memory and concurrency are not measured.

## Visual search quality

```sh
python3 tests/visual.py results.json
```

This draws 100 synthetic pages in Chrome (five typefaces, four layouts, five colors), indexes them with the real recognition helpers and runs 169 searches per configuration. Another 25 pages in known styles but with new words serve as example pictures. It takes about a minute after the build and uses a temporary folder. The appearance model needs macOS. Without it or an OCR engine, those passes are skipped.

One run on an Apple M5 with macOS 27.3. The top rows are the share of the first five results in the same style, where chance is 0.20 (0.25 for layout). The other rows are the share of searches with the right page in first place.

| Search | Everything | No screenshot text | No appearance model | Neither | 20% of captures missing |
| --- | --- | --- | --- | --- | --- |
| Picture, same typeface | 0.41 | 0.41 | 0.20 | 0.20 | 0.44 |
| Picture, same layout | 0.78 | 0.78 | 1.00 | 1.00 | 0.71 |
| Picture, same color | 0.98 | 0.98 | 1.00 | 1.00 | 0.74 |
| Described layout | 1.00 | 1.00 | 1.00 | 1.00 | 1.00 |
| Described type | 0.68 | 0.68 | 0.68 | 0.68 | 0.68 |
| Color, named or picked | 1.00 | 1.00 | 1.00 | 1.00 | 0.80 |
| Picture, exact style | 0.76 | 0.76 | 0.80 | 0.80 | 0.52 |
| Screenshot text | 0.96 | 0.00 | 0.96 | 0.00 | 0.76 |
| Color and one screenshot word | 0.96 | 0.16 | 0.96 | 0.16 | 0.76 |

The last three rows measure first place. The missing-capture case drops every fifth page, removing all white backgrounds. Indexing the 100 previews took 230 ms, plus 14.7 s for OCR and 9.1 s for appearance.

Compared with the earlier grid-only layout score combined with the macOS model, adding shape hints raised layout precision from 0.68 to 0.78 and exact-style first place from 0.68 to 0.76. Typeface precision dipped from 0.42 to 0.41. With the model off, exact-style first place fell from 0.84 to 0.80 (one of 25 queries).

These are estimates on four templates with large headings. Real photos, small text, object labels and other page designs remain unmeasured. A type description asks for a broad category such as serif or monospace. It does not identify the typeface.


## Library search relevance

Run the offline fixture with `cargo test --manifest-path src-tauri/Cargo.toml --locked labeled_relevance -- --nocapture`. The optional model test needs a local `llama-embedding` and the app's BGE model at `$STASH_TEST_DATA/local.adib.stash/bge.gguf`. Point that variable at a test folder and add `--include-ignored` after `--`. Neither test downloads a model.

The 48 hand-labeled queries cover exact matches, typos, explicit synonyms, indexed screenshots, saved articles, multilingual words, internal field names and five meaning-only queries. The test measures the share of wanted links in the top ten and the reciprocal rank of the first wanted link. A query looking for an internal field name scores one only when it returns no links.

On this fixture the 43 queries outside the meaning-only group scored 1.00 on both metrics with and without the model. All five meaning-only queries scored zero without the model and 1.00 with BGE Small English v1.5 Q8. These small examples also informed the ranking rules. They do not estimate quality on unseen libraries or measure how many unrelated links appear farther down the list.

The picture-backed storage benchmark also reports `hybrid page (no model)`. This combines a keyword matching 1% of the library with a synthetic 384-value vector. It includes ranking, deduplication, counts and card loading. It excludes query embedding, UI rendering, and searches in libraries containing OCR or article text.

## Vector indexes

See the [offline top-30 comparison](vector.md) for exact, sqlite-vec and HNSW retrieval at 10k–100k links.

## Scheduled backup and restore

On an Apple M5 with 16 GB RAM and macOS 27.3, a release build processed a 132 MiB Stash v0.5.0 library with 1,000 synthetic links. The captures were 16 JPEG crops of the repository's 1600 × 1027 app screenshot. Each row shows one process measured with `/usr/bin/time -l`.

| Operation | Wall time | Peak RSS | New archive |
| --- | ---: | ---: | ---: |
| Create and verify a full restore point | 0.95 s | 12.6 MiB | 88.8 MiB |
| Edit notes on 1% of links, then create and verify an increment | 1.07 s | 13.5 MiB | 0.89 MiB |
| Preview and restore that increment to an empty library | 6.64 s | 22.3 MiB | |

The increment was about 1% of the full archive size and still needed the full copy. The restore includes the review scan and database writes, without time spent waiting for user input. This fixture measures ordinary screenshot records. It contains no PDFs or rich offline copies.

To reproduce on another library, make a disposable directory with a copy of `library.sqlite` and its picture files if present. Build the test binary with `cargo test --manifest-path src-tauri/Cargo.toml --locked --release --features tauri/custom-protocol --no-run`. Set `STASH_BACKUP_BENCH_DIR` to the disposable directory. Run `snapshots::tests::measure_scheduled_backup --exact --ignored --nocapture` directly with the printed test binary once each with `STASH_BACKUP_BENCH_MODE=full`, `increment` and `restore` in that order. Use a fresh copy for each set because the benchmark edits notes and writes snapshots and a restored database.

Legacy JSON import keeps its parsed array in memory so the import uses the same records the user reviewed; peak memory grows with the file. A streaming version would need to keep the reviewed input stable across preview and import. Compressed backups already stream records and are preferable for large libraries.
