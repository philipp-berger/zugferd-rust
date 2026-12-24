use rust_decimal_macros::dec;
use zugferd::model::document::{EmbeddedDocument, ObjectReference, SupportingDocument};
use zugferd::model::payment::CashDiscount;
use zugferd::{parse_cii_xml, parse_ubl_xml, serialize_to_ubl, serialize_to_xml, ZugferdProfile};

fn invoice() -> zugferd::Invoice {
    parse_cii_xml(include_str!("golden/en16931/invoice.xml"), None).unwrap()
}

// Put the foreign attribute first to expose local-name-only lookup collisions.
fn attributes(xml: &str, name: &str, value: &str, collision: bool) -> String {
    let original = format!("{name}=\"{value}\"");
    assert!(xml.contains(&original));
    xml.replace(
        &original,
        &format!(
            "xmlns:foreign=\"urn:test:foreign\" foreign:{name}=\"{value}\" {}",
            if collision { original.as_str() } else { "" }
        ),
    )
}

#[test]
fn namespace_attributes_attachment_mime_and_filename() {
    let mut inv = invoice();
    inv.supporting_documents.push(SupportingDocument {
        id: "attachment".into(),
        description: None,
        uri: None,
        attachment: Some(EmbeddedDocument {
            base64_data: "SGVsbG8=".into(),
            mime_code: "text/plain".into(),
            filename: "evidence.txt".into(),
        }),
    });
    for (xml, ubl) in [
        (serialize_to_xml(&inv, ZugferdProfile::En16931), false),
        (serialize_to_ubl(&inv).unwrap(), true),
    ] {
        for (name, value) in [("mimeCode", "text/plain"), ("filename", "evidence.txt")] {
            for collision in [false, true] {
                let modified = attributes(&xml, name, value, collision);
                // A different foreign value ensures the legitimate value wins.
                let modified = modified.replace(
                    &format!("foreign:{name}=\"{value}\""),
                    &format!("foreign:{name}=\"wrong\""),
                );
                let result = if ubl {
                    parse_ubl_xml(&modified)
                } else {
                    parse_cii_xml(&modified, None)
                };
                if collision {
                    assert_eq!(
                        result.unwrap().supporting_documents,
                        inv.supporting_documents
                    );
                } else {
                    assert!(matches!(
                        result,
                        Err(zugferd::error::ParseError::MissingField(_))
                    ));
                }
            }
        }
    }
}

#[test]
fn namespace_attributes_ubl_legal_object_and_sepa_schemes() {
    let mut inv = invoice();
    inv.seller.legal_registration_id = Some("HRB 123".into());
    inv.seller.legal_registration_scheme = Some("0002".into());
    inv.object_reference = Some(ObjectReference {
        id: "meter".into(),
        scheme: Some("AAB".into()),
    });
    inv.lines[0].object_reference = Some(ObjectReference {
        id: "line-meter".into(),
        scheme: Some("AAB".into()),
    });
    inv.payment_details.creditor_reference = Some("DE98ZZZ09999999999".into());
    let xml = serialize_to_ubl(&inv).unwrap();
    for collision in [false, true] {
        for scheme in ["0002", "AAB", "SEPA"] {
            let modified = attributes(&xml, "schemeID", scheme, collision);
            // Foreign SEPA alone must not identify a creditor reference.
            let modified = if collision {
                modified.replace(
                    &format!("foreign:schemeID=\"{scheme}\""),
                    "foreign:schemeID=\"wrong\"",
                )
            } else {
                modified
            };
            let parsed = parse_ubl_xml(&modified).unwrap();
            let expected = collision.then_some(scheme);
            match scheme {
                "0002" => assert_eq!(parsed.seller.legal_registration_scheme.as_deref(), expected),
                "AAB" => {
                    assert_eq!(parsed.object_reference.unwrap().scheme.as_deref(), expected);
                    assert_eq!(
                        parsed.lines[0]
                            .object_reference
                            .as_ref()
                            .unwrap()
                            .scheme
                            .as_deref(),
                        expected
                    );
                }
                "SEPA" => assert_eq!(
                    parsed.payment_details.creditor_reference,
                    collision.then(|| inv.payment_details.creditor_reference.clone().unwrap())
                ),
                _ => unreachable!(),
            }
        }
    }
}

#[test]
fn namespace_attributes_cii_discount_period_unit() {
    let mut inv = invoice();
    inv.payment_details.cash_discounts.push(CashDiscount {
        due_date: None,
        basis_date: None,
        basis_period: Some(dec!(14)),
        basis_period_unit: Some("DAY".into()),
        basis_amount: None,
        percent: Some(dec!(2)),
        amount: None,
    });
    let xml = serialize_to_xml(&inv, ZugferdProfile::Extended);
    for collision in [false, true] {
        let modified = attributes(&xml, "unitCode", "DAY", collision)
            .replace("foreign:unitCode=\"DAY\"", "foreign:unitCode=\"wrong\"");
        let parsed = parse_cii_xml(&modified, None).unwrap();
        assert_eq!(
            parsed.payment_details.cash_discounts[0]
                .basis_period_unit
                .as_deref(),
            collision.then_some("DAY")
        );
    }
}
