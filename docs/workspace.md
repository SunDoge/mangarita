# Workspace boundaries

- `manga-core`: project/page/region data, revision tickets and project persistence.
- `manga-inference`: local ONNX text-region detection, Japanese manga OCR and image preprocessing.
- `manga-ai`: text translation and the optional direct-image translation workflow over an OpenAI-compatible Chat Completions API.
- `manga-typeset`: first-version vertical text composition and PNG export.
- `manga-service`: reusable background jobs (detection, translation, preview and export), settings, local credentials and SQLite detection cache.
- `apps/reader`: primary Plico interface with headless detection and OCR; imports the shared service.

`manga-ai::Config` accepts a base URL, API key, vision model and text model. OpenRouter is the initial default, not the crate's protocol or identity. Other compatible endpoints can be configured in the interface. Model names are provider-specific: switching the endpoint also requires choosing that provider's model IDs. An official text-only model cannot perform OCR; image steps require a vision-capable model. Providers using a different wire protocol will require an adapter.

Only the default OpenRouter endpoint uses its model modality catalogue and `reasoning` extension. Generic endpoints receive the standard chat-completions fields. API keys are session-local and are not included in saved projects.

Models, native ONNX Runtime libraries and generated reports belong in ignored `models/` and `reports/` directories.
