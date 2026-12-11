import json
import subprocess
import sys
import unittest
from pathlib import Path

from core.bots.agent_loop import run
from core.bots.models import ToolCall
from core.bots.permissions import Permissions
from core.bots.sessions import Session
from core.bots.tools import Registry


class AgentTests(unittest.TestCase):
    def setUp(self):
        self.session = Session("test", [{"role": "user", "content": "Привет"}])
        self.events = []
        self.calls = []
        self.tools = Registry()
        self.tools.register("lookup", lambda word: self.calls.append(word) or "найдено")

    def execute(self, model, allowed=()):
        return run(self.session, model, self.tools, Permissions(frozenset(allowed)), self.events.append)

    def test_tool_round_trip(self):
        def model(messages):
            if messages[-1]["role"] == "user":
                return ToolCall("lookup", {"word": "пример"})
            return messages[-1]["content"]

        self.assertEqual(self.execute(model, ["lookup"]), "найдено")
        self.assertEqual(self.calls, ["пример"])
        self.assertEqual([event.kind for event in self.events], ["started", "tool", "completed"])
        self.assertTrue(all(event.session == "test" for event in self.events))
        with self.assertRaises(RuntimeError):
            self.execute(model)

    def test_denied_and_unknown_tools_never_run(self):
        for name in ["lookup", "unknown"]:
            self.setUp()
            with self.assertRaises(PermissionError):
                self.execute(lambda _: ToolCall(name, {}), ["unknown"])
            self.assertEqual(self.calls, [])
            self.assertEqual(self.session.status, "failed")

    def test_repeated_actions_without_progress_stop_with_the_last_observation(self):
        report = self.execute(lambda _: ToolCall("lookup", {"word": "a"}), ["lookup"])
        self.assertIn("найдено", report)
        self.assertLessEqual(len(self.calls), 8)

    def test_runs_past_multiple_eight_call_boundaries_until_a_question_or_result(self):
        for final in ("Проверены все части.", "Какой лист использовать для итогов?"):
            self.setUp()
            def model(messages):
                index = len(self.calls)
                self.assertIn(self.session.messages[0], messages)
                if index == 25:
                    return final
                return ToolCall("lookup", {"word": str(index)}, f"part-{index}")
            self.assertEqual(self.execute(model, ["lookup"]), final)
            self.assertEqual(self.calls, list(map(str, range(25))))

    def test_goal_review_gives_the_model_one_chance_to_finish_an_unchecked_step(self):
        replies = iter(["Проверю.", ToolCall("lookup", {"word":"пример"}), "Проверено."])
        requests = []
        def model(messages):
            requests.append(list(messages))
            return next(replies)
        answer = run(self.session, model, self.tools, Permissions(frozenset(["lookup"])),
                     self.events.append, goal_review_budget=8000)
        self.assertEqual(answer, "Проверено.")
        self.assertEqual(requests[1][-2]["content"], "Проверю.")
        self.assertEqual(self.calls, ["пример"])

    def test_context_rejects_invalid_or_excessive_input_before_inference(self):
        for content in ["", "   ", "🙂" * 48001]:
            self.setUp()
            self.session.messages[0]["content"] = content
            with self.assertRaises(ValueError):
                self.execute(lambda _: self.fail("unexpected inference"))

    def test_process_uses_only_the_current_turn(self):
        for message in ["Первый", "Второй"]:
            request = {"session": "test", "messages": [{"role": "user", "content": message}]}
            response = {"content": "OK"}
            stdin = "".join(json.dumps(data) + "\n" for data in (request, response))
            result = subprocess.run([sys.executable, "-B", "-m", "core"], input=stdin,
                                    capture_output=True, encoding="utf8", timeout=5, check=True,
                                    cwd=Path(__file__).resolve().parents[1])
            frames = [json.loads(line) for line in result.stdout.splitlines()]
            self.assertEqual([frame["type"] for frame in frames], ["event", "model", "event", "result"])
            self.assertEqual(frames[1]["messages"], request["messages"])
            self.assertEqual(frames[-1]["content"], "OK")
