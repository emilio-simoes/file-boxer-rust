use std::{
    fs,
    io::{self, Write},
    path::{self, Path},
};

use fileboxer::{
    Attributes, AttributesFilter, DateField, DateFilter, DiskOptions, DiskPath, Entry, Error as LibraryError, Files,
    Monitor, SearchQuery, SizeFilter, TransferOptions, VirtualDisk, format_size, uuid::Uuid,
};
use fileboxer_shell::FileAssociation;
use serde_json::{Value, json};

use crate::{
    arguments::{AttributeChanges, Command, RecycleBinCommand, Relocation, Search},
    context::{Context, ask_password, password_from_file},
    error::{Error, Result},
    views,
};

pub fn run(context: &Context, command: Command) -> Result<()> {
    match command {
        Command::Create { disk, label, owner, cluster_size, max_size, compression, encryption, force } => {
            let maximum_length = valid_maximum(max_size.unwrap_or(DiskOptions::DEFAULT_MAXIMUM_LENGTH))?;
            let password = match encryption {
                fileboxer::Encryption::None => None,
                _ => context.password("New password: ", true)?,
            };
            let options = DiskOptions {
                label,
                owner: owner.unwrap_or_else(fileboxer_shell::user_name),
                cluster_size,
                compression,
                encryption,
                password,
                maximum_length,
                overwrite: force,
                ..DiskOptions::default()
            };
            let info = VirtualDisk::create(disk, &options)?.info()?;
            context.confirm(&views::info(&info), &format!("Created '{}'.", info.location.display()))
        }
        Command::Info { disk, header: true } => show_header(context, &disk),
        Command::Info { disk, header: false } => show_info(context, &disk),
        Command::Label { disk, label } => {
            let disk = context.open_for_writing(&disk)?;
            disk.set_label(&label)?;
            context.confirm(&views::info(&disk.info()?), &format!("The label is now '{label}'."))
        }
        Command::Resize { disk, size } => resize(context, &disk, size),
        Command::Password { disk, new_password_file } => change_password(context, &disk, new_password_file.as_deref()),
        Command::List { disk, path, all, long, recursive } => {
            let disk = context.open_for_reading(&disk)?;
            let entries = if recursive {
                disk.finder().find(&SearchQuery { include_hidden: all, ..SearchQuery::default().inside(path)? })?
            } else if all {
                disk.files().list_all(path)?
            } else {
                disk.files().list(path)?
            };
            show_entries(context, &entries, long, |entry| {
                let name = if recursive { entry.path.as_str() } else { entry.name() };
                format!("{name}{}", suffix(entry))
            })
        }
        Command::Tree { disk, path, all } => show_tree(context, &disk, &path, all),
        Command::Stat { disk, path } => show_status(context, &disk, &path),
        Command::Mkdir { disk, paths } => {
            let disk = context.open_for_writing(&disk)?;
            let transaction = disk.begin_transaction()?;
            let created = each(&paths, |path| disk.files().create_directory(path))?;
            transaction.commit()?;
            context.confirm(&views::entries(&created), &format!("Created {}.", describe_entries(&created)))
        }
        Command::Remove { disk, paths, recursive, force, recycle } => {
            let disk = context.open_for_writing(&disk)?;
            let transaction = disk.begin_transaction()?;
            for path in &paths {
                if recycle {
                    disk.recycle_bin().recycle(path, force)?;
                } else {
                    disk.files().delete_with(path, recursive, force)?;
                }
            }
            transaction.commit()?;
            let removed: Vec<_> = paths.iter().map(DiskPath::as_str).collect();
            context.confirm(&json!({ "removed": removed }), &format!("Removed {}.", describe(&paths)))
        }
        Command::Move(arguments) => relocate(context, &arguments, true),
        Command::Copy(arguments) => relocate(context, &arguments, false),
        Command::Rename { disk, path, name } => {
            let entry = context.open_for_writing(&disk)?.files().rename(&path, &name)?;
            context.confirm(&views::entry(&entry), &format!("Renamed {path} to {}.", entry.name()))
        }
        Command::Attrib { disk, paths, changes } => change_attributes(context, &disk, &paths, &changes),
        Command::Add { disk, sources, to, overwrite } => {
            let disk = context.open_for_writing(&disk)?;
            let options = TransferOptions { overwrite, ..TransferOptions::default() };
            let added = context.run(|monitor| disk.transfer().import(sources, to, &options, monitor))?;
            context.confirm(&views::entries(&added), &lines(&added, |entry| format!("Added {}.", entry.path)))
        }
        Command::Extract { disk, mut paths, output, overwrite } => {
            if paths.is_empty() {
                paths.push(DiskPath::root());
            }
            let disk = context.open_for_reading(&disk)?;
            let options = TransferOptions { overwrite, ..TransferOptions::default() };
            let created = context.run(|monitor| disk.transfer().export(paths, output, &options, monitor))?;
            let json = json!({ "extracted": created.iter().map(|path| path.to_string_lossy()).collect::<Vec<_>>() });
            context.confirm(&json, &lines(&created, |path| format!("Extracted '{}'.", path.display())))
        }
        Command::Cat { disk, path } => {
            let mut content = context.open_for_reading(&disk)?.files().open(path)?;
            copy_to_output(&mut content)
        }
        Command::Put { disk, path, overwrite } => {
            if context.uses_input_for_password() {
                let message = "The standard input cannot have both the password and the contents of the file.";
                return Err(Error::Usage(message.into()));
            }
            let disk = context.open_for_writing(&disk)?;
            let file = disk.files().write_with(path, io::stdin().lock(), overwrite, &mut Monitor::new())?;
            context.confirm(&views::entry(&file), &format!("Created {}.", file.path))
        }
        Command::Find(search) => {
            let entries = context.open_for_reading(&search.disk)?.finder().find(&query(&search)?)?;
            show_entries(context, &entries, search.long, |entry| entry.path.to_string())
        }
        Command::RecycleBin(command) => run_recycle_bin(context, command),
        Command::Defrag { disk } => {
            let disk = context.open_for_writing(&disk)?;
            let before = disk.info()?.length;
            context.run(|monitor| disk.maintenance().defragment(monitor))?;
            let after = disk.info()?.length;
            context.confirm(
                &json!({ "lengthBefore": before, "lengthAfter": after }),
                &format!("Defragmented. The size went from {} to {}.", format_size(before), format_size(after)),
            )
        }
        Command::Format { disk, force } => {
            if !force {
                return Err(Error::Usage("This deletes everything in the disk. Use --force to confirm it.".into()));
            }
            let disk = context.open_for_writing(&disk)?;
            disk.maintenance().format()?;
            context.confirm(&views::info(&disk.info()?), "The disk is now empty.")
        }
        Command::Verify { disk } => verify(context, &disk),
        Command::Backup { disk, backup, overwrite } => {
            context.run(|monitor| fileboxer::back_up(disk, &backup, overwrite, monitor))?;
            let json = json!({ "backup": full_path(&backup)?, "length": fs::metadata(&backup)?.len() });
            context.confirm(&json, &format!("Created '{}'.", backup.display()))
        }
        Command::Restore { backup, disk, overwrite } => {
            context.run(|monitor| fileboxer::restore_backup(backup, &disk, overwrite, monitor))?;
            context.confirm(&json!({ "disk": full_path(&disk)? }), &format!("Restored '{}'.", disk.display()))
        }
        Command::Associate { application } => {
            let application = path::absolute(application)?;
            if !application.is_file() {
                let message = format!("'{}' does not exist.", application.display());
                return Err(io::Error::new(io::ErrorKind::NotFound, message).into());
            }
            let association = fileboxer_shell::file_association();
            association.associate(&application)?;
            confirm_association(context, &*association, "Virtual disks are now opened with the desktop application.")
        }
        Command::Dissociate => {
            let association = fileboxer_shell::file_association();
            association.dissociate()?;
            confirm_association(context, &*association, "The association was removed.")
        }
    }
}

fn confirm_association(context: &Context, association: &dyn FileAssociation, text: &str) -> Result<()> {
    context.confirm(&json!({ "isAssociated": association.is_associated() }), text)
}

fn valid_maximum(maximum: u64) -> Result<u64> {
    if maximum >= DiskOptions::MINIMUM_MAXIMUM_LENGTH {
        return Ok(maximum);
    }
    let minimum = format_size(DiskOptions::MINIMUM_MAXIMUM_LENGTH);
    Err(Error::Usage(format!("The maximum size cannot be less than {minimum}.")))
}

fn show_header(context: &Context, disk: &Path) -> Result<()> {
    let header = VirtualDisk::read_header(disk)?;
    context.show(&views::header(&header), |output| {
        views::write_properties(
            output,
            &[
                ("Id", &header.id),
                ("Created", &views::date(header.created_on)),
                ("Cluster size", &format_size(header.cluster_size.bytes())),
                ("Compression", &format!("{:?}", header.compression)),
                ("Encryption", &format!("{:?}", header.encryption)),
            ],
        )
    })
}

fn show_info(context: &Context, disk: &Path) -> Result<()> {
    let info = context.open_for_reading(disk)?.info()?;
    context.show(&views::info(&info), |output| {
        views::write_properties(
            output,
            &[
                ("Label", &info.label),
                ("Owner", &info.owner),
                ("Location", &info.location.display()),
                ("Id", &info.id),
                ("Created", &views::date(info.created_on)),
                ("Compression", &format!("{:?}", info.compression)),
                ("Encryption", &format!("{:?}", info.encryption)),
                ("Cluster size", &format_size(info.cluster_size.bytes())),
                ("Maximum size", &format_size(info.maximum_length)),
                ("Used", &format_size(info.used_space)),
                ("Free", &format_size(info.free_space())),
                ("Fragmentation", &format!("{:.0} %", info.fragmentation * 100.0)),
            ],
        )
    })
}

fn resize(context: &Context, disk: &Path, size: u64) -> Result<()> {
    let disk = context.open_for_writing(disk)?;
    let maximum = valid_maximum(size)?;
    let used = disk.info()?.used_space;
    if maximum < used {
        return Err(Error::Usage(format!(
            "The disk is using {}, so its maximum size cannot be {}.",
            views::size_and_bytes(used),
            format_size(maximum)
        )));
    }
    disk.set_maximum_length(maximum)?;
    context.confirm(&views::info(&disk.info()?), &format!("The maximum size is now {}.", format_size(maximum)))
}

fn change_password(context: &Context, path: &Path, new_password_file: Option<&Path>) -> Result<()> {
    if !VirtualDisk::read_header(path)?.is_encrypted() {
        return Err(LibraryError::InvalidOperation("The virtual disk is not encrypted.".into()).into());
    }

    let current = context.password("Current password: ", false)?;
    let disk = VirtualDisk::open(path, current.as_deref())?;
    let new = match new_password_file {
        Some(file) => password_from_file(file)?,
        None => ask_password("New password: ", true)?
            .ok_or_else(|| Error::Usage("Use --new-password-file to give the new password.".into()))?,
    };
    disk.change_password(&current.unwrap_or_default(), &new)?;
    context.confirm(&json!({ "changed": true }), "The password was changed.")
}

fn suffix(entry: &Entry) -> &'static str {
    if entry.is_directory() { "/" } else { "" }
}

fn show_entries(context: &Context, entries: &[Entry], long: bool, name: impl Fn(&Entry) -> String) -> Result<()> {
    context.show(&views::entries(entries), |output| {
        entries.iter().try_for_each(|entry| {
            let name = name(entry);
            writeln!(output, "{}", if long { views::line(entry, &name) } else { name })
        })
    })
}

/// An entry with its contents. Files have none.
struct Branch {
    entry: Entry,
    children: Option<Vec<Branch>>,
}

impl Branch {
    fn read(files: Files<'_>, entry: Entry, all: bool) -> fileboxer::Result<Self> {
        let children = if entry.is_directory() {
            let entries = if all { files.list_all(&entry.path)? } else { files.list(&entry.path)? };
            Some(entries.into_iter().map(|child| Self::read(files, child, all)).collect::<fileboxer::Result<_>>()?)
        } else {
            None
        };
        Ok(Self { entry, children })
    }

    fn to_json(&self) -> Value {
        match &self.children {
            Some(children) => {
                let children: Value = children.iter().map(Self::to_json).collect();
                json!({ "name": self.entry.name(), "type": "directory", "children": children })
            }
            None => json!({ "name": self.entry.name(), "type": "file" }),
        }
    }

    fn write(&self, output: &mut dyn Write, indentation: &str) -> io::Result<()> {
        let children = self.children.as_deref().unwrap_or_default();
        for (index, child) in children.iter().enumerate() {
            let (branch, next) =
                if index + 1 == children.len() { ("└── ", "    ") } else { ("├── ", "│   ") };
            writeln!(output, "{indentation}{branch}{}{}", child.entry.name(), suffix(&child.entry))?;
            child.write(output, &format!("{indentation}{next}"))?;
        }
        Ok(())
    }
}

fn show_tree(context: &Context, disk: &Path, path: &DiskPath, all: bool) -> Result<()> {
    let disk = context.open_for_reading(disk)?;
    disk.files().list(path)?;
    let root = Branch::read(disk.files(), disk.files().entry(path)?, all)?;
    context.show(&root.to_json(), |output| {
        writeln!(output, "{}", root.entry.path)?;
        root.write(output, "")
    })
}

fn show_status(context: &Context, disk: &Path, path: &DiskPath) -> Result<()> {
    let disk = context.open_for_reading(disk)?;
    let entry = disk.files().entry(path)?;
    let contents = if entry.is_directory() { Some(disk.files().statistics(path)?) } else { None };
    let (length, size_on_disk) = match &contents {
        Some(contents) => (contents.length, contents.size_on_disk),
        None => (entry.length().unwrap_or_default(), entry.size_on_disk().unwrap_or_default()),
    };
    let json = json!({
        "entry": views::entry(&entry),
        "contents": contents.map(|contents| json!({
            "files": contents.files,
            "directories": contents.directories,
            "length": contents.length,
            "sizeOnDisk": contents.size_on_disk,
        })),
    });
    context.show(&json, |output| {
        let (kind, size, size_on_disk) =
            (format!("{:?}", entry.kind()), views::size_and_bytes(length), views::size_and_bytes(size_on_disk));
        let summary =
            contents.map(|contents| format!("{} files, {} directories", contents.files, contents.directories));
        let dates = [entry.created_on, entry.modified_on, entry.accessed_on].map(views::date);
        let mut properties: Vec<(&str, &dyn std::fmt::Display)> =
            vec![("Path", &entry.path), ("Type", &kind), ("Size", &size), ("Size on disk", &size_on_disk)];
        if let Some(summary) = &summary {
            properties.push(("Contents", summary));
        }
        properties.extend::<[(&str, &dyn std::fmt::Display); 5]>([
            ("Owner", &entry.owner),
            ("Attributes", &entry.attributes),
            ("Created", &dates[0]),
            ("Modified", &dates[1]),
            ("Accessed", &dates[2]),
        ]);
        views::write_properties(output, &properties)
    })
}

fn relocate(context: &Context, arguments: &Relocation, is_move: bool) -> Result<()> {
    let disk = context.open_for_writing(&arguments.disk)?;
    let Some((destination, sources)) = arguments.paths.split_last() else {
        return Err(Error::Usage("The destination is missing.".into()));
    };
    let into_directory = disk.files().is_directory(destination);
    if sources.len() > 1 && !into_directory {
        // Several entries cannot have the same path, so the destination must be a directory.
        disk.files().list(destination)?;
    }

    let transaction = disk.begin_transaction()?;
    let results = each(sources, |source| {
        let target =
            if into_directory && !source.is_root() { destination.join(source.name())? } else { destination.clone() };
        if is_move {
            disk.files().move_to(source, target, arguments.overwrite)
        } else {
            disk.files().copy(source, target, arguments.overwrite)
        }
    })?;
    transaction.commit()?;
    let verb = if is_move { "Moved" } else { "Copied" };
    context.confirm(&views::entries(&results), &format!("{verb} {} to {destination}.", describe(sources)))
}

fn change_attributes(context: &Context, disk: &Path, paths: &[DiskPath], changes: &AttributeChanges) -> Result<()> {
    let disk = context.open_for_writing(disk)?;
    let transaction = disk.begin_transaction()?;
    let changed = each(paths, |path| {
        let current = disk.files().entry(path)?.attributes;
        let attributes = Attributes {
            read_only: changes.read_only.unwrap_or(current.read_only),
            hidden: changes.hidden.unwrap_or(current.hidden),
        };
        disk.files().set_attributes(path, attributes)
    })?;
    transaction.commit()?;
    context.confirm(&views::entries(&changed), &format!("Changed {}.", describe_entries(&changed)))
}

fn copy_to_output(content: &mut impl io::Read) -> Result<()> {
    let mut output = io::stdout().lock();
    let mut buffer = vec![0; 128 * 1024];
    loop {
        // Errors of the disk must be told apart from the ones of the output.
        let count = content.read(&mut buffer).map_err(LibraryError::from)?;
        if count == 0 {
            return Ok(output.flush()?);
        }
        output.write_all(&buffer[..count])?;
    }
}

fn query(search: &Search) -> Result<SearchQuery> {
    let mut query = SearchQuery {
        ignore_case: !search.case_sensitive,
        include_hidden: search.all,
        recursive: !search.no_recursion,
        kind: search.kind,
        maximum_results: search.limit.unwrap_or(usize::MAX),
        ..SearchQuery::new(&search.pattern).pattern_type(search.match_type).inside(&search.inside)?
    };
    if let Some(minimum) = search.min_size {
        query = query.filter(SizeFilter::at_least(minimum));
    }
    if let Some(maximum) = search.max_size {
        query = query.filter(SizeFilter::at_most(maximum));
    }
    if search.read_only {
        query = query.filter(AttributesFilter(Attributes { read_only: true, hidden: false }));
    }
    for (field, since, until) in [
        (DateField::Created, search.created_since, search.created_until),
        (DateField::Modified, search.modified_since, search.modified_until),
    ] {
        if let Some(day) = since {
            query = query.filter(DateFilter::since(field, day));
        }
        if let Some(day) = until {
            query = query.filter(DateFilter::until(field, day));
        }
    }
    Ok(query)
}

fn run_recycle_bin(context: &Context, command: RecycleBinCommand) -> Result<()> {
    match command {
        RecycleBinCommand::List { disk } => {
            let items = context.open_for_reading(&disk)?.recycle_bin().list()?;
            context.show(&views::recycled(&items), |output| {
                items.iter().try_for_each(|item| {
                    let (date, size) = (views::date(item.recycled_on), format_size(item.length));
                    writeln!(output, "{}  {date}  {size:>10}  {}", item.id, item.original_path())
                })
            })
        }
        RecycleBinCommand::Restore { disk, ids, to } => {
            if to.is_some() && ids.len() > 1 {
                return Err(Error::Usage("Only one entry can be restored to a different path.".into()));
            }
            let disk = context.open_for_writing(&disk)?;
            let transaction = disk.begin_transaction()?;
            let restored = each(&ids, |id| match &to {
                Some(path) => disk.recycle_bin().restore_to(identifier(id)?, path),
                None => disk.recycle_bin().restore(identifier(id)?),
            })?;
            transaction.commit()?;
            context.confirm(&views::entries(&restored), &lines(&restored, |entry| format!("Restored {}.", entry.path)))
        }
        RecycleBinCommand::Delete { disk, ids } => {
            let disk = context.open_for_writing(&disk)?;
            let transaction = disk.begin_transaction()?;
            each(&ids, |id| disk.recycle_bin().delete(identifier(id)?))?;
            transaction.commit()?;
            confirm_deleted(context, ids.len())
        }
        RecycleBinCommand::Empty { disk } => {
            let count = context.open_for_writing(&disk)?.recycle_bin().empty()?;
            confirm_deleted(context, count)
        }
    }
}

/// What is not an identifier cannot be in the recycle bin.
fn identifier(text: &str) -> fileboxer::Result<Uuid> {
    text.parse().map_err(|_| LibraryError::NotFound {
        path: DiskPath::root(),
        message: format!("There is no entry '{text}' in the recycle bin."),
    })
}

fn confirm_deleted(context: &Context, count: usize) -> Result<()> {
    context.confirm(&json!({ "deleted": count }), &format!("Deleted {count} entries."))
}

fn verify(context: &Context, disk: &Path) -> Result<()> {
    let disk = context.open_for_reading(disk)?;
    let result = context.run(|monitor| disk.maintenance().verify(monitor))?;
    let damaged: Vec<_> = result.damaged_files.iter().map(DiskPath::as_str).collect();
    context.confirm(
        &json!({ "isHealthy": result.is_healthy(), "checkedFiles": result.checked_files, "damagedFiles": damaged }),
        &format!("Checked {} files. Damaged: {}.", result.checked_files, damaged.len()),
    )?;
    for path in &damaged {
        eprintln!("fbox: {path} is damaged.");
    }
    if result.is_healthy() { Ok(()) } else { Err(Error::Damaged) }
}

fn each<T, R>(items: &[T], operation: impl FnMut(&T) -> fileboxer::Result<R>) -> fileboxer::Result<Vec<R>> {
    items.iter().map(operation).collect()
}

fn full_path(path: &Path) -> io::Result<String> {
    Ok(path::absolute(path)?.to_string_lossy().into_owned())
}

fn lines<T>(items: &[T], line: impl Fn(&T) -> String) -> String {
    items.iter().map(line).collect::<Vec<_>>().join("\n")
}

fn describe(paths: &[DiskPath]) -> String {
    match paths {
        [path] => path.to_string(),
        _ => format!("{} entries", paths.len()),
    }
}

fn describe_entries(entries: &[Entry]) -> String {
    match entries {
        [entry] => entry.path.to_string(),
        _ => format!("{} entries", entries.len()),
    }
}
