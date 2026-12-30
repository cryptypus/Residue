//! Windows Installer packages are databases. They say exactly what they install.

use std::{collections::HashMap, io::Cursor};

use msi::{Package, Select, Value};

use crate::{Fact, Report};

type Open<'a> = Package<Cursor<&'a [u8]>>;

pub fn is_package(bytes: &[u8]) -> bool {
    Package::open(Cursor::new(bytes)).is_ok_and(|package| package.has_table("Property") && package.has_table("File"))
}

fn rows(package: &mut Open, table: &str, columns: &[&str]) -> Vec<Vec<String>> {
    if !package.has_table(table) || !package.get_table(table).is_some_and(|table| columns.iter().all(|column| table.has_column(column))) {
        return vec![];
    }
    let Ok(found) = package.select_rows(Select::table(table).columns(columns)) else { return vec![] };
    let text = |value: &Value| match value {
        Value::Str(text) => text.clone(),
        Value::Int(number) => number.to_string(),
        Value::Null => String::new(),
    };
    found.map(|row| (0..row.len()).map(|index| text(&row[index])).collect()).collect()
}

/// Names are often written as "SHORT~1.EXE|Long name.exe".
fn long(name: &str) -> &str {
    name.rsplit_once('|').map_or(name, |(_, long)| long)
}

pub struct File {
    /// Its name in the cabinet.
    pub key: String,
    /// Where it comes to lie.
    pub path: String,
    pub size: u64,
}

pub struct Content {
    pub files: Vec<File>,
    /// With "#" in front they are inside the package.
    pub cabinets: Vec<String>,
    /// Programs and scripts that it uses while it installs.
    pub streams: Vec<String>,
}

/// The path of a folder in the package.
fn places(package: &mut Open) -> impl Fn(&str) -> String + use<> {
    let parents: HashMap<String, (String, String)> = rows(package, "Directory", &["Directory", "Directory_Parent", "DefaultDir"]).into_iter()
        .filter_map(|row| Some((row.first()?.clone(), (row.get(1)?.clone(), long(row.get(2)?.split(':').next()?).to_owned())))).collect();
    move |start: &str| {
        let (mut parts, mut now) = (Vec::new(), start.to_owned());
        // A damaged package can point in circles.
        for _ in 0..40 {
            let Some((parent, name)) = parents.get(&now) else { break };
            if parent.is_empty() || *parent == now {
                parts.push(if now == "TARGETDIR" { String::new() } else { format!("[{now}]") });
                break;
            }
            // Folders of Windows have fixed names and an unhelpful own one.
            if now.ends_with("Folder") {
                parts.push(format!("[{now}]"));
                break;
            }
            if name != "." {
                parts.push(name.clone());
            }
            now.clone_from(parent);
        }
        parts.retain(|part| !part.is_empty());
        parts.reverse();
        parts.join("\\")
    }
}

pub fn content(bytes: &[u8]) -> Option<Content> {
    let mut package = Package::open(Cursor::new(bytes)).ok()?;
    let place = places(&mut package);
    let folders: HashMap<String, String> = rows(&mut package, "Component", &["Component", "Directory_"]).into_iter().filter_map(|row| Some((row.first()?.clone(), place(row.get(1)?)))).collect();
    let files = rows(&mut package, "File", &["File", "FileName", "Component_", "FileSize"]).into_iter().filter_map(|row| {
        let [key, name, component, size] = row.try_into().ok()?;
        Some(File { path: format!("{}\\{}", folders.get(&component).map_or("", String::as_str), long(&name)), key, size: size.parse().unwrap_or(0) })
    }).collect();
    let cabinets = rows(&mut package, "Media", &["Cabinet"]).into_iter().flatten().filter(|name| !name.is_empty()).collect();
    let streams = package.streams().filter(|name| name.starts_with("Binary.")).collect();
    Some(Content { files, cabinets, streams })
}

pub fn look(bytes: &[u8], report: &mut Report) {
    let Ok(mut package) = Package::open(Cursor::new(bytes)) else {
        report.gap("The package is damaged");
        return;
    };
    let properties: HashMap<String, String> = rows(&mut package, "Property", &["Property", "Value"]).into_iter().filter_map(|mut row| Some((row.first()?.clone(), row.pop()?))).collect();
    for (name, title) in [("ProductName", "Product"), ("Manufacturer", "Says it is from"), ("ProductVersion", "Version")] {
        if let Some(value) = properties.get(name) {
            report.fact(title, value);
        }
    }
    report.fact("Installs for", if properties.get("ALLUSERS").is_some_and(|value| value == "1") { "The whole PC" } else { "One person, or as chosen" });

    let place = places(&mut package);
    let mut add = |name: &str, value: String| {
        report.installs.push(Fact { name: name.to_owned(), value: value.chars().filter(|letter| !letter.is_control()).collect() });
    };
    for row in rows(&mut package, "Registry", &["Root", "Key", "Name"]) {
        let [root, key, name] = row.as_slice() else { continue };
        let root = match root.as_str() {
            "0" => "HKCR",
            "1" => "HKCU",
            "2" => "HKLM",
            "3" => "HKU",
            _ => "HKCU or HKLM",
        };
        add("Registry", if name.is_empty() { format!(r"{root}\{key}") } else { format!(r"{root}\{key}  [{name}]") });
    }
    for row in rows(&mut package, "ServiceInstall", &["Name", "DisplayName"]) {
        add("Service", if row.get(1).is_some_and(|name| !name.is_empty()) { format!("{} ({})", row[1], row[0]) } else { row.first().cloned().unwrap_or_default() });
    }
    for row in rows(&mut package, "Shortcut", &["Name", "Directory_"]) {
        add("Shortcut", format!("{}\\{}", place(row.get(1).map_or("", String::as_str)), long(row.first().map_or("", String::as_str))));
    }
    let actions = rows(&mut package, "CustomAction", &["Action", "Type"]);
    if !actions.is_empty() {
        report.fact("Own steps", actions.len().to_string());
        report.gap("Its own steps can do more than is listed here");
    }
}
