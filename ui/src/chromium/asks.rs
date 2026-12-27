//! What pages must ask for: files (the desktop's dialog) and permissions (the UI's question).
//!
//! Answers are kept in Chromium's own profile, as its settings for the site: there they outlast the
//! browser, stay in memory for private tabs, and pages that check see the truth.

use super::{Shared, View, on_ui, protected};
use crate::downloads::safe_name;
use crate::engine::{Answer, Ask, Event, Permission, ViewId};
use crate::pick::{self, Kind, Wanted};
use cef::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;

// ---------------------------------------------------------------- files

wrap_dialog_handler! {
    pub struct PageFiles;

    impl DialogHandler {
        fn on_file_dialog(
            &self,
            _browser: Option<&mut Browser>,
            mode: FileDialogMode,
            title: Option<&CefString>,
            default_file_path: Option<&CefString>,
            accept_filters: Option<&mut CefStringList>,
            _accept_extensions: Option<&mut CefStringList>,
            accept_descriptions: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> ::std::os::raw::c_int {
            // On macOS Chromium shows the system's dialog itself.
            if cfg!(target_os = "macos") {
                return 0;
            }
            let Some(callback) = callback.map(|c| c.clone()) else { return 0 };
            let strings = |l: Option<&mut CefStringList>| -> Vec<String> {
                l.map(|l| std::mem::take(l).into_iter().filter(|s| !s.is_empty()).collect()).unwrap_or_default()
            };
            let name = default_file_path.map(|p| p.to_string()).filter(|p| !p.is_empty()).map(|p| safe_name(&p));
            let wanted = Wanted {
                kind: match mode {
                    FileDialogMode::OPEN_MULTIPLE => Kind::Files,
                    FileDialogMode::OPEN_FOLDER => Kind::Folder,
                    FileDialogMode::SAVE => Kind::Save,
                    _ => Kind::File,
                },
                title: title.map(|t| t.to_string()).unwrap_or_default(),
                name: name.unwrap_or_default(),
                accept: strings(accept_filters),
                label: strings(accept_descriptions).join(", "),
            };
            pick::pick(wanted, move |paths| {
                if paths.is_empty() {
                    return callback.cancel();
                }
                let mut list = CefStringList::new();
                for path in paths {
                    list.append(&path.to_string_lossy());
                }
                callback.cont(Some(&mut list));
            });
            1
        }
    }
}

// ---------------------------------------------------------------- permissions

type Setting = ContentSettingTypes;

/// Each permission: how Chromium asks for it, and under which setting it keeps the answer. Not here
/// is what this browser cannot do (yet): those requests are turned down without a question. Location
/// is one: Chromium finds it only through a Google service, which takes the nearby Wi-Fi networks and
/// needs a key we do not have.
const PROMPTS: [(Permission, PermissionRequestTypes, Option<Setting>); 15] = [
    (Permission::Camera, PermissionRequestTypes::CAMERA_STREAM, Some(Setting::MEDIASTREAM_CAMERA)),
    (Permission::Microphone, PermissionRequestTypes::MIC_STREAM, Some(Setting::MEDIASTREAM_MIC)),
    (Permission::CameraControl, PermissionRequestTypes::CAMERA_PAN_TILT_ZOOM, Some(Setting::CAMERA_PAN_TILT_ZOOM)),
    (Permission::Notifications, PermissionRequestTypes::NOTIFICATIONS, Some(Setting::NOTIFICATIONS)),
    (Permission::Clipboard, PermissionRequestTypes::CLIPBOARD, Some(Setting::CLIPBOARD_READ_WRITE)),
    (Permission::Midi, PermissionRequestTypes::MIDI_SYSEX, Some(Setting::MIDI_SYSEX)),
    (Permission::Idle, PermissionRequestTypes::IDLE_DETECTION, Some(Setting::IDLE_DETECTION)),
    (Permission::Fonts, PermissionRequestTypes::LOCAL_FONTS, Some(Setting::LOCAL_FONTS)),
    (Permission::Downloads, PermissionRequestTypes::MULTIPLE_DOWNLOADS, Some(Setting::AUTOMATIC_DOWNLOADS)),
    (Permission::Screens, PermissionRequestTypes::WINDOW_MANAGEMENT, Some(Setting::WINDOW_MANAGEMENT)),
    (Permission::LocalNetwork, PermissionRequestTypes::LOCAL_NETWORK, Some(Setting::LOCAL_NETWORK)),
    (Permission::ThisComputer, PermissionRequestTypes::LOOPBACK_NETWORK, Some(Setting::LOOPBACK_NETWORK)),
    (Permission::Embedded, PermissionRequestTypes::STORAGE_ACCESS, Some(Setting::STORAGE_ACCESS)),
    (Permission::Files, PermissionRequestTypes::FILE_SYSTEM_ACCESS, None),
    (Permission::Storage, PermissionRequestTypes::DISK_QUOTA, None),
];

/// A question waiting for its answer.
pub struct Pending {
    id: u64,
    view: ViewId,
    reply: Reply,
}

enum Reply {
    /// Chromium's prompt, with its number.
    Prompt(u64, PermissionPromptCallback),
    /// Camera, microphone or screen: CEF leaves remembering the answer to us.
    Media { callback: MediaAccessCallback, wanted: u32, settings: Vec<Setting>, context: RequestContext, origin: String },
}

wrap_permission_handler! {
    pub struct PagePermissions {
        view: ViewId,
        shared: Arc<Shared>,
    }

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> ::std::os::raw::c_int {
            use MediaAccessPermissionTypes as M;
            let (Some(origin), Some(callback)) = (requesting_origin, callback) else { return 0 };
            let Some(context) = browser.and_then(|b| b.host()).and_then(|h| h.request_context()) else { return 0 };
            let asked = |t: M| requested_permissions & t.get_raw() as u32 != 0;
            let mut wishes = vec![];
            let mut settings = vec![];
            for (bit, permission, setting) in [
                (M::DEVICE_VIDEO_CAPTURE, Permission::Camera, Setting::MEDIASTREAM_CAMERA),
                (M::DEVICE_AUDIO_CAPTURE, Permission::Microphone, Setting::MEDIASTREAM_MIC),
            ] {
                if asked(bit) {
                    match context.content_setting(Some(origin), Some(origin), setting) {
                        ContentSettingValues::ALLOW => {}
                        ContentSettingValues::BLOCK => {
                            callback.cancel();
                            return 1;
                        }
                        _ => {
                            wishes.push(permission);
                            settings.push(setting);
                        }
                    }
                }
            }
            // Asked every time: what is on the screen changes.
            if asked(M::DESKTOP_VIDEO_CAPTURE) || asked(M::DESKTOP_AUDIO_CAPTURE) {
                wishes.push(Permission::ShareScreen);
            }
            if wishes.is_empty() {
                callback.cont(requested_permissions);
                return 1;
            }
            let reply = Reply::Media { callback: callback.clone(), wanted: requested_permissions, settings, context, origin: origin.to_string() };
            self.shared.ask(self.view, &origin.to_string(), wishes, reply);
            1
        }

        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            prompt_id: u64,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> ::std::os::raw::c_int {
            let (Some(origin), Some(callback)) = (requesting_origin, callback) else { return 0 };
            let wishes: Vec<_> = PROMPTS.iter().filter(|p| requested_permissions & p.1.get_raw() as u32 != 0).map(|p| p.0).collect();
            if wishes.is_empty() {
                callback.cont(PermissionRequestResult::DISMISS);
            } else {
                self.shared.ask(self.view, &origin.to_string(), wishes, Reply::Prompt(prompt_id, callback.clone()));
            }
            1
        }

        // Answered, or the page has gone.
        fn on_dismiss_permission_prompt(&self, _browser: Option<&mut Browser>, prompt_id: u64, _result: PermissionRequestResult) {
            self.shared.drop_asks(|p| matches!(p.reply, Reply::Prompt(id, _) if id == prompt_id));
        }
    }
}

impl Shared {
    fn ask(&self, view: ViewId, origin: &str, wishes: Vec<Permission>, reply: Reply) {
        let id = self.next_ask.fetch_add(1, Ordering::Relaxed);
        self.asks.lock().unwrap().push(Pending { id, view, reply });
        let site = url::Url::parse(origin).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| origin.to_owned());
        self.send(view, Event::Ask(Ask { id, site, wishes, quiet: false, instead: None }));
    }

    fn drop_asks(&self, which: impl Fn(&Pending) -> bool) {
        let gone: Vec<Pending> = self.asks.lock().unwrap().extract_if(.., |p| which(p)).collect();
        for p in gone {
            self.send(p.view, Event::AskOver(p.id));
        }
    }

    /// The page that asked for the camera, the microphone or the screen has gone. (Chromium itself
    /// ends its prompts.)
    pub fn page_left(&self, view: ViewId) {
        self.drop_asks(|p| p.view == view && matches!(p.reply, Reply::Media { .. }));
    }

    pub fn answer(self: &Arc<Self>, view: ViewId, id: u64, answer: Answer) {
        if id == Ask::PROTECTED {
            self.decide_protected(view, Some(answer == Answer::Allow));
            return;
        }
        let Some(pending) = self.asks.lock().unwrap().extract_if(.., |p| p.id == id).next() else { return };
        let shared = self.clone();
        on_ui(move || {
            match pending.reply {
                Reply::Prompt(_, callback) => callback.cont(match answer {
                    Answer::Allow => PermissionRequestResult::ACCEPT,
                    Answer::Block => PermissionRequestResult::DENY,
                    Answer::NotNow => PermissionRequestResult::DISMISS,
                }),
                Reply::Media { callback, wanted, settings, context, origin } => {
                    let value = match answer {
                        Answer::Allow => Some(ContentSettingValues::ALLOW),
                        Answer::Block => Some(ContentSettingValues::BLOCK),
                        Answer::NotNow => None,
                    };
                    if let Some(value) = value {
                        let origin = origin.as_str().into();
                        for setting in settings {
                            context.set_content_setting(Some(&origin), Some(&origin), setting, value);
                        }
                    }
                    if answer == Answer::Allow { callback.cont(wanted) } else { callback.cancel() }
                }
            }
            // Once Chromium has noted it.
            on_ui(move || shared.tell_permissions(view));
        });
    }

    /// The user's answer for the site in the tab, or none any more (`protected.rs`). It counts at once.
    fn decide_protected(self: &Arc<Self>, view: ViewId, answer: Option<bool>) {
        let page = self.views.lock().unwrap().get(&view).map(|v| (v.page.clone(), v.private));
        if let Some((url, private)) = page {
            protected::decide(&url, private, answer);
        }
        let shared = self.clone();
        on_ui(move || shared.tell_permissions(view));
    }

    /// Back to asking.
    pub fn forget_permission(self: &Arc<Self>, view: ViewId, permission: Permission) {
        if permission == Permission::Protected {
            self.decide_protected(view, None);
            return;
        }
        let shared = self.clone();
        on_ui(move || {
            let setting = PROMPTS.iter().find(|p| p.0 == permission).and_then(|p| p.2);
            if let (Some(setting), Some((context, url))) = (setting, shared.context_of(view)) {
                context.set_content_setting(Some(&url), Some(&url), setting, ContentSettingValues::DEFAULT);
            }
            shared.tell_permissions(view);
        });
    }

    fn context_of(&self, view: ViewId) -> Option<(RequestContext, CefString)> {
        let browser = self.views.lock().unwrap().get(&view)?.browser.clone()?;
        Some((browser.host()?.request_context()?, CefString::from(&browser.main_frame()?.url())))
    }

    /// Tells the UI which permissions the tab's site has been given or refused. On CEF's UI thread.
    pub fn tell_permissions(&self, view: ViewId) {
        let Some((context, url)) = self.context_of(view) else { return };
        let mut decided: Vec<(Permission, bool)> = PROMPTS
            .iter()
            .filter_map(|(permission, _, setting)| {
                let value = context.content_setting(Some(&url), Some(&url), (*setting)?);
                let usual = context.content_setting(None, None, (*setting)?);
                match value {
                    _ if value == usual => None,
                    ContentSettingValues::ALLOW => Some((*permission, true)),
                    ContentSettingValues::BLOCK => Some((*permission, false)),
                    _ => None,
                }
            })
            .collect();
        let mut views = self.views.lock().unwrap();
        let Some(v): Option<&mut View> = views.get_mut(&view) else { return };
        decided.extend(protected::answered(&url.to_string(), v.private).map(|yes| (Permission::Protected, yes)));
        if v.permissions != decided {
            v.permissions.clone_from(&decided);
            self.send(view, Event::Permissions(decided));
        }
    }
}
