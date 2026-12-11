"""Run against the existing native fixture task. Never create a bot, task or store."""
from concurrent.futures import ThreadPoolExecutor
from threading import Barrier
import sqlite3
import sys
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from core.bots.dependency_plan import DependencyPlan, store_proposal


def verify(data, bot, chat, task, sibling):
    check = unittest.TestCase()
    fields = dict(package="fixture-lib", version="1.2", index="pypi", purpose="Fixture")
    with patch("socket.socket", side_effect=AssertionError), patch("subprocess.Popen", side_effect=AssertionError):
        for ids in [(bot, sibling, task), ("missing", chat, task), (bot, chat, "missing")]:
            with check.assertRaises(ValueError):
                store_proposal(data, *ids, **fields)
        with check.assertRaises(ValueError):
            store_proposal(data, bot, chat, task, **{**fields, "index": "unknown"})
        gate = Barrier(2)

        def propose(version):
            gate.wait(timeout=10)
            try:
                return store_proposal(data, bot, chat, task, **{**fields, "version": version})
            except ValueError as error:
                check.assertEqual(str(error), "Conflicting dependency proposal")
                return None

        with ThreadPoolExecutor(max_workers=2) as pool:
            winners = [p for p in pool.map(propose, ["1.2", "1.3"]) if p is not None]
        check.assertEqual(len(winners), 1)
        plan, = winners
        fields["version"] = plan.version
        check.assertEqual(plan.settings.mode, "automatic")
        check.assertEqual(store_proposal(data, bot, chat, task, **fields), plan)
        with check.assertRaises(ValueError):
            store_proposal(data, bot, chat, task, **{**fields, "version": "2"})
    with closing(sqlite3.connect((data / "bot-tasks.sqlite3").as_uri() + "?mode=ro", uri=True)) as db:
        record, status = db.execute("""
            SELECT record,status FROM dependency_proposals JOIN tasks USING(task_id)
            WHERE task_id=?
        """, (task,)).fetchone()
        check.assertEqual(DependencyPlan.from_queue(record), plan)
        (data / "fixture-record.json").write_text(record, encoding="utf-8")
        check.assertEqual(status, "queued")
        for table in ("permission_requests", "task_runs", "host_effects"):
            check.assertEqual(db.execute(f"SELECT count(*) FROM {table}").fetchone(), (0,))


if __name__ == "__main__":
    verify(Path(sys.argv[1]), *sys.argv[2:])
