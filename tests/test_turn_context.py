import unittest

from core.bots.turn_context import compact, size


class TurnContextTests(unittest.TestCase):
    def test_compaction_fits_both_requests_and_keeps_task_and_latest_tool_pair(self):
        task = {"role": "user", "content": "Собери отчёт"}
        policy = {"role": "system", "content": "Правила проекта"}
        call = {"role": "assistant", "content": None, "tool_calls": [{"id": "last"}]}
        result = {"role": "tool", "tool_call_id": "last", "content": "проверено"}
        history = [policy, task, {"role": "assistant", "content": "🙂\n" * 1000}, call, result]
        chunks = []
        def summarize(rows):
            self.assertLessEqual(size(rows), 1700)
            chunks.append(rows)
            return "Промежуточный результат"
        rows = compact(history, task, 800, summarize, 1700)
        self.assertGreater(len(chunks), 1)
        self.assertLessEqual(size(rows), 800)
        self.assertIs(rows[0], policy)
        self.assertEqual(rows[-3:], [task, call, result])
        self.assertIn("Промежуточный результат", rows[1]["content"])
