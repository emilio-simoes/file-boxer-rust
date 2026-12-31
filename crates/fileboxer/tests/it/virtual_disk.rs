use std::{
    fs,
    sync::{Arc, Mutex},
};

use fileboxer::{Attributes, ClusterSize, Compression, DiskOptions, Encryption, Error, VirtualDisk};

use crate::{assert_error, support::*};

#[test]
fn a_new_disk_has_the_requested_properties() {
    let fixture = Fixture::new();
    let disk = fixture
        .create_with(&DiskOptions {
            label: Some("Holiday".into()),
            cluster_size: ClusterSize::Large,
            maximum_length: 1_000_000,
            ..fixture.options(Encryption::Aes256Gcm, Compression::Zstandard)
        })
        .unwrap();
    let info = disk.info().unwrap();
    assert_eq!((info.label.as_str(), info.owner.as_str()), ("Holiday", "me"));
    assert_eq!(info.location, fixture.disk_file());
    assert_eq!(info.cluster_size, ClusterSize::Large);
    assert_eq!((info.compression, info.encryption), (Compression::Zstandard, Encryption::Aes256Gcm));
    assert_eq!(info.maximum_length, 1_000_000);
    assert_eq!(info.created_on, fixture.now());
    assert!(!info.id.is_nil());
    assert_eq!(info.length, fs::metadata(fixture.disk_file()).unwrap().len());
    assert_eq!(info.used_space, info.length);
    assert_eq!(info.free_space(), info.maximum_length - info.used_space);
    assert!(info.fragmentation == 0.0);
}

#[test]
fn the_file_name_is_the_default_label() {
    assert_eq!(Fixture::new().create().info().unwrap().label, "test");
}

#[test]
fn creating_does_not_replace_a_file_unless_asked() {
    let fixture = Fixture::new();
    fixture.host_file("test.fbox", b"important");
    assert_error!(fixture.create_with(&fixture.plain()), Error::HostFileExists(_));
    assert_eq!(read(fixture.disk_file()), b"important");
    drop(fixture.create_with(&DiskOptions { overwrite: true, ..fixture.plain() }).unwrap());
    assert!(VirtualDisk::read_header(fixture.disk_file()).is_ok());
}

#[test]
fn failing_to_create_leaves_nothing_behind() {
    let fixture = Fixture::new();
    for options in [
        DiskOptions { maximum_length: 1, ..fixture.plain() },
        DiskOptions { password: Some("unused".into()), ..fixture.plain() },
        DiskOptions { key_derivation_iterations: 1, ..fixture.plain() },
    ] {
        assert_error!(fixture.create_with(&options), Error::InvalidArgument(_));
    }
    let options = DiskOptions { encryption: Encryption::Aes256Gcm, ..fixture.plain() };
    assert_error!(fixture.create_with(&options), Error::InvalidPassword { missing: true, .. });
    assert_eq!(fixture.file_count(), 0);
}

#[test]
fn the_options_do_not_reveal_the_password() {
    let options = Fixture::new().options(Encryption::Aes256Gcm, Compression::None);
    assert!(!format!("{options:?}").contains(PASSWORD));
}

#[test]
fn only_one_writer_can_open_a_disk() {
    let fixture = Fixture::new();
    let _disk = fixture.create();
    assert_error!(fixture.try_open(None), Error::InUse(_));
    assert_error!(VirtualDisk::open_read_only(fixture.disk_file(), None), Error::InUse(_));
}

#[test]
fn several_readers_can_open_a_disk() {
    let fixture = Fixture::new();
    fixture.create().files().write("/a", &b"text"[..]).unwrap();
    let first = VirtualDisk::open_read_only(fixture.disk_file(), None).unwrap();
    let second = VirtualDisk::open_read_only(fixture.disk_file(), None).unwrap();
    assert_eq!(first.files().read("/a").unwrap(), second.files().read("/a").unwrap());
    assert!(first.is_read_only());
    assert_error!(first.files().create_directory("/b"), Error::InvalidOperation(_));
    assert_error!(first.begin_transaction(), Error::InvalidOperation(_));
}

#[test]
fn the_header_is_available_without_the_password() {
    let fixture = Fixture::new();
    drop(fixture.create_with(&fixture.options(Encryption::ChaCha20Poly1305, Compression::Brotli)).unwrap());
    let header = VirtualDisk::read_header(fixture.disk_file()).unwrap();
    assert_eq!((header.encryption, header.compression), (Encryption::ChaCha20Poly1305, Compression::Brotli));
}

#[test]
fn other_files_are_not_disks() {
    let fixture = Fixture::new();
    let text = fixture.host_file("file.txt", &[b'x'; 5000]);
    let empty = fixture.host_file("empty.txt", b"");
    assert_error!(VirtualDisk::open(text, None), Error::InvalidFormat(_));
    assert_error!(VirtualDisk::read_header(empty), Error::InvalidFormat(_));
    assert_error!(VirtualDisk::open(fixture.path("missing"), None), Error::Io { .. });
}

#[test]
fn disks_with_an_unknown_version_are_rejected() {
    let fixture = Fixture::new();
    drop(fixture.create());
    let mut content = read(fixture.disk_file());
    content[3] = 99;
    fs::write(fixture.disk_file(), content).unwrap();
    let error = VirtualDisk::open(fixture.disk_file(), None).unwrap_err();
    assert!(matches!(error, Error::UnsupportedVersion(_)) && error.to_string().contains("ersion 99"), "{error}");
}

#[test]
fn settings_can_be_changed() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.set_label("New label").unwrap();
    disk.set_maximum_length(10_000_000).unwrap();
    disk.set_application_data(&[1, 2, 3]).unwrap();
    assert_error!(disk.set_maximum_length(1), Error::InvalidArgument(_));
    assert_error!(disk.set_application_data(&[0; 5000]), Error::InvalidArgument(_));
    drop(disk);
    let reopened = fixture.open();
    assert_eq!(reopened.info().unwrap().label, "New label");
    assert_eq!(reopened.info().unwrap().maximum_length, 10_000_000);
    assert_eq!(reopened.application_data().unwrap(), [1, 2, 3]);
}

#[test]
fn a_full_disk_rejects_files_but_can_still_be_cleaned() {
    let fixture = Fixture::new();
    let disk = fixture.create_with(&DiskOptions { maximum_length: 200_000, ..fixture.plain() }).unwrap();
    disk.files().write("/first", &random_bytes(150_000, 0)[..]).unwrap();
    let used = disk.info().unwrap().used_space;
    let second = random_bytes(100_000, 0);
    assert_error!(disk.files().write("/second", &second[..]), Error::DiskFull { maximum_length: 200_000 });
    assert!(!disk.files().exists("/second"));
    assert_eq!(disk.info().unwrap().used_space, used);
    disk.files().delete("/first").unwrap();
    disk.files().write("/second", &second[..]).unwrap();
    assert_healthy(&disk);
}

#[test]
fn deleting_gives_space_back_to_the_host() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let empty = disk.info().unwrap().length;
    disk.files().write("/large", &random_bytes(3_000_000, 0)[..]).unwrap();
    assert!(disk.info().unwrap().length > 3_000_000);
    disk.files().delete("/large").unwrap();
    disk.files().create_directory("/x").unwrap();
    assert!(fs::metadata(fixture.disk_file()).unwrap().len() <= empty + 2 * 4096);
}

#[test]
fn changes_are_reported_after_they_are_saved() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let changes = Arc::new(Mutex::new(Vec::new()));
    let log = changes.clone();
    let subscription = disk.subscribe(move |change| {
        let new_path = change.new_path.as_ref().map(|path| format!(" {path}")).unwrap_or_default();
        log.lock().unwrap().push(format!("{:?} {}{new_path}", change.kind, change.path));
    });
    let files = disk.files();
    files.write("/a/b", &b"1"[..]).unwrap();
    files.replace("/a/b", &b"2"[..]).unwrap();
    files.rename("/a/b", "c").unwrap();
    files.copy("/a/c", "/d", false).unwrap();
    files.move_to("/d", "/a/d", false).unwrap();
    files.set_attributes("/a/d", Attributes { hidden: true, read_only: false }).unwrap();
    let id = disk.recycle_bin().recycle("/a/d", false).unwrap().id;
    disk.recycle_bin().restore_to(id, "/e").unwrap();
    files.delete("/e").unwrap();
    disk.maintenance().format().unwrap();
    assert_error!(files.delete("/missing"), Error::NotFound { .. });
    drop(subscription);
    files.create_directory("/unheard").unwrap();
    assert_eq!(
        *changes.lock().unwrap(),
        [
            "Created /a",
            "Created /a/b",
            "Modified /a/b",
            "Renamed /a/b /a/c",
            "Copied /a/c /d",
            "Moved /d /a/d",
            "Modified /a/d",
            "Recycled /a/d",
            "Restored /a/d /e",
            "Deleted /e",
            "Formatted /",
        ]
    );
}

#[test]
fn several_threads_can_use_the_same_disk() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    std::thread::scope(|scope| {
        for i in 0..40 {
            let disk = &disk;
            scope.spawn(move || {
                let content = random_bytes(20_000 + i, i as u64);
                disk.files().write(format!("/{i}"), &content[..]).unwrap();
                assert!(disk.files().read(format!("/{i}")).unwrap() == content);
            });
        }
    });
    assert_eq!(disk.files().list("/").unwrap().len(), 40);
    assert_healthy(&disk);
}
