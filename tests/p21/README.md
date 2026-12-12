On a disposable Windows Server 2025 runner the workflow installs the pinned wheels,
creates a local Users account with a random VM-only password, and launches the
trusted fixture host with that account. Only the synthetic data tree receives
a write grant. The host checks its identity and integrity before exercising WASI.
The runner creates two links for traversal checks. The test account separately
attempts each link type and records the outcome. The VM is discarded after the job.

For Windows 10 use the verified offline kit and its standard-user entry point,
described in [the Windows 10 acceptance instructions](../../docs/specs/p2-win10-acceptance.md).
The kit includes the pinned archives and the native fixture executable.
