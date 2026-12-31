# Preview storage

Schema 6 stores each distinct set of JPEGs in one file in `library.pictures`. A SHA-256 digest identifies and verifies the file. Two little-endian 32-bit offsets point to the medium and small images after the original JPEG. The original is the previously saved Stash preview, up to 720 × 500 pixels. This migration cannot recover a higher-resolution source. The live files are unencrypted.

A background worker processes one preview at a time, sharing the image decoder budget with capture. It limits JPEG dimensions to 720 × 500, requests an 8 MiB decoder allocation limit and caps the input data URI and output file at 2 MiB each. Unrecognized or oversized entries stay inline. The worker honors preview pause and battery settings. Paused previews and newly saved links remain readable from SQLite.

Each migration records a cleanup candidate and writes and syncs a temporary file. Under the database writer lock, it checks that the bookmark still has the same picture, publishes the file and commits the reference. A failed write leaves the inline JPEG in place. A crash after publication and before commit leaves a cleanup candidate. Cleanup checks active links and Trash under the same lock. Deleting a copy from Trash cannot remove an image still in use. SQLite can reuse the freed pages. Disk use may increase when few images are shared, especially before database compaction.

Cards request up to 240 × 167, 480 × 334 or the original, using both layout dimensions and pixel density. Smaller originals can serve multiple sizes. The client keys its 128-entry, 16 MiB cache by ID, picture revision and size. Only the requested JPEG crosses the app bridge. Each disk lookup reads the entire bounded file to verify its digest. Board export, visual search, OCR and backups use the original JPEG. Plain and encrypted backups keep their existing format without any file references.

## Encoder comparison

Run `cargo test compare_encoders -- --ignored --nocapture` in `src-tauri`. With image 0.25.10 on Apple Silicon, the two smaller variants together used these byte counts.

| Synthetic fixture | JPEG quality 80 | Lossless WebP |
| --- | ---: | ---: |
| App icon | 20,539 | 72,442 |
| Textured gradient | 92,440 | 450,028 |

JPEG keeps the existing capture codec and uses fewer bytes on these two fixtures. The comparison covers the built-in lossless WebP encoder only. It does not measure equivalent perceptual quality, lossy WebP, or a representative collection of real pages.
