use fileboxer::{
    Attributes, AttributesFilter, CancellationToken, DateField, DateFilter, Entry, EntryFilter, EntryKind, Error,
    Monitor, PatternType, SearchQuery, SizeFilter, VirtualDisk,
    jiff::{ToSpan, civil::date, tz::TimeZone},
};

use crate::{assert_error, support::*};

fn create(fixture: &Fixture) -> VirtualDisk {
    let disk = fixture.create();
    for (path, length) in [
        ("/photos/2023/beach.JPG", 3000),
        ("/photos/2024/beach.jpg", 2000),
        ("/photos/2024/raw/beach.raw", 9000),
        ("/photos/cover.png", 100),
        ("/notes (1).txt", 0),
        ("/hidden/secret.jpg", 10),
    ] {
        disk.files().write(path, &vec![0; length][..]).unwrap();
    }
    disk.files().set_attributes("/hidden", Attributes { hidden: true, read_only: false }).unwrap();
    disk
}

fn count(disk: &VirtualDisk, query: &SearchQuery) -> usize {
    disk.finder().find(query).unwrap().len()
}

#[test]
fn wildcards() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    disk.files().write("/😀.md", &b""[..]).unwrap();
    for (pattern, expected) in [
        ("*.jpg", "/photos/2023/beach.JPG /photos/2024/beach.jpg"),
        ("*.png;*.raw", "/photos/2024/raw/beach.raw /photos/cover.png"),
        ("beach.???", "/photos/2023/beach.JPG /photos/2024/beach.jpg /photos/2024/raw/beach.raw"),
        ("202?", "/photos/2023 /photos/2024"),
        ("beach", ""),
        ("b*c*.r*w", "/photos/2024/raw/beach.raw"),
        ("photos/*/beach.*", "/photos/2023/beach.JPG /photos/2024/beach.jpg"),
        ("photos/**/beach.*", "/photos/2023/beach.JPG /photos/2024/beach.jpg /photos/2024/raw/beach.raw"),
        ("**/raw/**", "/photos/2024/raw /photos/2024/raw/beach.raw"),
        ("/photos", "/photos"),
        // Special characters of regular expressions have no meaning here.
        ("notes .1..*", ""),
        ("?.md", "/😀.md"),
    ] {
        let found = disk.finder().find(&SearchQuery::new(pattern)).unwrap();
        assert_eq!(paths(&found).join(" "), expected, "{pattern}");
    }
    assert_eq!(count(&disk, &SearchQuery::new("notes (1).*")), 1);
}

#[test]
fn pattern_types_and_case() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    for (pattern_type, pattern, ignore_case, expected) in [
        (PatternType::Contains, "EAC", true, 3),
        (PatternType::Contains, "EAC", false, 0),
        (PatternType::Exact, "BEACH.jpg", true, 2),
        (PatternType::Exact, "beach.jpg", false, 1),
        (PatternType::Wildcard, "*.jpg", false, 1),
        (PatternType::Regex, "^be.*(jpg|raw)$", true, 3),
        (PatternType::Regex, "^be.*(jpg|raw)$", false, 2),
        (PatternType::Regex, "(?<=ea)ch", true, 3),
    ] {
        let query = SearchQuery { ignore_case, ..SearchQuery::new(pattern).pattern_type(pattern_type) };
        assert_eq!(count(&disk, &query), expected, "{query:?}");
    }
}

#[test]
fn invalid_queries_are_reported() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    let find = |query: SearchQuery| disk.finder().find(&query);
    assert_error!(find(SearchQuery::new("(").pattern_type(PatternType::Regex)), Error::InvalidArgument(_));
    assert_error!(find(SearchQuery::new("")), Error::InvalidArgument(_));
    assert_error!(find(SearchQuery::default().inside("/missing").unwrap()), Error::NotFound { .. });
}

#[test]
fn hostile_patterns_do_not_hang() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    disk.files().write(format!("/{}", "a".repeat(200)), &b""[..]).unwrap();
    assert_eq!(count(&disk, &SearchQuery::new("*a".repeat(60) + "b")), 0);
    assert_eq!(count(&disk, &SearchQuery::new("^(a+)+b$").pattern_type(PatternType::Regex)), 0);
    let query = SearchQuery::new(r"^(a+)+\1b$").pattern_type(PatternType::Regex);
    assert_error!(disk.finder().find(&query), Error::InvalidArgument(_));
}

#[test]
fn the_search_can_be_limited() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    let query = SearchQuery { recursive: false, ..SearchQuery::default().inside("/photos").unwrap() };
    let found = disk.finder().find(&query).unwrap();
    assert_eq!(paths(&found), ["/photos/2023", "/photos/2024", "/photos/cover.png"]);
    assert_eq!(count(&disk, &SearchQuery::new("beach*").inside("/photos/2024").unwrap()), 2);
    assert_eq!(count(&disk, &SearchQuery { maximum_results: 2, ..SearchQuery::default() }), 2);
    assert_eq!(count(&disk, &SearchQuery::default().only(EntryKind::Directory)), 4);
    assert_eq!(count(&disk, &SearchQuery { include_hidden: true, ..SearchQuery::new("*.jpg") }), 3);
}

#[test]
fn entries_can_be_filtered() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    fn with(filter: impl EntryFilter + 'static) -> SearchQuery {
        SearchQuery::default().filter(filter)
    }
    assert_eq!(count(&disk, &with(SizeFilter::exactly(0))), 1);
    assert_eq!(count(&disk, &with(SizeFilter::at_least(3000))), 2);
    assert_eq!(count(&disk, &with(SizeFilter::at_most(100))), 2);
    assert_eq!(count(&disk, &with(SizeFilter::between(100..=3000))), 3);
    assert_eq!(count(&disk, &with(SizeFilter::at_least(100)).filter(SizeFilter::at_most(100))), 1);

    let read_only = Attributes { read_only: true, hidden: false };
    disk.files().set_attributes("/photos/cover.png", read_only).unwrap();
    assert_eq!(count(&disk, &with(AttributesFilter(read_only))), 1);
    assert_eq!(count(&disk, &with(|entry: &Entry| entry.owner == "someone else")), 0);
    assert_eq!(count(&disk, &with(|entry: &Entry| entry.name().starts_with("cover"))), 1);

    let day = date(2020, 2, 29);
    let created = day.at(23, 59, 0, 0).to_zoned_datetime(TimeZone::system()).unwrap().timestamp();
    let modified = day.checked_add(10.days()).unwrap().at(12, 0, 0, 0).to_zoned_datetime(TimeZone::system()).unwrap();
    disk.files().set_dates("/photos/cover.png", Some(created), Some(modified.timestamp())).unwrap();
    assert_eq!(count(&disk, &with(DateFilter::on(DateField::Created, day))), 1);
    assert_eq!(count(&disk, &with(DateFilter::on(DateField::Modified, day))), 0);
    assert_eq!(count(&disk, &with(DateFilter::until(DateField::Modified, modified.date()))), 1);
    assert_eq!(count(&disk, &with(DateFilter::between(DateField::Created, day.yesterday().unwrap()..=day))), 1);
    assert!(count(&disk, &with(DateFilter::since(DateField::Accessed, day))) > 1);
}

#[test]
fn a_search_can_be_cancelled() {
    let fixture = Fixture::new();
    let disk = create(&fixture);
    let token = CancellationToken::new();
    token.cancel();
    let monitor = Monitor::new().cancel_with(&token);
    assert_error!(disk.finder().find_with(&SearchQuery::default(), &monitor), Error::Cancelled);
}
