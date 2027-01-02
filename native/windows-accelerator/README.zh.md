# Windows 启动加速器（可选）

零外部依赖的 Rust 组件，用于降低 Windows 桌面启动阶段的文件 I/O，并提供毫秒级原生启动画面与常驻单实例监督。全部通过构建期环境变量 `DSH_DESKTOP_WINDOWS_FAST_LAUNCHER=1` 显式开启；默认构建不受影响。

## 组件

| 二进制 | 职责 |
| --- | --- |
| `dsh-pack.exe` | 以 4 线程有界并发把依赖目录打成单个 `DSHPACK1` 文件，格式与 `@deepseek-ai/dsh-app-boot` 的 `buildModulePack` 完全兼容，由 `assets/module-pack-hook.mjs` 消费。 |
| `dsh-fast.exe` | 原生 Win32 监督进程：毫秒级显示启动画面，清理 `ELECTRON_RUN_AS_NODE` / `NODE_OPTIONS` / `NODE_COMPILE_CACHE`，拉起 `DeepSeek Harness.exe`，随后常驻在按用户隔离的命名管道之后，后续双击毫秒级唤醒。 |

两个二进制仅链接 Win32 系统库（`kernel32`、`user32`、`gdi32`、`advapi32`），无第三方 crate。在 Windows 上执行 `cargo build --release --locked --features win-launcher` 即可构建。

## 契约

`dsh-pack --out <pack> [--threads N] [--max-file-bytes N] <root> [<extra_root>...]`

- 文件头：`"DSHPACK1"` + `u64 LE` 索引长度。
- 索引：`<count>\n`，随后每行 `<offset>\t<length>\t<format>\t<fileURL>\n`。
- 格式码：`0` commonjs、`1` module、`2` json；只识别顶层 `"type": "module"`，不会被嵌套的 `"type": "git"` 或描述文本误导。
- 先写临时文件再原子替换目标。

`dsh-fast [--quit]`

- 首次运行创建按用户隔离的管道（`\\.\pipe\dsh-fast-core-v1-<user>`），显示原生启动画面并监督从自身所在目录（同级、上一级或 `resources/native/` 下的上两级）推导出的 Electron 可执行文件。
- 再次运行向常驻进程发送 `WAKE` 后立即返回。
- `--quit` 发送 `QUIT` 关闭被监督实例。

环境变量：`DSH_FAST_APP`（目标可执行文件）、`DSH_FAST_PIPE`（管道名）、`DSH_FAST_LOG`（追加日志，默认关闭）、`DSH_FAST_SPLASH=0`（隐藏原生启动画面）。`DSH_MODULE_PACK=0` 关闭模块包 hook 并回退磁盘加载。

## 打包与安全

开启 `DSH_DESKTOP_WINDOWS_FAST_LAUNCHER=1` 后：

1. `prepare-runtime.ts` 构建两个二进制，复制 `hook.mjs` / `register.mjs` 到 runtime 的 `module-pack/` 目录，并用 `dsh-pack.exe` 生成 `modules.bin`。
2. `electron-builder-config.mjs` 把 `dsh-fast.exe` 作为 `resources/native/dsh-fast.exe` 加入 Windows `extraResources`。
3. `installer.nsh` 在文件存在时把开始菜单、桌面快捷方式与安装后启动链接指向 `resources/native/dsh-fast.exe`。

模块包哨兵文件 mtime 比包更新、或 register 文件缺失时自动回退磁盘加载；监督进程找不到目标可执行文件时直接退出，不会误启动其他程序。
