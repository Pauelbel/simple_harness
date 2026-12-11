from dataclasses import dataclass, field


@dataclass
class Session:
    """One explicit run. Conversation storage belongs to the caller."""

    id: str
    messages: list[dict[str, str]]
    status: str = field(default="new", init=False)

    def begin(self):
        if self.status != "new":
            raise RuntimeError("This run has already started")
        self.status = "running"
