use std::{
    collections::HashMap,
    fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use fileboxer::{ClusterSize, Compression, DiskOptions, DiskPath, Encryption, EntryKind, Error, Monitor, SearchQuery};

use crate::{assert_error, support::*};

#[test]
fn committed_changes_are_saved_together() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = changes.clone();
    let _subscription = disk.subscribe(move |_| {
        counter.fetch_add(1, Ordering::Relaxed);
    });
    let transaction = disk.begin_transaction().unwrap();
    for i in 0..100 {
        disk.files().write(format!("/{i}"), &b"text"[..]).unwrap();
    }
    assert_eq!(changes.load(Ordering::Relaxed), 0);
    transaction.commit().unwrap();
    assert_eq!(changes.load(Ordering::Relaxed), 100);
    drop(disk);
    assert_eq!(fixture.open().files().list("/").unwrap().len(), 100);
}

#[test]
fn changes_without_a_commit_are_undone() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.files().write("/a", &b"original"[..]).unwrap();
    let used = disk.info().unwrap().used_space;
    let transaction = disk.begin_transaction().unwrap();
    disk.files().replace("/a", &b"changed"[..]).unwrap();
    disk.files().write("/b", &random_bytes(100_000, 0)[..]).unwrap();
    assert_error!(disk.begin_transaction(), Error::InvalidOperation(_));
    assert_error!(disk.maintenance().defragment(&mut Monitor::new()), Error::InvalidOperation(_));
    drop(transaction);

    assert_eq!(disk.files().read_to_string("/a").unwrap(), "original");
    assert!(!disk.files().exists("/b"));
    assert_eq!(disk.info().unwrap().used_space, used);
    disk.files().write("/c", &b"after"[..]).unwrap();
    assert_healthy(&disk);
}

#[test]
fn a_file_replaced_in_the_same_transaction_leaves_no_space_in_use() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let transaction = disk.begin_transaction().unwrap();
    disk.files().write("/a", &random_bytes(500_000, 0)[..]).unwrap();
    disk.files().replace("/a", &b"small"[..]).unwrap();
    transaction.commit().unwrap();
    assert!(disk.info().unwrap().used_space < 30_000);
}

#[test]
fn an_interrupted_save_keeps_the_previous_state() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.files().write("/first", &random_bytes(50_000, 1)[..]).unwrap();
    drop(disk);
    let before = read(fixture.disk_file());
    let disk = fixture.open();
    let transaction = disk.begin_transaction().unwrap();
    disk.files().write("/second", &random_bytes(50_000, 2)[..]).unwrap();
    disk.files().delete("/first").unwrap();
    transaction.commit().unwrap();
    drop(disk);

    // Everything except the superblocks was written when the power failed.
    let mut interrupted = read(fixture.disk_file());
    interrupted[1024..3072].copy_from_slice(&before[1024..3072]);
    fs::write(fixture.disk_file(), interrupted).unwrap();
    let recovered = fixture.open();
    assert_eq!(recovered.files().read("/first").unwrap(), random_bytes(50_000, 1));
    assert!(!recovered.files().exists("/second"));
    recovered.files().create_directory("/x").unwrap();
    let info = recovered.info().unwrap();
    assert!(info.length - info.used_space <= 3 * 4096, "Space left over is recovered");
}

#[test]
fn a_torn_superblock_falls_back_to_the_previous_one() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.files().write("/a", &b"1"[..]).unwrap();
    disk.files().write("/b", &b"2"[..]).unwrap();
    drop(disk);
    let mut content = read(fixture.disk_file());
    let sequence = |offset: usize| u64::from_be_bytes(content[offset..offset + 8].try_into().unwrap());
    let latest = if sequence(1024) > sequence(2048) { 1024 } else { 2048 };
    content[latest + 100] ^= 0xFF;
    fs::write(fixture.disk_file(), content).unwrap();
    let recovered = fixture.open();
    assert_eq!(recovered.files().read_to_string("/a").unwrap(), "1");
    assert!(!recovered.files().exists("/b"));
}

fn random_operations(seed: u64) {
    let fixture = Fixture::new();
    let mut random = Random::new(seed);
    let mut model: HashMap<String, Vec<u8>> = HashMap::new();
    let mut recycled = HashMap::new();
    let mut disk = fixture
        .create_with(&DiskOptions {
            cluster_size: if seed % 2 == 0 { ClusterSize::ExtraSmall } else { ClusterSize::default() },
            ..fixture.options(Encryption::ALL[(seed % 3) as usize], Compression::ALL[(seed % 2 * 2) as usize])
        })
        .unwrap();

    for step in 0..400 {
        let mut path = || format!("/d{}/f{}", random.below(4), random.below(8));
        let (path, other) = (path(), path());
        let has_parent = disk.files().exists(DiskPath::parse(&other).unwrap().parent());
        match random.below(10) {
            0..4 => {
                let length = random.below(300_000);
                let content = if random.below(2) == 0 { random_bytes(length, step) } else { vec![0; length] };
                disk.files().replace(&path, &content[..]).unwrap();
                model.insert(path, content);
            }
            4 if model.contains_key(&path) => {
                disk.files().delete(&path).unwrap();
                model.remove(&path);
            }
            5 if model.contains_key(&path) && path != other && has_parent => {
                disk.files().copy(&path, &other, true).unwrap();
                model.insert(other, model[&path].clone());
            }
            6 if model.contains_key(&path) && path != other && has_parent => {
                disk.files().move_to(&path, &other, true).unwrap();
                let content = model.remove(&path).unwrap();
                model.insert(other, content);
            }
            7 if model.contains_key(&path) => {
                let id = disk.recycle_bin().recycle(&path, false).unwrap().id;
                let content = model.remove(&path).unwrap();
                recycled.insert(id, (path, content));
            }
            8 => {
                let id = recycled.iter().find(|(_, (path, _))| !model.contains_key(path)).map(|(id, _)| *id);
                if let Some(id) = id {
                    disk.recycle_bin().restore(id).unwrap();
                    let (path, content) = recycled.remove(&id).unwrap();
                    model.insert(path, content);
                }
            }
            9 if step % 5 == 0 => {
                disk.maintenance().defragment(&mut Monitor::new()).unwrap();
                assert!(disk.info().unwrap().fragmentation == 0.0);
            }
            9 => {
                drop(disk);
                disk = fixture.open();
            }
            _ => {}
        }
    }

    assert_healthy(&disk);
    let found = disk.finder().find(&SearchQuery::new("*").only(EntryKind::File)).unwrap();
    let mut expected: Vec<_> = model.keys().map(String::as_str).collect();
    let mut found = paths(&found);
    expected.sort_unstable();
    found.sort_unstable();
    assert_eq!(found, expected);
    for (path, content) in &model {
        assert!(disk.files().read(path).unwrap() == *content, "{path}");
    }
}

#[test]
fn random_operations_match_a_simple_model() {
    std::thread::scope(|scope| {
        for seed in 1..=6 {
            scope.spawn(move || random_operations(seed));
        }
    });
}
