# Vector index experiment (#50)

**Keep exact retrieval.** The fastest warm global search is not the fastest filtered
search. This is an isolated comparison, not a new runtime, migration or benchmark
of the complete Stash query path.

## Reproduce the archived run

The completed experiment is preserved in [its original checkout](https://github.com/adib-11/stash/tree/c4ff0fa7a5909271ec06b8f9d9565af9e51e8865). Run the commands below from that checkout.

On a little-endian Mac with Homebrew Python 3.11 (SQLite extension loading enabled),
SQLite headers, command line tools and uv, from the repository root:

```sh
uv venv --python python3.11 .venv
MAKEFLAGS=-j2 UV_CONCURRENT_BUILDS=1 uv pip install numpy==2.2.6 sqlite-vec==0.1.6 hnswlib==0.8.0
.venv/bin/python tests/vector/run.py -I"$(brew --prefix sqlite)/include" > .venv/results.jsonl
```

Only setup needs network access. The run compiles a local SQL function, creates
temporary files under the working directory and emits one JSON record per worker.
Allow 1 GiB free disk. No models, private data, services or app build. Workers run
serially; numerical thread pools are capped at two, HNSW at one for repeatability.

Data: normalized 384-dimensional float32 vectors, Gaussian noise around 100
shared random centers. Seeds 17 (centers), 42 (rows), 99 (independent queries).
Each query runs globally and with one rotating bucket (ID modulo 100, exactly 1%
eligible). Filters apply **before** top-30 selection:

- **Exact**: indexed bucket, SQLite BLOBs, scalar C float dot product matching
  `library.rs` accumulation and descending ID tie-break. SQL orders and limits
  rather than Rust maintaining a 30-element buffer. A proxy, not app latency.
- **Float**: sqlite-vec vec0 float32, exhaustive L2 on unit vectors, metadata filter.
- **Bits**: vec0 sign bits, Hamming top 300 with the same metadata filter, then
  exact dot reranking from the original database. At 10k filtered, all 100
  eligible rows fit the shortlist.
- **HNSW**: hnswlib inner product, M=12, construction ef=80, query ef=100,
  seed 42. The Python eligibility callback adds overhead; it does not represent
  a native bitmap filter.

## Reference run

Apple M5, 16 GiB, macOS 27.3, Python 3.11.17, SQLite 3.54.1, base c216882.
No CPU isolation. Recall is mean ID overlap with the exact 30 over 22 queries,
not semantic relevance. Each latency cell is **first / warm median / warm p95**
in ms. First is one fresh worker opening/loading the index and searching, not
a flushed OS disk cache or interpreter startup. Warm uses 21 different queries,
nearest-rank percentiles. Peak RSS in MiB includes the interpreter and libraries.

| Links | Method | Recall all | All ms | RSS | Recall 1% | 1% ms | RSS |
|---:|:---|---:|---:|---:|---:|---:|---:|
| 10k | Exact | 1.000 | 5.53 / 4.56 / 4.77 | 35 | 1.000 | 0.83 / 0.06 / 0.14 | 35 |
| 10k | Float | 1.000 | 3.79 / 1.89 / 1.95 | 34 | 1.000 | 3.71 / 1.75 / 1.98 | 34 |
| 10k | Bits | 1.000 | 3.81 / 2.13 / 2.20 | 35 | 1.000 | 1.97 / 0.23 / 0.30 | 35 |
| 10k | HNSW | 1.000 | 15.33 / 0.11 / 0.16 | 53 | 1.000 | 18.79 / 3.02 / 3.05 | 53 |
| 50k | Exact | 1.000 | 24.53 / 23.28 / 23.81 | 35 | 1.000 | 1.43 / 0.45 / 0.55 | 35 |
| 50k | Float | 1.000 | 12.17 / 10.05 / 10.77 | 34 | 1.000 | 11.36 / 9.20 / 9.43 | 34 |
| 50k | Bits | 0.935 | 11.48 / 9.41 / 9.60 | 35 | 0.964 | 3.12 / 1.14 / 1.26 | 35 |
| 50k | HNSW | 0.994 | 73.56 / 0.13 / 0.20 | 121 | 0.980 | 82.62 / 8.62 / 9.17 | 121 |
| 100k | Exact | 1.000 | 48.05 / 46.89 / 47.61 | 35 | 1.000 | 2.04 / 0.93 / 1.15 | 35 |
| 100k | Float | 1.000 | 22.64 / 20.56 / 21.63 | 34 | 1.000 | 20.73 / 18.43 / 19.02 | 34 |
| 100k | Bits | 0.777 | 20.57 / 18.50 / 18.67 | 35 | 0.915 | 3.96 / 1.95 / 2.01 | 35 |
| 100k | HNSW | 0.967 | 144.55 / 0.19 / 0.30 | 206 | 0.958 | 155.93 / 10.47 / 11.41 | 205 |

File size after build; peak build RSS includes generated rows. Build includes
persistence but excludes fixture generation. Update is a single batch of 100
deletions and 100 new IDs on an open index, SQLite transaction vs HNSW
tombstones and a full snapshot write (not equivalent crash guarantees).
Candidate costs exclude maintaining the canonical Exact file. Add it for
reranking or offline fallback.

| Links | Method | File MiB | Build s | Build RSS | Update ms |
|---:|:---|---:|---:|---:|---:|
| 10k | Exact | 19.7 | 0.163 | 51 | 2.85 |
| 10k | Float | 15.4 | 0.069 | 52 | 3.53 |
| 10k | Bits | 0.8 | 0.025 | 54 | 1.88 |
| 10k | HNSW | 15.8 | 1.559 | 68 | 21.21 |
| 50k | Exact | 98.4 | 0.289 | 110 | 4.84 |
| 50k | Float | 75.1 | 0.363 | 110 | 3.56 |
| 50k | Bits | 3.8 | 0.120 | 131 | 1.90 |
| 50k | HNSW | 78.8 | 8.018 | 195 | 40.11 |
| 100k | Exact | 196.8 | 0.446 | 183 | 12.94 |
| 100k | Float | 150.2 | 0.606 | 183 | 5.75 |
| 100k | Bits | 7.6 | 0.234 | 225 | 3.57 |
| 100k | HNSW | 157.6 | 20.926 | 354 | 105.67 |

## Checks and decision

All measured queries returned 30 distinct eligible IDs. After reopening each
updated index, searches using both deleted and newly added vectors (five of
each, with and without filters) excluded deleted IDs and found the new self
matches. At 10k, a same-width replacement fixture used a separate model key
while stale indexes remained on disk. Each missing secondary index routed to
the new exact store offline and matched its filtered top 30; after rebuilding,
each found the replacement self match. These are harness checks, not app
migration or crash tests.

At 100k HNSW cut the global warm median from 46.89 to 0.19 ms, but lost
about one result per 30, needed 206 MiB peak query RSS and took 144.55 ms
for the first query. At 1% eligibility the exact median was 0.93 ms versus
10.47 ms for HNSW. Float retained recall but did more work on selective
queries; sign reranking missed over a fifth of global neighbors.

Before considering even a global-only index, repeat with real embeddings and
Stash's native filter and ranking paths, sweep index settings and selectivity,
and test concurrent edits, interrupted rebuilds, corrupt or unavailable
extensions, and packaging across platforms. One synthetic distribution and
one machine cannot establish a production crossover.
