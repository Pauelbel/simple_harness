"""Test-only driver. Provisioned beside the native test executable on the disposable VM."""
import csv
import ctypes
import hashlib
import json
import os
import platform
import struct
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


def collect_archives():
    archives = HERE / "archives"
    archives.mkdir()
    for url, _, _ in ARCHIVES:
        with urllib.request.urlopen(url, timeout=90) as source, (archives / url.rsplit("/", 1)[1]).open("xb") as out:
            shutil.copyfileobj(source, out)


def provision(destination):
    runtime = destination / "runtime"
    runtime.mkdir()
    for url, digest, folder in ARCHIVES:
        with (HERE / "archives" / url.rsplit("/", 1)[1]).open("rb") as archive:
            if hashlib.file_digest(archive, "sha256").hexdigest() != digest:
                raise ValueError("fixture archive digest mismatch")
            with ZipFile(archive) as verified:
                verified.extractall(runtime / folder)
    (runtime / "python313._pth").write_text("python313.zip\n.\npackages\n", encoding="ascii")


def ordinary_integrity(groups):
    # A filtered administrator token can be medium integrity and report
    # IsUserAnAdmin=False while still carrying the Administrators SID as deny-only.
    sids = {row[2] for row in groups}
    if "S-1-5-32-544" in sids:
        raise RuntimeError("ordinary non-administrator account required")
    integrity, = [int(sid.split("-")[-1]) for sid in sids if sid.startswith("S-1-16-")]
    return integrity


def ordinary_account(expected_sid=None):
    whoami = Path(os.environ["SystemRoot"]) / "System32/whoami.exe"
    def identity(option):
        output = subprocess.check_output([whoami, option, "/fo", "csv", "/nh"], text=True)
        return list(csv.reader(output.splitlines()))
    sid = identity("/user")[0][1]
    integrity = ordinary_integrity(identity("/groups"))
    if (expected_sid is not None and sid != expected_sid) or not sid.startswith("S-1-5-21-") or integrity > 8192 or ctypes.windll.shell32.IsUserAnAdmin():
        raise RuntimeError("ordinary disposable account required")
    print(f"OS={sys.getwindowsversion()} architecture={platform.machine()} integrity={integrity}", flush=True)


def run_native(harness, work):
    # The native test and its worker inherit this measured account token.
    proc = subprocess.run([harness / "fixture.exe", "--ignored", "--exact",
                           "bot_files::folder_preparation::tests::vertical_worker_fixture",
                           "--nocapture"], cwd=work, capture_output=True, text=True, timeout=300)
    print(proc.stdout, proc.stderr, flush=True)
    proc.check_returncode()
    if "1 passed;" not in proc.stdout:
        raise RuntimeError("native fixture missing")


def error(code):
    return {"type": "error", "code": code, "message": code.replace("_", " ")}


def envelope(raw):
    data = json.loads(raw)
    if (not isinstance(data, dict) or set(data) != {"version", "value"}
            or type(data["version"]) is not int or data["version"] != 1
            or not isinstance(data["value"], str)):
        raise ValueError("expected fixture v1 string envelope")
    return data


def assess(raw, expected):
    try:
        output = envelope(raw)
    except ValueError:
        return error("invalid_result")
    if output["value"] != expected:
        return error("unexpected_result")
    return {"type": "result", **output}


def worker_case(stage, raw, expected, timeout=90):
    try:
        envelope(raw)
    except ValueError:
        return error("invalid_input")
    request = {"code": (HERE / "echo.py").read_text(encoding="utf-8"), "input": raw}
    try:
        proc = subprocess.run([sys.executable, "-I", "-B", HERE / "worker.py", stage, stage / "cache"],
                              input=json.dumps(request), capture_output=True, text=True,
                              timeout=timeout)
    except subprocess.TimeoutExpired:
        return error("host_timeout")
    if proc.returncode:
        raise RuntimeError("validated worker unavailable")
    result = json.loads(proc.stdout)
    if result["ok"] is not True or result["limit"] or result["truncated"] or result["stderr"]:
        return error("worker_error")
    return assess(result["stdout"], expected)


def exercise():
    if not sys.flags.isolated or Path(sys.executable).resolve() != HERE / "runtime/python.exe":
        raise RuntimeError("verified embedded interpreter required")
    value = sys.stdin.buffer.read(1024).decode("utf-8")
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as tmp:
        stage = Path(tmp)
        (stage / "inputs").mkdir()
        results = [worker_case(stage, value, "fixture")]
        for case in ("bad-output", "guest-error", "deadline", "unexpected"):
            raw = json.dumps({"version": 1, "value": case})
            results.append(worker_case(stage, raw, case, timeout=0.2 if case == "deadline" else 90))
        results.append(worker_case(stage, '{"version":2,"value":"fixture"}', "fixture"))
        if (stage / "result").exists():
            raise RuntimeError("unexpected output publication")
        print(json.dumps(results))


if __name__ == "__main__":
    if sys.argv[1:] == ["--collect"]:
        collect_archives()
    elif sys.argv[1:] == ["--provision"]:
        provision(HERE)
    elif sys.argv[1:] == ["--win10"]:
        os_version = sys.getwindowsversion()
        if (os_version.product_type != 1 or os_version.major != 10 or not 10240 <= os_version.build < 22000
                or platform.machine().upper() != "AMD64" or struct.calcsize("P") != 8):
            raise SystemExit("Windows 10 x64 client required")
        ordinary_account()
        with tempfile.TemporaryDirectory(prefix="p2-") as tmp:
            work = Path(tmp)
            provision(work)
            for name in ("check.py", "worker.py", "echo.py", "fixture.exe"):
                shutil.copyfile(HERE / name, work / name)
            run_native(work, work)
            subprocess.run([work / "runtime/python.exe", "-I", "-B", HERE / "tests/p21/check.py"],
                           cwd=work, check=True, timeout=600)
        print("PASS Windows 10 x64: reserved v1 IPC and standard-user WASI fixtures")
    elif sys.argv[1:] == ["--exercise"]:
        exercise()
    elif len(sys.argv) == 3:
        ordinary_account(sys.argv[2])
        run_native(HERE, Path(sys.argv[1]))
    else:
        raise SystemExit("fixture provisioning or disposable account required")
