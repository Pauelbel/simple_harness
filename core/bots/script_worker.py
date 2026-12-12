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
    # Rust emits an escaped JSON frame for at most 16 KiB each of code and input.
    frame = sys.stdin.buffer.read(256 * 1024 + 1)
    if len(frame) > 256 * 1024:
        raise ValueError("worker frame too large")
    request = json.loads(frame)
    if (not isinstance(request, dict) or set(request) - {"code", "input", "output"}
            or any(not isinstance(request.get(key), str)
                   or len(request[key].encode("utf-8")) > 16384 for key in ("code", "input"))):
        raise ValueError("invalid worker request")
    stage = Path(sys.argv[1])
    packages = stage / "packages"
    if packages.exists() and any(packages.iterdir()):
        raise ValueError("verified dependency manifest required")
    grants = [Grant(str(stage / "inputs"), "/project")]
    output = OutputFile(request["output"]) if request.get("output") else None
    result = run(
        ["-c", request["code"]],
        root=False, env={},
        stdin=request["input"].encode("utf-8"),
        grants=grants,
        mounts=[Mount(output, "/output", writable=True)] if output else [],
        import_path=[],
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
