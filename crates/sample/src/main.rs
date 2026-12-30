//! A harmless program for tests. Everything it touches is named RSTest_.
//!
//! Without words it is a pretend installer, if a file next to it with the same name says where to: a folder and a key.
//! `calls <folder>` makes one of every call that is watched, `many <folder> <count>` makes a lot of them and says how long it took. `some` does the same at the pace of an ordinary app.
//! `hand <folder>` lets a task of Windows, a child, a file and a pipe do something for it. `unpack <folder>` puts code, a program and an address into its memory, `busy <folder>` reads, writes and connects to itself. `wizard <folder>` shows the window of an installer. `uninstall <folder> <key>` removes only part of what is there, as real ones do.

use std::{env, fs, io::{Read, Write}, net::{TcpListener, TcpStream}, process::Command, thread, time::Duration};

use residue_platform::registry;

mod calls;
mod wizard;

/// Several of these can run at once.
fn key() -> String {
    let own = r"HKCU\Software\RSTest_Sample";
    if env::args().any(|word| word.contains("RSTest_Watching_")) { format!("{own}_{}", std::process::id()) } else { own.to_owned() }
}

fn main() {
    let words: Vec<String> = env::args().skip(1).collect();
    // Nobody sees what a watched program says.
    if let Some(folder) = words.get(1).filter(|folder| folder.contains("RSTest_")).cloned() {
        std::panic::set_hook(Box::new(move |why| drop(fs::write(format!("{folder}\\RSTest_problem.txt"), format!("{why}\n{}", std::io::Error::last_os_error())))));
    }
    match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["busy", folder] if folder.contains("RSTest_") => busy(folder),
        ["calls", folder] if folder.contains("RSTest_") => calls::one_of_each(folder),
        ["new-calls", folder] if folder.contains("RSTest_") => {
            fs::create_dir_all(folder).unwrap();
            calls::one_of_each(folder);
        }
        ["many", folder, count] if folder.contains("RSTest_") => calls::many(folder, count.parse().unwrap()),
        ["some", folder, count] if folder.contains("RSTest_") => calls::some(folder, count.parse().unwrap()),
        ["hand", folder] if folder.contains("RSTest_") => calls::hand_over(folder),
        ["take", folder] if folder.contains("RSTest_") => calls::take(folder),
        ["unpack", folder] if folder.contains("RSTest_") => calls::unpack(folder),
        ["wizard", folder] if folder.contains("RSTest_") => wizard::run(folder),
        ["wait"] => thread::sleep(Duration::from_secs(20)),
        ["crash"] => calls::crash(),
        ["child", folder, ..] if folder.contains("RSTest_") => fs::write(format!("{folder}\\RSTest_child.txt"), "from the child").unwrap(),
        ["uninstall", folder, key] if folder.contains("RSTest_") && key.contains("RSTest_") => {
            let _ = fs::remove_file(format!("{folder}\\app.txt"));
            for value in registry::look(key).unwrap().map(|(values, _)| values).unwrap_or_default() {
                registry::remove_value(key, &value.name).unwrap();
            }
            registry::remove_empty_key(key).unwrap();
        }
        _ => match env::current_exe().ok().and_then(|file| fs::read_to_string(file.with_extension("txt")).ok()) {
            Some(plan) => install(&plan),
            None if env::current_exe().is_ok_and(|file| file.ends_with("RSTest_Unpacker.exe")) => {
                calls::unpack(&env::current_exe().unwrap().parent().unwrap().to_string_lossy());
                thread::sleep(Duration::from_secs(6));
            }
            None => println!("https://residue.example/sample is only here to be found"),
        },
    }
}

fn install(plan: &str) {
    let (folder, key) = plan.trim().split_once('\n').expect("two lines");
    let (folder, key) = (folder.trim(), key.trim());
    assert!(folder.contains("RSTest_") && key.contains("RSTest_"));
    fs::create_dir_all(format!("{folder}\\bin")).unwrap();
    fs::write(format!("{folder}\\app.txt"), "program").unwrap();
    fs::write(format!("{folder}\\bin\\part.txt"), "library").unwrap();
    registry::put(key, "Path", &registry::text_data(folder)).unwrap();
}

fn busy(folder: &str) {
    // Gives the test time to start watching.
    thread::sleep(Duration::from_secs(3));
    let file = format!("{folder}\\RSTest_notes.txt");
    let moved = format!("{folder}\\RSTest_moved.txt");
    fs::write(&file, vec![b'a'; 5000]).unwrap();
    assert_eq!(fs::read(&file).unwrap().len(), 5000);
    fs::rename(&file, &moved).unwrap();
    fs::remove_file(&moved).unwrap();
    registry::put(&key(), "RSTest_Value", &registry::text_data("x")).unwrap();
    registry::remove_value(&key(), "RSTest_Value").unwrap();
    registry::remove_empty_key(&key()).unwrap();
    // Only with itself. Nothing leaves the PC.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let answer = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut heard = [0; 700];
        stream.read_exact(&mut heard).unwrap();
        stream.write_all(&[1; 300]).unwrap();
    });
    let mut stream = TcpStream::connect(address).unwrap();
    stream.write_all(&[0; 700]).unwrap();
    stream.read_exact(&mut [0; 300]).unwrap();
    answer.join().unwrap();
    Command::new(env::current_exe().unwrap()).args(["child", folder]).status().unwrap();
    thread::sleep(Duration::from_secs(2));
}
