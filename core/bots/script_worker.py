"""Trusted WASI host. Only staged dependencies enter the guest filesystem."""
import json
from pathlib import Path
import sys

from wasi_python import Grant, Mount, run
from wasi_python.mounts import Errno, Stat


class OutputFile:
    """A single bounded in-memory file that the desktop may offer for publication."""

    def __init__(self, name):
        self.path = "/" + name
        self.data = None

    def stat(self, path):
        if path == "/":
            return Stat("dir")
        if path == self.path and self.data is not None:
            return Stat("file", len(self.data))
        return Errno.ENOENT

    def list(self, path):
        if path != "/":
            return Errno.ENOTDIR
        return [] if self.data is None else [(self.path[1:], "file")]

    def read(self, path):
        return self.data if path == self.path and self.data is not None else Errno.ENOENT

    def write(self, path, data):
        if path != self.path:
            return Errno.EACCES
        if len(data) > 16 * 1024 * 1024:
            return Errno.EFBIG
        self.data = data

    def refuse(self, *args):
        return Errno.EACCES

    mkdir = remove = rmdir = rename = refuse


def main():
    request = json.load(sys.stdin.buffer)
    stage = Path(sys.argv[1])
    packages = stage / "packages"
    wheels = sorted(packages.glob("*.whl"))
    grants = [Grant(str(stage / "inputs"), "/project")]
    if wheels:
        grants.append(Grant(str(packages), "/.venv"))
    output = OutputFile(request["output"]) if request.get("output") else None
    result = run(
        ["-c", request["code"]],
        stdin=request["input"].encode("utf-8"),
        grants=grants,
        mounts=[Mount(output, "/output", writable=True)] if output else [],
        import_path=["/.venv/" + wheel.name for wheel in wheels],
        deadline_s=20, fuel=5_000_000_000,
        memory_bytes=384 * 1024 * 1024, output_bytes=4096,
        cache_dir=sys.argv[2],
    )
    if result.exit_code == 0 and not result.trapped and output and output.data is not None:
        (stage / "result").write_bytes(output.data)
    print(json.dumps({
        "ok": result.exit_code == 0 and not result.trapped,
        "stdout": result.stdout.decode("utf-8", "replace"),
        "stderr": result.stderr.decode("utf-8", "replace"),
        "limit": result.trapped,
        "truncated": list(result.truncated),
    }, ensure_ascii=True))


if __name__ == "__main__":
    main()
