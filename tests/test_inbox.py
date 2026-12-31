"""Exercise the shared mobile inbox contract with real SQLite files."""
from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory
import unittest


SCHEMA = (Path(__file__).resolve().parents[1] / "mobile/inbox.sql").read_text()
LINK = ("s1", "", "read later", "link", "https://example.test/", None)
PHOTO = ("s2", "photos", "", "image", None, bytes(range(256)) * 4096)
SAVE = "INSERT INTO enqueue(token,collection,note,kind,url,original) VALUES (?,?,?,?,?,?)"
ACK = "INSERT INTO receipt(version,library,device,token,counter,collection,kind) VALUES (?,?,?,?,?,?,?)"
RECEIPT = (1, "library", "phone", "s2", 2, "photos", "image")


class InboxTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / "inbox.sqlite"
        self.db = self.connect()
        self.addCleanup(lambda: self.db.close())
        self.db.executescript(SCHEMA)
        self.db.execute("INSERT INTO writer(singleton,library,device) VALUES(1,'library','phone')")
        self.db.execute("INSERT INTO allowed VALUES (''), ('photos')")

    def connect(self):
        db = sqlite3.connect(self.path, isolation_level=None, timeout=0)
        db.execute("PRAGMA synchronous=FULL")
        return db

    def restart(self):
        self.db.close()
        self.db = self.connect()

    def pending(self):
        return self.db.execute(
            "SELECT token,counter FROM inbox WHERE state='queued' ORDER BY counter"
        ).fetchall()

    def photo(self, state, reason=None):
        row = self.db.execute(
            "SELECT token,collection,note,kind,url,original,state,reason FROM inbox WHERE token='s2'"
        ).fetchone()
        self.assertEqual(row, (*PHOTO, state, reason))

    def test_abandoned_transaction_and_competing_writer(self):
        self.db.execute("UPDATE writer SET clock = 16")
        self.db.execute("BEGIN IMMEDIATE")
        self.db.execute(SAVE, LINK)
        other = self.connect()
        self.addCleanup(other.close)
        with self.assertRaises(sqlite3.OperationalError):
            other.execute(SAVE, LINK)
        self.restart()  # No commit. Neither the capture nor its revision can survive.
        self.assertEqual(self.pending(), [])
        other.execute(SAVE, LINK)
        self.db.execute(SAVE, LINK)
        self.assertEqual(self.pending(), [("s1", 17)])
        self.assertEqual(self.db.execute("SELECT * FROM enqueue").fetchone(), LINK)

    def test_invalid_payloads_and_id_collision_do_not_advance_clock(self):
        self.db.execute(SAVE, LINK)
        for bad in [
            (*LINK[:2], "different", *LINK[3:]), (*PHOTO[:-1], b""),
            (*PHOTO[:-1], "filename"), (*LINK[:-2], None, None),
            (*LINK[:-2], "file:///secret", None), (*PHOTO[:-2], LINK[4], PHOTO[5]),
        ]:
            with self.assertRaises(sqlite3.IntegrityError):
                self.db.execute(SAVE, bad)
        self.db.execute(SAVE, PHOTO)
        self.assertEqual(self.pending(), [("s1", 1), ("s2", 2)])
        self.db.execute("UPDATE writer SET clock=9007199254740991")
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(SAVE, ("new", *LINK[1:]))

    def test_storage_full(self):
        pages = self.db.execute("PRAGMA page_count").fetchone()[0]
        self.db.execute(f"PRAGMA max_page_count={pages}")
        with self.assertRaisesRegex(sqlite3.OperationalError, "full"):
            self.db.execute(SAVE, PHOTO)
        self.restart()
        self.assertEqual(self.pending(), [])
        self.db.execute(SAVE, PHOTO)
        self.assertEqual(self.pending(), [("s2", 1)])

    def test_lost_ack_retry_and_compatible_receipt(self):
        self.db.execute(SAVE, LINK)
        self.db.execute(SAVE, PHOTO)
        self.restart()
        self.db.execute(SAVE, PHOTO)
        self.assertEqual(self.pending(), [("s1", 1), ("s2", 2)])
        self.db.execute("UPDATE captures SET failure='network' WHERE token='s2' AND delivered=0")
        self.restart()
        self.photo("failed", "network")
        self.db.execute("UPDATE captures SET failure=NULL WHERE token='s2' AND delivered=0")
        self.photo("queued")
        for i, wrong in enumerate((2, "other", "tablet", "s1", 1, "", "link")):
            with self.assertRaises(sqlite3.IntegrityError):
                self.db.execute(ACK, (*RECEIPT[:i], wrong, *RECEIPT[i + 1:]))
        self.photo("queued")
        self.db.execute(ACK, RECEIPT)
        self.restart()
        self.db.execute(ACK, RECEIPT)
        self.db.execute(SAVE, PHOTO)
        self.photo("delivered")
        self.assertEqual(self.pending(), [("s1", 1)])

    def test_exclusion_and_revocation_stop_delivery_without_discarding_data(self):
        self.db.execute(SAVE, LINK)
        self.db.execute(SAVE, PHOTO)
        self.db.execute("DELETE FROM allowed WHERE collection='photos'")
        self.photo("failed", "excluded")
        self.assertEqual(self.pending(), [("s1", 1)])
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(ACK, RECEIPT)
        self.db.execute("INSERT INTO allowed VALUES ('photos')")
        self.photo("queued")
        self.db.execute("UPDATE writer SET revoked=1")
        self.restart()
        self.assertEqual(self.pending(), [])
        self.photo("failed", "revoked")
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("UPDATE writer SET revoked=0")
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(SAVE, ("new", *LINK[1:]))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(ACK, RECEIPT)
