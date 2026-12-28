use anyhow::{Context, Result, anyhow, bail};
use std::fs::File;
use std::io::{BufReader, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::cli::{Cli, Command};
use crate::config::Config;
use crate::i18n::{self, Lang};
use crate::source::{self, Asset, DistVersion};
use crate::sys;

/// Resolve user-defined aliases from config.json before clap parses argv.
/// Supports single-word aliases and multi-word replacements (e.g. "快装": "ins 3.15").
pub fn apply_aliases(mut args: Vec<String>) -> Vec<String> {
    if args.len() >= 2 && !args[1].starts_with('-') {
        if let Ok(cfg) = Config::load() {
            if let Some(mapped) = cfg.aliases.get(&args[1]) {
                let parts: Vec<String> = mapped.split_whitespace().map(str::to_string).collect();
                if !parts.is_empty() {
                    let rest: Vec<String> = args.drain(2..).collect();
                    args.truncate(1);
                    args.extend(parts);
                    args.extend(rest);
                }
            }
        }
    }
    args
}

pub fn run(cli: Cli, lang: Lang) -> Result<()> {
    let mut cfg = Config::load()?;
    let lang = cfg
        .lang
        .as_deref()
        .and_then(i18n::parse_lang)
        .unwrap_or(lang);
    let mirror = cli
        .mirror
        .clone()
        .or_else(|| std::env::var("PYPICKER_MIRROR").ok().filter(|s| !s.is_empty()))
        .or_else(|| cfg.mirror.clone());
    let proxy = cli
        .proxy
        .clone()
        .or_else(|| std::env::var("PYPICKER_PROXY").ok().filter(|s| !s.is_empty()));

    let Some(cmd) = cli.command else {
        use clap::CommandFactory;
        let mut c = Cli::command();
        c.print_help()?;
        return Ok(());
    };

    // First-run guide: only when config.json does not exist yet and stdin is a
    // terminal (never blocks scripts / CI). `pyp init` skips the guide.
    if !matches!(cmd, Command::Init { .. })
        && !Config::path().exists()
        && std::io::stdin().is_terminal()
    {
        first_run_prompt(lang)?;
        cfg = Config::load()?;
    }

    match cmd {
        Command::List => cmd_list(&cfg, lang),
        Command::Rel => cmd_rel(&cfg, lang, mirror.as_deref(), proxy.as_deref()),
        Command::Ins { version } => {
            cmd_ins(&cfg, lang, mirror.as_deref(), proxy.as_deref(), &version)
        }
        Command::Uni { version, purge } => cmd_uni(&cfg, lang, &version, purge),
        Command::Cfg => cmd_cfg(&cfg, lang),
        Command::Cur => cmd_cur(&cfg, lang),
        Command::Doc => cmd_doc(&cfg, lang),
        Command::Use { version } => cmd_use(&cfg, lang, &version),
        Command::Off => cmd_off(&cfg, lang),
        Command::Init {
            root,
            cache,
            lang: lang_opt,
            mirror: mirror_opt,
            yes,
        } => cmd_init(&cfg, lang, root, cache, lang_opt, mirror_opt, yes),
        Command::Up => cmd_up(&cfg, lang, proxy.as_deref()),
    }
}

/// GitHub repo used by `pp up`. Placeholder until the project is published;
/// override at runtime with PYPICKER_REPO=owner/repo.
const UPDATE_REPO: &str = "<owner>/pypicker";

fn version_gt(a: &str, b: &str) -> bool {
    let ka = source::version_key(a.trim_start_matches('v'));
    let kb = source::version_key(b.trim_start_matches('v'));
    ka > kb
}

fn cmd_up(cfg: &Config, lang: Lang, proxy: Option<&str>) -> Result<()> {
    let current = env!("CARGO_PKG_VERSION");
    let repo = std::env::var("PYPICKER_REPO")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| UPDATE_REPO.to_string());
    if repo.contains('<') {
        bail!(
            "update repo is not configured yet (set PYPICKER_REPO=owner/repo or replace UPDATE_REPO in source)"
        );
    }

    if lang == Lang::ZhCn {
        println!("当前版本 {current}，检查更新 ...");
    } else {
        println!("Current version {current}, checking for updates ...");
    }

    let agent = source::agent(proxy);
    let api = format!("https://api.github.com/repos/{repo}/releases/latest");
    let resp = agent
        .get(&api)
        .set("User-Agent", "pypicker")
        .set("Accept", "application/vnd.github+json")
        .call()
        .with_context(|| format!("failed to query {api}"))?;
    let json: serde_json::Value = serde_json::from_str(&resp.into_string()?)?;
    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let latest = tag.trim_start_matches('v').to_string();
    if latest.is_empty() {
        bail!("unexpected GitHub response: no tag_name");
    }
    if !version_gt(&latest, current) {
        if lang == Lang::ZhCn {
            println!("已是最新版本 {current}");
        } else {
            println!("Already up to date ({current})");
        }
        return Ok(());
    }

    let triple = source::current_triple()?;
    let asset_name = format!("pypicker-{triple}.tar.gz");
    let empty = Vec::new();
    let assets = json
        .get("assets")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let found = assets
        .iter()
        .find(|a| a.get("name").and_then(|n| n.as_str()) == Some(asset_name.as_str()))
        .ok_or_else(|| anyhow!("asset {asset_name} not found in release {tag}"))?;
    let url = found
        .get("browser_download_url")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let size = found.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
    let sha256 = found
        .get("digest")
        .and_then(|v| v.as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::to_string);

    std::fs::create_dir_all(&cfg.cache)?;
    let archive = cfg.cache.join(&asset_name);
    let asset = Asset {
        name: asset_name.clone(),
        size,
        url,
        sha256,
    };
    if lang == Lang::ZhCn {
        println!("下载 {asset_name} ({}) ...", mb(size));
    } else {
        println!("Downloading {asset_name} ({}) ...", mb(size));
    }
    download_asset(&asset, &archive, proxy)?;

    if let Some(sha) = &asset.sha256 {
        let got = sha256_file(&archive)?;
        if !got.eq_ignore_ascii_case(sha) {
            bail!("SHA256 mismatch: expected {sha}, got {got}");
        }
    }

    let new_exe = extract_update_exe(&archive, &cfg.cache)?;
    replace_self(&new_exe)?;
    let _ = std::fs::remove_dir_all(cfg.cache.join(".update"));

    if lang == Lang::ZhCn {
        println!("已更新到 {latest}（下次运行生效）");
    } else {
        println!("Updated to {latest} (takes effect on next run)");
    }
    Ok(())
}

fn extract_update_exe(archive: &Path, cache_dir: &Path) -> Result<PathBuf> {
    let tmp = cache_dir.join(".update");
    if tmp.exists() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    std::fs::create_dir_all(&tmp)?;
    let file = File::open(archive)?;
    let decoder = flate2::read::GzDecoder::new(BufReader::new(file));
    let mut tar = tar::Archive::new(decoder);
    tar.unpack(&tmp)
        .with_context(|| format!("failed to extract {}", archive.display()))?;

    let exe_name = if cfg!(windows) { "pp.exe" } else { "pp" };
    fn find(dir: &Path, name: &str) -> Option<PathBuf> {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file() && e.file_name().to_string_lossy() == name {
                    return Some(p);
                }
                if p.is_dir() {
                    if let Some(f) = find(&p, name) {
                        return Some(f);
                    }
                }
            }
        }
        None
    }
    find(&tmp, exe_name).ok_or_else(|| anyhow!("{exe_name} not found in update archive"))
}

/// Replace the running executable with the freshly downloaded one.
/// On Windows the running exe is renamed to `pp.old` first, then the new exe
/// is copied into place (takes effect on next launch).
fn replace_self(new_exe: &Path) -> Result<()> {
    let cur = std::env::current_exe().context("cannot locate current executable")?;
    #[cfg(windows)]
    {
        let old = cur.with_extension("old");
        if old.exists() {
            let _ = std::fs::remove_file(&old);
        }
        std::fs::rename(&cur, &old)
            .with_context(|| format!("failed to move {}", cur.display()))?;
        if let Err(e) = std::fs::copy(new_exe, &cur) {
            let _ = std::fs::rename(&old, &cur);
            return Err(e).with_context(|| format!("failed to write {}", cur.display()));
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::copy(new_exe, &cur)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perm = std::fs::metadata(&cur)?.permissions();
            perm.set_mode(0o755);
            std::fs::set_permissions(&cur, perm)?;
        }
    }
    Ok(())
}

fn prompt(lang: Lang, zh: &str, en: &str, default: &str) -> Result<String> {
    let label = match lang {
        Lang::ZhCn => zh,
        Lang::EnUs => en,
    };
    print!("{label} [{default}]: ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    let n = std::io::stdin().read_line(&mut line)?;
    if n == 0 {
        return Ok(default.to_string());
    }
    let t = line.trim();
    Ok(if t.is_empty() {
        default.to_string()
    } else {
        t.to_string()
    })
}

fn interactive_init(lang: Lang, base: &Config) -> Result<Config> {
    let mut cfg = base.clone();
    let root = prompt(
        lang,
        "版本根目录",
        "Root dir",
        &cfg.root.to_string_lossy(),
    )?;
    cfg.root = PathBuf::from(root);
    let cache = prompt(
        lang,
        "下载缓存目录",
        "Cache dir",
        &cfg.cache.to_string_lossy(),
    )?;
    cfg.cache = PathBuf::from(cache);

    let lang_def = cfg.lang.clone().unwrap_or_else(|| "auto".to_string());
    let l = prompt(
        lang,
        "界面语言 (zh-CN/en-US/auto)",
        "Language (zh-CN/en-US/auto)",
        &lang_def,
    )?;
    cfg.lang = match l.to_ascii_lowercase().as_str() {
        "auto" => None,
        "zh" | "zh-cn" | "zh_cn" => Some("zh-CN".to_string()),
        "en" | "en-us" | "en_us" => Some("en-US".to_string()),
        _ => {
            eprintln!("无效语言 `{l}`，使用 auto / invalid language, using auto");
            None
        }
    };

    let mirror_def = cfg.mirror.clone().unwrap_or_else(|| "github".to_string());
    let m = prompt(
        lang,
        "下载源 (github/npmmirror)",
        "Mirror (github/npmmirror)",
        &mirror_def,
    )?;
    cfg.mirror = match m.to_ascii_lowercase().as_str() {
        "github" => None,
        "npmmirror" => Some("npmmirror".to_string()),
        _ => {
            eprintln!("无效下载源 `{m}`，使用 github / invalid mirror, using github");
            None
        }
    };

    cfg.save()?;
    match lang {
        Lang::ZhCn => println!("配置已写入: {}", Config::path().display()),
        Lang::EnUs => println!("Config written: {}", Config::path().display()),
    }
    Ok(cfg)
}

fn first_run_prompt(lang: Lang) -> Result<()> {
    let q = match lang {
        Lang::ZhCn => "检测到首次使用：尚未设定下载、版本与缓存位置。是否现在进行设置？[Y/n] ",
        Lang::EnUs => {
            "First run: download, version and cache locations are not configured. Configure now? [Y/n] "
        }
    };
    print!("{q}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    let n = std::io::stdin().read_line(&mut line)?;
    let ans = line.trim().to_ascii_lowercase();
    let yes = n == 0 || ans.is_empty() || matches!(ans.as_str(), "y" | "yes" | "是");
    if yes {
        let base = Config::default();
        interactive_init(lang, &base)?;
    } else {
        // Record the skip so the guide is not repeated on every run.
        Config::default().save()?;
        match lang {
            Lang::ZhCn => println!("已跳过，将使用默认路径（可随时运行 `pyp init` 修改）。"),
            Lang::EnUs => println!("Skipped; defaults will be used (run `pyp init` anytime)."),
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_init(
    cfg: &Config,
    lang: Lang,
    root: Option<String>,
    cache: Option<String>,
    lang_opt: Option<String>,
    mirror_opt: Option<String>,
    yes: bool,
) -> Result<()> {
    let mut base = cfg.clone();
    if let Some(r) = root {
        base.root = PathBuf::from(r);
    }
    if let Some(c) = cache {
        base.cache = PathBuf::from(c);
    }
    if let Some(l) = lang_opt {
        base.lang = match l.to_ascii_lowercase().as_str() {
            "auto" => None,
            "zh" | "zh-cn" | "zh_cn" => Some("zh-CN".to_string()),
            "en" | "en-us" | "en_us" => Some("en-US".to_string()),
            _ => bail!("invalid --lang value: {l} (expected zh-CN / en-US / auto)"),
        };
    }
    if let Some(m) = mirror_opt {
        base.mirror = match m.to_ascii_lowercase().as_str() {
            "github" => None,
            "npmmirror" => Some("npmmirror".to_string()),
            _ => bail!("invalid --mirror value: {m} (expected github / npmmirror)"),
        };
    }
    #[cfg(windows)]
    {
        base.root = PathBuf::from(base.root.to_string_lossy().replace('/', "\\"));
        base.cache = PathBuf::from(base.cache.to_string_lossy().replace('/', "\\"));
    }

    let final_cfg = if yes {
        base.save()?;
        match lang {
            Lang::ZhCn => println!("配置已写入: {}", Config::path().display()),
            Lang::EnUs => println!("Config written: {}", Config::path().display()),
        }
        base
    } else {
        interactive_init(lang, &base)?
    };

    match lang {
        Lang::ZhCn => println!("当前配置:"),
        Lang::EnUs => println!("Current config:"),
    }
    println!("  config: {}", Config::path().display());
    println!("  root  : {}", final_cfg.root.display());
    println!("  cache : {}", final_cfg.cache.display());
    println!(
        "  lang  : {}",
        final_cfg.lang.clone().unwrap_or_else(|| "auto".into())
    );
    println!(
        "  mirror: {}",
        final_cfg.mirror.clone().unwrap_or_else(|| "github".into())
    );
    Ok(())
}

fn installed_versions(cfg: &Config) -> Vec<String> {
    let mut out = Vec::new();
    let dir = cfg.versions_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                if let Some(name) = entry.file_name().to_str() {
                    if !name.starts_with('.') {
                        out.push(name.to_string());
                    }
                }
            }
        }
    }
    out.sort();
    out
}

fn current_version(cfg: &Config) -> Option<String> {
    let link = cfg.current_link();
    std::fs::read_link(&link)
        .ok()
        .and_then(|t| t.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()))
}

fn cmd_list(cfg: &Config, lang: Lang) -> Result<()> {
    let versions = installed_versions(cfg);
    if versions.is_empty() {
        println!("{}", i18n::t(lang, "no_versions"));
        return Ok(());
    }
    let current = current_version(cfg);
    println!("{} ({}):", i18n::t(lang, "installed_versions"), versions.len());
    for v in versions {
        let mark = if current.as_deref() == Some(v.as_str()) {
            if lang == Lang::ZhCn {
                "  [当前]"
            } else {
                "  [current]"
            }
        } else {
            ""
        };
        println!("  {v}{mark}");
    }
    Ok(())
}

fn mb(size: u64) -> String {
    format!("{:.1} MB", size as f64 / 1_048_576.0)
}

fn cmd_rel(cfg: &Config, lang: Lang, mirror: Option<&str>, proxy: Option<&str>) -> Result<()> {
    let (tag, assets) = source::fetch_latest_assets(mirror, proxy)?;
    let versions = source::select_versions(&tag, &assets)?;
    let triple = source::current_triple()?;
    let installed = installed_versions(cfg);

    if lang == Lang::ZhCn {
        println!("远端可安装版本（build {tag}，平台 {triple}）:");
    } else {
        println!("Available versions (build {tag}, platform {triple}):");
    }
    for v in &versions {
        let mark = if installed.iter().any(|i| i == &v.version) {
            if lang == Lang::ZhCn {
                "  [已安装]"
            } else {
                "  [installed]"
            }
        } else {
            ""
        };
        println!(
            "  {:<8} {:<10} {}{}",
            v.version,
            mb(v.asset.size),
            v.asset.name,
            mark
        );
    }
    Ok(())
}

fn cmd_ins(
    cfg: &Config,
    lang: Lang,
    mirror: Option<&str>,
    proxy: Option<&str>,
    version_arg: &str,
) -> Result<()> {
    let (tag, assets) = source::fetch_latest_assets(mirror, proxy)?;
    let versions = source::select_versions(&tag, &assets)?;
    let dv = source::resolve_version(&versions, version_arg).ok_or_else(|| {
        anyhow!("version {version_arg} not found in remote list (build {tag}); run `pyp rel`")
    })?;

    let target = cfg.versions_dir().join(&dv.version);
    if target.is_dir() {
        if lang == Lang::ZhCn {
            println!("{} 已安装（{}）", dv.version, target.display());
        } else {
            println!("{} is already installed ({})", dv.version, target.display());
        }
        return Ok(());
    }

    std::fs::create_dir_all(cfg.versions_dir())
        .with_context(|| format!("failed to create {}", cfg.versions_dir().display()))?;
    std::fs::create_dir_all(&cfg.cache)
        .with_context(|| format!("failed to create {}", cfg.cache.display()))?;

    let archive = cfg.cache.join(&dv.asset.name);
    let cached = std::fs::metadata(&archive)
        .map(|m| dv.asset.size > 0 && m.len() == dv.asset.size)
        .unwrap_or(false);
    if cached {
        if lang == Lang::ZhCn {
            println!("复用缓存: {}", archive.display());
        } else {
            println!("Using cached archive: {}", archive.display());
        }
    } else {
        if lang == Lang::ZhCn {
            println!("下载 {} ({}) ...", dv.asset.name, mb(dv.asset.size));
        } else {
            println!("Downloading {} ({}) ...", dv.asset.name, mb(dv.asset.size));
        }
        download_asset(&dv.asset, &archive, proxy)?;
    }

    if let Some(sha) = &dv.asset.sha256 {
        let got = sha256_file(&archive)?;
        if !got.eq_ignore_ascii_case(sha) {
            bail!("SHA256 mismatch: expected {sha}, got {got}");
        }
        if lang == Lang::ZhCn {
            println!("SHA256 校验通过");
        } else {
            println!("SHA256 verified");
        }
    } else if lang == Lang::ZhCn {
        println!("提示: 当前镜像未提供 sha256，跳过哈希校验（gzip 解压仍会校验数据完整性）");
    } else {
        println!("Note: mirror provides no sha256, skipping hash check (gzip CRC still checked)");
    }

    extract_archive(&archive, &cfg.versions_dir(), &dv.version)?;

    match verify_install(&target) {
        Ok(ver) => {
            if lang == Lang::ZhCn {
                println!("安装完成: {} (build {}) ({})", dv.version, dv.build, ver);
            } else {
                println!("Installed: {} (build {}) ({})", dv.version, dv.build, ver);
            }
        }
        Err(e) => {
            if lang == Lang::ZhCn {
                println!("安装完成: {} (build {})，但验证执行失败: {e}", dv.version, dv.build);
            } else {
                println!(
                    "Installed: {} (build {}), but verification failed: {e}",
                    dv.version, dv.build
                );
            }
        }
    }

    // Scheme B: create the per-version system environment and register PEP 514
    // so the IDE (PyCharm etc.) can discover this version right after install.
    let env_dir = cfg.envs_dir().join(&dv.version);
    if !env_dir.is_dir() {
        match create_venv(&target, &env_dir) {
            Ok(()) => {
                if lang == Lang::ZhCn {
                    println!("已创建系统环境: {}", env_dir.display());
                } else {
                    println!("Created system env: {}", env_dir.display());
                }
            }
            Err(e) => {
                if lang == Lang::ZhCn {
                    eprintln!(
                        "警告: 创建系统环境失败（{e}），可稍后执行 `pyp use {}` 重试",
                        dv.version
                    );
                } else {
                    eprintln!(
                        "warn: failed to create system env ({e}); run `pyp use {}` later",
                        dv.version
                    );
                }
            }
        }
    }
    if env_dir.is_dir() {
        if let Err(e) = sys::register_pep514(&dv.version, &env_dir) {
            if lang == Lang::ZhCn {
                eprintln!("警告: 写入 PEP 514 注册表失败: {e}");
            } else {
                eprintln!("warn: PEP 514 registry update failed: {e}");
            }
        }
    }
    Ok(())
}

fn cmd_uni(cfg: &Config, lang: Lang, version: &str, purge: bool) -> Result<()> {
    let dir = cfg.versions_dir().join(version);
    let env_dir = cfg.envs_dir().join(version);
    if !dir.is_dir() && !env_dir.is_dir() {
        bail!("version {version} is not installed");
    }

    let link = cfg.current_link();
    if std::fs::symlink_metadata(&link).is_ok() {
        if let Ok(target) = std::fs::read_link(&link) {
            let ts = target.to_string_lossy();
            if ts.ends_with(version) {
                bail!(
                    "{version} is the current system default; run `pyp off` first ({} 当前是系统默认版本，请先 `pyp off`)",
                    version
                );
            }
        }
    }

    if dir.is_dir() {
        std::fs::remove_dir_all(&dir)
            .with_context(|| format!("failed to remove {}", dir.display()))?;
        if lang == Lang::ZhCn {
            println!("已删除 {}", dir.display());
        } else {
            println!("Removed {}", dir.display());
        }
    }
    if env_dir.is_dir() {
        std::fs::remove_dir_all(&env_dir)
            .with_context(|| format!("failed to remove {}", env_dir.display()))?;
        if lang == Lang::ZhCn {
            println!("已删除系统环境 {}", env_dir.display());
        } else {
            println!("Removed system env {}", env_dir.display());
        }
    }
    let _ = sys::unregister_pep514(version);

    if purge && cfg.cache.is_dir() {
        if let Ok(rd) = std::fs::read_dir(&cfg.cache) {
            let prefix = format!("cpython-{version}+");
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with(&prefix) && name.ends_with(".tar.gz") {
                    let _ = std::fs::remove_file(e.path());
                    if lang == Lang::ZhCn {
                        println!("已删除缓存: {name}");
                    } else {
                        println!("Removed cache: {name}");
                    }
                }
            }
        }
    }
    Ok(())
}

fn resolve_installed(installed: &[String], arg: &str) -> Result<String> {
    if installed.iter().any(|v| v == arg) {
        return Ok(arg.to_string());
    }
    let prefix = format!("{arg}.");
    installed
        .iter()
        .filter(|v| v.starts_with(&prefix))
        .max_by(|a, b| source::version_key(a).cmp(&source::version_key(b)))
        .cloned()
        .ok_or_else(|| {
            anyhow!(
                "version {arg} is not installed (installed: {})",
                if installed.is_empty() {
                    "none".to_string()
                } else {
                    installed.join(", ")
                }
            )
        })
}

/// Create a venv from `ver_dir` (the immutable interpreter) at `env_dir`.
fn create_venv(ver_dir: &Path, env_dir: &Path) -> Result<()> {
    let py = if cfg!(windows) {
        ver_dir.join("python.exe")
    } else {
        ver_dir.join("bin").join("python3")
    };
    if !py.is_file() {
        bail!("interpreter not found: {}", py.display());
    }
    if let Some(parent) = env_dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let status = std::process::Command::new(&py)
        .args(["-m", "venv"])
        .arg(env_dir)
        .status()
        .with_context(|| format!("failed to run {}", py.display()))?;
    if !status.success() {
        bail!("venv creation failed with {status}");
    }
    Ok(())
}

fn cmd_use(cfg: &Config, lang: Lang, version_arg: &str) -> Result<()> {
    let installed = installed_versions(cfg);
    let version = resolve_installed(&installed, version_arg)?;
    let ver_dir = cfg.versions_dir().join(&version);
    let env_dir = cfg.envs_dir().join(&version);

    if !env_dir.is_dir() {
        if lang == Lang::ZhCn {
            println!("创建系统环境 {} ...", env_dir.display());
        } else {
            println!("Creating system env {} ...", env_dir.display());
        }
        create_venv(&ver_dir, &env_dir)?;
    }

    if let Err(e) = sys::register_pep514(&version, &env_dir) {
        eprintln!("warn: PEP 514 registry update failed: {e}");
    }

    let link = cfg.current_link();
    if std::fs::symlink_metadata(&link).is_ok() {
        sys::remove_dir_link(&link)?;
    }
    sys::create_dir_link(&link, &env_dir)?;

    let scripts_name = if cfg!(windows) { "Scripts" } else { "bin" };
    let entries = vec![
        link.to_string_lossy().to_string(),
        link.join(scripts_name).to_string_lossy().to_string(),
    ];
    let path_changed = sys::ensure_user_path_entries(&entries)?;

    if lang == Lang::ZhCn {
        println!("已切换系统默认为 {version}");
        println!("  current -> {}", env_dir.display());
        println!(
            "  用户 PATH: {}（{}）",
            entries.join(" ; "),
            if path_changed { "已添加" } else { "已存在" }
        );
        println!("  新开终端后生效");
    } else {
        println!("System default switched to {version}");
        println!("  current -> {}", env_dir.display());
        println!(
            "  user PATH: {} ({})",
            entries.join(" ; "),
            if path_changed { "added" } else { "already present" }
        );
        println!("  Open a new terminal to take effect");
    }
    Ok(())
}

fn cmd_off(cfg: &Config, lang: Lang) -> Result<()> {
    let link = cfg.current_link();
    let had_link = std::fs::symlink_metadata(&link).is_ok();
    if had_link {
        sys::remove_dir_link(&link)?;
    }
    let scripts_name = if cfg!(windows) { "Scripts" } else { "bin" };
    let entries = vec![
        link.to_string_lossy().to_string(),
        link.join(scripts_name).to_string_lossy().to_string(),
    ];
    let path_changed = sys::remove_user_path_entries(&entries)?;

    if lang == Lang::ZhCn {
        if !had_link && !path_changed {
            println!("当前未设置系统默认，无需取消。");
        } else {
            println!("已取消系统默认（移除 current 链接与用户 PATH 条目；版本库与系统环境均保留）");
            println!("  新开终端后生效");
        }
    } else if !had_link && !path_changed {
        println!("No system default is set; nothing to do.");
    } else {
        println!("System default cleared (current link and user PATH entries removed; versions and envs kept)");
        println!("  Open a new terminal to take effect");
    }
    Ok(())
}

fn cmd_cfg(cfg: &Config, lang: Lang) -> Result<()> {
    let path = Config::path();
    let exists = if path.exists() {
        i18n::t(lang, "config_exists")
    } else {
        i18n::t(lang, "config_missing")
    };
    println!(
        "{}: {} [{}]",
        i18n::t(lang, "config_path"),
        path.display(),
        exists
    );
    println!("{}: {}", i18n::t(lang, "root"), cfg.root.display());
    println!("{}: {}", i18n::t(lang, "cache"), cfg.cache.display());
    println!(
        "{}: {}",
        i18n::t(lang, "lang"),
        cfg.lang.clone().unwrap_or_else(|| "auto".to_string())
    );
    println!(
        "mirror: {}",
        cfg.mirror.clone().unwrap_or_else(|| "github".to_string())
    );
    println!("aliases: {}", cfg.aliases.len());
    Ok(())
}

fn cmd_cur(cfg: &Config, lang: Lang) -> Result<()> {
    let link = cfg.current_link();
    if std::fs::symlink_metadata(&link).is_err() {
        println!("{}", i18n::t(lang, "current_none"));
        return Ok(());
    }
    let target = std::fs::read_link(&link)
        .with_context(|| format!("failed to read link {}", link.display()))?;
    println!("current -> {}", target.display());
    Ok(())
}

fn cmd_doc(cfg: &Config, _lang: Lang) -> Result<()> {
    println!("PyPicker doctor");
    println!("  root exists: {}", cfg.root.is_dir());
    println!("  cache exists: {}", cfg.cache.is_dir());
    let link = cfg.current_link();
    match std::fs::read_link(&link) {
        Ok(t) => println!("  current -> {}", t.display()),
        Err(_) => println!("  current set: false"),
    }
    let scripts_name = if cfg!(windows) { "Scripts" } else { "bin" };
    let entries = [
        link.to_string_lossy().to_ascii_lowercase(),
        link.join(scripts_name)
            .to_string_lossy()
            .to_ascii_lowercase(),
    ];
    let user_path = sys::read_user_path().unwrap_or_default().to_ascii_lowercase();
    let parts: Vec<&str> = user_path.split(';').collect();
    for e in &entries {
        let hit = parts.iter().any(|p| {
            p.trim()
                .trim_end_matches(['\\', '/'])
                .eq_ignore_ascii_case(e.trim_end_matches(['\\', '/']))
        });
        println!("  user PATH has {e}: {hit}");
    }
    println!("  versions: {}", installed_versions(cfg).len());
    let envs = std::fs::read_dir(cfg.envs_dir())
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .count()
        })
        .unwrap_or(0);
    println!("  envs: {envs}");
    if let Some(path_var) = std::env::var_os("PATH") {
        let on_path = std::env::split_paths(&path_var).any(|p| Path::new(&p).exists());
        println!("  PATH readable: {on_path}");
    }
    Ok(())
}

fn download_asset(asset: &Asset, dest: &Path, proxy: Option<&str>) -> Result<()> {
    let tmp = dest.with_extension("part");
    let agent = source::agent(proxy);
    let mut last_err: Option<anyhow::Error> = None;
    for attempt in 1..=3 {
        match download_once(&agent, asset, &tmp) {
            Ok(()) => {
                std::fs::rename(&tmp, dest)
                    .with_context(|| format!("failed to move {}", dest.display()))?;
                return Ok(());
            }
            Err(e) => {
                eprintln!("  下载中断（第 {attempt} 次尝试）: {e}");
                last_err = Some(e);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow!("download failed")))
}

/// Download with HTTP Range resume; keeps partial data in `tmp` between attempts.
fn download_once(agent: &ureq::Agent, asset: &Asset, tmp: &Path) -> Result<()> {
    let existing = std::fs::metadata(tmp).map(|m| m.len()).unwrap_or(0);
    if existing > 0 && asset.size > 0 && existing == asset.size {
        return Ok(());
    }
    let mut req = agent.get(&asset.url).set("User-Agent", "pypicker");
    if existing > 0 {
        req = req.set("Range", &format!("bytes={existing}-"));
    }
    let resp = req
        .call()
        .with_context(|| format!("download failed: {}", asset.url))?;
    let status = resp.status();
    let resume = existing > 0 && status == 206;
    if existing > 0 && !resume {
        if status == 416 {
            return Ok(());
        }
        println!("  服务器不支持续传，从头下载");
    }
    let total = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .map(|l| if resume { l + existing } else { l })
        .or(if asset.size > 0 { Some(asset.size) } else { None });

    let mut file = if resume {
        std::fs::OpenOptions::new().append(true).open(tmp)?
    } else {
        File::create(tmp)?
    };
    if resume {
        println!("  从 {} 续传 ...", mb(existing));
    }
    let started = Instant::now();
    let base = if resume { existing } else { 0 };
    let mut reader = resp.into_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut done = base;
    let mut next_pct = 10u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        done += n as u64;
        if let Some(t) = total {
            if t > 0 {
                let pct = done * 100 / t;
                if pct >= next_pct {
                    let secs = started.elapsed().as_secs_f64().max(0.001);
                    let speed = (done - base) as f64 / 1_048_576.0 / secs;
                    println!("  {pct}% ({}/{}, {speed:.2} MB/s)", mb(done), mb(t));
                    next_pct = (pct / 10 + 1) * 10;
                }
            }
        }
    }
    drop(file);
    if let Some(t) = total {
        if done < t {
            bail!("incomplete download: got {done} of {t} bytes");
        }
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

fn extract_archive(archive: &Path, versions_dir: &Path, version: &str) -> Result<()> {
    let tmp = versions_dir.join(format!(".tmp-{version}"));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp).ok();
    }
    std::fs::create_dir_all(&tmp)?;

    let file = File::open(archive).with_context(|| format!("failed to open {}", archive.display()))?;
    let decoder = flate2::read::GzDecoder::new(BufReader::new(file));
    let mut tar = tar::Archive::new(decoder);
    tar.unpack(&tmp)
        .with_context(|| format!("failed to extract {}", archive.display()))?;

    let inner = tmp.join("python");
    let final_dir = versions_dir.join(version);
    if inner.is_dir() {
        std::fs::rename(&inner, &final_dir)
            .with_context(|| format!("failed to move {} to {}", inner.display(), final_dir.display()))?;
        let _ = std::fs::remove_dir_all(&tmp);
    } else {
        std::fs::rename(&tmp, &final_dir)
            .with_context(|| format!("failed to move {} to {}", tmp.display(), final_dir.display()))?;
    }
    Ok(())
}

fn verify_install(dir: &Path) -> Result<String> {
    let exe = if cfg!(windows) {
        dir.join("python.exe")
    } else {
        dir.join("bin").join("python3")
    };
    let output = std::process::Command::new(&exe)
        .arg("--version")
        .output()
        .with_context(|| format!("failed to run {}", exe.display()))?;
    if !output.status.success() {
        bail!("{} exited with {}", exe.display(), output.status);
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

// Keep unused import lint quiet on platforms/paths not exercised yet.
#[allow(dead_code)]
fn _type_anchor(_: &DistVersion) {}
