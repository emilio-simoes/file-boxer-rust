use std::fs;

use fileboxer::{
    CancellationToken, Compression, DiskOptions, Encryption, Error, Monitor, VirtualDisk, back_up, restore_backup,
};

use crate::{assert_error, support::*};

#[test]
fn defragmenting_puts_files_in_one_piece() {
    for encryption in [Encryption::None, Encryption::Aes256Gcm] {
        let fixture = Fixture::new();
        let options = DiskOptions { maximum_length: 1_000_000, ..fixture.options(encryption, Compression::None) };
        let disk = fixture.create_with(&options).unwrap();
        for i in 0..18 {
            disk.files().write(format!("/{i}"), &random_bytes(50_000, i)[..]).unwrap();
        }
        for i in (0..18).step_by(2) {
            disk.files().delete(format!("/{i}")).unwrap();
        }
        let large = random_bytes(300_000, 99);
        disk.files().write("/large", &large[..]).unwrap();
        disk.recycle_bin().recycle("/1", false).unwrap();
        assert!(disk.info().unwrap().fragmentation > 0.0);

        disk.maintenance().defragment(&mut Monitor::new()).unwrap();
        let info = disk.info().unwrap();
        assert!(info.fragmentation == 0.0);
        assert_eq!(info.length, info.used_space);
        assert_eq!(disk.files().read("/large").unwrap(), large);
        disk.files().write("/after", &b"works"[..]).unwrap();
        drop(disk);

        let reopened = fixture.open();
        assert_eq!(reopened.files().read("/17").unwrap(), random_bytes(50_000, 17));
        assert_eq!(reopened.files().read_to_string("/after").unwrap(), "works");
        assert_eq!(reopened.recycle_bin().list().unwrap().len(), 1);
        assert_healthy(&reopened);
        assert_eq!(fixture.file_count(), 1);
    }
}

#[test]
fn a_defragmented_disk_is_still_locked() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.maintenance().defragment(&mut Monitor::new()).unwrap();
    assert_error!(VirtualDisk::open(fixture.disk_file(), None), Error::InUse(_));
}

#[test]
fn cancelling_a_defragmentation_changes_nothing() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.files().write("/a", &random_bytes(50_000, 0)[..]).unwrap();
    let token = CancellationToken::new();
    token.cancel();
    assert_error!(disk.maintenance().defragment(&mut Monitor::new().cancel_with(&token)), Error::Cancelled);
    disk.files().write("/b", &b"still works"[..]).unwrap();
    assert_healthy(&disk);
    assert_eq!(fixture.file_count(), 1);
}

#[test]
fn formatting_deletes_everything_but_the_settings() {
    let fixture = Fixture::new();
    let disk = fixture.create_with(&DiskOptions { label: Some("Kept".into()), ..fixture.plain() }).unwrap();
    disk.files().write("/a", &random_bytes(500_000, 0)[..]).unwrap();
    disk.files().write("/b", &b""[..]).unwrap();
    disk.recycle_bin().recycle("/b", false).unwrap();
    disk.maintenance().format().unwrap();
    assert!(disk.files().list_all("/").unwrap().is_empty());
    assert!(disk.recycle_bin().list().unwrap().is_empty());
    drop(disk);
    let info = fixture.open().info().unwrap();
    assert_eq!(info.label, "Kept");
    assert!(info.used_space < 20_000);
}

#[test]
fn verification_includes_the_recycle_bin() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.files().write("/a", &b"1"[..]).unwrap();
    disk.files().write("/b/c", &b"2"[..]).unwrap();
    disk.recycle_bin().recycle("/b", false).unwrap();
    let result = disk.maintenance().verify(&mut Monitor::new()).unwrap();
    assert!(result.is_healthy());
    assert_eq!(result.checked_files, 2);
}

#[test]
fn backups_can_be_restored() {
    let fixture = Fixture::new();
    let backup = fixture.path("test.fbak");
    let monitor = &mut Monitor::new();
    let disk = fixture.create_with(&fixture.options(Encryption::Aes256Gcm, Compression::None)).unwrap();
    let content = random_bytes(300_000, 0);
    disk.files().write("/a", &content[..]).unwrap();
    disk.maintenance().back_up(&backup, false, monitor).unwrap();
    assert_error!(disk.maintenance().back_up(&backup, false, monitor), Error::HostFileExists(_));
    assert_error!(disk.maintenance().back_up(fixture.disk_file(), true, monitor), Error::InvalidOperation(_));
    disk.files().delete("/a").unwrap();
    drop(disk);

    assert_error!(restore_backup(&backup, fixture.disk_file(), false, monitor), Error::HostFileExists(_));
    restore_backup(&backup, fixture.disk_file(), true, monitor).unwrap();
    let restored = fixture.open();
    assert_eq!(restored.files().read("/a").unwrap(), content);
    assert_healthy(&restored);
}

#[test]
fn closed_disks_can_be_backed_up_without_the_password() {
    let fixture = Fixture::new();
    let backup = fixture.path("test.fbak");
    let restored = fixture.path("restored.fbox");
    let monitor = &mut Monitor::new();
    let disk = fixture.create_with(&fixture.options(Encryption::Aes256Gcm, Compression::None)).unwrap();
    assert_error!(back_up(fixture.disk_file(), &backup, false, monitor), Error::InUse(_));
    drop(disk);
    back_up(fixture.disk_file(), &backup, false, monitor).unwrap();
    restore_backup(&backup, &restored, false, monitor).unwrap();
    assert!(read(&restored) == read(fixture.disk_file()));
    assert_error!(back_up(&backup, &restored, true, monitor), Error::InvalidFormat(_));
}

#[test]
fn damaged_backups_never_replace_a_disk() {
    let fixture = Fixture::new();
    let backup = fixture.path("test.fbak");
    let monitor = &mut Monitor::new();
    let disk = fixture.create();
    disk.files().write("/a", &random_bytes(300_000, 0)[..]).unwrap();
    disk.maintenance().back_up(&backup, false, monitor).unwrap();
    drop(disk);
    let original = read(fixture.disk_file());
    let content = read(&backup);
    for i in 0..30 {
        let mut damaged = content.clone();
        damaged[i * (content.len() / 30)] ^= 0x55;
        fs::write(&backup, damaged).unwrap();
        assert!(restore_backup(&backup, fixture.disk_file(), true, monitor).is_err(), "Position {i}");
    }
    fs::write(&backup, &content[..content.len() - 100]).unwrap();
    assert_error!(restore_backup(&backup, fixture.disk_file(), true, monitor), Error::Corrupted(_));
    fs::write(&backup, "not a backup at all").unwrap();
    assert_error!(restore_backup(&backup, fixture.disk_file(), true, monitor), Error::InvalidFormat(_));
    assert!(read(fixture.disk_file()) == original);
    assert_eq!(fixture.file_count(), 2);
}
