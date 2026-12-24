//! UBL 2.1 XSD validation (Invoice + CreditNote) via libxml2.

use crate::error::ValidationError;
use crate::validator::asset_root::resolve_schemas_dir;
use crate::validator::types::{UblValidationError, UblValidationResult};

use libxml::parser::Parser;
use libxml::schemas::{SchemaParserContext, SchemaValidationContext};

/// Detect whether the document root is `Invoice` or `CreditNote` and return
/// the matching XSD filename.
fn detect_ubl_xsd(xml: &[u8]) -> Result<&'static str, ValidationError> {
    let text = std::str::from_utf8(xml)
        .map_err(|e| ValidationError::Engine(format!("UTF-8 decode: {e}")))?;

    let doc = roxmltree::Document::parse(text)
        .map_err(|e| ValidationError::Engine(format!("XML parse error: {e}")))?;

    let root_name = doc.root_element().tag_name().name().to_owned();

    match root_name.as_str() {
        "Invoice" => Ok("UBL-Invoice-2.1.xsd"),
        "CreditNote" => Ok("UBL-CreditNote-2.1.xsd"),
        other => Err(ValidationError::Engine(format!(
            "Unrecognised UBL root element: {other}; expected Invoice or CreditNote"
        ))),
    }
}

/// Validate a UBL 2.1 Invoice or CreditNote XML document against its XSD.
///
/// libxml2 resolves `../common/…` imports natively from the XSD file location,
/// so no flat-FS rewriting is required.
pub fn validate_ubl_xml(xml: &[u8]) -> Result<UblValidationResult, ValidationError> {
    let xsd_filename = detect_ubl_xsd(xml)?;

    let schemas_dir = resolve_schemas_dir()?;
    let xsd_path = schemas_dir.join("ubl").join("maindoc").join(xsd_filename);

    let xsd_path_str = xsd_path
        .to_str()
        .ok_or_else(|| ValidationError::SchemaLoad("XSD path is not valid UTF-8".into()))?;

    let mut parser = SchemaParserContext::from_file(xsd_path_str);
    let mut validator = SchemaValidationContext::from_parser(&mut parser).map_err(|errors| {
        let msgs: Vec<_> = errors.iter().filter_map(|e| e.message.clone()).collect();
        ValidationError::SchemaLoad(msgs.join("; "))
    })?;

    let libxml_parser = Parser::default();
    let doc = libxml_parser
        .parse_string(xml)
        .map_err(|_| ValidationError::Engine("Failed to parse UBL XML document".into()))?;

    match validator.validate_document(&doc) {
        Ok(()) => Ok(UblValidationResult {
            valid: true,
            errors: vec![],
        }),
        Err(errors) => {
            let ubl_errors: Vec<UblValidationError> = errors
                .into_iter()
                .map(|e| UblValidationError {
                    message: e.message.unwrap_or_default(),
                    line: e.line.map(|l| l as u32),
                    file: e.filename,
                })
                .collect();
            Ok(UblValidationResult {
                valid: false,
                errors: ubl_errors,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn read_golden(name: &str) -> Vec<u8> {
        let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        fs::read(format!("{manifest}/tests/golden/ubl/{name}")).unwrap()
    }

    #[test]
    fn ubl_invoice_golden_is_valid() {
        let xml = read_golden("invoice.xml");
        let result = validate_ubl_xml(&xml).unwrap();
        assert!(
            result.valid,
            "UBL invoice golden should be valid; errors: {:?}",
            result.errors
        );
    }

    #[test]
    fn ubl_creditnote_golden_is_valid() {
        let xml = read_golden("creditnote.xml");
        let result = validate_ubl_xml(&xml).unwrap();
        assert!(
            result.valid,
            "UBL credit note golden should be valid; errors: {:?}",
            result.errors
        );
    }

    #[test]
    fn ubl_invalid_element_is_rejected() {
        // Valid UBL envelope but with a bogus child element — schema must reject it.
        let bad_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<ubl:Invoice xmlns:ubl="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"
             xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2"
             xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
  <cbc:BogusElement>should not exist</cbc:BogusElement>
</ubl:Invoice>"#;
        let result = validate_ubl_xml(bad_xml).unwrap();
        assert!(!result.valid, "Bogus UBL element should fail validation");
        assert!(!result.errors.is_empty());
    }

    #[test]
    fn supported_ubl_schema_imports_resolve_offline() {
        let root = resolve_schemas_dir().unwrap().join("ubl");
        let mut pending = vec![
            root.join("maindoc/UBL-Invoice-2.1.xsd"),
            root.join("maindoc/UBL-CreditNote-2.1.xsd"),
        ];
        let mut visited = std::collections::HashSet::new();
        while let Some(path) = pending.pop() {
            let path = path
                .canonicalize()
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            if !visited.insert(path.clone()) {
                continue;
            }
            let xml = fs::read_to_string(&path).unwrap();
            // Trusted vendored XMLDSig schema has an internal DTD declaration.
            let doc = roxmltree::Document::parse_with_options(
                &xml,
                roxmltree::ParsingOptions {
                    allow_dtd: true,
                    ..Default::default()
                },
            )
            .unwrap();
            for node in doc.descendants().filter(|n| n.is_element()) {
                if let Some(location) = node
                    .attributes()
                    .find(|a| a.namespace().is_none() && a.name() == "schemaLocation")
                    .map(|a| a.value())
                {
                    assert!(
                        !location.contains("://"),
                        "Network schema import: {location}"
                    );
                    pending.push(path.parent().unwrap().join(location));
                }
            }
        }
    }

    #[test]
    fn ubl_signature_extension_structure_is_validated() {
        // XSD checks structure only, not cryptographic signature authenticity.
        let wrap = |content: &str| {
            format!(
                r#"<ext:UBLExtensions xmlns:ext="urn:oasis:names:specification:ubl:schema:xsd:CommonExtensionComponents-2">
            <ext:UBLExtension><ext:ExtensionContent>
            <sig:UBLDocumentSignatures xmlns:sig="urn:oasis:names:specification:ubl:schema:xsd:CommonSignatureComponents-2"
                xmlns:sac="urn:oasis:names:specification:ubl:schema:xsd:SignatureAggregateComponents-2">
            {content}</sig:UBLDocumentSignatures>
            </ext:ExtensionContent></ext:UBLExtension></ext:UBLExtensions>"#
            )
        };
        for name in ["invoice.xml", "creditnote.xml"] {
            let golden = String::from_utf8(read_golden(name)).unwrap();
            let with_extension = |content: &str| {
                golden.replacen(
                    "<cbc:CustomizationID>",
                    &format!("{}<cbc:CustomizationID>", wrap(content)),
                    1,
                )
            };
            let good =
                validate_ubl_xml(with_extension("<sac:SignatureInformation/>").as_bytes()).unwrap();
            assert!(good.valid, "{name}: {:?}", good.errors);
            // With the signature import missing, lax extension validation accepts this.
            let bad = validate_ubl_xml(with_extension("<sig:Bogus/>").as_bytes()).unwrap();
            assert!(!bad.valid, "{name}: undeclared signature content must fail");
            assert!(bad.errors.iter().any(|e| e.message.contains("Bogus")));
            // Exercise the transitive XMLDSig import as well.
            let bad = validate_ubl_xml(
                with_extension(
                    r#"<sac:SignatureInformation>
                <ds:Signature xmlns:ds="http://www.w3.org/2000/09/xmldsig#"/>
                </sac:SignatureInformation>"#,
                )
                .as_bytes(),
            )
            .unwrap();
            assert!(!bad.valid, "{name}: empty XMLDSig signature must fail");
        }
    }

    #[test]
    fn unknown_root_returns_engine_error() {
        let xml = b"<?xml version=\"1.0\"?><Foo/>";
        let err = validate_ubl_xml(xml).unwrap_err();
        assert!(
            matches!(err, ValidationError::Engine(_)),
            "Expected Engine error for unknown root, got {err:?}"
        );
    }
}
