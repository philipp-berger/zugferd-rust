//! PDF embed/extract for ZUGFeRD / Factur-X (PDF/A-3b).

mod attachments;
pub mod embedder;
pub mod extract;
pub mod icc;
mod metadata;

pub use embedder::{embed_xml, EmbedOptions};
pub use extract::extract_xml;
