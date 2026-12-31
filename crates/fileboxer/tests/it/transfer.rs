use std::{
    fs::{self, File},
    time::{Duration, SystemTime},
};

use fileboxer::{
    Attributes, CancellationToken, Compression, Encryption, Error, Monitor, Progress, TransferOptions, VirtualDisk,
    jiff::Timestamp,
};

use crate::{assert_error, support::*};

const DEFAULT: TransferOptions = TransferOptions { overwrite: false, preserve_dates: true, include_hidden: true };

fn create(fixture: &Fixture) -> VirtualDisk {
    fixture.create_with(&fixture.options(Encryption::None, Compression::Zstandard)).unwrap()
}

fn date() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(981_173_106)
}

#[test]
fn directories_survive_a_round_trip() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    let content = random_bytes(200_000, 0);
    let file = fixture.host_file("source/a.txt", &content);
    fixture.host_file("source/sub/empty", b"");
    fs::create_dir(fixture.path("source/nothing")).unwrap();
    File::options().write(true).open(&file).unwrap().set_modified(date()).unwrap();
    #[cfg(unix)]
    File::open(fixture.path("source/sub")).unwrap().set_modified(date()).unwrap();

    let source = fixture.path("source/");
    let added = disk.transfer().import([source], "/target", &DEFAULT, &mut Monitor::new()).unwrap();
    assert_eq!(paths(&added), ["/target/source"]);
    let expected = Timestamp::try_from(date()).unwrap();
    assert_eq!(disk.files().entry("/target/source/a.txt").unwrap().modified_on, expected);

    let output = fixture.path("output");
    let created = disk.transfer().export(["/target/source"], &output, &DEFAULT, &mut Monitor::new()).unwrap();
    assert_eq!(created, [output.join("source")]);
    assert_eq!(read(output.join("source/a.txt")), content);
    assert_eq!(read(output.join("source/sub/empty")), b"");
    assert!(output.join("source/nothing").is_dir());
    assert_eq!(fs::metadata(output.join("source/a.txt")).unwrap().modified().unwrap(), date());
    #[cfg(unix)]
    assert_eq!(fs::metadata(output.join("source/sub")).unwrap().modified().unwrap(), date());
    assert_eq!(fs::read_dir(output.join("source")).unwrap().count(), 3);
}

#[test]
fn exporting_the_root_extracts_everything() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    disk.files().write("/a", &b"1"[..]).unwrap();
    disk.files().write("/b/c", &b"2"[..]).unwrap();
    disk.files().write("/hidden", &b"3"[..]).unwrap();
    disk.files().set_attributes("/hidden", Attributes { hidden: true, read_only: false }).unwrap();
    let output = fixture.path("output");
    let options = TransferOptions { include_hidden: false, ..DEFAULT };
    disk.transfer().export(["/"], &output, &options, &mut Monitor::new()).unwrap();
    assert_eq!(read(output.join("b/c")), b"2");
    assert!(!output.join("hidden").exists());
}

#[test]
fn a_failed_import_adds_nothing() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    let first = fixture.host_file("first", &[1, 2, 3]);
    let second = fixture.host_file("second", &[1, 2, 3]);
    let missing = fixture.path("missing");
    disk.files().write("/second", &b"existing"[..]).unwrap();
    let import = |sources: [&std::path::PathBuf; 2], options: &TransferOptions| {
        disk.transfer().import(sources, "/", options, &mut Monitor::new())
    };
    assert_error!(import([&first, &second], &DEFAULT), Error::AlreadyExists(_));
    assert!(!disk.files().exists("/first"));
    assert_error!(import([&first, &missing], &DEFAULT), Error::Io { .. });
    import([&first, &second], &TransferOptions::overwriting()).unwrap();
    assert_eq!(disk.files().read("/second").unwrap(), [1, 2, 3]);
}

#[test]
fn exporting_does_not_replace_files_unless_asked() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    disk.files().write("/a", &b"new"[..]).unwrap();
    let existing = fixture.host_file("output/a", &[1, 2, 3]);
    let output = fixture.path("output");
    let monitor = &mut Monitor::new();
    assert_error!(disk.transfer().export(["/a"], &output, &DEFAULT, monitor), Error::HostFileExists(_));
    assert_eq!(read(&existing), [1, 2, 3]);
    disk.transfer().export(["/a"], &output, &TransferOptions::overwriting(), monitor).unwrap();
    assert_eq!(read(&existing), b"new");
}

#[cfg(unix)]
#[test]
fn links_are_followed_only_to_files() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new();
    let disk = create(&fixture);
    let content = random_bytes(5000, 0);
    let file = fixture.host_file("file", &content);
    fs::create_dir(fixture.path("source")).unwrap();
    let link = fixture.path("source/link");
    let circle = fixture.path("source/circle");
    symlink(&file, &link).unwrap();
    symlink(&circle, &circle).unwrap();
    symlink(fixture.path("source"), fixture.path("source/loop")).unwrap();
    symlink(fixture.path("missing"), fixture.path("source/broken")).unwrap();

    let mut total = 0;
    let mut monitor = Monitor::new().on_progress(|progress| total = progress.total_bytes);
    disk.transfer().import([&fixture.path("source"), &link], "/", &DEFAULT, &mut monitor).unwrap();
    drop(monitor);
    assert_eq!(paths(&disk.files().list("/source").unwrap()), ["/source/link"]);
    assert_eq!(disk.files().read("/source/link").unwrap(), content);
    assert_eq!(disk.files().read("/link").unwrap(), content);
    assert_eq!(total, 10_000);
    assert_error!(disk.transfer().import([circle], "/", &DEFAULT, &mut Monitor::new()), Error::Io { .. });
}

#[test]
fn progress_reaches_the_end() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    fixture.host_file("source/a", &random_bytes(2_500_000, 0));
    fixture.host_file("source/b", &random_bytes(500_000, 0));
    let mut import: Vec<Progress> = Vec::new();
    let mut monitor = Monitor::new().on_progress(|progress| import.push(progress.clone()));
    disk.transfer().import([fixture.path("source")], "/", &DEFAULT, &mut monitor).unwrap();
    drop(monitor);
    let mut export: Vec<Progress> = Vec::new();
    let mut monitor = Monitor::new().on_progress(|progress| export.push(progress.clone()));
    disk.transfer().export(["/source"], fixture.path("output"), &DEFAULT, &mut monitor).unwrap();
    drop(monitor);

    for log in [import, export] {
        assert!(log.len() > 4);
        assert!(log.is_sorted_by(|left, right| left.fraction() <= right.fraction()));
        let last = log.last().unwrap();
        assert!(last.fraction() >= 1.0);
        assert_eq!((last.completed_items, last.completed_bytes), (2, 3_000_000));
    }
}

#[test]
fn cancelling_leaves_no_partial_files() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    fixture.host_file("source/a", &random_bytes(5_000_000, 0));
    let source = [fixture.path("source")];
    let cancel_after_start = |token: &CancellationToken| {
        let cancel = token.clone();
        Monitor::new().cancel_with(token).on_progress(move |progress| {
            if progress.completed_bytes > 0 {
                cancel.cancel();
            }
        })
    };
    let result = disk.transfer().import(&source, "/", &DEFAULT, &mut cancel_after_start(&CancellationToken::new()));
    assert_error!(result, Error::Cancelled);
    assert!(disk.files().list("/").unwrap().is_empty());
    assert!(disk.info().unwrap().used_space < 20_000);

    disk.transfer().import(&source, "/", &DEFAULT, &mut Monitor::new()).unwrap();
    let output = fixture.path("output");
    let mut monitor = cancel_after_start(&CancellationToken::new());
    assert_error!(disk.transfer().export(["/source"], &output, &DEFAULT, &mut monitor), Error::Cancelled);
    assert_eq!(fs::read_dir(output.join("source")).unwrap().count(), 0);
}

#[test]
fn dates_can_be_ignored() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    let file = fixture.host_file("a", b"1");
    let options = TransferOptions { preserve_dates: false, ..DEFAULT };
    disk.transfer().import([file], "/", &options, &mut Monitor::new()).unwrap();
    assert_eq!(disk.files().entry("/a").unwrap().modified_on, fixture.now());
}
