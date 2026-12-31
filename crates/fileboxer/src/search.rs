use std::{fmt, ops::RangeInclusive};

use fancy_regex::{Regex, RegexBuilder};
use jiff::{civil::Date, tz::TimeZone};

use crate::{
    Attributes, DiskPath, Entry, EntryKind, Error, IntoDiskPath, Monitor, Result,
    session::Session,
    text::{compare_names, to_upper, to_upper_text},
    tree::{Children, Describer},
};

/// How the pattern of a [`SearchQuery`] is interpreted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PatternType {
    /// `*` is any text and `?` is any character. Several patterns are separated by `;`, such as `*.jpg;*.png`.
    ///
    /// A pattern with `/` is compared with the whole path, and `**` is any number of directories: `/Photos/**/2024*`. Without it,
    /// only the name is compared.
    #[default]
    Wildcard,
    /// A regular expression that is looked for in the name.
    Regex,
    /// The name contains the pattern.
    Contains,
    /// The name is the pattern.
    Exact,
}

/// What to look for in a disk.
///
/// ```
/// use fileboxer::{SearchQuery, SizeFilter};
///
/// let query = SearchQuery::new("*.jpg;*.png").inside("/Photos")?.filter(SizeFilter::at_least(1024 * 1024));
/// # Ok::<(), fileboxer::Error>(())
/// ```
pub struct SearchQuery {
    /// The text to look for.
    pub pattern: String,
    /// How the pattern is interpreted.
    pub pattern_type: PatternType,
    /// The directory where the search starts.
    pub directory: DiskPath,
    /// Whether upper and lower case are the same.
    pub ignore_case: bool,
    /// Whether the subdirectories are searched too.
    pub recursive: bool,
    /// Whether hidden entries, and the contents of hidden directories, are included.
    pub include_hidden: bool,
    /// Finds only files or only directories.
    pub kind: Option<EntryKind>,
    /// Stops after this number of results.
    pub maximum_results: usize,
    /// Conditions that the entries must meet, all of them.
    pub filters: Vec<Box<dyn EntryFilter>>,
}

impl SearchQuery {
    /// Creates a query that looks for a pattern in the whole disk, ignoring the case and the hidden entries.
    #[must_use]
    pub fn new(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            pattern_type: PatternType::default(),
            directory: DiskPath::root(),
            ignore_case: true,
            recursive: true,
            include_hidden: false,
            kind: None,
            maximum_results: usize::MAX,
            filters: Vec::new(),
        }
    }

    /// Changes how the pattern is interpreted.
    #[must_use]
    pub fn pattern_type(mut self, pattern_type: PatternType) -> Self {
        self.pattern_type = pattern_type;
        self
    }

    /// Searches only inside a directory.
    ///
    /// # Errors
    /// [`Error::InvalidPath`] if the path is not valid.
    pub fn inside(mut self, directory: impl IntoDiskPath) -> Result<Self> {
        self.directory = directory.into_disk_path()?;
        Ok(self)
    }

    /// Finds only files or only directories.
    #[must_use]
    pub fn only(mut self, kind: EntryKind) -> Self {
        self.kind = Some(kind);
        self
    }

    /// Adds a condition: a [`SizeFilter`], a [`DateFilter`], an [`AttributesFilter`], or a function that receives the entry.
    #[must_use]
    pub fn filter(mut self, filter: impl EntryFilter + 'static) -> Self {
        self.filters.push(Box::new(filter));
        self
    }
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self::new("*")
    }
}

impl fmt::Debug for SearchQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SearchQuery")
            .field("pattern", &self.pattern)
            .field("pattern_type", &self.pattern_type)
            .field("directory", &self.directory)
            .finish_non_exhaustive()
    }
}

/// A condition of a search. Any function from an entry to a `bool` is one.
pub trait EntryFilter: Send + Sync {
    /// Whether an entry meets the condition.
    fn matches(&self, entry: &Entry) -> bool;
}

impl<F: Fn(&Entry) -> bool + Send + Sync> EntryFilter for F {
    fn matches(&self, entry: &Entry) -> bool {
        self(entry)
    }
}

/// Finds files by their length, in bytes. Directories never match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SizeFilter(RangeInclusive<u64>);

impl SizeFilter {
    /// Files with an exact length.
    #[must_use]
    pub fn exactly(length: u64) -> Self {
        Self(length..=length)
    }

    /// Files with this length or more.
    #[must_use]
    pub fn at_least(length: u64) -> Self {
        Self(length..=u64::MAX)
    }

    /// Files with this length or less.
    #[must_use]
    pub fn at_most(length: u64) -> Self {
        Self(0..=length)
    }

    /// Files with a length between two values, including both.
    #[must_use]
    pub fn between(range: RangeInclusive<u64>) -> Self {
        Self(range)
    }
}

impl EntryFilter for SizeFilter {
    fn matches(&self, entry: &Entry) -> bool {
        entry.length().is_some_and(|length| self.0.contains(&length))
    }
}

/// One of the dates of an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DateField {
    /// When it was created.
    Created,
    /// When it was last changed.
    Modified,
    /// When it was last read or changed.
    Accessed,
}

/// Finds entries by the day of one of their dates, in the time zone of the computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateFilter {
    field: DateField,
    days: RangeInclusive<Date>,
}

impl DateFilter {
    /// Entries with a date on a day.
    #[must_use]
    pub fn on(field: DateField, day: Date) -> Self {
        Self::between(field, day..=day)
    }

    /// Entries with a date on a day or later.
    #[must_use]
    pub fn since(field: DateField, day: Date) -> Self {
        Self::between(field, day..=Date::MAX)
    }

    /// Entries with a date on a day or before.
    #[must_use]
    pub fn until(field: DateField, day: Date) -> Self {
        Self::between(field, Date::MIN..=day)
    }

    /// Entries with a date between two days, including both.
    #[must_use]
    pub fn between(field: DateField, days: RangeInclusive<Date>) -> Self {
        Self { field, days }
    }
}

impl EntryFilter for DateFilter {
    fn matches(&self, entry: &Entry) -> bool {
        let date = match self.field {
            DateField::Created => entry.created_on,
            DateField::Modified => entry.modified_on,
            DateField::Accessed => entry.accessed_on,
        };
        self.days.contains(&TimeZone::system().to_datetime(date).date())
    }
}

/// Finds entries that have at least some attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttributesFilter(pub Attributes);

impl EntryFilter for AttributesFilter {
    fn matches(&self, entry: &Entry) -> bool {
        (!self.0.read_only || entry.attributes.read_only) && (!self.0.hidden || entry.attributes.hidden)
    }
}

/// Searches the files and directories of a disk. Get it with [`VirtualDisk::finder`](crate::VirtualDisk::finder).
#[derive(Clone, Copy)]
pub struct Finder<'a> {
    pub(crate) session: &'a Session,
}

impl fmt::Debug for Finder<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Finder").finish_non_exhaustive()
    }
}

impl Finder<'_> {
    /// Finds the entries that match a query, sorted by name in each directory.
    ///
    /// The disk is locked during the search, so the filters must not use it.
    ///
    /// # Errors
    /// [`Error::InvalidArgument`] if the pattern is empty or is not a valid regular expression, or [`Error::NotFound`] if the
    /// directory does not exist.
    pub fn find(&self, query: &SearchQuery) -> Result<Vec<Entry>> {
        self.find_with(query, &Monitor::new())
    }

    /// Finds entries like [`find`](Self::find), with a monitor that can cancel it.
    ///
    /// # Errors
    /// The same as [`find`](Self::find), and [`Error::Cancelled`].
    pub fn find_with(&self, query: &SearchQuery, monitor: &Monitor<'_>) -> Result<Vec<Entry>> {
        let matcher = Matcher::new(query)?;
        self.session.read(|disk| {
            let children = disk.state()?.directory(&query.directory)?;
            let mut search = Search {
                query,
                matcher,
                monitor,
                describer: disk.describer(),
                segments: Vec::new(),
                results: Vec::new(),
            };
            search.visit(children, &query.directory)?;
            Ok(search.results)
        })
    }
}

struct Search<'a, 'm> {
    query: &'a SearchQuery,
    matcher: Matcher,
    monitor: &'a Monitor<'m>,
    describer: Describer,
    /// The names from the directory of the query to the current entry.
    segments: Vec<&'a str>,
    results: Vec<Entry>,
}

impl<'a> Search<'a, '_> {
    fn visit(&mut self, children: &'a Children, path: &DiskPath) -> Result<()> {
        self.monitor.check()?;
        let mut children: Vec<_> = children.iter().collect();
        children.sort_by(|(left, _), (right, _)| compare_names(left, right));
        for (name, child) in children {
            if self.results.len() >= self.query.maximum_results {
                break;
            }
            if child.attributes.hidden && !self.query.include_hidden {
                continue;
            }

            self.segments.push(name);
            let child_path = path.append(name);
            if self.query.kind.is_none_or(|kind| kind == child.kind()) && self.matcher.matches(&self.segments)? {
                let entry = self.describer.entry(child, &child_path);
                if self.query.filters.iter().all(|filter| filter.matches(&entry)) {
                    self.results.push(entry);
                }
            }
            if let (true, Some(grandchildren)) = (self.query.recursive, child.children()) {
                self.visit(grandchildren, &child_path)?;
            }
            self.segments.pop();
        }
        Ok(())
    }
}

enum Matcher {
    Wildcard { patterns: Vec<Vec<String>>, ignore_case: bool },
    Regex(Regex),
    Contains { text: String, ignore_case: bool },
    Exact { text: String, ignore_case: bool },
}

const ANY_DIRECTORIES: &str = "**";

impl Matcher {
    fn new(query: &SearchQuery) -> Result<Self> {
        if query.pattern.is_empty() {
            return Err(Error::InvalidArgument("The pattern of a search cannot be empty.".into()));
        }

        let ignore_case = query.ignore_case;
        let text = if ignore_case { to_upper_text(&query.pattern) } else { query.pattern.clone() };
        Ok(match query.pattern_type {
            PatternType::Contains => Self::Contains { text, ignore_case },
            PatternType::Exact => Self::Exact { text, ignore_case },
            PatternType::Regex => Self::Regex(
                RegexBuilder::new(&query.pattern)
                    .case_insensitive(ignore_case)
                    .build()
                    .map_err(|error| Error::InvalidArgument(format!("The regular expression is not valid: {error}")))?,
            ),
            PatternType::Wildcard => {
                let split = |pattern: &str| -> Vec<String> {
                    if pattern.contains(DiskPath::SEPARATOR) {
                        pattern.split(DiskPath::SEPARATOR).filter(|part| !part.is_empty()).map(Into::into).collect()
                    } else {
                        // A pattern without directories is valid at any level.
                        vec![ANY_DIRECTORIES.into(), pattern.into()]
                    }
                };
                let patterns = query.pattern.split(';').map(str::trim).filter(|pattern| !pattern.is_empty());
                Self::Wildcard { patterns: patterns.map(split).collect(), ignore_case }
            }
        })
    }

    fn matches(&self, segments: &[&str]) -> Result<bool> {
        let name = segments.last().copied().unwrap_or_default();
        let fold = |ignore_case: bool| if ignore_case { to_upper_text(name) } else { name.to_owned() };
        Ok(match self {
            Self::Wildcard { patterns, ignore_case } => {
                patterns.iter().any(|pattern| matches_segments(pattern, segments, *ignore_case))
            }
            // Expressions with look-arounds or back-references have a limit of steps.
            Self::Regex(regex) => regex
                .is_match(name)
                .map_err(|_| Error::InvalidArgument("The regular expression takes too long to evaluate.".into()))?,
            Self::Contains { text, ignore_case } => fold(*ignore_case).contains(text),
            Self::Exact { text, ignore_case } => fold(*ignore_case) == *text,
        })
    }
}

fn matches_segments(pattern: &[String], segments: &[&str], ignore_case: bool) -> bool {
    matches_with_star(
        pattern,
        segments,
        |part| part == ANY_DIRECTORIES,
        |part, name| {
            let pattern: Vec<_> = part.chars().collect();
            let name: Vec<_> = name.chars().collect();
            matches_with_star(
                &pattern,
                &name,
                |c| *c == '*',
                |pattern, c| *pattern == '?' || pattern == c || (ignore_case && to_upper(*pattern) == to_upper(*c)),
            )
        },
    )
}

/// Compares a list with a pattern where some elements are any number of others. It goes back only to the last of them, so it never
/// takes exponential time.
fn matches_with_star<P, T>(
    pattern: &[P],
    items: &[T],
    is_star: impl Fn(&P) -> bool,
    is_match: impl Fn(&P, &T) -> bool,
) -> bool {
    let (mut p, mut i) = (0, 0);
    let mut star = None;
    while i < items.len() {
        if p < pattern.len() && is_star(&pattern[p]) {
            star = Some((p, i));
            p += 1;
        } else if p < pattern.len() && is_match(&pattern[p], &items[i]) {
            p += 1;
            i += 1;
        } else if let Some((position, restart)) = star {
            star = Some((position, restart + 1));
            p = position + 1;
            i = restart + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(is_star)
}
