//! Regression coverage for the existing camelCase invoice endpoint payload.
use zugferd::{generate_einvoice, parse_cii_xml, EinvoiceGenerateRequest};

fn payload() -> serde_json::Value {
    serde_json::json!({
        "profile": "EN16931", "invoiceNumber": "TEST-1", "issueDate": "2026-10-01",
        "currency": "EUR", "invoiceTypeCode": "381", "prepaidInFull": true,
        "paymentMeansCode": "97", "paymentTermsText": "Already settled", "note": "Credit note",
        "precedingInvoice": {"invoiceNumber": "ORIGINAL-1", "issueDate": "2026-09-01"},
        "servicePeriod": {"start": "2026-09-01", "end": "2026-09-30"},
        "seller": {"name": "Test Seller", "street": "Test Street", "zip": "12345",
            "city": "Test City", "country": "DE", "taxRegistrationId": "TEST-TAX",
            "tradingName": "Test Trading", "legalRegistrationId": "TEST-LEGAL",
            "additionalLegalInfo": "Test legal information", "countrySubdivision": "Test State",
            "electronicAddress": "test@example.invalid", "contactName": "Test Contact",
            "contactEmail": "test@example.invalid", "iban": "TEST-IBAN"},
        "buyer": {"name": "Test Buyer", "street": "Test Street", "zip": "12345",
            "city": "Test City", "country": "DE"},
        "lines": [{"name": "Test fee", "quantity": "1", "unitCode": "C62",
            "unitPriceNet": "100", "vatPercent": "19", "vatCategory": "S"}]
    })
}

#[test]
fn existing_payload_keeps_paid_credit_note_and_party_metadata() {
    let request: EinvoiceGenerateRequest = serde_json::from_value(payload()).unwrap();
    let response = generate_einvoice(request).unwrap();
    for xml in [&response.cii_xml, &response.xrechnung_xml] {
        let document = roxmltree::Document::parse(xml).unwrap();
        for (tag, value) in [
            ("GrandTotalAmount", "119.00"),
            ("TotalPrepaidAmount", "119.00"),
            ("DuePayableAmount", "0.00"),
            ("TradingBusinessName", "Test Trading"),
            ("Description", "Test legal information"),
            ("IssuerAssignedID", "ORIGINAL-1"),
            ("PersonName", "Test Contact"),
            ("URIID", "test@example.invalid"),
            ("CountrySubDivisionName", "Test State"),
        ] {
            assert!(
                document
                    .descendants()
                    .any(|n| n.has_tag_name(tag) && n.text() == Some(value)),
                "missing {tag}: {value}"
            );
        }
        assert!(document.descendants().any(|n| n.has_tag_name("ID")
            && n.attribute("schemeID") == Some("FC")
            && n.text() == Some("TEST-TAX")));
        assert!(!xml.contains("TEST-IBAN"));
        assert!(xml.contains("20260930"));
        assert!(xml.contains("20260901"));
        assert!(xml.contains("<ram:TypeCode>381</ram:TypeCode>"));
        let parsed = parse_cii_xml(xml, None).unwrap();
        assert_eq!(
            parsed.prepaid_amount,
            Some(rust_decimal::Decimal::from(119))
        );
        assert_eq!(parsed.header.preceding_invoice.unwrap().id, "ORIGINAL-1");
    }
}

#[test]
fn absent_optional_wire_fields_keep_invoice_defaults() {
    let mut value = payload();
    for key in [
        "invoiceTypeCode",
        "prepaidInFull",
        "precedingInvoice",
        "servicePeriod",
        "paymentMeansCode",
        "note",
    ] {
        value.as_object_mut().unwrap().remove(key);
    }
    let response = generate_einvoice(serde_json::from_value(value).unwrap()).unwrap();
    assert!(response
        .cii_xml
        .contains("<ram:TypeCode>380</ram:TypeCode>"));
    assert!(response
        .cii_xml
        .contains("<ram:DuePayableAmount>119.00</ram:DuePayableAmount>"));
}

#[test]
fn caller_line_exemptions_preserved_without_invented_defaults() {
    let mut value = payload();
    value["lines"][0]["vatCategory"] = "E".into();
    value["lines"][0]["vatPercent"] = "0".into();
    assert!(matches!(
        generate_einvoice(serde_json::from_value(value.clone()).unwrap()),
        Err(zugferd::AdapterError::MissingTaxExemption(_))
    ));
    value["lines"][0]["vatExemptionReason"] = "Caller exemption".into();
    let response = generate_einvoice(serde_json::from_value(value.clone()).unwrap()).unwrap();
    assert!(response
        .cii_xml
        .contains("<ram:ExemptionReason>Caller exemption</ram:ExemptionReason>"));
    let mut other = value["lines"][0].clone();
    other["vatExemptionReason"] = "Different exemption".into();
    value["lines"].as_array_mut().unwrap().push(other);
    assert!(matches!(
        generate_einvoice(serde_json::from_value(value).unwrap()),
        Err(zugferd::AdapterError::ConflictingTaxExemption(_))
    ));
}

#[test]
fn intra_community_delivery_country_is_never_inferred() {
    let mut value = payload();
    value["lines"][0]["vatCategory"] = "K".into();
    value["lines"][0]["vatPercent"] = "0".into();
    value["lines"][0]["vatExemptionReason"] = "Caller exemption".into();
    assert!(matches!(
        generate_einvoice(serde_json::from_value(value).unwrap()),
        Err(zugferd::AdapterError::MissingDeliveryCountry)
    ));
}

#[test]
fn non_taxable_wire_seller_identifier_satisfies_required_identity() {
    let mut value = payload();
    value["lines"][0]["vatCategory"] = "O".into();
    value["lines"][0]["vatPercent"] = "0".into();
    value["lines"][0]["vatExemptionReason"] = "Caller non-taxable reason".into();
    assert!(generate_einvoice(serde_json::from_value(value.clone()).unwrap()).is_ok());
    value["seller"]
        .as_object_mut()
        .unwrap()
        .remove("legalRegistrationId");
    assert!(matches!(
        generate_einvoice(serde_json::from_value(value).unwrap()),
        Err(zugferd::AdapterError::MissingSellerIdentifier)
    ));
}
