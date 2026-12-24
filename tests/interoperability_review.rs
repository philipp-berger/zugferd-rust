use zugferd::{parse_cii_xml, parse_ubl_xml, serialize_to_ubl, serialize_to_xml, ZugferdProfile};

const CII: &str = include_str!("golden/en16931/invoice.xml");
const UBL: &str = include_str!("golden/ubl/invoice.xml");

#[test]
fn tiny_positive_price_bases_return_errors_without_panicking() {
    let tiny = "0.0000000000000000000000000001";
    let cii = CII.replace(
        "</ram:ChargeAmount>",
        &format!("</ram:ChargeAmount><ram:BasisQuantity>{tiny}</ram:BasisQuantity>"),
    );
    let ubl = UBL.replace(
        "</cbc:PriceAmount>",
        &format!("</cbc:PriceAmount><cbc:BaseQuantity>{tiny}</cbc:BaseQuantity>"),
    );
    for result in [parse_cii_xml(&cii, None), parse_ubl_xml(&ubl)] {
        assert!(
            matches!(result, Err(zugferd::error::ParseError::InvalidDecimal(message)) if message.contains("not representable"))
        );
    }
}

#[test]
fn line_charge_xml_booleans_preserve_totals_and_round_trip() {
    let baseline = parse_ubl_xml(UBL).unwrap();
    let base_line = &baseline.lines[0];
    let base_net = base_line.unit_price * base_line.quantity;
    let amount = rust_decimal::Decimal::from(10);
    for (lexical, is_charge) in [
        ("true", true),
        ("1", true),
        ("false", false),
        ("0", false),
        (" 1 ", true),
    ] {
        let xml = UBL.replacen("<cac:Item>", &format!("<cac:AllowanceCharge><cbc:ChargeIndicator>{lexical}</cbc:ChargeIndicator><cbc:Amount currencyID=\"EUR\">10</cbc:Amount></cac:AllowanceCharge><cac:Item>"), 1);
        let parsed = parse_ubl_xml(&xml).unwrap();
        assert_eq!(parsed.lines[0].charges.is_some(), is_charge);
        assert_eq!(parsed.lines[0].allowances.is_some(), !is_charge);
        let serialized = serialize_to_ubl(&parsed).unwrap();
        let doc = roxmltree::Document::parse(&serialized).unwrap();
        let line = doc
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "InvoiceLine")
            .unwrap();
        let total = line
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "LineExtensionAmount")
            .unwrap()
            .text()
            .unwrap();
        let expected = if is_charge {
            base_net + amount
        } else {
            base_net - amount
        };
        assert_eq!(total.parse::<rust_decimal::Decimal>().unwrap(), expected);
        let round_trip = parse_ubl_xml(&serialized).unwrap();
        assert_eq!(round_trip.lines[0].charges, parsed.lines[0].charges);
        assert_eq!(round_trip.lines[0].allowances, parsed.lines[0].allowances);
    }
    for value in ["TRUE", "2", "yes", ""] {
        let xml = UBL.replacen("<cac:Item>", &format!("<cac:AllowanceCharge><cbc:ChargeIndicator>{value}</cbc:ChargeIndicator><cbc:Amount currencyID=\"EUR\">10</cbc:Amount></cac:AllowanceCharge><cac:Item>"), 1);
        assert!(parse_ubl_xml(&xml).is_err(), "invalid boolean {value:?}");
    }
}

#[test]
fn payment_metadata_respects_each_cii_profile_schema() {
    for profile in [
        ZugferdProfile::Minimum,
        ZugferdProfile::BasicWl,
        ZugferdProfile::Basic,
        ZugferdProfile::En16931,
        ZugferdProfile::Extended,
        ZugferdProfile::Xrechnung,
    ] {
        for field in ["creditor", "reference", "period", "all"] {
            let mut invoice = parse_cii_xml(CII, None).unwrap();
            if field == "creditor" || field == "all" {
                invoice.payment_details.creditor_reference = Some("CREDITOR".into());
            }
            if field == "reference" || field == "all" {
                invoice.payment_means.as_mut().unwrap().payment_reference =
                    Some("REFERENCE".into());
            }
            if field == "period" || field == "all" {
                invoice.payment_details.billing_period =
                    Some(zugferd::model::payment::BillingPeriod {
                        start: Some(invoice.header.issue_date),
                        end: Some(invoice.header.issue_date),
                    });
            }
            let xml = serialize_to_xml(&invoice, profile);
            #[cfg(feature = "validation")]
            {
                let result =
                    zugferd::validator::validate_cii_xsd(xml.as_bytes(), &Some(profile)).unwrap();
                assert!(result.valid, "{profile:?}, {field}: {:?}", result.issues);
            }
            for (element, present) in [
                ("CreditorReferenceID", field == "creditor" || field == "all"),
                ("PaymentReference", field == "reference" || field == "all"),
                (
                    "BillingSpecifiedPeriod",
                    field == "period" || field == "all",
                ),
            ] {
                assert_eq!(
                    xml.contains(&format!("<ram:{element}>")),
                    present && profile != ZugferdProfile::Minimum,
                    "{profile:?}, {field}, {element}"
                );
            }
        }
    }
}

#[test]
fn cii_line_reference_searches_siblings_and_rejects_duplicates() {
    let extended = include_str!("golden/extended/invoice.xml");
    let other = "<ram:AdditionalReferencedDocument><ram:IssuerAssignedID>OTHER</ram:IssuerAssignedID><ram:TypeCode>916</ram:TypeCode></ram:AdditionalReferencedDocument>";
    let object = "<ram:AdditionalReferencedDocument><ram:IssuerAssignedID>OBJECT</ram:IssuerAssignedID><ram:TypeCode>130</ram:TypeCode></ram:AdditionalReferencedDocument>";
    let xml = extended.replacen(
        "</ram:SpecifiedLineTradeSettlement>",
        &format!("{other}{object}</ram:SpecifiedLineTradeSettlement>"),
        1,
    );
    #[cfg(feature = "validation")]
    {
        let validation =
            zugferd::validator::validate_cii_xsd(xml.as_bytes(), &Some(ZugferdProfile::Extended))
                .unwrap();
        assert!(validation.valid, "{:?}", validation.issues);
    }
    let invoice = parse_cii_xml(&xml, None).unwrap();
    let reference = invoice.lines[0]
        .object_reference
        .as_ref()
        .expect("BT-128 behind unrelated document");
    assert_eq!(reference.id, "OBJECT");
    let round_trip =
        parse_cii_xml(&serialize_to_xml(&invoice, ZugferdProfile::Extended), None).unwrap();
    assert_eq!(
        round_trip.lines[0].object_reference,
        invoice.lines[0].object_reference
    );
    let duplicate = xml.replacen(object, &format!("{object}{object}"), 1);
    assert!(matches!(
        parse_cii_xml(&duplicate, None),
        Err(zugferd::error::ParseError::DuplicateField(
            "BT-128 line object reference"
        ))
    ));
}
