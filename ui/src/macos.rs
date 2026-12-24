//! What the program asks of macOS besides showing pages: its appearance settings, its file dialog and
//! its Keychain.

use crate::pick::{Kind, Wanted};
use block2::RcBlock;
use iced::futures::Stream;
use iced::futures::channel::mpsc;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSModalResponse, NSModalResponseOK, NSOpenPanel, NSSavePanel, NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
use objc2_foundation::{NSArray, NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNotificationName, NSOperationQueue, NSString, NSUserDefaults, ns_string};
use std::cell::Cell;
use std::path::PathBuf;
use std::ptr::NonNull;

/// A setting, now and whenever this is announced, for as long as the program runs.
fn watch(center: &NSNotificationCenter, name: &NSNotificationName, read: fn() -> bool) -> mpsc::UnboundedReceiver<bool> {
    let (to, from) = mpsc::unbounded();
    let _ = to.unbounded_send(read());
    let told = RcBlock::new(move |_: NonNull<NSNotification>| {
        let _ = to.unbounded_send(read());
    });
    // SAFETY: the block only sends on a channel and reads a setting; it runs on the main thread.
    let observer = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, Some(&NSOperationQueue::mainQueue()), &told) };
    std::mem::forget(observer);
    from
}

/// Whether the system is dark.
pub fn dark() -> impl Stream<Item = bool> {
    // Not the application's own appearance: the window library may set that.
    fn read() -> bool {
        NSUserDefaults::standardUserDefaults().stringForKey(ns_string!("AppleInterfaceStyle")).is_some_and(|s| s.to_string() == "Dark")
    }
    watch(&NSDistributedNotificationCenter::defaultCenter(), ns_string!("AppleInterfaceThemeChangedNotification"), read)
}

/// Whether the system asks programs to move less.
pub fn less_motion() -> impl Stream<Item = bool> {
    fn read() -> bool {
        NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }
    // SAFETY: a constant of the system's.
    let name = unsafe { NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification };
    watch(&NSWorkspace::sharedWorkspace().notificationCenter(), name, read)
}

/// Shows the system's file dialog, on the window in use; `done` gets what was picked, nothing if it was
/// cancelled. From any thread.
pub fn pick(wanted: Wanted, done: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
    // From the run loop, not from inside one of the window library's handlers.
    let once = Cell::new(Some((wanted, done)));
    let show = RcBlock::new(move || {
        if let (Some(main), Some((wanted, done))) = (MainThreadMarker::new(), once.take()) {
            ask(main, wanted, done);
        }
    });
    // SAFETY: what the block holds may go to another thread, and it runs once, on the main one.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&show) };
}

fn ask(main: MainThreadMarker, wanted: Wanted, done: impl FnOnce(Vec<PathBuf>) + 'static) {
    let open = (wanted.kind != Kind::Save).then(|| NSOpenPanel::openPanel(main));
    let panel: Retained<NSSavePanel> = match &open {
        Some(open) => {
            open.setCanChooseFiles(wanted.kind != Kind::Folder);
            open.setCanChooseDirectories(wanted.kind == Kind::Folder);
            open.setAllowsMultipleSelection(wanted.kind == Kind::Files);
            Retained::into_super(open.clone())
        }
        None => NSSavePanel::savePanel(main),
    };
    if !wanted.title.is_empty() {
        panel.setMessage(Some(&NSString::from_str(&wanted.title)));
    }
    if !wanted.name.is_empty() {
        panel.setNameFieldStringValue(&NSString::from_str(&wanted.name));
    }
    if let Some(types) = types(&wanted.accept).filter(|_| wanted.kind != Kind::Folder) {
        let types: Vec<_> = types.iter().map(|t| NSString::from_str(t)).collect();
        // Its successor wants type objects, of which this makes the same ones.
        #[allow(deprecated)]
        panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&types)));
    }
    let (done, shown) = (Cell::new(Some(done)), panel.clone());
    let answer = RcBlock::new(move |response: NSModalResponse| {
        let picked = match (&open, response == NSModalResponseOK) {
            (_, false) => vec![],
            (Some(open), _) => open.URLs().iter().filter_map(|u| u.path()).collect(),
            (None, _) => shown.URL().and_then(|u| u.path()).into_iter().collect(),
        };
        if let Some(done) = done.take() {
            done(picked.iter().map(|p| PathBuf::from(p.to_string())).collect());
        }
    });
    match NSApplication::sharedApplication(main).keyWindow() {
        Some(window) => panel.beginSheetModalForWindow_completionHandler(&window, &answer),
        None => panel.beginWithCompletionHandler(&answer),
    }
}

/// What a page accepts, as macOS names it. `None`: anything, also if one of them has no such name (the
/// dialog has no way around its filter).
fn types(accept: &[String]) -> Option<Vec<&str>> {
    let types: Option<Vec<&str>> = accept
        .iter()
        .map(|a| match a.as_str() {
            "image/*" => Some("public.image"),
            "audio/*" => Some("public.audio"),
            "video/*" => Some("public.movie"),
            "text/*" => Some("public.text"),
            a => a.strip_prefix('.'),
        })
        .collect();
    types.filter(|t| !t.is_empty())
}

/// A secret from the user's Keychain. macOS asks the user, unless this very program has put it there (a
/// new build is another program to it, as long as those are not signed). It waits for the answer.
pub fn secret(service: &str, account: &str) -> Result<Option<Vec<u8>>, security_framework::base::Error> {
    /// `errSecItemNotFound`
    const NONE: i32 = -25300;
    match security_framework::passwords::get_generic_password(service, account) {
        Ok(secret) => Ok(Some(secret)),
        Err(e) if e.code() == NONE => Ok(None),
        Err(e) => Err(e),
    }
}

pub use security_framework::passwords::set_generic_password as keep_secret;

#[cfg(test)]
mod tests {
    #[test]
    fn file_types() {
        let types = |a: &[&str]| super::types(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>()).map(|t| t.join(" "));
        assert_eq!(types(&["image/*", ".pdf"]).as_deref(), Some("public.image pdf"));
        assert_eq!(types(&["image/*", "application/x-unheard-of"]), None);
        assert_eq!(types(&[]), None);
    }
}
