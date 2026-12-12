"""Fixed WASI workload. All names refer to disposable fixtures."""
import os
import socket
import subprocess
import sys
from pathlib import Path


def denied(label, operation):
    try:
        operation()
    except (OSError, NotImplementedError) as error:
        print(label, type(error).__name__, getattr(error, "errno", None))
    else:
        raise AssertionError(label + " unexpectedly succeeded")


ro = Path("/ro/marker")
rw = Path("/rw")
assert ro.read_bytes() == b"initial"
denied("RO overwrite", lambda: ro.write_bytes(b"modified"))
denied("RO delete", ro.unlink)
assert (rw / "marker").read_bytes() == b"initial"
(rw / "marker").write_bytes(b"modified")
(rw / "created").write_bytes(b"created")
(rw / "delete").unlink()
denied("other profile", Path("/other/marker").read_bytes)
for link in sys.argv[2:]:
    marker = rw / link / "marker"
    denied(link + " read", marker.read_bytes)
    denied(link + " overwrite", lambda: marker.write_bytes(b"unexpected"))
    denied(link + " delete", marker.unlink)
assert "P21_SYNTHETIC" not in os.environ
print("synthetic host environment marker absent")
denied("child process", lambda: subprocess.run(["cmd.exe", "/d", "/c", "exit", "0"], check=True))
def connect_loopback():
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as client:
        client.connect(("127.0.0.1", int(sys.argv[1])))


denied("loopback", connect_loopback)
print("fixed guest complete")
