//! Installed apps, and the two ways to get rid of one.

use std::{collections::HashSet, env, io};

use residue_core::{
    compare::{Change, What},
    owner::Owner,
    path,
};
use residue_platform::{files, registry, system};
#[cfg(not(target_os = "macos"))]
use residue_platform::about;
use serde::Serialize;
use ts_rs::TS;

use crate::{Setup, places::{Certainty, Location, locations}, recording::{Found, Recording, Recordings}};

#[cfg(not(target_os = "macos"))]
const UNINSTALL: [&str; 3] = [
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall",
];
#[cfg(not(target_os = "macos"))]
const PACKAGES: &str = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    /// The registry key that says it is installed.
    pub id: String,
    pub name: String,
    pub maker: Option<String>,
    pub version: Option<String>,
    /// As the program itself says.
    pub bytes: Option<u64>,
    pub folder: Option<String>,
    /// A program whose icon can be shown.
    pub icon: Option<String>,
    pub is_store: bool,
    pub uninstaller: Uninstaller,
    /// False if the folder is only where its icon is.
    #[serde(skip)]
    pub is_folder_sure: bool,
}

/// Who can remove an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Uninstaller {
    /// It brought one along.
    Own,
    /// It has none, or it is gone.
    Missing,
    /// Windows Installer keeps books about it. Nobody else should remove it.
    Windows,
    /// The settings of Windows.
    Store,
}

#[cfg(not(target_os = "macos"))]
fn clean_folder(text: &str) -> Option<String> {
    let folder = text.trim().trim_matches('"').trim_end_matches('\\');
    // A drive or one of the shared folders says nothing about one program.
    (folder.len() > 3 && folder.get(1..3) == Some(":\\")).then(|| folder.to_owned())
}

/// The program at the start of a command line, with or without quotes, and its arguments.
pub fn split_command(command: &str) -> Option<(String, String)> {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        let (program, arguments) = rest.split_once('"')?;
        return Some((program.to_owned(), arguments.trim().to_owned()));
    }
    // Without quotes, a name with spaces is only certain once the file is found.
    let ends = command.match_indices(' ').map(|(at, _)| at).chain([command.len()]);
    let mut first = None;
    for end in ends {
        let program = &command[..end];
        first.get_or_insert(end);
        if program.to_lowercase().ends_with(".exe") {
            return Some((program.to_owned(), command[end..].trim().to_owned()));
        }
    }
    let end = first?;
    Some((command[..end].to_owned(), command[end..].trim().to_owned()))
}

pub fn installed(setup: &Setup) -> Vec<Installed> {
    #[cfg(target_os = "macos")]
    {
        let _ = setup;
        return installed_macos();
    }
    #[cfg(not(target_os = "macos"))]
    installed_windows(setup)
}

#[cfg(target_os = "macos")]
fn installed_macos() -> Vec<Installed> {
    let mut dirs = vec![std::path::PathBuf::from("/Applications"), std::path::PathBuf::from("/System/Applications")];
    if let Some(home) = env::var_os("HOME") {
        dirs.push(std::path::PathBuf::from(home).join("Applications"));
    }
    let mut found = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("app") || !path.is_dir() {
                continue;
            }
            let plist = path.join("Contents/Info.plist");
            let info = plist.is_file().then(|| {
                std::process::Command::new("/usr/bin/plutil")
                    .args(["-convert", "json", "-o", "-"])
                    .arg(&plist)
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
            }).flatten();
            let get = |key: &str| info.as_ref().and_then(|v| v.get(key)).and_then(|v| v.as_str()).map(str::to_owned);
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
            let name = get("CFBundleDisplayName").or_else(|| get("CFBundleName")).unwrap_or(stem);
            if name.is_empty() {
                continue;
            }
            let version = get("CFBundleShortVersionString").or_else(|| get("CFBundleVersion"));
            let maker = get("CFBundleIdentifier");
            let executable = get("CFBundleExecutable").map(|exe| path.join("Contents/MacOS").join(exe)).filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned());
            let folder = path.to_string_lossy().into_owned();
            found.push(Installed {
                id: maker.clone().unwrap_or_else(|| folder.clone()),
                name,
                maker,
                version,
                bytes: None,
                folder: Some(folder),
                icon: executable,
                is_store: false,
                uninstaller: Uninstaller::Missing,
                is_folder_sure: true,
            });
        }
    }
    let mut seen = HashSet::new();
    found.retain(|app| seen.insert((app.name.to_lowercase(), app.version.clone())));
    found.sort_by_key(|app| app.name.to_lowercase());
    found
}

#[cfg(not(target_os = "macos"))]
fn installed_windows(setup: &Setup) -> Vec<Installed> {
    let mut found = Vec::new();
    for root in UNINSTALL {
        let Ok(Some((_, names))) = registry::look(root) else { continue };
        for name in names {
            let key = format!("{root}\\{name}");
            let text = |value: &str| registry::text(&key, value);
            let Some(title) = text("DisplayName") else { continue };
            // Updates and parts of other programs. Windows does not list them either.
            if registry::number(&key, "SystemComponent") == Some(1) || text("ParentKeyName").is_some() {
                continue;
            }
            let icon = text("DisplayIcon").map(|icon| icon.rsplit_once(',').filter(|(_, number)| number.trim().parse::<i32>().is_ok()).map_or(icon.clone(), |(file, _)| file.to_owned())).map(|icon| icon.trim_matches('"').to_owned());
            let command = text("UninstallString");
            let shelves = setup.shelves();
            let sure = text("InstallLocation").and_then(|folder| clean_folder(&folder)).filter(|folder| !shelves.is_inside(folder)).or_else(|| folder_of(split_command(command.as_deref()?).map(|(program, _)| program).as_deref(), setup));
            let is_folder_sure = sure.is_some();
            let folder = sure.or_else(|| folder_of(icon.as_deref(), setup));
            let icon = icon.or_else(|| program_in(folder.as_deref()?, &title));
            found.push(Installed {
                name: title, maker: text("Publisher"), version: text("DisplayVersion"), bytes: registry::number(&key, "EstimatedSize").map(|size| u64::from(size) * 1024),
                folder, icon, is_store: false, uninstaller: kind_of(command.as_deref()), is_folder_sure, id: key,
            });
        }
    }
    if let Ok(Some((_, names))) = registry::look(PACKAGES) {
        for name in names {
            let key = format!("{PACKAGES}\\{name}");
            let Some(folder) = registry::text(&key, "PackageRootFolder") else { continue };
            if path::is_within(&folder, &setup.windows) {
                continue;
            }
            let Some(title) = registry::text(&key, "DisplayName").and_then(|text| about::resolve(&text)) else { continue };
            // Shared parts have no name of their own that a person would know.
            if title.starts_with("ms-resource") || name.contains(".VCLibs.") || name.contains(".NET.Native.") || name.contains(".UI.Xaml.") || name.contains("WindowsAppRuntime") {
                continue;
            }
            found.push(Installed { name: title, maker: None, version: name.split('_').nth(1).map(str::to_owned), bytes: None, folder: Some(folder), icon: None, is_store: true, uninstaller: Uninstaller::Store, is_folder_sure: true, id: key });
        }
    }
    let mut seen = HashSet::new();
    found.retain(|app| seen.insert((app.name.to_lowercase(), app.version.clone())));
    found.sort_by_key(|app| app.name.to_lowercase());
    found
}

fn is_windows_installer(program: &str) -> bool {
    ["msiexec.exe", "msiexec"].iter().any(|name| path::name(program).eq_ignore_ascii_case(name))
}

#[cfg(not(target_os = "macos"))]
fn kind_of(command: Option<&str>) -> Uninstaller {
    match command.and_then(split_command) {
        Some((program, _)) if is_windows_installer(&program) => Uninstaller::Windows,
        // A name alone, such as rundll32, is looked for by Windows.
        Some((program, _)) if !program.contains('\\') || files::exists(&program) => Uninstaller::Own,
        _ => Uninstaller::Missing,
    }
}

/// The folder of a program, unless many programs share it.
#[cfg(not(target_os = "macos"))]
fn folder_of(program: Option<&str>, setup: &Setup) -> Option<String> {
    let folder = clean_folder(path::parent(program?)?)?;
    let is_shared = path::is_within(&folder, &setup.windows) || setup.shelves().is_inside(&folder) || folder.to_lowercase().contains(r"\package cache\") || folder.to_lowercase().contains(r"\installshield installation information");
    (!is_shared && files::exists(&folder)).then_some(folder)
}

/// Some apps register no icon. A program in their folder with the same name has it.
#[cfg(not(target_os = "macos"))]
fn program_in(folder: &str, title: &str) -> Option<String> {
    let name = simple(title);
    let entries = files::look(folder).ok()?;
    let (entry, _) = entries.iter().find(|(entry, _)| !entry.is_folder && entry.name.to_lowercase().strip_suffix(".exe").is_some_and(|program| !name.is_empty() && simple(program) == name))?;
    Some(format!("{folder}\\{}", entry.name))
}

/// "Fern Notes 4.2 (64-bit)" and "fern-notes" are the same name.
pub(crate) fn simple(name: &str) -> String {
    let name = name.split(['(', '[']).next().unwrap_or(name).to_lowercase();
    name.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty() && !word.starts_with(|letter: char| letter.is_ascii_digit()) && !["x64", "x86", "bit", "version", "for", "windows", "inc", "ltd", "llc", "gmbh", "corporation"].contains(word)).collect()
}

/// Names that would fit half of the PC.
pub(crate) fn is_telling(name: &str) -> bool {
    name.chars().count() >= 4 && !["microsoft", "windows", "setup", "update", "driver", "drivers", "software", "system", "tools", "common", "google", "intel", "nvidia", "adobe"].contains(&name)
}

/// Decides what would be started, and starts nothing. A test build says no to everything that is not a pretend app.
pub fn uninstaller(command: &str, only_tests: bool) -> io::Result<(String, String)> {
    let (program, mut arguments) = split_command(command).ok_or_else(|| io::Error::other("Its uninstaller is not valid"))?;
    if only_tests && !program.split('\\').any(|part| part.starts_with(residue_core::guard::TEST_NAME)) {
        return Err(io::Error::other("Test build: only RSTest_ apps can be uninstalled"));
    }
    if is_windows_installer(&program) {
        // Some packages register "change" where "uninstall" belongs.
        arguments = arguments.replacen("/I", "/X", 1).replacen("/i", "/x", 1);
    }
    Ok((program, arguments))
}

fn find(setup: &Setup, id: &str) -> io::Result<Installed> {
    // Only what is in the list right now can be uninstalled. Nothing from outside is ever run or removed.
    installed(setup).into_iter().find(|app| app.id == id).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "It is not installed any more"))
}

fn as_found(places: Vec<Location>) -> Vec<Found> {
    places.into_iter().map(|place| Found {
        change: Change { kind: place.kind, what: What::Added, path: place.path, value: place.value, contents: place.files, bytes: place.bytes },
        owner: if place.certainty.is_sure() { Owner::Program } else { Owner::Unsure },
        before: None,
        role: place.role.map(str::to_owned),
        certainty: Some(place.certainty),
        entry: place.entry,
    }).collect()
}

/// Remembers all places first and then starts the program's own uninstaller. What is still there afterwards was left behind.
pub fn uninstall(setup: &Setup, id: &str) -> io::Result<Recording> {
    let app = find(setup, id)?;
    let command = registry::text(&app.id, "UninstallString").ok_or_else(|| io::Error::other("It has no uninstaller"))?;
    let (program, arguments) = uninstaller(&command, setup.only_tests)?;
    if app.uninstaller == Uninstaller::Missing {
        return Err(io::Error::new(io::ErrorKind::NotFound, "Its uninstaller is missing"));
    }
    let recording = Recordings::new(setup).from_places(&app.name, &as_found(locations(setup, &app)?), false)?;
    system::run(&program, &arguments)?;
    Ok(recording)
}

/// Lists everything of an app, to be removed without its own uninstaller. Nothing is removed here.
pub fn by_hand(setup: &Setup, id: &str) -> io::Result<Recording> {
    let app = find(setup, id)?;
    match app.uninstaller {
        Uninstaller::Windows => return Err(io::Error::other("Only Windows can remove it completely")),
        Uninstaller::Store => return Err(io::Error::other("Only the settings of Windows can remove it")),
        Uninstaller::Own | Uninstaller::Missing => {}
    }
    if app.folder.as_deref().is_some_and(|folder| path::is_within(folder, &setup.windows)) {
        return Err(io::Error::other("Part of Windows"));
    }
    if let (Some(folder), Ok(own)) = (app.folder.as_deref(), env::current_exe())
        && !setup.only_tests && path::is_within(&own.to_string_lossy(), folder)
    {
        return Err(io::Error::other("Residue cannot remove itself"));
    }
    let places = locations(setup, &app)?;
    // Windows defends these, and half of an antivirus is worse than none or all of it.
    let is_guard = |key: &str| registry::number(key, "LaunchProtected").is_some_and(|level| level > 0) || registry::text(key, "Group").is_some_and(|group| group.eq_ignore_ascii_case("FSFilter Anti-Virus"));
    if places.iter().any(|place| matches!(place.role, Some("Service" | "Driver")) && is_guard(&place.path)) {
        return Err(io::Error::other("It protects this PC. Use its own uninstaller"));
    }
    let is_shared = |folder: &str| places.iter().any(|place| place.certainty == Certainty::Shared && path::same(&place.path, folder));
    if app.uninstaller == Uninstaller::Own && app.folder.as_deref().is_some_and(is_shared) {
        return Err(io::Error::other("Other apps are in its folder. Use its own uninstaller"));
    }
    Recordings::new(setup).from_places(&app.name, &as_found(places), true)
}
