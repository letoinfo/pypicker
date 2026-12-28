use anyhow::{Context, Result, anyhow, bail};
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::time::Instant;

use crate::cli::{Cli, Command};
use crate::config::Config;
use crate::i18n::{self, Lang};
use crate::source::{self, Asset, DistVersion};

pub fn run(cli: Cli, lang: Lang) -> Result<()> {
    let cfg = Config::load()?;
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
        Command::Use { .. } | Command::Off | Command::Up => {
            println!("{}", i18n::t(lang, "not_implemented"));
            Ok(())
        }
    }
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

fn cmd_list(cfg: &Config, lang: Lang) -> Result<()> {
    let versions = installed_versions(cfg);
    if versions.is_empty() {
        println!("{}", i18n::t(lang, "no_versions"));
        return Ok(());
    }
    println!("{} ({}):", i18n::t(lang, "installed_versions"), versions.len());
    for v in versions {
        println!("  {v}");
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
        if purge {
            std::fs::remove_dir_all(&env_dir)
                .with_context(|| format!("failed to remove {}", env_dir.display()))?;
            if lang == Lang::ZhCn {
                println!("已删除系统环境 {}", env_dir.display());
            } else {
                println!("Removed system env {}", env_dir.display());
            }
        } else if lang == Lang::ZhCn {
            println!(
                "提示: 系统环境 {} 仍保留（使用 `--purge` 一并删除）",
                env_dir.display()
            );
        } else {
            println!(
                "Note: system env {} kept (use `--purge` to remove it too)",
                env_dir.display()
            );
        }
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
    println!(
        "  current set: {}",
        std::fs::symlink_metadata(cfg.current_link()).is_ok()
    );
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
