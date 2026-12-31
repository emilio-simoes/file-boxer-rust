use fileboxer::{Attributes, CancellationToken, DirectoryStatistics, Error, Files, Monitor};

use crate::{assert_error, support::*};

fn write(files: Files<'_>, path: &str, text: &str) {
    files.write(path, text.as_bytes()).unwrap();
}

const HIDDEN: Attributes = Attributes { read_only: false, hidden: true };
const READ_ONLY: Attributes = Attributes { read_only: true, hidden: false };

#[test]
fn directories_are_created_with_their_parents() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let directory = disk.files().create_directory("/a/b/c").unwrap();
    assert_eq!(directory.path.as_str(), "/a/b/c");
    assert_eq!(directory.name(), "c");
    assert_eq!(directory.owner, "me");
    drop(disk);

    let disk = fixture.open();
    assert!(disk.files().is_directory("/a/b/c"));
    assert!(!disk.files().is_file("/a/b/c"));
}

#[test]
fn creating_an_existing_directory_changes_nothing() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.files().create_directory("/a").unwrap();
    fixture.advance(1000);
    assert!(disk.files().create_directory("/a").unwrap().created_on < fixture.now());
}

#[test]
fn files_and_directories_cannot_share_a_path() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let files = disk.files();
    write(files, "/file", "");
    files.create_directory("/directory").unwrap();
    assert_error!(files.create_directory("/file"), Error::AlreadyExists(_));
    assert_error!(files.create_directory("/file/child"), Error::AlreadyExists(_));
    assert_error!(files.replace("/directory", &b""[..]), Error::AlreadyExists(_));
    assert_error!(files.write("/file/child", &b""[..]), Error::AlreadyExists(_));
    assert_error!(files.replace("/", &b""[..]), Error::AlreadyExists(_));
}

#[test]
fn names_differ_by_case() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    write(disk.files(), "/File", "upper");
    write(disk.files(), "/file", "lower");
    assert_eq!(disk.files().read_to_string("/File").unwrap(), "upper");
    assert_eq!(disk.files().read_to_string("/file").unwrap(), "lower");
}

#[test]
fn missing_entries_are_reported() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let files = disk.files();
    write(files, "/file", "");
    assert_error!(files.entry("/missing"), Error::NotFound { path, .. } if path.as_str() == "/missing");
    assert_error!(files.open("/"), Error::NotFound { .. });
    assert_error!(files.list("/file"), Error::NotFound { .. });
    assert_error!(files.open("/file/child"), Error::NotFound { .. });
    assert_error!(files.rename("/missing", "x"), Error::NotFound { .. });
    assert_error!(files.copy("/missing", "/x", false), Error::NotFound { .. });
    assert_error!(files.copy("/file", "/missing/x", false), Error::NotFound { .. });
    assert!(!files.exists("/a/../b"));
}

#[test]
fn listings_are_sorted_and_leave_out_hidden_entries() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let files = disk.files();
    for name in ["b.txt", "C.txt", "a.txt", "secret"] {
        write(files, name, "");
    }
    files.create_directory("/z").unwrap();
    files.set_attributes("/secret", HIDDEN).unwrap();
    assert_eq!(paths(&files.list("/").unwrap()), ["/z", "/a.txt", "/b.txt", "/C.txt"]);
    assert_eq!(paths(&files.list_all("/").unwrap()), ["/z", "/a.txt", "/b.txt", "/C.txt", "/secret"]);
    assert!(files.exists("/secret"));
}

#[test]
fn replacing_keeps_the_creation_date_and_attributes() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let files = disk.files();
    let original = files.write("/a", &b"one"[..]).unwrap();
    files.set_attributes("/a", HIDDEN).unwrap();
    fixture.advance(3600);
    assert_error!(files.write("/a", &b"two"[..]), Error::AlreadyExists(_));
    let updated = files.replace("/a", &b"two"[..]).unwrap();
    assert_eq!(updated.created_on, original.created_on);
    assert_eq!(updated.modified_on, fixture.now());
    assert!(updated.attributes.hidden);
    assert_eq!(files.read_to_string("/a").unwrap(), "two");
}

#[test]
fn changing_the_contents_of_a_directory_changes_its_date() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.files().create_directory("/a").unwrap();
    fixture.advance(3600);
    write(disk.files(), "/a/b", "");
    assert_eq!(disk.files().entry("/a").unwrap().modified_on, fixture.now());
    fixture.advance(3600);
    disk.files().delete("/a/b").unwrap();
    assert_eq!(disk.files().entry("/a").unwrap().modified_on, fixture.now());
}

#[test]
fn deleting_a_directory_with_contents_must_be_recursive() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    write(disk.files(), "/a/b/c", "");
    assert_error!(disk.files().delete("/a"), Error::InvalidOperation(_));
    assert_error!(disk.files().delete_with("/", true, false), Error::InvalidOperation(_));
    disk.files().delete_with("/a", true, false).unwrap();
    drop(disk);
    assert!(fixture.open().files().list("/").unwrap().is_empty());
}

#[test]
fn read_only_entries_are_protected() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let files = disk.files();
    write(files, "/a/b", "original");
    write(files, "/c", "other");
    files.set_attributes("/a/b", READ_ONLY).unwrap();
    assert_error!(files.delete_with("/a", true, false), Error::ReadOnly(path) if path.as_str() == "/a/b");
    assert_error!(files.replace("/a/b", &b"new"[..]), Error::ReadOnly(_));
    assert_error!(files.copy("/c", "/a/b", true), Error::ReadOnly(_));
    assert_error!(disk.recycle_bin().recycle("/a", false), Error::ReadOnly(_));
    assert_eq!(files.read_to_string("/a/b").unwrap(), "original");
    files.delete_with("/a", true, true).unwrap();
    assert!(!files.exists("/a"));
}

#[test]
fn attributes_and_dates_can_be_changed() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    write(disk.files(), "/a", "");
    let created = "1999-12-31T22:00:00Z".parse().unwrap();
    let modified = "2000-01-01T22:00:00Z".parse().unwrap();
    disk.files().set_attributes("/a", Attributes { read_only: true, hidden: true }).unwrap();
    disk.files().set_dates("/a", Some(created), None).unwrap();
    disk.files().set_dates("/a", None, Some(modified)).unwrap();
    assert_error!(disk.files().set_attributes("/", HIDDEN), Error::InvalidOperation(_));
    drop(disk);

    let entry = fixture.open().files().entry("/a").unwrap();
    assert!(entry.attributes.hidden && entry.attributes.read_only);
    assert_eq!((entry.created_on, entry.modified_on), (created, modified));
}

#[test]
fn entries_can_be_renamed() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let files = disk.files();
    write(files, "/a/b", "text");
    assert_eq!(files.rename("/a", "x").unwrap().path.as_str(), "/x");
    assert_eq!(files.rename("/x/b", "$weird$ name").unwrap().name(), "$weird$ name");
    assert_eq!(files.rename("/x", "x").unwrap().path.as_str(), "/x");
    files.create_directory("/y").unwrap();
    assert_error!(files.rename("/y", "x"), Error::AlreadyExists(_));
    assert_error!(files.rename("/y", "a/b"), Error::InvalidPath { .. });
    assert_error!(files.rename("/", "x"), Error::InvalidOperation(_));
    drop(disk);
    assert_eq!(fixture.open().files().read_to_string("/x/$weird$ name").unwrap(), "text");
}

#[test]
fn copies_share_storage_until_they_change() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let content = random_bytes(1_000_000, 0);
    disk.files().write("/a/file", &content[..]).unwrap();
    let used = disk.info().unwrap().used_space;
    disk.files().copy("/a", "/b", false).unwrap();
    assert!(disk.info().unwrap().used_space <= used + 4096);
    let statistics = disk.files().statistics("/").unwrap();
    assert_eq!((statistics.files, statistics.directories, statistics.length), (2, 2, 2_000_000));
    assert!(statistics.size_on_disk < 1_100_000);
    disk.files().replace("/a/file", &b"changed"[..]).unwrap();
    drop(disk);

    let disk = fixture.open();
    assert_eq!(disk.files().read("/b/file").unwrap(), content);
    disk.files().delete_with("/b", true, false).unwrap();
    assert!(disk.info().unwrap().used_space < 100_000);
    assert_healthy(&disk);
}

#[test]
fn directories_with_similar_names_are_independent() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    // "/foobar" starts with "/foo", but it is not inside it.
    write(disk.files(), "/foo/file", "text");
    disk.files().copy("/foo", "/foobar", false).unwrap();
    disk.files().move_to("/foobar", "/foobarbaz", false).unwrap();
    assert_eq!(disk.files().read_to_string("/foobarbaz/file").unwrap(), "text");
    assert!(!disk.files().exists("/foobar"));
}

#[test]
fn entries_cannot_be_moved_or_copied_into_themselves() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    disk.files().create_directory("/a/b").unwrap();
    for (source, destination) in [("/a", "/a"), ("/a", "/a/b/c"), ("/a/b", "/a"), ("/", "/a/x")] {
        assert_error!(disk.files().move_to(source, destination, true), Error::InvalidOperation(_));
        assert_error!(disk.files().copy(source, destination, true), Error::InvalidOperation(_));
        assert!(disk.files().is_directory("/a/b"));
    }
}

#[test]
fn directories_can_be_merged() {
    for moving in [true, false] {
        let fixture = Fixture::new();
        let disk = fixture.create();
        let files = disk.files();
        write(files, "/a/sub/same", "new");
        write(files, "/a/sub/added", "added");
        write(files, "/b/sub/same", "old");
        write(files, "/b/sub/kept", "kept");
        let relocate =
            |overwrite| if moving { files.move_to("/a", "/b", overwrite) } else { files.copy("/a", "/b", overwrite) };
        assert_error!(relocate(false), Error::AlreadyExists(_));
        relocate(true).unwrap();
        assert_eq!(paths(&files.list("/b/sub").unwrap()), ["/b/sub/added", "/b/sub/kept", "/b/sub/same"]);
        assert_eq!(files.read_to_string("/b/sub/same").unwrap(), "new");
        assert_eq!(files.exists("/a/sub/same"), !moving);
    }
}

#[test]
fn a_merge_with_conflicts_changes_nothing() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let files = disk.files();
    write(files, "/a/first", "new");
    files.create_directory("/a/second").unwrap();
    write(files, "/b/first", "old");
    write(files, "/b/second", "a file");
    assert_error!(files.move_to("/a", "/b", true), Error::AlreadyExists(_));
    assert_eq!(files.read_to_string("/b/first").unwrap(), "old");
    assert_eq!(files.read_to_string("/a/first").unwrap(), "new");
}

#[test]
fn nesting_has_a_limit_everywhere() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let deep = ["d"; 200].join("/");
    disk.files().create_directory(format!("/x/{deep}")).unwrap();
    disk.files().create_directory(format!("/y/{deep}")).unwrap();
    assert_error!(disk.files().move_to("/x", format!("/y/{deep}/x"), false), Error::InvalidOperation(_));
    assert!(disk.files().is_directory(format!("/x/{deep}")));
    drop(disk);
    assert!(fixture.open().files().is_directory(format!("/y/{deep}")));
}

#[test]
fn statistics_respect_the_options() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let files = disk.files();
    files.write("/a/1", &[0; 10][..]).unwrap();
    files.write("/a/b/2", &[0; 20][..]).unwrap();
    files.write("/a/hidden", &[0; 40][..]).unwrap();
    files.set_attributes("/a/hidden", HIDDEN).unwrap();
    let totals = |statistics: DirectoryStatistics| {
        (statistics.files, statistics.directories, statistics.length, statistics.size_on_disk / 4096)
    };
    assert_eq!(totals(files.statistics("/a").unwrap()), (3, 1, 70, 3));
    assert_eq!(totals(files.statistics_with("/a", false, true).unwrap()), (2, 1, 50, 2));
    assert_eq!(totals(files.statistics_with("/a", true, false).unwrap()), (2, 1, 30, 2));
}

#[test]
fn cancelling_a_write_changes_nothing() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    let token = CancellationToken::new();
    token.cancel();
    let result = disk.files().write_with("/a", &[1][..], false, &mut Monitor::new().cancel_with(&token));
    assert_error!(result, Error::Cancelled);
    assert!(!disk.files().exists("/a"));
}

#[test]
fn text_can_have_a_byte_order_mark() {
    let fixture = Fixture::new();
    let disk = fixture.create();
    for (content, expected) in [
        (&b"\xEF\xBB\xBFol\xC3\xA1"[..], "olá"),
        (b"\xFF\xFEo\0l\0\xE1\0", "olá"),
        (b"\xFE\xFF\0o\0l\0\xE1", "olá"),
        (b"a\xFFb", "a\u{FFFD}b"),
    ] {
        disk.files().replace("/a", content).unwrap();
        assert_eq!(disk.files().read_to_string("/a").unwrap(), expected);
    }
}
