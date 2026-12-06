use std::{io, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    axmol_app::commands::run_cli(&args, io::stdout().lock(), io::stderr().lock()).into()
}
