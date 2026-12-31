# Local inference and power

**Settings → On-device AI** controls automatic summaries and search indexing. Pause persists across restarts and applies to running work. Choose **Pause background AI on battery power** to resume automatically on mains power. Otherwise background inference requests one CPU thread on battery and three on mains. This limits llama.cpp compute threads, not GPU or total system power. The OS power reading is cached for up to 20 seconds. Unknown power counts as mains.

Saving and keyword search work without either model. User-initiated searches and research requests stay available during a pause. Setup downloads follow network settings. Each engine exits after one request (up to eight embeddings or one summary), so no model process is kept idle.

Stash drains both output streams and checks active jobs at intervals up to 40 ms. On pause, timeout (30 seconds for embeddings, 120 for generation), or a change in model file size or modification time, it discards the result. An embedding crash or unparseable output gets one immediate retry. Failed background calls leave the links queued. The scheduler backs off that model for 30 seconds while allowing other work. A recurring failure on the newest item can delay older items for that model. File stamps cannot detect replacements that preserve both size and timestamp. Use setup for the supported model versions.

## Resident process experiment

From the [original experiment checkout](https://github.com/adib-11/stash/tree/4ec1e14788fbd95c001466832e48f4f4c4b6d38c), run `python3 tests/inference.py /path/to/models` on a POSIX host with `bge.gguf`, `qwen.gguf` and llama.cpp's embedding, completion and server binaries on PATH. No library data is read. The experiment uses synthetic text and a private Unix socket in a temporary directory, with network downloads, the server UI and prompt caching disabled.

One run on Apple M5, macOS 27.3, llama.cpp b12359, three CPU threads, default GPU offload for Qwen and CPU for BGE. Other builds were active. Times include process start and first inference in the first column. The file cache was not flushed.

| Indexing engine | First result (ms) | Items/s | Search median / max (ms) | Index peak RSS (MiB) |
| --- | ---: | ---: | ---: | ---: |
| BGE command | 142 | 47.38 | 136.6 / 139.4 | 192.2 |
| BGE resident | 144 | 312.19 | 18.6 / 22.4 | 160.4 |
| Qwen command | 870 | 0.96 | 148.4 / 158.3 | 1421.1 |
| Qwen resident | 887 | 1.62 | 2.8 / 4.6 | 1470.6 |

After warmup, each trial submits 16 batches of eight embeddings or four individual summaries. A BGE query starts 5 ms after submitting each job. The resident BGE server shares one slot between queries and indexing. During resident Qwen inference a separate resident BGE server handles search. The command variant launches a fresh BGE command for each query. Search times measure query embedding only. Throughput includes waiting for both jobs. RSS samples the indexing process roughly every 20 ms, excludes separate query processes and may miss short peaks. The script checks vector dimensions and nonempty completions. It does not score summary quality or include SQLite, UI, scheduler delays or production watchdog overhead.

Resident BGE merits a follow-up for bulk indexing. The shipped pair of command-line engines already unloads immediately, has no socket and works across all three desktop OS families. Keep it until a resident worker has a portable private transport, a bounded idle lifetime and equivalent cancellation, failure and model-swap tests. Qwen's roughly 1.4 GiB process makes idle residency particularly expensive. These numbers do not establish battery life or performance on other systems.
