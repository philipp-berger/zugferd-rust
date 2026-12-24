//! Result types for the PDF/A-3b validator.

use serde::{Deserialize, Serialize};

/// Severity of a PDF/A validation issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PdfaSeverity {
    Error,
    Warning,
    Notice,
}

/// A single PDF/A validation finding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfaIssue {
    /// Rule id, e.g. `"ISO_19005_3:6.8:3"` or a ZUGFeRD custom check id.
    pub rule_id: String,
    /// ISO 19005 clause (e.g. `"6.8"`), when the rule carries one.
    pub clause: Option<String>,
    pub severity: PdfaSeverity,
    pub message: String,
}

/// Result returned by [`super::validate_pdf_a`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfaValidationResult {
    /// `true` when there are zero `Error`-severity issues.
    pub valid: bool,
    pub issues: Vec<PdfaIssue>,
}

/// Static descriptor for one veraPDF rule, as compiled from the rule profile.
#[derive(Debug, Clone)]
pub struct RuleDescriptor {
    /// Rule id, e.g. `"ISO_19005_3:6.8:3"`.
    pub id: &'static str,
    /// Specification: `"ISO_19005_1"` or `"ISO_19005_3"`.
    pub specification: &'static str,
    /// ISO 19005 clause, e.g. `"6.8"`.
    pub clause: &'static str,
    /// Rule ordinal within the clause.
    pub test_number: u32,
    /// veraPDF feature-model object type this rule applies to.
    pub object_type: &'static str,
    pub description: &'static str,
    /// Verbatim veraPDF test expression evaluated at runtime.
    pub test: &'static str,
    /// Error message template (`%1`, `%2` argument slots).
    pub error_message: &'static str,
    /// Property names whose values fill the message slots.
    pub error_arguments: &'static [&'static str],
}
