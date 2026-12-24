//! EN16931 Schematron validation via libxml2 XPath 1.0.
//!
//! # Coverage notes
//!
//! The en16931-cii.sch uses `queryBinding="xslt2"`, meaning it assumes XPath 2.0 / XSLT 2.0.
//! libxml2 only implements XPath 1.0.  Rules whose `test` expressions require XPath 2.0
//! constructs are detected at evaluation time: if libxml's XPath engine returns an error
//! (rather than a boolean result) the rule is recorded as a `Notice`-severity issue with
//! `rule_id` prefixed `"SKIP:"` so callers can distinguish evaluated failures from
//! unevaluable rules.
//!
//! XPath 2.0 constructs seen in this schematron that are NOT supported by XPath 1.0:
//!   - `xs:decimal(…)` constructor / type casting (`cast as xs:boolean`)
//!   - `every $x in … satisfies …` quantified expressions
//!   - `upper-case(…)`, `lower-case(…)` string functions
//!   - `abs(…)` numeric function
//!   - `distinct-values(…)`
//!
//! Rules whose `test` expressions use only XPath 1.0 constructs (string equality,
//! `normalize-space`, `not(…)`, `count(…)`, `sum(…)`, arithmetic, comparisons,
//! `string-length`, `substring-after`) are evaluated normally.
//!
//! Full XSLT 2.0 Schematron execution would require linking libxslt with an XSLT 2.0
//! processor (e.g. Saxon/C), which is not available in this build target.

use std::path::Path;

use libxml::parser::Parser;
use libxml::xpath::Context;
use once_cell::sync::OnceCell;

use crate::error::ValidationError;
use crate::parser::shared::unqualified_attribute;
use crate::validator::asset_root::resolve_schemas_dir;
use crate::validator::types::{
    ValidationIssue, ValidationResult, ValidationSeverity, ValidationSource,
};

// ── Schematron rule parsed from the .sch file ────────────────────────────────

#[derive(Debug, Clone)]
struct SchRule {
    /// XPath expression in `context` attribute of `<rule>`.
    context: String,
    asserts: Vec<SchAssert>,
}

#[derive(Debug, Clone)]
struct SchAssert {
    /// `@id` attribute (e.g. "BR-CO-10").
    id: String,
    /// `@test` XPath expression.
    test: String,
    /// Inner text of the `<assert>` element (human-readable message).
    message: String,
    /// True = assert (failure → Error); false = report (fire → Warning).
    is_assert: bool,
}

// ── Parse the .sch file with roxmltree ───────────────────────────────────────

/// Parsed and cached schematron rules.
struct CompiledSch {
    rules: Vec<SchRule>,
    /// Namespace bindings: (prefix, uri)
    namespaces: Vec<(String, String)>,
}

static COMPILED_SCH: OnceCell<Result<CompiledSch, String>> = OnceCell::new();

fn load_schematron(schemas_dir: &Path) -> Result<CompiledSch, String> {
    let sch_path = schemas_dir.join("schematron").join("en16931-cii.sch");
    let content =
        std::fs::read_to_string(&sch_path).map_err(|e| format!("Cannot read schematron: {e}"))?;

    parse_schematron(&content)
}

fn parse_schematron(content: &str) -> Result<CompiledSch, String> {
    let doc = roxmltree::Document::parse(content)
        .map_err(|e| format!("Cannot parse schematron XML: {e}"))?;

    // Collect namespace declarations from <ns> elements.
    let namespaces: Vec<(String, String)> = doc
        .descendants()
        .filter(|n| n.has_tag_name("ns"))
        .filter_map(|n| {
            let prefix = unqualified_attribute(n, "prefix")?.to_owned();
            let uri = unqualified_attribute(n, "uri")?.to_owned();
            Some((prefix, uri))
        })
        .collect();

    // Collect rules / asserts from <pattern><rule><assert|report>.
    let mut rules: Vec<SchRule> = Vec::new();

    for rule_node in doc.descendants().filter(|n| n.has_tag_name("rule")) {
        let context = match unqualified_attribute(rule_node, "context") {
            Some(c) => c.to_owned(),
            None => continue,
        };

        let mut asserts: Vec<SchAssert> = Vec::new();

        for child in rule_node.children() {
            let is_assert = if child.has_tag_name("assert") {
                true
            } else if child.has_tag_name("report") {
                false
            } else {
                continue;
            };

            let id = unqualified_attribute(child, "id").unwrap_or("").to_owned();
            let test = match unqualified_attribute(child, "test") {
                Some(t) => t.to_owned(),
                None => continue,
            };
            // Inner text of the element (strip child element content — just text nodes).
            let message: String = child
                .children()
                .filter(|c| c.is_text())
                .filter_map(|c| c.text())
                .collect::<Vec<_>>()
                .join("")
                .trim()
                .to_owned();

            asserts.push(SchAssert {
                id,
                test,
                message,
                is_assert,
            });
        }

        if !asserts.is_empty() {
            rules.push(SchRule { context, asserts });
        }
    }

    Ok(CompiledSch { rules, namespaces })
}

// ── XPath 2.0 construct detection ────────────────────────────────────────────

/// Returns true if the expression contains constructs not supported by XPath 1.0.
fn is_xpath2(expr: &str) -> bool {
    // xs: constructor / cast
    if expr.contains("xs:") {
        return true;
    }
    // XPath 2.0 quantified expressions
    if expr.contains("every ") || expr.contains("some ") {
        return true;
    }
    // XPath 2.0 string functions not in XPath 1.0
    if expr.contains("upper-case(") || expr.contains("lower-case(") {
        return true;
    }
    // abs() is not in XPath 1.0
    if expr.contains("abs(") {
        return true;
    }
    // distinct-values, tokenize, matches, etc.
    if expr.contains("distinct-values(") || expr.contains("tokenize(") || expr.contains("matches(")
    {
        return true;
    }
    // ends-with() and exists() are XPath 2.0 (not in XPath 1.0)
    if expr.contains("ends-with(") || expr.contains("exists(") {
        return true;
    }
    false
}

// ── Main validation entry point ───────────────────────────────────────────────

/// Validate a CII XML document against the EN16931 Schematron.
///
/// Rules using XPath 2.0 constructs unsupported by libxml2 are recorded as
/// `Notice`-severity issues with `rule_id` prefixed `"SKIP:"` rather than
/// silently passing.
pub fn validate_en16931_schematron(xml: &[u8]) -> Result<ValidationResult, ValidationError> {
    // Resolve schemas dir once and use it to prime the OnceCell.
    // If the OnceCell is already populated we still need the schemas_dir for
    // the path stored inside — but since it's cached we just use what's there.
    let schemas_dir = resolve_schemas_dir()?;

    let compiled = COMPILED_SCH.get_or_init(|| load_schematron(schemas_dir.as_path()));

    let compiled = compiled
        .as_ref()
        .map_err(|e| ValidationError::SchemaLoad(e.clone()))?;

    // Parse the target XML with libxml.
    let parser = Parser::default();
    let doc = parser
        .parse_string(xml)
        .map_err(|_| ValidationError::Engine("Failed to parse CII XML for schematron".into()))?;

    // Build an XPath context and register all required namespaces.
    let mut ctx = Context::new(&doc)
        .map_err(|_| ValidationError::Engine("Failed to create XPath context".into()))?;

    for (prefix, uri) in &compiled.namespaces {
        ctx.register_namespace(prefix, uri).map_err(|_| {
            ValidationError::Engine(format!("Failed to register namespace {prefix}"))
        })?;
    }

    // XPath 1.0 is not a complete implementation of this xslt2 schema, even
    // when a particular document happens not to trigger a SKIP notice.
    let mut issues = vec![ValidationIssue {
        rule_id: Some("INCOMPLETE".into()),
        severity: ValidationSeverity::Notice,
        message: "Partial EN16931 checks only: the native engine implements XPath 1.0".into(),
        line: None,
        source: ValidationSource::Schematron,
    }];

    for rule in &compiled.rules {
        // Find all nodes matching the rule context.
        // If the context XPath itself contains XPath 2.0 constructs, skip the whole rule.
        if is_xpath2(&rule.context) {
            // Record one Notice for the skipped rule context.
            issues.push(ValidationIssue {
                rule_id: Some(format!("SKIP:context:{}", rule.context)),
                severity: ValidationSeverity::Notice,
                message: format!(
                    "Rule context '{}' uses XPath 2.0 — not evaluated (libxml2 XPath 1.0 only)",
                    rule.context
                ),
                line: None,
                source: ValidationSource::Schematron,
            });
            continue;
        }

        let context_nodes = match ctx.findnodes(&rule.context, None) {
            Ok(nodes) => nodes,
            Err(()) => {
                // XPath 1.0 evaluation error on the context expression.
                issues.push(ValidationIssue {
                    rule_id: Some(format!("SKIP:context:{}", rule.context)),
                    severity: ValidationSeverity::Notice,
                    message: format!(
                        "Rule context '{}' could not be evaluated (XPath error)",
                        rule.context
                    ),
                    line: None,
                    source: ValidationSource::Schematron,
                });
                continue;
            }
        };

        // No matching nodes → rule does not apply to this document.
        if context_nodes.is_empty() {
            continue;
        }

        for node in &context_nodes {
            for assert in &rule.asserts {
                // Detect XPath 2.0 before attempting evaluation.
                if is_xpath2(&assert.test) {
                    issues.push(ValidationIssue {
                        rule_id: Some(format!("SKIP:{}", assert.id)),
                        severity: ValidationSeverity::Notice,
                        message: format!(
                            "[{}] uses XPath 2.0 — not evaluated (libxml2 XPath 1.0 only): {}",
                            assert.id, assert.message
                        ),
                        line: None,
                        source: ValidationSource::Schematron,
                    });
                    continue;
                }

                // Evaluate the test XPath in the context of the matched node.
                let result = ctx.node_evaluate(&assert.test, node);

                match result {
                    Err(()) => {
                        // Evaluation error — could be unsupported syntax not caught above.
                        issues.push(ValidationIssue {
                            rule_id: Some(format!("SKIP:{}", assert.id)),
                            severity: ValidationSeverity::Notice,
                            message: format!(
                                "[{}] XPath evaluation error (possible unsupported XPath 2.0): {}",
                                assert.id, assert.message
                            ),
                            line: None,
                            source: ValidationSource::Schematron,
                        });
                    }
                    Ok(obj) => {
                        // Convert XPath result to boolean.
                        let passed = obj.get_number_of_nodes() > 0
                            || obj.to_string().trim() == "true"
                            || (!obj.to_string().trim().is_empty()
                                && obj.to_string().trim() != "0"
                                && obj.to_string().trim() != "false"
                                && obj.to_string().trim() != "NaN");

                        let is_failure = if assert.is_assert {
                            // <assert>: fails when test is FALSE
                            !passed
                        } else {
                            // <report>: fires (warning) when test is TRUE
                            passed
                        };

                        if is_failure {
                            let severity = if assert.is_assert {
                                ValidationSeverity::Error
                            } else {
                                ValidationSeverity::Warning
                            };
                            issues.push(ValidationIssue {
                                rule_id: Some(assert.id.clone()),
                                severity,
                                message: assert.message.clone(),
                                line: None, // libxml XPath doesn't give source line for assertions
                                source: ValidationSource::Schematron,
                            });
                        }
                    }
                }
            }
        }
    }

    let valid = !issues
        .iter()
        .any(|i| i.severity == ValidationSeverity::Error);

    Ok(ValidationResult { valid, issues })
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
    fn en16931_golden_passes_schematron() {
        let xml = golden_en16931();
        let result = validate_en16931_schematron(&xml).unwrap();
        let errors: Vec<_> = result
            .issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Error)
            .collect();
        assert!(
            errors.is_empty(),
            "EN16931 golden should have 0 schematron errors; got: {errors:#?}"
        );
        assert!(result.valid);
    }

    #[test]
    fn invalid_xpath2_amount_never_receives_complete_valid_result() {
        let xml = String::from_utf8(golden_en16931()).unwrap();
        let xml = xml.replace("<ram:GrandTotalAmount>", "<ram:GrandTotalAmount>999");
        let result = validate_en16931_schematron(xml.as_bytes()).unwrap();
        assert!(!result.is_complete());
        assert!(!result.is_complete_valid());
        assert!(result.issues.iter().any(|i| i
            .rule_id
            .as_deref()
            .is_some_and(|id| id.starts_with("SKIP:"))));
    }

    #[test]
    fn issues_carry_schematron_source() {
        let xml = golden_en16931();
        let result = validate_en16931_schematron(&xml).unwrap();
        // Every issue should be sourced from Schematron.
        for issue in &result.issues {
            assert_eq!(issue.source, ValidationSource::Schematron);
        }
    }

    #[test]
    fn schematron_detects_xpath2_constructs() {
        assert!(is_xpath2("xs:decimal(foo)"));
        assert!(is_xpath2("every $x in foo satisfies bar"));
        assert!(is_xpath2("upper-case(ram:TypeCode) = 'VAT'"));
        assert!(is_xpath2("abs(xs:decimal(ram:Amount))"));
        assert!(is_xpath2("ends-with(ram:ID, 'foo')"));
        assert!(is_xpath2("exists(ram:Something)"));
        assert!(!is_xpath2("normalize-space(ram:ID) != ''"));
        assert!(!is_xpath2("not(ram:Something)"));
        assert!(!is_xpath2(
            "string-length(substring-after(../ram:Amount,'.'))<=2"
        ));
    }
    #[test]
    fn namespace_attributes_do_not_override_schematron_instructions() {
        let schema = r#"<schema xmlns="http://purl.oclc.org/dsdl/schematron" xmlns:e="urn:extension">
          <ns e:prefix="wrong" prefix="cii" e:uri="urn:wrong" uri="urn:cii"/>
          <ns e:prefix="ignored" uri="urn:ignored"/>
          <ns prefix="ignored" e:uri="urn:ignored"/>
          <pattern>
            <rule e:context="wrong" context="/Invoice">
              <assert e:id="wrong" id="good" e:test="false()" test="true()">kept</assert>
              <assert e:id="not-an-id" test="true()">without id</assert>
              <assert id="ignored" e:test="false()">ignored</assert>
            </rule>
            <rule e:context="/Ignored"><assert test="false()">ignored</assert></rule>
          </pattern>
        </schema>"#;
        let parsed = parse_schematron(schema).unwrap();
        assert_eq!(parsed.namespaces, vec![("cii".into(), "urn:cii".into())]);
        assert_eq!(parsed.rules.len(), 1);
        assert_eq!(parsed.rules[0].context, "/Invoice");
        assert_eq!(parsed.rules[0].asserts.len(), 2);
        assert_eq!(parsed.rules[0].asserts[0].id, "good");
        assert_eq!(parsed.rules[0].asserts[0].test, "true()");
        assert_eq!(parsed.rules[0].asserts[1].id, "");
    }
}
