//! XSD + EN16931 Schematron validation via libxml2.
//!
//! Entry point: [`validate_xml`].

pub mod asset_root;
pub mod external;
pub mod schematron;
pub mod types;
pub mod ubl_xsd;
pub mod xsd;

pub use asset_root::resolve_schemas_dir;
pub use external::SaxonValidator;
pub use schematron::validate_en16931_schematron;
pub use types::{
    summarize, UblValidationError, UblValidationResult, ValidateXmlOptions, ValidationIssue,
    ValidationResult, ValidationSeverity, ValidationSource,
};
pub use ubl_xsd::validate_ubl_xml;
pub use xsd::{validate_cii_xsd, validate_cii_xsd_version, CiiSchemaVersion};

use crate::error::ValidationError;

/// Run XSD and/or Schematron validation on a CII XML document.
///
/// Issues from both validators are merged. `result.valid` is `true` when
/// there are no `Error`-severity issues. Use `is_complete_valid()` to reject
/// incomplete results; native Schematron validation is always partial.
pub fn validate_xml(
    xml: &[u8],
    opts: ValidateXmlOptions,
) -> Result<ValidationResult, ValidationError> {
    let mut all_issues = Vec::new();

    if opts.xsd {
        let xsd_result = validate_cii_xsd(xml, &opts.profile)?;
        all_issues.extend(xsd_result.issues);
    }

    if opts.schematron {
        let sch_result = validate_en16931_schematron(xml)?;
        all_issues.extend(sch_result.issues);
    }

    if !opts.xsd && !opts.schematron {
        all_issues.push(ValidationIssue {
            rule_id: Some("INCOMPLETE".into()),
            severity: ValidationSeverity::Notice,
            message: "No validation checks requested".into(),
            line: None,
            source: ValidationSource::Schematron,
        });
    }

    let valid = !all_issues
        .iter()
        .any(|i| i.severity == ValidationSeverity::Error);

    Ok(ValidationResult {
        valid,
        issues: all_issues,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_checks_is_not_complete() {
        let result = validate_xml(
            b"not XML",
            ValidateXmlOptions {
                xsd: false,
                schematron: false,
                profile: None,
            },
        )
        .unwrap();
        assert!(result.valid);
        assert!(!result.is_complete_valid());
    }

    #[test]
    fn warnings_do_not_make_a_complete_result_invalid() {
        let result = ValidationResult {
            valid: true,
            issues: vec![ValidationIssue {
                rule_id: Some("WARNING".into()),
                severity: ValidationSeverity::Warning,
                message: "warning".into(),
                line: None,
                source: ValidationSource::Xsd,
            }],
        };
        assert!(result.is_complete_valid());
    }
}
