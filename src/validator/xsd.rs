//! CII XSD validation via libxml2.

use crate::error::ValidationError;
use crate::model::invoice::ZugferdProfile;
use crate::profile_urns::reverse_profile_urn;
use crate::validator::asset_root::resolve_schemas_dir;
use crate::validator::types::{
    ValidationIssue, ValidationResult, ValidationSeverity, ValidationSource,
};

use libxml::parser::Parser;
use libxml::schemas::{SchemaParserContext, SchemaValidationContext};

/// Profile XSD release. This selects syntax constraints, not business-rule versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiiSchemaVersion {
    /// Legacy Factur-X 1.08 schemas retained for compatibility checks.
    FacturX108,
    /// Factur-X 1.09.2 / ZUGFeRD 2.5.2 profile schemas.
    FacturX1092,
}

/// Map a profile to the XSD filename used under `assets/schemas/cii/`.
fn profile_xsd_name(profile: ZugferdProfile, version: CiiSchemaVersion) -> String {
    let release = match version {
        CiiSchemaVersion::FacturX108 => "1.08",
        CiiSchemaVersion::FacturX1092 => "1.09.2",
    };
    let profile = match profile {
        ZugferdProfile::Minimum => "MINIMUM",
        ZugferdProfile::BasicWl => "BASICWL",
        ZugferdProfile::Basic => "BASIC",
        ZugferdProfile::En16931 => "EN16931",
        // XRechnung uses the EN16931 CII schema (it is a CIUS, not a new syntax).
        ZugferdProfile::Xrechnung => "EN16931",
        ZugferdProfile::Extended => "EXTENDED",
    };
    format!("Factur-X_{release}_{profile}.xsd")
}

/// Detect the ZUGFeRD profile from the GuidelineID element inside the XML.
fn detect_profile(xml: &[u8]) -> Result<ZugferdProfile, ValidationError> {
    let doc = roxmltree::Document::parse(
        std::str::from_utf8(xml)
            .map_err(|e| ValidationError::Engine(format!("UTF-8 decode: {e}")))?,
    )
    .map_err(|e| ValidationError::Engine(format!("XML parse for profile detection: {e}")))?;

    // GuidelineSpecifiedDocumentContextParameter/ID
    let urn = doc
        .descendants()
        .find(|n| {
            n.has_tag_name("ID") && {
                // Parent must be GuidelineSpecifiedDocumentContextParameter
                n.parent()
                    .map(|p| p.has_tag_name("GuidelineSpecifiedDocumentContextParameter"))
                    .unwrap_or(false)
            }
        })
        .and_then(|n| n.text())
        .ok_or_else(|| ValidationError::Engine("GuidelineID not found in document".into()))?;

    reverse_profile_urn(urn)
        .map_err(|e| ValidationError::Engine(format!("Unknown profile URN: {e}")))
}

/// Validate CII XML against the appropriate Factur-X 1.09.2 / ZUGFeRD 2.5.2 XSD.
///
/// Use [`validate_cii_xsd_version`] for legacy 1.08 syntax checks.
/// This does not select or execute Factur-X or XRechnung business rules.
///
/// When `profile` is `None` the profile is auto-detected from the GuidelineID element.
pub fn validate_cii_xsd(
    xml: &[u8],
    profile: &Option<ZugferdProfile>,
) -> Result<ValidationResult, ValidationError> {
    validate_cii_xsd_version(xml, profile, CiiSchemaVersion::FacturX1092)
}

/// Validate CII syntax using an explicitly selected profile schema release.
/// Profile URNs do not distinguish these releases, so version selection is explicit.
pub fn validate_cii_xsd_version(
    xml: &[u8],
    profile: &Option<ZugferdProfile>,
    version: CiiSchemaVersion,
) -> Result<ValidationResult, ValidationError> {
    let resolved_profile = match profile {
        Some(p) => *p,
        None => detect_profile(xml)?,
    };

    let schemas_dir = resolve_schemas_dir()?;
    let xsd_path = schemas_dir
        .join("cii")
        .join(profile_xsd_name(resolved_profile, version));

    let xsd_path_str = xsd_path
        .to_str()
        .ok_or_else(|| ValidationError::SchemaLoad("XSD path is not valid UTF-8".into()))?;

    let mut parser = SchemaParserContext::from_file(xsd_path_str);
    let mut validator = SchemaValidationContext::from_parser(&mut parser).map_err(|errors| {
        let msgs: Vec<_> = errors.iter().filter_map(|e| e.message.clone()).collect();
        ValidationError::SchemaLoad(msgs.join("; "))
    })?;

    // Parse the XML document.
    let libxml_parser = Parser::default();
    let doc = libxml_parser
        .parse_string(xml)
        .map_err(|_| ValidationError::Engine("Failed to parse XML document".into()))?;

    match validator.validate_document(&doc) {
        Ok(()) => Ok(ValidationResult {
            valid: true,
            issues: vec![],
        }),
        Err(errors) => {
            let issues: Vec<ValidationIssue> = errors
                .into_iter()
                .map(|e| {
                    let message = e.message.unwrap_or_default();
                    let line = e.line.map(|l| l as u32);
                    ValidationIssue {
                        rule_id: Some("XSD".into()),
                        severity: ValidationSeverity::Error,
                        message,
                        line,
                        source: ValidationSource::Xsd,
                    }
                })
                .collect();
            Ok(ValidationResult {
                valid: false,
                issues,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn golden_en16931() -> Vec<u8> {
        let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        fs::read(format!("{manifest}/tests/golden/en16931/invoice.xml")).unwrap()
    }

    #[test]
    fn en16931_golden_passes_xsd() {
        let xml = golden_en16931();
        let result = validate_cii_xsd(&xml, &None).unwrap();
        assert!(
            result.valid,
            "EN16931 golden should pass XSD; issues: {:?}",
            result.issues
        );
        assert_eq!(result.issues.len(), 0);
    }

    #[test]
    fn forbidden_delivery_note_fixture_is_rejected() {
        let xml = include_str!("../../tests/fixtures/validation/forbidden-delivery-note.xml");
        let result = validate_cii_xsd(xml.as_bytes(), &None).unwrap();
        assert!(!result.valid);
        assert!(result
            .issues
            .iter()
            .any(|i| i.message.contains("DeliveryNoteReferencedDocument")));

        // Remove only the target elements; unrelated fixture schema errors remain.
        let mut repaired = xml.to_owned();
        while let Some(start) = repaired.find("<ram:DeliveryNoteReferencedDocument>") {
            let end = start
                + repaired[start..]
                    .find("</ram:DeliveryNoteReferencedDocument>")
                    .unwrap()
                + "</ram:DeliveryNoteReferencedDocument>".len();
            repaired.replace_range(start..end, "");
        }
        let control = validate_cii_xsd(repaired.as_bytes(), &None).unwrap();
        assert!(!control
            .issues
            .iter()
            .any(|i| i.message.contains("DeliveryNoteReferencedDocument")));

        // Isolate this failure on the known-valid repository fixture as well.
        let golden = String::from_utf8(golden_en16931()).unwrap();
        let inserted = golden.replace("</ram:SpecifiedLineTradeDelivery>",
            "<ram:DeliveryNoteReferencedDocument><ram:IssuerAssignedID>D1</ram:IssuerAssignedID></ram:DeliveryNoteReferencedDocument></ram:SpecifiedLineTradeDelivery>");
        let result = validate_cii_xsd(inserted.as_bytes(), &None).unwrap();
        assert!(!result.valid);
        assert!(result
            .issues
            .iter()
            .any(|i| i.message.contains("DeliveryNoteReferencedDocument")));
        assert!(validate_cii_xsd(golden.as_bytes(), &None).unwrap().valid);
    }

    #[test]
    fn en16931_explicit_profile_passes_xsd() {
        let xml = golden_en16931();
        let result = validate_cii_xsd(&xml, &Some(ZugferdProfile::En16931)).unwrap();
        assert!(result.valid);
    }

    #[test]
    fn xrechnung_uses_en16931_schema() {
        // XRechnung CIUS validates against EN16931 CII schema — just confirm
        // the function selects the right XSD without panicking.
        assert_eq!(
            profile_xsd_name(ZugferdProfile::Xrechnung, CiiSchemaVersion::FacturX1092),
            profile_xsd_name(ZugferdProfile::En16931, CiiSchemaVersion::FacturX1092)
        );
    }

    #[test]
    fn issues_carry_xsd_rule_id_and_source() {
        // Feed something that is valid XML but not a valid CII document.
        let bad_xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<rsm:CrossIndustryInvoice xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100"
  xmlns:ram="urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100"
  xmlns:udt="urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100">
  <rsm:BadElement/>
</rsm:CrossIndustryInvoice>"#;
        let result = validate_cii_xsd(bad_xml, &Some(ZugferdProfile::En16931)).unwrap();
        assert!(!result.valid);
        assert!(!result.issues.is_empty());
        let first = &result.issues[0];
        assert_eq!(first.rule_id.as_deref(), Some("XSD"));
        assert_eq!(first.source, ValidationSource::Xsd);
        assert_eq!(first.severity, ValidationSeverity::Error);
    }
}
