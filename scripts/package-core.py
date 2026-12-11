"""Stage an isolated Windows interpreter from the build machine's CPython."""
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
PREFIX = Path(sys.base_prefix)
VERSION = f"python{sys.version_info.major}{sys.version_info.minor}"


def bundle(output: Path):
    if sys.platform != "win32" or struct.calcsize("P") != 8 or sys.version_info < (3, 11):
        raise SystemExit("Build with 64-bit CPython 3.11 or newer on Windows")
    # Package standard-library sources only. No site-packages, .pth hooks or user scripts.
    stdlib = PREFIX / "Lib"
    output.mkdir(parents=True, exist_ok=True)
    # Tauri packages this whole directory. Reject foreign files and drop obsolete
    # interpreter versions only after the replacement passes its startup test.
    runtime_files = {"python.exe", "LICENSE.txt", "vcruntime140.dll", "vcruntime140_1.dll", "stdlib.zip"}
    previous = list(output.iterdir())
    for item in previous:
        known = item.name in runtime_files or re.fullmatch(r"python3\d+\.(dll|_pth)", item.name)
        if not known or item.is_symlink() or not item.is_file():
            raise SystemExit(f"Unexpected file in the agent runtime directory: {item}")
    with tempfile.TemporaryDirectory(dir=output.parent) as staging:
        stage = Path(staging)
        for name in (runtime_files - {"stdlib.zip"}) | {VERSION + ".dll"}:
            if name == "vcruntime140_1.dll" and not (PREFIX / name).exists():
                continue
            shutil.copyfile(PREFIX / name, stage / name)
        with ZipFile(stage / "stdlib.zip", "w") as archive:
            for source in sorted(stdlib.glob("*.py")):
                if source.stem in sys.stdlib_module_names:
                    archive.write(source, source.name)
            for package in ("encodings", "collections", "json", "re", "importlib", "zipfile", "pathlib", "urllib", "compression"):
                for source in sorted((stdlib / package).rglob("*.py")):
                    archive.write(source, source.relative_to(stdlib).as_posix())
            for source in sorted((ROOT / "core").rglob("*.py")):
                archive.write(source, source.relative_to(ROOT).as_posix())
        (stage / (VERSION + "._pth")).write_text("stdlib.zip\n", encoding="ascii")
        command = [str(stage / "python.exe"), "-I", "-S", "-B", "-m", "core"]
        frames = '{"session":"build","messages":[{"role":"user","content":"test"}]}\n{"content":"ok"}\n'
        result = subprocess.run(command, cwd=stage, text=True, input=frames, capture_output=True, timeout=10)
        if result.returncode or '"type": "result"' not in result.stdout:
            raise SystemExit("Embedded CPython failed its startup test: " + result.stderr)
        staged = list(stage.iterdir())
        for item in staged:
            os.replace(item, output / item.name)
        keep = {item.name for item in staged}
        for old in previous:
            if old.name not in keep:
                old.unlink()


if __name__ == "__main__":
    bundle(Path(sys.argv[1]).resolve())
