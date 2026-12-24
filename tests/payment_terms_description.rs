use chrono::{TimeZone, Utc};
use rust_decimal_macros::dec;
#[cfg(feature = "validation")]
use zugferd::validator::validate_cii_xsd;
use zugferd::{parse_cii_xml, parse_ubl_xml, serialize_to_ubl, serialize_to_xml, ZugferdProfile};

const DESCRIPTION: &str = "Zahlbar bis 31.12.2026, 2% Skonto bis 14.11.2026";
const SUMMATION: &str = "<ram:SpecifiedTradeSettlementHeaderMonetarySummation>";

fn combined_terms(description: &str) -> String {
    format!(
        "<ram:SpecifiedTradePaymentTerms>\
<ram:Description>{description}</ram:Description>\
<ram:DueDateDateTime><udt:DateTimeString format=\"102\">20261114</udt:DateTimeString></ram:DueDateDateTime>\
<ram:ApplicableTradePaymentDiscountTerms>\
<ram:BasisPeriodMeasure unitCode=\"DAY\">14</ram:BasisPeriodMeasure>\
<ram:CalculationPercent>2</ram:CalculationPercent>\
</ram:ApplicableTradePaymentDiscountTerms>\
</ram:SpecifiedTradePaymentTerms>"
    )
}

fn ordinary_terms(description: Option<&str>) -> String {
    format!(
        "<ram:SpecifiedTradePaymentTerms>{}\
<ram:DueDateDateTime><udt:DateTimeString format=\"102\">20261231</udt:DateTimeString></ram:DueDateDateTime>\
</ram:SpecifiedTradePaymentTerms>",
        description
            .map(|d| format!("<ram:Description>{d}</ram:Description>"))
            .unwrap_or_default()
    )
}

fn external_extended(terms: &str) -> String {
    let golden = include_str!("golden/en16931/invoice.xml");
    assert!(!golden.contains("SpecifiedTradePaymentTerms"));
    let xml = golden.replacen(SUMMATION, &format!("{terms}{SUMMATION}"), 1);
    assert_ne!(xml, golden);
    #[cfg(feature = "validation")]
    {
        let validation = validate_cii_xsd(xml.as_bytes(), &Some(ZugferdProfile::Extended)).unwrap();
        assert!(validation.valid, "{validation:?}");
    }
    xml
}

fn day(d: u32, m: u32) -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, m, d, 0, 0, 0).unwrap()
}

#[test]
fn combined_discount_terms_keep_description_without_becoming_due_date() {
    let inv = parse_cii_xml(&external_extended(&combined_terms(DESCRIPTION)), None).unwrap();
    let terms = inv.payment_terms.as_ref().expect("BT-20 kept");
    assert_eq!(terms.description.as_deref(), Some(DESCRIPTION));
    assert_eq!(terms.due_date, None);
    assert_eq!(inv.header.due_date, None);
    assert_eq!(inv.payment_details.cash_discounts.len(), 1);
    let discount = &inv.payment_details.cash_discounts[0];
    assert_eq!(discount.due_date, Some(day(14, 11)));
    assert_eq!(discount.percent, Some(dec!(2)));

    let extended = serialize_to_xml(&inv, ZugferdProfile::Extended);
    #[cfg(feature = "validation")]
    {
        let validation =
            validate_cii_xsd(extended.as_bytes(), &Some(ZugferdProfile::Extended)).unwrap();
        assert!(validation.valid, "{validation:?}");
    }
    let reparsed = parse_cii_xml(&extended, None).unwrap();
    assert_eq!(reparsed.payment_terms, inv.payment_terms);
    assert_eq!(reparsed.header.due_date, None);
    assert_eq!(reparsed.payment_details, inv.payment_details);
    assert_eq!(
        serialize_to_xml(&reparsed, ZugferdProfile::Extended),
        extended
    );

    let en16931 = serialize_to_xml(&inv, ZugferdProfile::En16931);
    #[cfg(feature = "validation")]
    {
        let validation =
            validate_cii_xsd(en16931.as_bytes(), &Some(ZugferdProfile::En16931)).unwrap();
        assert!(validation.valid, "{validation:?}");
    }
    let reparsed = parse_cii_xml(&en16931, None).unwrap();
    assert_eq!(reparsed.payment_terms, inv.payment_terms);
    assert_eq!(reparsed.header.due_date, None);
    assert!(reparsed.payment_details.cash_discounts.is_empty());

    let ubl = parse_ubl_xml(&serialize_to_ubl(&inv).unwrap()).unwrap();
    assert_eq!(
        ubl.payment_terms.and_then(|t| t.description).as_deref(),
        Some(DESCRIPTION)
    );
    assert_eq!(ubl.header.due_date, None);
}

#[test]
fn ordinary_terms_take_precedence_over_discount_terms() {
    // Discount terms first, so precedence does not come from document order.
    let xml = external_extended(&format!(
        "{}{}",
        combined_terms(DESCRIPTION),
        ordinary_terms(Some("Ordinary terms"))
    ));
    let inv = parse_cii_xml(&xml, None).unwrap();
    let terms = inv.payment_terms.as_ref().unwrap();
    assert_eq!(terms.description.as_deref(), Some("Ordinary terms"));
    assert_eq!(terms.due_date, Some(day(31, 12)));
    assert_eq!(inv.header.due_date, Some(day(31, 12)));
    assert_eq!(
        inv.payment_details.cash_discounts[0].due_date,
        Some(day(14, 11))
    );
}

#[test]
fn discount_description_fills_missing_ordinary_description() {
    let xml = external_extended(&format!(
        "{}{}",
        ordinary_terms(None),
        combined_terms(DESCRIPTION)
    ));
    let inv = parse_cii_xml(&xml, None).unwrap();
    let terms = inv.payment_terms.as_ref().unwrap();
    assert_eq!(terms.description.as_deref(), Some(DESCRIPTION));
    assert_eq!(terms.due_date, Some(day(31, 12)));
    assert_eq!(inv.header.due_date, Some(day(31, 12)));
    assert_eq!(
        inv.payment_details.cash_discounts[0].due_date,
        Some(day(14, 11))
    );
}

#[test]
fn first_discount_description_wins_when_several_exist() {
    let xml = external_extended(&format!(
        "{}{}",
        combined_terms("First discount"),
        combined_terms("Second discount")
    ));
    let inv = parse_cii_xml(&xml, None).unwrap();
    assert_eq!(
        inv.payment_terms.and_then(|t| t.description).as_deref(),
        Some("First discount")
    );
    assert_eq!(inv.header.due_date, None);
    assert_eq!(inv.payment_details.cash_discounts.len(), 2);
}

#[test]
fn payment_terms_respect_each_cii_profile_schema() {
    let mut header_due = parse_cii_xml(include_str!("golden/en16931/invoice.xml"), None).unwrap();
    assert!(header_due.payment_terms.is_none());
    header_due.header.due_date = Some(day(31, 12));
    let mut terms_due = parse_cii_xml(include_str!("golden/en16931/invoice.xml"), None).unwrap();
    terms_due.payment_terms = Some(zugferd::model::payment::PaymentTerms {
        description: None,
        due_date: Some(day(30, 12)),
    });
    let cases = [
        ("header due", header_due),
        ("terms due", terms_due),
        (
            "ordinary",
            parse_cii_xml(
                &external_extended(&ordinary_terms(Some("Ordinary terms"))),
                None,
            )
            .unwrap(),
        ),
        (
            "fallback",
            parse_cii_xml(
                &external_extended(&format!(
                    "{}{}",
                    ordinary_terms(None),
                    combined_terms(DESCRIPTION)
                )),
                None,
            )
            .unwrap(),
        ),
        (
            "combined",
            parse_cii_xml(&external_extended(&combined_terms(DESCRIPTION)), None).unwrap(),
        ),
    ];
    for profile in [
        ZugferdProfile::Minimum,
        ZugferdProfile::BasicWl,
        ZugferdProfile::Basic,
        ZugferdProfile::En16931,
        ZugferdProfile::Extended,
        ZugferdProfile::Xrechnung,
    ] {
        for (case, inv) in &cases {
            let xml = serialize_to_xml(inv, profile);
            #[cfg(feature = "validation")]
            {
                let validation = validate_cii_xsd(xml.as_bytes(), &Some(profile)).unwrap();
                assert!(validation.valid, "{profile:?}, {case}: {validation:?}");
            }
            assert_eq!(
                xml.contains("<ram:SpecifiedTradePaymentTerms>"),
                profile != ZugferdProfile::Minimum,
                "{profile:?}, {case}"
            );
            if profile == ZugferdProfile::Minimum {
                continue;
            }
            let reparsed = parse_cii_xml(&xml, None).unwrap();
            let description =
                |i: &zugferd::Invoice| i.payment_terms.as_ref().and_then(|t| t.description.clone());
            assert_eq!(
                description(&reparsed),
                description(inv),
                "{profile:?}, {case}"
            );
            let due = inv
                .header
                .due_date
                .or_else(|| inv.payment_terms.as_ref().and_then(|t| t.due_date));
            assert_eq!(reparsed.header.due_date, due, "{profile:?}, {case}");
            let discounts = if profile == ZugferdProfile::Extended {
                inv.payment_details.cash_discounts.len()
            } else {
                0
            };
            assert_eq!(
                reparsed.payment_details.cash_discounts.len(),
                discounts,
                "{profile:?}, {case}"
            );
        }
    }
}
