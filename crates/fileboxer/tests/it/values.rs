use fileboxer::{DiskPath, format_size, format_size_with, parse_size};

fn parse(path: &str) -> DiskPath {
    DiskPath::parse(path).unwrap()
}

#[test]
fn paths_are_normalised() {
    for (source, expected) in [
        ("", "/"),
        ("/", "/"),
        ("///", "/"),
        ("hello", "/hello"),
        ("/there", "/there"),
        ("/path/to/directory/", "/path/to/directory"),
        ("path/to/file.txt", "/path/to/file.txt"),
        ("./path/./file", "/path/file"),
        ("\\other\\guys\\separators", "/other/guys/separators"),
        ("/to//much///separators", "/to/much/separators"),
        ("/with/  discard-able   /  spaces   ", "/with/discard-able/spaces"),
        ("/a b/$ROOT$", "/a b/$ROOT$"),
        ("/cafe\u{301}", "/caf\u{e9}"),
    ] {
        assert_eq!(parse(source).as_str(), expected);
    }
}

#[test]
fn invalid_paths_are_rejected() {
    for source in ["..", "/a/../b", "/a/b\0c", "/a\nb"] {
        assert!(DiskPath::parse(source).is_err(), "{source:?}");
    }
    let deep = ["a"; DiskPath::MAXIMUM_DEPTH].join("/");
    assert!(DiskPath::parse(&deep).is_ok());
    assert!(DiskPath::parse(&(deep + "/a")).is_err());
}

#[test]
fn names_are_validated() {
    assert!(DiskPath::is_valid_name(&"a".repeat(255)));
    // The limit is in bytes.
    for name in ["a".repeat(256).as_str(), &"ç".repeat(128), "a/b", "a\\b", "", "  "] {
        assert!(!DiskPath::is_valid_name(name), "{name:?}");
    }
}

#[test]
fn parts_of_a_path_are_available() {
    let path = parse("/photos/2024/beach.jpg");
    assert_eq!(path.name(), "beach.jpg");
    assert_eq!(path.parent().as_str(), "/photos/2024");
    assert_eq!(path.segments().collect::<Vec<_>>(), ["photos", "2024", "beach.jpg"]);
    assert_eq!(parse("/photos").parent(), DiskPath::root());
    assert_eq!(DiskPath::root().parent(), DiskPath::root());
    assert_eq!(DiskPath::root().name(), "");
    assert_eq!(DiskPath::root().segments().count(), 0);
    assert_eq!(DiskPath::root().join("a").unwrap().join("/b/c").unwrap().as_str(), "/a/b/c");
}

#[test]
fn descendants_are_compared_by_whole_segments() {
    for (path, ancestor, expected) in
        [("/a/b", "/a", true), ("/a/b", "/", true), ("/a", "/a", false), ("/foobar", "/foo", false), ("/", "/", false)]
    {
        assert_eq!(parse(path).is_descendant_of(&parse(ancestor)), expected, "{path} {ancestor}");
    }
}

#[test]
fn sizes_are_formatted_with_the_best_unit() {
    for (bytes, expected) in [
        (0, "0 B"),
        (1023, "1023 B"),
        (1024, "1 KB"),
        (1536, "1.5 KB"),
        (1024 * 1024 - 1, "1 MB"),
        (2_147_483_648, "2 GB"),
        (i64::MAX as u64, "8 EB"),
    ] {
        assert_eq!(format_size(bytes), expected);
    }
    assert_eq!(format_size_with(1536, ",", &["o", "Ko", "Mo", "Go", "To", "Po", "Eo"]), "1,5 Ko");
}

#[test]
fn sizes_are_parsed() {
    for (text, expected) in [
        ("0", Some(0)),
        ("4096", Some(4096)),
        ("10 b", Some(10)),
        ("1k", Some(1024)),
        ("1.5 MB", Some(1_572_864)),
        ("2GiB", Some(2_147_483_648)),
        ("", None),
        ("MB", None),
        ("-1", None),
        ("1.2.3", None),
        ("5 apples", None),
        ("100000 EB", None),
        ("99999999999999999999999999999999999999", None),
    ] {
        assert_eq!(parse_size(text), expected, "{text}");
    }
}
