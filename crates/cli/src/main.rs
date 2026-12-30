//! The same as the window, for scripts.

use std::{env, io, process::ExitCode, time::Instant};

use residue_core::owner::Owner;
use residue_engine::{Setup, apps, places, reader::Reader, recording::Recordings, removal::Removals, watching};

const HELP: &str = "residue analyze <file>
residue running
residue apps
residue places <app>

residue start <name>    before installing
residue finish <id>     after installing
residue list
residue show <id> [all]
residue remove <id>     removes the program's leftovers
residue undo <removal>";

fn main() -> ExitCode {
    let words: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let Some(setup) = Setup::for_this_pc() else {
        eprintln!("Windows did not say where its folders are");
        return ExitCode::FAILURE;
    };
    match run(&setup, &words) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            println!("{HELP}");
            ExitCode::from(2)
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(setup: &Setup, words: &[&str]) -> io::Result<bool> {
    let (recordings, removals) = (Recordings::new(setup), Removals::new(setup));
    let started = Instant::now();
    match words {
        ["analyze", file] => {
            let looked = Reader::new()?.report(std::path::Path::new(file), &[], &[])?;
            let Some(report) = looked.report else { return Err(io::Error::other(looked.problems.join("\n"))) };
            println!("{}  {} bytes  {}", report.kind, report.size, report.sha256);
            report.facts.iter().for_each(|fact| println!("  {}: {}", fact.name, fact.value));
            report.abilities.iter().for_each(|ability| println!("  can: {}  ({})", ability.title, ability.because.join(", ")));
            println!("  mentions {} urls, {} addresses, {} keys, {} paths", report.mentions.urls.len(), report.mentions.addresses.len(), report.mentions.keys.len(), report.mentions.paths.len());
            println!("  contains {} files, {} other items", report.contents.len(), report.installs.len());
            report.gaps.iter().for_each(|gap| println!("  not seen: {gap}"));
        }
        ["running"] => watching::running(&setup.windows)?.iter().for_each(|app| println!("{:4}  {}  {}", app.processes, app.name, app.path)),
        ["apps"] => apps::installed(setup).iter().for_each(|app| println!("{}  {}  {}", app.name, app.version.as_deref().unwrap_or("-"), app.folder.as_deref().unwrap_or("-"))),
        ["places", name] => {
            let all = apps::installed(setup);
            let app = all.iter().find(|app| app.name.to_lowercase().contains(&name.to_lowercase())).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            println!("{}", app.name);
            for place in places::locations(setup, app)? {
                println!("  {:11} {:20} {:7} files  {}{}", format!("{:?}", place.certainty), place.role.unwrap_or("-"), place.files, place.path, place.value.map(|value| format!("  [{value}]")).unwrap_or_default() + &place.entry.map(|entry| format!(" {entry}")).unwrap_or_default());
            }
        }
        ["start", name] => {
            let recording = recordings.start(name)?;
            println!("{}  ({:.0} s)", recording.id, started.elapsed().as_secs_f32());
        }
        ["finish", id] => {
            recordings.finish(id, None, None)?;
            let items = recordings.changes(id)?;
            let count = |owner| items.iter().filter(|item| item.owner == owner).count();
            println!("{} from the program, {} unsure, {} background  ({:.0} s)", count(Owner::Program), count(Owner::Unsure), count(Owner::Background), started.elapsed().as_secs_f32());
        }
        ["list"] => {
            for recording in recordings.list()? {
                println!("{}  {:?}  {}", recording.id, recording.stage, recording.name);
            }
        }
        ["show", id, rest @ ..] => {
            for item in recordings.look(id)? {
                if item.found.owner == Owner::Program || rest == ["all"] {
                    let change = &item.found.change;
                    let value = change.value.as_deref().map(|name| format!("  [{name}]")).unwrap_or_default();
                    println!("{:10} {:7} {:4}  {}{value}", format!("{:?}", item.found.owner), format!("{:?}", change.what), if item.is_still_there { "here" } else { "gone" }, change.path);
                }
            }
        }
        ["remove", id] => {
            let chosen: Vec<usize> = recordings.look(id)?.iter().filter(|item| item.found.owner == Owner::Program && item.is_still_there && item.refused.is_none()).map(|item| item.index).collect();
            let removal = removals.remove(id, &chosen)?;
            println!("{}  {} removed", removal.id, removal.items.len());
            removal.problems.iter().for_each(|problem| println!("  {}: {}", problem.path, problem.why));
        }
        ["undo", id] => {
            let removal = removals.restore(id)?;
            println!("{} put back", removal.items.len() - removal.problems.len());
            removal.problems.iter().for_each(|problem| println!("  {}: {}", problem.path, problem.why));
        }
        _ => return Ok(false),
    }
    Ok(true)
}
