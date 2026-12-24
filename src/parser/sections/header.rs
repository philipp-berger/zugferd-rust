//! CII header section parser (ExchangedDocument + settlement currency fields).

use crate::error::ParseError;
use crate::model::invoice::{CurrencyCode, InvoiceHeader, InvoiceType, PrecedingInvoiceReference};
use crate::parser::shared::{
    child_text, first_child_by_local_name, grandchild_text, parse_cii_date, plain_payment_terms,
};
use chrono::{DateTime, Utc};
use roxmltree::Node;
use std::str::FromStr;

/// Parse `InvoiceHeader` from:
/// - `exchanged_doc`  → `rsm:ExchangedDocument`
/// - `agreement`      → `ram:ApplicableHeaderTradeAgreement`
/// - `settlement`     → `ram:ApplicableHeaderTradeSettlement`
/// - `delivery`       → `ram:ApplicableHeaderTradeDelivery`
pub(crate) fn parse_header(
    exchanged_doc: Node<'_, '_>,
    agreement: Node<'_, '_>,
    settlement: Node<'_, '_>,
    delivery: Node<'_, '_>,
) -> Result<InvoiceHeader, ParseError> {
    // BT-1 invoice id
    let id = child_text(exchanged_doc, "ID")
        .ok_or(ParseError::MissingElement("ExchangedDocument/ID"))?;

    // BT-3 type code
    let type_code_str = child_text(exchanged_doc, "TypeCode")
        .ok_or(ParseError::MissingElement("ExchangedDocument/TypeCode"))?;
    let type_code = InvoiceType::from_str(&type_code_str)?;

    // BT-2 issue date
    let issue_date = first_child_by_local_name(exchanged_doc, "IssueDateTime")
        .ok_or(ParseError::MissingElement(
            "ExchangedDocument/IssueDateTime",
        ))
        .and_then(parse_cii_date)?;

    // BT-22 note
    let note = grandchild_text(exchanged_doc, "IncludedNote", "Content");

    // BT-10 buyer reference
    let buyer_reference = child_text(agreement, "BuyerReference");

    // BT-13 purchase order reference
    let purchase_order_ref = grandchild_text(
        agreement,
        "BuyerOrderReferencedDocument",
        "IssuerAssignedID",
    );

    // BT-5 invoice currency
    let currency: CurrencyCode = child_text(settlement, "InvoiceCurrencyCode").ok_or(
        ParseError::MissingElement("ApplicableHeaderTradeSettlement/InvoiceCurrencyCode"),
    )?;

    // BT-6 tax currency
    let tax_currency = child_text(settlement, "TaxCurrencyCode");

    // BT-72 delivery date (guard empty element)
    let delivery_date: Option<DateTime<Utc>> = parse_delivery_date(delivery);

    // BT-9 due date lives in PaymentTerms; populate from settlement if present there
    // (actual due_date on header comes from SpecifiedTradePaymentTerms/DueDateDateTime)
    let due_date: Option<DateTime<Utc>> = plain_payment_terms(settlement)
        .and_then(|pt| first_child_by_local_name(pt, "DueDateDateTime"))
        .map(parse_cii_date)
        .transpose()?;

    let preceding_invoice = first_child_by_local_name(settlement, "InvoiceReferencedDocument")
        .map(|reference| {
            Ok::<_, ParseError>(PrecedingInvoiceReference {
                id: child_text(reference, "IssuerAssignedID").ok_or(ParseError::MissingField(
                    "InvoiceReferencedDocument/IssuerAssignedID",
                ))?,
                issue_date: first_child_by_local_name(reference, "FormattedIssueDateTime")
                    .map(parse_cii_date)
                    .transpose()?,
            })
        })
        .transpose()?;

    Ok(InvoiceHeader {
        preceding_invoice,
        delivery_country_code: first_child_by_local_name(delivery, "ShipToTradeParty")
            .and_then(|p| first_child_by_local_name(p, "PostalTradeAddress"))
            .and_then(|a| child_text(a, "CountryID")),
        id,
        type_code,
        issue_date,
        due_date,
        delivery_date,
        currency,
        tax_currency,
        buyer_reference,
        purchase_order_ref,
        note,
    })
}

/// Guard the empty `<ApplicableHeaderTradeDelivery/>` case before reading dates.
fn parse_delivery_date(delivery: Node<'_, '_>) -> Option<DateTime<Utc>> {
    let event = first_child_by_local_name(delivery, "ActualDeliverySupplyChainEvent")?;
    let occ = first_child_by_local_name(event, "OccurrenceDateTime")?;
    parse_cii_date(occ).ok()
}
