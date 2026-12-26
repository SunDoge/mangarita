//! Local Japanese manga OCR using Mangarita's end-to-end BeamSearch contract.

use image::{RgbImage, imageops::FilterType};
use onyxrt::{
    model::{ElementType, Environment},
    provider::{ExecutionMode, GraphOptimizationLevel},
    session::Session,
    value::{Input, MemoryInfo, ValueMut},
};
use std::{fs, path::Path};

use crate::{Error, dimensions, init_runtime, runtime_error};

const CHANNELS: usize = 3;
const VISUAL_STRIDE: usize = 16;

/// A loaded end-to-end OCR model and its character vocabulary.
pub struct Ocr {
    session: Session,
    environment: Environment,
    characters: Vec<String>,
    size: usize,
    output: String,
}

impl Ocr {
    /// Always use the paired JSON. Reject a different character ordering when
    /// the ONNX exporter declares the expected vocabulary ID.
    pub fn load(model: &Path, vocab: &Path, library: Option<&Path>) -> Result<Self, Error> {
        let environment = init_runtime(library)?;
        let session = environment
            .session_builder()
            .intra_threads(8)
            .inter_threads(1)
            .execution_mode(ExecutionMode::Sequential)
            .graph_optimization(GraphOptimizationLevel::All)
            .build_from_file(model)
            .map_err(runtime_error)?;
        let inputs = session.inputs().map_err(runtime_error)?;
        for required in ["image", "attention_mask"] {
            let input = inputs
                .iter()
                .find(|input| input.name() == required)
                .ok_or_else(|| contract(format!("缺少输入 {required}")))?;
            if input.element_type() != ElementType::Int32 {
                return Err(contract(format!("输入 {required} 必须是 int32")));
            }
        }
        let image = inputs
            .iter()
            .find(|input| input.name() == "image")
            .expect("validated above");
        let shape = dimensions(image.dimensions());
        if shape.len() != 2 || shape[0] != 1 || shape[1] <= 0 {
            return Err(contract("image 输入必须是固定形状 [1, 3*H*W]"));
        }
        let pixels = usize::try_from(shape[1])
            .ok()
            .and_then(|length| length.checked_div(CHANNELS))
            .ok_or_else(|| contract("image 输入长度无效"))?;
        let size = (pixels as f64).sqrt() as usize;
        if size * size != pixels || !size.is_multiple_of(VISUAL_STRIDE) {
            return Err(contract("OCR 输入边长必须是 16 的倍数"));
        }
        let outputs = session.outputs().map_err(runtime_error)?;
        let output = outputs
            .iter()
            .find(|output| output.name() == "sequences")
            .ok_or_else(|| contract("缺少 sequences 输出"))?;
        if output.element_type() != ElementType::Int32 {
            return Err(contract("sequences 输出必须是 int32"));
        }
        let metadata = session.metadata().map_err(runtime_error)?;
        let expected = metadata
            .custom("manga_ocr.vocab_sha256")
            .map_err(runtime_error)?;
        let document = fs::read_to_string(vocab)
            .map_err(|error| contract(format!("无法读取词表 {}：{error}", vocab.display())))?;
        let characters = parse_vocabulary(&document, expected.as_deref())?;
        Ok(Self {
            session,
            environment,
            characters,
            size,
            output: output.name().to_owned(),
        })
    }

    pub fn input_size(&self) -> usize {
        self.size
    }

    pub fn recognize(&self, image: &RgbImage) -> Result<String, Error> {
        if image.width() == 0 || image.height() == 0 {
            return Err(contract("不能识别空图片"));
        }
        let (mut image_data, mut mask_data) = prepare(image, self.size);
        let memory = MemoryInfo::cpu(&self.environment).map_err(runtime_error)?;
        let length = i64::try_from(image_data.len()).map_err(|_| contract("OCR 输入过大"))?;
        let image_value = ValueMut::tensor(
            self.environment.clone(),
            &memory,
            &mut image_data,
            [1, length],
        )
        .map_err(runtime_error)?;
        let mask_value = ValueMut::tensor(
            self.environment.clone(),
            &memory,
            &mut mask_data,
            [1, length],
        )
        .map_err(runtime_error)?;
        let inputs = [
            Input::new("image", &image_value).map_err(runtime_error)?,
            Input::new("attention_mask", &mask_value).map_err(runtime_error)?,
        ];
        let outputs = self
            .session
            .run(&inputs, &[self.output.as_str()])
            .map_err(runtime_error)?;
        let tokens = outputs
            .first()
            .ok_or_else(|| contract("OCR 没有返回序列"))?
            .as_slice::<i32>()
            .map_err(runtime_error)?;
        Ok(decode(tokens, &self.characters))
    }
}

fn parse_vocabulary(document: &str, expected: Option<&str>) -> Result<Vec<String>, Error> {
    let value: serde_json::Value = serde_json::from_str(document)
        .map_err(|error| contract(format!("词表 JSON 无效：{error}")))?;
    if let Some(expected) = expected
        && value.get("Sha256").and_then(serde_json::Value::as_str) != Some(expected)
    {
        return Err(contract("词表与 OCR 模型版本不匹配"));
    }
    let characters = value
        .get("Characters")
        .and_then(serde_json::Value::as_array)
        .filter(|chars| !chars.is_empty())
        .ok_or_else(|| contract("词表缺少有效的 Characters 数组"))?;
    characters
        .iter()
        .map(|character| {
            character
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| contract("Characters 必须全部为字符串"))
        })
        .collect()
}

fn prepare(source: &RgbImage, size: usize) -> (Vec<i32>, Vec<i32>) {
    let scale = (size as f64 / source.width() as f64).min(size as f64 / source.height() as f64);
    let width = ((source.width() as f64 * scale).round() as usize).clamp(1, size);
    let height = ((source.height() as f64 * scale).round() as usize).clamp(1, size);
    let left = (size - width) / 2;
    let top = (size - height) / 2;
    let resized =
        image::imageops::resize(source, width as u32, height as u32, FilterType::Triangle);
    let mut canvas = RgbImage::from_pixel(size as u32, size as u32, image::Rgb([255; 3]));
    image::imageops::replace(&mut canvas, &resized, left as i64, top as i64);

    let plane = size * size;
    let mut nchw = vec![0_i32; CHANNELS * plane];
    for (index, pixel) in canvas.pixels().enumerate() {
        nchw[index] = i32::from(pixel[0]);
        nchw[plane + index] = i32::from(pixel[1]);
        nchw[2 * plane + index] = i32::from(pixel[2]);
    }
    let mut mask = vec![1_i32; nchw.len()];
    let grid = size / VISUAL_STRIDE;
    for y in 0..grid {
        for x in 0..grid {
            let outside = x * VISUAL_STRIDE >= left + width
                || (x + 1) * VISUAL_STRIDE <= left
                || y * VISUAL_STRIDE >= top + height
                || (y + 1) * VISUAL_STRIDE <= top;
            mask[y * grid + x] = i32::from(!outside);
        }
    }
    (nchw, mask)
}

fn decode(sequence: &[i32], characters: &[String]) -> String {
    let mut text = String::new();
    for &token in sequence {
        if token == 0 || token == 2 {
            break;
        }
        if token >= 4 {
            text.push_str(
                characters
                    .get((token - 4) as usize)
                    .map(String::as_str)
                    .unwrap_or("�"),
            );
        }
    }
    text
}

fn contract(message: impl Into<String>) -> Error {
    Error::Ocr {
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_vocabulary_must_match_the_model() {
        let doc = r#"{"Characters":["あ","い"],"Sha256":"v1"}"#;
        assert_eq!(parse_vocabulary(doc, Some("v1")).unwrap(), ["あ", "い"]);
        assert!(parse_vocabulary(doc, Some("v2")).is_err());
        assert!(parse_vocabulary(r#"{"Characters":[]}"#, None).is_err());
        assert!(parse_vocabulary(r#"{"Characters":["あ"]}"#, Some("v1")).is_err());
        assert!(parse_vocabulary(r#"{"Characters":["あ"]}"#, None).is_ok());
    }

    #[test]
    fn decodes_characters_and_stops_at_eos() {
        assert_eq!(
            decode(&[1, 4, 5, 2, 6], &["あ".into(), "い".into(), "う".into()]),
            "あい"
        );
    }

    #[test]
    fn preparation_is_flat_rgb_nchw_with_visual_mask() {
        let image = RgbImage::from_pixel(16, 8, image::Rgb([10, 20, 30]));
        let (pixels, mask) = prepare(&image, 16);
        assert_eq!(pixels.len(), 3 * 16 * 16);
        assert_eq!(pixels[0], 255);
        assert_eq!(pixels[16 * 4], 10);
        assert_eq!(pixels[16 * 16 + 16 * 4], 20);
        assert_eq!(pixels[2 * 16 * 16 + 16 * 4], 30);
        assert_eq!(mask[0], 1);
    }
}
