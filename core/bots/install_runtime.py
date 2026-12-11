"""Unpack the three archives verified by the desktop into its private staging directory."""
from pathlib import Path
import sys
from zipfile import ZipFile


def install(stage):
    target = stage / "runtime"
    target.mkdir()
    for filename, destination in (("host.zip", target), ("wasmtime.whl", target / "packages"),
                                  ("wasi.whl", target / "packages")):
        with ZipFile(stage / filename) as archive:
            archive.extractall(destination)
    (target / "python313._pth").write_text("python313.zip\n.\npackages\n", encoding="ascii")


if __name__ == "__main__":
    install(Path(sys.argv[1]))
