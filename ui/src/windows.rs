//! What the program asks of Windows besides showing pages: its appearance settings, its file dialog, and to keep a
//! secret.

use crate::pick::{Kind, Wanted};
use iced::futures::Stream;
use iced::futures::channel::mpsc;
use iced::window::Position;
use iced::{Point, Size};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, HWND, LPARAM, LRESULT, LocalFree, POINT, RECT, STILL_ACTIVE, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass, FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IShellItem, SIGDN_FILESYSPATH, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, PostThreadMessageW, SPI_GETCLIENTAREAANIMATION, SPI_GETWORKAREA, SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW, WM_NCCALCSIZE, WM_NULL, WS_CAPTION};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, w};

/// A setting, now and whenever something in this key of the user's registry changes, for as long as the program runs.
fn watch(key: PCWSTR, read: fn() -> bool) -> mpsc::UnboundedReceiver<bool> {
    let (to, from) = mpsc::unbounded();
    let key = key.0 as usize;
    std::thread::spawn(move || {
        let mut open = HKEY::default();
        // SAFETY: a constant string, and a place for the answer.
        let there = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key as *const u16), None, KEY_NOTIFY | KEY_READ, &mut open) }.is_ok();
        while to.unbounded_send(read()).is_ok() && there {
            // SAFETY: an open key; the call returns once something has changed.
            if unsafe { RegNotifyChangeKeyValue(open, true, REG_NOTIFY_CHANGE_LAST_SET, None, false) }.is_err() {
                return;
            }
        }
    });
    from
}

/// Whether programs are to be dark.
pub fn dark() -> impl Stream<Item = bool> {
    const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    fn read() -> bool {
        let (mut light, mut size) = (1u32, 4u32);
        // SAFETY: a number of four bytes, and a place for it.
        let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some((&raw mut light).cast()), Some(&mut size)) };
        light == 0
    }
    watch(KEY, read)
}

/// Whether the system asks programs to move less.
pub fn less_motion() -> impl Stream<Item = bool> {
    fn read() -> bool {
        let mut on = BOOL(1);
        // SAFETY: a place for the answer.
        let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
        !on.as_bool()
    }
    watch(w!("Control Panel\\Desktop"), read)
}

/// How large a new window may be, and where it goes: in the middle of the main screen, each a little off the last.
pub fn fitted(size: Size) -> (Size, Position) {
    static OPENED: AtomicU32 = AtomicU32::new(0);
    let mut area = RECT::default();
    // SAFETY: a place for the answer, and two for the scale of the screen that has the corner (0, 0): the main one.
    let scale = unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut area).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), MDT_EFFECTIVE_DPI, &mut x, &mut y);
        x as f32 / 96.0
    };
    let [left, top, right, bottom] = [area.left, area.top, area.right, area.bottom].map(|v| v as f32 / scale);
    if right <= left || bottom <= top {
        return (size, Position::Default);
    }
    // As much of the screen at most, so that it is plain that this is a window.
    let size = Size::new(size.width.min((right - left) * 0.92), size.height.min((bottom - top) * 0.92));
    let off = (OPENED.fetch_add(1, Ordering::Relaxed) % 4) as f32 * 24.0;
    let place = |from: f32, to: f32, length: f32| (from + (to - from - length) / 2.0 + off).min(to - length);
    (size, Position::Specific(Point::new(place(left, right, size.width), place(top, bottom, size.height))))
}

/// Shows the system's file dialog; `done` gets what was picked, nothing if it was cancelled, on another thread.
pub fn pick(wanted: Wanted, done: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
    std::thread::spawn(move || {
        // SAFETY: this thread's own, for the dialog.
        let ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        // SAFETY: just made ready.
        let picked = unsafe { ask(&wanted) }.unwrap_or_default();
        if ready {
            // SAFETY: the counterpart.
            unsafe { CoUninitialize() };
        }
        done(picked);
    });
}

/// The window in use, if it is one of ours: the dialog belongs to it.
fn window_in_use() -> Option<HWND> {
    // SAFETY: questions about a window.
    unsafe {
        let window = GetForegroundWindow();
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        (process == GetCurrentProcessId()).then_some(window)
    }
}

unsafe fn ask(wanted: &Wanted) -> windows::core::Result<Vec<PathBuf>> {
    // SAFETY: the dialog's own calls, on the thread that made it.
    unsafe {
        let dialog: IFileDialog = match wanted.kind {
            Kind::Save => CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?,
            _ => CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?,
        };
        let more = match wanted.kind {
            Kind::File => Default::default(),
            Kind::Files => FOS_ALLOWMULTISELECT,
            Kind::Folder => FOS_PICKFOLDERS,
            Kind::Save => FOS_OVERWRITEPROMPT,
        };
        dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | more)?;
        if !wanted.title.is_empty() {
            dialog.SetTitle(&HSTRING::from(&wanted.title))?;
        }
        if !wanted.name.is_empty() {
            dialog.SetFileName(&HSTRING::from(&wanted.name))?;
        }
        let patterns = HSTRING::from(patterns(&wanted.accept));
        let label = HSTRING::from(if wanted.label.is_empty() { "Supported files" } else { &wanted.label });
        if !patterns.is_empty() && wanted.kind != Kind::Folder {
            let kinds = [
                COMDLG_FILTERSPEC { pszName: PCWSTR(label.as_ptr()), pszSpec: PCWSTR(patterns.as_ptr()) },
                COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
            ];
            dialog.SetFileTypes(&kinds)?;
        }
        dialog.Show(window_in_use())?;
        let path = |item: IShellItem| -> windows::core::Result<PathBuf> {
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(String::from_utf16_lossy(name.as_wide()));
            CoTaskMemFree(Some(name.0.cast()));
            Ok(path)
        };
        if wanted.kind != Kind::Files {
            return Ok(vec![path(dialog.GetResult()?)?]);
        }
        let items = dialog.cast::<IFileOpenDialog>()?.GetResults()?;
        (0..items.GetCount()?).map(|i| path(items.GetItemAt(i)?)).collect()
    }
}

/// What a page accepts, as the dialog wants it: "*.png;*.jpg". Empty: anything, also if one of them has no such name.
fn patterns(accept: &[String]) -> String {
    let all: Option<Vec<String>> = accept
        .iter()
        .map(|a| match a.as_str() {
            "image/*" => Some("*.png;*.jpg;*.jpeg;*.gif;*.webp;*.avif;*.bmp;*.svg;*.ico;*.tif;*.tiff;*.heic".into()),
            "audio/*" => Some("*.mp3;*.wav;*.flac;*.ogg;*.opus;*.m4a;*.aac".into()),
            "video/*" => Some("*.mp4;*.webm;*.mkv;*.mov;*.avi;*.m4v".into()),
            "text/*" => Some("*.txt;*.csv;*.html;*.htm;*.css;*.md;*.log".into()),
            a => a.strip_prefix('.').map(|a| format!("*.{a}")),
        })
        .collect();
    all.unwrap_or_default().join(";")
}

/// Locks a secret so that only this user, on this computer, can open it.
pub fn lock(secret: &[u8]) -> Result<Vec<u8>, String> {
    let given = CRYPT_INTEGER_BLOB { cbData: secret.len() as u32, pbData: secret.as_ptr().cast_mut() };
    let mut made = CRYPT_INTEGER_BLOB::default();
    // SAFETY: bytes that live through the call, and a place for the answer.
    unsafe { CryptProtectData(&given, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut made) }.map_err(|e| e.message())?;
    Ok(taken(made))
}

/// The opposite.
pub fn unlock(locked: &[u8]) -> Result<Vec<u8>, String> {
    let given = CRYPT_INTEGER_BLOB { cbData: locked.len() as u32, pbData: locked.as_ptr().cast_mut() };
    let mut made = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as above.
    unsafe { CryptUnprotectData(&given, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut made) }.map_err(|e| e.message())?;
    Ok(taken(made))
}

fn taken(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    // SAFETY: what the system has just allocated for us, of this length.
    unsafe {
        let bytes = std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(blob.pbData.cast())));
        bytes
    }
}

/// Opens a file, a folder or an address with the program the system has for it.
pub fn open(path: &Path) -> bool {
    // SAFETY: strings that live through the call.
    let answer = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(path), None, None, SW_SHOWNORMAL) };
    // Its way to say yes.
    answer.0 as usize > 32
}

/// Whether a process of this number is running.
pub fn alive(process: u32) -> bool {
    // SAFETY: questions about a process.
    unsafe {
        let Ok(open) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else { return false };
        let mut code = 0;
        let asked = GetExitCodeProcess(open, &mut code).is_ok();
        let _ = CloseHandle(open);
        asked && code == STILL_ACTIVE.0 as u32
    }
}

/// For a window of ours, on its own thread. In full screen, winit leaves the taskbar's place free if the window was maximized
/// before, and a line at the top if not: there, all of the window is ours to draw on.
pub fn fill(window: isize) {
    unsafe extern "system" fn whole(window: HWND, message: u32, more: WPARAM, details: LPARAM, _: usize, _: usize) -> LRESULT {
        // SAFETY: as every such function must. In full screen, and only there, the window has no style for a title.
        unsafe {
            if message == WM_NCCALCSIZE && more.0 != 0 && GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION.0 == 0 {
                return LRESULT(0);
            }
            DefSubclassProc(window, message, more, details)
        }
    }
    // SAFETY: a window of this thread, and a function that is always there.
    let _ = unsafe { SetWindowSubclass(HWND(window as *mut _), Some(whole), 0, 0) };
}

/// To be called on the thread of our windows as the browser ends. Told to stop right before it waits, winit still waits for
/// a message, and without a window there may never be another one.
pub fn wake() {
    // SAFETY: a question about this thread.
    let thread = unsafe { GetCurrentThreadId() };
    std::thread::spawn(move || {
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            // SAFETY: a message that says nothing, to a thread of ours, or none any more.
            let _ = unsafe { PostThreadMessageW(thread, WM_NULL, WPARAM(0), LPARAM(0)) };
        }
    });
}

/// Holds a process and all that it starts: they end when this is dropped, and with the browser, however that ends.
pub struct Leash(HANDLE);
// SAFETY: a handle is a number, good on every thread.
unsafe impl Send for Leash {}

impl Leash {
    pub fn on(child: &std::process::Child) -> windows::core::Result<Self> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: a new object without a name, told of a structure that lives through the call, and a running process.
        unsafe {
            let leash = Self(CreateJobObjectW(None, None)?);
            SetInformationJobObject(leash.0, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32)?;
            AssignProcessToJobObject(leash.0, HANDLE(child.as_raw_handle()))?;
            Ok(leash)
        }
    }
}

impl Drop for Leash {
    fn drop(&mut self) {
        // SAFETY: ours, and used no more.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// `%LOCALAPPDATA%\Nivium`, where everything lies that belongs to this user on this computer.
pub fn folder() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(crate::NAME)
}
