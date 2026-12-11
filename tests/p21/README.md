On a disposable Windows Server 2025 runner the workflow installs the pinned wheels,
creates a local Users account with a random VM-only password, and launches the
trusted fixture host with that account. Only the synthetic data tree receives
a write grant. The host checks its identity and integrity before exercising WASI.
The runner creates two links for traversal checks. The test account separately
attempts each link type and records the outcome. The VM is discarded after the job.

For Windows 10 use a disposable x64 Windows 10 VM with Python 3.13.11 and the
verified wheels staged offline. From an ordinary local user's console run:

    python -I -m pip --isolated install --no-index --find-links wheels --only-binary=:all: --require-hashes --no-deps -r tests/p21/requirements.txt
    python -I tests/p21/check.py

Capture stdout, stderr and exit status. Require host token evidence, OS build,
guest denials and host-verified effects. Record unavailable symlink creation as
such. For coverage of administrator-prepared links on this VM, use the CI script
from the provisioning console instead. Discard the VM after the check.
