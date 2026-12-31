use std::{collections::HashSet, fs};

use fileboxer::{Compression, Encryption, Error, Monitor, VirtualDisk};

use crate::{assert_error, support::*};

const ENCRYPTIONS: [Encryption; 2] = [Encryption::Aes256Gcm, Encryption::ChaCha20Poly1305];

fn create(fixture: &Fixture, encryption: Encryption) -> VirtualDisk {
    fixture.create_with(&fixture.options(encryption, Compression::None)).unwrap()
}

fn contains(content: &[u8], text: &[u8]) -> Option<usize> {
    content.windows(text.len()).position(|window| window == text)
}

#[test]
fn the_right_password_is_needed() {
    for encryption in ENCRYPTIONS {
        let fixture = Fixture::new();
        drop(create(&fixture, encryption));
        assert_error!(fixture.try_open(Some("wrong")), Error::InvalidPassword { missing: false, .. });
        assert_error!(fixture.try_open(None), Error::InvalidPassword { missing: true, .. });
        assert!(fixture.open().files().list("/").unwrap().is_empty());
        // The same password, with the accent typed in another way.
        assert!(fixture.try_open(Some("pa\u{301}ssword 🔑")).is_ok());
    }
}

#[test]
fn nothing_readable_is_stored() {
    for encryption in ENCRYPTIONS {
        let fixture = Fixture::new();
        let disk = create(&fixture, encryption);
        let entry = disk.files().write("/SecretName/file", "SecretContent ".repeat(1000).as_bytes()).unwrap();
        assert!(entry.is_encrypted());
        drop(disk);
        assert_eq!(contains(&read(fixture.disk_file()), b"Secret"), None);
    }
}

#[test]
fn equal_files_are_stored_differently() {
    for encryption in ENCRYPTIONS {
        let fixture = Fixture::new();
        let disk = create(&fixture, encryption);
        disk.files().write("/a", &[0; 4096 * 4][..]).unwrap();
        disk.files().write("/b", &[0; 4096 * 4][..]).unwrap();
        drop(disk);
        let content = read(fixture.disk_file());
        let mut clusters = HashSet::new();
        assert!(content[4096..].chunks(4096).all(|cluster| clusters.insert(cluster)));
    }
}

#[test]
fn any_changed_byte_in_a_file_is_detected() {
    let fixture = Fixture::new();
    let disk = create(&fixture, Encryption::ChaCha20Poly1305);
    disk.files().write("/a", &random_bytes(5000, 0)[..]).unwrap();
    drop(disk);
    let original = read(fixture.disk_file());
    // Every changed byte in use must be noticed, either when opening the disk or when reading the file.
    let mut detected = 0;
    for offset in (4096..original.len()).step_by(397) {
        let mut changed = original.clone();
        changed[offset] ^= 1;
        fs::write(fixture.disk_file(), changed).unwrap();
        match fixture.try_open(Some(PASSWORD)).and_then(|disk| disk.files().read("/a")) {
            Ok(content) => assert!(content == random_bytes(5000, 0)),
            Err(Error::Corrupted(_)) => detected += 1,
            Err(error) => panic!("{error:?}"),
        }
    }
    assert!(detected >= 12, "{detected}");
}

#[test]
fn the_password_can_be_changed() {
    for encryption in ENCRYPTIONS {
        let fixture = Fixture::new();
        let disk = create(&fixture, encryption);
        disk.files().write("/a", &b"text"[..]).unwrap();
        assert_error!(disk.change_password("wrong", "new"), Error::InvalidPassword { .. });
        assert_error!(disk.change_password(PASSWORD, ""), Error::InvalidPassword { .. });
        disk.change_password(PASSWORD, "new").unwrap();
        drop(disk);
        assert_error!(fixture.try_open(Some(PASSWORD)), Error::InvalidPassword { .. });
        assert_eq!(fixture.try_open(Some("new")).unwrap().files().read("/a").unwrap(), b"text");

        // The previous password must not work with any of the superblocks.
        let content = read(fixture.disk_file());
        for superblock in [1024, 2048] {
            let mut damaged = content.clone();
            damaged[superblock] ^= 1;
            fs::write(fixture.disk_file(), damaged).unwrap();
            assert_error!(fixture.try_open(Some(PASSWORD)), Error::InvalidPassword { .. });
        }
    }
}

#[test]
fn the_password_of_an_unencrypted_disk_cannot_be_changed() {
    assert_error!(Fixture::new().create().change_password("", "new"), Error::InvalidOperation(_));
}

#[test]
fn accidental_damage_is_detected() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let good = random_bytes(5000, 0);
    disk.files().write("/good", &good[..]).unwrap();
    disk.files().write("/bad", format!("FIND ME{}", "x".repeat(5000)).as_bytes()).unwrap();
    disk.files().copy("/bad", "/copy", false).unwrap();
    drop(disk);
    let mut content = read(fixture.disk_file());
    let position = contains(&content, b"FIND ME").unwrap();
    content[position] ^= 1;
    fs::write(fixture.disk_file(), content).unwrap();

    let disk = fixture.open();
    assert_error!(disk.files().read("/bad"), Error::Corrupted(_));
    assert_eq!(disk.files().read("/good").unwrap(), good);
    let result = disk.maintenance().verify(&mut Monitor::new()).unwrap();
    assert!(!result.is_healthy());
    assert_eq!(result.damaged_files.iter().map(|path| path.as_str()).collect::<Vec<_>>(), ["/bad", "/copy"]);
}

#[test]
fn damaged_headers_are_detected() {
    let fixture = Fixture::new();
    drop(fixture.create());
    let mut content = read(fixture.disk_file());
    content[45] ^= 1;
    fs::write(fixture.disk_file(), content).unwrap();
    assert_error!(fixture.try_open(None), Error::Corrupted(_));
}

#[test]
fn random_damage_never_causes_unexpected_errors() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.files().write("/a/b", &random_bytes(5000, 0)[..]).unwrap();
    disk.recycle_bin().recycle("/a/b", false).unwrap();
    disk.files().write("/c", &random_bytes(5000, 0)[..]).unwrap();
    drop(disk);
    let original = read(fixture.disk_file());
    let mut random = Random::new(7);
    let (mut opened, mut rejected) = (0, 0);
    for i in 0..1000 {
        let mut changed = original.clone();
        let position = random.below(changed.len());
        changed[position] ^= 1 + random.below(255) as u8;
        if i % 4 == 0 {
            changed.truncate(64 + random.below(original.len() - 64));
        }
        fs::write(fixture.disk_file(), changed).unwrap();
        match fixture.try_open(None).and_then(|disk| disk.maintenance().verify(&mut Monitor::new())) {
            Ok(_) => opened += 1,
            Err(error) => {
                assert!(is_library_error(&error), "{error:?}");
                rejected += 1;
            }
        }
    }
    assert!(opened > 100 && rejected > 100, "{opened} {rejected}");
}
