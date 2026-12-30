//! 32-bit apps on a 64-bit Windows get other files and keys than the ones they ask for. Here the real ones are named.

use crate::path;

/// Folders of System32 that are the same for both.
const SAME_FOLDERS: [&str; 6] = [r"catroot", r"catroot2", r"driverstore", r"drivers\etc", r"logfiles", r"spool"];

/// `C:\Windows\System32\a.dll` becomes `C:\Windows\SysWOW64\a.dll`.
pub fn file(name: &str, windows: &str) -> Option<String> {
    let rest = name.get(windows.len()..).filter(|_| path::is_within(name, windows))?;
    let below = |folder: &str| path::is_within(rest, folder).then(|| rest[folder.len()..].to_owned());
    if let Some(rest) = below(r"\Sysnative") {
        return Some(format!(r"{windows}\System32{rest}"));
    }
    let rest = below(r"\System32")?;
    let is_same = SAME_FOLDERS.iter().any(|folder| path::is_within(rest.trim_start_matches('\\'), folder));
    (!is_same).then(|| format!(r"{windows}\SysWOW64{rest}"))
}

/// Keys below HKLM\SOFTWARE that are the same for both.
const SAME_KEYS: &[&str] = &[
    r"Classes", r"Clients", r"Policies", r"RegisteredApplications", r"WOW6432Node",
    r"Microsoft\COM3", r"Microsoft\Cryptography\Calais\Current", r"Microsoft\Cryptography\Calais\Readers", r"Microsoft\Cryptography\Services",
    r"Microsoft\CTF\SystemShared", r"Microsoft\CTF\TIP", r"Microsoft\DFS", r"Microsoft\Driver Signing", r"Microsoft\EnterpriseCertificates", r"Microsoft\EventSystem",
    r"Microsoft\MSMQ", r"Microsoft\Non-Driver Signing", r"Microsoft\Notepad\DefaultFonts", r"Microsoft\OLE", r"Microsoft\RAS", r"Microsoft\RPC",
    r"Microsoft\Shared Tools\MSInfo", r"Microsoft\SystemCertificates", r"Microsoft\TermServLicensing", r"Microsoft\Transaction Server",
    r"Microsoft\Windows\CurrentVersion\Control Panel\Cursors\Schemes", r"Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers", r"Microsoft\Windows\CurrentVersion\Explorer\DriveIcons",
    r"Microsoft\Windows\CurrentVersion\Explorer\KindMap", r"Microsoft\Windows\CurrentVersion\Group Policy", r"Microsoft\Windows\CurrentVersion\Policies",
    r"Microsoft\Windows\CurrentVersion\PreviewHandlers", r"Microsoft\Windows\CurrentVersion\Setup", r"Microsoft\Windows\CurrentVersion\Telephony\Locations",
    r"Microsoft\Windows NT\CurrentVersion\Console", r"Microsoft\Windows NT\CurrentVersion\FontDpi", r"Microsoft\Windows NT\CurrentVersion\FontLink", r"Microsoft\Windows NT\CurrentVersion\FontMapper",
    r"Microsoft\Windows NT\CurrentVersion\Fonts", r"Microsoft\Windows NT\CurrentVersion\FontSubstitutes", r"Microsoft\Windows NT\CurrentVersion\Gre_Initialize",
    r"Microsoft\Windows NT\CurrentVersion\Image File Execution Options", r"Microsoft\Windows NT\CurrentVersion\LanguagePack", r"Microsoft\Windows NT\CurrentVersion\NetworkCards",
    r"Microsoft\Windows NT\CurrentVersion\Perflib", r"Microsoft\Windows NT\CurrentVersion\Ports", r"Microsoft\Windows NT\CurrentVersion\Print",
    r"Microsoft\Windows NT\CurrentVersion\ProfileList", r"Microsoft\Windows NT\CurrentVersion\Time Zones",
];
/// And the few below Classes that are not.
const OWN_CLASSES: [&str; 5] = ["CLSID", "DirectShow", "Interface", "Media Type", "MediaFoundation"];

/// Takes names the way Windows uses them inside, such as `\REGISTRY\MACHINE\SOFTWARE\App`.
pub fn key(name: &str) -> Option<String> {
    const SOFTWARE: &str = r"\REGISTRY\MACHINE\SOFTWARE";
    let below = |all: &str, part: &str| path::is_within(all, part).then(|| all[part.len()..].trim_start_matches('\\').to_owned());
    let rest = below(name, SOFTWARE).filter(|rest| !rest.is_empty())?;
    let start = &name[..SOFTWARE.len()];
    if let Some(class) = below(&rest, "Classes") {
        return OWN_CLASSES.iter().any(|own| path::is_within(&class, own)).then(|| format!(r"{start}\Classes\WOW6432Node\{class}"));
    }
    (!SAME_KEYS.iter().any(|same| path::is_within(&rest, same))).then(|| format!(r"{start}\WOW6432Node\{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_real_files() {
        let real = |name| file(name, r"C:\Windows");
        assert_eq!(real(r"C:\WINDOWS\system32\a.dll").as_deref(), Some(r"C:\Windows\SysWOW64\a.dll"));
        assert_eq!(real(r"C:\Windows\Sysnative\a.dll").as_deref(), Some(r"C:\Windows\System32\a.dll"));
        for same in [r"C:\Windows\System32\drivers\etc\hosts", r"C:\Windows\System32x\a", r"C:\Windows\SysWOW64\a.dll", r"C:\Windows", r"D:\System32\a"] {
            assert_eq!(real(same), None, "{same}");
        }
        assert_eq!(real(r"C:\Windows\System32\drivers\a.sys").as_deref(), Some(r"C:\Windows\SysWOW64\drivers\a.sys"));
    }

    #[test]
    fn finds_the_real_keys() {
        assert_eq!(key(r"\REGISTRY\MACHINE\Software\App").as_deref(), Some(r"\REGISTRY\MACHINE\Software\WOW6432Node\App"));
        assert_eq!(key(r"\Registry\Machine\Software\Classes\CLSID\{1}").as_deref(), Some(r"\Registry\Machine\Software\Classes\WOW6432Node\CLSID\{1}"));
        for same in [r"\REGISTRY\MACHINE\SOFTWARE", r"\REGISTRY\MACHINE\SOFTWARE\WOW6432Node\App", r"\REGISTRY\MACHINE\SOFTWARE\Classes\.txt", r"\REGISTRY\MACHINE\SOFTWARE\Policies\App", r"\REGISTRY\MACHINE\SYSTEM\A", r"\REGISTRY\USER\S-1\Software\App"] {
            assert_eq!(key(same), None, "{same}");
        }
    }
}
