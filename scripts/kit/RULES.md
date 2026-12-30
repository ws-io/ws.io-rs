# scripts rules

Applies to `scripts/` in repos that import the kit; simple top-level scripts (docker entrypoints, `modify-files-permissions.sh`, etc.) are exempt. Rules lint reports are not listed.

## Languages and platforms

- Scripts with logic: TypeScript, run with `scripts/kit/run.sh scripts/<name>.ts`.
- Bash only for setup before Bun is available, files installed to system locations, and thin command chains; once it needs branches, loops, parsing, or error handling, use TS. Scripts deployed to Windows targets that run without Bun: PowerShell 5.1.
- Supported: Windows 10 19045+ x64 (in Git Bash or MSYS2), Ubuntu 24.04+, Debian 12+ (PVE 8+), macOS; nothing else. Bash on macOS needs Homebrew Bash (≥ 4.4).

## Bash

When the script's directory is needed:

```bash
SCRIPT_DIR="$(cd -P -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "${SCRIPT_DIR}"
```

Scripts that take user path arguments don't `cd`; build paths as `"${SCRIPT_DIR}/..."`.

## TypeScript

- Entry files in `scripts/`, executing at top level; imported modules in `scripts/libs/`; constants in `scripts/constants/`.
- Don't rewrite what the kit provides (`@kikiutils/scripts-kit/*`, see `exports` in `kit/package.json`).
- Import the repo's paths with `import * as paths`; use `paths.<name>` / `paths.<group>.<name>`.
- Rerunnable: repeated runs give the same result; check state before destructive steps.
- Error messages state the cause and the next step.
- Entry execution order: validate arguments → check permissions (`assertRoot`, before any system write) → preflight checks → main flow → `logger.success`.
- Pass subcommand options to functions as parameters.

## Security

- Never put secrets in command-line arguments or logs.
- Verify downloads by SHA-256, or SHA-512 where upstream publishes only that (`downloadVerified`): pinned versions hard-code the hash; for latest, resolve the concrete version first, then verify the upstream checksum (GitHub releases: `downloadGithubReleaseAsset`).
- New files and directories get an explicit mode; when modifying an existing file, omit `mode` to keep its permissions (`updateTextFile`). For a file that may or may not exist, pass `createMode` to `replaceFile`.
