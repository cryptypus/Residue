//! What can be typed into a search: `word`, `"two words"`, `field:value`, `*.dll`, and `-` in front for everything else.

/// One part of a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub text: String,
    pub is_not: bool,
}

/// Splits at spaces, but not inside of quotes. Quotes in front of a `-` make it an ordinary one.
pub(crate) fn pieces(search: &str) -> Vec<Piece> {
    let (mut found, mut piece, mut is_quoted) = (Vec::new(), Piece { text: String::new(), is_not: false }, false);
    let mut is_start = true;
    for letter in search.chars() {
        match letter {
            '"' => (is_quoted, is_start) = (!is_quoted, false),
            letter if letter.is_whitespace() && !is_quoted => {
                found.push(std::mem::replace(&mut piece, Piece { text: String::new(), is_not: false }));
                is_start = true;
            }
            '-' if is_start => (piece.is_not, is_start) = (true, false),
            letter => {
                piece.text.push(letter);
                is_start = false;
            }
        }
    }
    found.push(piece);
    found.retain(|piece| !piece.text.is_empty());
    found
}

/// Back into something that `pieces` reads the same way.
pub(crate) fn typed(piece: &Piece) -> String {
    let needs_quotes = piece.text.contains(char::is_whitespace) || piece.text.starts_with('-');
    let quote = if needs_quotes { "\"" } else { "" };
    format!("{}{quote}{}{quote}", if piece.is_not { "-" } else { "" }, piece.text)
}

pub(crate) fn contains(text: &str, wanted: &str) -> bool {
    let (text_bytes, wanted_bytes) = (text.as_bytes(), wanted.as_bytes());
    if !text.is_ascii() || !wanted.is_ascii() {
        return text.to_lowercase().contains(wanted);
    }
    let Some(first) = wanted_bytes.first() else { return true };
    text_bytes.windows(wanted_bytes.len()).any(|part| part[0].to_ascii_lowercase() == *first && part.eq_ignore_ascii_case(wanted_bytes))
}

/// A text to look for. Without `*` and `?` it can be anywhere. With them, it stands for the whole text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pattern {
    wanted: String,
    /// Its letters, if there are wildcards in it.
    letters: Option<Vec<char>>,
}

impl Pattern {
    pub fn new(wanted: &str) -> Self {
        let wanted = wanted.to_lowercase();
        // "?" is common in addresses, so it only counts next to a star.
        let letters = wanted.contains('*').then(|| wanted.chars().collect());
        Self { wanted, letters }
    }

    pub fn is_wild(&self) -> bool {
        self.letters.is_some()
    }

    pub fn wanted(&self) -> &str {
        &self.wanted
    }

    pub fn fits(&self, text: &str) -> bool {
        let Some(letters) = &self.letters else { return contains(text, &self.wanted) };
        let mut now = text.chars().flat_map(char::to_lowercase);
        // Only the last star can still give way, so this never takes longer than both lengths multiplied.
        let (mut at, mut star) = (0, None);
        loop {
            let before = now.clone();
            let letter = now.next();
            match (letters.get(at), letter) {
                (Some('*'), _) => {
                    star = Some((at + 1, before.clone()));
                    at += 1;
                    now = before;
                }
                (None, None) => return true,
                (Some('?'), Some(_)) => at += 1,
                (Some(wanted), Some(letter)) if *wanted == letter => at += 1,
                _ => {
                    let Some((after, from)) = &mut star else { return false };
                    if from.next().is_none() {
                        return false;
                    }
                    at = *after;
                    now = from.clone();
                }
            }
        }
    }
}

/// Some actions are called by another form of the word, and "read" is also a part of "thread".
fn is_verb(word: &str, action: &str) -> Option<bool> {
    Some(match word {
        "write" => action.starts_with("wrote") || action == "setValue",
        "read" => action.starts_with("read"),
        "run" => action == "startedProcess",
        "lookup" => action == "lookedUp",
        "inject" => ["wroteMemory", "changedMemory", "startedThreadThere", "queuedCallThere"].contains(&action),
        _ => return None,
    })
}

/// One of the choices of a field, against something typed. Processes are called "app.exe 77", and the number can be left out.
pub(crate) fn choice_fits(field: &str, choice: &str, pattern: &Pattern) -> bool {
    if field.eq_ignore_ascii_case("action")
        && let Some(is_it) = is_verb(pattern.wanted(), choice)
    {
        return is_it;
    }
    pattern.fits(choice) || pattern.is_wild() && field.eq_ignore_ascii_case("process") && choice.rsplit_once(' ').is_some_and(|(name, _)| pattern.fits(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_stand_for_anything() {
        for (pattern, text, is_right) in [
            ("*.dll", r"C:\a\B.DLL", true), ("*.dll", r"C:\a\b.dll.txt", false), ("setup*.exe", "Setup-2.exe", true), ("a*b*c", "a--b-b--c", true), ("a*b*c", "a--c--b", false), ("*", "", true), ("*a?c", "xxabc", true), ("*a?c", "ac", false),
            ("dll", "my.DLL.txt", true), ("a?b", "a?b", true), ("a?b", "axb", false), ("ä*", "Ärger", true), ("**x**", "axb", true), ("*?", "", false),
        ] {
            assert_eq!(Pattern::new(pattern).fits(text), is_right, "{pattern} {text}");
        }
        // Hostile ones do not take forever.
        assert!(!Pattern::new(&"*a".repeat(200)).fits(&"a".repeat(199)));
    }

    #[test]
    fn searches_are_taken_apart_and_put_together() {
        let search = r#"one "two three" -not -path:"C:\Program Files" "-s" - process:a"#;
        let found = pieces(search);
        let short: Vec<(&str, bool)> = found.iter().map(|piece| (piece.text.as_str(), piece.is_not)).collect();
        assert_eq!(short, [("one", false), ("two three", false), ("not", true), (r"path:C:\Program Files", true), ("-s", false), ("process:a", false)]);
        assert_eq!(pieces(&found.iter().map(typed).collect::<Vec<_>>().join(" ")), found);
    }

    #[test]
    fn verbs_mean_several_actions() {
        let fits = |choice, typed| choice_fits("action", choice, &Pattern::new(typed));
        assert!(fits("wroteFile", "write") && fits("setValue", "write") && fits("wroteFile", "wrote") && fits("startedProcess", "start") && fits("startedProcess", "run"));
        assert!(!fits("startedThread", "read") && !fits("openedFile", "write"));
        assert!(choice_fits("process", "setup.exe 10", &Pattern::new("s*.exe")) && !choice_fits("action", "a 10", &Pattern::new("a*a")));
    }
}
