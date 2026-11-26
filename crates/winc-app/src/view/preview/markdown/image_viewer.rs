//! Markdown 图片查看层的绘制。

use std::sync::Arc;

use winc_render::{FontKind, Frame, Rect};

use crate::app::App;
use crate::app::preview::markdown::{ImageSlot, ImageTool, MarkdownImageView};
use crate::icons;
use crate::theme::{Palette, RADIUS_POPUP};

const BUTTON: f32 = 28.0;
const PERCENT: f32 = 52.0;
const INSET: f32 = 12.0;
const PAD: f32 = 4.0;

/// 绘制 Markdown 图片的全屏查看层。
pub(in crate::view) fn draw_image_view(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut view) = app.preview.markdown.image.take() else {
        return;
    };
    let shown = app.preview.markdown.area.w > 0.0
        && app.editor.active().is_some_and(|doc| doc.id == view.doc);
    if !shown {
        app.close_markdown_image();
        return;
    }

    let area = app.markdown_image_area();
    view.area = area;
    let p = app.palette;
    frame.rect(area, p.editor_bg);

    let scale = frame.scale();
    let wanted = view.desired_pixels(area, scale);
    let mut transparent = false;
    let mut drawn: Option<Arc<winc_preview::image::Pixels>> = None;
    if let Some(ImageSlot::Ready {
        picture, pixels, ..
    }) = app.preview.markdown.images.get(&view.path)
    {
        transparent = picture.as_ref().is_some_and(|picture| picture.transparent);
        drawn = wanted
            .and_then(|size| {
                pixels
                    .iter()
                    .min_by_key(|pixel| {
                        (pixel.width as i64 - size.0 as i64).abs()
                            + (pixel.height as i64 - size.1 as i64).abs()
                    })
                    .map(Arc::clone)
            })
            .or_else(|| pixels.first().map(Arc::clone));
    }
    if let Some(size) = wanted {
        let ready = matches!(
            app.preview.markdown.images.get(&view.path),
            Some(ImageSlot::Ready { pixels, .. }) if pixels.iter().any(|px| (px.width, px.height) == size)
        );
        if !ready {
            app.request_markdown_pixels(&view.path, size);
        }
    }

    let Some(rect) = view.rect(area) else {
        app.preview.markdown.image = Some(view);
        return;
    };
    if transparent {
        frame.checker(rect, 8.0, (p.selected_inactive, p.editor_bg), area);
    }
    if let Some(pixels) = drawn {
        frame.pixels_scaled(rect, pixels.width, pixels.height, &pixels.rgba, area);
    }

    draw_toolbar(app, frame, p, &mut view, area);
    app.preview.markdown.image = Some(view);
}

fn draw_toolbar(
    app: &App,
    frame: &mut Frame<'_>,
    p: &Palette,
    view: &mut MarkdownImageView,
    area: Rect,
) {
    let tools = [
        (ImageTool::ZoomOut, BUTTON),
        (ImageTool::Fit, PERCENT),
        (ImageTool::ZoomIn, BUTTON),
        (ImageTool::Close, BUTTON),
    ];
    let gap = PAD * 2.0 + 1.0;
    let inner: f32 = tools.iter().map(|&(_, width)| width).sum::<f32>() + gap;
    let bar = Rect::new(
        area.right() - INSET - inner - PAD * 2.0,
        area.y + INSET,
        inner + PAD * 2.0,
        BUTTON + PAD * 2.0,
    );
    crate::view::draw_floating_bar(frame, p, bar, area);

    view.buttons.clear();
    let mut x = bar.x + PAD;
    for (tool, width) in tools {
        if tool == ImageTool::Close {
            let line = Rect::new(x + PAD, bar.y + PAD * 2.0, 1.0, bar.h - PAD * 4.0);
            frame.rect_clipped(line, p.separator, 0.0, area);
            x += gap;
        }
        let rect = Rect::new(x, bar.y + PAD, width, BUTTON);
        if view.hover == Some(tool) {
            frame.rect_clipped(rect, p.hover, RADIUS_POPUP - PAD, area);
        }
        let center = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        match tool {
            ImageTool::ZoomOut => icons::minus(frame, center, 10.0, p.text_muted, area),
            ImageTool::ZoomIn => icons::plus(frame, center, 10.0, p.text_muted, area),
            ImageTool::Close => icons::close(frame, center, 9.0, p.text_muted, area),
            ImageTool::Fit => {
                let size = app.fonts.ui_small;
                let label = format!("{:.0}%", view.zoom * 100.0);
                let tw = frame.measure(FontKind::Ui, size, &label);
                let baseline = crate::view::ui_baseline(app, rect, size);
                frame.text(
                    FontKind::Ui,
                    size,
                    (center.0 - tw / 2.0).round(),
                    baseline,
                    &label,
                    p.text,
                    area,
                );
            }
        }
        view.buttons.push((rect, tool));
        x += width;
    }
}
