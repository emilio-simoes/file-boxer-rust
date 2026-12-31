use std::io::{Read, Seek, SeekFrom};

use fileboxer::{ClusterSize, Compression, DiskOptions, Encryption, Error, Monitor};

use crate::{assert_error, support::*};

const BLOCK: usize = 128 * 1024;

fn contents_survive(encryption: Encryption, compression: Compression, cluster_size: ClusterSize) {
    let fixture = Fixture::new();
    let lengths = [0, 1, 511, 512, 513, BLOCK - 1, BLOCK, BLOCK + 1, 3 * BLOCK, 1_500_000];
    let disk = fixture.create_with(&DiskOptions { cluster_size, ..fixture.options(encryption, compression) }).unwrap();
    for length in lengths {
        disk.files().write(format!("/random/{length}"), &random_bytes(length, length as u64)[..]).unwrap();
        disk.files().write(format!("/zeros/{length}"), &vec![0; length][..]).unwrap();
    }
    drop(disk);

    let disk = fixture.open();
    for length in lengths {
        assert!(disk.files().read(format!("/random/{length}")).unwrap() == random_bytes(length, length as u64));
        assert!(disk.files().read(format!("/zeros/{length}")).unwrap() == vec![0; length]);
        assert_eq!(disk.files().entry(format!("/random/{length}")).unwrap().length(), Some(length as u64));
    }
    assert_healthy(&disk);
}

#[test]
fn contents_survive_with_all_the_formats() {
    std::thread::scope(|scope| {
        for encryption in Encryption::ALL {
            for compression in Compression::ALL {
                for cluster_size in [ClusterSize::ExtraSmall, ClusterSize::Fat32] {
                    scope.spawn(move || contents_survive(encryption, compression, cluster_size));
                }
            }
        }
    });
}

#[test]
fn compression_saves_space_only_when_it_helps() {
    for compression in [Compression::Brotli, Compression::Zstandard] {
        let fixture = Fixture::new();
        let disk = fixture.create_with(&fixture.options(Encryption::None, compression)).unwrap();
        let zeros = disk.files().write("/zeros", &vec![0; 1_000_000][..]).unwrap();
        let random = disk.files().write("/random", &random_bytes(1_000_000, 0)[..]).unwrap();
        assert!(zeros.is_compressed() && zeros.size_on_disk() < Some(10_000));
        assert!(!random.is_compressed() && random.size_on_disk() < Some(1_010_000));
    }
}

#[test]
fn readers_can_seek() {
    let fixture = Fixture::new();
    let disk = fixture.create_with(&fixture.options(Encryption::Aes256Gcm, Compression::Zstandard)).unwrap();
    let mut content = random_bytes(5 * BLOCK + 100, 0);
    content[BLOCK..2 * BLOCK].fill(0);
    disk.files().write("/a", &content[..]).unwrap();
    let mut reader = disk.files().open("/a").unwrap();
    assert_eq!(reader.len(), content.len() as u64);
    let mut random = Random::new(3);
    for _ in 0..100 {
        let start = random.below(content.len());
        let mut buffer = vec![0; (1 + random.below(200_000)).min(content.len() - start)];
        reader.seek(SeekFrom::Start(start as u64)).unwrap();
        reader.read_exact(&mut buffer).unwrap();
        assert!(buffer == content[start..start + buffer.len()]);
    }
    assert_eq!(reader.seek(SeekFrom::End(-10)).unwrap(), content.len() as u64 - 10);
    assert_eq!(reader.read(&mut [0; 100]).unwrap(), 10);
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    assert!(reader.seek(SeekFrom::Current(-(content.len() as i64) - 1)).is_err());
}

#[test]
fn an_open_reader_keeps_its_contents() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let content = random_bytes(400_000, 1);
    disk.files().write("/a", &content[..]).unwrap();
    let mut reader = disk.files().open("/a").unwrap();
    disk.files().delete("/a").unwrap();
    disk.files().write("/b", &random_bytes(400_000, 2)[..]).unwrap();
    let mut read = Vec::new();
    reader.read_to_end(&mut read).unwrap();
    assert!(read == content);
    assert_error!(disk.maintenance().defragment(&mut Monitor::new()), Error::InvalidOperation(_));
    drop(reader);
    disk.files().create_directory("/c").unwrap();
    assert!(disk.info().unwrap().used_space < 450_000);
    assert_healthy(&disk);
}

#[test]
fn a_file_can_be_copied_from_a_reader_of_the_same_disk() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let content = random_bytes(300_000, 1);
    disk.files().write("/a", &content[..]).unwrap();
    let reader = disk.files().open("/a").unwrap();
    disk.files().write("/b", reader).unwrap();
    assert!(disk.files().read("/b").unwrap() == content);
}

#[test]
fn slow_readers_are_read_completely() {
    struct Trickle<'a>(&'a [u8]);

    impl Read for Trickle<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let limit = buffer.len().min(777);
            self.0.read(&mut buffer[..limit])
        }
    }

    let fixture = Fixture::new();
    let disk = fixture.create();
    let content = random_bytes(BLOCK + 5000, 0);
    disk.files().write("/a", Trickle(&content)).unwrap();
    assert!(disk.files().read("/a").unwrap() == content);
}
