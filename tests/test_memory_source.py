import json
import sqlite3
import unittest
from pathlib import Path

QUERY = (Path(__file__).resolve().parents[1] / "apps/src-tauri/src/memory_source.sql").read_text()


class MemorySourceTest(unittest.TestCase):
    def test_registered_evidence_and_abstention(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.executescript("""
            CREATE TABLE tasks(task_id,bot_id,chat_id,request_id,status,message);
            CREATE TABLE registered_chats(bot_id,chat_id);
            CREATE TABLE text_progress(task_id,result);
            CREATE TABLE host_effects(task_id,step,status);
            INSERT INTO registered_chats VALUES ('a','1'),('b','2');
            INSERT INTO tasks VALUES ('t','a','1','r','completed','[]');
            INSERT INTO text_progress VALUES ('t','unverified model claim');
        """)
        def source(bot="a", chat="1", saved=False):
            return db.execute(QUERY, (bot, chat, "r", saved)).fetchone()

        def message(role, content):
            db.execute("UPDATE tasks SET message=?", (json.dumps([
                {"role":"user","content":"synthetic unrelated document"},
                {"role":role,"content":content}]),))

        for role, content in [("assistant","worked"), ("user",["document"]), ("user","я"*513)]:
            message(role, content)
            self.assertIsNone(source())
        declaration = "Мой редактор — Vim"
        message("user", declaration)
        self.assertEqual(source(), ("t", declaration))
        self.assertIsNone(source("b","2"))
        self.assertIsNone(source("b","1"))
        self.assertIsNone(source(saved=True))
        db.execute("INSERT INTO host_effects VALUES ('t','save_task_result','effect_unknown')")
        self.assertIsNone(source(saved=True))
        db.execute("UPDATE host_effects SET status='confirmed'")
        self.assertEqual(source(saved=True), ("t", declaration))
        db.execute("UPDATE tasks SET status='failed'")
        self.assertIsNone(source())
