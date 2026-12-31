//! Adds files and folders of the computer to a disk, which is created if it does not exist, and shows the progress.
//!
//! ```sh
//! cargo run --example import -- photos.fbox ~/Pictures
//! ```

use std::{env, path::Path, process::ExitCode};

use fileboxer::{Compression, DiskOptions, Monitor, TransferOptions, VirtualDisk};

fn main() -> ExitCode {
    let mut arguments = env::args_os().skip(1);
    let Some(disk) = arguments.next() else {
        eprintln!("Usage: import <disk> <file or folder>...");
        return ExitCode::from(2);
    };
    match import(Path::new(&disk), arguments.collect()) {
        Ok(count) => {
            println!("\nAdded {count}.");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("\n{error}");
            ExitCode::FAILURE
        }
    }
}

fn import(path: &Path, sources: Vec<std::ffi::OsString>) -> fileboxer::Result<usize> {
    let disk = if path.exists() {
        VirtualDisk::open(path, None)?
    } else {
        VirtualDisk::create(path, &DiskOptions { compression: Compression::Zstandard, ..DiskOptions::default() })?
    };
    let mut monitor = Monitor::new().on_progress(|progress| {
        eprint!(
            "\r{:3.0} %  {} of {} files",
            progress.fraction() * 100.0,
            progress.completed_items,
            progress.total_items
        );
    });
    Ok(disk.transfer().import(sources, "/", &TransferOptions::overwriting(), &mut monitor)?.len())
}
