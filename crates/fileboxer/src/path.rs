use std::{fmt, str::FromStr, sync::Arc};

use unicode_normalization::UnicodeNormalization;

use crate::{Error, Result};

const SEPARATORS: [char; 2] = ['/', '\\'];

/// The absolute path of a file or directory in a virtual disk, such as `/Photos/2024/beach.jpg`.
///
/// Paths are always valid and in a single form, so two equal paths are the same entry. They are case-sensitive. Both `/` and `\` are
/// accepted as separators, and the first one is optional.
///
/// ```
/// use fileboxer::DiskPath;
///
/// let path: DiskPath = r"Photos\2024\beach.jpg".parse()?;
/// assert_eq!(path.as_str(), "/Photos/2024/beach.jpg");
/// assert_eq!(path.name(), "beach.jpg");
/// assert_eq!(path.parent().join("sunset.jpg")?.as_str(), "/Photos/2024/sunset.jpg");
/// # Ok::<(), fileboxer::Error>(())
/// ```
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiskPath(Arc<str>);

impl DiskPath {
    /// The character between the names of a path.
    pub const SEPARATOR: char = '/';
    /// The maximum length of each name, in bytes of UTF-8.
    pub const MAXIMUM_NAME_LENGTH: usize = 255;
    /// The maximum number of names in a path.
    pub const MAXIMUM_DEPTH: usize = 256;

    /// The root directory, `/`.
    #[must_use]
    pub fn root() -> Self {
        Self("/".into())
    }

    /// Reads a path. An empty text is the root.
    ///
    /// # Errors
    /// [`Error::InvalidPath`] if a name is not valid, for example because it is `..` or has more than 255 bytes.
    pub fn parse(path: &str) -> Result<Self> {
        let mut value = String::with_capacity(path.len() + 1);
        let mut depth = 0;
        for part in path.split(SEPARATORS).map(str::trim).filter(|part| !part.is_empty() && *part != ".") {
            depth += 1;
            let name = if depth > Self::MAXIMUM_DEPTH {
                Err(format!("a path cannot have more than {} levels", Self::MAXIMUM_DEPTH))
            } else {
                normalize(part)
            };
            let name = name.map_err(|reason| Error::InvalidPath { path: path.into(), reason })?;
            value.push(Self::SEPARATOR);
            value.push_str(&name);
        }

        Ok(if value.is_empty() { Self::root() } else { Self(value.into()) })
    }

    /// Checks whether a text can be the name of a file or directory.
    #[must_use]
    pub fn is_valid_name(name: &str) -> bool {
        Self::normalize_name(name).is_ok()
    }

    /// The whole path, which always starts with `/`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this is the root directory.
    #[must_use]
    pub fn is_root(&self) -> bool {
        self.0.len() == 1
    }

    /// The last name of the path, or an empty text for the root.
    #[must_use]
    pub fn name(&self) -> &str {
        self.0.rsplit(Self::SEPARATOR).next().unwrap_or_default()
    }

    /// The directory that contains this path. The parent of the root is the root.
    #[must_use]
    pub fn parent(&self) -> Self {
        match self.0.rfind(Self::SEPARATOR) {
            Some(index) if index > 0 => Self(self.0[..index].into()),
            _ => Self::root(),
        }
    }

    /// The names of the path, from the root to the entry. The root has none.
    pub fn segments(&self) -> impl Iterator<Item = &str> + Clone {
        self.0[1..].split(Self::SEPARATOR).filter(|name| !name.is_empty())
    }

    /// Adds a relative path to this one.
    ///
    /// # Errors
    /// [`Error::InvalidPath`] if the result is not a valid path.
    pub fn join(&self, relative_path: &str) -> Result<Self> {
        Self::parse(&format!("{self}/{relative_path}"))
    }

    /// Whether this path is inside a directory, at any level. A path is not a descendant of itself.
    #[must_use]
    pub fn is_descendant_of(&self, ancestor: &Self) -> bool {
        if ancestor.is_root() {
            return !self.is_root();
        }
        self.0.strip_prefix(&*ancestor.0).is_some_and(|rest| rest.starts_with(Self::SEPARATOR))
    }

    pub(crate) fn normalize_name(name: &str) -> Result<String> {
        if name.contains(SEPARATORS) { Err("a name cannot contain path separators".into()) } else { normalize(name) }
            .map_err(|reason| Error::InvalidPath { path: name.into(), reason })
    }

    /// Adds a name that is known to be valid.
    pub(crate) fn append(&self, name: &str) -> Self {
        Self(if self.is_root() { format!("/{name}") } else { format!("{self}/{name}") }.into())
    }
}

fn normalize(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("a name cannot be empty".into());
    }
    if name == "." || name == ".." {
        return Err(format!("'{name}' is not a valid name"));
    }
    if name.chars().any(char::is_control) {
        return Err("a name cannot contain control characters".into());
    }

    let composed: String = name.nfc().collect();
    if composed.len() > DiskPath::MAXIMUM_NAME_LENGTH {
        return Err(format!("a name cannot be longer than {} bytes", DiskPath::MAXIMUM_NAME_LENGTH));
    }
    Ok(composed)
}

impl Default for DiskPath {
    fn default() -> Self {
        Self::root()
    }
}

impl fmt::Display for DiskPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.0)
    }
}

impl fmt::Debug for DiskPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

impl AsRef<str> for DiskPath {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl FromStr for DiskPath {
    type Err = Error;

    fn from_str(path: &str) -> Result<Self> {
        Self::parse(path)
    }
}

/// Something that can be used as a path of a virtual disk: a [`DiskPath`], or a text that is read as one.
///
/// It lets methods be called with either: `files.exists("/Notes")` or `files.exists(&path)`.
pub trait IntoDiskPath {
    /// Makes the path.
    ///
    /// # Errors
    /// [`Error::InvalidPath`] if the text is not a valid path.
    fn into_disk_path(self) -> Result<DiskPath>;
}

impl IntoDiskPath for DiskPath {
    fn into_disk_path(self) -> Result<DiskPath> {
        Ok(self)
    }
}

impl IntoDiskPath for &DiskPath {
    fn into_disk_path(self) -> Result<DiskPath> {
        Ok(self.clone())
    }
}

impl IntoDiskPath for &str {
    fn into_disk_path(self) -> Result<DiskPath> {
        DiskPath::parse(self)
    }
}

impl IntoDiskPath for &String {
    fn into_disk_path(self) -> Result<DiskPath> {
        DiskPath::parse(self)
    }
}

impl IntoDiskPath for String {
    fn into_disk_path(self) -> Result<DiskPath> {
        DiskPath::parse(&self)
    }
}
