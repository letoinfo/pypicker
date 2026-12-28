# PyPicker

> 轻量、nvm 风格的 Python 版本管理器（Windows / macOS / Linux）｜命令名：`pp`

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

## 特性

- **多版本共存**：每个版本独立存放于 `versions\<版本>`（不可变目录），升级只增不改
- **一键切换系统默认**：`pp use 3.15.3`（方案 B：每版本一个系统 venv + `current` junction，PATH 只设一次）
- **随时取消系统默认**：`pp off`（版本、系统环境、注册表全部保留）
- **IDE 自动识别**：写入 PEP 514 注册表，PyCharm / VS Code 直接列出所有已装版本
- **全局 pip 与包 exe 原生可用**：系统环境是 venv（无 PEP 668 限制），`pip install` 产生的 exe 自动出现在命令行，无需手工拷贝
- **极简命令 + 中文别名 + 自定义别名**：`pp list` / `pp 列表`，`config.json` 里可自定义任意别名
- **下载体验**：断点续传、失败重试、SHA256 校验、GitHub / npmmirror 双源、代理支持
- **单文件 exe**：Rust 编写，无运行时依赖（约 7 MB）

## 安装

### 方式一：一行命令（Windows PowerShell）

```powershell
irm https://raw.githubusercontent.com/letosoft/pypicker/main/install.ps1 | iex
```

安装脚本会：

1. 在交互终端里**逐个询问安装位置**（直接回车用默认值）：程序安装目录 `InstallDir`、版本库根目录 `Root`、下载缓存 `Cache`、配置文件 `ConfigPath`；
2. 从 GitHub Releases 下载 `pypicker-x86_64-pc-windows-msvc.tar.gz` 到 `%TEMP%`，校验 SHA256，用系统 `tar.exe` 解压出 `pp.exe` 到 `InstallDir`，然后删除临时包；
3. 把 `InstallDir` 加入用户 `PATH`；
4. 非默认的 `Root` / `Cache` / `ConfigPath` 写入**用户环境变量** `PYPICKER_ROOT` / `PYPICKER_CACHE` / `PYPICKER_CONFIG`（默认位置不写变量）；
5. 运行 `pp init --yes` 生成配置文件，并打印所有位置的摘要。

参数（非交互/脚本场景）：

| 参数 | 默认 | 说明 |
|---|---|---|
| `-InstallDir <dir>` | `%LOCALAPPDATA%\pypicker\bin` | `pp.exe` 放置目录（同时加入用户 PATH） |
| `-Root <dir>` | 同 `InstallDir` | 版本库根目录（`versions` / `envs` / `current`） |
| `-Cache <dir>` | `%LOCALAPPDATA%\pypicker\cache` | 下载缓存目录 |
| `-ConfigPath <file>` | `%APPDATA%\pypicker\config.json` | 配置文件路径 |
| `-Version <tag\|latest>` | `latest` | 安装的发布版本 |
| `-NoPrompt` | — | 不询问位置，直接用默认值/参数（CI、脚本用） |
| `-NoModifyPath` | — | 不修改用户 PATH |
| `-NoInit` | — | 跳过 `pp init` |

例：装到 D 盘且不交互：

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/letosoft/pypicker/main/install.ps1))) `
  -InstallDir 'D:\DevTools\PyPicker' -Root 'D:\DevTools\PyPicker' -Cache 'D:\DevWorks\Caches\pypicker' -ConfigPath 'D:\DevWorks\PyPicker\config.json' -NoPrompt
```

### 方式二：手动解压

下载 Releases 中的 `pypicker-x86_64-pc-windows-msvc.tar.gz`，解压出 `pp.exe` 放到任意目录并加入 `PATH`。

### 方式三：从源码构建

```powershell
git clone https://github.com/letosoft/pypicker
cd pypicker
cargo build --release
# 产物：target\release\pp.exe
```

### 安装后各文件位置（路径总览）

| 内容 | 默认位置 | 覆盖方式（优先级：环境变量 > config.json） |
|---|---|---|
| 程序本体 | `%LOCALAPPDATA%\pypicker\bin\pp.exe` | `install.ps1 -InstallDir`（安装时选择） |
| 版本库根目录 `root` | `pp.exe` 所在目录 | `PYPICKER_ROOT` 或 `config.json` 的 `root` |
| 解释器（不可变） | `<root>\versions\<版本>\` | 跟随 `root` |
| 系统环境（venv） | `<root>\envs\<版本>\` | 跟随 `root` |
| 当前默认槽位 | `<root>\current`（junction） | 跟随 `root` |
| 下载缓存 | `%LOCALAPPDATA%\pypicker\cache\` | `PYPICKER_CACHE` 或 `config.json` 的 `cache` |
| 配置文件 | `%APPDATA%\pypicker\config.json` | `PYPICKER_CONFIG` 环境变量（仅环境变量） |
| 用户 PATH | `<InstallDir>`（安装时加入） | 安装时 `-NoModifyPath` 可跳过 |
| IDE 识别 | `HKCU\Software\Python\PyPicker\<tag>` | `pp ins` / `pp uni` 自动维护 |

安装过程中的临时文件：`%TEMP%\pypicker-<tag>.tar.gz`（解压后删除）。`pp ins` 的下载归档保留在缓存目录（原始文件名如 `cpython-3.15.3+20261215-x86_64-pc-windows-msvc-install_only_stripped.tar.gz`），`pp uni <版本> --purge` 可一并删除。

## 快速开始

```powershell
pp init                 # 首次配置（交互式，可设置版本根目录 / 缓存 / 语言 / 下载源）
pp rel                  # 查看远端可安装版本
pp ins 3.15.3           # 安装（自动创建系统环境 + PEP 514 注册）
pp use 3.15.3           # 设为系统默认（新开终端生效）
pp cur                  # 查看当前默认
pp list                 # 查看本地版本
pp off                  # 取消系统默认
pp uni 3.15.3           # 卸载（加 --purge 同时删除缓存归档）
```

网络较慢时可临时切换镜像/代理（不写入配置）：

```powershell
pp rel --mirror npmmirror
pp ins 3.15.3 --mirror npmmirror
pp ins 3.15.3 --mirror npmmirror --proxy http://127.0.0.1:7897
```

## 命令一览

| 命令 | 别名 | 说明 |
|---|---|---|
| `list` | `ls` / `列表` | 列出本地已安装版本（标记当前） |
| `rel` | `releases` / `remote` / `远端` | 列出远端可安装版本 |
| `ins <版本>` | `i` / `install` / `安装` | 安装版本（支持 `3.15` 取最新补丁） |
| `uni <版本>` | `u` / `uninstall` / `卸载` | 卸载版本（`--purge` 同时删缓存） |
| `use <版本>` | `切换` / `启用` | 设为系统默认 |
| `off` | `none` / `取消` / `停用` | 取消系统默认 |
| `cur` | `current` / `当前` | 显示当前生效版本 |
| `cfg` | `config` / `配置` | 查看配置 |
| `doc` | `doctor` / `体检` | 环境诊断 |
| `init` | `初始化` | 初始化配置（`--yes` 非交互） |
| `up` | `update` / `更新` | 自更新 |

## 工作原理（方案 B）

```
<root>\
  versions\<版本>\     不可变的解释器（python-build-standalone）
  envs\<版本>\         每版本一个系统 venv，pip install 只写这里
  current  ──junction──▶ envs\<当前版本>
```

- `ins`：下载 → SHA256 → 解压 `versions\<版本>` → `python -m venv envs\<版本>` → 写 PEP 514 注册表
- `use`：`current` junction 指向 `envs\<版本>`；用户 PATH 固定两条 `<root>\current` 与 `<root>\current\Scripts`，切换版本时 PATH 不变
- `off`：删除 `current` junction 与 PATH 两条，版本 / 系统环境 / 注册保留
- **为什么用 venv 作为系统环境**：python-build-standalone 带 `EXTERNALLY-MANAGED`（PEP 668），不能直接 `pip install`；venv 无此限制，且包按版本隔离——`pp use 3.15.3` 时装进 `envs\3.15.3`，切到 3.14 后互不可见
- **为什么 `current` 用 junction**：Windows 无需管理员权限；Python 的 venv 记录的是绝对路径，切换只改链接，不移动任何文件

## 配置

配置文件位置：`PYPICKER_CONFIG` 指定，否则 `%APPDATA%\pypicker\config.json`（Unix：`~/.config/pypicker/config.json`）。

```json
{
  "root": "D:\\DevTools\\PyPicker",
  "cache": "D:\\DevWorks\\Caches\\pypicker",
  "lang": null,
  "mirror": null,
  "aliases": { "快装": "ins 3.15", "ls2": "list" }
}
```

| 字段 | 说明 |
|---|---|
| `root` | 版本库根目录（默认：`pp.exe` 所在目录） |
| `cache` | 下载缓存目录（默认：`%LOCALAPPDATA%\pypicker\cache`） |
| `lang` | `zh-CN` / `en-US` / `null`（自动） |
| `mirror` | `github`（默认）或 `npmmirror` |
| `aliases` | 自定义命令别名（支持多词替换，如 `"快装": "ins 3.15"`） |

环境变量（**优先级高于 config.json**；`install.ps1` 安装时选择的非默认位置会自动写入对应用户变量）：

| 变量 | 默认值 | 对应 config.json 字段 | 说明 |
|---|---|---|---|
| `PYPICKER_CONFIG` | `%APPDATA%\pypicker\config.json` | —（仅环境变量） | 配置文件路径本身 |
| `PYPICKER_ROOT` | `pp.exe` 所在目录 | `root` | 版本库根目录（`versions` / `envs` / `current`） |
| `PYPICKER_CACHE` | `%LOCALAPPDATA%\pypicker\cache` | `cache` | 下载缓存目录 |
| `PYPICKER_LANG` | 自动（系统语言） | `lang` | 界面语言：`zh-CN` / `en-US` |
| `PYPICKER_MIRROR` | `github` | `mirror` | 下载源：`github` / `npmmirror` |
| `PYPICKER_PROXY` | 无 | —（仅环境变量） | HTTP 代理，如 `http://127.0.0.1:7897` |
| `PYPICKER_REPO` | 源码内置仓库 | —（仅环境变量） | `pp up` 自更新的 GitHub 仓库（`owner/repo`） |

临时覆盖（不改配置）：命令行参数 `--mirror` / `--proxy` 优先级最高，如 `pp ins 3.15.3 --mirror npmmirror`。

## 与 PyCharm / IDE

`pp ins` 时自动写入 `HKCU\Software\Python\PyPicker\<tag>`（PEP 514：`SysVersion`、`Version`、`InstallPath`、`ExecutablePath`）。PyCharm 新建项目时在解释器列表里选择 `PyPicker 3.15.3` 即可，指向的是 `envs\<版本>` 系统环境，`pip install` 直接生效。

## 常见问题

- **`pp use` 后当前终端没生效？** 已打开的终端不会刷新环境变量，新开一个窗口即可。
- **卸载版本前？** 先 `pp off` 取消系统默认，否则 `pp uni` 会拒绝。
- **镜像没有 sha256？** npmmirror 不提供哈希时跳过校验（gzip 解压仍会校验数据完整性）；GitHub 源会校验 `sha256`。
- **版本目录被删会怎样？** 依赖它的 `envs\<版本>` 会失效，需要 `pp uni` 后重装。

## 开发

```powershell
cargo build              # debug
cargo build --release    # release（约 7 MB 单 exe）
.\scripts\release.ps1    # 打包 dist/pypicker-x86_64-pc-windows-msvc.tar.gz + .sha256
```

源码结构：

| 文件 | 职责 |
|---|---|
| `src/cli.rs` | clap 命令、别名、中文别名 |
| `src/config.rs` | 配置文件读写与默认值 |
| `src/i18n.rs` | zh-CN / en-US 文案与系统语言检测 |
| `src/source.rs` | GitHub / npmmirror 数据源、平台筛选、版本解析 |
| `src/sys.rs` | junction、用户 PATH、PEP 514 注册表、环境广播 |
| `src/commands.rs` | 各命令实现（rel / ins / uni / use / off / init / up …） |

## 许可

[MIT](LICENSE)
