# UninstallPro

**中文** · [English](#english)

Windows 卸载与残留清理工具。卸载程序后扫描并清理它留下的文件、注册表、服务和计划任务，并显示每个程序在磁盘上的真实占用。

[下载最新版](https://github.com/DreamlandMX/UninstallPro/releases/latest)

![所有程序](.github/screenshots/programs-zh.png)

| 卸载后扫描残留 | 空间占用 |
|---|---|
| ![卸载后扫描残留](.github/screenshots/leftovers-zh.png) | ![空间占用](.github/screenshots/space-zh.png) |

![垃圾清理](.github/screenshots/junk-zh.png)

<sub>截图使用的是浏览器预览里的演示数据，程序名和路径都是虚构的。</sub>

## 功能

- **卸载**：单个卸载、批量卸载（能静默的自动静默）、强制卸载（卸载程序坏了也能删干净）、商店应用卸载。卸载后扫描残留，按可信度分高 / 中 / 低三档，只默认勾选确定属于该程序的项。
- **安装追踪**：从 UninstallPro 里启动安装包，记下它新增了什么，以后卸得一干二净。
- **空间**：整盘扫描、按程序统计占用、已知缓存的清理、已卸载软件留下的文件夹。
- **清理**：垃圾清理、注册表、孤儿项（指向的文件已不存在的服务、计划任务、开机自启）、失效的快捷方式。
- **启动项与服务**、**浏览器扩展**（Chrome / Edge / Brave / Firefox，只读列出并标记可疑）。
- **更新与导出**：用 Windows 自带的 winget 查哪些程序有新版本；导出程序清单为 CSV 或 winget 清单。
- **命令行**：`UninstallPro-cli --list / --export / --uninstall`，详见 `UninstallPro-cli --help`。
- **可还原**：删除注册表前一律备份；每次清理都记在「卸载历史」里，可以一键还原（永久删除的文件除外）。
- **中英双语**：默认跟随系统语言，可在设置里切换；命令行用 `--lang zh` / `--lang en`。

不连接任何我们自己的服务器：只有 winget（查更新时）和你在设置里打开的「启动时检查 UninstallPro 新版本」（访问本仓库的 GitHub Releases）会联网。

## 运行要求

- Windows 10 21H2 及以上或 Windows 11，64 位。
- Microsoft Edge WebView2 运行时（Windows 11 自带；安装包缺了会自动下载）。
- 需要管理员权限，启动时会弹一次 UAC。命令行版的 `--list`、`--export` 不需要管理员。

程序目前**没有代码签名**，第一次运行时 Windows 可能提示「未知发布者」，开着「智能应用控制」的电脑会直接拦下。

## 数据存放位置

| 内容 | 位置 |
|---|---|
| 卸载历史、注册表备份 | `%LOCALAPPDATA%\UninstallPro\` |
| 运行日志（保留 14 天） | `%LOCALAPPDATA%\UninstallPro\logs\` |
| 界面缓存 | `%LOCALAPPDATA%\com.uninstallpro.app\` |

日志里会出现文件路径（含你的 Windows 用户名）和程序名称，**发给别人之前请自己看一遍**。日志不记注册表的值、文件内容或浏览器数据。

## 从源码构建

需要 Node.js 20+、Rust（stable，MSVC 工具链）和 Visual Studio 生成工具（C++ 桌面开发）。

```powershell
cd app
npm install
npm run dev                # 只看界面：浏览器打开 http://localhost:1420，使用演示数据
npm run tauri dev          # 开发运行桌面版
npm run check              # 类型检查
cd src-tauri
cargo test --lib           # 单元测试（先在 app 里运行一次 npm run build）
```

打包（单文件 exe + 命令行版 + NSIS 安装包，输出到 `dist\`）：

```powershell
powershell -ExecutionPolicy Bypass -File scripts\release.ps1
```

设置了环境变量 `UNINSTALLPRO_SIGN_THUMBPRINT`（证书库里代码签名证书的指纹）时会自动签名，否则跳过。证书和更新签名私钥都不要放进仓库。

## 测试

- `cargo test --lib`：纯逻辑的单元测试，不会改动你的电脑（只在 `HKCU\Software\UninstallProTest` 和临时文件夹里读写）。
- 真实的卸载、删除、清理只在 **Windows Sandbox** 里测：`sandbox\run.ps1` 在沙盒里装假程序再卸载。需要在「启用或关闭 Windows 功能」里打开 Windows Sandbox，并自己写一个 `.wsb`，把仓库文件夹映射进沙盒。

**不要在自己的电脑上用开发版去卸载真实程序来测试。**

## 许可证

[MIT](LICENSE)

---

<a id="english"></a>

# UninstallPro (English)

[中文](#uninstallpro) · **English**

A Windows uninstaller that cleans up leftovers. After a program's own uninstaller runs, UninstallPro finds and removes the files, registry keys, services and scheduled tasks it left behind, and shows how much disk space each program really uses.

[Download the latest release](https://github.com/DreamlandMX/UninstallPro/releases/latest)

![All programs](.github/screenshots/programs-en.png)

| Leftovers after uninstall | Disk space |
|---|---|
| ![Leftovers after uninstall](.github/screenshots/leftovers-en.png) | ![Disk space](.github/screenshots/space-en.png) |

![Junk cleanup](.github/screenshots/junk-en.png)

<sub>Screenshots use the demo data of the browser preview; program names and paths are made up.</sub>

## Features

- **Uninstall**: single, batch (silent where the program supports it), forced (works even when the program's uninstaller is broken) and Store apps. Leftovers are scanned afterwards and rated high / medium / low; only items that certainly belong to the program are selected by default.
- **Install tracing**: launch an installer from UninstallPro and it records what was added, so the program can be removed completely later.
- **Space**: full-drive scan, disk usage per program, cleanup of known caches, folders left by removed software.
- **Cleanup**: junk files, registry, orphans (services, scheduled tasks and startup entries whose files are gone), broken shortcuts.
- **Startup & services**, **browser extensions** (Chrome / Edge / Brave / Firefox, listed read-only with suspicious ones flagged).
- **Updates & export**: check for newer versions with the built-in winget; export the program list as CSV or a winget manifest.
- **Command line**: `UninstallPro-cli --list / --export / --uninstall`; see `UninstallPro-cli --help`.
- **Undo**: registry entries are always backed up before removal; every cleanup is recorded in History and can be restored with one click (except files deleted permanently).
- **Chinese and English**: follows the system language by default, switchable in Settings; the CLI takes `--lang zh` / `--lang en`.

It talks to no server of ours. Only winget (when checking for updates) and the optional "Check for UninstallPro updates at startup" setting (GitHub Releases of this repo) go online.

## Requirements

- Windows 10 21H2 or later, or Windows 11, 64-bit.
- Microsoft Edge WebView2 Runtime (included in Windows 11; the installer downloads it if missing).
- Administrator rights; UAC asks once at startup. The CLI's `--list` and `--export` don't need them.

The binaries are **not code-signed** yet. Windows may show "Unknown publisher" on first run, and PCs with Smart App Control turned on will block them.

## Where data is stored

| What | Where |
|---|---|
| Uninstall history, registry backups | `%LOCALAPPDATA%\UninstallPro\` |
| Logs (kept for 14 days) | `%LOCALAPPDATA%\UninstallPro\logs\` |
| UI cache | `%LOCALAPPDATA%\com.uninstallpro.app\` |

Logs contain file paths (including your Windows user name) and program names, so **read them before sending them to anyone**. They never record registry values, file contents or browser data.

## Building from source

Requires Node.js 20+, Rust (stable, MSVC toolchain) and the Visual Studio Build Tools (Desktop development with C++).

```powershell
cd app
npm install
npm run dev                # UI only: open http://localhost:1420 in a browser, uses demo data
npm run tauri dev          # run the desktop app in development
npm run check              # type check
cd src-tauri
cargo test --lib           # unit tests (run npm run build in app once first)
```

Packaging (single-file exe + CLI + NSIS installer, written to `dist\`):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\release.ps1
```

If the `UNINSTALLPRO_SIGN_THUMBPRINT` environment variable (thumbprint of a code-signing certificate in the certificate store) is set, the binaries are signed; otherwise signing is skipped. Never commit certificates or the updater signing key.

## Testing

- `cargo test --lib`: pure-logic unit tests that don't change your PC (they only read and write `HKCU\Software\UninstallProTest` and temp folders).
- Real uninstalls, deletions and cleanups are tested only in **Windows Sandbox**: `sandbox\run.ps1` installs fake programs in the sandbox and removes them. Turn on Windows Sandbox under "Turn Windows features on or off" and write your own `.wsb` that maps the repo folder into the sandbox.

**Don't test the development build by uninstalling real programs on your own PC.**

## License

[MIT](LICENSE)
