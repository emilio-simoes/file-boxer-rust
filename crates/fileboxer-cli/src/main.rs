//! `fbox`, the command line of FileBoxer.

mod arguments;
mod commands;
mod context;
mod error;
#[cfg(test)]
mod tests;
mod views;

use std::{io, process::ExitCode};

use clap::Parser;

use crate::{arguments::Arguments, context::Context, error::Error};

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    match Context::new(arguments.global).and_then(|context| commands::run(&context, arguments.command)) {
        Ok(()) => ExitCode::SUCCESS,
        // The program that reads the output, such as `head`, does not want more.
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            if !matches!(error, Error::Damaged) {
                eprintln!("fbox: {error}");
            }
            error.exit_code()
        }
    }
}
