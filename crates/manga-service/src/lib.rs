//! Reusable native application services, independent of the reader UI.
//! Owns inference, remote jobs, image composition and credentials.
mod detection_cache;
pub mod model_catalog;
pub mod settings;
pub mod worker;
