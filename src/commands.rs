use anyhow::{Context, Result};
use std::path::Path;

use crate::cli::{Cli, Command};
use crate::config::Config;
use crate::i18n::{self, Lang};

pub fn run(cli: Cli, lang: Lang) -> Result<()> {
    let cfg = Config::load()?;
    let Some(cmd) = cli.command else {
        // No subcommand: print help and exit successfully.
        use clap::CommandFactory;
        let mut c = Cli::command();
        c.print_help()?;
        return Ok(());
    };

    match cmd {
        Command::List => cmd_list(&cfg, lang),
        Command::Cfg => cmd_cfg(&cfg, lang),
        Command::Cur => cmd_cur(&cfg, lang),
        Command::Doc => cmd_doc(&cfg, lang),
        Command::Rel
        | Command::Ins { .. }
        | Command::Uni { .. }
        | Command::Use { .. }
        | Command::Off
        | Command::Up => {
            println!("{}", i18n::t(lang, "not_implemented"));
            Ok(())
        }
    }
}

fn cmd_list(cfg: &Config, lang: Lang) -> Result<()> {
    let dir = cfg.versions_dir();
    let mut versions: Vec<String> = Vec::new();
    if dir.is_dir() {
        for entry in std::fs::read_dir(&dir)
            .with_context(|| format!("failed to read {}", dir.display()))?
        {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    versions.push(name.to_string());
                }
            }
        }
    }
    if versions.is_empty() {
        println!("{}", i18n::t(lang, "no_versions"));
        return Ok(());
    }
    versions.sort();
    println!("{} ({}):", i18n::t(lang, "installed_versions"), versions.len());
    for v in versions {
        println!("  {v}");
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
    println!("{}: {} [{}]", i18n::t(lang, "config_path"), path.display(), exists);
    println!("{}: {}", i18n::t(lang, "root"), cfg.root.display());
    println!("{}: {}", i18n::t(lang, "cache"), cfg.cache.display());
    println!(
        "{}: {}",
        i18n::t(lang, "lang"),
        cfg.lang.clone().unwrap_or_else(|| "auto".to_string())
    );
    println!("aliases: {}", cfg.aliases.len());
    Ok(())
}

fn cmd_cur(cfg: &Config, lang: Lang) -> Result<()> {
    let link = cfg.current_link();
    if !link.exists() {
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
    println!("  current set: {}", cfg.current_link().exists());
    if let Some(parent) = std::env::var_os("PATH") {
        let on_path = std::env::split_paths(&parent).any(|p| Path::new(&p).exists());
        println!("  PATH readable: {on_path}");
    }
    Ok(())
}
