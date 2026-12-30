//! Scripts, read as text. What they do is written in them, unless they hide it.

use regex::RegexBuilder;

use crate::{Ability, Report};

const ABILITIES: [(&str, &str); 13] = [
    ("Do something when opened", r"\b(?:auto_?open|auto_?close|auto_?exec|document_open|document_close|document_new|workbook_open|workbook_activate|workbook_beforeclose)\b"),
    ("Use functions of Windows", r"\bdeclare\s+(?:ptrsafe\s+)?(?:function|sub)\s+\w+|\bdllimport\b|ctypes\.\w+|getdelegateforfunctionpointer|virtualalloc"),
    ("Download from the internet", r"invoke-webrequest|\biwr\b|\birm\b|invoke-restmethod|downloadfile|downloadstring|start-bitstransfer|\bcurl\b|\bwget\b|bitsadmin|certutil[^\n]{0,40}-urlcache|xmlhttp|urllib|requests\.(?:get|post)"),
    ("Run text as code", r"invoke-expression|\biex\b|\beval\(|\bexec\(|executeglobal|scriptblock\]::create"),
    ("Start other programs", r"start-process|\bstart\s|wscript\.shell|shell\.application|subprocess\.|os\.system|createobject\(.wscript|\bshell\s*\(?\s*[\x22\x27]|\bshell\s+\w+\s*,|child_process|win32_process"),
    ("Change the registry", r"\breg(?:\.exe)?\s+(?:add|delete|import)|set-itemproperty|new-itemproperty|remove-itemproperty|regwrite|regdelete|windows registry editor"),
    ("Start with Windows", r"currentversion\\\\?run|schtasks|register-scheduledtask|start menu\\\\?programs\\\\?startup"),
    ("Install or change services", r"new-service|set-service|\bsc(?:\.exe)?\s+(?:create|config|delete|stop)|net\s+stop"),
    ("Delete files", r"remove-item|\bdel\s|\berase\s|\brmdir\b|\brd\s+/s|\brm\s+-|deletefile|shutil\.rmtree|os\.remove"),
    ("Change protection settings", r"set-mppreference|add-mppreference|disableantispyware|set-executionpolicy|netsh\s+(?:adv)?firewall|bcdedit|vssadmin|amsi"),
    ("Ask for administrator rights", r"runas|requireadministrator|-verb\s"),
    ("Hide its window", r"-windowstyle\s+hidden|-w\s+hidden|\bvbhide\b"),
    ("Hide what it does", r"-enc(?:odedcommand)?\s|frombase64string|\bchr\(\d+\)\s*&|\[char\]\s*\d+|atob\("),
];

pub fn look(bytes: &[u8], extension: &str, report: &mut Report) {
    let text = text(bytes);
    report.fact("Lines", text.lines().count().to_string());
    able(&text, report);
    if matches!(extension, "vbe" | "jse") {
        report.gap("It is encoded, so its text is hidden");
    }
    if text.lines().any(|line| line.len() > 2000) {
        report.fact("Very long lines", "Often a sign of hidden code");
    }
}

/// What the words of a script can do. The same thing is only said once.
pub fn able(text: &str, report: &mut Report) {
    for (title, pattern) in ABILITIES {
        let pattern = RegexBuilder::new(pattern).case_insensitive(true).build().expect("the patterns are constants and tested");
        let mut because: Vec<String> = Vec::new();
        for hit in pattern.find_iter(text) {
            let word = hit.as_str().trim().to_lowercase();
            if !because.contains(&word) {
                because.push(word);
            }
        }
        if because.is_empty() {
            continue;
        }
        because.truncate(50);
        match report.abilities.iter_mut().find(|ability| ability.title == title) {
            Some(known) => known.because.extend(because.into_iter().filter(|word| !known.because.contains(word)).collect::<Vec<_>>()),
            None => report.abilities.push(Ability { title: title.to_owned(), because }),
        }
    }
}

pub fn text(bytes: &[u8]) -> String {
    let units = |read: fn([u8; 2]) -> u16| bytes[2..].as_chunks::<2>().0.iter().map(|pair| read([pair[0], pair[1]])).collect::<Vec<_>>();
    match bytes {
        [0xff, 0xfe, ..] => String::from_utf16_lossy(&units(u16::from_le_bytes)),
        [0xfe, 0xff, ..] => String::from_utf16_lossy(&units(u16::from_be_bytes)),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}
