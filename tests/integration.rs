//! Integration tests: golden round-trips, profile URNs, adapter, XRechnung.

use zugferd::{
    parse_cii_xml, serialize_cii_xrechnung, serialize_to_xml, EinvoiceGenerateRequest,
    EinvoiceLine, EinvoiceSellerBuyer, ZugferdProfile,
};

// ── Normalize helper ──────────────────────────────────────────────────────────

/// Strip inter-element whitespace (whitespace-only text nodes) so that
/// two logically identical XML documents compare equal regardless of
/// pretty-printing / indentation.
fn normalize_xml(xml: &str) -> String {
    // Collapse all sequences of whitespace between > and < into a single space,
    // then trim leading/trailing whitespace overall.
    let mut out = String::with_capacity(xml.len());
    let bytes = xml.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'>' {
            out.push('>');
            i += 1;
            // Skip pure-whitespace inter-tag text
            let start = i;
            while i < bytes.len()
                && (bytes[i] == b' ' || bytes[i] == b'\t' || bytes[i] == b'\n' || bytes[i] == b'\r')
            {
                i += 1;
            }
            // If we consumed whitespace AND the next char is '<', discard it.
            // If there was mixed content (non-whitespace follows), put it back.
            if i > start && i < bytes.len() && bytes[i] != b'<' {
                // mixed content — restore whitespace as single space
                out.push(' ');
            }
            // otherwise discard the pure whitespace
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out.trim().to_string()
}

// ── Seed invoice builder ──────────────────────────────────────────────────────

fn seed_seller() -> EinvoiceSellerBuyer {
    EinvoiceSellerBuyer {
        tax_registration_id: None,
        country_subdivision: None,
        trading_name: None,
        legal_registration_id: None,
        additional_legal_info: None,
        electronic_address: None,
        contact_name: None,
        contact_email: None,
        name: "Muster Software GmbH".to_string(),
        vat_id: Some("DE111111125".to_string()),
        street: "Musterstrasse 1".to_string(),
        zip: "10117".to_string(),
        city: "Berlin".to_string(),
        country: "DE".to_string(),
        iban: Some("DE02120300000000202051".to_string()),
        bic: Some("BYLADEM1001".to_string()),
    }
}

fn seed_buyer() -> EinvoiceSellerBuyer {
    EinvoiceSellerBuyer {
        tax_registration_id: None,
        country_subdivision: None,
        trading_name: None,
        legal_registration_id: None,
        additional_legal_info: None,
        electronic_address: None,
        contact_name: None,
        contact_email: None,
        name: "Hotel Beispiel GmbH".to_string(),
        vat_id: Some("DE123456789".to_string()),
        street: "Hotelstrasse 15".to_string(),
        zip: "80333".to_string(),
        city: "Muenchen".to_string(),
        country: "DE".to_string(),
        iban: None,
        bic: None,
    }
}

fn ae_line() -> EinvoiceLine {
    EinvoiceLine {
        vat_exemption_reason: None,
        name: "Service Fees".to_string(),
        quantity: "1".to_string(),
        unit_code: "C62".to_string(),
        unit_price_net: "1100.00".to_string(),
        vat_percent: "0".to_string(),
        vat_category: "AE".to_string(),
    }
}

fn base_req(profile: &str) -> EinvoiceGenerateRequest {
    EinvoiceGenerateRequest {
        invoice_type_code: None,
        service_period: None,
        payment_means_code: None,
        prepaid_in_full: false,
        note: None,
        preceding_invoice: None,
        profile: profile.to_string(),
        invoice_number: "RE-2026-000123".to_string(),
        issue_date: "2026-06-08".to_string(),
        currency: "EUR".to_string(),
        seller: seed_seller(),
        buyer: seed_buyer(),
        lines: vec![ae_line()],
        payment_terms_text: None,
        delivery_date: None,
    }
}

// ── Profile URN tests ─────────────────────────────────────────────────────────

#[test]
fn profile_minimum_emits_correct_urn() {
    let invoice = minimal_invoice();
    let xml = serialize_to_xml(&invoice, ZugferdProfile::Minimum);
    assert!(
        xml.contains("urn:factur-x.eu:1p0:minimum"),
        "minimum URN missing"
    );
}

#[test]
fn profile_basicwl_emits_correct_urn() {
    let invoice = minimal_invoice();
    let xml = serialize_to_xml(&invoice, ZugferdProfile::BasicWl);
    assert!(
        xml.contains("urn:factur-x.eu:1p0:basicwl"),
        "basicwl URN missing"
    );
}

#[test]
fn profile_basic_emits_correct_urn() {
    let invoice = minimal_invoice_with_lines();
    let xml = serialize_to_xml(&invoice, ZugferdProfile::Basic);
    assert!(
        xml.contains("urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:basic"),
        "basic URN missing"
    );
}

#[test]
fn profile_en16931_emits_correct_urn() {
    let invoice = minimal_invoice_with_lines();
    let xml = serialize_to_xml(&invoice, ZugferdProfile::En16931);
    assert!(
        xml.contains("urn:cen.eu:en16931:2017</ram:ID>"),
        "EN16931 URN missing"
    );
}

#[test]
fn profile_extended_emits_correct_urn() {
    let invoice = minimal_invoice_with_lines();
    let xml = serialize_to_xml(&invoice, ZugferdProfile::Extended);
    assert!(
        xml.contains("urn:cen.eu:en16931:2017#conformant#urn:factur-x.eu:1p0:extended"),
        "extended URN missing"
    );
}

#[test]
fn profile_xrechnung_emits_correct_urn() {
    let invoice = minimal_invoice_with_lines();
    let xml = serialize_cii_xrechnung(&invoice);
    assert!(
        xml.contains("urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0"),
        "xrechnung URN missing"
    );
}

// ── Round-trip tests ──────────────────────────────────────────────────────────

#[test]
fn round_trip_en16931_golden() {
    let golden = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/en16931/invoice.xml"
    ))
    .unwrap();
    let invoice = parse_cii_xml(&golden, None).expect("parse en16931 golden");
    let reserialized = serialize_to_xml(&invoice, ZugferdProfile::En16931);
    assert_eq!(
        normalize_xml(&golden),
        normalize_xml(&reserialized),
        "EN16931 round-trip mismatch"
    );
}

#[test]
fn round_trip_basic_golden() {
    let golden = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/basic/invoice.xml"
    ))
    .unwrap();
    let invoice = parse_cii_xml(&golden, None).expect("parse basic golden");
    let reserialized = serialize_to_xml(&invoice, ZugferdProfile::Basic);
    assert_eq!(
        normalize_xml(&golden),
        normalize_xml(&reserialized),
        "Basic round-trip mismatch"
    );
}

#[test]
fn round_trip_extended_golden() {
    let golden = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/extended/invoice.xml"
    ))
    .unwrap();
    let invoice = parse_cii_xml(&golden, None).expect("parse extended golden");
    let reserialized = serialize_to_xml(&invoice, ZugferdProfile::Extended);
    assert_eq!(
        normalize_xml(&golden),
        normalize_xml(&reserialized),
        "Extended round-trip mismatch"
    );
}

/// MINIMUM/BASICWL goldens have no line items; compare stripping MonetarySummation block.
#[test]
fn round_trip_minimum_modulo_summation() {
    let golden = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/minimum/invoice.xml"
    ))
    .unwrap();
    let invoice = parse_cii_xml(&golden, None).expect("parse minimum golden");
    let reserialized = serialize_to_xml(&invoice, ZugferdProfile::Minimum);
    let norm_golden = strip_monetary_summation(&normalize_xml(&golden));
    let norm_new = strip_monetary_summation(&normalize_xml(&reserialized));
    assert_eq!(
        norm_golden, norm_new,
        "Minimum round-trip mismatch (modulo summation)"
    );
}

#[test]
fn round_trip_basicwl_modulo_summation() {
    let golden = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/basicwl/invoice.xml"
    ))
    .unwrap();
    let invoice = parse_cii_xml(&golden, None).expect("parse basicwl golden");
    let reserialized = serialize_to_xml(&invoice, ZugferdProfile::BasicWl);
    let norm_golden = strip_monetary_summation(&normalize_xml(&golden));
    let norm_new = strip_monetary_summation(&normalize_xml(&reserialized));
    assert_eq!(
        norm_golden, norm_new,
        "BasicWL round-trip mismatch (modulo summation)"
    );
}

fn strip_monetary_summation(xml: &str) -> String {
    // Remove the SpecifiedTradeSettlementHeaderMonetarySummation block entirely.
    let start_tag = "<ram:SpecifiedTradeSettlementHeaderMonetarySummation>";
    let end_tag = "</ram:SpecifiedTradeSettlementHeaderMonetarySummation>";
    if let (Some(s), Some(e)) = (xml.find(start_tag), xml.find(end_tag)) {
        format!("{}{}", &xml[..s], &xml[e + end_tag.len()..])
    } else {
        xml.to_string()
    }
}

// ── Adapter tests ─────────────────────────────────────────────────────────────

#[test]
fn adapter_ae_zero_vat_grand_total_equals_net() {
    let resp = generate_einvoice(base_req("EN16931")).unwrap();
    assert!(
        resp.cii_xml.contains("CategoryCode>AE"),
        "AE category missing"
    );
    assert!(
        resp.cii_xml
            .contains("<ram:CalculatedAmount>0.00</ram:CalculatedAmount>"),
        "calculated=0 missing"
    );
    assert!(
        resp.cii_xml
            .contains("<ram:GrandTotalAmount>1100.00</ram:GrandTotalAmount>"),
        "GrandTotal!=Net"
    );
    assert!(
        resp.cii_xml.contains("Reverse Charge"),
        "exemption reason missing"
    );
}

#[test]
fn adapter_s_19pct_vat_209() {
    let req = EinvoiceGenerateRequest {
        invoice_type_code: None,
        service_period: None,
        payment_means_code: None,
        prepaid_in_full: false,
        note: None,
        preceding_invoice: None,
        profile: "EN16931".to_string(),
        invoice_number: "RE-TEST-001".to_string(),
        issue_date: "2026-06-08".to_string(),
        currency: "EUR".to_string(),
        seller: seed_seller(),
        buyer: seed_buyer(),
        lines: vec![EinvoiceLine {
            vat_exemption_reason: None,
            name: "Standard Service".to_string(),
            quantity: "1".to_string(),
            unit_code: "C62".to_string(),
            unit_price_net: "1100.00".to_string(),
            vat_percent: "19".to_string(),
            vat_category: "S".to_string(),
        }],
        payment_terms_text: None,
        delivery_date: None,
    };
    let resp = generate_einvoice(req).unwrap();
    assert!(
        resp.cii_xml
            .contains("<ram:CalculatedAmount>209.00</ram:CalculatedAmount>"),
        "VAT 209 expected"
    );
    assert!(
        resp.cii_xml
            .contains("<ram:GrandTotalAmount>1309.00</ram:GrandTotalAmount>"),
        "grand 1309 expected"
    );
}

#[test]
fn adapter_payment_terms_emitted() {
    let mut req = base_req("EN16931");
    req.payment_terms_text = Some("Zahlbar innerhalb 30 Tage".to_string());
    let resp = generate_einvoice(req).unwrap();
    assert!(
        resp.cii_xml.contains("Zahlbar innerhalb 30 Tage"),
        "payment terms text not in XML"
    );
}

#[test]
fn adapter_profile_xrechnung_cii_uses_xrechnung_urn() {
    let resp = generate_einvoice(base_req("XRechnung")).unwrap();
    assert!(
        resp.cii_xml.contains("xrechnung"),
        "cii_xml with profile=XRechnung should have xrechnung URN, got: {}",
        &resp.cii_xml[..200.min(resp.cii_xml.len())]
    );
}

#[test]
fn adapter_unknown_profile_defaults_en16931() {
    let resp = generate_einvoice(base_req("BOGUS")).unwrap();
    assert!(
        resp.cii_xml.contains("urn:cen.eu:en16931:2017"),
        "unknown profile should yield EN16931 URN"
    );
}

#[test]
fn adapter_xrechnung_xml_always_xrechnung_even_when_en16931_requested() {
    let resp = generate_einvoice(base_req("EN16931")).unwrap();
    assert!(
        resp.xrechnung_xml.contains("xrechnung"),
        "xrechnung_xml must always contain xrechnung URN"
    );
}

#[test]
fn adapter_xrechnung_buyer_reference_fallback() {
    let resp = generate_einvoice(base_req("XRechnung")).unwrap();
    assert!(
        resp.xrechnung_xml.contains("Leitweg-Id nicht angegeben"),
        "BuyerReference fallback missing"
    );
}

#[test]
fn adapter_seller_iban_payment_means_30() {
    let resp = generate_einvoice(base_req("EN16931")).unwrap();
    assert!(
        resp.cii_xml.contains("<ram:TypeCode>30</ram:TypeCode>"),
        "typeCode 30 missing"
    );
    assert!(
        resp.cii_xml.contains("DE02120300000000202051"),
        "IBAN missing"
    );
    assert!(resp.cii_xml.contains("BYLADEM1001"), "BIC missing");
}

// ── PDF embed adapter test ────────────────────────────────────────────────────

#[test]
fn embed_cii_xml_into_pdf_round_trip() {
    use zugferd::{embed_cii_xml_into_pdf, extract_xml};

    // Build a minimal lopdf PDF
    let mut doc = lopdf::Document::with_version("1.4");
    let pages_id = doc.new_object_id();
    let page_tree = lopdf::Object::Dictionary(lopdf::Dictionary::from_iter(vec![
        ("Type", lopdf::Object::Name(b"Pages".to_vec())),
        ("Kids", lopdf::Object::Array(vec![])),
        ("Count", lopdf::Object::Integer(0)),
    ]));
    doc.objects.insert(pages_id, page_tree);
    let catalog = lopdf::Object::Dictionary(lopdf::Dictionary::from_iter(vec![
        ("Type", lopdf::Object::Name(b"Catalog".to_vec())),
        ("Pages", lopdf::Object::Reference(pages_id)),
    ]));
    let catalog_id = doc.add_object(catalog);
    doc.trailer
        .set("Root", lopdf::Object::Reference(catalog_id));
    let mut pdf_bytes: Vec<u8> = Vec::new();
    doc.save_to(&mut pdf_bytes).unwrap();

    let xml = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/en16931/invoice.xml"
    ))
    .unwrap();

    let resp = embed_cii_xml_into_pdf(&pdf_bytes, &xml, None).expect("embed failed");
    assert!(
        resp.zugferd_pdf.len() > pdf_bytes.len(),
        "embedded PDF should be larger"
    );

    // Verify defaults: filename factur-x.xml in the embedded XML
    let extracted = extract_xml(&resp.zugferd_pdf).expect("extract failed");
    assert_eq!(
        extracted.trim(),
        xml.trim(),
        "extracted XML must match original"
    );
}

#[test]
fn embed_cii_xml_default_filename_in_xmp() {
    use zugferd::embed_cii_xml_into_pdf;

    let mut doc = lopdf::Document::with_version("1.4");
    let pages_id = doc.new_object_id();
    doc.objects.insert(
        pages_id,
        lopdf::Object::Dictionary(lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"Pages".to_vec())),
            ("Kids", lopdf::Object::Array(vec![])),
            ("Count", lopdf::Object::Integer(0)),
        ])),
    );
    let catalog_id = doc.add_object(lopdf::Object::Dictionary(lopdf::Dictionary::from_iter(
        vec![
            ("Type", lopdf::Object::Name(b"Catalog".to_vec())),
            ("Pages", lopdf::Object::Reference(pages_id)),
        ],
    )));
    doc.trailer
        .set("Root", lopdf::Object::Reference(catalog_id));
    let mut pdf_bytes: Vec<u8> = Vec::new();
    doc.save_to(&mut pdf_bytes).unwrap();

    let resp = embed_cii_xml_into_pdf(&pdf_bytes, "<Invoice/>", None).unwrap();

    // The XMP metadata should reference the default filename
    let xmp_text = String::from_utf8_lossy(&resp.zugferd_pdf);
    assert!(
        xmp_text.contains("factur-x.xml"),
        "default filename 'factur-x.xml' not found in embedded PDF"
    );
    assert!(
        xmp_text.contains("zugferd-rust"),
        "default producer 'zugferd-rust' not found"
    );
}

// ── Skeleton / e2e ────────────────────────────────────────────────────────────

#[test]
fn skeleton_minimal_invoice_valid_root_and_ns() {
    let resp = generate_einvoice(base_req("EN16931")).unwrap();
    assert!(
        resp.cii_xml
            .starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"),
        "missing XML declaration"
    );
    assert!(
        resp.cii_xml.contains("CrossIndustryInvoice"),
        "missing CII root element"
    );
    assert!(resp.cii_xml.contains("xmlns:rsm="), "missing rsm namespace");
    assert!(resp.cii_xml.contains("xmlns:ram="), "missing ram namespace");
}

#[test]
fn xml_escaping_in_invoice_fields() {
    let mut inv = minimal_invoice_with_lines();
    inv.header.note = Some("Test <note> & more \"quoted\"".to_string());
    let xml = serialize_to_xml(&inv, ZugferdProfile::En16931);
    // Must not contain raw < or & in content (only in tags/attributes)
    // Check that the note content is escaped
    assert!(
        xml.contains("&lt;note&gt;") || xml.contains("&amp;"),
        "XML escaping broken"
    );
    assert!(!xml.contains("<note>"), "raw < in content not escaped");
}

// ── Helper invoice builders ───────────────────────────────────────────────────

fn minimal_invoice() -> zugferd::Invoice {
    use chrono::TimeZone;
    use rust_decimal_macros::dec;
    use zugferd::model::invoice::{Invoice, InvoiceHeader, InvoiceType};
    use zugferd::model::party::{PostalAddress, TradeParty};
    use zugferd::model::tax::{TaxBreakdown, TaxCategoryCode};

    Invoice {
        prepaid_amount: None,
        supporting_documents: Vec::new(),
        object_reference: None,
        payment_details: Default::default(),
        header: InvoiceHeader {
            preceding_invoice: None,
            delivery_country_code: None,
            id: "RE-2026-000123".to_string(),
            type_code: InvoiceType::Invoice,
            issue_date: chrono::Utc.with_ymd_and_hms(2026, 6, 8, 0, 0, 0).unwrap(),
            due_date: None,
            delivery_date: None,
            currency: "EUR".to_string(),
            tax_currency: None,
            buyer_reference: None,
            purchase_order_ref: None,
            note: None,
        },
        seller: TradeParty {
            tax_registration_id: None,
            trading_name: None,
            description: None,
            name: "Muster Software GmbH".to_string(),
            address: PostalAddress {
                street: "Musterstrasse 1".to_string(),
                additional_street: None,
                third_line: None,
                city: "Berlin".to_string(),
                zip: "10117".to_string(),
                country_code: "DE".to_string(),
                country_subdivision: None,
            },
            vat_id: Some("DE111111125".to_string()),
            legal_registration_id: None,
            legal_registration_scheme: None,
            contact: None,
            electronic_address: None,
            bank_details: None,
        },
        buyer: TradeParty {
            tax_registration_id: None,
            trading_name: None,
            description: None,
            name: "Hotel Beispiel GmbH".to_string(),
            address: PostalAddress {
                street: "Hotelstrasse 15".to_string(),
                additional_street: None,
                third_line: None,
                city: "Muenchen".to_string(),
                zip: "80333".to_string(),
                country_code: "DE".to_string(),
                country_subdivision: None,
            },
            vat_id: Some("DE123456789".to_string()),
            legal_registration_id: None,
            legal_registration_scheme: None,
            contact: None,
            electronic_address: None,
            bank_details: None,
        },
        lines: vec![],
        tax_breakdowns: vec![TaxBreakdown {
            category_code: TaxCategoryCode::AE,
            rate_percent: dec!(0),
            basis_amount: dec!(1100.00),
            calculated_amount: dec!(0.00),
            exemption_reason: Some("Reverse Charge".to_string()),
            exemption_reason_code: None,
        }],
        allowances: None,
        charges: None,
        payment_means: None,
        payment_terms: None,
    }
}

fn minimal_invoice_with_lines() -> zugferd::Invoice {
    use chrono::TimeZone;
    use rust_decimal_macros::dec;
    use zugferd::model::invoice::{Invoice, InvoiceHeader, InvoiceType};
    use zugferd::model::item::{Item, Product};
    use zugferd::model::party::{PostalAddress, TradeParty};
    use zugferd::model::tax::{TaxBreakdown, TaxCategoryCode};

    Invoice {
        prepaid_amount: None,
        supporting_documents: Vec::new(),
        object_reference: None,
        payment_details: Default::default(),
        header: InvoiceHeader {
            preceding_invoice: None,
            delivery_country_code: None,
            id: "RE-2026-000123".to_string(),
            type_code: InvoiceType::Invoice,
            issue_date: chrono::Utc.with_ymd_and_hms(2026, 6, 8, 0, 0, 0).unwrap(),
            due_date: None,
            delivery_date: None,
            currency: "EUR".to_string(),
            tax_currency: None,
            buyer_reference: None,
            purchase_order_ref: None,
            note: None,
        },
        seller: TradeParty {
            tax_registration_id: None,
            trading_name: None,
            description: None,
            name: "Muster Software GmbH".to_string(),
            address: PostalAddress {
                street: "Musterstrasse 1".to_string(),
                additional_street: None,
                third_line: None,
                city: "Berlin".to_string(),
                zip: "10117".to_string(),
                country_code: "DE".to_string(),
                country_subdivision: None,
            },
            vat_id: Some("DE111111125".to_string()),
            legal_registration_id: None,
            legal_registration_scheme: None,
            contact: None,
            electronic_address: None,
            bank_details: None,
        },
        buyer: TradeParty {
            tax_registration_id: None,
            trading_name: None,
            description: None,
            name: "Hotel Beispiel GmbH".to_string(),
            address: PostalAddress {
                street: "Hotelstrasse 15".to_string(),
                additional_street: None,
                third_line: None,
                city: "Muenchen".to_string(),
                zip: "80333".to_string(),
                country_code: "DE".to_string(),
                country_subdivision: None,
            },
            vat_id: Some("DE123456789".to_string()),
            legal_registration_id: None,
            legal_registration_scheme: None,
            contact: None,
            electronic_address: None,
            bank_details: None,
        },
        lines: vec![Item {
            object_reference: None,
            id: "1".to_string(),
            product: Product {
                name: "Service Fees".to_string(),
                description: None,
                seller_assigned_id: None,
                buyer_assigned_id: None,
                unit_code: "C62".to_string(),
                vat_category_code: TaxCategoryCode::AE,
                vat_rate_percent: dec!(0),
            },
            quantity: dec!(1),
            unit_price: dec!(1100.00),
            allowances: None,
            charges: None,
            note: None,
            sub_items: None,
        }],
        tax_breakdowns: vec![TaxBreakdown {
            category_code: TaxCategoryCode::AE,
            rate_percent: dec!(0),
            basis_amount: dec!(1100.00),
            calculated_amount: dec!(0.00),
            exemption_reason: Some("Reverse Charge".to_string()),
            exemption_reason_code: None,
        }],
        allowances: None,
        charges: None,
        payment_means: None,
        payment_terms: None,
    }
}

fn generate_einvoice(
    req: EinvoiceGenerateRequest,
) -> Result<zugferd::EinvoiceGenerateResponse, zugferd::AdapterError> {
    zugferd::generate_einvoice_with_exemptions(
        req,
        &[zugferd::EinvoiceTaxExemption {
            category: zugferd::model::tax::TaxCategoryCode::AE,
            reason: Some("Reverse Charge".into()),
            reason_code: None,
        }],
    )
}
