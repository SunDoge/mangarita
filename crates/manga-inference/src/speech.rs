//! Writing direction of an existing speech crop.
use image::RgbImage;
use manga_core::WritingDirection;

/// Infer the direction from inter-line whitespace in an original speech crop.
pub fn speech_direction(image: &RgbImage) -> WritingDirection {
    let mut rows = vec![0_u32; image.height() as usize];
    let mut columns = vec![0_u32; image.width() as usize];
    for (x, y, pixel) in image.enumerate_pixels() {
        let low = pixel[0].min(pixel[1]).min(pixel[2]);
        let high = pixel[0].max(pixel[1]).max(pixel[2]);
        if high < 150 && high - low < 35 {
            rows[y as usize] += 1;
            columns[x as usize] += 1;
        }
    }

    let whitespace = |profile: &[u32]| {
        let limit = profile.iter().copied().max().unwrap_or(0) / 20;
        let start = profile.iter().position(|&value| value > limit);
        let end = profile.iter().rposition(|&value| value > limit);
        let Some(trimmed) = start.zip(end).map(|(start, end)| &profile[start..=end]) else {
            return (0., 0);
        };
        let minimum = (trimmed.len() * 22 / 1000).max(2);
        let gaps: usize = trimmed
            .split(|&value| value > limit)
            .filter(|gap| gap.len() >= minimum)
            .map(|gap| gap.len())
            .sum();
        (gaps as f32 / trimmed.len() as f32, trimmed.len())
    };
    let (row_gaps, height) = whitespace(&rows);
    let (column_gaps, width) = whitespace(&columns);
    if height == 0 || width == 0 {
        return WritingDirection::Auto;
    }
    let aspect = width as f32 / height as f32;
    if aspect > 2.7 || (aspect >= 1. / 2.7 && row_gaps > column_gaps + 0.07) {
        WritingDirection::Horizontal
    } else if aspect < 1. / 2.7 || column_gaps > row_gaps + 0.07 {
        WritingDirection::Vertical
    } else {
        WritingDirection::Auto
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_multiline_balloons_follow_the_original_lettering() {
        let horizontal = RgbImage::from_fn(60, 60, |x, y| {
            let inside = (12..48).contains(&x) && ((9..19).contains(&y) || (38..48).contains(&y));
            image::Rgb(if inside { [10; 3] } else { [255; 3] })
        });
        assert_eq!(speech_direction(&horizontal), WritingDirection::Horizontal);
        assert_eq!(
            speech_direction(&image::imageops::rotate90(&horizontal)),
            WritingDirection::Vertical
        );
    }
}
