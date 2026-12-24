//! Write a sample ZUGFeRD PDF per profile for external validation (CI runs
//! Mustang-CLI on them).
//!
//! Run with: `cargo run --example mustang_sample -- <out-dir>`

use lopdf::{dictionary, Document, Object};
use zugferd::adapter::einvoice::{
    embed_cii_xml_into_pdf, generate_einvoice_with_exemptions, EinvoiceGenerateRequest,
    EinvoiceLine, EinvoiceSellerBuyer,
};

/// One blank A4 page; the embedder adds the PDF/A-3 structure.
fn blank_pdf() -> Vec<u8> {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Resources" => dictionary! {},
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    let mut out = Vec::new();
    doc.save_to(&mut out).expect("save blank pdf");
    out
}

fn party(name: &str, vat_id: &str, iban: Option<&str>) -> EinvoiceSellerBuyer {
    EinvoiceSellerBuyer {
        tax_registration_id: None,
        country_subdivision: None,
        trading_name: None,
        legal_registration_id: None,
        additional_legal_info: None,
        electronic_address: None,
        contact_name: None,
        contact_email: None,
        name: name.into(),
        vat_id: Some(vat_id.into()),
        street: "Musterstrasse 1".into(),
        zip: "10117".into(),
        city: "Berlin".into(),
        country: "DE".into(),
        iban: iban.map(Into::into),
        bic: iban.map(|_| "BYLADEM1001".into()),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    std::fs::create_dir_all(&out_dir)?;
    let pdf = blank_pdf();

    for profile in ["EN16931", "EXTENDED"] {
        let req = EinvoiceGenerateRequest {
            invoice_type_code: None,
            service_period: None,
            payment_means_code: None,
            prepaid_in_full: false,
            note: None,
            preceding_invoice: None,
            profile: profile.into(),
            invoice_number: "RE-2026-000777".into(),
            issue_date: "2026-06-09".into(),
            currency: "EUR".into(),
            seller: party(
                "Muster Software GmbH",
                "DE111111125",
                Some("DE02120300000000202051"),
            ),
            buyer: party("Hotel Beispiel GmbH", "DE123456789", None),
            lines: vec![EinvoiceLine {
                vat_exemption_reason: None,
                name: "Service Fees".into(),
                quantity: "1".into(),
                unit_code: "C62".into(),
                unit_price_net: "1000.00".into(),
                vat_percent: "19".into(),
                vat_category: "S".into(),
            }],
            payment_terms_text: Some("Zahlbar 14 Tage netto".into()),
            delivery_date: Some("2026-06-09".into()),
        };
        let xml = generate_einvoice_with_exemptions(
            req,
            &[zugferd::EinvoiceTaxExemption {
                category: zugferd::model::tax::TaxCategoryCode::AE,
                reason: Some("Reverse Charge".into()),
                reason_code: None,
            }],
        )?
        .cii_xml;
        let opts = zugferd::EmbedOptions {
            profile: Some(match profile {
                "EXTENDED" => zugferd::ZugferdProfile::Extended,
                _ => zugferd::ZugferdProfile::En16931,
            }),
            ..Default::default()
        };
        let zugferd_pdf = embed_cii_xml_into_pdf(&pdf, &xml, Some(opts))?.zugferd_pdf;
        let path = format!("{out_dir}/{}.pdf", profile.to_lowercase());
        std::fs::write(&path, zugferd_pdf)?;
        println!("wrote {path}");
    }
    Ok(())
}
