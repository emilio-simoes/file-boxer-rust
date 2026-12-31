use std::{
    fmt::{Debug, Display},
    io::{self, Write},
};

use fileboxer::{
    DiskHeader, DiskInfo, Entry, RecycledEntry, format_size,
    jiff::{Timestamp, tz::TimeZone},
};
use serde_json::{Value, json};

/// The name of a value of an enumeration, with the first letter in lower case.
fn name(value: impl Debug) -> String {
    let name = format!("{value:?}");
    name[..1].to_ascii_lowercase() + &name[1..]
}

fn json_date(date: Timestamp) -> String {
    date.strftime("%Y-%m-%dT%H:%M:%S%.f+00:00").to_string()
}

pub fn info(info: &DiskInfo) -> Value {
    json!({
        "id": info.id.to_string(),
        "label": info.label,
        "owner": info.owner,
        "location": info.location.to_string_lossy(),
        "createdOn": json_date(info.created_on),
        "version": info.version,
        "clusterSize": name(info.cluster_size),
        "compression": name(info.compression),
        "encryption": name(info.encryption),
        "isCompressed": info.is_compressed(),
        "isEncrypted": info.is_encrypted(),
        "length": info.length,
        "maximumLength": info.maximum_length,
        "usedSpace": info.used_space,
        "freeSpace": info.free_space(),
        "fragmentation": info.fragmentation,
    })
}

pub fn header(header: &DiskHeader) -> Value {
    json!({
        "id": header.id.to_string(),
        "createdOn": json_date(header.created_on),
        "clusterSize": name(header.cluster_size),
        "compression": name(header.compression),
        "encryption": name(header.encryption),
        "isEncrypted": header.is_encrypted(),
    })
}

pub fn entry(entry: &Entry) -> Value {
    json!({
        "path": entry.path.as_str(),
        "name": entry.name(),
        "type": name(entry.kind()),
        "length": entry.length(),
        "sizeOnDisk": entry.size_on_disk(),
        "isHidden": entry.attributes.hidden,
        "isReadOnly": entry.attributes.read_only,
        "owner": entry.owner,
        "createdOn": json_date(entry.created_on),
        "modifiedOn": json_date(entry.modified_on),
        "accessedOn": json_date(entry.accessed_on),
    })
}

pub fn entries(items: &[Entry]) -> Value {
    items.iter().map(entry).collect()
}

pub fn recycled(items: &[RecycledEntry]) -> Value {
    let recycled = |item: &RecycledEntry| {
        json!({
            "id": item.id.to_string(),
            "originalPath": item.original_path().as_str(),
            "type": name(item.entry.kind()),
            "recycledOn": json_date(item.recycled_on),
            "length": item.length,
        })
    };
    items.iter().map(recycled).collect()
}

/// A date in the time zone of the computer.
pub fn date(date: Timestamp) -> String {
    TimeZone::system().to_datetime(date).strftime("%Y-%m-%d %H:%M").to_string()
}

pub fn size_and_bytes(bytes: u64) -> String {
    format!("{} ({bytes} bytes)", format_size(bytes))
}

/// One line with the attributes, the size and the date of an entry.
pub fn line(entry: &Entry, name: &str) -> String {
    let flag = |is_set, letter| if is_set { letter } else { '-' };
    format!(
        "{}{}{}  {:>10}  {}  {name}",
        flag(entry.is_directory(), 'd'),
        flag(entry.attributes.read_only, 'r'),
        flag(entry.attributes.hidden, 'h'),
        entry.length().map(format_size).unwrap_or_default(),
        date(entry.modified_on),
    )
}

pub fn write_properties(output: &mut dyn Write, properties: &[(&str, &dyn Display)]) -> io::Result<()> {
    let width = properties.iter().map(|(name, _)| name.len() + 1).max().unwrap_or_default();
    for (name, value) in properties {
        writeln!(output, "{:width$} {value}", format!("{name}:"))?;
    }
    Ok(())
}
