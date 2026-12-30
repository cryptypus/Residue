//! Presses the buttons that a person in a hurry would press, so that installers get to their end.

use std::collections::HashMap;

use residue_platform::desktop::{Control, Kind};

/// The best first. English, German, French and Spanish.
const GO: [&str; 40] = [
    "i agree", "accept", "agree", "install", "next", "continue", "yes", "ok", "run", "start", "extract", "unzip", "setup", "allow", "finish", "done", "close", "launch", "open", "enable", "retry", "ignore",
    "annehmen", "zustimmen", "installieren", "weiter", "ja", "fertig stellen", "fertigstellen", "schließen", "accepter", "installer", "suivant", "oui", "terminer", "aceptar", "instalar", "siguiente", "finalizar", "sí",
];
/// Only these alone: "close" is good, "closed" says nothing.
const STOP: [&str; 24] = ["cancel", "back", "no", "not", "don't", "decline", "disagree", "abort", "browse", "change", "exit", "quit", "minimize", "maximize", "help", "print", "uninstall", "remove", "abbrechen", "zurück", "nein", "annuler", "non", "cancelar"];
const TERMS: [&str; 8] = ["accept", "agree", "akzeptiere", "zustimmen", "stimme", "accepte", "acepto", "read and"];
/// The same button, as long as nothing else happens.
const MOST: usize = 3;

#[derive(Default)]
pub struct Clicker {
    /// How often something was pressed while its window looked like this.
    pressed: HashMap<(String, Vec<String>), usize>,
}

fn simple(name: &str) -> String {
    name.replace('&', "").trim_matches(|letter: char| !letter.is_alphanumeric()).to_lowercase()
}

/// Whole words only.
fn has(name: &str, wanted: &str) -> bool {
    name.match_indices(wanted).any(|(at, _)| {
        let is_edge = |letter: Option<char>| letter.is_none_or(|letter| !letter.is_alphanumeric());
        is_edge(name[..at].chars().next_back()) && is_edge(name[at + wanted.len()..].chars().next())
    })
}

fn is_refusal(name: &str) -> bool {
    STOP.iter().any(|stop| has(name, stop))
}

impl Clicker {
    /// The place of the control to use next in a window, if there is one.
    pub fn choose(&mut self, controls: &[Control]) -> Option<usize> {
        let names: Vec<String> = controls.iter().map(|control| simple(&control.name)).collect();
        // What it looks like, with what is chosen.
        let look: Vec<String> = controls.iter().zip(&names).map(|(control, name)| format!("{name}{}{}", u8::from(control.is_on), u8::from(control.is_enabled))).collect();
        let usable = |place: &usize| controls[*place].is_enabled && self.pressed.get(&(names[*place].clone(), look.clone())).is_none_or(|count| *count < MOST);
        let terms = (0..controls.len()).filter(usable).find(|place| {
            let (control, name) = (&controls[*place], &names[*place]);
            control.kind != Kind::Button && !control.is_on && TERMS.iter().any(|term| name.contains(term)) && !is_refusal(name)
        });
        let button = || {
            let fitting = (0..controls.len()).filter(usable).filter(|place| controls[*place].kind == Kind::Button && !is_refusal(&names[*place]));
            fitting.filter_map(|place| Some((GO.iter().position(|go| has(&names[place], go))?, place))).min().map(|(_, place)| place)
        };
        let chosen = terms.or_else(button)?;
        *self.pressed.entry((names[chosen].clone(), look)).or_default() += 1;
        Some(chosen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(kind: Kind, name: &str, is_enabled: bool, is_on: bool) -> Control {
        Control { kind, name: name.into(), is_enabled, is_on }
    }

    #[test]
    fn goes_through_an_installer() {
        let mut clicker = Clicker::default();
        let button = |name: &str| control(Kind::Button, name, true, false);
        // The terms come first, and the one that refuses them is left alone.
        let page = |is_on| [control(Kind::Radio, "I accept the agreement", true, is_on), control(Kind::Radio, "I do not accept the agreement", true, !is_on), button("< &Back"), control(Kind::Button, "&Next >", is_on, false), button("Cancel")];
        assert_eq!(clicker.choose(&page(false)), Some(0));
        assert_eq!(clicker.choose(&page(true)), Some(3));
        assert_eq!(clicker.choose(&[button("Browse..."), button("Minimize"), button("&Install"), button("Close")]), Some(2));
        assert_eq!(clicker.choose(&[button("Yes"), button("No")]), Some(0));
        assert_eq!(clicker.choose(&[button("Weiter"), button("Abbrechen")]), Some(0));
        assert_eq!(clicker.choose(&[button("Uninstall"), button("Don't install"), button("Notepad")]), None);
        assert_eq!(clicker.choose(&[]), None);
    }

    #[test]
    fn gives_up_where_nothing_happens() {
        let mut clicker = Clicker::default();
        let page = [control(Kind::Button, "OK", true, false)];
        let pressed = (0..10).filter(|_| clicker.choose(&page).is_some()).count();
        assert_eq!(pressed, MOST);
    }
}
