"""Test-only driver. Provisioned beside the native test executable on the disposable VM."""
import csv
import ctypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
# Match the desktop's pinned environment. Provision before entering the fixture account.
ARCHIVES = (
    ("https://www.python.org/ftp/python/3.13.11/python-3.13.11-embed-amd64.zip", "1ec066fb61ba5e8c73e29e048cd07c26850f74585e3a116005135b31b8004890", "."),
    ("https://files.pythonhosted.org/packages/8c/77/4ab35eab43a4c333c19b41c6150335444b95cb45069959e3ea73b3b6ad7b/wasmtime-51.0.0-py3-none-win_amd64.whl", "ee0f1c5da515e1b8caaeb755102421a610704777830771d06290fb1e37a9cc49", "packages"),
    ("https://files.pythonhosted.org/packages/cc/9b/cf4dd5f322536a22386b7e8c03bf70fdb064b9e75abb8433b53b5291b253/wasi_python-0.1.7-py3-none-any.whl", "56422778418171b1020d01e822ecba2393e9fcab704e90ecf6ae098469aa74fe", "packages"),
)


def provision():
    runtime = HERE / "runtime"
    runtime.mkdir()
    for url, digest, destination in ARCHIVES:
        with tempfile.TemporaryFile() as archive:
            with urllib.request.urlopen(url, timeout=90) as source:
                shutil.copyfileobj(source, archive)
            archive.seek(0)
            if hashlib.file_digest(archive, "sha256").hexdigest() != digest:
                raise ValueError("fixture archive digest mismatch")
            with ZipFile(archive) as verified:
                verified.extractall(runtime / destination)
    (runtime / "python313._pth").write_text("python313.zip\n.\npackages\n", encoding="ascii")


def run_native(expected_sid):
    whoami = Path(os.environ["SystemRoot"]) / "System32/whoami.exe"
    def identity(option):
        output = subprocess.check_output([whoami, option, "/fo", "csv", "/nh"], text=True)
        return list(csv.reader(output.splitlines()))
    sid = identity("/user")[0][1]
    integrity, = [int(row[2].split("-")[-1]) for row in identity("/groups")
                  if row[2].startswith("S-1-16-")]
    if sid != expected_sid or not sid.startswith("S-1-5-21-") or integrity > 8192 or ctypes.windll.shell32.IsUserAnAdmin():
        raise RuntimeError("ordinary disposable account required")
    # The native test and its worker inherit this measured account token.
    proc = subprocess.run([HERE / "fixture.exe", "--ignored", "--exact",
                           "bot_files::folder_preparation::tests::vertical_worker_fixture",
                           "--nocapture"], cwd=Path(sys.argv[1]), capture_output=True, text=True, timeout=300)
    print(proc.stdout, proc.stderr, flush=True)
    proc.check_returncode()
    if "1 passed;" not in proc.stdout:
        raise RuntimeError("native fixture missing")


def worker_case(stage, raw, case):
    def error(code):
        return {"type": "error", "code": code, "message": code.replace("_", " ")}
    try:
        value = json.loads(raw)
    except ValueError:
        return error("invalid_input")
    if not isinstance(value, str):
        return error("invalid_input")
    # Closed set of repository-owned code. No input selects code or a path.
    scripts = {
        "echo": (HERE / "echo.py").read_text(encoding="utf-8"),
        "invalid": "print('42')",
        "error": "raise ValueError('fixture')",
        "deadline": "while True: pass",
    }
    request = {"code": scripts[case], "input": raw}
    try:
        proc = subprocess.run([sys.executable, "-I", "-B", HERE / "worker.py", stage, stage / "cache"],
                              input=json.dumps(request), capture_output=True, text=True,
                              timeout=0.2 if case == "deadline" else 90)
    except subprocess.TimeoutExpired:
        return error("host_timeout")
    if proc.returncode:
        raise RuntimeError("validated worker unavailable")
    result = json.loads(proc.stdout)
    if result["ok"] is not True or result["limit"] or result["truncated"] or result["stderr"]:
        return error("worker_error")
    try:
        output = json.loads(result["stdout"])
    except ValueError:
        return error("invalid_result")
    if not isinstance(output, str) or output != value:
        return error("invalid_result")
    return {"type": "result", "value": output}


def exercise():
    if not sys.flags.isolated or Path(sys.executable).resolve() != HERE / "runtime/python.exe":
        raise RuntimeError("verified embedded interpreter required")
    value = sys.stdin.buffer.read(1024).decode("utf-8")
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as tmp:
        stage = Path(tmp)
        (stage / "inputs").mkdir()
        results = [worker_case(stage, value, case) for case in ("echo", "invalid", "error", "deadline")]
        results.append(worker_case(stage, "42", "echo"))
        if (stage / "result").exists():
            raise RuntimeError("unexpected output publication")
        print(json.dumps(results))


if __name__ == "__main__":
    if sys.argv[1:] == ["--provision"]:
        provision()
    elif sys.argv[1:] == ["--exercise"]:
        exercise()
    elif len(sys.argv) == 3:
        run_native(sys.argv[2])
    else:
        raise SystemExit("fixture provisioning or disposable account required")
