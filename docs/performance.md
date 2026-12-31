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
