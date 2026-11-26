//! Markdown 图片的全屏查看状态与交互。
//!
//! 查看层复用 Markdown 图片缓存，按需请求更大尺寸的像素；不保留文档中的全部原图，避免
//! 点击查看功能改变普通预览的内存特征。绘制见 `view::preview::markdown::image_viewer`。

use std::path::{Path, PathBuf};

use winc_editor::DocumentId;
use winc_render::Rect;
use winit::keyboard::{Key, NamedKey};

use crate::app::{App, Focus};

/// 查看层工具栏按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageTool {
    ZoomOut,
    Fit,
    ZoomIn,
    Close,
}

/// Markdown 图片查看层。
pub(crate) struct MarkdownImageView {
    /// 图片所在的文档。
    pub(crate) doc: DocumentId,
    /// 图片在 Markdown 图片缓存中的路径。
    pub(crate) path: PathBuf,
    /// 原图尺寸，用于计算适应窗口的大小和按需请求像素。
    pub(crate) size: (u32, u32),
    /// 缩放倍数，1 表示适应窗口。
    pub(crate) zoom: f32,
    /// 内容相对查看区域左上角的滚动位置。
    pub(crate) scroll: (f32, f32),
    /// 上一帧查看区域。
    pub(crate) area: Rect,
    /// 上一帧工具栏按钮的位置。
    pub(crate) buttons: Vec<(Rect, ImageTool)>,
    /// 鼠标悬停的工具栏按钮。
    pub(crate) hover: Option<ImageTool>,
    /// 拖动平移的起点：鼠标位置和当时的滚动位置。
    pub(crate) grab: Option<((f32, f32), (f32, f32))>,
}

const MARGIN: f32 = 24.0;
const ZOOM_STEP: f32 = 1.25;
const WHEEL_ZOOM: f32 = 0.005;
const MAX_ZOOM: f32 = 32.0;

fn fitted(size: (u32, u32), area: Rect) -> Option<(f32, f32)> {
    let room = area.inset(MARGIN, MARGIN);
    if room.w <= 0.0 || room.h <= 0.0 {
        return None;
    }
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let fit = (room.w / w).min(room.h / h).min(1.0);
    Some(((w * fit).max(1.0), (h * fit).max(1.0)))
}

fn range(zoom: f32, fit: (f32, f32), area: Rect) -> (f32, f32) {
    let beyond = |size: f32, room: f32| (size * zoom + MARGIN * 2.0 - room).max(0.0);
    (beyond(fit.0, area.w), beyond(fit.1, area.h))
}

fn placed(zoom: f32, scroll: (f32, f32), fit: (f32, f32), area: Rect) -> Rect {
    let (w, h) = (fit.0 * zoom, fit.1 * zoom);
    let max = range(zoom, fit, area);
    let along = |size: f32, room: f32, scroll: f32, max: f32| {
        (room + max - size) / 2.0 - scroll.clamp(0.0, max)
    };
    Rect::new(
        area.x + along(w, area.w, scroll.0, max.0),
        area.y + along(h, area.h, scroll.1, max.1),
        w,
        h,
    )
}

fn hold(zoom: f32, at: (f32, f32), anchor: (f32, f32), fit: (f32, f32), area: Rect) -> (f32, f32) {
    let origin = placed(zoom, (0.0, 0.0), fit, area);
    let max = range(zoom, fit, area);
    (
        (origin.x + at.0 * origin.w - anchor.0).clamp(0.0, max.0),
        (origin.y + at.1 * origin.h - anchor.1).clamp(0.0, max.1),
    )
}

impl MarkdownImageView {
    pub(crate) fn rect(&self, area: Rect) -> Option<Rect> {
        fitted(self.size, area).map(|fit| placed(self.zoom, self.scroll, fit, area))
    }

    /// 返回当前缩放结束后的位置。
    pub(crate) fn settled(&self, area: Rect) -> Option<Rect> {
        self.rect(area)
    }

    /// 返回当前缩放下应请求的物理像素尺寸，不超过原图尺寸。
    pub(crate) fn desired_pixels(&self, area: Rect, scale: f32) -> Option<(u32, u32)> {
        let rect = self.settled(area)?;
        let w = (rect.w * scale).round().max(1.0) as u32;
        let h = (rect.h * scale).round().max(1.0) as u32;
        Some((w.min(self.size.0.max(1)), h.min(self.size.1.max(1))))
    }

    fn tool_at(&self, x: f32, y: f32) -> Option<ImageTool> {
        self.buttons
            .iter()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|&(_, tool)| tool)
    }

    fn zoom_to(&mut self, zoom: f32, anchor: (f32, f32), area: Rect) {
        let Some(fit) = fitted(self.size, area) else {
            return;
        };
        let before = placed(self.zoom, self.scroll, fit, area);
        let at = (
            (anchor.0 - before.x) / before.w,
            (anchor.1 - before.y) / before.h,
        );
        self.zoom = zoom.clamp(0.5, MAX_ZOOM);
        self.scroll = hold(self.zoom, at, anchor, fit, area);
    }
}

fn view_area(app: &App) -> Rect {
    let l = app.layout;
    if l.split.w > 0.0 {
        Rect::new(
            l.editor.x,
            l.editor.y,
            l.split.right() - l.editor.x,
            l.editor.h,
        )
    } else {
        l.editor
    }
}

impl App {
    /// 返回鼠标所在的 Markdown 图片命中区域。
    pub(crate) fn markdown_image_at(&self, x: f32, y: f32) -> Option<(Rect, &Path)> {
        self.preview
            .markdown
            .area
            .contains(x, y)
            .then(|| {
                self.hits
                    .markdown_image_hits
                    .iter()
                    .rev()
                    .find(|(rect, _)| rect.contains(x, y))
                    .map(|(rect, path)| (*rect, path.as_path()))
            })
            .flatten()
    }

    /// 打开点击的 Markdown 图片查看层。
    pub(crate) fn open_markdown_image(&mut self, x: f32, y: f32) {
        let Some((_, path)) = self.markdown_image_at(x, y) else {
            return;
        };
        let path = path.to_path_buf();
        let Some(doc) = self.editor.active().map(|doc| doc.id) else {
            return;
        };
        let Some((width, height)) =
            self.preview
                .markdown
                .images
                .get(&path)
                .and_then(|slot| match slot {
                    super::ImageSlot::Ready { width, height, .. } => Some((*width, *height)),
                    _ => None,
                })
        else {
            return;
        };
        self.focus = Focus::Editor;
        self.preview.markdown.image = Some(MarkdownImageView {
            doc,
            path,
            size: (width, height),
            zoom: 1.0,
            scroll: (0.0, 0.0),
            area: Rect::default(),
            buttons: Vec::new(),
            hover: None,
            grab: None,
        });
        self.request_redraw();
    }

    pub(crate) fn close_markdown_image(&mut self) {
        if self.preview.markdown.image.take().is_some() {
            self.request_redraw();
            self.update_cursor_icon();
        }
    }

    fn fit_markdown_image(&mut self) {
        if let Some(view) = self.preview.markdown.image.as_mut() {
            view.zoom = 1.0;
            view.scroll = (0.0, 0.0);
            self.request_redraw();
        }
    }

    pub(crate) fn zoom_markdown_image(&mut self, factor: f32, around: Option<(f32, f32)>) {
        let Some(view) = self.preview.markdown.image.as_mut() else {
            return;
        };
        let area = view.area;
        let center = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        let anchor = around.unwrap_or(center);
        view.zoom_to(view.zoom * factor, anchor, area);
        self.request_redraw();
    }

    /// 全屏图片查看层按下鼠标；查看区域之外的点击交给普通界面处理。
    pub(crate) fn markdown_image_view_mouse_down(&mut self, x: f32, y: f32) -> bool {
        let Some(view) = self.preview.markdown.image.as_ref() else {
            return false;
        };
        if !view.area.contains(x, y) {
            return false;
        }
        match view.tool_at(x, y) {
            Some(ImageTool::ZoomOut) => self.zoom_markdown_image(1.0 / ZOOM_STEP, None),
            Some(ImageTool::Fit) => self.fit_markdown_image(),
            Some(ImageTool::ZoomIn) => self.zoom_markdown_image(ZOOM_STEP, None),
            Some(ImageTool::Close) => self.close_markdown_image(),
            None => {
                if let Some(view) = self.preview.markdown.image.as_mut() {
                    view.grab = Some(((x, y), view.scroll));
                }
                self.update_cursor_icon();
            }
        }
        true
    }

    pub(crate) fn markdown_image_view_mouse_move(&mut self, x: f32, y: f32) -> bool {
        let Some(view) = self.preview.markdown.image.as_mut() else {
            return false;
        };
        if let Some(((x0, y0), (sx, sy))) = view.grab {
            view.scroll = (sx + x0 - x, sy + y0 - y);
            self.request_redraw();
            return true;
        }
        let hover = view.tool_at(x, y);
        let inside = view.area.contains(x, y);
        if hover != view.hover {
            view.hover = hover;
            self.request_redraw();
        }
        if inside {
            self.update_cursor_icon();
        }
        inside
    }

    pub(crate) fn markdown_image_view_mouse_up(&mut self) -> bool {
        let grabbed = self
            .preview
            .markdown
            .image
            .as_mut()
            .is_some_and(|view| view.grab.take().is_some());
        if grabbed {
            self.update_cursor_icon();
        }
        grabbed
    }

    pub(crate) fn markdown_image_view_wheel(&mut self, dx: f32, dy: f32) -> bool {
        let (x, y) = self.pointer.mouse;
        let Some(view) = self.preview.markdown.image.as_ref() else {
            return false;
        };
        if !view.area.contains(x, y) {
            return false;
        }
        let zooming = if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        };
        if zooming {
            self.zoom_markdown_image((dy * WHEEL_ZOOM).exp(), Some((x, y)));
        } else if let Some(view) = self.preview.markdown.image.as_mut() {
            view.scroll = (view.scroll.0 + dx, view.scroll.1 + dy);
            self.request_redraw();
        }
        true
    }

    pub(crate) fn markdown_image_view_pinch(&mut self, delta: f32) {
        let (x, y) = self.pointer.mouse;
        if self
            .preview
            .markdown
            .image
            .as_ref()
            .is_some_and(|view| view.area.contains(x, y))
        {
            self.zoom_markdown_image(1.0 + delta, Some((x, y)));
        }
    }

    pub(crate) fn markdown_image_view_key(&mut self, key: &Key, base: &str, cmd: bool) -> bool {
        if self.preview.markdown.image.is_none() {
            return false;
        }
        match (key, base) {
            (Key::Named(NamedKey::Escape), _) => self.close_markdown_image(),
            (_, "=" | "+") => self.zoom_markdown_image(ZOOM_STEP, None),
            (_, "-") => self.zoom_markdown_image(1.0 / ZOOM_STEP, None),
            (_, "0") => self.fit_markdown_image(),
            _ => return !cmd && self.focus == Focus::Editor,
        }
        true
    }

    pub(crate) fn markdown_image_area(&self) -> Rect {
        view_area(self)
    }
}
