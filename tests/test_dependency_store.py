import json
import sqlite3
import tempfile
import unittest
from contextlib import closing
from pathlib import Path

from core.bots.dependency_plan import store_proposal
from dependency_store_fixture import verify


class DependencyStoreTest(unittest.TestCase):
    def test_competing_proposals_use_the_bound_task_snapshot(self):
        with tempfile.TemporaryDirectory() as tmp:
            data = Path(tmp)
            project = r"C:\Fixture\Project"
            with closing(sqlite3.connect(data / "bot-tasks.sqlite3")) as db, db:
                db.executescript("""
                    PRAGMA user_version=4;
                    CREATE TABLE registered_bots(bot_id PRIMARY KEY,primary_folder);
                    CREATE TABLE registered_chats(chat_id PRIMARY KEY,bot_id);
                    CREATE TABLE tasks(task_id PRIMARY KEY,bot_id,chat_id,snapshot,status);
                    CREATE TABLE permission_requests(id);
                    CREATE TABLE task_runs(id);
                    CREATE TABLE host_effects(id);
                """)
                schema = Path(__file__).resolve().parents[1] / "apps/src-tauri/src/task_dependency.sql"
                db.executescript(schema.read_text(encoding="utf-8"))
                for bot, mode in [("one", "automatic"), ("two", None)]:
                    chat, task = bot + "-chat", bot + "-task"
                    folder = project + bot
                    snapshot = {"primary_folder": folder}
                    if mode:
                        snapshot["dependency_mode"] = mode
                    db.execute("INSERT INTO registered_bots VALUES (?,?)", (bot, folder))
                    db.execute("INSERT INTO registered_chats VALUES (?,?)", (chat, bot))
                    db.execute("INSERT INTO tasks VALUES (?,?,?,?,'queued')",
                               (task, bot, chat, json.dumps(snapshot)))
                    db.execute("INSERT INTO dependency_proposals VALUES (?,?,NULL)", (task, folder))
            verify(data, "one", "one-chat", "one-task", "two-chat")
            plan = store_proposal(data, "two", "two-chat", "two-task",
                                  package="fixture", version="1", index="pypi", purpose="test")
            self.assertEqual(plan.settings.mode, "confirm")
            self.assertEqual(sorted(p.name for p in data.iterdir()),
                             ["bot-tasks.sqlite3", "fixture-record.json"])
