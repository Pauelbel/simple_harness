"""Host-side preparation only. Queue records and bot settings must come from the host."""
import json
import re
import unicodedata
from dataclasses import asdict, dataclass
from pathlib import PureWindowsPath

# Requests select a known index by identifier, never by supplying a location.
_INDEXES = {"pypi": "https://pypi.org/simple/"}
_NAME = re.compile(r"[a-z0-9](?:[a-z0-9._-]*[a-z0-9])?", re.ASCII | re.I)
# Canonical PEP 440 spelling, including prereleases, epochs and local versions.
_VERSION = re.compile(
    r"(?:[0-9]+!)?[0-9]+(?:\.[0-9]+)*(?:(?:a|b|rc)[0-9]+)?"
    r"(?:\.post[0-9]+)?(?:\.dev[0-9]+)?(?:\+[a-z0-9]+(?:\.[a-z0-9]+)*)?"
)


def _text(value, limit):
    return (isinstance(value, str) and 0 < len(value) <= limit
            and value == value.strip()
            and all(c.isprintable() and unicodedata.category(c) != "Cf" for c in value))


@dataclass(frozen=True)
class BotDependencySettings:
    """Effective host snapshot. The host verifies folder grants before supplying it."""

    bot_id: str
    primary_folder: str
    mode: str = "confirm"

    def __post_init__(self):
        if not _text(self.bot_id, 256) or self.mode not in ("confirm", "automatic"):
            raise ValueError("Invalid bot dependency settings")
        if not _text(self.primary_folder, 32767):
            raise ValueError("Explicit primary folder required")
        path = PureWindowsPath(self.primary_folder)
        if (not re.fullmatch(r"[A-Za-z]:", path.drive) or not path.is_absolute()
                or len(path.parts) < 2 or ".." in path.parts or str(path) != self.primary_folder):
            raise ValueError("Expected a verified absolute local project folder")


@dataclass(frozen=True)
class DependencyPlan:
    settings: BotDependencySettings
    task_id: str
    package: str
    version: str
    index: str
    purpose: str

    def __post_init__(self):
        if not isinstance(self.settings, BotDependencySettings) or not _text(self.task_id, 256):
            raise ValueError("Missing host task binding")
        if not _text(self.package, 200) or not _NAME.fullmatch(self.package):
            raise ValueError("Invalid package name")
        if not _text(self.version, 128) or not _VERSION.fullmatch(self.version):
            raise ValueError("An exact package version is required")
        if not isinstance(self.index, str) or self.index not in _INDEXES:
            raise ValueError("Explicit approved package index required")
        if not _text(self.purpose, 512):
            raise ValueError("A one-line purpose is required")

    @property
    def environment(self):
        return PureWindowsPath(self.settings.primary_folder) / ".venv"

    def preview(self):
        return (f"Пакет: {self.package}\nВерсия: {self.version}\n"
                f"Источник: {_INDEXES[self.index]}\nНазначение: {self.purpose}")

    def queue_record(self):
        return json.dumps(asdict(self), ensure_ascii=False, sort_keys=True)

    @classmethod
    def from_queue(cls, record):
        """Restore only from trusted host storage. A plan conveys no approval."""
        data = json.loads(record)
        data["settings"] = BotDependencySettings(**data["settings"])
        return cls(**data)


def prepare(settings, task_id, *, package, version, index, purpose):
    """Only the four keyword fields come from the proposed dependency."""
    return DependencyPlan(settings, task_id, package, version, index, purpose)
