//! Basic metadata about a file or app bundle on macOS/Unix.

use std::path::Path;

pub fn description(path: &str) -> Option<String> {
    let p = Path::new(path);
    if !p.exists() {
        return None;
    }
    p.file_name().and_then(|n| n.to_str()).map(|s| s.to_owned())
}

pub fn texts(path: &str, names: &[&str]) -> Vec<Option<String>> {
    let fallback = description(path);
    names
        .iter()
        .map(|name| match *name {
            "FileDescription" | "ProductName" => fallback.clone(),
            _ => None,
        })
        .collect()
}

pub fn resolve(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() { None } else { Some(trimmed.to_owned()) }
}
