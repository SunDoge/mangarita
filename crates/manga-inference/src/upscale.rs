//! Manga/anime super-resolution through ONNX Runtime.
//!
//! The loader accepts a single-input, single-output NCHW float32 model whose
//! input is normalized RGB in `0..1`. That is the layout used by the
//! Real-ESRGAN family and by the ONNX conversions of the MangaJaNai V1 manga
//! models. Inputs with dynamic spatial dimensions are tiled with overlapping
//! crops so that page-sized images do not allocate one enormous tensor;
//! fixed-shape models use their declared tile size and edge padding.
use image::RgbImage;
use onyxrt::{
    model::{ElementType, Environment},
    session::Session,
    value::{Input, MemoryInfo, ValueMut},
};
use std::path::Path;

use crate::Error;

/// Default inference tile edge in source pixels.
pub const DEFAULT_TILE: u32 = 512;
/// Default overlap between neighbouring tiles in source pixels.
pub const DEFAULT_OVERLAP: u32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpscaleOptions {
    /// Requested tile edge in source pixels. Ignored for fixed-shape models.
    pub tile: u32,
    /// Requested overlap in source pixels. Clamped to half the tile.
    pub overlap: u32,
}

impl Default for UpscaleOptions {
    fn default() -> Self {
        Self {
            tile: DEFAULT_TILE,
            overlap: DEFAULT_OVERLAP,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputRange {
    Unit,
    Byte,
}

/// A loaded super-resolution model. Inference is serialized by `&mut self`.
pub struct Upscaler {
    session: Session,
    environment: Environment,
    input: String,
    output: String,
    input_shape: Vec<i64>,
    output_shape: Vec<i64>,
    fixed_tile: Option<u32>,
    scale: u32,
    range: Option<OutputRange>,
}

impl Upscaler {
    /// Load an ONNX super-resolution model and validate its tensor contract.
    ///
    /// `library` selects an exact ONNX Runtime library for this OnyxRT
    /// environment. With `None`, OnyxRT performs its standard library search.
    pub fn load(model: &Path, library: Option<&Path>) -> Result<Self, Error> {
        let environment = crate::init_runtime(library)?;
        let session = environment
            .session_builder()
            .intra_threads(4)
            .build_from_file(model)
            .map_err(crate::runtime_error)?;

        let inputs = session.inputs().map_err(crate::runtime_error)?;
        if inputs.len() != 1 {
            return Err(contract("模型必须只有一个输入张量"));
        }
        let outputs = session.outputs().map_err(crate::runtime_error)?;
        if outputs.is_empty() {
            return Err(contract("模型没有输出张量"));
        }
        let input = &inputs[0];
        if input.element_type() != ElementType::Float32 {
            return Err(contract("模型输入必须是 float32"));
        }
        let input_shape = crate::dimensions(input.dimensions());
        if input_shape.len() != 4
            || !(input_shape[0] == 1 || input_shape[0] == -1)
            || !(input_shape[1] == 3 || input_shape[1] == -1)
        {
            return Err(contract("模型输入必须是 [1, 3, H, W] 的 float32 张量"));
        }
        let output_shape = crate::dimensions(outputs[0].dimensions());
        if outputs[0].element_type() != ElementType::Float32 {
            return Err(contract("模型输出必须是 float32"));
        }
        if output_shape.len() != 4 || !(output_shape[1] == 3 || output_shape[1] == -1) {
            return Err(contract("模型输出必须是 [1, 3, H, W] 的 float32 张量"));
        }
        let input_name = input.name().to_owned();
        let output_name = outputs[0].name().to_owned();
        let fixed_tile = match (input_shape[2], input_shape[3]) {
            (height, width) if height > 0 && width > 0 => {
                if height != width {
                    return Err(contract("固定输入尺寸必须为正方形"));
                }
                Some(height as u32)
            }
            // A half-static model still needs a square tile; use the known edge.
            (height, _) if height > 0 => Some(height as u32),
            (_, width) if width > 0 => Some(width as u32),
            _ => None,
        };
        let scale = static_scale(&input_shape, &output_shape).unwrap_or(0);

        Ok(Self {
            session,
            environment,
            input: input_name,
            output: output_name,
            input_shape,
            output_shape,
            fixed_tile,
            scale,
            range: None,
        })
    }

    /// Declared input shape, with `-1` for dynamic dimensions.
    pub fn input_shape(&self) -> &[i64] {
        &self.input_shape
    }

    /// Declared output shape, with `-1` for dynamic dimensions.
    pub fn output_shape(&self) -> &[i64] {
        &self.output_shape
    }

    /// The model's fixed tile edge, if its spatial inputs are static.
    pub fn fixed_tile(&self) -> Option<u32> {
        self.fixed_tile
    }

    /// Output scale relative to the input. Zero until the first inference when
    /// the model declares dynamic spatial dimensions.
    pub fn scale(&self) -> u32 {
        self.scale
    }

    /// Upscale a decoded page with overlapping tiles.
    pub fn upscale(
        &mut self,
        image: &RgbImage,
        options: UpscaleOptions,
    ) -> Result<RgbImage, Error> {
        self.upscale_with_progress(image, options, |_, _| {})
    }

    /// Upscale a page and report `(completed_tiles, total_tiles)` after each
    /// tile finishes. Useful for a background worker's status text.
    pub fn upscale_with_progress(
        &mut self,
        image: &RgbImage,
        options: UpscaleOptions,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<RgbImage, Error> {
        if image.width() == 0 || image.height() == 0 {
            return Err(contract("不能超分空图片"));
        }
        let (tile, overlap) = self.usable_tile(options);
        let xs = plan_axis(image.width(), tile, overlap);
        let ys = plan_axis(image.height(), tile, overlap);
        let total = xs.len() * ys.len();
        let mut blended: Option<Blend> = None;
        let mut completed = 0;

        for y in &ys {
            for x in &xs {
                let (values, out_width, out_height) =
                    self.run_tile(image, x.start, y.start, tile)?;
                let scale = self.observe_scale(out_width, out_height, tile)?;
                let valid_width = x.valid * scale;
                let valid_height = y.valid * scale;
                let output_width = image
                    .width()
                    .checked_mul(scale)
                    .ok_or_else(|| contract("超分输出宽度溢出"))?;
                let output_height = image
                    .height()
                    .checked_mul(scale)
                    .ok_or_else(|| contract("超分输出高度溢出"))?;
                let target = blended.get_or_insert_with(|| Blend::new(output_width, output_height));
                let weights_x = edge_weights(valid_width, x.left * scale, x.right * scale);
                let weights_y = edge_weights(valid_height, y.left * scale, y.right * scale);
                let range = *self.range.get_or_insert_with(|| detect_range(&values));
                target.composite(
                    x.start * scale,
                    y.start * scale,
                    out_width,
                    out_height,
                    valid_width,
                    valid_height,
                    &values,
                    range,
                    &weights_x,
                    &weights_y,
                );
                completed += 1;
                progress(completed, total);
            }
        }

        let output = blended
            .map(Blend::finish)
            .ok_or_else(|| contract("超分没有产生任何瓦片"))?;
        // A black-and-white manga model turns colour pages into grayscale.
        // Keep the source chroma in that case; colour models are left alone.
        if has_chroma(image) && is_grayscale(&output) {
            Ok(merge_chroma(image, &output))
        } else {
            Ok(output)
        }
    }

    fn usable_tile(&self, options: UpscaleOptions) -> (u32, u32) {
        let tile = self.fixed_tile.unwrap_or(options.tile.max(32));
        let overlap = options.overlap.min(tile / 2).min(tile.saturating_sub(1));
        (tile, overlap)
    }

    fn observe_scale(&mut self, out_width: u32, out_height: u32, tile: u32) -> Result<u32, Error> {
        if out_width == 0
            || out_height == 0
            || !out_width.is_multiple_of(tile)
            || !out_height.is_multiple_of(tile)
        {
            return Err(contract("模型输出尺寸不是输入瓦片的整数倍"));
        }
        let scale = out_width / tile;
        if scale == 0 || out_height / tile != scale {
            return Err(contract("模型输出的横纵缩放比例不一致"));
        }
        if self.scale == 0 {
            self.scale = scale;
        } else if self.scale != scale {
            return Err(contract("模型输出的缩放比例前后不一致"));
        }
        Ok(scale)
    }

    fn run_tile(
        &mut self,
        image: &RgbImage,
        x: u32,
        y: u32,
        tile: u32,
    ) -> Result<(Vec<f32>, u32, u32), Error> {
        let plane = tile as usize * tile as usize;
        let mut data = vec![0f32; 3 * plane];
        let max_x = image.width().saturating_sub(1);
        let max_y = image.height().saturating_sub(1);
        for ty in 0..tile {
            let sy = (y + ty).min(max_y);
            for tx in 0..tile {
                let sx = (x + tx).min(max_x);
                let pixel = image.get_pixel(sx, sy).0;
                let offset = ty as usize * tile as usize + tx as usize;
                data[offset] = f32::from(pixel[0]) / 255.;
                data[plane + offset] = f32::from(pixel[1]) / 255.;
                data[2 * plane + offset] = f32::from(pixel[2]) / 255.;
            }
        }
        let memory = MemoryInfo::cpu(&self.environment).map_err(crate::runtime_error)?;
        let tensor = ValueMut::tensor(
            self.environment.clone(),
            &memory,
            &mut data,
            [1, 3, i64::from(tile), i64::from(tile)],
        )
        .map_err(crate::runtime_error)?;
        let inputs = [Input::new(self.input.as_str(), &tensor).map_err(crate::runtime_error)?];
        let outputs = self
            .session
            .run(&inputs, &[self.output.as_str()])
            .map_err(crate::runtime_error)?;
        let output = outputs
            .first()
            .ok_or_else(|| contract("模型没有返回输出张量"))?;
        let tensor_info = output.tensor_info().map_err(crate::runtime_error)?;
        let shape = tensor_info.shape();
        let values = output.as_slice::<f32>().map_err(crate::runtime_error)?;
        if shape.len() != 4 || shape[0] != 1 || shape[1] != 3 {
            return Err(contract("模型输出形状不是 [1, 3, H, W]"));
        }
        if shape[2] <= 0
            || shape[3] <= 0
            || shape[2] > u32::MAX as i64
            || shape[3] > u32::MAX as i64
        {
            return Err(contract("模型输出尺寸无效"));
        }
        Ok((values.to_vec(), shape[3] as u32, shape[2] as u32))
    }
}

/// True when at least 1% of pixels carry visible chroma. Small JPEG colour
/// noise on a scanned grayscale page stays below this threshold.
fn has_chroma(image: &RgbImage) -> bool {
    let total = u64::from(image.width()) * u64::from(image.height());
    if total == 0 {
        return false;
    }
    let mut chromatic = 0u64;
    for pixel in image.pixels() {
        let [r, g, b] = pixel.0;
        if r.max(g).max(b) - r.min(g).min(b) > 8 {
            chromatic += 1;
            if chromatic * 100 > total {
                return true;
            }
        }
    }
    false
}

/// True when the output is effectively neutral. A small average channel
/// spread tolerates the model's rounding/fringing noise on line art.
fn is_grayscale(image: &RgbImage) -> bool {
    let total = u64::from(image.width()) * u64::from(image.height());
    if total == 0 {
        return true;
    }
    let spread: u64 = image
        .pixels()
        .map(|pixel| {
            let [r, g, b] = pixel.0;
            u64::from(r.max(g).max(b) - r.min(g).min(b))
        })
        .sum();
    spread <= total * 4
}

/// Replace the grayscale detail's luma with the source chroma resized to the
/// same dimensions. BT.601 keeps the result close to the source colours.
fn merge_chroma(source: &RgbImage, detail: &RgbImage) -> RgbImage {
    let chroma = image::imageops::resize(
        source,
        detail.width(),
        detail.height(),
        image::imageops::FilterType::CatmullRom,
    );
    RgbImage::from_fn(detail.width(), detail.height(), |x, y| {
        let [r, g, b] = detail.get_pixel(x, y).0;
        let luma = (0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)) / 255.;
        let [r, g, b] = chroma.get_pixel(x, y).0;
        let (r, g, b) = (
            f32::from(r) / 255.,
            f32::from(g) / 255.,
            f32::from(b) / 255.,
        );
        let cb = -0.168_736 * r - 0.331_264 * g + 0.5 * b;
        let cr = 0.5 * r - 0.418_688 * g - 0.081_312 * b;
        let red = luma + 1.402 * cr;
        let green = luma - 0.344_136 * cb - 0.714_136 * cr;
        let blue = luma + 1.772 * cb;
        image::Rgb([
            (red.clamp(0., 1.) * 255.).round() as u8,
            (green.clamp(0., 1.) * 255.).round() as u8,
            (blue.clamp(0., 1.) * 255.).round() as u8,
        ])
    })
}

fn contract(message: impl Into<String>) -> Error {
    Error::Model {
        message: message.into(),
    }
}

fn static_scale(input: &[i64], output: &[i64]) -> Option<u32> {
    if input.len() != 4 || output.len() != 4 {
        return None;
    }
    let height = input[2];
    let width = input[3];
    if height <= 0 || width <= 0 || output[2] <= 0 || output[3] <= 0 {
        return None;
    }
    let scale = output[2] / height;
    (scale > 0
        && (output[2] as u32).is_multiple_of(height as u32)
        && (output[3] as u32).is_multiple_of(width as u32)
        && output[3] / width == scale)
        .then_some(scale as u32)
}

#[derive(Debug, Clone, Copy)]
struct AxisTile {
    start: u32,
    valid: u32,
    left: u32,
    right: u32,
}

/// Start positions and real overlap widths for one axis. Every tile is full
/// size except when the image is smaller than the requested tile; the last
/// tile is flush with the far edge so no source pixels are skipped.
fn plan_axis(length: u32, tile: u32, overlap: u32) -> Vec<AxisTile> {
    let tile = tile.max(1);
    if length <= tile {
        return vec![AxisTile {
            start: 0,
            valid: length,
            left: 0,
            right: 0,
        }];
    }
    let step = tile.saturating_sub(overlap).max(1);
    let last = length - tile;
    let mut starts = vec![0];
    while *starts.last().unwrap() < last {
        let next = (*starts.last().unwrap() + step).min(last);
        if next == *starts.last().unwrap() {
            break;
        }
        starts.push(next);
    }
    let mut tiles = Vec::with_capacity(starts.len());
    for (index, start) in starts.iter().copied().enumerate() {
        let left = index
            .checked_sub(1)
            .map(|previous| (starts[previous] + tile).saturating_sub(start))
            .unwrap_or(0);
        let right = starts
            .get(index + 1)
            .map(|next| (start + tile).saturating_sub(*next))
            .unwrap_or(0);
        tiles.push(AxisTile {
            start,
            valid: tile,
            left,
            right,
        });
    }
    tiles
}

/// Per-output-pixel feather weights. Ramp widths are in output pixels. The
/// ramps never reach zero so a seam pixel is always covered by both tiles.
fn edge_weights(length: u32, left: u32, right: u32) -> Vec<u8> {
    let mut weights = vec![255u8; length as usize];
    let left = left.min(length);
    let right = right.min(length);
    for index in 0..left {
        weights[index as usize] = (((index + 1) as u64 * 255) / (left as u64 + 1)) as u8;
    }
    for offset in 0..right {
        let index = (length - 1 - offset) as usize;
        let weight = (((offset + 1) as u64 * 255) / (right as u64 + 1)) as u8;
        weights[index] = weights[index].min(weight);
    }
    weights
}

fn detect_range(values: &[f32]) -> OutputRange {
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if max > 1.5 {
        OutputRange::Byte
    } else {
        OutputRange::Unit
    }
}

struct Blend {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
    weight: Vec<u16>,
}

impl Blend {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            rgb: vec![0; width as usize * height as usize * 3],
            weight: vec![0; width as usize * height as usize],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn composite(
        &mut self,
        ox: u32,
        oy: u32,
        tile_width: u32,
        tile_height: u32,
        valid_width: u32,
        valid_height: u32,
        values: &[f32],
        range: OutputRange,
        weights_x: &[u8],
        weights_y: &[u8],
    ) {
        let plane = tile_width as usize * tile_height as usize;
        debug_assert_eq!(values.len(), plane * 3);
        for y in 0..valid_height {
            let wy = u32::from(weights_y[y as usize]);
            for x in 0..valid_width {
                let w = wy * u32::from(weights_x[x as usize]) / 255;
                let local = y as usize * tile_width as usize + x as usize;
                let index = ((oy + y) * self.width + ox + x) as usize;
                let old_weight = u32::from(self.weight[index]);
                let total = old_weight + w;
                if total == 0 {
                    continue;
                }
                for channel in 0..3 {
                    let value = match range {
                        OutputRange::Unit => values[channel * plane + local],
                        OutputRange::Byte => values[channel * plane + local] / 255.,
                    };
                    let value = (value.clamp(0., 1.) * 255.).round() as u32;
                    let rgb = index * 3 + channel;
                    let old = u32::from(self.rgb[rgb]);
                    self.rgb[rgb] = ((old * old_weight + value * w + total / 2) / total) as u8;
                }
                self.weight[index] = total.min(u32::from(u16::MAX)) as u16;
            }
        }
    }

    fn finish(self) -> RgbImage {
        RgbImage::from_raw(self.width, self.height, self.rgb)
            .expect("blend buffer has the declared dimensions")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_tiles_cover_without_gaps() {
        for length in [1u32, 511, 512, 513, 1000, 1536, 2048] {
            let tiles = plan_axis(length, 512, 16);
            assert_eq!(tiles.first().unwrap().start, 0);
            assert_eq!(tiles.last().unwrap().start, length.saturating_sub(512));
            for pair in tiles.windows(2) {
                assert!(pair[0].start + 512 > pair[1].start);
                assert_eq!(pair[1].left, pair[0].start + 512 - pair[1].start);
                assert_eq!(pair[0].right, pair[1].left);
            }
            let last = tiles.last().unwrap();
            assert_eq!(last.start + last.valid, length.min(last.start + 512));
        }
    }

    #[test]
    fn axis_tiles_keep_edge_weights_clear_of_zero() {
        let weights = edge_weights(64, 16, 16);
        assert_eq!(weights.len(), 64);
        assert!(weights[0] > 0);
        assert!(weights[63] > 0);
        assert_eq!(weights[32], 255);
        let weights = edge_weights(4, 8, 8);
        assert!(weights.iter().all(|weight| *weight > 0));
    }

    #[test]
    fn full_weight_center_is_untouched() {
        let mut blend = Blend::new(2, 1);
        let values = [0.2f32, 0.8, 0.4, 0.5, 0.6, 0.25];
        blend.composite(
            0,
            0,
            2,
            1,
            2,
            1,
            &values,
            OutputRange::Unit,
            &[255, 255],
            &[255],
        );
        let image = blend.finish();
        assert_eq!(image.get_pixel(0, 0).0, [51, 102, 153]);
        assert_eq!(image.get_pixel(1, 0).0, [204, 128, 64]);
    }

    #[test]
    fn grayscale_detail_receives_source_chroma() {
        let source = RgbImage::from_raw(2, 1, vec![220, 20, 20, 20, 20, 220]).unwrap();
        assert!(has_chroma(&source));
        let detail = RgbImage::from_raw(2, 1, vec![128, 128, 128, 128, 128, 128]).unwrap();
        assert!(is_grayscale(&detail));
        let merged = merge_chroma(&source, &detail);
        let red = merged.get_pixel(0, 0).0;
        let blue = merged.get_pixel(1, 0).0;
        assert!(red[0] > red[2], "red source keeps a red cast");
        assert!(blue[2] > blue[0], "blue source keeps a blue cast");
    }

    #[test]
    fn neutral_pages_and_colour_detail_skip_merge() {
        let neutral = RgbImage::from_pixel(8, 8, image::Rgb([120, 120, 120]));
        assert!(!has_chroma(&neutral));
        assert!(is_grayscale(&neutral));
        let coloured = RgbImage::from_pixel(8, 8, image::Rgb([200, 20, 20]));
        assert!(!is_grayscale(&coloured));
    }

    #[test]
    #[ignore = "requires MANGA_SR_MODEL pointing at an ONNX super-resolution model"]
    fn configured_model_upscales_a_small_page() {
        let model = std::env::var("MANGA_SR_MODEL").expect("MANGA_SR_MODEL");
        let mut upscaler = Upscaler::load(std::path::Path::new(&model), None).unwrap();
        let image = RgbImage::from_fn(64, 64, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 4) as u8, 128])
        });
        let output = upscaler
            .upscale(
                &image,
                UpscaleOptions {
                    tile: 64,
                    overlap: 8,
                },
            )
            .unwrap();
        let scale = upscaler.scale();
        assert!(scale >= 1);
        assert_eq!(output.dimensions(), (64 * scale, 64 * scale));
        assert!(output.pixels().any(|pixel| pixel.0 != [0, 0, 0]));
    }

    #[test]
    fn byte_range_is_scaled_down() {
        let mut blend = Blend::new(1, 1);
        blend.composite(
            0,
            0,
            1,
            1,
            1,
            1,
            &[255. * 0.2, 255. * 0.4, 255. * 0.6],
            OutputRange::Byte,
            &[255],
            &[255],
        );
        assert_eq!(blend.finish().get_pixel(0, 0).0, [51, 102, 153]);
    }
}
