use fileboxer::{EntryKind, Error, VirtualDisk};

use crate::{assert_error, support::*};

const FILE: &str = "/a/b/file$1$.txt";

fn create(fixture: &Fixture) -> VirtualDisk {
    let disk = fixture.create();
    disk.files().write(FILE, &b"text"[..]).unwrap();
    disk
}

#[test]
fn recycled_entries_leave_the_file_system_and_survive_reopening() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    let id = disk.recycle_bin().recycle("/a/b", false).unwrap().id;
    drop(disk);
    // Identifiers are stored in the standard order.
    assert!(read(fixture.disk_file())[4096..].windows(16).any(|window| window == id.as_bytes()));

    let disk = fixture.open();
    assert!(!disk.files().exists("/a/b"));
    let items = disk.recycle_bin().list().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, id);
    assert_eq!(items[0].original_path().as_str(), "/a/b");
    assert_eq!(items[0].entry.kind(), EntryKind::Directory);
    assert_eq!(items[0].length, 4);
    assert_eq!(items[0].recycled_on, fixture.now());
    disk.recycle_bin().restore(id).unwrap();
    assert_eq!(disk.files().read(FILE).unwrap(), b"text");
    assert!(disk.recycle_bin().list().unwrap().is_empty());
}

#[test]
fn restoring_recreates_missing_directories() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    let id = disk.recycle_bin().recycle(FILE, false).unwrap().id;
    disk.files().delete_with("/a", true, false).unwrap();
    assert_eq!(disk.recycle_bin().restore(id).unwrap().path.as_str(), FILE);
}

#[test]
fn restoring_does_not_replace_anything() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    let id = disk.recycle_bin().recycle("/a", false).unwrap().id;
    disk.files().write("/a", &b"a new file"[..]).unwrap();
    assert_error!(disk.recycle_bin().restore(id), Error::AlreadyExists(_));
    assert_eq!(disk.recycle_bin().list().unwrap().len(), 1);
    assert_eq!(disk.recycle_bin().restore_to(id, "/elsewhere/z").unwrap().name(), "z");
    assert_eq!(disk.files().read("/elsewhere/z/b/file$1$.txt").unwrap(), b"text");
}

#[test]
fn the_same_path_can_be_recycled_many_times() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    for i in 0..3 {
        fixture.advance(60);
        disk.files().write("/x", format!("{i}").as_bytes()).unwrap();
        disk.recycle_bin().recycle("/x", false).unwrap();
    }
    let items = disk.recycle_bin().list().unwrap();
    assert!(items.iter().all(|item| item.original_path().as_str() == "/x"));
    assert!(items.is_sorted_by(|left, right| left.recycled_on > right.recycled_on));
    disk.recycle_bin().restore(items[0].id).unwrap();
    assert_eq!(disk.files().read("/x").unwrap(), b"2");
}

#[test]
fn emptying_frees_the_space() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    disk.files().write("/large", &random_bytes(500_000, 1)[..]).unwrap();
    disk.files().write("/other", &random_bytes(500_000, 2)[..]).unwrap();
    disk.recycle_bin().recycle("/large", false).unwrap();
    let id = disk.recycle_bin().recycle("/other", false).unwrap().id;
    let used = || disk.info().unwrap().used_space;
    assert!(used() > 1_000_000);
    disk.recycle_bin().delete(id).unwrap();
    assert!(used() < 600_000);
    assert_eq!(disk.recycle_bin().empty().unwrap(), 1);
    assert!(used() < 100_000);
    assert_error!(disk.recycle_bin().delete(id), Error::NotFound { .. });
}

#[test]
fn the_root_cannot_be_recycled() {
    let fixture = Fixture::new();
    assert_error!(create(&fixture).recycle_bin().recycle("/", false), Error::InvalidOperation(_));
}
