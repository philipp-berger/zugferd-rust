//! Supporting documents and invoiced-object identifiers.
use serde::{Deserialize, Serialize};

/// BT-18 or BT-128 identifier and optional scheme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectReference {
    pub id: String,
    pub scheme: Option<String>,
}

/// BT-125 embedded supporting document. Content remains base64 text; parsing
/// does not decode, write files, fetch links or validate the media type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbeddedDocument {
    pub base64_data: String,
    pub mime_code: String,
    pub filename: String,
}

/// BG-24 supporting document, separate from an invoiced-object identifier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SupportingDocument {
    pub id: String,
    pub description: Option<String>,
    pub uri: Option<String>,
    pub attachment: Option<EmbeddedDocument>,
}
