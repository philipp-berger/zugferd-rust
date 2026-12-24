//! PDF/A-3b validator — veraPDF rule engine + ZUGFeRD checks.
//!
//! Entry point: [`validate_pdf_a`].

pub mod engine;
pub mod evaluator;
pub mod extractor;
pub mod result;
pub mod rules_generated;
pub mod xmp_parser;

pub use result::{PdfaIssue, PdfaSeverity, PdfaValidationResult, RuleDescriptor};
pub use rules_generated::RULES;

use lopdf::Document;

/// Validate PDF bytes for PDF/A-3b + ZUGFeRD conformance.
///
/// - Encrypted documents: returns an immediate `Error` for `ISO_19005_1:6.1.3:2`
///   (encryption prohibited) and stops.
/// - All other documents: extracts facts and evaluates the full rule set.
pub fn validate_pdf_a(pdf: &[u8]) -> PdfaValidationResult {
    let doc = match Document::load_mem(pdf) {
        Ok(d) => d,
        Err(e) => {
            return PdfaValidationResult {
                valid: false,
                issues: vec![PdfaIssue {
                    rule_id: "ValidationInfraError:PdfLoad".to_string(),
                    clause: None,
                    severity: PdfaSeverity::Error,
                    message: format!("Failed to load PDF: {e}"),
                }],
            };
        }
    };

    // Early exit for encrypted documents.
    if doc.trailer.get(b"Encrypt").is_ok() {
        return PdfaValidationResult {
            valid: false,
            issues: vec![PdfaIssue {
                rule_id: "ISO_19005_1:6.1.3:2".to_string(),
                clause: Some("6.1.3".to_string()),
                severity: PdfaSeverity::Error,
                message: "The file trailer dictionary contains the Encrypt keyword.".to_string(),
            }],
        };
    }

    let mut result = engine::evaluate_document(&doc);

    // Checked on the raw bytes: lopdf skips leading junk and substitutes a
    // default binary mark when the source has none, so the Document cannot tell.
    if !pdf.starts_with(b"%PDF-") {
        result.valid = false;
        result.issues.push(PdfaIssue {
            rule_id: "ISO_19005_3:6.1.2:1".to_string(),
            clause: Some("6.1.2".to_string()),
            severity: PdfaSeverity::Error,
            message: "The file header does not start with %PDF- at byte offset 0.".to_string(),
        });
    } else if !has_binary_header_comment(pdf) {
        result.valid = false;
        result.issues.push(PdfaIssue {
            rule_id: "ISO_19005_3:6.1.2:2".to_string(),
            clause: Some("6.1.2".to_string()),
            severity: PdfaSeverity::Error,
            message: "The file header line is not immediately followed by a comment of a % character and at least four bytes greater than 127.".to_string(),
        });
    }

    result
}

/// PDF/A 6.1.2: the `%PDF-x.y` line is followed by `%` and at least four bytes > 127.
fn has_binary_header_comment(pdf: &[u8]) -> bool {
    let Some(eol) = pdf.iter().position(|&b| b == b'\r' || b == b'\n') else {
        return false;
    };
    let mut i = eol + 1;
    if pdf[eol] == b'\r' && pdf.get(i) == Some(&b'\n') {
        i += 1;
    }
    pdf.get(i) == Some(&b'%')
        && pdf
            .get(i + 1..i + 5)
            .is_some_and(|bytes| bytes.iter().all(|&b| b > 127))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, Document, Object};

    /// Build a minimal lopdf PDF with no XMP, no embedded files, no AF array.
    fn minimal_pdf() -> Vec<u8> {
        let mut doc = Document::with_version("1.4");

        let pages_id = doc.new_object_id();
        let page_id = doc.new_object_id();

        let page = dictionary! {
            "Type" => Object::Name(b"Page".to_vec()),
            "Parent" => Object::Reference(pages_id),
            "MediaBox" => Object::Array(vec![
                Object::Integer(0), Object::Integer(0),
                Object::Integer(612), Object::Integer(792),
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

    /// Build a minimal lopdf PDF with /Encrypt in the trailer.
    fn encrypted_minimal_pdf() -> Vec<u8> {
        let mut doc = Document::with_version("1.4");

        let pages_id = doc.new_object_id();
        let catalog_id = doc.new_object_id();
        // Dummy encrypt dict
        let encrypt_id = doc.new_object_id();

        let pages = dictionary! {
            "Type" => Object::Name(b"Pages".to_vec()),
            "Kids" => Object::Array(vec![]),
            "Count" => Object::Integer(0),
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));

        let catalog = dictionary! {
            "Type" => Object::Name(b"Catalog".to_vec()),
            "Pages" => Object::Reference(pages_id),
        };
        doc.objects.insert(catalog_id, Object::Dictionary(catalog));

        let encrypt = dictionary! {
            "Filter" => Object::Name(b"Standard".to_vec()),
        };
        doc.objects.insert(encrypt_id, Object::Dictionary(encrypt));

        doc.trailer.set("Root", Object::Reference(catalog_id));
        doc.trailer.set("Encrypt", Object::Reference(encrypt_id));
        doc.trailer.set("Size", Object::Integer(10));

        let mut buf = Vec::new();
        doc.save_to(&mut buf).expect("save encrypted pdf");
        buf
    }

    #[test]
    fn plain_pdf_is_invalid_with_expected_issues() {
        let result = validate_pdf_a(&minimal_pdf());
        assert!(!result.valid, "plain PDF should not be valid");

        let ids: Vec<&str> = result.issues.iter().map(|i| i.rule_id.as_str()).collect();

        // Must flag missing embedded file and AF array.
        assert!(
            ids.contains(&"ZUGFeRD:embedded-file"),
            "expected ZUGFeRD:embedded-file issue, got: {ids:?}"
        );
        assert!(
            ids.contains(&"ZUGFeRD:af-array"),
            "expected ZUGFeRD:af-array issue, got: {ids:?}"
        );

        // Should have error-severity issues from missing XMP / metadata.
        let errors: Vec<_> = result
            .issues
            .iter()
            .filter(|i| i.severity == PdfaSeverity::Error)
            .collect();
        assert!(
            !errors.is_empty(),
            "expected at least one Error-severity issue"
        );
    }

    #[test]
    fn encrypted_pdf_early_exit() {
        let result = validate_pdf_a(&encrypted_minimal_pdf());
        assert!(!result.valid);
        assert_eq!(result.issues.len(), 1);
        assert_eq!(result.issues[0].rule_id, "ISO_19005_1:6.1.3:2");
        assert_eq!(result.issues[0].severity, PdfaSeverity::Error);
    }

    fn embedded_pdf() -> Vec<u8> {
        crate::pdf::embed_xml(&minimal_pdf(), "<x/>", Default::default()).expect("embed_xml")
    }

    fn rule_ids(pdf: &[u8]) -> Vec<String> {
        validate_pdf_a(pdf)
            .issues
            .into_iter()
            .map(|i| i.rule_id)
            .collect()
    }

    /// Overwrite the 4 binary-mark bytes after `%` on line 2 (same length keeps
    /// the xref offsets valid).
    fn with_header_comment(pdf: &[u8], replacement: &[u8; 5]) -> Vec<u8> {
        let mut pdf = pdf.to_vec();
        let line2 = pdf.iter().position(|&b| b == b'\n').unwrap() + 1;
        pdf[line2..line2 + 5].copy_from_slice(replacement);
        pdf
    }

    #[test]
    fn embedded_pdf_is_valid() {
        let result = validate_pdf_a(&embedded_pdf());
        assert!(result.valid, "issues: {:#?}", result.issues);
    }

    #[test]
    fn wrong_embedded_file_subtype_is_flagged() {
        let mut doc = Document::load_mem(&embedded_pdf()).unwrap();
        for obj in doc.objects.values_mut() {
            if let Ok(stream) = obj.as_stream_mut() {
                if stream.dict.get(b"Type").and_then(|t| t.as_name()).ok() == Some(b"EmbeddedFile")
                {
                    // Pre-escaped name: lopdf writes it as /text#232Fxml.
                    stream
                        .dict
                        .set("Subtype", Object::Name(b"text#2Fxml".to_vec()));
                }
            }
        }
        let mut pdf = Vec::new();
        doc.save_to(&mut pdf).unwrap();
        assert!(rule_ids(&pdf).contains(&"ISO_19005_3:6.8:1".to_string()));
    }

    #[test]
    fn missing_header_binary_comment_is_flagged() {
        let pdf = with_header_comment(&embedded_pdf(), b"     ");
        assert!(rule_ids(&pdf).contains(&"ISO_19005_3:6.1.2:2".to_string()));
    }

    #[test]
    fn ascii_header_comment_is_flagged() {
        let pdf = with_header_comment(&embedded_pdf(), b"%abcd");
        assert!(rule_ids(&pdf).contains(&"ISO_19005_3:6.1.2:2".to_string()));
    }

    #[test]
    fn rule_count() {
        assert_eq!(RULES.len(), 21, "expected 21 translated rules");
    }

    // Evaluator grammar tests are in evaluator.rs — run via `cargo test pdfa`.
}
