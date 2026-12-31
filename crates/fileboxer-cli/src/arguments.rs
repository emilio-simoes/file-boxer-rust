use std::{fmt::Debug, path::PathBuf};

use clap::{
    Args, Parser, Subcommand,
    builder::{PossibleValuesParser, TypedValueParser},
};
use fileboxer::{
    ClusterSize, Compression, DiskPath, Encryption, EntryKind, PatternType, jiff::civil::Date, parse_size,
};

/// Manages FileBoxer virtual disks: single files that hold a compressed and encrypted file system.
#[derive(Debug, Parser)]
#[command(name = "fbox", version, max_term_width = 120)]
pub struct Arguments {
    #[command(flatten)]
    pub global: GlobalOptions,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Args, Debug)]
pub struct GlobalOptions {
    /// The password of the disk. Other users of the computer may see it, so prefer the `FILEBOXER_PASSWORD` variable,
    /// --password-file or --password-stdin
    #[arg(short, long, global = true, hide_short_help = false)]
    pub password: Option<String>,
    /// A file with the password in the first line
    #[arg(long, global = true, value_name = "FILE")]
    pub password_file: Option<PathBuf>,
    /// Read the password from the first line of the standard input
    #[arg(long, global = true)]
    pub password_stdin: bool,
    /// Show the results as JSON
    #[arg(long, global = true)]
    pub json: bool,
    /// Show only errors and requested information
    #[arg(short, long, global = true)]
    pub quiet: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a virtual disk
    Create {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The label. The default is the name of the file
        #[arg(short, long)]
        label: Option<String>,
        /// The owner. The default is the current user
        #[arg(long)]
        owner: Option<String>,
        /// The size of the storage unit. Small clusters waste less space with small files
        #[arg(long, default_value = "Default", ignore_case = true, value_parser = one_of(&ClusterSize::ALL))]
        cluster_size: ClusterSize,
        /// The maximum size of the disk. For example, 500KB or 1.5GB
        #[arg(long, value_name = "SIZE", value_parser = size)]
        max_size: Option<u64>,
        /// The compression algorithm
        #[arg(short, long, default_value = "None", ignore_case = true, value_parser = one_of(&Compression::ALL))]
        compression: Compression,
        /// The encryption algorithm. It requires a password
        #[arg(short, long, default_value = "None", ignore_case = true, value_parser = one_of(&Encryption::ALL))]
        encryption: Encryption,
        /// Replace the file if it already exists
        #[arg(short, long)]
        force: bool,
    },
    /// Show the properties of a virtual disk
    Info {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// Show only what is available without the password
        #[arg(long)]
        header: bool,
    },
    /// Change the label of a virtual disk
    Label {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The new label
        label: String,
    },
    /// Change the maximum size of a virtual disk
    Resize {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The new maximum size. For example, 500MB or 1.5GB
        #[arg(value_parser = size)]
        size: u64,
    },
    /// Change the password of an encrypted virtual disk
    Password {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// A file with the new password in the first line
        #[arg(long, value_name = "FILE")]
        new_password_file: Option<PathBuf>,
    },
    /// List the contents of a directory
    #[command(visible_alias = "ls")]
    List {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The directory to list
        #[arg(default_value = "/", value_parser = path)]
        path: DiskPath,
        /// Include hidden entries
        #[arg(short, long)]
        all: bool,
        /// Show attributes, sizes and dates
        #[arg(short, long)]
        long: bool,
        /// List the subdirectories too
        #[arg(short, long)]
        recursive: bool,
    },
    /// Show a directory and its contents as a tree
    Tree {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The directory to start from
        #[arg(default_value = "/", value_parser = path)]
        path: DiskPath,
        /// Include hidden entries
        #[arg(short, long)]
        all: bool,
    },
    /// Show the properties of a file or directory
    Stat {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The file or directory
        #[arg(value_parser = path)]
        path: DiskPath,
    },
    /// Create directories and their missing parents
    Mkdir {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The directories to create
        #[arg(required = true, value_parser = path)]
        paths: Vec<DiskPath>,
    },
    /// Delete files and directories
    #[command(visible_alias = "rm")]
    Remove {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The files and directories to delete
        #[arg(required = true, value_parser = path)]
        paths: Vec<DiskPath>,
        /// Delete directories with their contents
        #[arg(short, long)]
        recursive: bool,
        /// Delete read-only entries too
        #[arg(short, long)]
        force: bool,
        /// Move them to the recycle bin, where they can be restored from
        #[arg(long)]
        recycle: bool,
    },
    /// Move files and directories
    #[command(visible_alias = "mv")]
    Move(Relocation),
    /// Copy files and directories
    #[command(visible_alias = "cp")]
    Copy(Relocation),
    /// Change the name of a file or directory
    Rename {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The file or directory
        #[arg(value_parser = path)]
        path: DiskPath,
        /// The new name
        name: String,
    },
    /// Change the attributes of files and directories
    Attrib {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The files and directories
        #[arg(required = true, value_parser = path)]
        paths: Vec<DiskPath>,
        #[command(flatten)]
        changes: AttributeChanges,
    },
    /// Add files and directories to a virtual disk
    Add {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The files and directories to add
        #[arg(required = true)]
        sources: Vec<PathBuf>,
        /// The directory of the disk that receives them
        #[arg(short, long, default_value = "/", value_parser = path)]
        to: DiskPath,
        /// Replace existing files
        #[arg(long)]
        overwrite: bool,
    },
    /// Extract files and directories from a virtual disk
    Extract {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The files and directories to extract. The default is everything
        #[arg(value_parser = path)]
        paths: Vec<DiskPath>,
        /// The host directory that receives them
        #[arg(short, long, value_name = "DIRECTORY", default_value = ".")]
        output: PathBuf,
        /// Replace existing files
        #[arg(long)]
        overwrite: bool,
    },
    /// Write the contents of a file to the standard output
    Cat {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The file
        #[arg(value_parser = path)]
        path: DiskPath,
    },
    /// Create a file with the contents of the standard input
    Put {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The file to create
        #[arg(value_parser = path)]
        path: DiskPath,
        /// Replace the file if it exists
        #[arg(long)]
        overwrite: bool,
    },
    /// Search for files and directories
    Find(Search),
    /// Manage the recycle bin. Use 'remove --recycle' to put entries in it
    #[command(subcommand)]
    RecycleBin(RecycleBinCommand),
    /// Store each file in one piece and remove the unused space
    Defrag {
        /// The path of the virtual disk file
        disk: PathBuf,
    },
    /// Permanently delete everything in a virtual disk
    Format {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// Confirm that everything can be deleted
        #[arg(short, long)]
        force: bool,
    },
    /// Check that no file is damaged
    Verify {
        /// The path of the virtual disk file
        disk: PathBuf,
    },
    /// Save a compressed copy of a virtual disk. It does not need the password
    Backup {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The backup file to create, usually with the extension .fbak
        backup: PathBuf,
        /// Replace the backup file if it exists
        #[arg(long)]
        overwrite: bool,
    },
    /// Recreate a virtual disk from a backup
    Restore {
        /// The backup file
        backup: PathBuf,
        /// The path of the virtual disk to create
        disk: PathBuf,
        /// Replace the virtual disk if it exists
        #[arg(long)]
        overwrite: bool,
    },
    /// Open virtual disks with the desktop application when they are double-clicked
    Associate {
        /// The path of the FileBoxer desktop application
        application: PathBuf,
    },
    /// Undo the 'associate' command
    Dissociate,
}

#[derive(Args, Debug)]
pub struct Relocation {
    /// The path of the virtual disk file
    pub disk: PathBuf,
    /// One or more sources, followed by the destination. If the destination is a directory, they go inside it
    #[arg(required = true, num_args = 2.., value_parser = path)]
    pub paths: Vec<DiskPath>,
    /// Replace existing files and merge existing directories
    #[arg(long)]
    pub overwrite: bool,
}

#[derive(Args, Debug)]
#[group(required = true, multiple = true)]
pub struct AttributeChanges {
    /// Whether they are hidden
    #[arg(long, value_name = "true|false", num_args = 0..=1, default_missing_value = "true")]
    pub hidden: Option<bool>,
    /// Whether they are read-only
    #[arg(long, value_name = "true|false", num_args = 0..=1, default_missing_value = "true")]
    pub read_only: Option<bool>,
}

#[derive(Args, Debug)]
pub struct Search {
    /// The path of the virtual disk file
    pub disk: PathBuf,
    /// What to look for, such as "*.jpg;*.png" or "photos/**/2024*"
    #[arg(default_value = "*")]
    pub pattern: String,
    /// How the pattern is interpreted
    #[arg(short, long = "match", value_name = "TYPE", default_value = "Wildcard", ignore_case = true,
        value_parser = one_of(&[PatternType::Contains, PatternType::Exact, PatternType::Regex, PatternType::Wildcard]))]
    pub match_type: PatternType,
    /// The directory to search
    #[arg(short, long = "in", value_name = "DIRECTORY", default_value = "/", value_parser = path)]
    pub inside: DiskPath,
    /// Tell upper and lower case apart
    #[arg(long)]
    pub case_sensitive: bool,
    /// Include hidden entries
    #[arg(short, long)]
    pub all: bool,
    /// Do not search the subdirectories
    #[arg(long)]
    pub no_recursion: bool,
    /// Find only files or only directories
    #[arg(short = 't', long = "type", value_name = "TYPE", ignore_case = true,
        value_parser = one_of(&[EntryKind::File, EntryKind::Directory]))]
    pub kind: Option<EntryKind>,
    /// Stop after this number of results
    #[arg(long, value_name = "NUMBER")]
    pub limit: Option<usize>,
    /// Show attributes, sizes and dates
    #[arg(short, long)]
    pub long: bool,
    /// Find only read-only entries
    #[arg(long)]
    pub read_only: bool,
    /// The minimum size. For example, 500KB or 1.5GB
    #[arg(long, value_name = "SIZE", value_parser = size)]
    pub min_size: Option<u64>,
    /// The maximum size. For example, 500KB or 1.5GB
    #[arg(long, value_name = "SIZE", value_parser = size)]
    pub max_size: Option<u64>,
    /// Created on this day or later. For example, 2024-12-31
    #[arg(long, value_name = "DATE", value_parser = date)]
    pub created_since: Option<Date>,
    /// Created on this day or before
    #[arg(long, value_name = "DATE", value_parser = date)]
    pub created_until: Option<Date>,
    /// Modified on this day or later
    #[arg(long, value_name = "DATE", value_parser = date)]
    pub modified_since: Option<Date>,
    /// Modified on this day or before
    #[arg(long, value_name = "DATE", value_parser = date)]
    pub modified_until: Option<Date>,
}

#[derive(Debug, Subcommand)]
pub enum RecycleBinCommand {
    /// List the contents of the recycle bin
    List {
        /// The path of the virtual disk file
        disk: PathBuf,
    },
    /// Restore entries from the recycle bin
    Restore {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The identifiers that the list shows
        #[arg(required = true)]
        ids: Vec<String>,
        /// The path to restore to, including the name. The default is the original one
        #[arg(short, long, value_name = "PATH", value_parser = path)]
        to: Option<DiskPath>,
    },
    /// Permanently delete entries from the recycle bin
    Delete {
        /// The path of the virtual disk file
        disk: PathBuf,
        /// The identifiers that the list shows
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// Permanently delete everything in the recycle bin
    Empty {
        /// The path of the virtual disk file
        disk: PathBuf,
    },
}

/// Accepts the names of some values, in upper or lower case.
fn one_of<T: Copy + Debug + Send + Sync + 'static>(values: &'static [T]) -> impl TypedValueParser<Value = T> {
    let names: Vec<String> = values.iter().map(|value| format!("{value:?}")).collect();
    PossibleValuesParser::new(names).try_map(|name| {
        values.iter().find(|value| format!("{value:?}").eq_ignore_ascii_case(&name)).copied().ok_or(name)
    })
}

fn path(text: &str) -> Result<DiskPath, String> {
    DiskPath::parse(text).map_err(|_| format!("'{text}' is not a valid path"))
}

fn size(text: &str) -> Result<u64, String> {
    parse_size(text).ok_or_else(|| format!("'{text}' is not a valid size"))
}

fn date(text: &str) -> Result<Date, String> {
    let parsed = Date::strptime("%Y-%m-%d", text).ok();
    parsed.ok_or_else(|| format!("'{text}' is not a valid date. Use the format year-month-day"))
}
