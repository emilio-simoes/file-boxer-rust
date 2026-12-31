//! Shares a disk between threads, and shows each change.
//!
//! ```sh
//! cargo run --example watch
//! ```

use std::{io::Read as _, sync::Arc, thread};

use fileboxer::{DiskOptions, VirtualDisk};

fn main() -> fileboxer::Result<()> {
    let path = std::env::temp_dir().join("fileboxer-watch.fbox");
    let disk = Arc::new(VirtualDisk::create(&path, &DiskOptions { overwrite: true, ..DiskOptions::default() })?);
    // The function is called until the subscription is dropped.
    let _subscription = disk.subscribe(|change| println!("{:?} {}", change.kind, change.path));

    let writers: Vec<_> = (0..4)
        .map(|number| {
            let disk = disk.clone();
            thread::spawn(move || disk.files().write(format!("/{number}.txt"), "Hello".as_bytes()))
        })
        .collect();
    for writer in writers {
        writer.join().expect("the thread does not panic")?;
    }

    // A reader keeps giving the same contents, even if the file is deleted in the meantime.
    let mut reader = disk.files().open("/0.txt")?;
    disk.files().delete("/0.txt")?;
    let mut text = String::new();
    reader.read_to_string(&mut text)?;
    println!("The deleted file had: {text}");
    Ok(())
}
