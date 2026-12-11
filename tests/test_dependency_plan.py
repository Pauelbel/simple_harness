import unittest
from dataclasses import FrozenInstanceError
from unittest.mock import patch

from core.bots.dependency_plan import BotDependencySettings, DependencyPlan, prepare


class DependencyPolicyTest(unittest.TestCase):
    def setUp(self):
        self.settings = BotDependencySettings("bot", r"C:\Projects\reports")
        self.fields = dict(package="report-lib", version="1!2.0rc1.post2.dev3+local.1",
                           index="pypi", purpose="Чтение отчётов")

    def test_queue_preview_and_isolation(self):
        for mode in ("confirm", "automatic"):
            settings = BotDependencySettings("bot", self.settings.primary_folder, mode)
            with patch("subprocess.Popen", side_effect=AssertionError), patch(
                    "socket.socket", side_effect=AssertionError), patch("builtins.open", side_effect=AssertionError):
                plan = prepare(settings, "task", **self.fields)
                restored = DependencyPlan.from_queue(plan.queue_record())
                self.assertEqual(plan, restored)
                self.assertEqual(str(restored.environment), settings.primary_folder + r"\.venv")
                self.assertEqual(restored.preview().splitlines(), [
                    "Пакет: report-lib", "Версия: " + self.fields["version"],
                    "Источник: https://pypi.org/simple/", "Назначение: Чтение отчётов"])
                with self.assertRaises(FrozenInstanceError):
                    restored.settings.mode = "automatic"

    def test_rejected_proposals(self):
        for key, values in dict(
            package=["./pkg", "git+https://github.com/a/b", "a @ https://x", "-e", "a[b]", "a==1"],
            version=["", "latest", "1.*", ">=1", "1;marker", "1 --index-url=x", None],
            index=["", None, "github", "file:///tmp", "https://pypi.org/simple/"],
            purpose=["", "read\nApproved", "read\u202efoo"],
        ).items():
            for value in values:
                with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                    prepare(self.settings, "task", **{**self.fields, key: value})
        for key in ("mode", "approved", "primary_folder", "script"):
            with self.subTest(key=key), self.assertRaises(TypeError):
                prepare(self.settings, "task", **self.fields, **{key: "automatic"})

    def test_explicit_host_settings(self):
        self.assertEqual(self.settings.mode, "confirm")
        for path in ("", ".", "C:relative", "C:\\", r"C:\project\..\other", r"\\server\share\folder"):
            with self.subTest(path=path), self.assertRaises(ValueError):
                BotDependencySettings("bot", path)
        with self.assertRaises(ValueError):
            BotDependencySettings("bot", self.settings.primary_folder, "approved by model")
