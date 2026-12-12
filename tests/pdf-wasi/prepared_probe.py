"""Linux-only, fixed-input experiment. No interface for supplying compiled code."""
import hashlib
import importlib.metadata
import multiprocessing
import os
import platform
import resource
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

# Isolated Python excludes the script directory. Import only the adjacent test fixture.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe

SNAPSHOT = '2ae99cea5ef4583cfe17a63aaba5eb0f3d9e2964ed6ce4fdedc82be123700e84'
PLATFORM = ('Linux', 'x86_64', '51.0.0', '0.1.7')


def identity():
    return (platform.system(), platform.machine(), importlib.metadata.version('wasmtime'),
            importlib.metadata.version('wasi-python'))


def digest(path):
    with path.open('rb') as file:
        return hashlib.file_digest(file, 'sha256').hexdigest()


def check(root, stamp):
    target, checksum = stamp
    if target != identity() or target != PLATFORM:
        raise ValueError('runtime mismatch')
    artifact, = (root/'cache').glob('*.cwasm')
    if digest(artifact) != checksum:
        raise ValueError('artifact mismatch')


def prepare(root):
    os.environ["RAYON_NUM_THREADS"] = "4"
    import wasi_python
    from wasi_python import _engines
    binary = Path(wasi_python.__file__).parent/'artifacts/python-snapshot.wasm'
    if identity() != PLATFORM or digest(binary) != SNAPSHOT:
        raise ValueError('unexpected runtime or snapshot')
    _engines._module(_engines._engine(True), True, binary, root/'cache', SNAPSHOT)


def read(root, stamp, memory_group=None):
    check(root, stamp)
    if (root/'selected/input.pdf').stat().st_size > 1024**2:
        raise ValueError('input limit')
    from wasi_python import _engines
    # A missing or rejected cache entry is a refusal, never a cold compile.
    with patch.object(_engines, '_compile', side_effect=RuntimeError('cold compile refused')):
        probe.worker(root, cache=root/'cache', memory_group=memory_group)


def bounded(target, args, cap, seconds, memory_group=None):
    context = multiprocessing.get_context('fork')
    ready = context.Event()
    def child():
        ready.wait()
        target(*args)
    process = context.Process(target=child)
    process.start()
    try:
        resource.prlimit(process.pid, resource.RLIMIT_CORE, (0, 0))
        resource.prlimit(process.pid, resource.RLIMIT_AS, (cap, cap))
        if memory_group is not None:
            (memory_group/'cgroup.procs').write_text(str(process.pid))
        ready.set()
        process.join(seconds)
        if process.is_alive():
            raise TimeoutError('child deadline')
        if process.exitcode:
            raise RuntimeError(f'{target.__name__} exited {process.exitcode}')
    finally:
        if process.is_alive():
            process.kill()
        process.join()
        process.close()


def main():
    if identity() != PLATFORM:
        raise ValueError('unexpected platform')
    os.environ.clear()
    os.environ.update(PATH='/usr/bin:/bin', RAYON_NUM_THREADS='1')
    if len(sys.argv) not in (2, 3) or (len(sys.argv) == 3 and sys.argv[2] != '--delegated-memory'):
        raise ValueError('expected pinned wheel and optional --delegated-memory')
    delegated = len(sys.argv) == 3
    wheel = Path(sys.argv[1]).read_bytes()
    if hashlib.sha256(wheel).hexdigest() != probe.DIGEST:
        raise ValueError('unexpected parser wheel')
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as tmp:
        root = Path(tmp)
        (root/'cache').mkdir(mode=0o700)
        bounded(prepare, (root,), 12*1024**3, 480)
        artifact, = (root/'cache').glob('*.cwasm')
        stamp = identity(), digest(artifact)
        print('Prepared local artifact SHA-256', stamp[1], flush=True)
        for invalid in [(PLATFORM[:-1]+('0',), stamp[1]), (PLATFORM, '0'*64)]:
            try:
                check(root, invalid)
            except ValueError:
                continue
            raise AssertionError('invalid stamp accepted')
        (root/'selected').mkdir()
        (root/'trusted').mkdir()
        (root/'trusted'/probe.WHEEL).write_bytes(wheel)
        source = root/'selected/input.pdf'
        source.write_bytes(b'x'*(1024**2+1))
        try:
            read(root, stamp)
        except ValueError as error:
            assert str(error) == 'input limit'
        else:
            raise AssertionError('oversize input accepted')
        pdf = probe.fixture()
        source.write_bytes(pdf)
        try:
            try:
                bounded(read, (root, stamp), probe.HOST_BYTES, 0)
            except TimeoutError:
                pass
            else:
                raise AssertionError('deadline was not enforced')
            if delegated:
                # Only create a fresh child of this process's unified cgroup.
                mount = Path('/sys/fs/cgroup')
                membership, = (line[3:] for line in Path('/proc/self/cgroup').read_text().splitlines()
                               if line.startswith('0::'))
                parent = (mount / membership.lstrip('/')).resolve()
                if not parent.is_relative_to(mount) or str(os.getpid()) not in (parent/'cgroup.procs').read_text().splitlines():
                    raise RuntimeError('delegated cgroup unavailable')
                group = Path(tempfile.mkdtemp(prefix='pdf-fixture-', dir=parent))
                try:
                    (group/'memory.max').write_text(str(probe.HOST_BYTES))
                    (group/'memory.swap.max').write_text('0')
                    try:
                        bounded(read, (root, stamp, group), 12*1024**3, probe.WALL_SECONDS, group)
                    finally:
                        print('cgroup memory.peak', (group/'memory.peak').read_text().strip(),
                              'memory.events', (group/'memory.events').read_text().splitlines(), flush=True)
                finally:
                    group.rmdir()
            else:
                bounded(read, (root, stamp), probe.HOST_BYTES, probe.WALL_SECONDS)
        finally:
            assert source.read_bytes() == pdf
            print('Synthetic input unchanged', flush=True)


if __name__ == '__main__':
    main()
