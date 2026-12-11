from dataclasses import dataclass


@dataclass(frozen=True)
class Permissions:
    """The caller, never model output, determines grants for this run."""

    allowed: frozenset[str] = frozenset()

    def require(self, name: str):
        if name not in self.allowed:
            raise PermissionError("Tool not granted: " + name)
