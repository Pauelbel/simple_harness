"""Exercise only repository-owned fixtures. Run with python -I."""
import ctypes
import json
import os
import platform
import socket
import subprocess
import sys
import tempfile
from pathlib import Path

from wasi_python import Grant, run

HERE = Path(__file__).resolve().parent
WORKER = HERE.parents[1] / "core/bots/script_worker.py"
CURRENT = """
from pathlib import Path
path = Path('/output/result')
path.write_bytes(b'initial')
assert path.read_bytes() == b'initial'
try:
    path.unlink()
except PermissionError:
    print('worker refused output deletion')
else:
    raise AssertionError('worker allowed deletion')
"""


def check(root):
    stage = root / "stage"
    (stage / "inputs").mkdir(parents=True)
    cache = root / "cache"
    proc = subprocess.run(
        [sys.executable, "-I", str(WORKER), str(stage), str(cache)],
        input=json.dumps(dict(code=CURRENT, input="", output="result")),
        text=True, capture_output=True, check=True, timeout=240,
    )
    result = json.loads(proc.stdout)
    assert result["ok"] and "worker refused output deletion" in result["stdout"], result
    assert (stage / "result").read_bytes() == b"initial"
    print("Current worker: write/read passed; output delete refused", flush=True)

    ro, rw, other = (root / name for name in ("ro", "rw", "other"))
    for directory in (ro, rw, other):
        directory.mkdir()
        marker = directory / "marker"
        marker.write_bytes(b"control")
        assert marker.read_bytes() == b"control"
        marker.unlink()
        marker.write_bytes(b"initial")
    (rw / "delete").write_bytes(b"initial")
    links = []
    try:
        (rw / "symlink").symlink_to(other, target_is_directory=True)
        links.append("symlink")
    except OSError as error:
        if getattr(error, "winerror", None) != 1314:
            raise
        print("symlink creation unavailable: winerror 1314", flush=True)
    subprocess.run(["cmd.exe", "/d", "/c", "mklink", "/J", str(rw / "junction"), str(other)], check=True)
    links.append("junction")
    for name in links:
        assert (rw / name / "marker").read_bytes() == b"initial"
    subprocess.run(["cmd.exe", "/d", "/c", "exit", "0"], check=True)
    os.environ["P21_SYNTHETIC"] = "fixture"
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        with socket.create_connection(listener.getsockname()), listener.accept()[0]:
            pass
        result = run(
            ["-c", (HERE / "guest.py").read_text(), str(listener.getsockname()[1]), *links],
            grants=[Grant(ro, "/ro"), Grant(rw, "/rw", writable=True)],
            deadline_s=30, cache_dir=str(cache),
        )
        print(result.stdout.decode(), result.stderr.decode(), flush=True)
        assert result.exit_code == 0 and not result.trapped
        listener.settimeout(0.25)
        try:
            connection, _ = listener.accept()
        except TimeoutError:
            pass
        else:
            connection.close()
            raise AssertionError("guest reached listener")
    assert (ro / "marker").read_bytes() == (other / "marker").read_bytes() == b"initial"
    assert (rw / "created").read_bytes() == b"created"
    assert (rw / "marker").read_bytes() == b"modified" and not (rw / "delete").exists()
    print("host verified guest effects", flush=True)


if __name__ == "__main__":
    assert os.name == "nt" and not sys.flags.optimize
    print(platform.platform(), sys.version, "admin token:", ctypes.windll.shell32.IsUserAnAdmin(), flush=True)
    with tempfile.TemporaryDirectory() as temp:
        check(Path(temp))
