"""Offline index experiment. Run directly with the isolated environment in docs/vector.md."""
import os
for name in ("OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "VECLIB_MAXIMUM_THREADS", "MKL_NUM_THREADS"):
    os.environ[name] = "2"

import json
from pathlib import Path
import resource
import sqlite3
import subprocess
import sys
import tempfile
from time import perf_counter

import numpy as np

D, K = 384, 30
MODES = ("exact", "float", "bits", "hnsw")


def samples(n, seed):
    rng = np.random.default_rng(seed)
    centers = np.random.default_rng(17).standard_normal((100, D), dtype="f")
    x = rng.standard_normal((n, D), dtype="f")
    for i in range(0, n, 1000):
        batch = x[i:i + 1000]
        batch += centers[rng.integers(100, size=len(batch))]
        batch /= np.linalg.norm(batch, axis=1, keepdims=True)
    return x


def graph():
    import hnswlib
    index = hnswlib.Index(space="ip", dim=D)
    index.set_num_threads(1)
    return index


def connect(path, vec=False):
    db = sqlite3.connect(path)
    db.enable_load_extension(True)
    if vec:
        import sqlite_vec
        sqlite_vec.load(db)
    db.load_extension(str(Path("dot.so").resolve()))
    db.enable_load_extension(False)
    return db


def insert(db, mode, rows, offset):
    if mode == "bits":
        rows = np.packbits(rows >= 0, axis=1)
    value = "vec_bit(?)" if mode == "bits" else "?"
    db.executemany(f"INSERT INTO items(rowid,bucket,v) VALUES(?,?,{value})",
                   ((i, i % 100, row.tobytes()) for i, row in enumerate(rows, offset)))


def build(mode, n, model="a", seed=42):
    rows = samples(n, seed)
    path = f"{model}-{mode}"
    start = perf_counter()
    if mode == "hnsw":
        index = graph()
        index.init_index(max_elements=n + 100, ef_construction=80, M=12, random_seed=42)
        index.add_items(rows, np.arange(n))
        index.save_index(path)
    else:
        db = connect(path, mode != "exact")
        if mode == "exact":
            db.execute("CREATE TABLE items(id INTEGER PRIMARY KEY,bucket INTEGER,v BLOB)")
            db.execute("CREATE INDEX eligible ON items(bucket)")
        else:
            kind = "bit" if mode == "bits" else "float"
            db.execute(f"CREATE VIRTUAL TABLE items USING vec0(bucket integer,v {kind}[384])")
        with db:
            insert(db, mode, rows, 0)
        db.close()
    return dict(build_s=perf_counter() - start, bytes=Path(path).stat().st_size)


def open_index(mode, model="a"):
    path = f"{model}-{mode}"
    if mode == "hnsw":
        index = graph()
        index.load_index(path)
        index.set_ef(100)
        return index
    db = connect(path, mode != "exact")
    if mode == "bits":
        db.execute("ATTACH ? AS source", (f"{model}-exact",))
    return db


def search(index, mode, q, bucket):
    if mode == "hnsw":
        eligible = None if bucket is None else lambda i: i % 100 == bucket
        labels, _ = index.knn_query(q, k=K, filter=eligible)
        return labels[0].tolist()

    params = dict(query=q.tobytes(), bucket=bucket)
    where = "" if bucket is None else " AND bucket=:bucket"
    order = " ORDER BY dot(v,:query) DESC,rowid DESC LIMIT 30"
    if mode == "exact":
        sql = "SELECT rowid FROM items WHERE 1" + where + order
    elif mode == "float":
        sql = "SELECT rowid FROM items WHERE v MATCH :query AND k=30" + where
    else:
        params["signs"] = np.packbits(q >= 0).tobytes()
        sql = ("SELECT rowid FROM source.items WHERE rowid IN ("
               "SELECT rowid FROM main.items WHERE v MATCH vec_bit(:signs) AND k=300"
               + where + ")" + order)
    return [i for i, in index.execute(sql, params)]


def measure(mode, n, filtered):
    queries = samples(22, 99)
    results, times = [], []
    start = perf_counter()
    index = open_index(mode)
    for j, q in enumerate(queries):
        bucket = j if filtered else None
        hits = search(index, mode, q, bucket)
        times.append((perf_counter() - start) * 1000)
        assert len(set(hits)) == len(hits) == K
        assert all(0 <= i < n and (not filtered or i % 100 == bucket) for i in hits)
        results.append(hits)
        start = perf_counter()
    truth = Path(f"truth-{filtered}")
    if mode == "exact":
        truth.write_text(json.dumps(results))
    overlap = [len(set(a).intersection(b)) for a, b in zip(results, json.loads(truth.read_text()))]
    warm = sorted(times[1:])
    return dict(filtered=filtered, cold=times[0], median=warm[10], p95=warm[19],
                recall=sum(overlap) / (len(results) * K))


def update(mode, n):
    rows = samples(100, 128)
    index = open_index(mode)
    start = perf_counter()
    if mode == "hnsw":
        for i in range(100):
            index.mark_deleted(i)
        index.add_items(rows, np.arange(n, n + 100))
        index.save_index(f"a-{mode}")
    else:
        with index:
            index.executemany("DELETE FROM items WHERE rowid=?", ((i,) for i in range(100)))
            insert(index, mode, rows, n)
        index.close()
    elapsed = (perf_counter() - start) * 1000
    del index
    index = open_index(mode)
    deleted = samples(1000, 42)  # Original first batch, including rows 0..99.
    for i in range(5):
        for bucket in (None, i):
            assert min(search(index, mode, deleted[i], bucket)) >= 100
            hits = search(index, mode, rows[i], bucket)
            assert n + i in hits and min(hits) >= 100
            assert all(bucket is None or j % 100 == bucket for j in hits)
    return dict(update_ms=elapsed)


def available(mode, model):
    if not Path(f"{model}-{mode}").is_file():
        mode = "exact"
    return mode, open_index(mode, model)


def replacement(n):
    # Old indexes still exist. A new model must not consult them even at the same width.
    build("exact", n, "b", 777)
    q = samples(1000, 777)[0]
    expected = search(open_index("exact", "b"), "exact", q, 0)
    assert expected[0] == 0 and 0 not in search(open_index("exact"), "exact", q, 0)
    for mode in MODES[1:]:
        selected, index = available(mode, "b")
        assert selected == "exact" and search(index, selected, q, 0) == expected
        build(mode, n, "b", 777)
        selected, index = available(mode, "b")
        assert selected == mode and 0 in search(index, selected, q, 0)
    return dict(replacement=True)


def run():
    script = Path(__file__).resolve()
    for n in (10000, 50000, 100000):
        with tempfile.TemporaryDirectory(dir=".") as root:
            subprocess.run(["cc", "-O3", "-ffp-contract=off", "-shared", "-fPIC",
                            *sys.argv[1:], str(script.with_name("dot.c")), "-o", "dot.so"],
                           cwd=root, check=True)

            def worker(action, mode="exact", filtered=False):
                subprocess.run([sys.executable, script, "--worker", action, mode, str(n),
                                str(int(filtered))], cwd=root, check=True)

            for mode in MODES:
                worker("build", mode)
                for filtered in (False, True):
                    worker("measure", mode, filtered)
            # Update the canonical data first, so reranking sees new vectors.
            for mode in MODES:
                worker("update", mode)
            if n == 10000:
                worker("replacement")


if __name__ == "__main__":
    if not __debug__ or sys.byteorder != "little":
        raise SystemExit("Requires assertions and little-endian floats")
    if sys.argv[1:2] == ["--worker"]:
        _, _, action, mode, size, flag = sys.argv
        n = int(size)
        result = {"build": lambda: build(mode, n),
                  "measure": lambda: measure(mode, n, bool(int(flag))),
                  "update": lambda: update(mode, n),
                  "replacement": lambda: replacement(n)}[action]()
        rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        print(json.dumps(dict(n=n, mode=mode, **result,
                              peak_mib=rss / (2**20 if sys.platform == "darwin" else 1024))))
    else:
        run()
