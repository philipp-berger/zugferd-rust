use zugferd::{parse_cii_xml, ParseError};

#[test]
fn invalid_utf8_date_content_in_settlement_returns_error() {
    let golden = include_str!("golden/en16931/invoice.xml");
    for date in ["202é123", "20261231"] {
        let dts = format!("<udt:DateTimeString format=\"102\">{date}</udt:DateTimeString>");
        for field in [
            format!("<ram:BillingSpecifiedPeriod><ram:StartDateTime>{dts}</ram:StartDateTime></ram:BillingSpecifiedPeriod>"),
            format!("<ram:BillingSpecifiedPeriod><ram:EndDateTime>{dts}</ram:EndDateTime></ram:BillingSpecifiedPeriod>"),
            format!("<ram:SpecifiedTradePaymentTerms><ram:DueDateDateTime>{dts}</ram:DueDateDateTime><ram:ApplicableTradePaymentDiscountTerms/></ram:SpecifiedTradePaymentTerms>"),
            format!("<ram:SpecifiedTradePaymentTerms><ram:ApplicableTradePaymentDiscountTerms><ram:BasisDateTime>{dts}</ram:BasisDateTime></ram:ApplicableTradePaymentDiscountTerms></ram:SpecifiedTradePaymentTerms>"),
        ] {
            let xml = golden.replace("<ram:SpecifiedTradeSettlementHeaderMonetarySummation>", &format!("{field}<ram:SpecifiedTradeSettlementHeaderMonetarySummation>"));
            let result = parse_cii_xml(&xml, None);
            if date == "202é123" {
                assert!(matches!(result, Err(ParseError::MalformedDate(_))));
            } else {
                let invoice = result.unwrap();
                let xml = zugferd::serialize_to_xml(&invoice, zugferd::ZugferdProfile::Extended);
                let parsed = parse_cii_xml(&xml, None).unwrap();
                assert_eq!(parsed.payment_details, invoice.payment_details);
            }
        }
    }
}

#[test]
fn unrepresentable_document_percentages_return_errors() {
    let golden = include_str!("golden/ubl/invoice.xml");
    for charge in [false, true] {
        for amount in ["1", "100"] {
            let adjustment = format!("<cac:AllowanceCharge><cbc:ChargeIndicator>{charge}</cbc:ChargeIndicator><cbc:MultiplierFactorNumeric>1</cbc:MultiplierFactorNumeric><cbc:Amount currencyID=\"EUR\">{amount}</cbc:Amount><cbc:BaseAmount currencyID=\"EUR\">0.0000000000000000000000000001</cbc:BaseAmount></cac:AllowanceCharge>");
            let xml = golden.replacen("<cac:TaxTotal>", &format!("{adjustment}<cac:TaxTotal>"), 1);
            assert_ne!(xml, golden);
            let invoice = zugferd::parse_ubl_xml(&xml).unwrap();
            let expected = if charge { "charge" } else { "allowance" };
            assert_eq!(
                zugferd::serialize_to_ubl(&invoice),
                Err(zugferd::SerializeError::UnrepresentablePercentage(expected))
            );
            assert_eq!(
                zugferd::serializer::ubl_sections::doc_allowance_charge_xml(
                    invoice.allowances.as_deref().unwrap_or(&[]),
                    invoice.charges.as_deref().unwrap_or(&[]),
                    "EUR"
                ),
                Err(zugferd::SerializeError::UnrepresentablePercentage(expected))
            );
        }
    }
}

#[test]
fn representable_document_percentages_are_not_omitted_or_clamped() {
    let golden = include_str!("golden/ubl/invoice.xml");
    for charge in [false, true] {
        let adjustment = format!("<cac:AllowanceCharge><cbc:ChargeIndicator>{charge}</cbc:ChargeIndicator><cbc:MultiplierFactorNumeric>5</cbc:MultiplierFactorNumeric><cbc:Amount currencyID=\"EUR\">10</cbc:Amount><cbc:BaseAmount currencyID=\"EUR\">200</cbc:BaseAmount></cac:AllowanceCharge>");
        let xml = golden.replacen("<cac:TaxTotal>", &format!("{adjustment}<cac:TaxTotal>"), 1);
        let invoice = zugferd::parse_ubl_xml(&xml).unwrap();
        let serialized = zugferd::serialize_to_ubl(&invoice).unwrap();
        assert!(
            serialized.contains("<cbc:MultiplierFactorNumeric>5.00</cbc:MultiplierFactorNumeric>")
        );
        let parsed = zugferd::parse_ubl_xml(&serialized).unwrap();
        assert_eq!(parsed.allowances, invoice.allowances);
        assert_eq!(parsed.charges, invoice.charges);
    }
}
