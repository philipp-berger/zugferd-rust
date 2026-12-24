//! Shared types for the validation layer.

/// Severity of a validation finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationSeverity {
    Error,
    Warning,
    Notice,
}

/// Which validator produced the issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationSource {
    Xsd,
    Schematron,
}

/// A single validation finding.
#[derive(Debug, Clone)]
pub struct ValidationIssue {
    /// Schematron rule id (e.g. "BR-CO-10") or "XSD" for schema errors.
    pub rule_id: Option<String>,
    pub severity: ValidationSeverity,
    pub message: String,
    pub line: Option<u32>,
    pub source: ValidationSource,
}

/// Aggregated validation outcome for CII XSD / Schematron.
#[derive(Debug, Clone)]
pub struct ValidationResult {
    /// True when there are zero Error-severity issues, even if validation is incomplete.
    /// Use `is_complete_valid()` when skipped checks must prevent acceptance.
    pub valid: bool,
    pub issues: Vec<ValidationIssue>,
}

impl ValidationResult {
    /// Whether all requested checks were evaluated. This describes only the
    /// selected validation layer, not invoice compliance or PDF/A validity.
    pub fn is_complete(&self) -> bool {
        !self.issues.iter().any(|issue| {
            issue
                .rule_id
                .as_deref()
                .is_some_and(|id| id.starts_with("SKIP:") || id == "INCOMPLETE")
        })
    }

    /// Accept only an error-free result with no incomplete checks.
    /// Warnings remain separate from this policy.
    pub fn is_complete_valid(&self) -> bool {
        self.valid && self.is_complete()
    }
}

/// Options for the top-level `validate_xml` call.
pub struct ValidateXmlOptions {
    /// Run XSD validation (default: true).
    pub xsd: bool,
    /// Run EN16931 Schematron validation (default: true).
    pub schematron: bool,
    /// Override profile detection; None means auto-detect from GuidelineID.
    pub profile: Option<crate::model::invoice::ZugferdProfile>,
}

impl Default for ValidateXmlOptions {
    fn default() -> Self {
        Self {
            xsd: true,
            schematron: true,
            profile: None,
        }
    }
}

// ── UBL result types ────────────────────────────────────────────────────────

/// A single UBL validation error.
#[derive(Debug, Clone)]
pub struct UblValidationError {
    pub message: String,
    pub line: Option<u32>,
    pub file: Option<String>,
}

/// Outcome of UBL XSD validation.
#[derive(Debug, Clone)]
pub struct UblValidationResult {
    pub valid: bool,
    pub errors: Vec<UblValidationError>,
}

// ── Utility ─────────────────────────────────────────────────────────────────

/// Counts errors / warnings / notices in an issue slice.
pub fn summarize(issues: &[ValidationIssue]) -> (usize, usize, usize) {
    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut notices = 0usize;
    for issue in issues {
        match issue.severity {
            ValidationSeverity::Error => errors += 1,
            ValidationSeverity::Warning => warnings += 1,
            ValidationSeverity::Notice => notices += 1,
        }
    }
    (errors, warnings, notices)
}
