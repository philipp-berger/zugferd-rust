#![cfg(feature = "validation")]

//! Mutations of the existing repository fixture; no external invoice data.
//! Run explicitly with SAXON_CLASSPATH and --ignored.
use std::time::Duration;
use zugferd::validator::{SaxonValidator, ValidationResult, ValidationSeverity};

const GOLDEN: &str = include_str!("golden/en16931/invoice.xml");

fn validate(xml: &str) -> ValidationResult {
    SaxonValidator {
        java: "java".into(),
        classpath: std::env::var_os("SAXON_CLASSPATH").expect("SAXON_CLASSPATH"),
        timeout: Duration::from_secs(30),
    }
    .validate_en16931(xml.as_bytes())
    .unwrap()
}

fn has_rule(result: &ValidationResult, rule: &str) -> bool {
    result
        .issues
        .iter()
        .any(|i| i.rule_id.as_deref() == Some(rule))
}

#[test]
#[ignore = "requires SAXON_CLASSPATH and Java"]
fn cen_1317_currency_code_replacement() {
    let good = validate(&GOLDEN.replace("EUR", "STN"));
    assert!(good.is_complete_valid(), "{:?}", good.issues);
    let bad = validate(&GOLDEN.replace("EUR", "STD"));
    assert!(!bad.valid);
    assert!(has_rule(&bad, "BR-CL-04"));
    assert!(has_rule(&bad, "BR-CL-03"));
}

#[test]
#[ignore = "requires SAXON_CLASSPATH and Java"]
fn cen_1317_attachment_attributes_and_cardinality() {
    let attachment = r#"<ram:AttachmentBinaryObject mimeCode="application/pdf" filename="support.pdf">YQ==</ram:AttachmentBinaryObject>"#;
    let insert = |content: &str| {
        GOLDEN.replace("</ram:ApplicableHeaderTradeAgreement>", &format!(
        "<ram:AdditionalReferencedDocument><ram:IssuerAssignedID>support</ram:IssuerAssignedID><ram:TypeCode>916</ram:TypeCode>{content}</ram:AdditionalReferencedDocument></ram:ApplicableHeaderTradeAgreement>"))
    };
    let good = validate(&insert(&format!(
        "<ram:Name>Supporting document</ram:Name>{attachment}"
    )));
    assert!(good.is_complete_valid(), "{:?}", good.issues);
    for (attribute, rule) in [
        (" mimeCode=\"application/pdf\"", "CII-DT-105"),
        (" filename=\"support.pdf\"", "CII-DT-106"),
    ] {
        let bad = validate(&insert(&attachment.replace(attribute, "")));
        assert!(!bad.valid);
        assert!(has_rule(&bad, rule), "{rule}: {:?}", bad.issues);
    }
    let bad = validate(&insert(&format!(
        "<ram:Name>A</ram:Name><ram:Name>B</ram:Name>{attachment}{attachment}"
    )));
    for rule in ["CII-SR-475", "CII-SR-476"] {
        assert!(bad.issues.iter().any(
            |i| i.rule_id.as_deref() == Some(rule) && i.severity == ValidationSeverity::Warning
        ));
    }
}

#[test]
#[ignore = "requires SAXON_CLASSPATH and Java"]
fn cen_1317_mandate_cardinality() {
    let term = "<ram:SpecifiedTradePaymentTerms><ram:DirectDebitMandateID>M1</ram:DirectDebitMandateID></ram:SpecifiedTradePaymentTerms>";
    let insert = |count| {
        GOLDEN.replace(
            "<ram:SpecifiedTradeSettlementHeaderMonetarySummation>",
            &format!(
                "{}<ram:SpecifiedTradeSettlementHeaderMonetarySummation>",
                term.repeat(count)
            ),
        )
    };
    let good = validate(&insert(1));
    assert!(good.is_complete_valid(), "{:?}", good.issues);
    let bad = validate(&insert(2));
    assert!(!bad.valid);
    assert!(has_rule(&bad, "CII-SR-497"));
}

#[test]
#[ignore = "requires SAXON_CLASSPATH and Java"]
fn cen_1317_line_document_rule_context() {
    assert!(!has_rule(&validate(GOLDEN), "CII-SR-035"));
    let bad = validate(&GOLDEN.replace(
        "<ram:LineID>1</ram:LineID>",
        "<ram:LineID>1</ram:LineID><ram:DescriptionCode>forbidden</ram:DescriptionCode>",
    ));
    assert!(has_rule(&bad, "CII-SR-035"));
}

#[test]
#[ignore = "requires SAXON_CLASSPATH and Java"]
fn cen_1317_decimal_line_and_tax_sums() {
    let start = GOLDEN
        .find("<ram:IncludedSupplyChainTradeLineItem>")
        .unwrap();
    let end = GOLDEN
        .find("</ram:IncludedSupplyChainTradeLineItem>")
        .unwrap()
        + "</ram:IncludedSupplyChainTradeLineItem>".len();
    let line = &GOLDEN[start..end];
    let lines = format!(
        "{}{}",
        line.replace("1100.00", "0.10"),
        line.replace("1100.00", "0.20")
            .replace("<ram:LineID>1", "<ram:LineID>2")
    );
    let xml = GOLDEN.replace(line, &lines).replace("1100.00", "0.30");
    let good = validate(&xml);
    assert!(good.is_complete_valid(), "{:?}", good.issues);
    let bad = validate(&xml.replace("<ram:LineTotalAmount>0.30", "<ram:LineTotalAmount>0.31"));
    assert!(has_rule(&bad, "BR-CO-10"));
    assert!(!bad.valid);

    // Two rates exercise the sum of VAT breakdowns, not just a single amount.
    let tax_start = GOLDEN
        .find("<ram:ApplicableTradeTax>\n        <ram:CalculatedAmount>")
        .unwrap();
    let tax_end = tax_start
        + GOLDEN[tax_start..]
            .find("</ram:ApplicableTradeTax>")
            .unwrap()
        + "</ram:ApplicableTradeTax>".len();
    let tax = &GOLDEN[tax_start..tax_end];
    let standard_line = line
        .replace("1100.00", "100.00")
        .replace("<ram:CategoryCode>AE", "<ram:CategoryCode>S");
    let lines = format!(
        "{}{}",
        standard_line.replace(
            "<ram:RateApplicablePercent>0.00",
            "<ram:RateApplicablePercent>7.00"
        ),
        standard_line
            .replace(
                "<ram:RateApplicablePercent>0.00",
                "<ram:RateApplicablePercent>19.00"
            )
            .replace("<ram:LineID>1", "<ram:LineID>2")
    );
    let standard_tax = tax
        .replace("1100.00", "100.00")
        .replace("<ram:CategoryCode>AE", "<ram:CategoryCode>S")
        .replace(
            "<ram:ExemptionReason>Reverse Charge</ram:ExemptionReason>",
            "",
        );
    let taxes = format!(
        "{}{}",
        standard_tax.replace(">0.00<", ">7.00<"),
        standard_tax.replace(">0.00<", ">19.00<")
    );
    let xml = GOLDEN
        .replace(line, &lines)
        .replace(tax, &taxes)
        .replace("1100.00", "200.00")
        .replace(
            "<ram:TaxTotalAmount currencyID=\"EUR\">0.00",
            "<ram:TaxTotalAmount currencyID=\"EUR\">26.00",
        )
        .replace(
            "<ram:GrandTotalAmount>200.00",
            "<ram:GrandTotalAmount>226.00",
        )
        .replace(
            "<ram:DuePayableAmount>200.00",
            "<ram:DuePayableAmount>226.00",
        );
    let good = validate(&xml);
    assert!(good.is_complete_valid(), "{:?}", good.issues);
    let bad = validate(&xml.replace(
        "<ram:TaxTotalAmount currencyID=\"EUR\">26.00",
        "<ram:TaxTotalAmount currencyID=\"EUR\">26.01",
    ));
    assert!(!bad.valid);
    assert!(has_rule(&bad, "BR-CO-14"));
}

#[test]
#[ignore = "requires SAXON_CLASSPATH and Java"]
fn cen_1317_decimal_allowance_charge_sums() {
    let mut entries = String::new();
    for (charge, amount) in [
        (false, "0.10"),
        (false, "0.20"),
        (true, "0.20"),
        (true, "0.40"),
    ] {
        entries.push_str(&format!("<ram:SpecifiedTradeAllowanceCharge><ram:ChargeIndicator><udt:Indicator>{charge}</udt:Indicator></ram:ChargeIndicator><ram:ActualAmount>{amount}</ram:ActualAmount><ram:Reason>Adjustment</ram:Reason><ram:CategoryTradeTax><ram:TypeCode>VAT</ram:TypeCode><ram:CategoryCode>AE</ram:CategoryCode><ram:RateApplicablePercent>0</ram:RateApplicablePercent></ram:CategoryTradeTax></ram:SpecifiedTradeAllowanceCharge>"));
    }
    let xml = GOLDEN.replace("<ram:SpecifiedTradeSettlementHeaderMonetarySummation>",
        &format!("{entries}<ram:SpecifiedTradeSettlementHeaderMonetarySummation>"))
        .replace("<ram:TaxBasisTotalAmount>1100.00", "<ram:AllowanceTotalAmount>0.30</ram:AllowanceTotalAmount><ram:ChargeTotalAmount>0.60</ram:ChargeTotalAmount><ram:TaxBasisTotalAmount>1100.30")
        .replace("<ram:BasisAmount>1100.00", "<ram:BasisAmount>1100.30")
        .replace("<ram:GrandTotalAmount>1100.00", "<ram:GrandTotalAmount>1100.30")
        .replace("<ram:DuePayableAmount>1100.00", "<ram:DuePayableAmount>1100.30");
    let good = validate(&xml);
    assert!(good.is_complete_valid(), "{:?}", good.issues);
    for (old, new, rule) in [
        (
            "<ram:AllowanceTotalAmount>0.30",
            "<ram:AllowanceTotalAmount>0.31",
            "BR-CO-11",
        ),
        (
            "<ram:ChargeTotalAmount>0.60",
            "<ram:ChargeTotalAmount>0.61",
            "BR-CO-12",
        ),
    ] {
        let bad = validate(&xml.replace(old, new));
        assert!(!bad.valid);
        assert!(has_rule(&bad, rule), "{rule}: {:?}", bad.issues);
    }
}

#[test]
#[ignore = "requires SAXON_CLASSPATH and Java"]
fn cen_1317_igic_ipsi_rule_identifiers_and_rates() {
    for (category, rate, tax, total, prefix) in [
        ("L", "7.00", "77.00", "1177.00", "BR-IP"),
        ("M", "0.00", "0.00", "1100.00", "BR-IG"),
    ] {
        let xml = GOLDEN
            .replace(
                "<ram:CategoryCode>AE",
                &format!("<ram:CategoryCode>{category}"),
            )
            .replace(
                "<ram:ExemptionReason>Reverse Charge</ram:ExemptionReason>",
                "",
            )
            .replace(
                "<ram:RateApplicablePercent>0.00",
                &format!("<ram:RateApplicablePercent>{rate}"),
            )
            .replace(
                "<ram:CalculatedAmount>0.00",
                &format!("<ram:CalculatedAmount>{tax}"),
            )
            .replace(
                "<ram:TaxTotalAmount currencyID=\"EUR\">0.00",
                &format!("<ram:TaxTotalAmount currencyID=\"EUR\">{tax}"),
            )
            .replace(
                "<ram:GrandTotalAmount>1100.00",
                &format!("<ram:GrandTotalAmount>{total}"),
            )
            .replace(
                "<ram:DuePayableAmount>1100.00",
                &format!("<ram:DuePayableAmount>{total}"),
            );
        let good = validate(&xml);
        assert!(good.is_complete_valid(), "{prefix}: {:?}", good.issues);
        let bad = validate(&xml.replace(
            &format!("<ram:RateApplicablePercent>{rate}"),
            "<ram:RateApplicablePercent>-1",
        ));
        assert!(!bad.valid);
        assert!(has_rule(&bad, &format!("{prefix}-05")));
    }
}
