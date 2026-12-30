//! Which apps the probe stays out of. They are watched with the events of Windows only, and nothing tries to get around that.

use std::{collections::BTreeSet, env, fs, path::Path, sync::OnceLock};

use residue_core::{guard::TEST_NAME, path};
use residue_platform::{probe::Refusal, registry};

/// Files and folders that anti-cheat software puts next to a game. A game with one of these could take the probe for a cheat.
const GUARDS_OF_GAMES: [&str; 20] = [
    "easyanticheat", "battleye", "beclient", "beservice", "vgk.sys", "vgc.exe", "riot vanguard", "xigncode", "x3.xem", "gameguard", "npggnt", "pnkbstr", "punkbuster", "faceit", "anticheatexpert", "anticheat", "ace-base", "equ8", "mhyprot", "nprotect",
];
/// An app that ended like this may not get along with the probe.
const CRASHES: [u32; 10] = [0xc000_0005, 0xc000_0409, 0xc000_001d, 0xc000_0096, 0xc000_0374, 0xc000_00fd, 0xc000_0135, 0xc000_0139, 0xc000_0142, 0x8000_0003];
const REMEMBERED: &str = "outside.json";

pub fn is_crash(code: u32) -> bool {
    CRASHES.contains(&code)
}

pub fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::IsProtected => "Protected by Windows",
        Refusal::IsClosed => "It lets no foreign code in",
        Refusal::IsContained => "It runs in a sandbox of its own",
        Refusal::NeedsRights => "It has administrator rights",
        Refusal::HasEnded => "It has ended",
        Refusal::NoProbe => "No probe for this kind of program",
        Refusal::IsWatched => "It is already being watched",
        Refusal::IsOld => "Restart the app first. It still holds a part of another version of Residue",
        Refusal::Failed => "The probe could not be loaded",
    }
}

/// Why nothing can be seen at all, as one sentence. Administrator rights only help where Windows' own events would do.
pub fn refused(why: &str) -> String {
    if [Refusal::IsWatched, Refusal::IsOld].map(reason).contains(&why) { why.to_owned() } else { format!("Needs administrator rights: {why}") }
}

/// Folders of services that Windows protects because they guard the PC, and of antivirus drivers.
fn guards_of_the_pc() -> &'static BTreeSet<String> {
    static FOUND: OnceLock<BTreeSet<String>> = OnceLock::new();
    FOUND.get_or_init(|| {
        const SERVICES: &str = r"HKLM\SYSTEM\CurrentControlSet\Services";
        let Ok(Some((_, names))) = registry::look(SERVICES) else { return BTreeSet::new() };
        let windows = env::var("SystemRoot").unwrap_or_default();
        names.into_iter().map(|name| format!(r"{SERVICES}\{name}")).filter(|key| {
            registry::number(key, "LaunchProtected").is_some_and(|level| level > 0) || registry::text(key, "Group").is_some_and(|group| group.eq_ignore_ascii_case("FSFilter Anti-Virus"))
        }).filter_map(|key| {
            let command = registry::text(&key, "ImagePath")?;
            let file = command.trim_start_matches(r"\??\").trim_start_matches('"').split('"').next()?.to_owned();
            let end = file.to_lowercase().find(".exe").or_else(|| file.to_lowercase().find(".sys"))?;
            path::parent(file.get(..end + 4)?).filter(|folder| folder.len() > 3 && !path::is_within(folder, &windows)).map(str::to_lowercase)
        }).collect()
    })
}

/// Looks at the folder of the app and the two above it, where games keep these.
fn has_guard_of_games(file: &str) -> bool {
    const MOST: usize = 2000;
    let own = Path::new(file);
    let is_guard = |name: &str| GUARDS_OF_GAMES.iter().any(|guard| name.to_lowercase().contains(guard));
    own.file_name().is_some_and(|name| is_guard(&name.to_string_lossy()))
        || own.ancestors().skip(1).take(3).filter(|folder| folder.components().count() > 3).any(|folder| fs::read_dir(folder).into_iter().flatten().take(MOST).flatten().any(|entry| is_guard(&entry.file_name().to_string_lossy())))
}

/// None if the probe may go in, and otherwise why not.
pub fn why_not(file: &str, data: &Path, only_tests: bool) -> Option<String> {
    let name = path::name(file);
    if only_tests && !name.starts_with(TEST_NAME) {
        return Some("Test build: only RSTest_ programs".into());
    }
    if env::current_exe().is_ok_and(|own| path::same(&own.to_string_lossy(), file)) {
        return Some("Residue itself".into());
    }
    if guards_of_the_pc().iter().any(|folder| path::is_within(file, folder)) {
        return Some("It protects this PC".into());
    }
    if has_guard_of_games(file) {
        return Some("It comes with anti-cheat software".into());
    }
    if remembered(data).contains(&file.to_lowercase()) {
        return Some(CRASHED.into());
    }
    None
}

pub const CRASHED: &str = "It crashed with the probe";

fn remembered(data: &Path) -> BTreeSet<String> {
    crate::store::read_json(&data.join(REMEMBERED)).unwrap_or_default()
}

/// From now on this app is only watched from the outside.
pub fn remember(data: &Path, file: &str) {
    let mut all = remembered(data);
    if all.insert(file.to_lowercase()) {
        let _ = fs::create_dir_all(data).and_then(|()| crate::store::write_json(&data.join(REMEMBERED), &all));
    }
}

/// The probe may try again.
pub fn forget(data: &Path, file: &str) -> std::io::Result<()> {
    let mut all = remembered(data);
    if all.remove(&file.to_lowercase()) { crate::store::write_json(&data.join(REMEMBERED), &all) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_out_where_it_should() {
        let root = env::temp_dir().join(format!("RSTest_Fitness_{}", std::process::id()));
        let (game, data) = (root.join("RSTest_Game").join("bin"), root.join("data"));
        fs::create_dir_all(&game).unwrap();
        let file = game.join("RSTest_game.exe").to_string_lossy().into_owned();
        assert_eq!(why_not(&file, &data, true), None);
        assert!(why_not(r"C:\Program Files\App\app.exe", &data, true).unwrap().contains("Test build"));
        remember(&data, &file);
        assert_eq!(why_not(&file.to_uppercase().replace("RSTEST_GAME.EXE", "RSTest_game.exe"), &data, true).as_deref(), Some(CRASHED));
        forget(&data, &file).unwrap();
        assert_eq!(why_not(&file, &data, true), None);
        fs::create_dir_all(root.join("RSTest_Game").join("EasyAntiCheat")).unwrap();
        assert!(why_not(&file, &data, true).unwrap().contains("anti-cheat"));
        fs::remove_dir_all(root).unwrap();
        // Defender is on every PC, and its folder is not the one of Windows.
        println!("{:?}", guards_of_the_pc());
    }
}
