//! 网页标签沿用编辑器文档和工作区文件树。只有当前标签使用系统网页视图。

use std::collections::HashSet;
use std::path::Path;

use winc_editor::{Document, DocumentId, EntryKind, PreviewMode};
use winc_i18n::t;

use crate::app::git::form::{FormDialog, FormKind, FormPlan};
use crate::app::git::question::{QuestionInput, QuestionView};
use crate::app::{App, Focus, TextField};
use crate::layout::DialogPart;
use crate::macos::web_preview::{WebView, valid_url};
use crate::winc::WindowProxy;

/// 一个链接只需一行 URL 和可选的 `InternetShortcut` 节标题，限制读取量。
const MAX_LINK_BYTES: usize = 8192;
const LINK_PREFIX: &str = "[InternetShortcut]\nURL=";

/// 记录哪些文档用网页方式显示，以及当前窗口唯一的网页视图。
#[derive(Default)]
pub(crate) struct Browser {
    tabs: HashSet<DocumentId>,
    count: usize,
    view: Option<WebView>,
    loaded: Option<(DocumentId, u64)>,
    failed: bool,
    recovery_key: Option<(DocumentId, u64)>,
}

impl Browser {
    /// 内容进程崩溃后，每个文档版本只自动重建一次。
    fn process_terminated(&mut self) {
        self.view = None;
        if self.recovery_key != self.loaded {
            self.recovery_key = self.loaded;
            self.loaded = None;
            self.failed = false;
        } else {
            self.failed = true;
        }
    }
}

fn is_link(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("url"))
}

fn page(doc: &Document) -> Option<&Path> {
    let path = doc.path.as_deref()?;
    if doc.unsupported.is_some() || doc.title.is_some() || doc.diff.is_some() {
        return None;
    }
    let ext = path.extension()?.to_str()?;
    if !is_link(path)
        && !super::PAGE_EXTENSIONS
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    {
        return None;
    }
    (!winc_backend::is_remote(path)).then_some(path)
}

/// 取标准 .url 文件的 URL，也接受只包含一行网址的链接文件。
fn link_url(text: &str) -> Option<&str> {
    let text = text.trim_start_matches('\u{feff}').trim();
    if let Some(url) = text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        key.trim().eq_ignore_ascii_case("URL").then(|| value.trim())
    }) {
        return valid_url(url).then_some(url);
    }
    valid_url(text).then_some(text)
}

impl App {
    /// 切换网页来源和网页视图，供标签栏与切换预览命令共用。
    pub(crate) fn browser_toggle_mode(&self) -> Option<PreviewMode> {
        let doc = self.editor.active()?;
        page(doc)?;
        Some(if self.preview.web.tabs.contains(&doc.id) {
            PreviewMode::Source
        } else {
            PreviewMode::Preview
        })
    }

    /// 当前窗格在显示网页时，底层编辑区停止绘制和编辑源码。
    pub(crate) fn browser_active(&self) -> bool {
        let tabs = &self.preview.web.tabs;
        !tabs.is_empty()
            && self
                .editor
                .active()
                .is_some_and(|d| tabs.contains(&d.id) && page(d).is_some())
    }

    /// 当前网页无法打开时显示一条就地提示。
    pub(crate) fn browser_failed(&self) -> bool {
        self.preview.web.failed
            && self.editor.active().map(|d| d.id) == self.preview.web.loaded.map(|p| p.0)
    }

    /// 判断指定页签是否正在使用网页预览。
    pub(in crate::app) fn browser_tab(&self, id: DocumentId) -> bool {
        self.preview.web.tabs.contains(&id)
            && self
                .editor
                .document(id)
                .is_some_and(|doc| page(doc).is_some())
    }

    /// 刷新右键选中的网页；后台网页当前没有视图，激活后从来源加载。
    pub(in crate::app) fn browser_refresh(&mut self, id: DocumentId) {
        if !self.browser_tab(id) {
            return;
        }
        let Some(index) = self.editor.index_of(id) else {
            return;
        };
        let active = self.editor.active().is_some_and(|doc| doc.id == id);
        self.activate_tab(index);
        let web = &mut self.preview.web;
        web.recovery_key = None;
        if !active || web.view.as_ref().and_then(WebView::reload).is_none() {
            web.view = None;
            web.loaded = None;
        }
        web.failed = false;
        self.request_redraw();
    }

    pub(in crate::app) fn browser_navigation_failed(&mut self, id: u64, serial: u64) {
        let web = &mut self.preview.web;
        if web
            .view
            .as_ref()
            .is_some_and(|view| view.id() == Some(id) && view.navigation_matches(serial))
        {
            web.failed = true;
            self.request_redraw();
        }
    }

    /// 每个文档版本至多自动重建一次，避免网页持续崩溃时无限重试。
    pub(in crate::app) fn browser_process_terminated(&mut self, id: u64, serial: u64) {
        let web = &mut self.preview.web;
        if !web
            .view
            .as_ref()
            .is_some_and(|view| view.id() == Some(id) && view.navigation_matches(serial))
        {
            return;
        }
        web.process_terminated();
        self.request_redraw();
    }

    /// 对打开的链接文件默认启用网页视图，恢复的会话只恢复文件标签。
    pub(crate) fn preview_new_web_link(&mut self) {
        // 预览标签替换时总数可能不变，不能仅靠文档数量变化清理已关闭的标签。
        self.preview
            .web
            .tabs
            .retain(|&id| self.editor.index_of(id).is_some());
        if let Some(doc) = self
            .editor
            .active()
            .filter(|doc| page(doc).is_some_and(is_link))
        {
            self.preview.web.tabs.insert(doc.id);
        }
    }

    pub(in crate::app) fn set_browser_mode(&mut self, mode: PreviewMode) -> bool {
        let Some(doc) = self.editor.active().filter(|doc| page(doc).is_some()) else {
            return false;
        };
        match mode {
            PreviewMode::Source => {
                self.preview.web.tabs.remove(&doc.id);
            }
            PreviewMode::Split | PreviewMode::Preview => {
                self.preview.web.tabs.insert(doc.id);
            }
        }
        self.focus = Focus::Editor;
        self.request_redraw();
        true
    }

    /// 在打开表单时确定目标目录，提交时再验证并写入文件。
    pub(in crate::app) fn open_web_link_dialog(&mut self) {
        let Some(dir) = self.editor.workspace.as_ref().map(|ws| ws.target_dir()) else {
            self.flash(t!("workspace-open-folder-first"));
            return;
        };
        self.show_form_dialog(
            FormKind::NewWebLink(dir),
            TextField::default(),
            DialogPart::Branch,
        );
        if let Some(dialog) = &mut self.overlays.form_dialog {
            dialog.second = TextField::default();
        }
    }

    pub(in crate::app) fn submit_web_link(&mut self) {
        let Some(dialog) = &self.overlays.form_dialog else {
            return;
        };
        let FormKind::NewWebLink(dir) = &dialog.kind else {
            return;
        };
        let Some(root) = self.folder_root(dir) else {
            return;
        };
        let name = dialog.name.text().trim();
        let url = dialog.second.text().trim();
        let problem = if !valid_link_name(name) {
            Some(t!("workspace-tree-invalid-name"))
        } else if url.len() > MAX_LINK_BYTES - LINK_PREFIX.len() - 1 || !valid_url(url) {
            Some(t!("preview-web-invalid-link"))
        } else {
            None
        };
        let result = if let Some(problem) = problem {
            Err(problem.to_owned())
        } else {
            let name = if is_link(Path::new(name)) {
                name.to_owned()
            } else {
                format!("{name}.url")
            };
            let contents = format!("{LINK_PREFIX}{url}\n");
            winc_editor::create_at(&root, dir, &name, EntryKind::File, contents.as_bytes())
                .map_err(|error| error.to_string())
        };
        match result {
            Ok(path) => {
                self.close_form_dialog();
                if let Some(ws) = &mut self.editor.workspace {
                    ws.created(&path);
                    if let Some(index) = ws.selected {
                        self.scroll_tree_to(index, false);
                    }
                }
                self.picker_touched(vec![path.clone()]);
                self.open_path(&path);
            }
            Err(error) => {
                if let Some(dialog) = &mut self.overlays.form_dialog {
                    dialog.error = Some(error);
                }
                self.request_redraw();
            }
        }
    }

    /// 随当前文档和编辑区同步原生视图。普通编辑阶段直接返回。
    pub(in crate::app) fn sync_web_preview(&mut self) {
        let web = &mut self.preview.web;
        if web.tabs.is_empty() && web.view.is_none() && web.loaded.is_none() {
            return;
        }
        let count = self.editor.documents.len();
        if web.count != count {
            web.count = count;
            web.tabs.retain(|&id| self.editor.index_of(id).is_some());
        }
        let Some((doc, path)) = self.editor.active().and_then(|doc| {
            if !web.tabs.contains(&doc.id) || doc.is_pending() {
                return None;
            }
            Some((doc, page(doc)?))
        }) else {
            web.view = None;
            web.loaded = None;
            web.failed = false;
            return;
        };
        let Some(window) = &self.window.handle else {
            return;
        };
        let area = self.layout.editor;
        let hidden = area.w < 1.0
            || area.h < 1.0
            || self.settings.open
            || self.settings.motion.is_some()
            || self.overlays.context_menu.is_some()
            || self.overlays.form_dialog.is_some()
            || self.overlays.alert.is_some()
            || self.layout.picker.h > 0.0
            || self.layout.search.h > 0.0
            || self.panels.name_input.is_some();
        let key = (doc.id, doc.revision);
        if web.recovery_key.is_some_and(|previous| previous != key) {
            web.recovery_key = None;
        }
        if web.loaded != Some(key) {
            if hidden {
                if let Some(view) = &mut web.view {
                    view.place(window, area, true);
                }
                return;
            }
            web.loaded = Some(key);
            let result = if is_link(path) {
                doc.text()
                    .rope()
                    .filter(|text| text.len_bytes() <= MAX_LINK_BYTES)
                    .and_then(|text| {
                        let text = text.to_string();
                        let url = link_url(&text)?;
                        get_view(&mut web.view, window, self.link.proxy.as_ref())?.load_url(url)
                    })
            } else {
                get_view(&mut web.view, window, self.link.proxy.as_ref())
                    .and_then(|view| view.load_file(path))
            };
            web.failed = result.is_none();
            if web.failed {
                web.view = None;
            }
        }
        if let Some(view) = &mut web.view {
            view.place(window, area, hidden || web.failed);
        }
    }
}

pub(in crate::app) fn link_form() -> QuestionView {
    QuestionView {
        title: t!("workspace-web-link-title").to_owned(),
        message: None,
        message_lines: 0,
        values: Vec::new(),
        inputs: vec![
            QuestionInput {
                label: t!("workspace-web-link-name"),
                placeholder: t!("workspace-web-link-filename"),
            },
            QuestionInput {
                label: t!("workspace-web-link-address"),
                placeholder: "https://example.com/",
            },
        ],
        confirm: t!("workspace-web-link-create"),
    }
}

pub(in crate::app) fn link_plan(dialog: &FormDialog) -> FormPlan {
    FormPlan {
        problem: None,
        confirm: t!("workspace-web-link-create"),
        enabled: !dialog.name.text().trim().is_empty() && !dialog.second.text().trim().is_empty(),
        base: String::new(),
        base_enabled: false,
        dir: None,
    }
}

fn valid_link_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0'])
}

fn get_view<'a>(
    view: &'a mut Option<WebView>,
    window: &winit::window::Window,
    proxy: Option<&WindowProxy>,
) -> Option<&'a WebView> {
    if view.is_none() {
        *view = WebView::new(window, proxy);
    }
    view.as_ref()
}

#[cfg(test)]
mod tests;
