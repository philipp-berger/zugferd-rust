//! PDF/A-3b rule engine.
//!
//! Evaluates the compiled veraPDF rules over the lopdf object model via the
//! extractor adapters, then adds the ZUGFeRD-specific checks that PDF/A-3b alone
//! does not mandate but ZUGFeRD does (an embedded associated XML file whose name
//! matches fx:DocumentFileName).

use lopdf::Document;
use serde_json::Value;

use crate::pdfa::evaluator::{eval_expr, PropertyBag};
use crate::pdfa::extractor::{extract_all_facts, ExtractedFacts, SINGLE_INSTANCE_TYPES};
use crate::pdfa::result::{PdfaIssue, PdfaSeverity, PdfaValidationResult, RuleDescriptor};
use crate::pdfa::rules_generated::RULES;

/// Fill %1, %2 ... message slots with bag property values.
fn format_message(rule: &RuleDescriptor, bag: Option<&PropertyBag>) -> String {
    if rule.error_arguments.is_empty() || bag.is_none() {
        return rule.error_message.to_string();
    }
    let bag = bag.unwrap();
    let mut msg = rule.error_message.to_string();
    for (i, arg_name) in rule.error_arguments.iter().enumerate() {
        let slot = format!("%{}", i + 1);
        let replacement = match bag.get(*arg_name) {
            None | Some(Value::Null) => "(absent)".to_string(),
            Some(v) => match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            },
        };
        msg = msg.replace(&slot, &replacement);
    }
    msg
}

fn error_issue(rule: &RuleDescriptor, message: String) -> PdfaIssue {
    PdfaIssue {
        rule_id: rule.id.to_string(),
        clause: Some(rule.clause.to_string()),
        severity: PdfaSeverity::Error,
        message,
    }
}

/// Evaluate the compiled veraPDF rules over the extracted facts.
fn evaluate_vera_pdf_rules(facts: &ExtractedFacts) -> Vec<PdfaIssue> {
    let mut issues = Vec::new();

    for rule in RULES {
        let bags = facts
            .by_type
            .get(rule.object_type)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);

        if bags.is_empty() {
            if SINGLE_INSTANCE_TYPES.contains(&rule.object_type) {
                issues.push(error_issue(
                    rule,
                    format!(
                        "{} (no {} present in PDF)",
                        rule.error_message, rule.object_type
                    ),
                ));
            }
            continue;
        }

        for bag in bags {
            let pass = match eval_expr(rule.test, bag) {
                Ok(p) => p,
                Err(e) => {
                    issues.push(error_issue(
                        rule,
                        format!("Rule {} could not be evaluated: {}", rule.id, e),
                    ));
                    continue;
                }
            };
            if !pass {
                issues.push(error_issue(rule, format_message(rule, Some(bag))));
            }
        }
    }

    issues
}

/// ZUGFeRD-specific checks beyond plain PDF/A-3b conformance.
fn evaluate_zugferd_checks(facts: &ExtractedFacts) -> Vec<PdfaIssue> {
    let mut issues = Vec::new();

    if !facts.contains_embedded_file {
        issues.push(PdfaIssue {
            rule_id: "ZUGFeRD:embedded-file".to_string(),
            clause: None,
            severity: PdfaSeverity::Error,
            message: "No embedded file found: a ZUGFeRD PDF must contain an associated XML invoice in the EmbeddedFiles name tree.".to_string(),
        });
    }

    if !facts.contains_af {
        issues.push(PdfaIssue {
            rule_id: "ZUGFeRD:af-array".to_string(),
            clause: None,
            severity: PdfaSeverity::Error,
            message: "The document catalog does not contain a non-empty /AF array referencing the embedded invoice.".to_string(),
        });
    }

    // fx:DocumentFileName must match an actual attachment name.
    if facts.contains_embedded_file && facts.xmp.present {
        match &facts.xmp.document_file_name {
            None => {
                issues.push(PdfaIssue {
                    rule_id: "ZUGFeRD:fx:DocumentFileName".to_string(),
                    clause: None,
                    severity: PdfaSeverity::Error,
                    message:
                        "XMP fx:DocumentFileName is absent; it must name the embedded invoice file."
                            .to_string(),
                });
            }
            Some(declared) => {
                if !facts.attachment_filenames.contains(declared) {
                    let actual_hint = facts
                        .attachment_filename
                        .as_ref()
                        .map(|n| format!(" (e.g. \"{n}\")"))
                        .unwrap_or_default();
                    issues.push(PdfaIssue {
                        rule_id: "ZUGFeRD:fx:DocumentFileName".to_string(),
                        clause: None,
                        severity: PdfaSeverity::Error,
                        message: format!(
                            "XMP fx:DocumentFileName \"{declared}\" does not match any embedded file name{actual_hint}."
                        ),
                    });
                }
            }
        }
    }

    // Advisory: /ObjStm present in the document (PDF/A forbids object streams).
    // We emit a Warning, not an Error, so `valid` is not affected.
    let has_obj_stm = facts
        .by_type
        .get("_ObjStm")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    if has_obj_stm {
        issues.push(PdfaIssue {
            rule_id: "advisory:ObjStm".to_string(),
            clause: None,
            severity: PdfaSeverity::Warning,
            message:
                "The document contains /ObjStm (object streams); PDF/A-3b forbids object streams."
                    .to_string(),
        });
    }

    issues
}

pub fn evaluate(facts: &ExtractedFacts) -> PdfaValidationResult {
    let mut issues = evaluate_vera_pdf_rules(facts);
    issues.extend(evaluate_zugferd_checks(facts));
    let valid = issues.iter().all(|i| i.severity != PdfaSeverity::Error);
    PdfaValidationResult { valid, issues }
}

/// Full pipeline: load PDF → extract facts → evaluate rules.
pub fn evaluate_document(doc: &Document) -> PdfaValidationResult {
    let facts = extract_all_facts(doc);
    evaluate(&facts)
}
