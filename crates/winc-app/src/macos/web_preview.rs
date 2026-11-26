//! 系统网页视图。首次预览才加载 WebKit，视图直接作为编辑区域上的 `AppKit` 子视图。

use std::path::Path;
use std::sync::OnceLock;

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use winc_render::Rect;
use winit::window::Window;

use super::{files::ns_string, ns_view};
use crate::winc::WindowProxy;

mod navigation;
mod shortcuts;

/// 只接受有主机名的 HTTP(S) 地址，供链接文件和剪贴板共用。
pub(crate) fn valid_url(text: &str) -> bool {
    if text.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((scheme, rest)) = text.split_once("://") else {
        return false;
    };
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || rest.starts_with(['/', '\\'])
        || rest.is_empty()
    {
        return false;
    }
    autoreleasepool(|_| {
        let Some(text) = ns_string(text) else {
            return false;
        };
        // SAFETY: NSString 和其构造出的 NSURL 只在当前自动释放池内使用。NSURL 可能为空。
        unsafe {
            let url: *mut AnyObject = msg_send![class!(NSURL), URLWithString: &*text];
            let Some(url) = url.as_ref() else {
                return false;
            };
            let host: *mut AnyObject = msg_send![url, host];
            let user: *mut AnyObject = msg_send![url, user];
            let password: *mut AnyObject = msg_send![url, password];
            let Some(host) = host.as_ref() else {
                return false;
            };
            let len: usize = msg_send![host, length];
            len > 0 && user.is_null() && password.is_null()
        }
    })
}

/// 一个窗口拥有的网页视图。所有操作及析构都在窗口的主线程上执行。
pub(crate) struct WebView {
    view: Retained<AnyObject>,
    _shortcuts: Option<shortcuts::Shortcuts>,
    delegate: Option<navigation::Delegate>,
    area: Rect,
    hidden: bool,
}

impl WebView {
    /// 加载系统框架并把视图挂在 Winit 窗口的内容视图上。
    pub(crate) fn new(window: &Window, proxy: Option<&WindowProxy>) -> Option<Self> {
        static LOADED: OnceLock<()> = OnceLock::new();
        if LOADED.get().is_none() {
            let loaded = {
                // SAFETY: 固定的系统框架路径以 NUL 结尾。框架在进程退出前保持装载，供 ObjC 类使用。
                unsafe {
                    let path = c"/System/Library/Frameworks/WebKit.framework/WebKit";
                    !libc::dlopen(path.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL).is_null()
                }
            };
            if !loaded {
                return None;
            }
            let _ = LOADED.set(());
        }
        let parent = ns_view(window)?;
        let class = AnyClass::get(c"WKWebView")?;
        // SAFETY: 在 AppKit 主线程上创建 WKWebView。`initWithFrame:` 使用默认的持久化网站数据存储。
        // `alloc`/`init` 返回的对象由 Retained 接管，父视图额外持有一份引用。
        let view = unsafe {
            let allocated: *mut AnyObject = msg_send![class, alloc];
            let view: *mut AnyObject = msg_send![allocated, initWithFrame: CGRect::ZERO];
            let view = Retained::from_raw(view)?;
            let _: () = msg_send![&*view, setHidden: Bool::YES];
            let _: () = msg_send![parent, addSubview: &*view];
            view
        };
        let delegate = proxy.and_then(|proxy| navigation::Delegate::new(&view, proxy.clone()));
        Some(Self {
            delegate,
            _shortcuts: proxy
                .and_then(|proxy| shortcuts::Shortcuts::new(view.clone(), proxy.clone())),
            view,
            area: Rect::default(),
            hidden: true,
        })
    }

    /// 呈现当前窗格的网页，可在菜单和浮层盖住编辑区时暂时隐藏。
    pub(crate) fn place(&mut self, window: &Window, area: Rect, hidden: bool) {
        let Some(parent) = ns_view(window) else {
            return;
        };
        // SAFETY: 视图属于当前主线程，`parent` 是 OS 窗口的 NSView。CGRect 使用 AppKit 点坐标。
        unsafe {
            if self.area != area || self.hidden != hidden {
                let bounds: CGRect = msg_send![parent, bounds];
                let flipped: Bool = msg_send![parent, isFlipped];
                let y = if flipped.as_bool() {
                    area.y
                } else {
                    bounds.size.height as f32 - area.bottom()
                };
                let frame = CGRect::new(
                    CGPoint::new(
                        bounds.origin.x + f64::from(area.x),
                        bounds.origin.y + f64::from(y),
                    ),
                    CGSize::new(f64::from(area.w), f64::from(area.h)),
                );
                let _: () = msg_send![&*self.view, setFrame: frame];
                self.area = area;
            }
            if self.hidden != hidden {
                if hidden {
                    self.restore_focus();
                }
                let _: () = msg_send![&*self.view, setHidden: Bool::new(hidden)];
                self.hidden = hidden;
            }
        }
    }

    /// 网页失去焦点时让原窗口视图重新接收按键。
    fn restore_focus(&self) {
        // SAFETY: 所有对象属于主线程；视图的窗口、响应者和父视图都可能为空，使用前已判空。
        unsafe {
            let window: *mut AnyObject = msg_send![&*self.view, window];
            let Some(window) = window.as_ref() else {
                return;
            };
            if has_focus(&self.view, window) {
                let parent: *mut AnyObject = msg_send![&*self.view, superview];
                if let Some(parent) = parent.as_ref() {
                    let _: Bool = msg_send![window, makeFirstResponder: parent];
                }
            }
        }
    }

    pub(crate) fn id(&self) -> Option<u64> {
        self.delegate.as_ref().map(navigation::Delegate::id)
    }

    pub(crate) fn navigation_matches(&self, serial: u64) -> bool {
        self.delegate.as_ref().is_some_and(|d| d.matches(serial))
    }

    /// 重新加载当前网页，包括网页内跳转后的地址。
    pub(crate) fn reload(&self) -> Option<()> {
        if let Some(delegate) = &self.delegate {
            delegate.invalidate();
        }
        // SAFETY: 视图属于主线程；reload 返回空指针时没有可重新加载的导航。
        unsafe {
            let navigation: *mut AnyObject = msg_send![&*self.view, reload];
            navigation.as_ref()?;
        }
        Some(())
    }

    /// 从磁盘加载网页，授予网页所在目录的读取范围以加载同目录资源。
    pub(crate) fn load_file(&self, path: &Path) -> Option<()> {
        if let Some(delegate) = &self.delegate {
            delegate.invalidate();
        }
        autoreleasepool(|_| {
            let file = ns_string(path.to_str()?)?;
            let dir = ns_string(path.parent()?.to_str()?)?;
            // SAFETY: Foundation 接收有效的 NSString；两个 NSURL 和视图在此次导航调用中有效。
            unsafe {
                let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: &*file];
                let root: *mut AnyObject =
                    msg_send![class!(NSURL), fileURLWithPath: &*dir, isDirectory: Bool::YES];
                let navigation: *mut AnyObject = msg_send![
                    &*self.view,
                    loadFileURL: url.as_ref()?,
                    allowingReadAccessToURL: root.as_ref()?
                ];
                navigation.as_ref()?;
            }
            Some(())
        })
    }

    /// 从已验证的 HTTP(S) 地址导航。
    pub(crate) fn load_url(&self, url: &str) -> Option<()> {
        if let Some(delegate) = &self.delegate {
            delegate.invalidate();
        }
        autoreleasepool(|_| {
            let url = ns_string(url)?;
            // SAFETY: NSURL 和 NSURLRequest 都在此自动释放池内生存；判空后把请求交给 WebKit。
            unsafe {
                let url: *mut AnyObject = msg_send![class!(NSURL), URLWithString: &*url];
                let request: *mut AnyObject =
                    msg_send![class!(NSURLRequest), requestWithURL: url.as_ref()?];
                let navigation: *mut AnyObject =
                    msg_send![&*self.view, loadRequest: request.as_ref()?];
                navigation.as_ref()?;
            }
            Some(())
        })
    }
}

/// The view and window must be live `AppKit` objects on the main thread.
unsafe fn has_focus(view: &AnyObject, window: &AnyObject) -> bool {
    // SAFETY: The caller supplies live AppKit objects. Test the responder's class before using NSView methods.
    unsafe {
        let responder: *mut AnyObject = msg_send![window, firstResponder];
        let Some(responder) = responder.as_ref() else {
            return false;
        };
        let is_view: Bool = msg_send![responder, isKindOfClass: class!(NSView)];
        if !is_view.as_bool() {
            return false;
        }
        let inside: Bool = msg_send![responder, isDescendantOf: view];
        inside.as_bool()
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        self.restore_focus();
        // SAFETY: 此视图仍由 Retained 持有，在创建它的 AppKit 主线程停止加载并从父视图移除。
        unsafe {
            let nil: *mut AnyObject = std::ptr::null_mut();
            let _: () = msg_send![&*self.view, setNavigationDelegate: nil];
            let _: () = msg_send![&*self.view, stopLoading];
            let _: () = msg_send![&*self.view, removeFromSuperview];
        }
    }
}
