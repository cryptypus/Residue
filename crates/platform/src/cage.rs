//! Runs a program of ours that reads hostile files, so that it can do nothing else: no network, no other files, no other
//! programs, and only so much memory and time. It gets open files and gives back lines of text.

use std::{
    ffi::c_void,
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    mem::{size_of, size_of_val},
    os::windows::io::{AsRawHandle, FromRawHandle},
    path::Path,
    ptr,
    sync::Mutex,
    time::Duration,
};

use windows::{
    Wdk::Foundation::OBJECT_ATTRIBUTES,
    Win32::{
        Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree, NTSTATUS, WAIT_OBJECT_0},
        Security::{
            ACL, Authorization::{EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, SE_FILE_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_W},
            DACL_SECURITY_INFORMATION, FreeSid, Isolation::DeriveAppContainerSidFromAppContainerName, PSECURITY_DESCRIPTOR, PSID, TOKEN_ADJUST_DEFAULT, TOKEN_ALL_ACCESS, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY,
        },
        Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ},
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
            },
            Pipes::CreatePipe,
            Threading::{
                CREATE_NO_WINDOW, CreateProcessAsUserW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
                PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
                PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, UpdateProcThreadAttribute, WaitForSingleObject,
            },
        },
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

use crate::handle::{Owned, wide};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub memory: usize,
    pub time: Duration,
    /// Bytes that it may say.
    pub output: usize,
}

/// Why it ended before it was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    Time,
    Memory,
    Talked,
    /// With its exit code.
    Crashed(u32),
    /// It could not be started.
    Failed(String),
}

impl std::fmt::Display for Stopped {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Time => to.write_str("It took too long and was stopped"),
            Self::Memory => to.write_str("It needed too much memory and was stopped"),
            Self::Talked => to.write_str("It had too much to say and was stopped"),
            Self::Crashed(code) => write!(to, "Reading it failed ({code:#x})"),
            Self::Failed(why) => write!(to, "The isolated reader could not be started: {why}"),
        }
    }
}

impl From<windows::core::Error> for Stopped {
    fn from(error: windows::core::Error) -> Self {
        Self::Failed(error.message())
    }
}

impl From<io::Error> for Stopped {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

/// The identity it runs with. It has no rights, not even to the files of this user.
struct Nobody(PSID);

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    /// What `CreateProcess` uses for app containers. Called directly, no folder and no key has to be made for the identity.
    fn NtCreateLowBoxToken(made: *mut HANDLE, from: HANDLE, access: u32, attributes: *const OBJECT_ATTRIBUTES, identity: PSID, rights: u32, right: *const c_void, handles: u32, handle: *const HANDLE) -> NTSTATUS;
}

impl Nobody {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: only calculates. The answer is ours to free.
        unsafe { DeriveAppContainerSidFromAppContainerName(w!("Residue.Reader")) }.map(Self)
    }

    fn token(&self) -> windows::core::Result<Owned> {
        let (mut own, mut made) = (HANDLE::default(), HANDLE::default());
        let attributes = OBJECT_ATTRIBUTES { Length: size_of::<OBJECT_ATTRIBUTES>() as u32, ..Default::default() };
        // SAFETY: everything lives until after the calls, and both handles become ours.
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT, &raw mut own)?;
            let own = Owned(own);
            NtCreateLowBoxToken(&raw mut made, own.0, TOKEN_ALL_ACCESS.0, &raw const attributes, self.0, 0, ptr::null(), 0, ptr::null()).ok()?;
        }
        Ok(Owned(made))
    }

    /// Lets it read one file of ours: the program that it runs.
    fn allow(&self, program: &Path) -> io::Result<()> {
        static DONE: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());
        let mut done = DONE.lock().map_err(|_| io::Error::other("Failed"))?;
        if done.iter().any(|known| known == program) {
            return Ok(());
        }
        let name = HSTRING::from(program);
        let (mut old, mut about, mut new) = (ptr::null_mut::<ACL>(), PSECURITY_DESCRIPTOR::default(), ptr::null_mut::<ACL>());
        let check = |answer: windows::Win32::Foundation::WIN32_ERROR| if answer == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(answer.0 as i32)) };
        // SAFETY: Windows makes both lists. They are freed after their last use, and `old` belongs to `about`.
        unsafe {
            check(GetNamedSecurityInfoW(&name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, Some(&raw mut old), None, &raw mut about))?;
            let entry = EXPLICIT_ACCESS_W { grfAccessPermissions: (FILE_GENERIC_READ | FILE_GENERIC_EXECUTE).0, grfAccessMode: GRANT_ACCESS, grfInheritance: Default::default(), Trustee: TRUSTEE_W { TrusteeForm: TRUSTEE_IS_SID, ptstrName: PWSTR(self.0.0.cast()), ..Default::default() } };
            let made = check(SetEntriesInAclW(Some(&[entry]), Some(old), &raw mut new)).and_then(|()| check(SetNamedSecurityInfoW(&name, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, Some(new), None)));
            LocalFree(Some(HLOCAL(about.0)));
            LocalFree(Some(HLOCAL(new.cast())));
            made?;
        }
        done.push(program.to_owned());
        Ok(())
    }
}

impl Drop for Nobody {
    fn drop(&mut self) {
        // SAFETY: made by Windows for us, and not used after this.
        unsafe { FreeSid(self.0) };
    }
}

/// How the new process is made. Keeps everything alive that it points to.
struct Attributes(Vec<u64>);

impl Attributes {
    fn new(count: u32) -> windows::core::Result<Self> {
        let mut size = 0;
        // SAFETY: the first call only asks for the size, the second one gets a buffer of it.
        unsafe {
            let _ = InitializeProcThreadAttributeList(None, count, None, &raw mut size);
            let mut buffer = vec![0u64; size.div_ceil(8)];
            InitializeProcThreadAttributeList(Some(LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast())), count, None, &raw mut size)?;
            Ok(Self(buffer))
        }
    }
    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.0.as_mut_ptr().cast())
    }
    /// The value must outlive the start of the process.
    fn set<T: ?Sized>(&mut self, what: u32, value: &T) -> windows::core::Result<()> {
        // SAFETY: the caller keeps the value, and the size is its own.
        unsafe { UpdateProcThreadAttribute(self.list(), 0, what as usize, Some(ptr::from_ref(value).cast::<c_void>()), size_of_val(value), None, None) }
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: it was initialised in `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// The same handle once more, for the new process.
fn to_give(handle: HANDLE) -> windows::core::Result<Owned> {
    let mut given = HANDLE::default();
    // SAFETY: both processes are this one.
    unsafe { DuplicateHandle(GetCurrentProcess(), handle, GetCurrentProcess(), &raw mut given, 0, true, DUPLICATE_SAME_ACCESS)? };
    Ok(Owned(given))
}

/// Its end for the new process first, then ours.
fn pipe(is_input: bool) -> windows::core::Result<(Owned, File)> {
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    // SAFETY: both ends become ours, each exactly once.
    unsafe {
        CreatePipe(&raw mut read, &raw mut write, None, 0)?;
        let (theirs, ours) = if is_input { (Owned(read), write) } else { (Owned(write), read) };
        let ours = File::from_raw_handle(ours.0);
        Ok((to_give(theirs.0)?, ours))
    }
}

/// Ends a program of Windows that we have started as soon as we end ourselves, even if we crash.
pub struct Leash(#[expect(dead_code)] Owned);

impl Leash {
    pub fn new(child: &std::process::Child) -> io::Result<Self> {
        // SAFETY: a job without a name, that ends everything in it when it is closed. The size is the one of the variable, and both handles are open.
        unsafe {
            let job = Owned(CreateJobObjectW(None, PCWSTR::null())?);
            let mut rules = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            rules.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const rules).cast(), size_of_val(&rules) as u32)?;
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle()))?;
            Ok(Self(job))
        }
    }
}

/// Starts the program with the files as numbers in its command line. It gets `input` and then the end of it. Every line it
/// says goes to `line`, also when it is stopped later.
pub fn run(program: &Path, files: &[File], input: &[u8], limits: Limits, mut line: impl FnMut(&str)) -> Result<(), Stopped> {
    // DEP, addresses that nobody can guess, no code made at run time, only libraries of Windows, no window system.
    const PROTECTION: u64 = 1 | 1 << 8 | 1 << 16 | 1 << 20 | 1 << 24 | 1 << 28 | 1 << 32 | 1 << 36 | 1 << 44 | 1 << 48 | 1 << 52 | 1 << 56 | 1 << 60;
    const NO_CHILDREN: u32 = 1;
    let nobody = Nobody::new()?;
    nobody.allow(program)?;
    // SAFETY: a job without a name, that ends everything in it when it is closed.
    let job = Owned(unsafe { CreateJobObjectW(None, PCWSTR::null()) }?);
    let mut rules = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    rules.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    rules.BasicLimitInformation.ActiveProcessLimit = 1;
    rules.ProcessMemoryLimit = limits.memory;
    // SAFETY: the size is the one of the variable.
    unsafe { SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const rules).cast(), size_of_val(&rules) as u32) }?;
    let ((their_input, mut to), (their_output, from)) = (pipe(true)?, pipe(false)?);
    let given = files.iter().map(|file| to_give(HANDLE(file.as_raw_handle()))).collect::<Result<Vec<_>, _>>()?;
    let handles: Vec<HANDLE> = [their_input.0, their_output.0].into_iter().chain(given.iter().map(|file| file.0)).collect();
    let token = nobody.token()?;
    let jobs = [job.0];
    let mut attributes = Attributes::new(4)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles.as_slice())?;
    attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &PROTECTION)?;
    attributes.set(PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &NO_CHILDREN)?;
    let about = STARTUPINFOEXW {
        StartupInfo: STARTUPINFOW { cb: size_of::<STARTUPINFOEXW>() as u32, dwFlags: STARTF_USESTDHANDLES, hStdInput: their_input.0, hStdOutput: their_output.0, ..Default::default() },
        lpAttributeList: attributes.list(),
    };
    let numbers: String = given.iter().map(|file| format!(" {}", file.0.0 as usize)).collect();
    let mut words = wide(&format!("\"{}\"{numbers}", program.display()));
    let mut made = PROCESS_INFORMATION::default();
    // SAFETY: the line is writable and ends with a zero. Everything the list points to lives until after the call. Both handles become ours.
    let process = unsafe {
        CreateProcessAsUserW(Some(token.0), &HSTRING::from(program), Some(PWSTR(words.as_mut_ptr())), None, None, true, EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW, None, w!("C:\\"), (&raw const about).cast(), &raw mut made)?;
        drop(Owned(made.hThread));
        Owned(made.hProcess)
    };
    // Only its own ends keep the pipes open now, so that we see when it is over.
    drop((their_input, their_output, given));
    let is_late = std::sync::atomic::AtomicBool::new(false);
    let mut has_talked = false;
    std::thread::scope(|scope| {
        scope.spawn(move || {
            // It may have ended without reading everything.
            let _ = to.write_all(input);
        });
        let (process, job, is_late) = (&process, &job, &is_late);
        scope.spawn(move || {
            // SAFETY: both handles live longer than this thread.
            unsafe {
                if WaitForSingleObject(process.0, limits.time.as_millis() as u32) != WAIT_OBJECT_0 {
                    is_late.store(true, std::sync::atomic::Ordering::Relaxed);
                    let _ = TerminateJobObject(job.0, 1);
                }
            }
        });
        let mut from = BufReader::new(from.take(limits.output as u64 + 1));
        let mut bytes = Vec::new();
        let mut all = 0;
        while let Ok(count) = from.read_until(b'\n', &mut bytes) {
            all += count;
            if all > limits.output {
                has_talked = true;
                // SAFETY: our own job.
                let _ = unsafe { TerminateJobObject(job.0, 1) };
                break;
            }
            if count == 0 {
                break;
            }
            // A line without an end was cut off.
            if bytes.last() == Some(&b'\n') {
                line(String::from_utf8_lossy(&bytes).trim_end());
            }
            bytes.clear();
        }
    });
    if is_late.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(Stopped::Time);
    }
    if has_talked {
        return Err(Stopped::Talked);
    }
    let mut code = 0;
    // SAFETY: both handles are ours, and the sizes are those of the variables. The process has ended, or the scope would still wait.
    unsafe {
        GetExitCodeProcess(process.0, &raw mut code)?;
        if code == 0 {
            return Ok(());
        }
        let mut used = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        let _ = QueryInformationJobObject(Some(job.0), JobObjectExtendedLimitInformation, (&raw mut used).cast(), size_of_val(&used) as u32, None);
        // An allocation that was refused ends it right away. It never came to the limit itself.
        Err(if used.PeakProcessMemoryUsed > limits.memory / 2 { Stopped::Memory } else { Stopped::Crashed(code) })
    }
}
