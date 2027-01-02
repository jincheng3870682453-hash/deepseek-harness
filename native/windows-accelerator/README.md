# Windows startup accelerator (optional)

Zero-dependency Rust components that reduce Windows desktop startup I/O and
provide an instant native splash and resident single-instance supervisor.
Everything here is **opt-in** at build time with
`DSH_DESKTOP_WINDOWS_FAST_LAUNCHER=1`; default builds are unchanged.

## Components

| Binary | Role |
| --- | --- |
| `dsh-pack.exe` | Builds one `DSHPACK1` file from dependency roots using a bounded 4-thread reader. Output is byte-format compatible with `buildModulePack` in `@deepseek-ai/dsh-app-boot` and consumed by `assets/module-pack-hook.mjs`. |
| `dsh-fast.exe` | Native Win32 supervisor: shows a splash in a few milliseconds, cleans `ELECTRON_RUN_AS_NODE` / `NODE_OPTIONS` / `NODE_COMPILE_CACHE`, spawns `DeepSeek Harness.exe`, then stays resident behind a per-user named pipe so later double-clicks wake in milliseconds. |

Both binaries link only Win32 system libraries (`kernel32`, `user32`, `gdi32`,
`advapi32`) and have no external crates. `cargo build --release --locked
--features win-launcher` on Windows produces both binaries.

## Contracts

`dsh-pack --out <pack> [--threads N] [--max-file-bytes N] <root> [<extra_root>...]`

- Header: `"DSHPACK1"` + `u64 LE` index length.
- Index: `<count>\n` then `<offset>\t<length>\t<format>\t<fileURL>\n`.
- Format: `0` commonjs, `1` module, `2` json. Top-level `"type": "module"` is
  detected by scanning JSON depth, avoiding false positives from nested
  `"type": "git"` entries or descriptions.
- Writes a temporary file and replaces the destination atomically.

`dsh-fast [--quit]`

- First launch creates a per-user pipe (`\\.\pipe\dsh-fast-core-v1-<user>`),
  displays the native splash, and supervises the Electron executable resolved
  from the launcher's directory (beside it, one level up, or two levels up for
  `resources/native/`).
- Subsequent launches send `WAKE` to the resident supervisor and return.
- `--quit` sends `QUIT` to close the supervised instance.

Environment overrides: `DSH_FAST_APP` (target executable), `DSH_FAST_PIPE`
(pipe name), `DSH_FAST_LOG` (append-only trace; disabled by default),
`DSH_FAST_SPLASH=0` (hide native splash).
`DSH_MODULE_PACK=0` disables the module pack hook and falls back to disk.

## Packaging and safety

When `DSH_DESKTOP_WINDOWS_FAST_LAUNCHER=1`:

1. `prepare-runtime.ts` builds both binaries, copies `hook.mjs` /
   `register.mjs` into the runtime's `module-pack/` directory, and generates
   `modules.bin` with `dsh-pack.exe`.
2. `electron-builder-config.mjs` adds `dsh-fast.exe` as
   `resources/native/dsh-fast.exe` to Windows `extraResources`.
3. `installer.nsh` repoints the Start Menu and desktop shortcuts (and the
   post-install launch link) to `resources/native/dsh-fast.exe` when that file
   is present.

A stale pack (sentinel mtime newer than the pack) or a missing register file
falls back to normal disk loading; the launcher resolves missing target
executables by doing nothing rather than spawning the wrong binary.
