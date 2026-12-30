//! Everything on the PC that belongs to one app, and why Residue thinks so. Reads only.

use std::{collections::HashSet, fs, io, path::Path};

use rayon::prelude::*;
use residue_analyze::uninstaller::{self, Named};
use residue_core::{
    compare::{Kind, What},
    owner::Owner,
    path,
};
use residue_platform::{files, processes, registry, tasks};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Setup, apps::{Installed, Uninstaller, installed, is_telling, simple, split_command}, recording::Recordings};

const SERVICES: &str = r"HKLM\SYSTEM\CurrentControlSet\Services";
const TASKS: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree";
const FIREWALL: &str = r"HKLM\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
const SOFTWARE: [&str; 3] = [r"HKCU\Software", r"HKLM\SOFTWARE", r"HKLM\SOFTWARE\WOW6432Node"];
const CLASSES: [&str; 2] = [r"HKCU\Software\Classes", r"HKLM\SOFTWARE\Classes"];
const PATHS: [&str; 2] = [r"HKCU\Environment", r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment"];
/// What the right-click menu of Explorer is made for.
const CLICKED: [&str; 6] = ["*", "Directory", r"Directory\Background", "Folder", "Drive", "AllFilesystemObjects"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Certainty {
    /// Seen while it was installed.
    Recorded,
    /// The program or Windows says so.
    Named,
    /// Its uninstaller names it.
    Uninstaller,
    /// Only the name fits.
    ByName,
    /// Another app has something there too.
    Shared,
}

impl Certainty {
    /// Everything else is a hint. A hint is only followed if somebody picks it.
    pub fn is_sure(self) -> bool {
        self <= Self::Named
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub kind: Kind,
    /// "Service", "Starts with Windows", "Shortcut", or nothing special.
    pub role: Option<&'static str>,
    pub path: String,
    pub value: Option<String>,
    /// The part of the value that is meant, if it has several.
    pub entry: Option<String>,
    pub certainty: Certainty,
    pub files: usize,
    pub bytes: u64,
}

struct Finder<'a> {
    setup: &'a Setup,
    /// Its folder in lower case, with `\` at the end.
    folder: Option<String>,
    /// Folders of other apps inside of it, written the same way. A game in the folder of its launcher is not the launcher.
    inner: Vec<String>,
    /// How certain something is that points into this folder.
    sure: Certainty,
    name: String,
    maker: String,
    found: Vec<Location>,
}

fn children(key: &str) -> Vec<String> {
    registry::look(key).ok().flatten().map(|(_, children)| children).unwrap_or_default()
}

fn value_names(key: &str) -> Vec<String> {
    registry::look(key).ok().flatten().map(|(values, _)| values.into_iter().map(|value| value.name).collect()).unwrap_or_default()
}

fn has_key(key: &str) -> bool {
    matches!(registry::look(key), Ok(Some(_)))
}

impl Finder<'_> {
    fn add(&mut self, place: Location) {
        if let Some(known) = self.found.iter_mut().find(|other| path::same(&other.path, &place.path) && other.value == place.value && other.entry == place.entry) {
            known.certainty = known.certainty.min(place.certainty);
            known.role = known.role.or(place.role);
            return;
        }
        self.found.push(place);
    }

    fn put(&mut self, kind: Kind, path: impl Into<String>, certainty: Certainty, role: Option<&'static str>) {
        self.add(Location { kind, role, path: path.into(), value: None, entry: None, certainty, files: 0, bytes: 0 });
    }

    fn put_value(&mut self, key: &str, value: &str, certainty: Certainty, role: Option<&'static str>) {
        self.add(Location { kind: Kind::Value, role, path: key.to_owned(), value: Some(value.to_owned()), entry: None, certainty, files: 0, bytes: 0 });
    }

    /// True if a command or a path begins in the folder of the app.
    fn is_ours(&self, command: &str) -> bool {
        self.folder.as_deref().is_some_and(|folder| {
            let start = registry::fill_in(command.trim_start_matches(['"', ' ']).trim_start_matches(r"\??\")).to_lowercase();
            start.starts_with(folder) && !self.inner.iter().any(|inner| start.starts_with(inner)) || start.trim_end_matches(['"', '\\', ' ']) == folder.trim_end_matches('\\')
        })
    }

    fn fits(&self, other: &str) -> bool {
        is_telling(&self.name) && simple(other) == self.name
    }

    fn is_maker(&self, other: &str) -> bool {
        !self.maker.is_empty() && simple(other) == self.maker
    }

    /// "Google Chrome" is kept in Google\Chrome.
    fn fits_below(&self, other: &str) -> bool {
        self.fits(other) || (is_telling(&self.name) && !simple(other).is_empty() && format!("{}{}", self.maker, simple(other)) == self.name)
    }

    fn folders(&mut self) {
        for root in &self.setup.folders {
            let shelf = root.path.trim_end_matches('\\');
            for place in [shelf.to_owned(), format!(r"{shelf}\Programs")] {
                for (entry, _) in files::look(&place).unwrap_or_default().into_iter().filter(|(entry, is_link)| entry.is_folder && !is_link) {
                    let below = format!("{place}\\{}", entry.name);
                    if self.fits(&entry.name) {
                        self.put(Kind::Folder, below, Certainty::ByName, None);
                    } else if self.is_maker(&entry.name) {
                        for (inner, _) in files::look(&below).unwrap_or_default().into_iter().filter(|(inner, is_link)| inner.is_folder && !is_link) {
                            if self.fits_below(&inner.name) {
                                self.put(Kind::Folder, format!("{below}\\{}", inner.name), Certainty::ByName, None);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Returns true if there is nothing else in this folder.
    fn shortcuts_in(&mut self, folder: &str, depth: usize) -> bool {
        let entries = files::look(folder).unwrap_or_default();
        let (mut links, mut all) = (0, true);
        for (entry, is_link) in &entries {
            let place = format!("{folder}\\{}", entry.name);
            if entry.is_folder {
                let is_ours = depth > 0 && !is_link && self.shortcuts_in(&place, depth - 1);
                if is_ours {
                    self.put(Kind::Folder, place, self.sure, Some("Shortcut"));
                }
                all &= is_ours;
            } else if entry.name.to_lowercase().ends_with(".lnk") {
                let title = &entry.name[..entry.name.len() - 4];
                if residue_analyze::opened_by(Path::new(&place)).is_some_and(|target| self.is_ours(&target)) {
                    self.put(Kind::File, place, self.sure, Some("Shortcut"));
                    links += 1;
                } else {
                    if self.fits(title) {
                        self.put(Kind::File, place, Certainty::ByName, Some("Shortcut"));
                    }
                    all = false;
                }
            } else {
                all &= entry.name.eq_ignore_ascii_case("desktop.ini");
            }
        }
        all && links > 0
    }

    fn shortcuts(&mut self) {
        for root in &self.setup.folders {
            let shelf = root.path.trim_end_matches('\\');
            self.shortcuts_in(shelf, 0);
            self.shortcuts_in(&format!(r"{shelf}\Microsoft\Windows\Start Menu\Programs"), 4);
            self.shortcuts_in(&format!(r"{shelf}\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"), 0);
        }
    }

    fn keys(&mut self) {
        for shelf in SOFTWARE {
            for child in children(shelf) {
                let below = format!("{shelf}\\{child}");
                if self.fits(&child) {
                    self.put(Kind::Key, below, Certainty::ByName, None);
                } else if self.is_maker(&child) {
                    for inner in children(&below) {
                        if self.fits_below(&inner) {
                            self.put(Kind::Key, format!("{below}\\{inner}"), Certainty::ByName, None);
                        }
                    }
                }
            }
            for run in ["Run", "RunOnce"] {
                let key = format!(r"{shelf}\Microsoft\Windows\CurrentVersion\{run}");
                for value in value_names(&key) {
                    if registry::text(&key, &value).is_some_and(|command| self.is_ours(&command)) {
                        self.put_value(&key, &value, self.sure, Some("Starts with Windows"));
                    }
                }
            }
            let programs = format!(r"{shelf}\Microsoft\Windows\CurrentVersion\App Paths");
            for program in children(&programs) {
                let key = format!("{programs}\\{program}");
                if registry::text(&key, "").is_some_and(|command| self.is_ours(&command)) {
                    self.put(Kind::Key, key, self.sure, Some("App path"));
                }
            }
            let registered = format!(r"{shelf}\RegisteredApplications");
            for value in value_names(&registered) {
                if self.fits(&value) {
                    self.put_value(&registered, &value, Certainty::ByName, Some("Default apps"));
                }
            }
        }
    }

    /// File types, links, right-click menus and parts that other programs can load.
    fn classes(&mut self) {
        for root in CLASSES {
            let all = children(root);
            let ours: Vec<&String> = all.par_iter().filter(|name| {
                !name.starts_with('.') && [r"shell\open\command", "DefaultIcon"].iter().any(|below| registry::text(&format!("{root}\\{name}\\{below}"), "").is_some_and(|command| self.is_ours(&command)))
            }).collect();
            let types: HashSet<String> = ours.iter().map(|name| name.to_lowercase()).collect();
            for name in &ours {
                self.put(Kind::Key, format!("{root}\\{name}"), self.sure, Some("File type"));
            }
            for name in children(&format!(r"{root}\Applications")) {
                let key = format!(r"{root}\Applications\{name}");
                if registry::text(&format!(r"{key}\shell\open\command"), "").is_some_and(|command| self.is_ours(&command)) {
                    self.put(Kind::Key, key, self.sure, Some("File type"));
                }
            }
            if !types.is_empty() {
                let endings: Vec<(String, String)> = all.par_iter().filter(|name| name.starts_with('.')).flat_map_iter(|name| {
                    let key = format!(r"{root}\{name}\OpenWithProgids");
                    value_names(&key).into_iter().filter(|value| types.contains(&value.to_lowercase())).map(|value| (key.clone(), value)).collect::<Vec<_>>()
                }).collect();
                for (key, value) in endings {
                    self.put_value(&key, &value, self.sure, Some("File type"));
                }
            }
            let mut parts = HashSet::new();
            for shelf in [format!(r"{root}\CLSID"), format!(r"{root}\WOW6432Node\CLSID")] {
                let ours: Vec<String> = children(&shelf).into_par_iter().filter(|id| {
                    ["InprocServer32", "LocalServer32"].iter().any(|server| registry::text(&format!("{shelf}\\{id}\\{server}"), "").is_some_and(|command| self.is_ours(&command)))
                }).collect();
                for id in ours {
                    self.put(Kind::Key, format!("{shelf}\\{id}"), self.sure, Some("Shell extension"));
                    parts.insert(id.to_lowercase());
                }
            }
            for clicked in CLICKED {
                let shelf = format!(r"{root}\{clicked}\shellex\ContextMenuHandlers");
                for name in children(&shelf) {
                    let key = format!("{shelf}\\{name}");
                    if parts.contains(&name.to_lowercase()) || registry::text(&key, "").is_some_and(|id| parts.contains(&id.to_lowercase())) {
                        self.put(Kind::Key, key, self.sure, Some("Right-click menu"));
                    }
                }
                let shelf = format!(r"{root}\{clicked}\shell");
                for name in children(&shelf) {
                    let key = format!("{shelf}\\{name}");
                    if registry::text(&format!(r"{key}\command"), "").is_some_and(|command| self.is_ours(&command)) {
                        self.put(Kind::Key, key, self.sure, Some("Right-click menu"));
                    }
                }
            }
        }
    }

    /// Services, drivers, tasks and the firewall. Windows keeps drivers in a folder of its own, so their names have to do.
    fn system(&mut self, named: &Named) {
        for service in children(SERVICES) {
            let key = format!("{SERVICES}\\{service}");
            let Some(kind) = registry::number(&key, "Type") else { continue };
            let command = registry::text(&key, "ImagePath").unwrap_or_default();
            let is_driver = kind & 0x0b != 0;
            let is_in_uninstaller = named.services.iter().any(|name| path::same(name, &service)) || is_driver && named.drivers.iter().any(|name| path::same(path::name(&command), name));
            let certainty = if self.is_ours(&command) {
                self.sure
            } else if is_in_uninstaller {
                Certainty::Uninstaller
            } else if is_driver && (self.fits(&service) || registry::text(&key, "DisplayName").is_some_and(|title| self.fits(&title))) {
                Certainty::ByName
            } else {
                continue;
            };
            self.put(Kind::Key, key, certainty, Some(if is_driver { "Driver" } else { "Service" }));
        }
        for task in tasks::all().unwrap_or_default() {
            let certainty = if task.programs().iter().any(|program| self.is_ours(program)) { self.sure } else if self.fits(path::name(&task.path)) { Certainty::ByName } else { continue };
            self.put(Kind::Key, format!("{TASKS}{}", task.path), certainty, Some("Task"));
        }
        for rule in value_names(FIREWALL) {
            let text = registry::text(FIREWALL, &rule).unwrap_or_default();
            if text.split('|').filter_map(|part| part.strip_prefix("App=")).any(|program| self.is_ours(program)) {
                self.put_value(FIREWALL, &rule, self.sure, Some("Firewall rule"));
            }
        }
    }

    fn path_entries(&mut self) {
        for key in PATHS {
            let ours: Vec<String> = entries(key).into_iter().filter(|entry| self.is_ours(entry)).collect();
            for entry in ours {
                self.add(Location { kind: Kind::Value, role: Some("PATH"), path: key.to_owned(), value: Some("Path".into()), entry: Some(entry), certainty: self.sure, files: 0, bytes: 0 });
            }
        }
    }

    /// What the uninstaller names and what is really there.
    fn hints(&mut self, named: &Named) {
        // Text in a program can mean anything. A list of its own is worth more.
        let is_worth = |finder: &Self, place: &str| named.is_list || place.split('\\').any(|part| finder.fits(part));
        for place in &named.paths {
            let place = registry::fill_in(place).trim_end_matches('\\').to_owned();
            if place.get(1..3) == Some(":\\") && !path::is_within(&place, &self.setup.windows) && is_worth(self, &place) {
                match fs::symlink_metadata(files::long(&place)) {
                    Ok(details) if details.is_dir() => self.put(Kind::Folder, place, Certainty::Uninstaller, None),
                    Ok(_) => self.put(Kind::File, place, Certainty::Uninstaller, None),
                    Err(_) => {}
                }
            }
        }
        for key in &named.keys {
            // One level below the root is everybody's.
            if key.split('\\').count() > 2 && is_worth(self, key) && has_key(key) {
                self.put(Kind::Key, key.clone(), Certainty::Uninstaller, None);
            }
        }
        for (key, value) in &named.values {
            if matches!(registry::get(key, value), Ok(Some(_))) {
                self.put_value(key, value, Certainty::Uninstaller, None);
            }
        }
    }

    /// What another installed app has as well is never certain.
    fn share(&mut self, app: &Installed, others: &[Installed]) {
        for place in &mut self.found {
            let is_shared = match place.kind {
                Kind::Folder | Kind::File => {
                    place.path.to_lowercase().contains(r"\common files\")
                        || others.iter().filter_map(|other| other.folder.as_deref()).any(|folder| path::is_within(folder, &place.path) || path::is_within(&place.path, folder) && !app.folder.as_deref().is_some_and(|own| path::is_within(own, folder)))
                }
                Kind::Key => others.iter().any(|other| path::is_within(&other.id, &place.path)),
                Kind::Value => false,
            };
            if is_shared {
                place.certainty = Certainty::Shared;
            }
        }
    }

    /// Something inside a place that is at least as certain needs no line of its own.
    fn tidy(&mut self) {
        let outer: Vec<(String, Certainty)> = self.found.iter().filter(|place| place.value.is_none()).map(|place| (place.path.clone(), place.certainty)).collect();
        self.found.retain(|place| {
            !outer.iter().any(|(path, certainty)| *certainty <= place.certainty && path::is_within(&place.path, path) && (place.value.is_some() || !path::same(&place.path, path)))
        });
    }
}

/// The folders in a PATH, as they are written there.
pub(crate) fn entries(key: &str) -> Vec<String> {
    registry::raw_text(key, "Path").unwrap_or_default().split(';').map(str::trim).filter(|entry| !entry.is_empty()).map(str::to_owned).collect()
}

/// Windows Installer turns the id of a product around: `{12345678-ABCD-…}` becomes `87654321DCBA…`.
fn package_of(id: &str) -> Option<String> {
    let id = path::name(id).strip_prefix('{')?.strip_suffix('}')?;
    let parts: Vec<&str> = id.split('-').collect();
    if parts.iter().map(|part| part.len()).ne([8, 4, 4, 4, 12]) || !id.is_ascii() {
        return None;
    }
    let turned: String = parts[..3].iter().flat_map(|part| part.chars().rev()).collect();
    let pairs = parts[3..].concat();
    let swapped: String = pairs.as_bytes().chunks(2).flat_map(|pair| [char::from(pair[1]), char::from(pair[0])]).collect();
    [Some("S-1-5-18".to_owned()), processes::person()].into_iter().flatten().find_map(|person| {
        registry::text(&format!(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\{person}\Products\{turned}{swapped}\InstallProperties"), "LocalPackage")
    })
}

fn read_uninstaller(app: &Installed) -> Option<Named> {
    let file = match app.uninstaller {
        Uninstaller::Own => split_command(&registry::text(&app.id, "UninstallString")?)?.0,
        Uninstaller::Windows => package_of(&app.id)?,
        Uninstaller::Missing | Uninstaller::Store => return None,
    };
    uninstaller::look(Path::new(&file))
}

pub fn locations(setup: &Setup, app: &Installed) -> io::Result<Vec<Location>> {
    let others: Vec<Installed> = installed(setup).into_iter().filter(|other| other.id != app.id).collect();
    let inner = others.iter().filter_map(|other| other.folder.as_deref()).filter(|folder| app.folder.as_deref().is_some_and(|own| path::is_within(folder, own) && !path::same(folder, own)));
    let mut finder = Finder {
        setup, inner: inner.map(|folder| format!("{}\\", folder.to_lowercase())).collect(), folder: app.folder.as_deref().map(|folder| format!("{}\\", folder.to_lowercase())), sure: if app.is_folder_sure { Certainty::Named } else { Certainty::ByName },
        name: simple(&app.name), maker: app.maker.as_deref().map(simple).unwrap_or_default(), found: vec![],
    };
    if let Some(folder) = app.folder.as_deref().filter(|folder| files::exists(folder)) {
        let sure = finder.sure;
        finder.put(Kind::Folder, folder, sure, None);
    }
    finder.put(Kind::Key, app.id.clone(), Certainty::Named, None);

    // A recording that saw this app being installed knows best.
    let recordings = Recordings::new(setup);
    for recording in recordings.list()?.into_iter().filter(|recording| !recording.is_by_hand && recording.sandbox.is_none()) {
        let Ok(changes) = recordings.changes(&recording.id) else { continue };
        if changes.iter().any(|item| item.owner == Owner::Program && path::same(&item.change.path, &app.id)) {
            for item in changes.into_iter().filter(|item| item.owner == Owner::Program && item.change.what == What::Added && item.entry.is_none()) {
                finder.add(Location { kind: item.change.kind, role: None, path: item.change.path, value: item.change.value, entry: None, certainty: Certainty::Recorded, files: 0, bytes: 0 });
            }
        }
    }

    let named = read_uninstaller(app).unwrap_or_default();
    finder.folders();
    finder.shortcuts();
    finder.keys();
    finder.classes();
    finder.system(&named);
    finder.path_entries();
    finder.hints(&named);
    finder.share(app, &others);
    finder.tidy();
    let mut found = finder.found;
    found.par_iter_mut().for_each(|place| match place.kind {
        Kind::Folder => (place.files, place.bytes) = measure(&place.path, 0),
        Kind::File => place.bytes = fs::metadata(files::long(&place.path)).map_or(0, |details| details.len()),
        Kind::Key | Kind::Value => {}
    });
    found.sort_by(|a, b| a.certainty.cmp(&b.certainty).then_with(|| b.bytes.cmp(&a.bytes)).then_with(|| a.path.cmp(&b.path)));
    Ok(found)
}

fn measure(folder: &str, depth: usize) -> (usize, u64) {
    if depth > 60 {
        return (0, 0);
    }
    files::look(folder).unwrap_or_default().into_iter().filter(|(_, is_link)| !is_link).fold((0, 0), |(files, bytes), (entry, _)| {
        let (more, larger) = if entry.is_folder { measure(&format!("{folder}\\{}", entry.name), depth + 1) } else { (1, entry.size) };
        (files + more, bytes + larger)
    })
}
