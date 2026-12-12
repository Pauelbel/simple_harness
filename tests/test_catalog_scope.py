import sqlite3
import unittest
from pathlib import Path

QUERY = (Path(__file__).resolve().parents[1] / "apps/src-tauri/src/catalog_scope.sql").read_text()


class CatalogScopeTest(unittest.TestCase):
    def test_only_matching_owner_decision_grants_this_run(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.executescript("""
            CREATE TABLE tasks(task_id,bot_id,chat_id,status);
            CREATE TABLE registered_chats(bot_id,chat_id);
            CREATE TABLE task_runs(id,task_id,attempt,status);
            CREATE TABLE permission_requests(run_id,decision);
            CREATE TABLE task_checkpoints(run_id,detail);
            INSERT INTO registered_chats VALUES ('a','c');
            INSERT INTO tasks VALUES ('t','a','c','running');
            INSERT INTO task_runs VALUES (1,'t',1,'waiting_permission'),(2,'t',2,'running');
        """)
        def read(bot="a", chat="c"):
            return db.execute(QUERY, ("t",bot,chat)).fetchone()
        self.assertIsNone(read())
        db.execute("INSERT INTO task_checkpoints VALUES(1,json_object('scope','search_published_skills','query','тест'))")
        db.execute("INSERT INTO permission_requests VALUES(1,'denied')")
        self.assertIsNone(read())
        db.execute("UPDATE permission_requests SET decision='approved'")
        self.assertEqual(read(), ("тест",))
        self.assertIsNone(read("b"))
        self.assertIsNone(read(chat="other"))
        db.execute("UPDATE task_runs SET attempt=3 WHERE id=2")
        self.assertIsNone(read())
        db.execute("UPDATE task_runs SET attempt=2 WHERE id=2")
        db.execute("UPDATE task_checkpoints SET detail='save_task_result'")
        self.assertIsNone(read())
