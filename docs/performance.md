# Measuring library performance

Run a release build on an idle machine after npm ci and npm run build.

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --release library_scale -- --ignored --nocapture
cargo test --manifest-path src-tauri/Cargo.toml --locked --release committed_saves_survive_interruption
```

The first command grows one temporary on-disk database through 100, 1k, 10k, 50k and 100k links. All are finished websites with short synthetic metadata, 25 collections, 10% favorites, a one-element placeholder vector and no images. One percent match the keyword. No models or network are involved. Each operation gets a warmup and 21 timed samples. Report median and nearest-rank p95 alongside hardware, OS, revision and database size. Insertion times cover only the newly added rows. The save measurement includes cleanup. The prior queue query forces a table scan to emulate the original schema.

On an Apple M5 running macOS, 50k rows used 30,908,416 bytes. Warm idle selection measured 6.54 µs median and 7.79 µs p95 versus 3.54 ms and 3.86 ms for the prior scan. At 100k the keyword query returning 1,000 rows took 2.00 ms median and 2.58 ms p95. These are reference observations. Rendering, IPC, real captures, cold launches, model inference and process memory require separate measurements.

The recovery test exits a child writer without unwinding after ten committed saves and a partial batch. It verifies the reopened library, full-text results and SQLite integrity. It uses a temporary directory.
