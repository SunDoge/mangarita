//! Horizontal and vertical text plus wgpu page composition. No Skia dependency.
//! White replacement rectangles are intentional; no artwork inpainting.
use manga_core::Region;
use plico_renderer::{
    Scene,
    image::RasterImage,
    scene::draw_text_layout_into,
    style::TextAlign,
    text::{TextContext, layout_text_styled},
};
use plico_text::vertical;
use std::{borrow::Cow, path::Path, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, snafu::Snafu)]
pub enum Error {
    #[snafu(display("无法读取或保存图片：{source}"))]
    Image { source: image::ImageError },
    #[snafu(display("系统竖排文字失败：{source}"))]
    Native { source: vertical::Error },
    #[snafu(display("wgpu 嵌字合成失败：{source}"))]
    Render { source: plico_wgpu::Error },
    #[snafu(display("区域 {id} 无法容纳译文；请扩大标框或减小字号"))]
    Overflow { id: u64 },
    #[snafu(display("区域 {id} 的标框无效"))]
    InvalidRegion { id: u64 },
    #[snafu(display("字号必须在 8–256 原图像素之间"))]
    Settings,
    #[snafu(display("译文有系统字体无法显示的字符"))]
    MissingGlyph,
    #[snafu(display("嵌字输出像素尺寸无效"))]
    Pixels,
}
#[derive(Debug)]
pub struct RegionFailure {
    pub id: u64,
    pub message: String,
}
#[derive(Debug)]
pub struct Composition {
    pub image: image::RgbaImage,
    pub failures: Vec<RegionFailure>,
}

/// The original image is not part of this image-space scene. Horizontal
/// glyphs are retained so the canvas rasterizes them at its current zoom.
pub struct PreviewOverlay {
    pub scene: Scene,
    pub failures: Vec<RegionFailure>,
}

pub fn preview_overlay(
    dimensions: [u32; 2],
    regions: &[Region],
    font_size: f32,
) -> Result<PreviewOverlay, Error> {
    Typesetter::new()?.layout(dimensions, regions, font_size, true, 2.)
}

/// Strict export: do not save a page with silently missing regions.
pub fn compose(path: &Path, regions: &[Region], font_size: f32) -> Result<image::RgbaImage, Error> {
    validate_size(font_size)?;
    Compositor::new()?.compose(path, regions, font_size)
}
/// Preview usable regions while keeping diagnostics for rejected ones.
pub fn compose_partial(
    path: &Path,
    regions: &[Region],
    font_size: f32,
) -> Result<Composition, Error> {
    validate_size(font_size)?;
    Compositor::new()?.compose_partial(path, regions, font_size)
}
/// Create once on the background worker. Native objects remain on that thread;
/// only final owned pixels and diagnostics return to the interface.
pub struct Compositor {
    renderer: plico_wgpu::Renderer,
    typesetter: Typesetter,
}
impl Compositor {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            renderer: pollster::block_on(plico_wgpu::Renderer::new())
                .map_err(|source| Error::Render { source })?,
            typesetter: Typesetter::new()?,
        })
    }
    pub fn adapter_name(&self) -> &str {
        &self.renderer.adapter_info().name
    }
    pub fn compose(
        &mut self,
        path: &Path,
        regions: &[Region],
        font_size: f32,
    ) -> Result<image::RgbaImage, Error> {
        Ok(self.compose_page(path, regions, font_size, false)?.image)
    }
    pub fn compose_partial(
        &mut self,
        path: &Path,
        regions: &[Region],
        font_size: f32,
    ) -> Result<Composition, Error> {
        self.compose_page(path, regions, font_size, true)
    }
    fn compose_page(
        &mut self,
        path: &Path,
        regions: &[Region],
        font_size: f32,
        partial: bool,
    ) -> Result<Composition, Error> {
        let result = self.render_page(path, regions, font_size, partial);
        // Retain GPU device/pipelines and native font cache, not prior page data.
        self.renderer.trim_raster_cache();
        self.renderer.trim_image_cache();
        self.renderer.trim_readback_buffer();
        result
    }
    fn render_page(
        &mut self,
        path: &Path,
        regions: &[Region],
        font_size: f32,
        partial: bool,
    ) -> Result<Composition, Error> {
        validate_size(font_size)?;
        let input = image::open(path)
            .map_err(|source| Error::Image { source })?
            .to_rgba8();
        let (width, height) = input.dimensions();
        if !regions.iter().any(|r| !r.translation.trim().is_empty()) {
            return Ok(Composition {
                image: input,
                failures: vec![],
            });
        }
        let raster = RasterImage::from_rgba(input);
        let mut scene = Scene::new();
        scene.draw_image(raster.brush().into(), kurbo::Affine::IDENTITY);
        let overlay = self
            .typesetter
            .layout([width, height], regions, font_size, partial, 1.)?;
        scene.append_scene(overlay.scene, kurbo::Affine::IDENTITY);
        let pixels = self
            .renderer
            .render_scene(&scene, [width, height], [0.; 4], false)
            .map_err(|source| Error::Render { source })?;
        let image = image::RgbaImage::from_raw(width, height, unpremultiply(pixels))
            .ok_or(Error::Pixels)?;
        Ok(Composition {
            image,
            failures: overlay.failures,
        })
    }
}

struct Typesetter {
    text: vertical::Engine,
    horizontal: TextContext,
}
impl Typesetter {
    fn new() -> Result<Self, Error> {
        Ok(Self {
            text: vertical::Engine::new().map_err(|source| Error::Native { source })?,
            horizontal: TextContext::new(),
        })
    }

    fn layout(
        &mut self,
        [width, height]: [u32; 2],
        regions: &[Region],
        font_size: f32,
        partial: bool,
        vertical_scale: f64,
    ) -> Result<PreviewOverlay, Error> {
        validate_size(font_size)?;
        let mut scene = Scene::new();
        let mut failures = vec![];
        for region in regions.iter().filter(|r| !r.translation.trim().is_empty()) {
            let result = region
                .rect
                .clamped(width, height)
                .ok_or(Error::InvalidRegion { id: region.id })
                .and_then(|rect| {
                    self.paint_region(&mut scene, region, rect, font_size, width, vertical_scale)
                });
            if let Err(error) = result {
                if !partial {
                    return Err(error);
                }
                failures.push(RegionFailure {
                    id: region.id,
                    message: error.to_string(),
                });
            }
        }
        Ok(PreviewOverlay { scene, failures })
    }

    fn paint_region(
        &mut self,
        scene: &mut Scene,
        region: &Region,
        rect: manga_core::Rect,
        font_size: f32,
        page_width: u32,
        vertical_scale: f64,
    ) -> Result<(), Error> {
        let [x0, y0, x1, y1] = rect.0.map(f64::from);
        let bounds = kurbo::Rect::new(x0, y0, x1, y1);
        let [width, height] = rect.size();
        if region.horizontal_fill(rect) {
            let size = font_size * (page_width as f32 / 1500.).clamp(1., 2.5);
            let available = (width - 6.).max(1.);
            let text: Arc<str> = region.translation.trim().into();
            for size in (8..=size.floor() as u32).rev() {
                let mut shape = |width| {
                    layout_text_styled(
                        &mut self.horizontal,
                        text.clone(),
                        size as f32,
                        500.,
                        false,
                        Some((1.18, true)),
                        TextAlign::Center,
                        [21, 21, 21, 255],
                        Arc::default(),
                        None,
                        Some(width),
                    )
                };
                let mut layout = shape(available);
                if layout.height() > height || layout.width() > available {
                    continue;
                }
                let mut wrapping_width = available;
                if layout.len() > 1 {
                    let mut shortest = layout
                        .lines()
                        .map(|line| line.metrics().advance)
                        .fold(f32::INFINITY, f32::min);
                    for narrower in [available * 0.91, available * 0.83] {
                        let alternative = shape(narrower);
                        let alternative_shortest = alternative
                            .lines()
                            .map(|line| line.metrics().advance)
                            .fold(f32::INFINITY, f32::min);
                        if alternative.len() == layout.len()
                            && alternative.height() <= height
                            && alternative_shortest > shortest
                        {
                            layout = alternative;
                            wrapping_width = narrower;
                            shortest = alternative_shortest;
                        }
                    }
                }
                paint_paper(scene, &bounds);
                let origin = (
                    x0 + f64::from(width - wrapping_width) / 2.,
                    y0 + f64::from(height - layout.height()) / 2.,
                );
                draw_text_layout_into(
                    scene,
                    &mut self.horizontal,
                    &layout,
                    kurbo::Affine::IDENTITY,
                    kurbo::Affine::translate(origin),
                    1.,
                );
                scene.pop_layer();
                return Ok(());
            }
            return Err(Error::Overflow { id: region.id });
        }
        let (text, scale) = fit_text(
            &mut self.text,
            region.id,
            rect,
            &region.translation,
            font_size,
            vertical_scale,
        )?;
        let image = image::RgbaImage::from_raw(text.size[0], text.size[1], text.rgba)
            .ok_or(Error::Pixels)?;
        let image = RasterImage::from_rgba(image);
        paint_paper(scene, &bounds);
        scene.draw_image(
            image.brush().into(),
            kurbo::Affine::translate((
                (x0 + x1 - f64::from(text.size[0]) / scale) * 0.5,
                (y0 + y1 - f64::from(text.size[1]) / scale) * 0.5,
            )) * kurbo::Affine::scale(scale.recip()),
        );
        scene.pop_layer();
        Ok(())
    }
}
fn paint_paper(scene: &mut Scene, bounds: &kurbo::Rect) {
    scene.push_clip_layer(kurbo::Affine::IDENTITY, bounds);
    scene.fill(
        peniko::Fill::NonZero,
        kurbo::Affine::IDENTITY,
        peniko::Color::WHITE,
        None,
        bounds,
    );
}
fn validate_size(size: f32) -> Result<(), Error> {
    if !size.is_finite() || !(8.0..=256.0).contains(&size) {
        Err(Error::Settings)
    } else {
        Ok(())
    }
}
// Keep the original slice for wrapping and editing. Only the native vertical
// renderer sees the combined glyph. Never split a grapheme or cross a newline.
fn vertical_cells(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut clusters = text.grapheme_indices(true).peekable();
    std::iter::from_fn(move || {
        let (start, first) = clusters.next()?;
        let Some(&(next, second)) = clusters.peek() else {
            return Some((first, first));
        };
        // Use text presentation for the two symbols that also have emoji forms.
        let glyph = match (first, second) {
            ("!" | "！", "?" | "？") => "⁉\u{fe0e}",
            ("?" | "？", "!" | "！") => "⁈",
            ("!" | "！", "!" | "！") => "‼\u{fe0e}",
            ("?" | "？", "?" | "？") => "⁇",
            _ => return Some((first, first)),
        };
        clusters.next();
        Some((&text[start..next + second.len()], glyph))
    })
}

fn vertical_text(text: &str) -> Cow<'_, str> {
    if !text.contains(['!', '?', '！', '？']) {
        return Cow::Borrowed(text);
    }
    let mut result = String::with_capacity(text.len());
    for (_, glyph) in vertical_cells(text) {
        result.push_str(glyph);
    }
    if result == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(result)
    }
}

fn fit_text(
    engine: &mut vertical::Engine,
    id: u64,
    rect: manga_core::Rect,
    text: &str,
    preferred: f32,
    scale: f64,
) -> Result<(vertical::Bitmap, f64), Error> {
    let available = [
        f64::from(rect.0[2] - rect.0[0]) - 8.,
        f64::from(rect.0[3] - rect.0[1]) - 8.,
    ];
    if available.iter().any(|v| *v <= 0.) {
        return Err(Error::Overflow { id });
    }
    let original = text.trim();
    let mut text = vertical_text(original);
    for size in (8..=preferred.floor() as u32).rev() {
        let mut request = vertical::Request::new(&text, available, f64::from(size));
        let mut bitmap = engine
            .rasterize(&request)
            .map_err(|source| Error::Native { source })?;
        if bitmap.missing_glyphs.unwrap_or(0) > 0 && matches!(text, Cow::Owned(_)) {
            text = Cow::Borrowed(original);
            request = vertical::Request::new(&text, available, f64::from(size));
            bitmap = engine
                .rasterize(&request)
                .map_err(|source| Error::Native { source })?;
        }
        if bitmap.missing_glyphs.is_some_and(|count| count > 0) {
            return Err(Error::MissingGlyph);
        }
        if bitmap.fits {
            if scale > 1. {
                request.scale = scale;
                if let Ok(sharper) = engine.rasterize(&request)
                    && sharper.fits
                    && sharper.missing_glyphs.unwrap_or(0) == 0
                {
                    return Ok((sharper, scale));
                }
            }
            return Ok((bitmap, 1.));
        }
    }
    Err(Error::Overflow { id })
}
fn unpremultiply(mut pixels: Vec<u8>) -> Vec<u8> {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for c in &mut pixel[..3] {
                *c = ((u32::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    pixels
}
pub fn wrap(text: &str, rows: usize) -> Vec<String> {
    assert!(rows > 0);
    let mut output = Vec::new();
    for line in text.split('\n') {
        let clusters: Vec<_> = vertical_cells(line).map(|(cell, _)| cell).collect();
        if clusters.is_empty() {
            output.push(String::new());
            continue;
        }
        let mut start = 0;
        while start < clusters.len() {
            let mut end = (start + rows).min(clusters.len());
            if end < clusters.len() {
                // Keep closing punctuation with the preceding text, and opening
                // punctuation with the following text, without changing explicit newlines.
                while end > start + 1 && prohibited_column_start(clusters[end]) {
                    end -= 1;
                }
                while end > start + 1 && prohibited_column_end(clusters[end - 1]) {
                    end -= 1;
                }
            }
            output.push(clusters[start..end].concat());
            start = end;
        }
    }
    output
}
fn prohibited_column_start(cluster: &str) -> bool {
    cluster.chars().next().is_some_and(|c| {
        matches!(
            c,
            '，' | '。'
                | '！'
                | '？'
                | '⁉'
                | '⁈'
                | '‼'
                | '⁇'
                | '；'
                | '：'
                | '、'
                | '）'
                | '】'
                | '》'
                | '」'
                | '』'
                | '…'
                | ','
                | '.'
                | '!'
                | '?'
                | ';'
                | ':'
                | ')'
                | ']'
                | '}'
        )
    })
}
fn prohibited_column_end(cluster: &str) -> bool {
    cluster
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '（' | '【' | '《' | '「' | '『' | '(' | '[' | '{'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_punctuation_occupies_one_vertical_cell() {
        for (input, expected) in [
            ("呀!?", "呀⁉\u{fe0e}"),
            ("呀！？", "呀⁉\u{fe0e}"),
            ("？!", "⁈"),
            ("！!", "‼\u{fe0e}"),
            ("?？", "⁇"),
            ("!?!", "⁉\u{fe0e}!"),
        ] {
            assert_eq!(vertical_text(input), expected);
            assert_eq!(wrap(input, 1).concat(), input);
        }
        assert_eq!(wrap("呀！？你好", 2), ["呀！？", "你好"]);
        assert_eq!(wrap("什么?!", 2), ["什", "么?!"]);
        assert_eq!(wrap("呀⁉", 2), ["呀⁉"]);
    }

    #[test]
    fn punctuation_respects_explicit_breaks_and_grapheme_boundaries() {
        let text = "!\n？ ! ?！\u{fe0f}⁉️ か\u{3099}？！";
        assert_eq!(vertical_text(text), "!\n？ ! ?！\u{fe0f}⁉️ か\u{3099}⁈");
        assert!(matches!(vertical_text("真的？"), Cow::Borrowed(_)));
    }

    #[test]
    fn columns_preserve_combining_text() {
        assert_eq!(wrap("か\u{3099}く你好", 2), ["か\u{3099}く", "你好"]);
    }
    #[test]
    fn wrapping_keeps_punctuation_off_column_boundaries() {
        assert_eq!(
            wrap("那里有人吗？会有房子吗？", 5),
            ["那里有人", "吗？会有房", "子吗？"]
        );
        assert_eq!(wrap("你好（世界）", 3), ["你好", "（世", "界）"]);
    }

    #[test]
    fn horizontal_preview_retains_glyphs_without_a_composited_page() {
        let mut region = Region::new(
            1,
            manga_core::Rect([12., 24., 172., 84.]),
            manga_core::Origin::Manual,
            None,
        );
        region.translation = "A quiet morning.".into();
        region.set_writing_direction(manga_core::WritingDirection::Horizontal);
        let overlay = preview_overlay([200, 100], &[region], 24.).unwrap();
        assert!(overlay.failures.is_empty());
        assert!(
            overlay.scene.commands.iter().any(|command| {
                matches!(command, plico_renderer::PaintCommand::GlyphRun { .. })
            })
        );
        assert!(!overlay.scene.commands.iter().any(|command| {
            matches!(
                command,
                plico_renderer::PaintCommand::Fill {
                    brush: peniko::Brush::Image(_),
                    ..
                }
            )
        }));
    }
    #[test]
    #[ignore = "requires a GPU adapter; run explicitly with --ignored"]
    fn partial_preview_keeps_good_regions_and_reports_bad_ones() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("partial.png");
        image::RgbaImage::from_pixel(128, 128, image::Rgba([255, 0, 0, 255]))
            .save(&path)
            .unwrap();
        let mut good = Region::new(
            1,
            manga_core::Rect([0., 0., 40., 100.]),
            manga_core::Origin::Manual,
            None,
        );
        good.translation = "译".into();
        let mut bad = Region::new(
            2,
            manga_core::Rect([60., 0., 65., 5.]),
            manga_core::Origin::Manual,
            None,
        );
        bad.translation = "无法容纳".into();
        let regions = [good, bad];
        let preview = compose_partial(&path, &regions, 28.).unwrap();
        assert_eq!(preview.failures.len(), 1);
        assert_eq!(preview.failures[0].id, 2);
        assert_eq!(preview.image.get_pixel(2, 2).0, [255, 255, 255, 255]);
        assert_eq!(preview.image.get_pixel(100, 100).0, [255, 0, 0, 255]);
        assert!(matches!(
            compose(&path, &regions, 28.),
            Err(Error::Overflow { id: 2 })
        ));
    }
    #[test]
    #[ignore = "requires a GPU adapter; run explicitly with --ignored"]
    fn transparent_pixels_remain_straight_alpha_after_composition() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("alpha.png");
        image::RgbaImage::from_pixel(128, 128, image::Rgba([255, 0, 0, 128]))
            .save(&path)
            .unwrap();
        let mut region = Region::new(
            1,
            manga_core::Rect([0., 0., 40., 100.]),
            manga_core::Origin::Manual,
            None,
        );
        region.translation = "译".into();
        let output = compose(&path, &[region], 28.).unwrap();
        assert_eq!(output.get_pixel(100, 100).0, [255, 0, 0, 128]);
        assert_eq!(output.get_pixel(2, 2).0, [255, 255, 255, 255]);
    }
}
