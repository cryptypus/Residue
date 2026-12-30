//! Scheduled tasks. Windows describes each of them completely in one text, which is also enough to create it again.

use std::io;

use serde::{Deserialize, Serialize};
use windows::{
    Win32::{
        Security::DACL_SECURITY_INFORMATION,
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            TaskScheduler::{IRegisteredTask, ITaskFolder, ITaskService, TASK_CREATE, TASK_ENUM_HIDDEN, TASK_LOGON_GROUP, TASK_LOGON_INTERACTIVE_TOKEN, TASK_LOGON_S4U, TASK_LOGON_SERVICE_ACCOUNT, TaskScheduler},
            Variant::VARIANT,
        },
    },
    core::BSTR,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    /// `\Fern\Update`
    pub path: String,
    pub definition: String,
    /// Who may see, run and change it.
    pub rights: String,
}

/// The text between two tags. Windows writes them without attributes.
fn between<'a>(text: &'a str, tag: &str) -> Vec<&'a str> {
    text.split(&format!("<{tag}>")).skip(1).filter_map(|rest| rest.split_once(&format!("</{tag}>")).map(|(inner, _)| inner.trim())).collect()
}

impl Task {
    /// The programs that it starts.
    pub fn programs(&self) -> Vec<String> {
        between(&self.definition, "Command").into_iter().map(|text| text.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")).collect()
    }

    /// Windows keeps the password for it and tells nobody.
    pub fn has_password(&self) -> bool {
        between(&self.definition, "LogonType").iter().any(|kind| kind.contains("Password"))
    }
}

fn plain(text: &BSTR) -> String {
    String::from_utf16_lossy(text)
}

fn connect() -> io::Result<ITaskService> {
    let nothing = VARIANT::default();
    // SAFETY: it is fine if this thread is ready already, and all values outlive the calls.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        service.Connect(&nothing, &nothing, &nothing, &nothing)?;
        Ok(service)
    }
}

fn describe(task: &IRegisteredTask) -> windows::core::Result<Task> {
    // SAFETY: the task is alive, and the texts belong to us.
    unsafe { Ok(Task { path: plain(&task.Path()?), definition: plain(&task.Xml()?), rights: task.GetSecurityDescriptor(DACL_SECURITY_INFORMATION.0 as i32).map(|text| plain(&text)).unwrap_or_default() }) }
}

/// Every task that this account may see, without those of Windows.
pub fn all() -> io::Result<Vec<Task>> {
    fn visit(folder: &ITaskFolder, found: &mut Vec<Task>) -> windows::core::Result<()> {
        // SAFETY: Windows counts from one, and nothing outside of its own count is asked for.
        unsafe {
            let tasks = folder.GetTasks(TASK_ENUM_HIDDEN.0)?;
            for number in 1..=tasks.Count()? {
                if let Ok(task) = tasks.get_Item(&VARIANT::from(number)).and_then(|task| describe(&task)) {
                    found.push(task);
                }
            }
            let folders = folder.GetFolders(0)?;
            for number in 1..=folders.Count()? {
                let Ok(below) = folders.get_Item(&VARIANT::from(number)) else { continue };
                if !plain(&below.Path()?).eq_ignore_ascii_case(r"\Microsoft") {
                    let _ = visit(&below, found);
                }
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    // SAFETY: the name outlives the call.
    visit(&unsafe { connect()?.GetFolder(&BSTR::from("\\"))? }, &mut found)?;
    Ok(found)
}

pub fn get(path: &str) -> io::Result<Task> {
    // SAFETY: the texts outlive the calls.
    unsafe { Ok(describe(&connect()?.GetFolder(&BSTR::from("\\"))?.GetTask(&BSTR::from(path))?)?) }
}

pub fn remove(path: &str) -> io::Result<()> {
    // SAFETY: the texts outlive the calls.
    unsafe {
        let root = connect()?.GetFolder(&BSTR::from("\\"))?;
        root.DeleteTask(&BSTR::from(path), 0)?;
        // Windows refuses to delete a folder that still has something in it.
        if let Some((folder, _)) = path.trim_start_matches('\\').rsplit_once('\\') {
            let _ = root.DeleteFolder(&BSTR::from(folder), 0);
        }
    }
    Ok(())
}

/// Creates a task as it was. Fails if there is one with this name.
pub fn create(task: &Task) -> io::Result<()> {
    let kind = match between(&task.definition, "LogonType").first() {
        Some(kind) if *kind == "S4U" => TASK_LOGON_S4U,
        Some(_) => TASK_LOGON_INTERACTIVE_TOKEN,
        None if task.definition.contains("<GroupId>") => TASK_LOGON_GROUP,
        None => TASK_LOGON_SERVICE_ACCOUNT,
    };
    let nothing = VARIANT::default();
    // SAFETY: all texts and values outlive the calls.
    unsafe {
        let root = connect()?.GetFolder(&BSTR::from("\\"))?;
        let made = root.RegisterTask(&BSTR::from(task.path.as_str()), &BSTR::from(task.definition.as_str()), TASK_CREATE.0, &nothing, &nothing, kind, &nothing)?;
        // Usually these are the rights that Windows gives anyway. If not, only administrators may say who else can use it.
        if !task.rights.is_empty() && describe(&made)?.rights != task.rights {
            made.SetSecurityDescriptor(&BSTR::from(task.rights.as_str()), 0).map_err(|_| io::Error::other("It is back, but not who may change it"))?;
        }
    }
    Ok(())
}
