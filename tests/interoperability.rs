use chrono::{TimeZone, Utc};
use rust_decimal_macros::dec;
use zugferd::model::payment::{BillingPeriod, CashDiscount, PaymentMeans};
use zugferd::{parse_cii_xml, parse_ubl_xml, serialize_to_ubl, serialize_to_xml, ZugferdProfile};

fn invoice() -> zugferd::Invoice {
    parse_cii_xml(include_str!("golden/en16931/invoice.xml"), None).unwrap()
}

#[test]
fn payment_alternatives_do_not_leak_accounts() {
    let mut inv = invoice();
    inv.payment_means.as_mut().unwrap().payee_account_name = Some("Account & owner".into());
    inv.payment_details.additional_means.push(PaymentMeans {
        type_code: "10".into(),
        payee_iban: None,
        payee_bic: None,
        payee_account_name: None,
        payment_reference: None,
    });
    for parsed in [
        parse_cii_xml(&serialize_to_xml(&inv, ZugferdProfile::En16931), None).unwrap(),
        parse_ubl_xml(&serialize_to_ubl(&inv).unwrap()).unwrap(),
    ] {
        assert_eq!(
            parsed.payment_means.as_ref().unwrap().payee_account_name,
            inv.payment_means.as_ref().unwrap().payee_account_name
        );
        assert_eq!(parsed.payment_details.additional_means.len(), 1);
        let cash = &parsed.payment_details.additional_means[0];
        assert_eq!(cash.type_code, "10");
        assert_eq!(
            (&cash.payee_iban, &cash.payee_bic, &cash.payee_account_name),
            (&None, &None, &None)
        );
    }
}

#[test]
fn credit_note_period_and_sepa_identifier_round_trip() {
    let mut inv = invoice();
    inv.header.type_code = zugferd::model::invoice::InvoiceType::Cancellation;
    inv.payment_details.creditor_reference = Some("DE98ZZZ09999999999".into());
    inv.payment_details.billing_period = Some(BillingPeriod {
        start: Some(inv.header.issue_date),
        end: Some(inv.header.issue_date),
    });
    let ubl = serialize_to_ubl(&inv).unwrap();
    #[cfg(feature = "validation")]
    {
        let validation = zugferd::validator::validate_ubl_xml(ubl.as_bytes()).unwrap();
        assert!(validation.valid, "{validation:?}");
    }
    let parsed = parse_ubl_xml(&ubl).unwrap();
    assert_eq!(
        parsed.payment_details.billing_period,
        inv.payment_details.billing_period
    );
    assert_eq!(
        parsed.payment_details.creditor_reference,
        inv.payment_details.creditor_reference
    );
    assert!(
        parse_ubl_xml(&ubl.replace("schemeID=\"SEPA\"", "schemeID=\"0088\""))
            .unwrap()
            .payment_details
            .creditor_reference
            .is_none()
    );
    let cii = serialize_to_xml(&inv, ZugferdProfile::En16931);
    assert_eq!(
        parse_cii_xml(&cii, None).unwrap().payment_details,
        inv.payment_details
    );
}

#[test]
fn discount_date_is_not_invoice_due_date() {
    let mut inv = invoice();
    let due = Utc.with_ymd_and_hms(2026, 12, 31, 0, 0, 0).unwrap();
    inv.header.due_date = Some(due);
    inv.payment_terms = None;
    inv.payment_details.cash_discounts.push(CashDiscount {
        due_date: Some(inv.header.issue_date),
        basis_date: Some(inv.header.issue_date),
        basis_period: Some(dec!(14)),
        basis_period_unit: None,
        basis_amount: Some(dec!(1100)),
        percent: Some(dec!(2)),
        amount: Some(dec!(22)),
    });
    let xml = serialize_to_xml(&inv, ZugferdProfile::Extended);
    #[cfg(feature = "validation")]
    {
        let validation =
            zugferd::validator::validate_cii_xsd(xml.as_bytes(), &Some(ZugferdProfile::Extended))
                .unwrap();
        assert!(validation.valid, "{validation:?}");
    }
    let parsed = parse_cii_xml(&xml, None).unwrap();
    assert_eq!(parsed.header.due_date, Some(due));
    assert_eq!(
        parsed.payment_details.cash_discounts,
        inv.payment_details.cash_discounts
    );
    // Put the discount terms first to reproduce the importer edge case.
    let start = xml.find("      <ram:SpecifiedTradePaymentTerms>").unwrap();
    let end = start
        + xml[start..]
            .find("</ram:SpecifiedTradePaymentTerms>")
            .unwrap()
        + "</ram:SpecifiedTradePaymentTerms>".len();
    let standard = &xml[start..end];
    let reordered = xml.replacen(standard, "", 1).replace(
        "      <ram:SpecifiedTradeSettlementHeaderMonetarySummation>",
        &format!("{standard}\n      <ram:SpecifiedTradeSettlementHeaderMonetarySummation>"),
    );
    assert_eq!(
        parse_cii_xml(&reordered, None).unwrap().header.due_date,
        Some(due)
    );
    let ubl = serialize_to_ubl(&inv).unwrap();
    assert_eq!(parse_ubl_xml(&ubl).unwrap().header.due_date, Some(due));
}

#[test]
fn missing_currency_and_multibyte_date_are_errors() {
    let xml = include_str!("golden/ubl/invoice.xml");
    let doc = roxmltree::Document::parse(xml).unwrap();
    let currency = doc
        .descendants()
        .find(|n| {
            n.has_tag_name((
                "urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2",
                "DocumentCurrencyCode",
            ))
        })
        .unwrap();
    let without = xml.replace(&xml[currency.range()], "");
    assert!(matches!(
        parse_ubl_xml(&without),
        Err(zugferd::error::ParseError::MissingElement(
            "DocumentCurrencyCode"
        ))
    ));
    let date = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "IssueDate")
        .unwrap()
        .text()
        .unwrap();
    assert!(matches!(
        parse_ubl_xml(&xml.replace(date, "123456789é")),
        Err(zugferd::error::ParseError::MalformedDate(_))
    ));
}

#[test]
fn arithmetic_basis_prices_and_line_allowances() {
    use zugferd::model::item::{LineAllowance, LineCharge};
    let mut inv = invoice();
    inv.lines[0].quantity = dec!(6);
    inv.lines[0].unit_price = dec!(14.60);
    inv.lines[0].allowances = Some(vec![LineAllowance {
        amount: dec!(2),
        reason: Some("Line discount".into()),
        reason_code: Some("95".into()),
    }]);
    inv.lines[0].charges = Some(vec![LineCharge {
        amount: dec!(1),
        reason: Some("Handling".into()),
        reason_code: None,
    }]);
    let cii = serialize_to_xml(&inv, ZugferdProfile::En16931);
    let cii = cii.replace("<ram:ChargeAmount>14.60</ram:ChargeAmount>", "<ram:ChargeAmount>1460.00</ram:ChargeAmount><ram:BasisQuantity unitCode=\"C62\">100</ram:BasisQuantity>")
        .replace("<ram:NetPriceProductTradePrice>", "<ram:GrossPriceProductTradePrice><ram:ChargeAmount>1986</ram:ChargeAmount><ram:AppliedTradeAllowanceCharge><ram:ChargeIndicator><udt:Indicator>false</udt:Indicator></ram:ChargeIndicator><ram:ActualAmount>526</ram:ActualAmount></ram:AppliedTradeAllowanceCharge></ram:GrossPriceProductTradePrice><ram:NetPriceProductTradePrice>");
    let parsed = parse_cii_xml(&cii, None).unwrap();
    assert_eq!(parsed.lines[0].unit_price, dec!(14.60));
    assert_eq!(parsed.lines[0].allowances, inv.lines[0].allowances);
    assert_eq!(parsed.lines[0].charges, inv.lines[0].charges);
    assert!(serialize_to_xml(&parsed, ZugferdProfile::En16931)
        .contains("<ram:LineTotalAmount>86.60</ram:LineTotalAmount>"));
    assert!(parse_cii_xml(
        &cii.replace(">100</ram:BasisQuantity>", ">0.0000</ram:BasisQuantity>"),
        None
    )
    .is_err());
    let ubl = serialize_to_ubl(&inv).unwrap().replace("<cbc:PriceAmount currencyID=\"EUR\">14.60</cbc:PriceAmount>", "<cbc:PriceAmount currencyID=\"EUR\">1460.00</cbc:PriceAmount><cbc:BaseQuantity>100</cbc:BaseQuantity><cac:AllowanceCharge><cbc:ChargeIndicator>false</cbc:ChargeIndicator><cbc:Amount currencyID=\"EUR\">526</cbc:Amount></cac:AllowanceCharge>");
    let parsed = parse_ubl_xml(&ubl).unwrap();
    assert_eq!(parsed.lines[0].unit_price, dec!(14.60));
    assert_eq!(parsed.lines[0].allowances, inv.lines[0].allowances);
    assert!(
        parse_ubl_xml(&ubl.replace(">100</cbc:BaseQuantity>", ">0.0000</cbc:BaseQuantity>"))
            .is_err()
    );
}

#[test]
fn arithmetic_zero_quantity_and_fractional_price_rounding() {
    let mut inv = invoice();
    inv.lines[0].quantity = dec!(0.0000);
    inv.lines[0].unit_price = dec!(0.125);
    for parsed in [
        parse_cii_xml(&serialize_to_xml(&inv, ZugferdProfile::En16931), None).unwrap(),
        parse_ubl_xml(&serialize_to_ubl(&inv).unwrap()).unwrap(),
    ] {
        assert_eq!(parsed.lines[0].unit_price, dec!(0.125));
        assert_eq!(parsed.lines[0].quantity, dec!(0));
    }
    assert_eq!(
        zugferd::utils::money::line_net_amount(dec!(0.125), dec!(1), dec!(0.005), dec!(0)),
        dec!(0.12)
    );
    assert_eq!(
        zugferd::utils::money::line_net_amount(dec!(-0.125), dec!(1), dec!(0), dec!(0)),
        dec!(-0.13)
    );
}

#[test]
fn arithmetic_document_percentage_uses_amount_and_basis() {
    let mut inv = invoice();
    inv.allowances = Some(vec![zugferd::model::allowance::Allowance {
        amount: dec!(10),
        is_percent: Some(true),
        base_amount: Some(dec!(200)),
        reason: Some("Volume".into()),
        reason_code: None,
        tax_category_code: Some(zugferd::model::tax::TaxCategoryCode::AE),
        tax_rate_percent: Some(dec!(0)),
    }]);
    let ubl = serialize_to_ubl(&inv).unwrap();
    #[cfg(feature = "validation")]
    {
        let validation = zugferd::validator::validate_ubl_xml(ubl.as_bytes()).unwrap();
        assert!(validation.valid, "{validation:?}");
    }
    assert!(ubl.contains("<cbc:MultiplierFactorNumeric>5.00</cbc:MultiplierFactorNumeric>"));
    assert!(ubl.find("<cbc:Amount").unwrap() < ubl.find("<cbc:BaseAmount").unwrap());
    let cii = serialize_to_xml(&inv, ZugferdProfile::En16931);
    assert!(cii.contains("<ram:CalculationPercent>5.00</ram:CalculationPercent>"));
}

#[test]
fn party_optional_legal_scheme_and_third_address_line() {
    let mut inv = invoice();
    inv.seller.address.third_line = Some("Floor 3 & courtyard".into());
    inv.seller.legal_registration_id = Some("HRB 123".into());
    for scheme in [None, Some("0002".to_owned())] {
        inv.seller.legal_registration_scheme = scheme.clone();
        let cii = serialize_to_xml(&inv, ZugferdProfile::En16931);
        assert!(!cii.contains("schemeID=\"\""));
        for parsed in [
            parse_cii_xml(&cii, None).unwrap(),
            parse_ubl_xml(&serialize_to_ubl(&inv).unwrap()).unwrap(),
        ] {
            assert_eq!(
                parsed.seller.legal_registration_id,
                inv.seller.legal_registration_id
            );
            assert_eq!(parsed.seller.legal_registration_scheme, scheme);
            assert_eq!(
                parsed.seller.address.third_line,
                inv.seller.address.third_line
            );
        }
    }
}

#[test]
fn supporting_documents_and_object_references_round_trip() {
    use zugferd::model::document::{EmbeddedDocument, ObjectReference, SupportingDocument};
    let mut inv = invoice();
    inv.object_reference = Some(ObjectReference {
        id: "Meter & 1".into(),
        scheme: Some("AAB".into()),
    });
    inv.lines[0].object_reference = Some(ObjectReference {
        id: "Line object".into(),
        scheme: None,
    });
    inv.supporting_documents.push(SupportingDocument {
        id: "Evidence-1".into(),
        description: Some("Delivery & work record".into()),
        uri: None,
        attachment: Some(EmbeddedDocument {
            base64_data: "SGVsbG8=".into(),
            mime_code: "text/plain".into(),
            filename: "work & record.txt".into(),
        }),
    });
    inv.supporting_documents.push(SupportingDocument {
        id: "Evidence-2".into(),
        description: None,
        uri: Some("https://example.org/record?a=1&b=2".into()),
        attachment: None,
    });
    let cii = serialize_to_xml(&inv, ZugferdProfile::En16931);
    let ubl = serialize_to_ubl(&inv).unwrap();
    for parsed in [
        parse_cii_xml(&cii, None).unwrap(),
        parse_ubl_xml(&ubl).unwrap(),
    ] {
        assert_eq!(parsed.object_reference, inv.object_reference);
        assert_eq!(
            parsed.lines[0].object_reference,
            inv.lines[0].object_reference
        );
        assert_eq!(parsed.supporting_documents, inv.supporting_documents);
    }
    #[cfg(feature = "validation")]
    {
        let cii_validation =
            zugferd::validator::validate_cii_xsd(cii.as_bytes(), &Some(ZugferdProfile::En16931))
                .unwrap();
        assert!(cii_validation.valid, "{:?}", cii_validation.issues);
    }
    #[cfg(feature = "validation")]
    {
        let ubl_validation = zugferd::validator::validate_ubl_xml(ubl.as_bytes()).unwrap();
        assert!(ubl_validation.valid, "{:?}", ubl_validation);
    }
    assert!(parse_cii_xml(&cii.replace(" mimeCode=\"text/plain\"", ""), None).is_err());
    assert!(parse_ubl_xml(&ubl.replace(" filename=\"work &amp; record.txt\"", "")).is_err());
}

#[test]
fn mixed_taxes_match_upstream_example_amounts() {
    // Independently constructed comparison to FaultierSP/zugferd_rust
    // 912d812e0938d33535db8d60120151ccc685409e src/main.rs (Apache-2.0):
    // 100 at 19 percent plus 44 exempt, total VAT 19 and gross 163.
    let mut inv = invoice();
    inv.lines[0].unit_price = dec!(100);
    inv.lines[0].quantity = dec!(1);
    inv.lines[0].product.vat_category_code = zugferd::model::tax::TaxCategoryCode::S;
    inv.lines[0].product.vat_rate_percent = dec!(19);
    let mut exempt = inv.lines[0].clone();
    exempt.id = "2".into();
    exempt.unit_price = dec!(44);
    exempt.product.vat_category_code = zugferd::model::tax::TaxCategoryCode::E;
    exempt.product.vat_rate_percent = dec!(0);
    inv.lines.push(exempt);
    inv.tax_breakdowns = vec![
        zugferd::model::tax::TaxBreakdown {
            category_code: zugferd::model::tax::TaxCategoryCode::S,
            rate_percent: dec!(19),
            basis_amount: dec!(100),
            calculated_amount: dec!(19),
            exemption_reason: None,
            exemption_reason_code: None,
        },
        zugferd::model::tax::TaxBreakdown {
            category_code: zugferd::model::tax::TaxCategoryCode::E,
            rate_percent: dec!(0),
            basis_amount: dec!(44),
            calculated_amount: dec!(0),
            exemption_reason: Some("Tax-exempt service".into()),
            exemption_reason_code: None,
        },
    ];
    let cii = serialize_to_xml(&inv, ZugferdProfile::En16931);
    assert!(cii.contains("<ram:GrandTotalAmount>163.00</ram:GrandTotalAmount>"));
    for parsed in [
        parse_cii_xml(&cii, None).unwrap(),
        parse_ubl_xml(&serialize_to_ubl(&inv).unwrap()).unwrap(),
    ] {
        assert_eq!(parsed.tax_breakdowns, inv.tax_breakdowns);
    }
    assert!(matches!(
        parse_cii_xml(
            &cii.replace("<ram:InvoiceCurrencyCode>EUR</ram:InvoiceCurrencyCode>", ""),
            None
        ),
        Err(zugferd::error::ParseError::MissingElement(_))
    ));
}

#[test]
fn delivery_country_is_distinct_from_buyer_country() {
    let mut inv = invoice();
    inv.header.delivery_country_code = Some("AT".into());
    inv.buyer.address.country_code = "DE".into();
    for parsed in [
        parse_cii_xml(&serialize_to_xml(&inv, ZugferdProfile::En16931), None).unwrap(),
        parse_ubl_xml(&serialize_to_ubl(&inv).unwrap()).unwrap(),
    ] {
        assert_eq!(parsed.header.delivery_country_code.as_deref(), Some("AT"));
        assert_eq!(parsed.buyer.address.country_code, "DE");
    }
}

#[test]
fn outside_scope_tax_omits_rates_at_all_levels() {
    use zugferd::model::tax::TaxCategoryCode;
    let mut inv = invoice();
    inv.lines[0].product.vat_category_code = TaxCategoryCode::O;
    inv.lines[0].product.vat_rate_percent = dec!(0);
    inv.tax_breakdowns[0].category_code = TaxCategoryCode::O;
    inv.allowances = Some(vec![zugferd::model::allowance::Allowance {
        amount: dec!(10),
        is_percent: None,
        base_amount: None,
        reason: Some("Discount".into()),
        reason_code: None,
        tax_category_code: Some(TaxCategoryCode::O),
        tax_rate_percent: Some(dec!(0)),
    }]);
    assert!(!serialize_to_xml(&inv, ZugferdProfile::En16931).contains("RateApplicablePercent"));
    assert!(!serialize_to_ubl(&inv).unwrap().contains("<cbc:Percent>"));
}
