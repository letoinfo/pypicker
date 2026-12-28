mod cli;
mod commands;
mod config;
mod i18n;
mod source;
mod sys;

use clap::Parser;
use cli::Cli;

fn main() {
    let cli = Cli::parse();
    let lang = i18n::detect_lang();
    if let Err(err) = commands::run(cli, lang) {
        eprintln!("{}", i18n::error(lang, &format!("{err:#}")));
        std::process::exit(1);
    }
}
