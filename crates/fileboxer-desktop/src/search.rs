//! Looks for entries in a disk.

use fileboxer::{
    DateField, DateFilter, DiskPath, Entry, EntryKind, Error, PatternType, SearchQuery, SizeFilter,
    jiff::{ZonedDateTime, civil::Date},
};
use gpui_kit::{App, AppContext as _, Context, EventEmitter, Task, WeakEntity};

use crate::{
    dialogs::{Closed, SelectFolderDialog},
    disk::DiskModel,
    entries::EntryItem,
    errors::describe,
    formatting::read_size,
    services::Services,
    texts::{tr, tr_with},
};

/// How a size or a date is compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    /// The same.
    Equal,
    /// The same or more.
    AtLeast,
    /// The same or less.
    AtMost,
    /// From one to another.
    Between,
}

/// What to look for, and what was found.
pub struct SearchModel {
    /// The text to look for.
    pub pattern: String,
    /// How the text is interpreted.
    pub pattern_type: PatternType,
    /// Whether upper and lower case are different.
    pub is_case_sensitive: bool,
    /// Where the search starts.
    pub folder: DiskPath,
    /// Whether to find only files or folders.
    pub kind: Option<EntryKind>,
    /// Whether the size matters.
    pub filter_by_size: bool,
    /// How the size is compared.
    pub size_comparison: Comparison,
    /// The sizes, as the user writes them.
    pub sizes: [String; 2],
    /// Whether a date matters.
    pub filter_by_date: bool,
    /// Which date.
    pub date_field: DateField,
    /// How the date is compared.
    pub date_comparison: Comparison,
    /// The dates.
    pub dates: [Option<Date>; 2],
    /// What was found.
    pub results: Vec<EntryItem>,
    /// How many were found.
    pub summary: String,
    /// What went wrong.
    pub error: String,
    /// The selected result.
    pub selected: Option<usize>,
    /// Whether the search is in progress.
    pub is_searching: bool,
    disk: WeakEntity<DiskModel>,
    services: Services,
}

impl EventEmitter<Closed> for SearchModel {}

impl SearchModel {
    /// Creates a search that starts in a folder.
    pub fn new(disk: WeakEntity<DiskModel>, folder: DiskPath, services: Services) -> Self {
        let today = ZonedDateTime::now().date();
        Self {
            pattern: "*".into(),
            pattern_type: PatternType::Wildcard,
            is_case_sensitive: false,
            folder,
            kind: None,
            filter_by_size: false,
            size_comparison: Comparison::AtLeast,
            sizes: Default::default(),
            filter_by_date: false,
            date_field: DateField::Modified,
            date_comparison: Comparison::Equal,
            dates: [Some(today); 2],
            results: Vec::new(),
            summary: String::new(),
            error: String::new(),
            selected: None,
            is_searching: false,
            disk,
            services,
        }
    }

    /// The disk where it searches.
    pub fn title(&self, cx: &App) -> String {
        let disk = self.disk.upgrade();
        tr_with("SearchIn", &[&disk.as_ref().map_or("", |disk| disk.read(cx).title())])
    }

    /// Looks for the entries.
    pub fn search(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let Some(disk) = self.disk.upgrade() else {
            return Task::ready(());
        };
        cx.notify();
        self.error.clear();
        let (virtual_disk, show_hidden, is_busy) = {
            let disk = disk.read(cx);
            (disk.disk().clone(), disk.show_hidden(cx), disk.is_busy(cx))
        };
        if is_busy || self.is_searching {
            self.error = tr("ErrorBusy").into();
            return Task::ready(());
        }
        let query = match self.create_query(show_hidden) {
            Ok(query) => query,
            Err(error) => {
                self.error = error;
                return Task::ready(());
            }
        };
        self.is_searching = true;
        let search = cx.background_executor().spawn(async move { virtual_disk.finder().find(&query) });
        cx.spawn(async move |this, cx| {
            let result = search.await;
            let _ = this.update(cx, |this, cx| {
                this.is_searching = false;
                this.show(result);
                cx.notify();
            });
        })
    }

    fn show(&mut self, result: Result<Vec<Entry>, Error>) {
        match result {
            Ok(entries) => {
                self.selected = None;
                self.summary = tr_with("ResultsFound", &[&entries.len()]);
                self.results = entries.into_iter().map(EntryItem::from).collect();
            }
            Err(Error::InvalidArgument(_)) => self.error = tr("ErrorInvalidPattern").into(),
            Err(error) => self.error = describe(&error),
        }
    }

    fn create_query(&self, show_hidden: bool) -> Result<SearchQuery, String> {
        let mut query = SearchQuery::new("*");
        if !self.pattern.is_empty() {
            query.pattern.clone_from(&self.pattern);
            query.pattern_type = self.pattern_type;
        }
        query.directory = self.folder.clone();
        query.ignore_case = !self.is_case_sensitive;
        query.include_hidden = show_hidden;
        query.kind = self.kind;

        if self.filter_by_size {
            let range = range(self.size_comparison, self.sizes.each_ref().map(|size| read_size(size)));
            let (first, second) = range.ok_or_else(|| tr("ErrorInvalidSizeRange").to_owned())?;
            query = query.filter(match self.size_comparison {
                Comparison::Equal => SizeFilter::exactly(first),
                Comparison::AtLeast => SizeFilter::at_least(first),
                Comparison::AtMost => SizeFilter::at_most(first),
                Comparison::Between => SizeFilter::between(first..=second),
            });
        }
        if self.filter_by_date {
            let (first, second) =
                range(self.date_comparison, self.dates).ok_or_else(|| tr("ErrorInvalidDateRange").to_owned())?;
            query = query.filter(match self.date_comparison {
                Comparison::Equal => DateFilter::on(self.date_field, first),
                Comparison::AtLeast => DateFilter::since(self.date_field, first),
                Comparison::AtMost => DateFilter::until(self.date_field, first),
                Comparison::Between => DateFilter::between(self.date_field, first..=second),
            });
        }
        Ok(query)
    }

    /// Asks where the search starts.
    pub fn change_folder(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let Some(disk) = self.disk.upgrade() else {
            return Task::ready(());
        };
        let (services, folder) = (self.services.clone(), self.folder.clone());
        cx.spawn(async move |this, cx| {
            let dialog = disk.read_with(cx, |disk, cx| {
                let folder = if disk.disk().files().is_directory(&folder) { folder } else { DiskPath::root() };
                SelectFolderDialog::new(
                    tr("ChangeFolder"),
                    disk.disk().clone(),
                    disk.title().into(),
                    folder,
                    disk.show_hidden(cx),
                    services.clone(),
                )
            });
            let dialog = match dialog {
                Ok(dialog) => cx.new(|_| dialog),
                Err(error) => return services.error(&error, cx).await,
            };
            services.show(dialog.clone(), cx).await;
            let selected = dialog.read_with(cx, |dialog, _| dialog.is_accepted.then(|| dialog.selected.clone()));
            let _ = this.update(cx, |this, cx| {
                this.folder = selected.unwrap_or_else(|| this.folder.clone());
                cx.notify();
            });
        })
    }

    /// Selects a result.
    pub fn select(&mut self, position: usize, cx: &mut Context<Self>) {
        self.selected = Some(position);
        cx.notify();
    }

    /// Shows the folder of the selected result, with it selected.
    pub fn open_folder(&mut self, cx: &mut Context<Self>) {
        if let (Some(item), Some(disk)) = (self.selected.and_then(|i| self.results.get(i)), self.disk.upgrade()) {
            let path = item.entry.path.clone();
            disk.update(cx, |disk, cx| disk.reveal(&path, cx));
        }
    }

    /// Shows the properties of the selected result.
    pub fn show_properties(&mut self, cx: &mut Context<Self>) -> Task<()> {
        match (self.selected.and_then(|i| self.results.get(i)), self.disk.upgrade()) {
            (Some(item), Some(disk)) => {
                let item = item.clone();
                disk.update(cx, |disk, cx| disk.show_properties(item, cx))
            }
            _ => Task::ready(()),
        }
    }

    /// Ends the search.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(Closed);
    }
}

/// The limits of a comparison, if they are valid.
fn range<T: Copy + PartialOrd>(comparison: Comparison, values: [Option<T>; 2]) -> Option<(T, T)> {
    let first = values[0]?;
    if comparison != Comparison::Between {
        return Some((first, first));
    }
    values[1].filter(|second| *second >= first).map(|second| (first, second))
}
