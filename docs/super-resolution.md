# Manga super-resolution

`manga-inference::Upscaler` runs a local ONNX super-resolution model through
ONNX Runtime. This experiment is available through the separately enabled
`upscale_probe` example. No network request is made during inference.

## Model contract

- One float32 input and one float32 output.
- NCHW layout, `[1, 3, H, W]`.
- RGB values in `0..1` on input. Images are padded at the right/bottom edge
  with the last pixel and cropped back after inference.
- The output height and width must both be an integer multiple of the input
  tile. Scale 1x (restoration) is accepted.
- Spatial input dimensions may be dynamic (`-1`) or fixed. A fixed model must
  have a square input; the loader uses that edge as the tile and ignores the
  configured tile size.
- The output range is detected from the first tile: values above `1.5` are
  treated as `0..255`, otherwise `0..1`.

Models are configured by path; the loader does not assume a filename. This
also allows a colour upscaler to be used instead of the default black-and-white
manga model.

## Recommended manga model

[MangaJaNai V1](https://github.com/the-database/MangaJaNai) is trained on
digital black-and-white manga, including halftone restoration. The ONNX
conversions are available at
[`haesslerian/MangaJaNai_V1_ONNX`](https://huggingface.co/haesslerian/MangaJaNai_V1_ONNX).
The default is the 2x 1920p variant, aimed at pages around 1920 px high:

```sh
./scripts/download-manga-sr-model.sh
# or with another proxy / direct connection:
PROXY=http://127.0.0.1:7890 ./scripts/download-manga-sr-model.sh
PROXY= ./scripts/download-manga-sr-model.sh
```

The script writes `models/mangajanai_2x_1920.onnx` (ignored by git), verifies
its SHA-256, and downloads only the model. The model is **CC-BY-NC-4.0**; it is
not redistributed here. Choose the 1200p–2048p variant that best matches the
source page height, or the 4x variants for a larger output. The
[OpenModelDB manga catalogue](https://openmodeldb.info/?t=manga) is a good place
to find further manga and colour models; models published as `.pth` need an
ONNX export that follows the contract above.

MangaJaNai is trained on black-and-white manga, so its own output is
grayscale. When the source page has visible chroma and the model output is
neutral, the upscaler automatically recombines the source's chroma (resized to
the output size, BT.601) with the model's luminance. Black-and-white pages stay
grayscale, and colour pages keep their colour while gaining the model's line
and halftone detail. A genuinely colour-capable ONNX model (for example an
IllustrationJaNai or Real-ESRGAN anime conversion) can be used through the
same setting when its own colour output is preferred.

## Tiling

Page-sized inference is split into overlapping tiles instead of one large
tensor. The defaults are a 512 px tile with 16 px overlap; both are editable in
Settings. Each tile is padded to the full tile size, and the overlapping
output is blended with a linear feather weight, so last-row/column tiles do
not shift the result. Fixed-size models always use their declared edge size.

On the local CPU reference run, a 1654×1170 page produced 3308×2340 at 2x in
about 61 seconds with the 512 px / 16 px defaults. Tile size trades memory and
speed for context; very small tiles can lose global line structure.

## Developer example

```sh
cargo run -p manga-inference --features super-resolution --example upscale_probe -- \
  --input page.png --model models/mangajanai_2x_1920.onnx --output page-2x.png
```
