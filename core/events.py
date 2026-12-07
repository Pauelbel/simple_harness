from collections.abc import Callable
from dataclasses import dataclass


@dataclass(frozen=True)
class Event:
    session: str
    kind: str
    tool: str | None = None


Listener = Callable[[Event], None]
