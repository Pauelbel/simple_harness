# Simple Harness

Before changing any screen or module settings, read [Interface](docs/specs/interface.md) and [Modular base](docs/specs/modular-base.md). Reuse shared controls and tokens, and verify both themes and the minimum window width. Keep notebook independent of optional modules. Do not delete user storage with code. Use small tested changes; run the repository's existing checks.

Keep the repository shallow: application files live directly in apps/, without a desktop wrapper. Tests live in tests/. The catalogue and independently built plugin packages live in plugins/, with one folder per plugin. Work-in-progress code from the old application stays archived until ported. Add subfolders only for an actual boundary (such as native code or tests). Never use build output as the home of source or examples.

Each installed and enabled plugin must add its own settings tab. Disabling it hides the tab without dropping data; full removal is a separate, confirmed operation. Keep plugin controls inside that tab rather than in General. Explain configuration with editable examples and actionable errors.

For each plugin settings input and action, show short accessible help with a real example or the effect of clicking. Cover critical happy paths and failures: install, update and remove; missing dependencies; invalid settings; isolation and preserving data. Never claim a plugin works until tested from the app.

## Application updates

Publish every user-facing application update directly from `master` as soon as the repository checks pass. Skip separate preview branches, worktrees and builds unless the user explicitly requests a preview.

Follow the [release procedure](docs/specs/distribution.md). Bump the application version and lockfiles, tag the tested `master` commit as `vX.Y.Z`, and push both `master` and the tag to `origin`. Wait for the signed Windows release to publish. Before reporting the update ready, verify that the public `releases/latest/download/latest.json` advertises the new version, that its installer downloads, and that its signature matches the published signature file. This is the update channel used by **Настройки → Общие → Проверить обновления**.
