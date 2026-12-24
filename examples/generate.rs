//! End-to-end example: build an invoice, generate CII + UBL, embed into a PDF,
//! parse it back, and validate. Mirrors the README usage block.
//!
//! Run with: `cargo run --example generate`

#[cfg(feature = "validation")]
use zugferd::{validate_xml, ValidateXmlOptions};

use chrono::TimeZone;
use rust_decimal_macros::dec;
use zugferd::{
    embed_xml, extract_xml, parse_cii_xml, receive_invoice, serialize_to_ubl, serialize_to_xml,
    BankDetails, ElectronicAddress, EmbedOptions, Invoice, InvoiceHeader, InvoiceType, Item,
    PaymentMeans, PaymentTerms, PostalAddress, Product, ReceiverInput, TaxBreakdown,
    TaxCategoryCode, TradeParty, ZugferdProfile,
};

fn issued(y: i32, m: u32, d: u32) -> chrono::DateTime<chrono::Utc> {
    chrono::Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).unwrap()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let invoice = Invoice {
        prepaid_amount: None,
        supporting_documents: Vec::new(),
        object_reference: None,
        payment_details: Default::default(),
        header: InvoiceHeader {
            preceding_invoice: None,
            delivery_country_code: None,
            id: "RE-2026-000777".into(),
            type_code: InvoiceType::Invoice,
            issue_date: issued(2026, 6, 9),
            due_date: None,
            delivery_date: Some(issued(2026, 6, 9)),
            currency: "EUR".into(),
            tax_currency: None,
            buyer_reference: None,
            purchase_order_ref: None,
            note: None,
        },
        seller: TradeParty {
            tax_registration_id: None,
            trading_name: None,
            description: None,
            name: "Muster Software GmbH".into(),
            address: PostalAddress {
                street: "Musterstrasse 1".into(),
                additional_street: None,
                third_line: None,
                city: "Berlin".into(),
                zip: "10117".into(),
                country_code: "DE".into(),
                country_subdivision: None,
            },
            vat_id: Some("DE111111125".into()),
            legal_registration_id: None,
            legal_registration_scheme: None,
            contact: None,
            electronic_address: Some(ElectronicAddress {
                value: "rechnung@example.com".into(),
                scheme: Some("EM".into()),
            }),
            bank_details: Some(BankDetails {
                iban: "DE02120300000000202051".into(),
                bic: Some("BYLADEM1001".into()),
                account_name: None,
            }),
        },
        buyer: TradeParty {
            tax_registration_id: None,
            trading_name: None,
            description: None,
            name: "Hotel Beispiel GmbH".into(),
            address: PostalAddress {
                street: "Hotelstrasse 15".into(),
                additional_street: None,
                third_line: None,
                city: "Muenchen".into(),
                zip: "80333".into(),
                country_code: "DE".into(),
                country_subdivision: None,
            },
            vat_id: Some("DE123456789".into()),
            legal_registration_id: None,
            legal_registration_scheme: None,
            contact: None,
            electronic_address: Some(ElectronicAddress {
                value: "rechnung@hotel-beispiel.de".into(),
                scheme: Some("EM".into()),
            }),
            bank_details: None,
        },
        lines: vec![Item {
            object_reference: None,
            id: "1".into(),
            product: Product {
                name: "Service Fees".into(),
                description: None,
                seller_assigned_id: None,
                buyer_assigned_id: None,
                unit_code: "C62".into(),
                vat_category_code: TaxCategoryCode::S,
                vat_rate_percent: dec!(19),
            },
            quantity: dec!(1),
            unit_price: dec!(1000.00),
            allowances: None,
            charges: None,
            note: None,
            sub_items: None,
        }],
        tax_breakdowns: vec![TaxBreakdown {
            category_code: TaxCategoryCode::S,
            rate_percent: dec!(19),
            basis_amount: dec!(1000.00),
            calculated_amount: dec!(190.00),
            exemption_reason: None,
            exemption_reason_code: None,
        }],
        allowances: None,
        charges: None,
        payment_means: Some(PaymentMeans {
            type_code: "30".into(),
            payee_iban: Some("DE02120300000000202051".into()),
            payee_bic: Some("BYLADEM1001".into()),
            payee_account_name: None,
            payment_reference: None,
        }),
        payment_terms: Some(PaymentTerms {
            description: Some("Zahlbar 14 Tage netto".into()),
            due_date: Some(issued(2026, 6, 23)),
        }),
    };

    let cii_xml = serialize_to_xml(&invoice, ZugferdProfile::En16931);
    let ubl_xml = serialize_to_ubl(&invoice)?;
    println!("CII bytes: {}, UBL bytes: {}", cii_xml.len(), ubl_xml.len());

    let _ = parse_cii_xml(&cii_xml, None)?;

    // Validation needs the schema set; run it only when it is reachable.
    #[cfg(feature = "validation")]
    if std::env::var("ZUGFERD_SCHEMAS_DIR").is_ok()
        || std::path::Path::new("assets/schemas").exists()
    {
        let report = validate_xml(cii_xml.as_bytes(), ValidateXmlOptions::default())?;
        println!("valid: {}, issues: {}", report.valid, report.issues.len());
    }

    // Embed into a PDF if one is supplied, then read it back.
    let existing_pdf_bytes = std::fs::read("invoice.pdf").unwrap_or_default();
    if existing_pdf_bytes.starts_with(b"%PDF") {
        let pdf = embed_xml(&existing_pdf_bytes, &cii_xml, EmbedOptions::default())?;
        let recovered = extract_xml(&pdf)?;
        println!("recovered {} bytes from PDF", recovered.len());
        let _ = receive_invoice(ReceiverInput::Bytes(pdf))?;
    }

    Ok(())
}
