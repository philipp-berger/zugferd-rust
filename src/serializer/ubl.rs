//! UBL 2.1 serializer — `serialize_to_ubl(&Invoice) -> Result<String, SerializeError>`.

use crate::error::SerializeError;
use crate::model::invoice::Invoice;
use crate::profile_urns::{UBL_CUSTOMIZATION_ID, UBL_PROFILE_ID};
use crate::serializer::ubl_sections::{
    doc_allowance_charge_xml, is_credit_note, legal_monetary_total_xml_full, line_xml, party_xml,
    payment_means_xml, payment_terms_xml, tax_total_xml,
};
use crate::serializer::xml_escape;
use crate::utils::money::{compute_totals, AmountInput, LineInput};
use rust_decimal::Decimal;

/// Format a `DateTime<Utc>` as `YYYY-MM-DD`.
fn fmt_date(dt: &chrono::DateTime<chrono::Utc>) -> String {
    dt.format("%Y-%m-%d").to_string()
}

/// Serialize an `Invoice` to a UBL 2.1 XML string.
///
/// Emits `ubl:Invoice` for standard invoices and `ubl:CreditNote` for
/// `InvoiceType::Cancellation` and `InvoiceType::CreditNote`.
/// Returns an error when a document allowance/charge percentage cannot be represented.
pub fn serialize_to_ubl(inv: &Invoice) -> Result<String, SerializeError> {
    let is_credit = is_credit_note(inv.header.type_code);
    let currency = &inv.header.currency;
    // Check percentage arithmetic before totals or output construction.
    let adjustments_xml = doc_allowance_charge_xml(
        inv.allowances.as_deref().unwrap_or(&[]),
        inv.charges.as_deref().unwrap_or(&[]),
        currency,
    )?;

    let (root_elem, root_ns, type_code_elem, line_elem, qty_elem) = if is_credit {
        (
            "ubl:CreditNote",
            "urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2",
            "cbc:CreditNoteTypeCode",
            "CreditNoteLine",
            "CreditedQuantity",
        )
    } else {
        (
            "ubl:Invoice",
            "urn:oasis:names:specification:ubl:schema:xsd:Invoice-2",
            "cbc:InvoiceTypeCode",
            "InvoiceLine",
            "InvoicedQuantity",
        )
    };

    // Compute totals from line items and document-level allowances/charges.
    let line_inputs: Vec<LineInput> = inv
        .lines
        .iter()
        .map(|item| LineInput {
            unit_price: item.unit_price,
            quantity: item.quantity,
            vat_rate_percent: item.product.vat_rate_percent,
            allowances: item
                .allowances
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|a| a.amount)
                .collect(),
            charges: item
                .charges
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|c| c.amount)
                .collect(),
        })
        .collect();

    let doc_allowance_inputs: Vec<AmountInput> = inv
        .allowances
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|a| AmountInput { amount: a.amount })
        .collect();

    let doc_charge_inputs: Vec<AmountInput> = inv
        .charges
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|c| AmountInput { amount: c.amount })
        .collect();

    let totals = compute_totals(&line_inputs, &doc_allowance_inputs, &doc_charge_inputs);

    let allowance_total: Option<Decimal> = if inv.allowances.as_deref().unwrap_or(&[]).is_empty() {
        None
    } else {
        Some(
            inv.allowances
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|a| a.amount)
                .sum(),
        )
    };

    let charge_total: Option<Decimal> = if inv.charges.as_deref().unwrap_or(&[]).is_empty() {
        None
    } else {
        Some(
            inv.charges
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .map(|c| c.amount)
                .sum(),
        )
    };

    let mut out = String::with_capacity(4096);

    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!(
        "<{root_elem} xmlns:{root_prefix}=\"{root_ns}\" xmlns:cac=\"urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2\" xmlns:cbc=\"urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2\">\n",
        root_elem = root_elem,
        root_prefix = "ubl",
        root_ns = root_ns
    ));

    // 1. CustomizationID
    out.push_str(&format!(
        "  <cbc:CustomizationID>{}</cbc:CustomizationID>\n",
        xml_escape(UBL_CUSTOMIZATION_ID)
    ));

    // 2. ProfileID
    out.push_str(&format!(
        "  <cbc:ProfileID>{}</cbc:ProfileID>\n",
        xml_escape(UBL_PROFILE_ID)
    ));

    // 3. ID
    out.push_str(&format!(
        "  <cbc:ID>{}</cbc:ID>\n",
        xml_escape(&inv.header.id)
    ));

    // 4. IssueDate
    out.push_str(&format!(
        "  <cbc:IssueDate>{}</cbc:IssueDate>\n",
        fmt_date(&inv.header.issue_date)
    ));

    // 5. DueDate (optional)
    let due_date = inv
        .header
        .due_date
        .as_ref()
        .or_else(|| inv.payment_terms.as_ref().and_then(|p| p.due_date.as_ref()));
    if !is_credit {
        if let Some(dd) = due_date {
            out.push_str(&format!("  <cbc:DueDate>{}</cbc:DueDate>\n", fmt_date(dd)));
        }
    }

    // 6. InvoiceTypeCode / CreditNoteTypeCode
    out.push_str(&format!(
        "  <{}>{}</{}>\n",
        type_code_elem,
        xml_escape(inv.header.type_code.as_code()),
        type_code_elem
    ));

    // 7. Note (optional)
    if let Some(note) = &inv.header.note {
        out.push_str(&format!("  <cbc:Note>{}</cbc:Note>\n", xml_escape(note)));
    }

    // 8. DocumentCurrencyCode
    out.push_str(&format!(
        "  <cbc:DocumentCurrencyCode>{}</cbc:DocumentCurrencyCode>\n",
        xml_escape(currency)
    ));

    // 9. TaxCurrencyCode (optional)
    if let Some(tc) = &inv.header.tax_currency {
        out.push_str(&format!(
            "  <cbc:TaxCurrencyCode>{}</cbc:TaxCurrencyCode>\n",
            xml_escape(tc)
        ));
    }

    // 10. BuyerReference
    let buyer_ref = inv
        .header
        .buyer_reference
        .as_deref()
        .unwrap_or("Leitweg-Id nicht angegeben");
    out.push_str(&format!(
        "  <cbc:BuyerReference>{}</cbc:BuyerReference>\n",
        xml_escape(buyer_ref)
    ));

    if let Some(period) = &inv.payment_details.billing_period {
        out.push_str("  <cac:InvoicePeriod>\n");
        for (name, date) in [("StartDate", &period.start), ("EndDate", &period.end)] {
            if let Some(date) = date {
                out.push_str(&format!(
                    "    <cbc:{name}>{}</cbc:{name}>\n",
                    fmt_date(date)
                ));
            }
        }
        out.push_str("  </cac:InvoicePeriod>\n");
    }
    // 11. OrderReference (optional)
    if let Some(por) = &inv.header.purchase_order_ref {
        out.push_str(&format!(
            "  <cac:OrderReference>\n    <cbc:ID>{}</cbc:ID>\n  </cac:OrderReference>\n",
            xml_escape(por)
        ));
    }

    if let Some(reference) = &inv.object_reference {
        out.push_str(&crate::serializer::ubl_sections::object_reference_xml(
            reference,
            "AdditionalDocumentReference",
        ));
    }
    for document in &inv.supporting_documents {
        out.push_str(&crate::serializer::ubl_sections::supporting_document_xml(
            document,
        ));
    }

    // BillingReference (BG-3, optional)
    if let Some(preceding) = &inv.header.preceding_invoice {
        out.push_str("  <cac:BillingReference>\n    <cac:InvoiceDocumentReference>\n");
        out.push_str(&format!(
            "      <cbc:ID>{}</cbc:ID>\n",
            xml_escape(&preceding.id)
        ));
        if let Some(date) = &preceding.issue_date {
            out.push_str(&format!(
                "      <cbc:IssueDate>{}</cbc:IssueDate>\n",
                fmt_date(date)
            ));
        }
        out.push_str("    </cac:InvoiceDocumentReference>\n  </cac:BillingReference>\n");
    }

    // 12. AccountingSupplierParty
    out.push_str(&party_xml(
        "AccountingSupplierParty",
        &inv.seller,
        currency,
        inv.payment_details.creditor_reference.as_deref(),
    ));

    // 13. AccountingCustomerParty
    out.push_str(&party_xml(
        "AccountingCustomerParty",
        &inv.buyer,
        currency,
        None,
    ));

    // 14. Delivery (optional)
    if inv.header.delivery_date.is_some() || inv.header.delivery_country_code.is_some() {
        out.push_str("  <cac:Delivery>\n");
        if let Some(dd) = &inv.header.delivery_date {
            out.push_str(&format!(
                "    <cbc:ActualDeliveryDate>{}</cbc:ActualDeliveryDate>\n",
                fmt_date(dd)
            ));
        }
        if let Some(country) = &inv.header.delivery_country_code {
            out.push_str(&format!("    <cac:DeliveryLocation><cac:Address><cac:Country><cbc:IdentificationCode>{}</cbc:IdentificationCode></cac:Country></cac:Address></cac:DeliveryLocation>\n", xml_escape(country)));
        }
        out.push_str("  </cac:Delivery>\n");
    }

    // 15. PaymentMeans (optional)
    for pm in inv
        .payment_means
        .iter()
        .chain(&inv.payment_details.additional_means)
    {
        out.push_str(&payment_means_xml(pm));
    }

    // 16. PaymentTerms (optional)
    if let Some(pt) = &inv.payment_terms {
        out.push_str(&payment_terms_xml(pt));
    }
    if is_credit {
        if let Some(date) = due_date {
            out.push_str(&format!("  <cac:PaymentTerms><cbc:PaymentDueDate>{}</cbc:PaymentDueDate></cac:PaymentTerms>\n", fmt_date(date)));
        }
    }

    // 17. AllowanceCharge* (allowances first, then charges)
    out.push_str(&adjustments_xml);

    // 18. TaxTotal
    out.push_str(&tax_total_xml(&inv.tax_breakdowns, currency));

    // 19. LegalMonetaryTotal
    out.push_str(&legal_monetary_total_xml_full(
        &totals,
        allowance_total,
        charge_total,
        currency,
    ));

    // 20. Lines
    for item in &inv.lines {
        out.push_str(&line_xml(item, line_elem, qty_elem, currency));
    }

    out.push_str(&format!("</{root_elem}>\n", root_elem = root_elem));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::invoice::{Invoice, InvoiceHeader, InvoiceType};
    use crate::model::item::{Item, LineAllowance, Product};
    use crate::model::party::{PostalAddress, TradeParty};
    use crate::model::payment::PaymentMeans;
    use crate::model::tax::{TaxBreakdown, TaxCategoryCode};
    use crate::parser::ubl::parse_ubl_xml;
    use chrono::{TimeZone, Utc};
    use rust_decimal_macros::dec;

    fn make_invoice() -> Invoice {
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
                issue_date: Utc.with_ymd_and_hms(2026, 6, 8, 0, 0, 0).unwrap(),
                due_date: None,
                delivery_date: None,
                currency: "EUR".to_string(),
                tax_currency: None,
                buyer_reference: Some("04011000-12345-03".to_string()),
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
                legal_registration_id: Some("HRB 100001".to_string()),
                legal_registration_scheme: None,
                contact: None,
                electronic_address: None,
                bank_details: None,
            },
            buyer: TradeParty {
                trading_name: None,
                description: None,
                tax_registration_id: None,
                name: "Bundesministerium Beispiel".to_string(),
                address: PostalAddress {
                    street: "Beh\u{f6}rdenstrasse 1".to_string(),
                    additional_street: None,
                    third_line: None,
                    city: "Berlin".to_string(),
                    zip: "10115".to_string(),
                    country_code: "DE".to_string(),
                    country_subdivision: None,
                },
                vat_id: Some("DE987654321".to_string()),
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
                    vat_category_code: TaxCategoryCode::S,
                    vat_rate_percent: dec!(19),
                },
                quantity: dec!(1),
                unit_price: dec!(1000.00),
                allowances: Some(vec![LineAllowance {
                    amount: dec!(100.00),
                    reason: Some("Early payment discount".to_string()),
                    reason_code: None,
                }]),
                charges: None,
                note: None,
                sub_items: None,
            }],
            tax_breakdowns: vec![TaxBreakdown {
                category_code: TaxCategoryCode::S,
                rate_percent: dec!(19),
                basis_amount: dec!(900.00),
                calculated_amount: dec!(171.00),
                exemption_reason: None,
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

    /// WR-1: PaymentMeans roundtrip (typeCode, paymentReference, iban, bic).
    #[test]
    fn wr1_payment_means_roundtrip() {
        let mut inv = make_invoice();
        inv.payment_means = Some(PaymentMeans {
            type_code: "30".to_string(),
            payee_iban: Some("DE02120300000000202051".to_string()),
            payee_bic: Some("BYLADEM1001".to_string()),
            payee_account_name: None,
            payment_reference: Some("REF-2026-001".to_string()),
        });
        let xml = serialize_to_ubl(&inv).unwrap();
        let parsed = parse_ubl_xml(&xml).expect("parse failed");
        let pm = parsed.payment_means.expect("no payment_means");
        assert_eq!(pm.type_code, "30");
        assert_eq!(pm.payment_reference.as_deref(), Some("REF-2026-001"));
        assert_eq!(pm.payee_iban.as_deref(), Some("DE02120300000000202051"));
        assert_eq!(pm.payee_bic.as_deref(), Some("BYLADEM1001"));
    }

    /// WR-2: document allowances/charges roundtrip.
    #[test]
    fn wr2_doc_allowances_charges_roundtrip() {
        use crate::model::allowance::{Allowance, Charge};
        let mut inv = make_invoice();
        inv.allowances = Some(vec![Allowance {
            amount: dec!(50.00),
            is_percent: None,
            base_amount: None,
            reason: Some("Discount".to_string()),
            reason_code: Some("95".to_string()),
            tax_category_code: Some(TaxCategoryCode::S),
            tax_rate_percent: Some(dec!(19)),
        }]);
        inv.charges = Some(vec![Charge {
            amount: dec!(20.00),
            is_percent: None,
            base_amount: None,
            reason: Some("Shipping".to_string()),
            reason_code: Some("ZZZ".to_string()),
            tax_category_code: Some(TaxCategoryCode::S),
            tax_rate_percent: Some(dec!(19)),
        }]);
        let xml = serialize_to_ubl(&inv).unwrap();
        let parsed = parse_ubl_xml(&xml).expect("parse failed");
        let allowances = parsed.allowances.as_deref().unwrap_or(&[]);
        assert_eq!(allowances.len(), 1);
        assert_eq!(allowances[0].amount, dec!(50.00));
        assert_eq!(allowances[0].reason.as_deref(), Some("Discount"));
        assert_eq!(allowances[0].reason_code.as_deref(), Some("95"));
        let charges = parsed.charges.as_deref().unwrap_or(&[]);
        assert_eq!(charges.len(), 1);
        assert_eq!(charges[0].amount, dec!(20.00));
        assert_eq!(charges[0].reason.as_deref(), Some("Shipping"));
    }

    /// WR-3: line allowances/charges inside Price roundtrip.
    #[test]
    fn wr3_line_allowances_roundtrip() {
        use crate::model::item::LineCharge;
        let mut inv = make_invoice();
        inv.lines[0].charges = Some(vec![LineCharge {
            amount: dec!(10.00),
            reason: Some("Surcharge".to_string()),
            reason_code: Some("ACD".to_string()),
        }]);
        let xml = serialize_to_ubl(&inv).unwrap();
        let parsed = parse_ubl_xml(&xml).expect("parse failed");
        let line = &parsed.lines[0];
        let line_als = line.allowances.as_deref().unwrap_or(&[]);
        assert_eq!(line_als.len(), 1);
        assert_eq!(line_als[0].amount, dec!(100.00));
        assert_eq!(
            line_als[0].reason.as_deref(),
            Some("Early payment discount")
        );
        let line_chs = line.charges.as_deref().unwrap_or(&[]);
        assert_eq!(line_chs.len(), 1);
        assert_eq!(line_chs[0].amount, dec!(10.00));
        assert_eq!(line_chs[0].reason.as_deref(), Some("Surcharge"));
    }

    /// WR-4: EndpointID value and schemeID roundtrip.
    #[test]
    fn wr4_endpoint_id_roundtrip() {
        use crate::model::party::ElectronicAddress;
        let mut inv = make_invoice();
        inv.seller.electronic_address = Some(ElectronicAddress {
            value: "billing@example.com".to_string(),
            scheme: Some("EM".to_string()),
        });
        let xml = serialize_to_ubl(&inv).unwrap();
        let parsed = parse_ubl_xml(&xml).expect("parse failed");
        let ea = parsed
            .seller
            .electronic_address
            .expect("no electronic_address");
        assert_eq!(ea.value, "billing@example.com");
        assert_eq!(ea.scheme.as_deref(), Some("EM"));
    }

    /// CreditNote: root element, type code element, line element.
    #[test]
    fn credit_note_root_elements() {
        let mut inv = make_invoice();
        inv.header.type_code = InvoiceType::Cancellation;
        inv.header.id = "RE-2026-000123".to_string();
        let xml = serialize_to_ubl(&inv).unwrap();
        assert!(xml.contains("<ubl:CreditNote "), "expected CreditNote root");
        assert!(
            xml.contains("<cbc:CreditNoteTypeCode>"),
            "expected CreditNoteTypeCode"
        );
        assert!(
            xml.contains("<cac:CreditNoteLine>"),
            "expected CreditNoteLine"
        );
        let parsed = parse_ubl_xml(&xml).expect("parse failed");
        assert_eq!(parsed.header.type_code, InvoiceType::CreditNote);
    }
}
