// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub struct CliOptions {
    pub lang: Option<String>,
    pub theme: Option<String>,
    pub engine_enemy: bool,
    pub engine_command: Option<String>,
    pub assets_dir: Option<PathBuf>,
    pub save_dir: Option<PathBuf>,
    pub original_art_only: bool,
    pub preview: bool,
}

pub enum ParseResult {
    Run(CliOptions),
    Print(String),
}

pub fn usage() -> &'static str {
    "Usage: wdt [OPTIONS]\n\nOptions:\n  --lang <LANG>                 Interface language (zh-CN | zh-TW | en | ja)\n  --theme <THEME>               Spiral world theme\n  --engine-enemy <CMD>          Use external WDI v1 engine command\n  --assets-dir <DIR>            Load external sprite assets\n  --save-dir <DIR>              Store save data in DIR\n  --original-art-only           Use original-wdt sprites only\n  --preview                     Open sprite preview mode\n  -V, --version                 Print version\n  -h, --help                    Print help"
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<ParseResult, String> {
    let mut options = CliOptions::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if let Some(val) = arg.strip_prefix("--lang=") {
            options.lang = Some(val.to_owned());
            continue;
        }
        if let Some(val) = arg.strip_prefix("--theme=") {
            options.theme = Some(val.to_owned());
            continue;
        }
        if let Some(val) = arg.strip_prefix("--engine-enemy=") {
            options.engine_enemy = true;
            options.engine_command = Some(val.to_owned());
            continue;
        }
        if let Some(val) = arg.strip_prefix("--assets-dir=") {
            options.assets_dir = Some(PathBuf::from(val));
            continue;
        }
        if let Some(val) = arg.strip_prefix("--save-dir=") {
            options.save_dir = Some(PathBuf::from(val));
            continue;
        }
        match arg.as_str() {
            "-h" | "--help" => return Ok(ParseResult::Print(usage().to_owned())),
            "-V" | "--version" => {
                return Ok(ParseResult::Print(format!(
                    "wdt {}",
                    env!("CARGO_PKG_VERSION")
                )));
            }
            "--engine-enemy" => {
                options.engine_enemy = true;
                options.engine_command = Some(value(&mut args, "--engine-enemy")?);
            }
            "--original-art-only" => options.original_art_only = true,
            "--preview" => options.preview = true,
            "--lang" => options.lang = Some(value(&mut args, "--lang")?),
            "--theme" => options.theme = Some(value(&mut args, "--theme")?),
            "--assets-dir" => {
                options.assets_dir = Some(PathBuf::from(value(&mut args, "--assets-dir")?))
            }
            "--save-dir" => options.save_dir = Some(PathBuf::from(value(&mut args, "--save-dir")?)),
            _ => return Err(format!("unknown argument: {arg}")),
        }
    }
    Ok(ParseResult::Run(options))
}

fn value(args: &mut impl Iterator<Item = String>, option: &str) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("{option} requires a value"))
}
