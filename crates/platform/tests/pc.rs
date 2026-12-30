//! Looks at this PC without changing anything.

use residue_platform::{files, icon, processes, signature::{self, Signature}};

#[test]
fn finds_itself_and_its_family() {
    let all = processes::all().unwrap();
    let me = all.iter().find(|process| process.id == std::process::id()).unwrap();
    assert_eq!(me.path.as_deref(), std::env::current_exe().unwrap().to_str());
    assert!(processes::family(&[me.parent], &all).contains(&me.id));
    assert!(!processes::family(&[me.id], &all).contains(&me.parent));
}

#[test]
fn knows_the_names_of_drives_and_the_person() {
    assert!(processes::drives().iter().any(|(device, drive)| drive == "C:" && device.starts_with(r"\Device\")));
    assert!(processes::person().unwrap().starts_with("S-1-5-"));
}

#[test]
fn a_machine_is_looked_at_once_and_with_all_of_its_person() {
    let roots = files::roots_of_a_machine();
    let within = |inner: &str, outer: &str| format!(r"{}\", inner.trim_end_matches('\\').to_lowercase()).starts_with(&format!(r"{}\", outer.trim_end_matches('\\').to_lowercase()));
    let home = std::env::var("USERPROFILE").unwrap();
    assert!(roots.iter().any(|root| root.path == home && root.depth == usize::MAX));
    for (at, root) in roots.iter().enumerate() {
        assert!(!roots.iter().enumerate().any(|(other, outer)| other != at && outer.depth == usize::MAX && within(&root.path, &outer.path)), "{} twice", root.path);
    }
}

#[test]
fn signatures_and_icons_of_windows() {
    for file in [r"C:\Windows\explorer.exe", r"C:\Windows\System32\notepad.exe"] {
        assert!(matches!(signature::check(file), Signature::Valid(name) if name.contains("Microsoft")), "{file}");
    }
    assert_eq!(signature::check(std::env::current_exe().unwrap().to_str().unwrap()), Signature::Unsigned);
    assert_eq!(signature::check(r"C:\no such file.exe"), Signature::Unknown);
    assert!(icon::of_program(r"C:\Windows\explorer.exe", 32).is_some_and(|icon| icon.rgba.len() == 32 * 32 * 4));
}
