//! OS-level operations: directory links (junction/symlink), user PATH,
//! PEP 514 registry entries and environment-change broadcast.

use anyhow::{Context, Result};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Create a directory link: NTFS junction on Windows, symlink elsewhere.
pub fn create_dir_link(link: &std::path::Path, target: &std::path::Path) -> Result<()> {
    #[cfg(windows)]
    {
        let cmdline = format!(
            "mklink /J \"{}\" \"{}\"",
            link.display(),
            target.display()
        );
        let status = std::process::Command::new("cmd")
            .arg("/C")
            .raw_arg(cmdline)
            .status()
            .context("failed to run cmd mklink /J")?;
        if !status.success() {
            anyhow::bail!("mklink /J failed with {status}");
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link)
            .with_context(|| format!("failed to create symlink {}", link.display()))
    }
}

/// Remove a directory link without touching its target.
pub fn remove_dir_link(link: &std::path::Path) -> Result<()> {
    if std::fs::symlink_metadata(link).is_err() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        std::fs::remove_dir(link)
            .with_context(|| format!("failed to remove link {}", link.display()))
    }
    #[cfg(not(windows))]
    {
        std::fs::remove_file(link)
            .with_context(|| format!("failed to remove link {}", link.display()))
    }
}

// ---------------------------------------------------------------------------
// Windows: user PATH + PEP 514 registry + broadcast
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn normalize_path(p: &str) -> String {
    p.trim()
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_ascii_lowercase()
}

#[cfg(windows)]
pub fn read_user_path() -> Result<String> {
    use winreg::RegKey;
    use winreg::enums::*;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let env = hkcu
        .open_subkey_with_flags("Environment", KEY_READ)
        .context("failed to open HKCU\\Environment")?;
    match env.get_raw_value("Path") {
        Ok(v) => {
            let units: Vec<u16> = v
                .bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            Ok(String::from_utf16_lossy(&units))
        }
        Err(_) => Ok(String::new()),
    }
}

#[cfg(windows)]
fn write_user_path(value: &str) -> Result<()> {
    use winreg::RegKey;
    use winreg::RegValue;
    use winreg::enums::*;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let env = hkcu
        .open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)
        .context("failed to open HKCU\\Environment for writing")?;
    // Preserve the original value type (REG_EXPAND_SZ vs REG_SZ).
    let vtype = match env.get_raw_value("Path") {
        Ok(v) => v.vtype,
        Err(_) => REG_EXPAND_SZ,
    };
    let bytes: Vec<u8> = value.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    env.set_raw_value("Path", &RegValue { bytes, vtype })
        .context("failed to write HKCU\\Environment\\Path")?;
    broadcast_env_change();
    Ok(())
}

/// Notify Explorer and other top-level windows that the environment changed.
#[cfg(windows)]
pub fn broadcast_env_change() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendMessageTimeoutW(
            hwnd: isize,
            msg: u32,
            wparam: usize,
            lparam: isize,
            flags: u32,
            timeout: u32,
            result: *mut usize,
        ) -> isize;
    }
    const HWND_BROADCAST: isize = 0xFFFF;
    const WM_SETTINGCHANGE: u32 = 0x001A;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;
    let param: Vec<u16> = "Environment\0".encode_utf16().collect();
    unsafe {
        let mut result: usize = 0;
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            param.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            5000,
            &mut result,
        );
    }
}

/// Append missing entries to the user PATH (idempotent). Returns true if changed.
#[cfg(windows)]
pub fn ensure_user_path_entries(entries: &[String]) -> Result<bool> {
    let current = read_user_path()?;
    let mut parts: Vec<String> = current
        .split(';')
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .collect();
    let mut changed = false;
    for e in entries {
        let norm = normalize_path(e);
        if !parts.iter().any(|p| normalize_path(p) == norm) {
            // Store backslash-separated paths in PATH; forward slashes break
            // some tools' PATH lookups on Windows.
            parts.push(e.replace('/', "\\"));
            changed = true;
        }
    }
    if changed {
        write_user_path(&parts.join(";"))?;
    }
    Ok(changed)
}

/// Remove entries from the user PATH. Returns true if changed.
#[cfg(windows)]
pub fn remove_user_path_entries(entries: &[String]) -> Result<bool> {
    let current = read_user_path()?;
    let targets: Vec<String> = entries.iter().map(|e| normalize_path(e)).collect();
    let parts: Vec<String> = current
        .split(';')
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .collect();
    let kept: Vec<String> = parts
        .into_iter()
        .filter(|p| !targets.iter().any(|t| *t == normalize_path(p)))
        .collect();
    if kept.len() != current.split(';').filter(|s| !s.trim().is_empty()).count() {
        write_user_path(&kept.join(";"))?;
        return Ok(true);
    }
    Ok(false)
}

#[cfg(not(windows))]
pub fn ensure_user_path_entries(_entries: &[String]) -> Result<bool> {
    Ok(false)
}

#[cfg(not(windows))]
pub fn read_user_path() -> Result<String> {
    Ok(String::new())
}

#[cfg(not(windows))]
pub fn remove_user_path_entries(_entries: &[String]) -> Result<bool> {
    Ok(false)
}

/// PEP 514 tag: "3.15.3" -> "3.15".
#[cfg(windows)]
pub fn pep514_tag(version: &str) -> String {
    let mut it = version.split('.');
    match (it.next(), it.next()) {
        (Some(a), Some(b)) => format!("{a}.{b}"),
        _ => version.to_string(),
    }
}

/// Register an installed environment under HKCU\Software\Python\PyPicker\<tag>.
#[cfg(windows)]
pub fn register_pep514(version: &str, env_dir: &std::path::Path) -> Result<()> {
    use winreg::RegKey;
    use winreg::enums::*;
    let tag = pep514_tag(version);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(format!("Software\\Python\\PyPicker\\{tag}"))
        .context("failed to create PEP 514 registry key")?;
    key.set_value("", &format!("PyPicker {version}"))?;
    key.set_value("SysVersion", &tag)?;
    key.set_value("Version", &version)?;

    let (ip, _) = key.create_subkey("InstallPath")?;
    let env_s = env_dir.to_string_lossy().to_string();
    ip.set_value("", &env_s)?;

    let (scripts, exe, windowed) = if cfg!(windows) {
        (
            env_dir.join("Scripts"),
            env_dir.join("Scripts").join("python.exe"),
            env_dir.join("Scripts").join("pythonw.exe"),
        )
    } else {
        (
            env_dir.join("bin"),
            env_dir.join("bin").join("python3"),
            env_dir.join("bin").join("python3"),
        )
    };
    let _ = scripts;
    ip.set_value("ExecutablePath", &exe.to_string_lossy().to_string())?;
    if windowed.exists() {
        ip.set_value(
            "WindowedExecutablePath",
            &windowed.to_string_lossy().to_string(),
        )?;
    }
    Ok(())
}

/// Remove the PEP 514 entry for a version (and prune empty parent keys).
#[cfg(windows)]
pub fn unregister_pep514(version: &str) -> Result<()> {
    use winreg::RegKey;
    use winreg::enums::*;
    let tag = pep514_tag(version);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let path = format!("Software\\Python\\PyPicker\\{tag}");
    let _ = hkcu.delete_subkey_all(&path);
    if let Ok(pyp) = hkcu.open_subkey("Software\\Python\\PyPicker") {
        if pyp.enum_keys().next().is_none() {
            let _ = hkcu.delete_subkey("Software\\Python\\PyPicker");
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn register_pep514(_version: &str, _env_dir: &std::path::Path) -> Result<()> {
    Ok(())
}

#[cfg(not(windows))]
pub fn unregister_pep514(_version: &str) -> Result<()> {
    Ok(())
}
