//! Takes secrets out of text before it is kept anywhere.

const HIDDEN: &str = "•••";
const SECRETS: [&str; 16] = ["password", "passwd", "passphrase", "pwd", "pass", "secret", "token", "apikey", "api-key", "api_key", "auth", "authorization", "credential", "privatekey", "private-key", "sas"];

/// The words of a name: `--db-password` has "db" and "password".
fn is_secret(name: &str) -> bool {
    let name = name.trim_matches(['-', '/', '"', '\'']).to_lowercase();
    SECRETS.iter().any(|secret| name == *secret || name.ends_with(secret) && (secret.len() > 4 || name[..name.len() - secret.len()].ends_with(['-', '_', '.'])))
}

/// Long, and too mixed to be a word or a path: most likely a key.
fn looks_like_a_key(word: &str) -> bool {
    let is_plain = word.chars().all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-' | '+' | '/' | '='));
    let has = |test: fn(&char) -> bool| word.chars().filter(test).count();
    word.len() >= 32 && is_plain && has(char::is_ascii_digit) >= 4 && has(|letter| letter.is_ascii_uppercase()) >= 4 && has(|letter| letter.is_ascii_lowercase()) >= 4
}

/// Pieces of a command line with their spaces. Quotes keep a piece together.
fn pieces(line: &str) -> Vec<&str> {
    let (mut found, mut from, mut is_quoted) = (Vec::new(), 0, false);
    for (at, letter) in line.char_indices() {
        if letter == '"' {
            is_quoted = !is_quoted;
        } else if letter == ' ' && !is_quoted {
            found.push(&line[from..at]);
            from = at + 1;
        }
    }
    found.push(&line[from..]);
    found
}

pub fn line(line: &str) -> String {
    let mut is_next = false;
    let shown: Vec<String> = pieces(line).into_iter().map(|piece| {
        let was_next = std::mem::take(&mut is_next);
        if piece.is_empty() {
            is_next = was_next;
            return String::new();
        }
        if was_next && !piece.starts_with("--") {
            return HIDDEN.to_owned();
        }
        if piece.contains("://") {
            return address(piece);
        }
        if let Some((name, value)) = piece.split_once(['=', ':']).filter(|(name, value)| is_secret(name) && !value.is_empty()) {
            return format!("{name}{}{HIDDEN}", &piece[name.len()..piece.len() - value.len()]);
        }
        if piece.starts_with(['-', '/']) && is_secret(piece) {
            is_next = true;
        }
        match piece.split_once('=') {
            Some((name, value)) if looks_like_a_key(value.trim_matches('"')) => format!("{name}={HIDDEN}"),
            _ if looks_like_a_key(piece.trim_matches('"')) => HIDDEN.to_owned(),
            _ => piece.to_owned(),
        }
    }).collect();
    shown.join(" ")
}

/// A line of a request or an answer. What signs somebody in is hidden.
pub fn header(line: &str) -> String {
    const SECRET: [&str; 9] = ["authorization", "cookie", "token", "secret", "password", "session", "api-key", "apikey", "auth-key"];
    match line.split_once(':') {
        Some((name, value)) if !value.trim().is_empty() && SECRET.iter().any(|word| name.to_ascii_lowercase().contains(word)) => format!("{name}: {HIDDEN}"),
        Some((name, value)) if value.contains("://") => format!("{name}: {}", address(value.trim())),
        _ => line.to_owned(),
    }
}

/// Without a name and password in front of the host, and without what follows a question mark.
pub fn address(address: &str) -> String {
    let (before, rest) = address.split_once("://").map_or(("", address), |(scheme, rest)| (&address[..scheme.len() + 3], rest));
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    let host = match host.rsplit_once('@') {
        Some((_, host)) => format!("{HIDDEN}@{host}"),
        None => host.to_owned(),
    };
    let path = match path.find(['?', '#']) {
        Some(at) if path.len() > at + 1 => format!("{}{HIDDEN}", &path[..=at]),
        _ => path.to_owned(),
    };
    format!("{before}{host}{path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_secrets_and_nothing_else() {
        for (given, shown) in [
            ("app.exe --password=hunter2 -v", "app.exe --password=••• -v"),
            ("app.exe /pwd:hunter2", "app.exe /pwd:•••"),
            (r#"app.exe --db-password "two words" --name x"#, "app.exe --db-password ••• --name x"),
            ("app.exe --token abc --next", "app.exe --token ••• --next"),
            ("curl https://me:hunter2@host.example/a?key=1", "curl https://•••@host.example/a?•••"),
            ("app.exe ghp_16C7e42F292c6912E7710c838347Ae178B4a", "app.exe •••"),
            ("app.exe KEY=\"16C7e42F292c6912E7710c838347Ae178B4a\"", "app.exe KEY=•••"),
            // Nothing secret about these.
            (r#""C:\Program Files\App\app.exe" --type=renderer --lang=en-US"#, r#""C:\Program Files\App\app.exe" --type=renderer --lang=en-US"#),
            (r"app.exe C:\Users\me\AppData\Local\Temp\setup-7f3a9b21\Bypass.log", r"app.exe C:\Users\me\AppData\Local\Temp\setup-7f3a9b21\Bypass.log"),
            ("app.exe --author=me  --compass", "app.exe --author=me  --compass"),
        ] {
            assert_eq!(line(given), shown);
        }
        assert_eq!(address("https://host.example/a/b"), "https://host.example/a/b");
        assert_eq!(address("host.example:443/a?session=1"), "host.example:443/a?•••");
    }
}
