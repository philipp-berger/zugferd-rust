//! CII + UBL serializers.

pub mod cii;
pub mod cii_sections;
pub mod cii_xrechnung;
pub mod ubl;
pub mod ubl_sections;

pub use cii::serialize_to_xml;
pub use cii_xrechnung::serialize_cii_xrechnung;
pub use ubl::serialize_to_ubl;

/// XML-escape text content / attribute values (`& < > " '`).
pub(crate) fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}
