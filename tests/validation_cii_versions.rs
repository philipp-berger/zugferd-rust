#![cfg(feature = "validation")]

//! Syntax-only release compatibility checks; these do not certify business rules.
use std::{collections::BTreeSet, fs, path::PathBuf};
use zugferd::{validate_cii_xsd, validate_cii_xsd_version, CiiSchemaVersion, ZugferdProfile};

const VERSIONS: [CiiSchemaVersion; 2] =
    [CiiSchemaVersion::FacturX108, CiiSchemaVersion::FacturX1092];
const PROFILES: [(&str, ZugferdProfile); 6] = [
    ("minimum", ZugferdProfile::Minimum),
    ("basicwl", ZugferdProfile::BasicWl),
    ("basic", ZugferdProfile::Basic),
    ("en16931", ZugferdProfile::En16931),
    ("extended", ZugferdProfile::Extended),
    ("cii-xrechnung", ZugferdProfile::Xrechnung),
];

fn golden(name: &str) -> String {
    fs::read_to_string(format!(
        "{}/tests/golden/{name}/invoice.xml",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

#[test]
fn legacy_golden_invoices_pass_both_releases_and_default() {
    for (name, profile) in PROFILES {
        let xml = golden(name);
        for version in VERSIONS {
            let result = validate_cii_xsd_version(xml.as_bytes(), &Some(profile), version).unwrap();
            assert!(result.valid, "{name} {version:?}: {:?}", result.issues);
        }
        assert!(
            validate_cii_xsd(xml.as_bytes(), &None).unwrap().valid,
            "{name}"
        );
    }
}

#[test]
fn unexpected_currency_element_fails_every_profile_and_release() {
    for (name, profile) in PROFILES {
        let xml = golden(name).replace("InvoiceCurrencyCode", "UnexpectedCurrencyCode");
        for version in VERSIONS {
            let result = validate_cii_xsd_version(xml.as_bytes(), &Some(profile), version).unwrap();
            assert!(!result.valid, "{name} {version:?}");
            assert!(result
                .issues
                .iter()
                .any(|i| i.message.contains("UnexpectedCurrencyCode")));
        }
    }
}

#[test]
fn extended_line_summation_cardinality_changed_but_duplicates_still_fail() {
    let xml = golden("extended");
    let start = xml
        .find("<ram:SpecifiedTradeSettlementLineMonetarySummation>")
        .unwrap();
    let end = start
        + xml[start..]
            .find("</ram:SpecifiedTradeSettlementLineMonetarySummation>")
            .unwrap()
        + "</ram:SpecifiedTradeSettlementLineMonetarySummation>".len();
    for replacement in ["", "<ram:SpecifiedTradeSettlementLineMonetarySummation/>"] {
        let mut changed = xml.clone();
        changed.replace_range(start..end, replacement);
        let legacy = validate_cii_xsd_version(
            changed.as_bytes(),
            &Some(ZugferdProfile::Extended),
            CiiSchemaVersion::FacturX108,
        )
        .unwrap();
        assert!(
            !legacy.valid,
            "legacy must require summation and LineTotalAmount"
        );
        let current =
            validate_cii_xsd(changed.as_bytes(), &Some(ZugferdProfile::Extended)).unwrap();
        assert!(current.valid, "{:?}", current.issues);
    }
    let mut duplicate = xml.clone();
    duplicate.insert_str(end, &xml[start..end]);
    for version in VERSIONS {
        let result = validate_cii_xsd_version(
            duplicate.as_bytes(),
            &Some(ZugferdProfile::Extended),
            version,
        )
        .unwrap();
        assert!(!result.valid);
        assert!(result.issues.iter().any(|i| i
            .message
            .contains("SpecifiedTradeSettlementLineMonetarySummation")));
    }
}

#[test]
fn extended_financial_adjustment_requires_reason_and_amount() {
    let xml = golden("extended");
    let anchor = "</ram:SpecifiedTradeSettlementHeaderMonetarySummation>";
    let adjustment = "<ram:SpecifiedFinancialAdjustment><ram:Reason>Settlement rounding</ram:Reason><ram:ActualAmount>0.01</ram:ActualAmount></ram:SpecifiedFinancialAdjustment>";
    let current = xml.replace(anchor, &format!("{anchor}{adjustment}"));
    assert!(validate_cii_xsd(current.as_bytes(), &None).unwrap().valid);
    assert!(
        !validate_cii_xsd_version(current.as_bytes(), &None, CiiSchemaVersion::FacturX108)
            .unwrap()
            .valid
    );
    for invalid in [
        adjustment.replace("<ram:Reason>Settlement rounding</ram:Reason>", ""),
        adjustment.replace("<ram:ActualAmount>0.01</ram:ActualAmount>", ""),
    ] {
        let invalid = xml.replace(anchor, &format!("{anchor}{invalid}"));
        assert!(!validate_cii_xsd(invalid.as_bytes(), &None).unwrap().valid);
    }
}

#[test]
fn all_profile_imports_resolve_locally_within_the_selected_release() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/schemas/cii");
    for version in ["1.08", "1.09.2"] {
        let mut release_files = BTreeSet::new();
        for profile in ["MINIMUM", "BASICWL", "BASIC", "EN16931", "EXTENDED"] {
            let prefix = format!("Factur-X_{version}_{profile}");
            let mut pending = vec![format!("{prefix}.xsd")];
            let mut visited = BTreeSet::new();
            while let Some(file) = pending.pop() {
                if !visited.insert(file.clone()) {
                    continue;
                }
                assert!(
                    file.starts_with(&prefix) && !file.contains('/') && !file.contains(".."),
                    "{file}"
                );
                let xml = fs::read_to_string(root.join(&file)).unwrap();
                let doc = roxmltree::Document::parse(&xml).unwrap();
                for node in doc.descendants().filter(|n| {
                    n.has_tag_name(("http://www.w3.org/2001/XMLSchema", "import"))
                        || n.has_tag_name(("http://www.w3.org/2001/XMLSchema", "include"))
                }) {
                    let location = node
                        .attributes()
                        .find(|a| a.namespace().is_none() && a.name() == "schemaLocation")
                        .unwrap()
                        .value();
                    pending.push(location.to_owned());
                }
            }
            assert_eq!(visited.len(), 4, "{prefix}");
            release_files.extend(visited);
        }
        assert_eq!(release_files.len(), 20);
    }
}
