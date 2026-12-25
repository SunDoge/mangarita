//! Local ONNX inference for text detection and OCR.
//!
//! The detector accepts Mangarita's fused text-NMS contract: BGR 0..255,
//! top-left letterbox and 114 padding.
mod ocr;
mod speech;
#[cfg(feature = "super-resolution")]
mod upscale;
pub use ocr::Ocr;
pub use speech::speech_direction;
#[cfg(feature = "super-resolution")]
pub use upscale::{DEFAULT_OVERLAP, DEFAULT_TILE, UpscaleOptions, Upscaler};

use image::RgbImage;
use manga_core::Rect;
use onyxrt::{
    model::{Dimension, Environment},
    session::Session,
    value::{Input, MemoryInfo, ValueMut},
};
use std::path::Path;

#[derive(Debug, snafu::Snafu)]
pub enum Error {
    #[snafu(display("OnyxRT 推理失败：{message}"))]
    Runtime { message: String },
    #[snafu(display("ONNX Runtime 动态库加载失败：{message}"))]
    Library { message: String },
    #[snafu(display(
        "模型不符合 Mangarita fused-NMS 契约，要求 images/confidence/nms_threshold 和 [N,6] 输出"
    ))]
    Contract,
    #[cfg(feature = "super-resolution")]
    #[snafu(display("超分模型契约不符：{message}"))]
    Model { message: String },
    #[snafu(display("OCR 模型契约不符：{message}"))]
    Ocr { message: String },
}
pub(crate) fn runtime_error(error: impl std::fmt::Display) -> Error {
    Error::Runtime {
        message: error.to_string(),
    }
}

/// Create an OnyxRT environment, optionally using an exact native runtime.
pub(crate) fn init_runtime(library: Option<&Path>) -> Result<Environment, Error> {
    let mut builder = Environment::builder().name("mangarita");
    if let Some(library) = library {
        builder = builder.library_path(library);
    }
    builder.build().map_err(|error| Error::Library {
        message: error.to_string(),
    })
}

pub(crate) fn dimensions(shape: &[Dimension]) -> Vec<i64> {
    shape
        .iter()
        .map(|dimension| match dimension {
            Dimension::Fixed(value) => i64::try_from(*value).unwrap_or(-1),
            Dimension::Symbolic(_) | Dimension::Dynamic => -1,
        })
        .collect()
}
#[derive(Debug, Clone)]
pub struct Detection {
    pub rect: Rect,
    pub confidence: f32,
}
pub struct Detector {
    session: Session,
    environment: Environment,
    output: String,
    size: u32,
}
impl Detector {
    pub fn load(model: &Path, library: Option<&Path>) -> Result<Self, Error> {
        let environment = init_runtime(library)?;
        let session = environment
            .session_builder()
            .intra_threads(2)
            .build_from_file(model)
            .map_err(runtime_error)?;
        let inputs = session.inputs().map_err(runtime_error)?;
        for required in ["images", "confidence", "nms_threshold"] {
            if !inputs.iter().any(|input| input.name() == required) {
                return Err(Error::Contract);
            }
        }
        let size = match inputs
            .iter()
            .find(|input| input.name() == "images")
            .map(|input| dimensions(input.dimensions()))
        {
            Some(shape)
                if shape.len() == 4
                    && shape[0] == 1
                    && shape[1] == 3
                    && shape[2] > 0
                    && shape[2] == shape[3] =>
            {
                shape[2] as u32
            }
            _ => return Err(Error::Contract),
        };
        let outputs = session.outputs().map_err(runtime_error)?;
        let output = outputs.first().ok_or(Error::Contract)?.name().to_owned();
        Ok(Self {
            session,
            environment,
            output,
            size,
        })
    }
    pub fn detect(
        &mut self,
        image: &RgbImage,
        confidence: f32,
        nms: f32,
    ) -> Result<Vec<Detection>, Error> {
        if image.width() == 0 || image.height() == 0 || !confidence.is_finite() || !nms.is_finite()
        {
            return Err(Error::Contract);
        }
        let (mut data, ratio) = preprocess(image, self.size);
        let mut confidence_data = [confidence];
        let mut nms_data = [nms];
        let memory = MemoryInfo::cpu(&self.environment).map_err(runtime_error)?;
        let image_tensor = ValueMut::tensor(
            self.environment.clone(),
            &memory,
            &mut data,
            [1, 3, i64::from(self.size), i64::from(self.size)],
        )
        .map_err(runtime_error)?;
        let threshold =
            ValueMut::tensor(self.environment.clone(), &memory, &mut confidence_data, [])
                .map_err(runtime_error)?;
        let nms_tensor = ValueMut::tensor(self.environment.clone(), &memory, &mut nms_data, [])
            .map_err(runtime_error)?;
        let inputs = [
            Input::new("images", &image_tensor).map_err(runtime_error)?,
            Input::new("confidence", &threshold).map_err(runtime_error)?,
            Input::new("nms_threshold", &nms_tensor).map_err(runtime_error)?,
        ];
        let outputs = self
            .session
            .run(&inputs, &[self.output.as_str()])
            .map_err(runtime_error)?;
        let output = outputs.first().ok_or(Error::Contract)?;
        let tensor_info = output.tensor_info().map_err(runtime_error)?;
        let shape = tensor_info.shape();
        let data = output.as_slice::<f32>().map_err(runtime_error)?;
        if shape.len() != 2 || shape[1] != 6 {
            return Err(Error::Contract);
        }
        Ok(data
            .as_chunks::<6>()
            .0
            .iter()
            .filter_map(|row| {
                if !row[4].is_finite() || row[4] < confidence || row[5] != 0. {
                    return None;
                }
                let rect = Rect([
                    row[0] / ratio,
                    row[1] / ratio,
                    row[2] / ratio,
                    row[3] / ratio,
                ])
                .clamped(image.width(), image.height())?;
                Some(Detection {
                    rect,
                    confidence: row[4],
                })
            })
            .collect())
    }
}
/// Half-pixel bilinear sampling using image's existing interpolation kernel.
/// Unlike resize(Triangle), this does not widen the filter on downscaling,
/// matching the sampling convention used by the model's OpenCV INTER_LINEAR.
/// OpenCV's integer rounding can still differ by one intensity level.
///
/// # Panics
/// Panics if source or destination dimensions are zero.
pub fn resize_linear(image: &RgbImage, width: u32, height: u32) -> RgbImage {
    assert!(image.width() > 0 && image.height() > 0 && width > 0 && height > 0);
    RgbImage::from_fn(width, height, |x, y| {
        image::imageops::sample_bilinear(
            image,
            (x as f32 + 0.5) / width as f32,
            (y as f32 + 0.5) / height as f32,
        )
        .expect("nonempty image and normalized pixel-centre coordinates")
    })
}
/// Top-left letterbox, uint8 bilinear resize, then planar BGR in 0..255.
pub fn preprocess(image: &RgbImage, size: u32) -> (Vec<f32>, f32) {
    // Match Python's float64 ratio before truncating resize dimensions.
    let ratio = (size as f64 / image.width() as f64).min(size as f64 / image.height() as f64);
    let width = (image.width() as f64 * ratio).floor().max(1.) as u32;
    let height = (image.height() as f64 * ratio).floor().max(1.) as u32;
    assert!(image.width() > 0 && image.height() > 0 && size > 0);
    let plane = (size as usize).pow(2);
    let mut data = vec![114.; 3 * plane];
    let (blue, rest) = data.split_at_mut(plane);
    let (green, red) = rest.split_at_mut(plane);
    let source_width = image.width() as usize;
    let source_height = image.height() as usize;
    let (pixels, _) = image.as_raw().as_chunks::<3>();
    let columns: Vec<_> = (0..width)
        .map(|x| bilinear_axis(x, width, source_width))
        .collect();
    for y in 0..height {
        let (top, bottom, near_y, far_y) = bilinear_axis(y, height, source_height);
        let top = &pixels[top * source_width..][..source_width];
        let bottom = &pixels[bottom * source_width..][..source_width];
        let start = y as usize * size as usize;
        let end = start + width as usize;
        let output = blue[start..end]
            .iter_mut()
            .zip(&mut green[start..end])
            .zip(&mut red[start..end]);
        for (&(left, right, near_x, far_x), ((b, g), r)) in columns.iter().zip(output) {
            let weights = [
                near_x * near_y,
                near_x * far_y,
                far_x * near_y,
                far_x * far_y,
            ];
            let samples = [top[left], bottom[left], top[right], bottom[right]];
            let sample = |channel: usize| {
                let value = weights[0] * f32::from(samples[0][channel])
                    + weights[1] * f32::from(samples[1][channel])
                    + weights[2] * f32::from(samples[2][channel])
                    + weights[3] * f32::from(samples[3][channel]);
                // Match uint8 interpolation rounding without converting the final result twice.
                let whole = f32::from(value as u8);
                whole + f32::from(value - whole >= 0.5)
            };
            *b = sample(2);
            *g = sample(1);
            *r = sample(0);
        }
    }
    (data, ratio as f32)
}
// Match image::imageops::sample_bilinear's pixel-centre and border arithmetic.
fn bilinear_axis(index: u32, resized: u32, source: usize) -> (usize, usize, f32, f32) {
    let normalized = (index as f32 + 0.5) / resized as f32;
    let position = (source as f32 * normalized - 0.5).clamp(0., (source - 1) as f32);
    let low = position as usize;
    (
        low,
        (low + 1).min(source - 1),
        (low + 1) as f32 - position,
        position - low as f32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opencv_linear_checkerboard_fixture_without_downscale_antialiasing() {
        // OpenCV 4.x INTER_LINEAR reference, generated once; no OpenCV runtime needed.
        let dark = [0, 20, 40];
        let light = [255, 180, 120];
        let pixels = RgbImage::from_raw(
            3,
            3,
            [dark, light, dark, light, dark, light, dark, light, dark].concat(),
        )
        .unwrap();
        let actual = resize_linear(&pixels, 2, 2);
        let expected = [96u8, 80, 70].repeat(4);
        for (a, b) in actual.as_raw().iter().zip(expected) {
            assert!(a.abs_diff(b) <= 1);
        }
    }
    #[test]
    fn bilinear_pixel_centres_and_border_clamping() {
        let pixels = RgbImage::from_raw(
            2,
            2,
            vec![0, 20, 40, 100, 120, 140, 200, 220, 240, 100, 120, 140],
        )
        .unwrap();
        assert_eq!(
            resize_linear(&pixels, 1, 1).get_pixel(0, 0).0,
            [100, 120, 140]
        );
        let enlarged = resize_linear(&pixels, 4, 4);
        assert_eq!(enlarged.get_pixel(0, 0), pixels.get_pixel(0, 0));
        assert_eq!(enlarged.get_pixel(3, 3), pixels.get_pixel(1, 1));
        assert_eq!(resize_linear(&pixels, 2, 2), pixels);
    }
    #[test]
    fn each_spatial_pixel_is_written_in_bgr_chw_order() {
        let image = RgbImage::from_raw(2, 1, vec![10, 30, 50, 20, 40, 60]).unwrap();
        let (data, ratio) = preprocess(&image, 2);
        assert_eq!(ratio, 1.);
        assert_eq!(
            data,
            vec![
                50., 60., 114., 114., 30., 40., 114., 114., 10., 20., 114., 114.
            ]
        );
    }
    #[test]
    fn fused_preprocess_matches_resize_then_pack() {
        for (width, height, size) in [(7, 5, 3), (3, 7, 9), (1, 13, 8), (13, 1, 8), (5, 5, 5)] {
            let image = RgbImage::from_fn(width, height, |x, y| {
                image::Rgb([
                    (x * 17 + y * 11) as u8,
                    (x * 3 + y * 19) as u8,
                    (x * 7 + y * 5) as u8,
                ])
            });
            let ratio =
                (f64::from(size) / f64::from(width)).min(f64::from(size) / f64::from(height));
            let resized = resize_linear(
                &image,
                (f64::from(width) * ratio).floor().max(1.) as u32,
                (f64::from(height) * ratio).floor().max(1.) as u32,
            );
            let plane = (size as usize).pow(2);
            let mut expected = vec![114.; plane * 3];
            for (x, y, pixel) in resized.enumerate_pixels() {
                for channel in 0..3 {
                    expected[channel * plane + (y * size + x) as usize] =
                        f32::from(pixel[2 - channel]);
                }
            }
            assert_eq!(preprocess(&image, size), (expected, ratio as f32));
        }
    }

    #[test]
    fn bgr_top_left_and_padding_are_not_rgb_normalization() {
        let image = RgbImage::from_pixel(4, 2, image::Rgb([10, 20, 30]));
        let (data, r) = preprocess(&image, 4);
        assert_eq!(r, 1.);
        assert_eq!(data[0], 30.);
        assert_eq!(data[16], 20.);
        assert_eq!(data[32], 10.);
        assert_eq!(data[8], 114.);
    }
}
