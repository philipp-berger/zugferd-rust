//! Extract embedded ZUGFeRD/Factur-X XML from a PDF.

use crate::error::ExtractError;
use flate2::read::ZlibDecoder;
use lopdf::{Document, Object};
use std::io::Read;

/// Well-known ZUGFeRD/Factur-X filenames in priority order.
const KNOWN_FILENAMES: &[&str] = &["factur-x.xml", "ZUGFeRD-invoice.xml", "zugferd-invoice.xml"];

/// Extract the embedded invoice XML from a ZUGFeRD/Factur-X PDF.
///
/// Search order:
/// 1. Any entry whose name matches a known ZUGFeRD filename (case-insensitive).
/// 2. The first entry whose name ends with `.xml`.
pub fn extract_xml(pdf: &[u8]) -> Result<String, ExtractError> {
    let doc = Document::load_mem(pdf).map_err(|e| ExtractError::PdfLoad(e.to_string()))?;

    // Walk catalog → Names → EmbeddedFiles → Names array
    let entries = collect_entries(&doc)?;
    if entries.is_empty() {
        return Err(ExtractError::NoEmbeddedFile);
    }

    // Priority 1: known filenames
    for known in KNOWN_FILENAMES {
        if let Some(entry) = entries
            .iter()
            .find(|(n, _)| n.to_lowercase() == known.to_lowercase())
        {
            return decode_stream(&doc, entry.1);
        }
    }

    // Priority 2: first .xml
    if let Some(entry) = entries
        .iter()
        .find(|(n, _)| n.to_lowercase().ends_with(".xml"))
    {
        return decode_stream(&doc, entry.1);
    }

    Err(ExtractError::NoEmbeddedFile)
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Collect (filename, filespec_object_id) pairs from the EmbeddedFiles name tree.
fn collect_entries(doc: &Document) -> Result<Vec<(String, lopdf::ObjectId)>, ExtractError> {
    // catalog /Names /EmbeddedFiles /Names  (flat array: name, ref, name, ref, …)
    let catalog = doc
        .catalog()
        .map_err(|e| ExtractError::PdfLoad(e.to_string()))?;

    let names_ref = catalog
        .get(b"Names")
        .map_err(|_| ExtractError::NoEmbeddedFile)?;

    let names_dict = doc
        .dereference(&names_ref.clone())
        .map_err(|_| ExtractError::NoEmbeddedFile)?
        .1
        .as_dict()
        .map_err(|_| ExtractError::NoEmbeddedFile)?
        .clone();

    let ef_ref = names_dict
        .get(b"EmbeddedFiles")
        .map_err(|_| ExtractError::NoEmbeddedFile)?;

    let ef_dict = doc
        .dereference(&ef_ref.clone())
        .map_err(|_| ExtractError::NoEmbeddedFile)?
        .1
        .as_dict()
        .map_err(|_| ExtractError::NoEmbeddedFile)?
        .clone();

    let names_arr = ef_dict
        .get(b"Names")
        .map_err(|_| ExtractError::NoEmbeddedFile)?
        .as_array()
        .map_err(|_| ExtractError::NoEmbeddedFile)?
        .clone();

    let mut entries = Vec::new();
    let mut i = 0;
    while i + 1 < names_arr.len() {
        let name = names_arr[i]
            .as_str()
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();

        let filespec_id = match &names_arr[i + 1] {
            Object::Reference(id) => *id,
            _ => {
                i += 2;
                continue;
            }
        };

        entries.push((name, filespec_id));
        i += 2;
    }

    Ok(entries)
}

/// Resolve filespec → EF/F stream → decompress → UTF-8 string.
fn decode_stream(doc: &Document, filespec_id: lopdf::ObjectId) -> Result<String, ExtractError> {
    let filespec = doc
        .get_object(filespec_id)
        .map_err(|e| ExtractError::Decode(e.to_string()))?
        .as_dict()
        .map_err(|e| ExtractError::Decode(e.to_string()))?
        .clone();

    let ef_ref = filespec
        .get(b"EF")
        .map_err(|_| ExtractError::Decode("missing /EF".to_string()))?;

    let ef_dict = doc
        .dereference(&ef_ref.clone())
        .map_err(|e| ExtractError::Decode(e.to_string()))?
        .1
        .as_dict()
        .map_err(|e| ExtractError::Decode(e.to_string()))?
        .clone();

    let f_ref = ef_dict
        .get(b"F")
        .map_err(|_| ExtractError::Decode("missing /EF/F".to_string()))?;

    let stream_id = match f_ref {
        Object::Reference(id) => *id,
        _ => return Err(ExtractError::Decode("/EF/F is not a reference".to_string())),
    };

    let stream = doc
        .get_object(stream_id)
        .map_err(|e| ExtractError::Decode(e.to_string()))?
        .as_stream()
        .map_err(|e| ExtractError::Decode(e.to_string()))?
        .clone();

    // Check for FlateDecode filter
    let has_flate = stream
        .dict
        .get(b"Filter")
        .ok()
        .map(|f| match f {
            Object::Name(n) => n == b"FlateDecode",
            _ => false,
        })
        .unwrap_or(false);

    let raw = stream.content.clone();

    let bytes = if has_flate {
        let mut decoder = ZlibDecoder::new(&raw[..]);
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|e| ExtractError::Decode(e.to_string()))?;
        out
    } else {
        raw
    };

    String::from_utf8(bytes).map_err(|e| ExtractError::Decode(e.to_string()))
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::embedder::{embed_xml, EmbedOptions};
    use lopdf::{dictionary, Document, Object};

    /// Build a minimal valid PDF with one empty page.
    fn minimal_pdf() -> Vec<u8> {
        let mut doc = Document::with_version("1.7");

        let pages_id = doc.new_object_id();
        let page_id = doc.new_object_id();

        let page = dictionary! {
            "Type" => Object::Name(b"Page".to_vec()),
            "Parent" => Object::Reference(pages_id),
            "MediaBox" => Object::Array(vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Integer(595),
                Object::Integer(842),
            ]),
        };
        doc.objects.insert(page_id, Object::Dictionary(page));

        let pages = dictionary! {
            "Type" => Object::Name(b"Pages".to_vec()),
            "Kids" => Object::Array(vec![Object::Reference(page_id)]),
            "Count" => Object::Integer(1),
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));

        let catalog_id = doc.new_object_id();
        let catalog = dictionary! {
            "Type" => Object::Name(b"Catalog".to_vec()),
            "Pages" => Object::Reference(pages_id),
        };
        doc.objects.insert(catalog_id, Object::Dictionary(catalog));

        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.trailer.set("Size", Object::Integer(10));

        let mut buf = Vec::new();
        doc.save_to(&mut buf).expect("save minimal pdf");
        buf
    }

    #[test]
    fn round_trip_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><Invoice>test-round-trip</Invoice>"#;
        let pdf = minimal_pdf();
        let embedded = embed_xml(&pdf, xml, EmbedOptions::default()).expect("embed_xml");
        let extracted = extract_xml(&embedded).expect("extract_xml");
        assert_eq!(extracted, xml);
    }

    fn assert_binary_header_comment(pdf: &[u8]) {
        let first_line_end = pdf.iter().position(|&b| b == b'\n').unwrap();
        let second = &pdf[first_line_end + 1..];
        assert_eq!(second[0], b'%');
        assert!(second[1..5].iter().all(|&b| b > 127));
    }

    #[test]
    fn embedded_file_subtype_is_escaped_once() {
        let embedded = embed_xml(&minimal_pdf(), "<x/>", EmbedOptions::default()).unwrap();
        let text = String::from_utf8_lossy(&embedded).to_ascii_lowercase();
        let subtype = regex::Regex::new(r"/subtype\s*/text#2fxml").unwrap();
        assert!(subtype.is_match(&text));
        assert!(!text.contains("#232f"));
    }

    #[test]
    fn header_has_pdfa_binary_comment() {
        let embedded = embed_xml(&minimal_pdf(), "<x/>", EmbedOptions::default()).unwrap();
        assert_binary_header_comment(&embedded);
    }

    #[test]
    fn ascii_header_comment_is_replaced_with_binary_one() {
        // Same length as lopdf's default mark line, so xref offsets stay valid.
        let mut pdf = minimal_pdf();
        let first_line_end = pdf.iter().position(|&b| b == b'\n').unwrap();
        pdf[first_line_end + 2..first_line_end + 6].copy_from_slice(b"abcd");
        let embedded = embed_xml(&pdf, "<x/>", EmbedOptions::default()).unwrap();
        assert_binary_header_comment(&embedded);
    }

    #[test]
    fn xrechnung_profile_is_rejected() {
        use crate::model::invoice::ZugferdProfile;
        let pdf = minimal_pdf();
        let opts = EmbedOptions {
            profile: Some(ZugferdProfile::Xrechnung),
            ..Default::default()
        };
        let result = embed_xml(&pdf, "<x/>", opts);
        assert!(matches!(
            result,
            Err(crate::error::EmbedError::XRechnungProfile)
        ));
    }

    #[test]
    fn unicode_preserved() {
        let xml =
            r#"<?xml version="1.0" encoding="UTF-8"?><Note>Ärger mit Sonderzeichen: €™©</Note>"#;
        let pdf = minimal_pdf();
        let embedded = embed_xml(&pdf, xml, EmbedOptions::default()).expect("embed");
        let extracted = extract_xml(&embedded).expect("extract");
        assert_eq!(extracted, xml);
    }
}
