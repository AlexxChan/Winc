//! 在网页获得焦点时把 Winc 的标签快捷键送回窗口。表单输入及编辑快捷键仍由 `WebKit` 处理。

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

use crate::app::UserEvent;
use crate::keymap::{self, Action, Context};
use crate::macos::dialogs::{MOD_COMMAND, MOD_CONTROL, MOD_OPTION, MOD_SHIFT, key_equivalent_char};
use crate::macos::files::rust_string;
use crate::winc::WindowProxy;

pub(super) struct Shortcuts(Retained<AnyObject>);

impl Shortcuts {
    pub(super) fn new(view: Retained<AnyObject>, proxy: WindowProxy) -> Option<Self> {
        // SAFETY: AppKit calls the local monitor on the main thread. Borrowed event objects and
        // their properties remain live for the callback. The closure retains the view.
        unsafe {
            let block = RcBlock::new(move |event: *mut AnyObject| {
                let Some(event_ref) = event.as_ref() else {
                    return event;
                };
                let flags: usize = msg_send![event_ref, modifierFlags];
                let mods = flags & (MOD_COMMAND | MOD_CONTROL | MOD_OPTION | MOD_SHIFT);
                if mods == 0 {
                    return event;
                }
                let window: *mut AnyObject = msg_send![event_ref, window];
                let view_window: *mut AnyObject = msg_send![&*view, window];
                let Some(window_ref) = window.as_ref() else {
                    return event;
                };
                if window != view_window || !super::has_focus(&view, window_ref) {
                    return event;
                }
                let chars: *mut AnyObject = msg_send![event_ref, charactersIgnoringModifiers];
                let Some(key) = chars.as_ref().and_then(|chars| rust_string(chars)) else {
                    return event;
                };
                if let Some(action) = action_for(&key, mods)
                    && proxy.send_event(UserEvent::WebShortcut(action)).is_ok()
                {
                    return std::ptr::null_mut();
                }
                event
            });
            // NSEventTypeKeyDown = 10. The monitor copies the block and owns it until removal.
            let monitor: *mut AnyObject = msg_send![class!(NSEvent),
                addLocalMonitorForEventsMatchingMask: 1usize << 10, handler: &*block];
            Retained::retain(monitor).map(Self)
        }
    }
}

impl Drop for Shortcuts {
    fn drop(&mut self) {
        // SAFETY: This token belongs to a local event monitor installed on the main thread.
        unsafe {
            let _: () = msg_send![class!(NSEvent), removeMonitor: &*self.0];
        }
    }
}

fn action_for(key: &str, mods: usize) -> Option<Action> {
    use Action::*;
    let mut chars = key.chars();
    let key = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    keymap::current()
        .iter()
        .find_map(|binding| {
            if binding.second.is_some() || !binding.when.covers(Context::Editor) {
                return None;
            }
            let (candidate, flags) = key_equivalent_char(binding.first)?;
            (mods == flags && key.eq_ignore_ascii_case(&candidate)).then_some(binding)
        })
        .map(|binding| binding.action)
        .filter(|action| {
            matches!(
                action,
                CloseTab | NewFile | NextTab | PreviousTab | ReopenClosed | TogglePreview
            ) || action.numbered_tab().is_some()
        })
}

#[cfg(test)]
#[test]
fn web_shortcuts_keep_copy_and_paste_inside_the_page() {
    assert_eq!(action_for("w", MOD_COMMAND), Some(Action::CloseTab));
    assert_eq!(action_for("1", MOD_COMMAND), Some(Action::FocusTab1));
    assert_eq!(action_for("9", MOD_COMMAND), Some(Action::FocusTab9));
    assert_eq!(action_for("c", MOD_COMMAND), None);
    assert_eq!(action_for("v", MOD_COMMAND), None);
}
