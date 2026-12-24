//! CII serializer — all profiles.

use crate::model::invoice::{Invoice, ZugferdProfile};
use crate::serializer::cii_sections::{
    write_exchanged_document, write_exchanged_document_context, write_header_trade_agreement,
    write_header_trade_delivery, write_header_trade_settlement, write_line_items,
};

const XML_HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
const ROOT_OPEN: &str = r#"<rsm:CrossIndustryInvoice xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100" xmlns:ram="urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100" xmlns:udt="urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100" xmlns:qdt="urn:un:unece:uncefact:data:standard:QualifiedDataType:100">"#;
const ROOT_CLOSE: &str = "</rsm:CrossIndustryInvoice>";

/// Serialize an invoice to a CII XML string for the given profile.
pub fn serialize_to_xml(inv: &Invoice, profile: ZugferdProfile) -> String {
    let mut buf: Vec<String> = Vec::new();
    buf.push(XML_HEADER.to_string());
    buf.push(ROOT_OPEN.to_string());

    write_exchanged_document_context(&mut buf, profile);
    write_exchanged_document(&mut buf, inv);

    buf.push("  <rsm:SupplyChainTradeTransaction>".to_string());
    write_line_items(&mut buf, inv, profile);
    write_header_trade_agreement(&mut buf, inv, profile, None);
    write_header_trade_delivery(&mut buf, inv, profile);
    write_header_trade_settlement(&mut buf, inv, profile);
    buf.push("  </rsm:SupplyChainTradeTransaction>".to_string());

    buf.push(ROOT_CLOSE.to_string());
    buf.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::model::invoice::{InvoiceHeader, InvoiceType, ZugferdProfile};
    use crate::model::item::{Item, Product};
    use crate::model::party::{ElectronicAddress, PostalAddress, TradeParty};
    use crate::model::payment::PaymentMeans;
    use crate::model::tax::{TaxBreakdown, TaxCategoryCode};
    use chrono::TimeZone;
    use rust_decimal_macros::dec;

    fn minimal_en16931_invoice() -> Invoice {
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
                trading_name: None,
                description: None,
                tax_registration_id: None,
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
                electronic_address: Some(ElectronicAddress {
                    value: "rechnung@example.com".to_string(),
                    scheme: Some("EM".to_string()),
                }),
                bank_details: None,
            },
            buyer: TradeParty {
                trading_name: None,
                description: None,
                tax_registration_id: None,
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
                electronic_address: Some(ElectronicAddress {
                    value: "rechnung@hotel-beispiel.de".to_string(),
                    scheme: Some("EM".to_string()),
                }),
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
                calculated_amount: dec!(0),
                exemption_reason: Some("Reverse Charge".to_string()),
                exemption_reason_code: None,
            }],
            allowances: None,
            charges: None,
            payment_means: Some(PaymentMeans {
                type_code: "30".to_string(),
                payee_iban: Some("DE02120300000000202051".to_string()),
                payee_bic: Some("BYLADEM1001".to_string()),
                payee_account_name: None,
                payment_reference: None,
            }),
            payment_terms: None,
        }
    }

    #[test]
    fn prepaid_invoice_keeps_zero_due_and_party_metadata() {
        let mut inv = minimal_en16931_invoice();
        inv.prepaid_amount = Some(dec!(1100));
        inv.seller.trading_name = Some("Trading & Co".into());
        inv.seller.description = Some("Legal <information>".into());
        inv.seller.tax_registration_id = Some("123/456/789".into());
        let xml = serialize_to_xml(&inv, ZugferdProfile::En16931);
        assert!(xml.contains("<ram:TotalPrepaidAmount>1100.00</ram:TotalPrepaidAmount>"));
        assert!(xml.contains("<ram:DuePayableAmount>0.00</ram:DuePayableAmount>"));
        assert!(xml.contains("<ram:TradingBusinessName>Trading &amp; Co</ram:TradingBusinessName>"));
        assert!(xml.contains("<ram:Description>Legal &lt;information&gt;</ram:Description>"));
        assert!(xml.contains("<ram:ID schemeID=\"FC\">123/456/789</ram:ID>"));
        let parsed = crate::parser::cii::parse_cii_xml(&xml, None).unwrap();
        assert_eq!(parsed.prepaid_amount, inv.prepaid_amount);
        assert_eq!(parsed.seller.trading_name, inv.seller.trading_name);
        assert_eq!(parsed.seller.description, inv.seller.description);
        assert_eq!(parsed.seller.vat_id, inv.seller.vat_id);
        assert_eq!(
            parsed.seller.tax_registration_id,
            inv.seller.tax_registration_id
        );
    }

    #[test]
    fn cancellation_keeps_preceding_invoice_reference() {
        let mut inv = minimal_en16931_invoice();
        inv.header.type_code = InvoiceType::Cancellation;
        inv.header.preceding_invoice = Some(crate::model::invoice::PrecedingInvoiceReference {
            id: "ORIGINAL<&>".into(),
            issue_date: Some(inv.header.issue_date),
        });
        let xml = serialize_to_xml(&inv, ZugferdProfile::En16931);
        assert!(xml.contains("<ram:TypeCode>381</ram:TypeCode>"));
        assert!(xml.contains("<ram:IssuerAssignedID>ORIGINAL&lt;&amp;&gt;</ram:IssuerAssignedID>"));
        assert!(xml.contains("<qdt:DateTimeString format=\"102\">20260608</qdt:DateTimeString>"));
        let parsed = crate::parser::cii::parse_cii_xml(&xml, None).unwrap();
        assert_eq!(
            parsed.header.preceding_invoice,
            inv.header.preceding_invoice
        );
        assert_eq!(parsed.header.type_code, InvoiceType::Cancellation);
    }

    #[test]
    fn en16931_contains_root_and_guideline() {
        let inv = minimal_en16931_invoice();
        let xml = serialize_to_xml(&inv, ZugferdProfile::En16931);

        assert!(
            xml.contains("<rsm:CrossIndustryInvoice"),
            "missing root element"
        );
        assert!(
            xml.contains("urn:cen.eu:en16931:2017</ram:ID>"),
            "missing GuidelineID URN"
        );
        assert!(
            xml.contains("<ram:ID>RE-2026-000123</ram:ID>"),
            "missing invoice ID"
        );
        assert!(
            xml.contains("<udt:DateTimeString format=\"102\">20260608</udt:DateTimeString>"),
            "missing or wrong date"
        );
        // ExchangedDocumentContext must come before ExchangedDocument
        let ctx_pos = xml.find("ExchangedDocumentContext").unwrap();
        let doc_pos = xml.find("ExchangedDocument>").unwrap();
        assert!(
            ctx_pos < doc_pos,
            "ExchangedDocumentContext must precede ExchangedDocument"
        );
        // Lines before ApplicableHeaderTradeAgreement
        let line_pos = xml.find("IncludedSupplyChainTradeLineItem").unwrap();
        let agreement_pos = xml.find("ApplicableHeaderTradeAgreement").unwrap();
        assert!(
            line_pos < agreement_pos,
            "lines must precede ApplicableHeaderTradeAgreement"
        );
        // LineTotalAmount in summation (non-MINIMUM)
        assert!(
            xml.contains("<ram:LineTotalAmount>1100.00</ram:LineTotalAmount>"),
            "missing LineTotalAmount"
        );
        // TaxTotalAmount with currencyID
        assert!(
            xml.contains("currencyID=\"EUR\""),
            "TaxTotalAmount missing currencyID"
        );
    }
}
