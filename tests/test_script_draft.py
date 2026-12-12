"""Exercise the SQL used by both host commands against an on-disk fixture."""
import re
import sqlite3
import tempfile
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parents[1] / "apps/src-tauri/src"
COMMANDS = (SRC / "script_draft.rs").read_text()
READ, SAVE = re.findall(r'const (?:READ|SAVE): &str = "([^"]+)";', COMMANDS)


class ScriptDraftTest(unittest.TestCase):
    def test_owner_binding_size_and_reopen(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "fixture.sqlite"
            db = sqlite3.connect(path)
            db.executescript("""
                CREATE TABLE registered_bots(bot_id TEXT PRIMARY KEY);
                CREATE TABLE registered_chats(bot_id TEXT, chat_id TEXT PRIMARY KEY);
                INSERT INTO registered_bots VALUES ('a'),('b');
                INSERT INTO registered_chats VALUES ('a','1'),('b','2');
            """)
            db.executescript((SRC / "script_draft.sql").read_text())
            body = "# synthetic draft\n" * 10
            self.assertEqual(db.execute(SAVE, ("a", "1", body)).rowcount, 1)
            self.assertEqual(db.execute(SAVE, ("a", "2", "foreign")).rowcount, 0)
            for invalid in ("я" * 8193, "bad\0text"):
                with self.assertRaises(sqlite3.IntegrityError):
                    db.execute(SAVE, ("a", "1", invalid))
            db.commit()
            db.close()
            db = sqlite3.connect(path)
            try:
                self.assertEqual(db.execute(READ, ("a", "1")).fetchone(), (body,))
                self.assertEqual(db.execute(READ, ("b", "2")).fetchone(), ("",))
                self.assertIsNone(db.execute(READ, ("a", "2")).fetchone())
            finally:
                db.close()
