//! Windows programs and libraries: what they are, and which functions of Windows they ask for.

use std::collections::{BTreeMap, BTreeSet};

use md5::{Digest, Md5};
use object::{
    LittleEndian as LE,
    pe,
    read::pe::{ImageNtHeaders, ImageOptionalHeader, PeFile},
};

use crate::{Ability, Report, dotnet, hex, inside, structure::{self, Import, MOST}};

/// Functions, and what a program can do with them. A program may carry a function and never use it.
const ABILITIES: [(&str, &[&str]); 16] = [
    ("Run code that is not in its file", &["RtlDecompressBuffer", "CoCreateInstanceFromApp"]),
    ("Use the internet", &["WinHttpOpen", "WinHttpConnect", "InternetOpenA", "InternetOpenW", "InternetConnectA", "InternetConnectW", "URLDownloadToFileA", "URLDownloadToFileW", "WSAStartup", "connect", "getaddrinfo", "GetAddrInfoW", "WSAConnect"]),
    ("Wait for connections", &["bind", "listen", "accept", "HttpCreateHttpHandle"]),
    ("Change the registry", &["RegSetValueExA", "RegSetValueExW", "RegSetKeyValueW", "RegCreateKeyExA", "RegCreateKeyExW", "RegDeleteKeyExW", "RegDeleteKeyW", "RegDeleteValueW", "RegDeleteValueA", "RegDeleteTreeW"]),
    ("Delete files", &["DeleteFileA", "DeleteFileW", "RemoveDirectoryW", "SHFileOperationW", "MoveFileExW"]),
    ("Start other programs", &["CreateProcessA", "CreateProcessW", "CreateProcessAsUserW", "ShellExecuteA", "ShellExecuteW", "ShellExecuteExA", "ShellExecuteExW", "WinExec"]),
    ("Install services or drivers", &["CreateServiceA", "CreateServiceW", "ChangeServiceConfigW", "NtLoadDriver"]),
    ("Look into other programs", &["OpenProcess", "ReadProcessMemory", "CreateToolhelp32Snapshot", "EnumProcesses"]),
    ("Change other programs", &["WriteProcessMemory", "CreateRemoteThread", "CreateRemoteThreadEx", "QueueUserAPC", "SetThreadContext", "NtMapViewOfSection", "VirtualAllocEx"]),
    ("Read keys pressed in other windows", &["GetAsyncKeyState", "SetWindowsHookExA", "SetWindowsHookExW", "RegisterRawInputDevices"]),
    ("Take pictures of the screen", &["BitBlt", "PrintWindow", "CreateDCA", "CreateDCW"]),
    ("Read the clipboard", &["GetClipboardData", "AddClipboardFormatListener"]),
    ("Use the microphone or camera", &["waveInOpen", "capCreateCaptureWindowW", "MFEnumDeviceSources"]),
    ("Encrypt or decrypt", &["CryptEncrypt", "CryptDecrypt", "BCryptEncrypt", "BCryptDecrypt", "CryptUnprotectData", "CryptProtectData"]),
    ("Restart or shut down the PC", &["ExitWindowsEx", "InitiateSystemShutdownExW", "InitiateShutdownW"]),
    ("Notice when it is being examined", &["IsDebuggerPresent", "CheckRemoteDebuggerPresent", "NtQueryInformationProcess"]),
];

/// The same for .NET and Java, by the start of the name.
const CLASSES: [(&str, &[&str]); 11] = [
    ("Run code that is not in its file", &["System.Reflection.Assembly::Load", "System.AppDomain::Load", "System.CodeDom.Compiler", "Microsoft.CSharp.CSharpCodeProvider", "System.Reflection.Emit.", "java.lang.ClassLoader::defineClass", "java.net.URLClassLoader", "javax.script."]),
    ("Use the internet", &["System.Net.WebClient", "System.Net.Http", "System.Net.WebRequest", "System.Net.Sockets.", "System.Net.Mail.", "java.net.URL::open", "java.net.HttpURLConnection", "java.net.Socket", "java.net.http."]),
    ("Wait for connections", &["System.Net.HttpListener", "System.Net.Sockets.TcpListener", "java.net.ServerSocket"]),
    ("Change the registry", &["Microsoft.Win32.RegistryKey::SetValue", "Microsoft.Win32.RegistryKey::CreateSubKey", "Microsoft.Win32.RegistryKey::Delete", "Microsoft.Win32.Registry::SetValue"]),
    ("Delete files", &["System.IO.File::Delete", "System.IO.Directory::Delete", "System.IO.FileInfo::Delete", "java.io.File::delete", "java.nio.file.Files::delete"]),
    ("Start other programs", &["System.Diagnostics.Process::Start", "java.lang.Runtime::exec", "java.lang.ProcessBuilder"]),
    ("Install services or drivers", &["System.ServiceProcess.ServiceInstaller", "System.ServiceProcess.ServiceController"]),
    ("Look into other programs", &["System.Diagnostics.Process::GetProcess", "System.Management.ManagementObjectSearcher"]),
    ("Take pictures of the screen", &["System.Drawing.Graphics::CopyFromScreen", "java.awt.Robot::createScreenCapture"]),
    ("Read the clipboard", &["System.Windows.Forms.Clipboard::Get", "System.Windows.Clipboard::Get", "java.awt.datatransfer.Clipboard::getData"]),
    ("Encrypt or decrypt", &["System.Security.Cryptography.", "javax.crypto."]),
];

/// Marks that tools leave behind.
const MADE_WITH: [(&[u8], &str); 9] = [
    (b"Inno Setup Setup Data", "Inno Setup installer"), (b"NullsoftInst", "NSIS installer"), (b"WixBurn", "WiX installer"), (b".wixburn", "WiX installer"),
    (b"InstallShield", "InstallShield installer"), (b"MEI\x0c\x0b\x0a\x0b\x0e", "Python (PyInstaller)"), (b"Go build ID:", "Go"), (b"/rustc/", "Rust"), (b"Electron/", "Electron"),
];

/// The named functions of a library on this PC, by their place in it. Empty if it cannot be read.
pub fn functions_of(path: &str) -> BTreeMap<u32, String> {
    const MOST: u64 = 300 << 20;
    // Never a server: only asking for a file there would already tell it who we are.
    let is_here = path.as_bytes().get(1..3) == Some(br":\".as_slice());
    if !is_here || std::fs::metadata(path).map_or(true, |file| !file.is_file() || file.len() > MOST) {
        return BTreeMap::new();
    }
    let Ok(bytes) = std::fs::read(path) else { return BTreeMap::new() };
    match object::FileKind::parse(bytes.as_slice()) {
        Ok(object::FileKind::Pe64) => named::<pe::ImageNtHeaders64>(&bytes),
        Ok(object::FileKind::Pe32) => named::<pe::ImageNtHeaders32>(&bytes),
        _ => None,
    }
    .unwrap_or_default()
}

fn named<Pe: ImageNtHeaders>(bytes: &[u8]) -> Option<BTreeMap<u32, String>> {
    let table = PeFile::<Pe>::parse(bytes).ok()?.export_table().ok()??;
    let names = table.name_iter().take(MOST).filter_map(|(name, index)| {
        let name = table.name_from_pointer(name).ok()?;
        Some((table.address_by_index(u32::from(index)).ok()?, String::from_utf8_lossy(name).into_owned()))
    });
    Some(names.collect())
}

pub fn look(bytes: &[u8], packed: &inside::Packed, report: &mut Report) {
    let is_64 = match object::FileKind::parse(bytes) {
        Ok(object::FileKind::Pe64) => true,
        Ok(object::FileKind::Pe32) => false,
        _ => {
            report.kind = "Old or damaged Windows program".into();
            report.gap("Its structure could not be read");
            return;
        }
    };
    let result = if is_64 { read::<pe::ImageNtHeaders64>(bytes, report) } else { read::<pe::ImageNtHeaders32>(bytes, report) };
    if result.is_none() {
        report.gap("Parts of its structure are damaged");
    }
    if let Some(maker) = packed.maker() {
        report.kind = format!("{}, {maker}", report.kind);
        report.fact("Made with", maker);
        report.installs = inside::actions(packed);
    } else if let Some((_, tool)) = MADE_WITH.iter().find(|(mark, _)| contains(bytes, mark)) {
        report.fact("Made with", *tool);
        if tool.ends_with("installer") {
            report.kind = format!("{}, {}", report.kind, tool);
            report.gap("How this installer is packed is not known here");
        }
    }
}

fn read<Pe: ImageNtHeaders>(bytes: &[u8], report: &mut Report) -> Option<()> {
    let file = PeFile::<Pe>::parse(bytes).ok()?;
    let headers = file.nt_headers();
    let (file_header, optional) = (headers.file_header(), headers.optional_header());
    let machine = match file_header.machine.get(LE) {
        pe::IMAGE_FILE_MACHINE_AMD64 => "64-bit",
        pe::IMAGE_FILE_MACHINE_I386 => "32-bit",
        pe::IMAGE_FILE_MACHINE_ARM64 => "ARM64",
        _ => "unknown processor",
    };
    let is_library = file_header.characteristics.get(LE) & pe::IMAGE_FILE_DLL != 0;
    let what = match optional.subsystem() {
        pe::IMAGE_SUBSYSTEM_NATIVE => "Driver",
        _ if is_library => "Windows library",
        pe::IMAGE_SUBSYSTEM_WINDOWS_CUI => "Command line program",
        _ => "Windows program",
    };
    report.kind = format!("{what}, {machine}");

    report.sections = structure::sections(&file, bytes);
    structure::headers(&file, bytes, report);
    let sections = file.section_table();
    let directories = file.data_directories();
    let mut managed = None;
    if directories.get(pe::IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR).is_some_and(|directory| directory.virtual_address.get(LE) != 0) {
        report.fact("Made with", ".NET");
        managed = dotnet::Assembly::read(bytes);
        match &managed {
            Some(file) => if let Some(version) = file.version() { report.fact("Assembly", version) },
            None => report.gap("Its .NET parts are damaged"),
        }
    }
    if let Some(root) = directories.resource_directory(bytes, &sections).ok().flatten() {
        version(&root, bytes, &sections, report);
        for (resource, content) in structure::resources(&root, bytes, &sections) {
            if resource.kind == "Manifest" {
                manifest(content, report);
            }
            report.resources.push(resource);
        }
    }

    let mut imports = Vec::new();
    let is_whole = structure::imports(&file, bytes, &mut imports);
    if !imports.is_empty() {
        let libraries: BTreeSet<&str> = imports.iter().map(|import| import.library.as_str()).collect();
        report.fact("Libraries", libraries.into_iter().collect::<Vec<_>>().join(", "));
        report.fact("Imports hash", fingerprint(&imports));
    }
    if let Some(file) = &managed {
        imports.extend(file.uses());
    }
    able(&imports, report);
    report.imports = imports;
    report.exports = structure::exports(&file)?;
    is_whole.then_some(())
}

/// What these functions are good for.
pub fn able(imports: &[Import], report: &mut Report) {
    for (title, wanted) in ABILITIES {
        let mut because: Vec<String> = Vec::new();
        let classes = CLASSES.iter().find(|(own, _)| *own == title).map_or(&[][..], |(_, classes)| classes);
        for import in imports.iter().filter(|import| wanted.contains(&import.name.as_str()) || (import.name.contains("::") && classes.iter().any(|class| import.name.starts_with(class)))) {
            if !because.contains(&import.name) {
                because.push(import.name.clone());
            }
        }
        if !because.is_empty() {
            because.truncate(50);
            report.abilities.push(Ability { title: title.to_owned(), because });
        }
    }
}

/// Programs made from the same sources ask for the same functions in the same order.
fn fingerprint(imports: &[Import]) -> String {
    let names: Vec<String> = imports.iter().filter(|import| !import.is_late).map(|import| {
        let library = import.library.strip_suffix(".dll").or_else(|| import.library.strip_suffix(".ocx")).or_else(|| import.library.strip_suffix(".sys")).unwrap_or(&import.library);
        format!("{library}.{}", import.name.to_lowercase().replacen('#', "ord", 1))
    }).collect();
    hex(&Md5::digest(names.join(",")))
}

/// Which rights it asks for when it starts.
fn manifest(content: &[u8], report: &mut Report) {
    let text = String::from_utf8_lossy(content);
    if let Some(level) = text.split("requestedExecutionLevel").nth(1).and_then(|rest| rest.split("level=").nth(1)).and_then(|rest| rest.get(1..)).and_then(|rest| rest.split(['"', '\'']).next()) {
        report.fact("Rights", match level {
            "requireAdministrator" => "Asks for administrator rights",
            "highestAvailable" => "As many as the person has",
            _ => "No more than any app",
        });
    }
}

/// The version resource: what the maker says about the file. Anyone can write anything here.
fn version(root: &object::read::pe::ResourceDirectory, bytes: &[u8], sections: &object::read::pe::SectionTable, report: &mut Report) -> Option<()> {
    let top = root.root().ok()?;
    let kind = top.entries.iter().find(|entry| entry.name_or_id().id() == Some(pe::RT_VERSION))?;
    let names = kind.data(*root).ok()?.table()?;
    let languages = names.entries.first()?.data(*root).ok()?.table()?;
    let data = languages.entries.first()?.data(*root).ok()?.data()?;
    let data = sections.pe_data_at(bytes, data.offset_to_data.get(LE))?.get(..(data.size.get(LE) as usize).min(65_536))?;
    let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    for (name, title) in [("FileDescription", "Description"), ("CompanyName", "Says it is from"), ("ProductName", "Product"), ("FileVersion", "Version"), ("OriginalFilename", "First name")] {
        let wanted: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let Some(at) = units.windows(wanted.len()).position(|window| window == wanted) else { continue };
        let value: Vec<u16> = units[at + wanted.len()..].iter().copied().skip_while(|unit| *unit == 0).take_while(|unit| *unit != 0).take(200).collect();
        report.fact(title, String::from_utf16_lossy(&value));
    }
    Some(())
}

pub fn contains(bytes: &[u8], mark: &[u8]) -> bool {
    let Some(first) = mark.first() else { return true };
    let mut rest = bytes;
    while let Some(at) = rest.iter().position(|byte| byte == first) {
        if rest[at..].starts_with(mark) {
            return true;
        }
        rest = &rest[at + 1..];
    }
    false
}
