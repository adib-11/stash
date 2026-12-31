# Performance baseline, 31 December 2026

One run of `tests/performance.py` for [issue #45](https://github.com/adib-11/stash/issues/45). These are observations from a busy machine, not thresholds. Run it again on an idle machine before calibrating any limit.

| | |
|---|---|
| Hardware | Apple M5, 10 cores, 16 GB, on AC power |
| OS | macOS 27.3 (26C62) |
| Revision | 15d74fe plus the benchmark changes in this commit. Preference cleanup after app launches was added to the script after the run |
| Build | `--release --features tauri/custom-protocol`, unbundled binary |
| Browser | Chrome 159.0.8154.113, headless, 1340 × 860 |
| Model | None installed, no inference |
| Cache | Warm. The OS file cache was never purged |
| Machine state | Other cargo builds and tests were running. One-minute load average 3.0 to 7.7 |
| Samples | 21 after a warmup, except 10 warm launches and 600 scroll frames. p95 is nearest-rank, so for launches it is the maximum |

Every link is synthetic, has a 384-float vector and has one of eight generated 720 × 500 JPEG pictures averaging 61 KB as stored.

## Targets

| Target | Result | Evidence |
|---|---|---|
| Cold launch under 800 ms | Not measured | The file cache was not purged. The first launch with a new home took 704 ms at 10k and 493 ms at 100k, which is not a cold launch |
| Warm launch under 200 ms | **Missed** | p50 237 ms and p95 280 ms at 10k, 258 and 287 ms at 100k |
| Save feedback under 50 ms | Not measured | The storage part took at most 1.6 ms p95. The save dialog was not timed |
| Favorite under 16 ms | **Missed narrowly** | To the next painted frame: p95 14.0 to 17.2 ms with 48 cards, 33.4 ms with 100k cards loaded. The heart changes in the DOM within 0.6 ms p95. Chrome with mocked IPC |
| Cached previews under 100 ms | Met in Chrome | p95 at most 20.8 ms, no refetch. Not measured in the app |
| Keyword under 30 ms at 10k | Met | 3.1 ms p95, storage query only |
| Keyword under 100 ms at 100k | Met | 13.3 ms p95, storage query only |
| Warm semantic under 300 ms | **Missed from 50k** | The scan alone took 3.4 s p50 at 50k and 6.7 s at 100k. At 10k it took 125 ms, but embedding the query was not measured |
| 60 FPS scrolling | Met in Chrome | p95 16.8 ms, no frame over 25 ms in any run. Not measured in the app's WebKit view |
| Idle CPU below 0.5% | Met | 0.03% at 10k, 0.13% at 100k over 30 s, app and WebKit processes together |
| Memory below 150 MB without AI | Met by footprint, **missed by RSS** | Footprint 141 MB at 10k and 148 MB at 100k. RSS 164 and 161 MB. The issue does not say which one counts |
| Storage-only 10k import below 5 s | Met | 1.4 s for bookmarks without pictures. Restoring a 10k backup with pictures took 51.5 s |

## Storage

Milliseconds, p50 / p95.

| | 100 | 1k | 10k | 50k | 100k |
|---|---|---|---|---|---|
| Library page | 0.80 / 0.82 | 0.97 / 1.02 | 1.83 / 2.40 | 4.52 / 5.56 | 7.42 / 8.02 |
| Keyword page, 1% match | 0.09 / 0.10 | 0.42 / 0.43 | 3.02 / 3.15 | 6.57 / 10.80 | 12.06 / 13.25 |
| Semantic page, no model | 1.13 / 1.16 | 10.5 / 11.5 | 125 / 132 | 3403 / 3902 | 6748 / 7967 |
| 12 previews | 0.11 / 0.11 | 0.12 / 0.13 | 0.20 / 0.22 | 0.14 / 0.14 | 0.11 / 0.11 |
| Add command | 0.68 / 0.75 | 1.01 / 1.39 | 1.27 / 1.58 | 1.17 / 1.31 | 0.89 / 1.05 |
| Favorite command | 0.73 / 0.82 | 1.23 / 1.72 | 1.38 / 1.93 | 1.21 / 1.37 | 0.91 / 1.09 |
| Idle queue | 0.007 / 0.010 | 0.007 / 0.009 | 0.009 / 0.011 | 0.008 / 0.010 | 0.007 / 0.012 |
| Database size | 6.6 MB | 64.5 MB | 644 MB | 3.22 GB | 6.44 GB |
| Benchmark process peak RSS | 18.5 MB | 18.9 MB | 27.6 MB | 23.2 MB | 17.6 MB |
| Load average at start | 3.0 | 3.6 | 5.6 | 7.7 | 4.2 |

## Frontend

Milliseconds, p50 / p95. "48 cards" is what the app shows first. "All cards" is the state after using Show more to the end.

| | 100 | 1k | 10k | 50k | 100k |
|---|---|---|---|---|---|
| Scroll frame, 48 cards | 16.7 / 16.7 | 16.7 / 16.8 | 16.7 / 16.7 | 16.7 / 16.7 | 16.7 / 16.8 |
| Scroll frame, all cards | 16.7 / 16.7 | 16.7 / 16.8 | 16.7 / 16.8 | 16.7 / 16.8 | 16.7 / 16.7 |
| Favorite painted, 48 cards | 8.2 / 16.1 | 8.3 / 15.6 | 7.0 / 14.0 | 7.7 / 16.8 | 7.5 / 17.2 |
| Favorite painted, all cards | 8.2 / 15.1 | 6.9 / 15.5 | 8.6 / 15.9 | 12.1 / 16.5 | 28.4 / 33.4 |
| Cached previews, 48 cards | 17.3 / 19.0 | 16.9 / 18.9 | 16.9 / 18.9 | 16.7 / 19.7 | 16.4 / 18.9 |
| Cached previews, all cards | 17.2 / 19.6 | 16.4 / 19.5 | 16.8 / 19.4 | 16.7 / 20.8 | 17.8 / 20.2 |

## App

| | 10k | 100k |
|---|---|---|
| First launch with a new home | 704 ms | 493 ms |
| Warm launch p50 / p95 | 237 / 280 ms | 258 / 287 ms |
| Idle CPU over 30 s | 0.03% | 0.13% |
| Footprint, app / with WebKit | 34 / 141 MB | 36 / 148 MB |
| RSS, app / with WebKit | 91 / 164 MB | 91 / 161 MB |
| Load average | 6.0 | 5.8 |

Launch ends when the mounted interface makes its first backend call, before cards are drawn. It includes about 10 ms for `sandbox-exec`. Two short reruns with an empty library and only a few launches each, under a load average of about 6.5 or more, had medians of 307 and 418 ms, so this number appears to depend strongly on what else is running. Memory was read after 15 s and a 30 s idle period on the first page, without scrolling.

## Causes

- **Semantic search.** `Matches::nearest` (`src-tauri/src/library.rs:854`) reads every vector from `links`. The table declares `thumb` before `vec` (`src-tauri/src/main.rs:62`), so SQLite walks each picture's overflow pages to reach the vector. Reading the same 10k vectors took 188 ms with pictures and 12.8 ms after removing them. At 50k and above the file is also a large share of memory or bigger than it. See the follow-up below.
- **Restoring pictures.** `save` (`src-tauri/src/main.rs:379`) decodes, resizes and encodes every picture again. The same restore without pictures took 1.8 s instead of 51.5 s.
- **Warm launch.** Not isolated. Library size made little difference, so the time is probably process and WebKit startup, not storage.
- **Favorite.** With 48 cards the time is the wait for the next 60 Hz frame. With 100k cards loaded, the click also rebuilds the whole list before painting (`src/App.svelte:539` and the refresh at `src/App.svelte:221`). The mock's own JSON work was 16 to 20 ms of that in a separate run, so the app's share is smaller than the figure suggests.

## Not measured

Cold launch, save feedback in the interface, model inference, launch at 100, 1k and 50k, real captures, scrolling and clicks inside the app's own WebKit view, and any system other than this Mac.

## Follow-up: semantic search

The `vectors` table now holds a copy of every vector, kept current by triggers on `links`. Timed on the same Mac on the same day, still busy with other builds, with one-minute load averages from 5 to 19. Runs were not repeated, so treat the ratios as approximate.

| | 10k | 50k | 100k |
|---|---|---|---|
| Before, p50 / p95 | 89 / 99 ms | 2025 / 8367 ms | 11110 / 13572 ms |
| After, p50 / p95 | 21 / 23 ms | 87 / 109 ms | 137 / 296 ms |
| Database growth | 21 MB | 103 MB | 205 MB |
| One-time copy | 0.3 s | 8.9 s | 15.6 s |

The scan is under 300 ms at every size, but embedding the query is still not included. A covering index on `links(id,vec)` was tried first. It took 783 ms p50 at 100k and 468 MB, because a vector is too large to stay inside an index entry. Add and favorite commands showed no difference beyond noise in six alternating runs at 1k.
