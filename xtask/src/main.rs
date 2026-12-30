//! Packaging and signing (PLAN.md section 6). The flake's `release` app and
//! the scripts call this; it is not part of the game.

mod key;
mod package;
mod provision;
mod serve;

use std::process::ExitCode;

const USAGE: &str = "usage:
  xtask keygen                         create the update signing key, once
  xtask pubkey                         print the public half, for the game build
  xtask package --build N --revision REV --dir DIR --out DIR
                                       archive DIR, then write and sign the manifest
  xtask serve DIR [--port N] [--kbps N] [--lan]
                                       serve a packaged release on this machine, or on the
                                       local network with --lan
  xtask provision add FOLDER --name NAME [--ssh SSH-NAME]
                                       create a device's key; NAME is what others see
  xtask provision                      write everyone's peers.toml again
  xtask provision install [FOLDER...]  copy the files to the devices over SSH";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("keygen") => key::generate(),
        Some("pubkey") => key::print_public(),
        Some("package") => package::run(&args[1..]),
        Some("provision") => provision::run(&args[1..]),
        Some("serve") => serve::run(&args[1..]),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// The value after `--name`.
fn option<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let i = args.iter().position(|a| a == name)?;
    args.get(i + 1).map(String::as_str)
}

fn required<'a>(args: &'a [String], name: &str) -> Result<&'a str> {
    option(args, name).ok_or_else(|| format!("missing {name}\n{USAGE}").into())
}
