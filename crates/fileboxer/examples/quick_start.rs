//! Creates an encrypted disk in the temporary folder, changes it, searches in it and checks it.
//!
//! ```sh
//! cargo run --example quick_start
//! ```

use fileboxer::{Compression, DiskOptions, Encryption, Monitor, SearchQuery, VirtualDisk, format_size};

fn main() -> fileboxer::Result<()> {
    let path = std::env::temp_dir().join("fileboxer-quick-start.fbox");
    let password = "correct horse battery staple";
    let options = DiskOptions {
        label: Some("Quick start".into()),
        compression: Compression::Zstandard,
        encryption: Encryption::Aes256Gcm,
        password: Some(password.into()),
        overwrite: true,
        ..DiskOptions::default()
    };
    let disk = VirtualDisk::create(&path, &options)?;

    // Many small changes are faster in one transaction.
    let transaction = disk.begin_transaction()?;
    for day in 1..=31 {
        disk.files().write(format!("/Diary/January/{day:02}.txt"), format!("Day {day}\n").repeat(200).as_bytes())?;
    }
    transaction.commit()?;
    disk.files().copy("/Diary/January", "/Diary/Copy", false)?;
    drop(disk);

    let disk = VirtualDisk::open(&path, Some(password))?;
    for entry in disk.finder().find(&SearchQuery::new("3?.txt").inside("/Diary/January")?)? {
        println!("{}  {}", entry.path, format_size(entry.length().unwrap_or_default()));
    }

    let verification = disk.maintenance().verify(&mut Monitor::new())?;
    println!("Checked {} files. Healthy: {}.", verification.checked_files, verification.is_healthy());
    let info = disk.info()?;
    println!("'{}' takes {} in {}.", info.label, format_size(info.length), path.display());
    Ok(())
}
