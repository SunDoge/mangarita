# Workspace boundaries

- `manga-core`: project/page/region data, revision tickets and project persistence.
- `manga-inference`: local ONNX text-region detection, Japanese manga OCR and image preprocessing.
- `manga-ai`: text translation and the optional direct-image translation workflow over OpenAI-compatible Chat Completions or Anthropic-compatible Messages.
- `manga-typeset`: horizontal and vertical text composition and PNG export.
- `manga-service`: reusable background jobs (detection, translation, preview and export), settings, local credentials and SQLite detection cache.
- `apps/reader`: primary Plico interface with headless detection and OCR; imports the shared service.

## Reader

`Workspace` coordinates the window, routing and the project. Keep page-specific
behavior in the following modules.

- `document` owns the open/save revision guards and recent files. A background
  history write reports its own result, so it cannot fail the active job.
- `editor` owns selection and draft text. Commit edits to the old selection
  before applying a selection change from the same frame.
- `canvas` and `thumbnails` own the displayed page, overlay and preview cache.
- `models`, `recognition` and `providers` own configuration and work scheduling.
  `runtime` drains worker events and tracks the single foreground operation.

The panels in `pages/` and `reader_ui/` borrow their display data and input
buffers, then return actions to their parent. Only the provider form needs a
secret input. The service picker receives display names and indices
into the unfiltered list.

The reader performs OCR locally. It sends text to the selected provider only when the user asks for a translation. Each translation job snapshots the protocol, endpoint, credentials and model. The DeepSeek preset uses Chat Completions. Provider-specific extensions are confined to their corresponding endpoints.

The service stores named providers, their enabled flags and the reader selection together in `credentials.json`. Projects contain no provider credentials. See [translation settings](translation-fill.md#翻译服务商).

Models, native ONNX Runtime libraries and generated reports belong in ignored `models/` and `reports/` directories.
