import sqlite3
import unittest
from pathlib import Path

SQL = (Path(__file__).resolve().parents[1] /
       "apps/src-tauri/src/catalog_memory_source.sql").read_text()


class CatalogMemorySourceTest(unittest.TestCase):
    def test_only_the_bound_confirmed_outcome_leaves_queue(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.executescript("""
            CREATE TABLE tasks(task_id,bot_id,chat_id,request_id,status);
            CREATE TABLE registered_chats(bot_id,chat_id);
            CREATE TABLE catalog_checkpoints(task_id,query,metadata);
            CREATE TABLE text_progress(task_id,result);
            CREATE TABLE task_runs(id,task_id);
            CREATE TABLE permission_requests(run_id,decision);
            CREATE TABLE task_checkpoints(run_id,detail);
            INSERT INTO registered_chats VALUES('a','1'),('b','2');
            INSERT INTO tasks VALUES('source','a','1','req','completed');
            INSERT INTO text_progress VALUES('source','private response');
            INSERT INTO task_runs VALUES(7,'source');
            INSERT INTO task_checkpoints VALUES(7,json_object('scope','search_published_skills','query','private'));
            INSERT INTO permission_requests VALUES(7,'denied');
        """)
        def read(bot='a', chat='1'):
            return db.execute(SQL,(bot,chat,'req')).fetchall()
        self.assertEqual(read(),[])
        db.execute("INSERT INTO catalog_checkpoints VALUES('source','private','[]')")
        self.assertEqual(read(),[])
        db.execute("UPDATE permission_requests SET decision='approved'")
        self.assertEqual(read(),[('source',0)])
        db.execute("""UPDATE catalog_checkpoints SET metadata='[{"description":"private"}]'""")
        self.assertEqual(read(),[('source',1)])
        self.assertEqual(read('b','2'),[])
        self.assertEqual(read('b','1'),[])
        db.execute("UPDATE tasks SET status='cancelled'")
        self.assertEqual(read(),[])
        db.execute("UPDATE tasks SET status='completed'")
        db.execute("UPDATE catalog_checkpoints SET query='other scope'")
        self.assertEqual(read(),[])
