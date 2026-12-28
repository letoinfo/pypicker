mod cli;
mod commands;
mod config;
mod i18n;
mod source;
mod sys;

use clap::Parser;
use cli::Cli;

fn main() {
    // Resolve user-defined aliases (config.json `aliases`) before clap parses.
    let args = commands::apply_aliases(std::env::args().collect());
    let cli = Cli::parse_from(args);
    let lang = i18n::detect_lang();
    if let Err(err) = commands::run(cli, lang) {
        eprintln!("{}", i18n::error(lang, &format!("{err:#}")));
        std::process::exit(1);
    }
}
