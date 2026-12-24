//! Unified invoice receiver — detect syntax, parse XML, or extract from PDF.

use crate::error::{ExtractError, ParseError};
use crate::model::invoice::Invoice;
use crate::parser::cii::parse_cii_root;
use crate::parser::ubl::parse_ubl_root;
use crate::pdf::extract::extract_xml;

/// The e-invoice XML syntax detected in a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EinvoiceSyntax {
    Cii,
    Ubl,
}

/// Input variants accepted by [`receive_invoice`].
#[derive(Debug)]
pub enum ReceiverInput {
    Bytes(Vec<u8>),
    Text(String),
}

/// Detect syntax from the document root and its namespace, independent of prefix.
///
/// Namespace-free roots remain accepted for compatibility. Malformed XML returns
/// [`ParseError::MalformedXml`]; unrelated roots or namespaces are unrecognized.
pub fn detect_xml_syntax(xml: &str) -> Result<EinvoiceSyntax, ParseError> {
    detect_root_syntax(parse_xml(xml)?.root_element())
}

fn parse_xml(xml: &str) -> Result<roxmltree::Document<'_>, ParseError> {
    roxmltree::Document::parse(xml).map_err(|e| ParseError::MalformedXml(e.to_string()))
}

fn detect_root_syntax(root: roxmltree::Node<'_, '_>) -> Result<EinvoiceSyntax, ParseError> {
    match (root.tag_name().name(), root.tag_name().namespace()) {
        (
            "CrossIndustryInvoice",
            None | Some("urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100"),
        ) => Ok(EinvoiceSyntax::Cii),
        ("Invoice", None | Some("urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"))
        | (
            "CreditNote",
            None | Some("urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2"),
        ) => Ok(EinvoiceSyntax::Ubl),
        _ => Err(ParseError::UnrecognizedSyntax),
    }
}

/// Detect syntax and parse `xml` into an [`Invoice`].
pub fn parse_invoice_xml(xml: &str) -> Result<Invoice, ParseError> {
    let doc = parse_xml(xml)?;
    let root = doc.root_element();
    match detect_root_syntax(root)? {
        EinvoiceSyntax::Cii => parse_cii_root(root, None),
        EinvoiceSyntax::Ubl => parse_ubl_root(root),
    }
}

/// Receive an invoice from either raw XML text or PDF bytes.
///
/// - [`ReceiverInput::Text`] — parsed directly as XML.
/// - [`ReceiverInput::Bytes`] — must start with `%PDF` magic bytes (`25 50 44 46`);
///   the embedded XML is extracted then parsed.
pub fn receive_invoice(input: ReceiverInput) -> Result<Invoice, ParseError> {
    match input {
        ReceiverInput::Text(xml) => parse_invoice_xml(&xml),
        ReceiverInput::Bytes(bytes) => {
            // %PDF magic: 0x25 0x50 0x44 0x46
            if bytes.len() < 4 || &bytes[..4] != b"%PDF" {
                return Err(ParseError::NotAPdf);
            }
            let xml = extract_xml(&bytes).map_err(|e| match e {
                ExtractError::PdfLoad(msg) => ParseError::PdfExtraction(msg),
                ExtractError::NoEmbeddedFile => {
                    ParseError::PdfExtraction("no embedded XML file found".to_string())
                }
                ExtractError::Decode(msg) => ParseError::PdfExtraction(msg),
            })?;
            parse_invoice_xml(&xml)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const CII_GOLDEN: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/en16931/invoice.xml"
    );
    const UBL_GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/ubl/invoice.xml");

    fn read_golden(path: &str) -> String {
        fs::read_to_string(path).unwrap_or_else(|_| panic!("golden file missing: {path}"))
    }

    // --- detect_xml_syntax ---

    #[test]
    fn detect_cii_golden() {
        let xml = read_golden(CII_GOLDEN);
        assert_eq!(detect_xml_syntax(&xml).unwrap(), EinvoiceSyntax::Cii);
    }

    #[test]
    fn detect_ubl_golden() {
        let xml = read_golden(UBL_GOLDEN);
        assert_eq!(detect_xml_syntax(&xml).unwrap(), EinvoiceSyntax::Ubl);
    }

    #[test]
    fn detect_unrecognized() {
        let xml = "<Foo><Bar/></Foo>";
        assert!(matches!(
            detect_xml_syntax(xml),
            Err(ParseError::UnrecognizedSyntax)
        ));
    }

    #[test]
    fn detect_ubl_by_namespace() {
        let xml = r#"<?xml version="1.0"?>
<Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"></Invoice>"#;
        assert_eq!(detect_xml_syntax(xml).unwrap(), EinvoiceSyntax::Ubl);
    }

    #[test]
    fn detect_ubl_by_tag() {
        // No UBL namespace — relies on the regex fallback.
        // Root-name compatibility now replaces that fallback.
        let xml = r#"<Invoice xmlns:cac="foo"><cac:ID>1</cac:ID></Invoice>"#;
        assert_eq!(detect_xml_syntax(xml).unwrap(), EinvoiceSyntax::Ubl);
    }

    #[test]
    fn detect_long_multibyte_prefix() {
        let xml = format!("<!--{}é--><Invoice/>", " ".repeat(4091));
        assert_eq!(detect_xml_syntax(&xml).unwrap(), EinvoiceSyntax::Ubl);
    }

    #[test]
    fn detect_uses_root_not_comments_or_descendants() {
        for xml in [
            "<!-- CrossIndustryInvoice --><Invoice/>",
            "<Invoice><Note>CrossIndustryInvoice</Note></Invoice>",
        ] {
            assert_eq!(detect_xml_syntax(xml).unwrap(), EinvoiceSyntax::Ubl);
        }
        for xml in [
            "<Order><Invoice/></Order>",
            "<Invoice xmlns=\"urn:unrelated\"/>",
            "<Foo xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:Invoice-2\"/>",
        ] {
            assert!(matches!(
                detect_xml_syntax(xml),
                Err(ParseError::UnrecognizedSyntax)
            ));
        }
    }

    #[test]
    fn detect_malformed_long_prefix_returns_error() {
        let xml = format!("<!--{}é", " ".repeat(4091));
        assert!(matches!(
            detect_xml_syntax(&xml),
            Err(ParseError::MalformedXml(_))
        ));
    }

    // --- parse_invoice_xml ---

    #[test]
    fn parse_cii_round_trip() {
        let xml = read_golden(CII_GOLDEN);
        let invoice = parse_invoice_xml(&xml).expect("CII parse failed");
        assert!(!invoice.header.id.is_empty());
    }

    #[test]
    fn parse_ubl_round_trip() {
        let xml = read_golden(UBL_GOLDEN);
        let invoice = parse_invoice_xml(&xml).expect("UBL parse failed");
        assert!(!invoice.header.id.is_empty());
    }

    // --- receive_invoice(Text) ---

    #[test]
    fn receive_text_cii() {
        let xml = read_golden(CII_GOLDEN);
        let invoice = receive_invoice(ReceiverInput::Text(xml)).expect("receive Text(CII) failed");
        assert!(!invoice.header.id.is_empty());
    }

    // --- receive_invoice(Bytes) — not-a-pdf ---

    #[test]
    fn receive_bytes_not_pdf() {
        let input = ReceiverInput::Bytes(b"<Invoice/>".to_vec());
        assert!(matches!(receive_invoice(input), Err(ParseError::NotAPdf)));
    }

    #[test]
    fn receive_bytes_almost_pdf_magic() {
        // Only 3 bytes — definitely not %PDF
        let input = ReceiverInput::Bytes(b"%PD".to_vec());
        assert!(matches!(receive_invoice(input), Err(ParseError::NotAPdf)));
    }

    // --- receive_invoice(Bytes) — real PDF ---

    #[test]
    fn receive_pdf_bytes_round_trip() {
        use crate::pdf::embedder::{embed_xml, EmbedOptions};

        // Minimal valid lopdf PDF (no pages needed, just a valid cross-ref table).
        let mut doc = lopdf::Document::with_version("1.4");
        let pages_id = doc.new_object_id();
        let page_tree = lopdf::Object::Dictionary(lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"Pages".to_vec())),
            ("Kids", lopdf::Object::Array(vec![])),
            ("Count", lopdf::Object::Integer(0)),
        ]));
        doc.objects.insert(pages_id, page_tree);
        let catalog = lopdf::Object::Dictionary(lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"Catalog".to_vec())),
            ("Pages", lopdf::Object::Reference(pages_id)),
        ]));
        let catalog_id = doc.add_object(catalog);
        doc.trailer
            .set("Root", lopdf::Object::Reference(catalog_id));

        let mut pdf_bytes: Vec<u8> = Vec::new();
        doc.save_to(&mut pdf_bytes).expect("lopdf save failed");

        // Load the CII golden XML to embed.
        let xml = read_golden(CII_GOLDEN);

        let pdf_with_xml =
            embed_xml(&pdf_bytes, &xml, EmbedOptions::default()).expect("embed_xml failed");

        let invoice =
            receive_invoice(ReceiverInput::Bytes(pdf_with_xml)).expect("receive PDF failed");
        assert!(!invoice.header.id.is_empty());
    }
}
