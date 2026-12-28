use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;
use std::time::Duration;

const GITHUB_LATEST: &str =
    "https://api.github.com/repos/astral-sh/python-build-standalone/releases/latest";
const NPMMIRROR_BASE: &str = "https://registry.npmmirror.com/-/binary/python-build-standalone/";

#[derive(Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
    pub sha256: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DistVersion {
    pub version: String,
    pub build: String,
    pub asset: Asset,
}

/// Current platform triple as used by python-build-standalone asset names.
pub fn current_triple() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok("x86_64-pc-windows-msvc"),
        ("windows", "aarch64") => Ok("aarch64-pc-windows-msvc"),
        ("macos", "aarch64") => Ok("aarch64-apple-darwin"),
        ("macos", "x86_64") => Ok("x86_64-apple-darwin"),
        ("linux", "x86_64") => Ok("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") => Ok("aarch64-unknown-linux-gnu"),
        (os, arch) => bail!("unsupported platform: {os}/{arch}"),
    }
}

pub fn agent(proxy: Option<&str>) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60));
    if let Some(p) = proxy {
        if let Ok(pr) = ureq::Proxy::new(p) {
            builder = builder.proxy(pr);
        }
    }
    builder.build()
}

/// Fetch the latest release assets from the chosen source.
///
/// `mirror`:
///   None / "github"  -> official GitHub API (has sha256 digests)
///   "npmmirror"      -> registry.npmmirror.com directory listing (fast in CN, no digest)
pub fn fetch_latest_assets(
    mirror: Option<&str>,
    proxy: Option<&str>,
) -> Result<(String, Vec<Asset>)> {
    match mirror.unwrap_or("github") {
        "github" => fetch_github_latest(proxy),
        "npmmirror" => fetch_npmmirror_latest(proxy),
        other if other.starts_with("http") && other.contains("npmmirror.com") => {
            fetch_npmmirror_latest(proxy)
        }
        other => bail!("unknown mirror: {other} (supported: github, npmmirror)"),
    }
}

fn fetch_github_latest(proxy: Option<&str>) -> Result<(String, Vec<Asset>)> {
    let agent = agent(proxy);
    let resp = agent
        .get(GITHUB_LATEST)
        .set("User-Agent", "pypicker")
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| {
            anyhow!(
                "GitHub API request failed: {e}\nHint: try `--mirror npmmirror` or check your network/proxy."
            )
        })?;
    let body = resp.into_string()?;
    let json: Value = serde_json::from_str(&body).context("invalid GitHub API response")?;
    let tag = json
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let mut assets = Vec::new();
    if let Some(arr) = json.get("assets").and_then(Value::as_array) {
        for a in arr {
            let name = a.get("name").and_then(Value::as_str).unwrap_or_default();
            let url = a
                .get("browser_download_url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let size = a.get("size").and_then(Value::as_u64).unwrap_or(0);
            let sha256 = a
                .get("digest")
                .and_then(Value::as_str)
                .and_then(|d| d.strip_prefix("sha256:"))
                .map(str::to_string);
            if !name.is_empty() && !url.is_empty() {
                assets.push(Asset {
                    name: name.to_string(),
                    size,
                    url: url.to_string(),
                    sha256,
                });
            }
        }
    }
    Ok((tag, assets))
}

fn fetch_npmmirror_latest(proxy: Option<&str>) -> Result<(String, Vec<Asset>)> {
    let agent = agent(proxy);
    let get_json = |url: &str| -> Result<Value> {
        let resp = agent
            .get(url)
            .set("User-Agent", "pypicker")
            .call()
            .with_context(|| format!("request failed: {url}"))?;
        let body = resp.into_string()?;
        serde_json::from_str(&body).with_context(|| format!("invalid JSON from {url}"))
    };

    let top = get_json(NPMMIRROR_BASE)?;
    let dirs = top
        .as_array()
        .ok_or_else(|| anyhow!("unexpected npmmirror listing"))?;
    // Build directories are named by date, e.g. "20261215/". Pick the newest.
    let mut best: Option<(String, String)> = None;
    for d in dirs {
        let name = d.get("name").and_then(Value::as_str).unwrap_or_default();
        let url = d.get("url").and_then(Value::as_str).unwrap_or_default();
        let is_dir = d.get("type").and_then(Value::as_str) == Some("dir");
        if is_dir && !name.is_empty() && !url.is_empty() {
            if best.as_ref().map(|(n, _)| name > n.as_str()).unwrap_or(true) {
                best = Some((name.to_string(), url.to_string()));
            }
        }
    }
    let (tag_raw, url) = best.ok_or_else(|| anyhow!("npmmirror returned no build directories"))?;
    let tag = tag_raw.trim_end_matches('/').to_string();

    let list = get_json(&url)?;
    let mut assets = Vec::new();
    if let Some(arr) = list.as_array() {
        for a in arr {
            let name = a.get("name").and_then(Value::as_str).unwrap_or_default();
            let u = a.get("url").and_then(Value::as_str).unwrap_or_default();
            let size = a.get("size").and_then(Value::as_u64).unwrap_or(0);
            if !name.is_empty() && !u.is_empty() && name.ends_with(".tar.gz") {
                assets.push(Asset {
                    name: name.to_string(),
                    size,
                    url: u.to_string(),
                    sha256: None,
                });
            }
        }
    }
    Ok((tag, assets))
}

/// Parse an asset name: `cpython-<version>+<build>-<triple>-<variant>.tar.gz`
/// Returns (version, build, triple, variant) for the current platform.
fn parse_asset(name: &str, triple: &str) -> Option<(String, String, String)> {
    let rest = name.strip_prefix("cpython-")?;
    let (version, rest) = rest.split_once('+')?;
    let (build, rest) = rest.split_once('-')?;
    let variant = rest.strip_prefix(triple)?.strip_prefix('-')?;
    Some((version.to_string(), build.to_string(), variant.to_string()))
}

/// Keep only install-only archives for the current platform.
/// Prefer `install_only_stripped` over `install_only`; skip freethreaded/debug/pgo/full.
pub fn select_versions(tag: &str, assets: &[Asset]) -> Result<Vec<DistVersion>> {
    let triple = current_triple()?;
    let mut map: std::collections::BTreeMap<String, (u8, DistVersion)> =
        std::collections::BTreeMap::new();

    for a in assets {
        let Some((version, build, variant)) = parse_asset(&a.name, triple) else {
            continue;
        };
        let rank = match variant.as_str() {
            "install_only_stripped.tar.gz" => 2,
            "install_only.tar.gz" => 1,
            _ => continue,
        };
        let entry = DistVersion {
            version: version.clone(),
            build: if build.is_empty() {
                tag.to_string()
            } else {
                build
            },
            asset: a.clone(),
        };
        match map.get(&version) {
            Some((r, _)) if *r >= rank => {}
            _ => {
                map.insert(version, (rank, entry));
            }
        }
    }

    let mut out: Vec<DistVersion> = map.into_values().map(|(_, v)| v).collect();
    out.sort_by(|a, b| version_key(&b.version).cmp(&version_key(&a.version)));
    Ok(out)
}

pub fn version_key(v: &str) -> Vec<u64> {
    v.split('.')
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect()
}

/// Resolve a user-supplied version ("3.15" or "3.15.3") against available versions.
pub fn resolve_version<'a>(available: &'a [DistVersion], arg: &str) -> Option<&'a DistVersion> {
    if let Some(exact) = available.iter().find(|v| v.version == arg) {
        return Some(exact);
    }
    let prefix = format!("{arg}.");
    available.iter().find(|v| v.version.starts_with(&prefix))
}

// (end of source module)
