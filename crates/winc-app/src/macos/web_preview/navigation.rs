//! `WebKit` 导航事件：跟踪当前导航，并把进程退出和加载失败送回所属窗口。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};

use crate::app::UserEvent;
use crate::winc::WindowProxy;

struct State {
    id: u64,
    proxy: WindowProxy,
    navigation: usize,
    serial: u64,
}

thread_local! {
    static STATES: RefCell<HashMap<usize, State>> = RefCell::new(HashMap::new());
}
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub(super) struct Delegate {
    object: Retained<AnyObject>,
    id: u64,
}

impl Delegate {
    pub(super) fn new(view: &AnyObject, proxy: WindowProxy) -> Option<Self> {
        // SAFETY: 在主线程创建并持有委托；WKWebView 的 navigationDelegate 是弱引用。
        unsafe {
            let object: Retained<AnyObject> = msg_send![delegate_class()?, new];
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            STATES.with_borrow_mut(|states| {
                states.insert(
                    Retained::as_ptr(&object) as usize,
                    State {
                        id,
                        proxy,
                        navigation: 0,
                        serial: 0,
                    },
                );
            });
            let _: () = msg_send![view, setNavigationDelegate: &*object];
            Some(Self { object, id })
        }
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    /// 使已经排队的旧导航事件失效，等待 `WebKit` 报告新导航。
    pub(super) fn invalidate(&self) {
        STATES.with_borrow_mut(|states| {
            if let Some(state) = states.get_mut(&(Retained::as_ptr(&self.object) as usize)) {
                state.navigation = 0;
                state.serial = state.serial.wrapping_add(1);
            }
        });
    }

    pub(super) fn matches(&self, serial: u64) -> bool {
        STATES.with_borrow(|states| {
            states
                .get(&(Retained::as_ptr(&self.object) as usize))
                .is_some_and(|state| state.serial == serial)
        })
    }
}

impl Drop for Delegate {
    fn drop(&mut self) {
        STATES.with_borrow_mut(|states| {
            states.remove(&(Retained::as_ptr(&self.object) as usize));
        });
    }
}

fn delegate_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"WincWebNavigationDelegate", class!(NSObject))?;
        type Two = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject);
        type Three = extern "C-unwind" fn(
            *mut AnyObject,
            Sel,
            *mut AnyObject,
            *mut AnyObject,
            *mut AnyObject,
        );
        type One = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);
        // SAFETY: 每个函数的参数与 WKNavigationDelegate 对应方法的签名一致。
        unsafe {
            builder.add_method(sel!(webView:didStartProvisionalNavigation:), started as Two);
            builder.add_method(
                sel!(webView:didFailProvisionalNavigation:withError:),
                failed as Three,
            );
            builder.add_method(sel!(webView:didFailNavigation:withError:), failed as Three);
            builder.add_method(
                sel!(webViewWebContentProcessDidTerminate:),
                terminated as One,
            );
        }
        Some(builder.register())
    })
}

extern "C-unwind" fn started(
    this: *mut AnyObject,
    _: Sel,
    _: *mut AnyObject,
    navigation: *mut AnyObject,
) {
    STATES.with_borrow_mut(|states| {
        if let Some(state) = states.get_mut(&(this as usize)) {
            state.navigation = navigation as usize;
            state.serial = state.serial.wrapping_add(1);
        }
    });
}

extern "C-unwind" fn failed(
    this: *mut AnyObject,
    _: Sel,
    _: *mut AnyObject,
    navigation: *mut AnyObject,
    error: *mut AnyObject,
) {
    // SAFETY: WebKit 在回调期间提供有效 NSError；-999 是主动取消的导航。
    if unsafe {
        error.as_ref().is_some_and(|error| {
            let code: isize = msg_send![error, code];
            code == -999
        })
    } {
        return;
    }
    STATES.with_borrow(|states| {
        if let Some(state) = states
            .get(&(this as usize))
            .filter(|s| s.navigation == navigation as usize)
        {
            let _ = state
                .proxy
                .send_event(UserEvent::WebPreviewFailed(state.id, state.serial));
        }
    });
}

extern "C-unwind" fn terminated(this: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    STATES.with_borrow(|states| {
        if let Some(state) = states.get(&(this as usize)) {
            let _ = state
                .proxy
                .send_event(UserEvent::WebPreviewTerminated(state.id, state.serial));
        }
    });
}
