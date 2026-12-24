//! CII (Cross-Industry Invoice) XML parser.

use crate::error::ParseError;
use crate::model::invoice::{Invoice, ZugferdProfile};
use crate::parser::sections::header::parse_header;
use crate::parser::sections::lines::parse_lines;
use crate::parser::sections::parties::parse_parties;
use crate::parser::sections::settlement::parse_settlement;
use crate::parser::shared::{child_text, children_by_local_name, first_child_by_local_name};
use crate::profile_urns::reverse_profile_urn;
use roxmltree::{Document, Node};

/// Detect the ZUGFeRD/Factur-X profile from a CII XML string.
///
/// Reads `CrossIndustryInvoice/ExchangedDocumentContext/
/// GuidelineSpecifiedDocumentContextParameter/ID` and resolves it via
/// [`reverse_profile_urn`].
pub fn detect_profile(xml: &str) -> Result<ZugferdProfile, ParseError> {
    let doc = Document::parse(xml).map_err(|e| ParseError::MalformedXml(e.to_string()))?;
    let root = doc.root_element();

    if root.tag_name().name() != "CrossIndustryInvoice" {
        return Err(ParseError::MissingRoot);
    }

    let ctx = first_child_by_local_name(root, "ExchangedDocumentContext")
        .ok_or(ParseError::MissingElement("ExchangedDocumentContext"))?;

    let param = first_child_by_local_name(ctx, "GuidelineSpecifiedDocumentContextParameter")
        .ok_or(ParseError::MissingGuidelineId)?;

    let id_node = first_child_by_local_name(param, "ID").ok_or(ParseError::MissingGuidelineId)?;

    let urn = id_node.text().unwrap_or("").trim();
    if urn.is_empty() {
        return Err(ParseError::MissingGuidelineId);
    }

    reverse_profile_urn(urn)
}

/// Parse a CII XML string into an [`Invoice`].
///
/// If `profile_override` is `Some`, it is used instead of the URN embedded in
/// the document (useful when the caller already detected the profile).
pub fn parse_cii_xml(
    xml: &str,
    profile_override: Option<ZugferdProfile>,
) -> Result<Invoice, ParseError> {
    let doc = Document::parse(xml).map_err(|e| ParseError::MalformedXml(e.to_string()))?;
    parse_cii_root(doc.root_element(), profile_override)
}

/// [`parse_cii_xml`] on an already parsed root element.
pub(crate) fn parse_cii_root(
    root: Node<'_, '_>,
    profile_override: Option<ZugferdProfile>,
) -> Result<Invoice, ParseError> {
    if root.tag_name().name() != "CrossIndustryInvoice" {
        return Err(ParseError::MissingRoot);
    }

    let profile = match profile_override {
        Some(p) => p,
        None => {
            let ctx = first_child_by_local_name(root, "ExchangedDocumentContext")
                .ok_or(ParseError::MissingElement("ExchangedDocumentContext"))?;
            let param =
                first_child_by_local_name(ctx, "GuidelineSpecifiedDocumentContextParameter")
                    .ok_or(ParseError::MissingGuidelineId)?;
            let id_node =
                first_child_by_local_name(param, "ID").ok_or(ParseError::MissingGuidelineId)?;
            let urn = id_node.text().unwrap_or("").trim();
            reverse_profile_urn(urn)?
        }
    };

    let trx = first_child_by_local_name(root, "SupplyChainTradeTransaction")
        .ok_or(ParseError::MissingElement("SupplyChainTradeTransaction"))?;

    let exchanged_doc = first_child_by_local_name(root, "ExchangedDocument")
        .ok_or(ParseError::MissingElement("ExchangedDocument"))?;

    let agreement = first_child_by_local_name(trx, "ApplicableHeaderTradeAgreement")
        .ok_or(ParseError::MissingElement("ApplicableHeaderTradeAgreement"))?;

    // Guard empty <ApplicableHeaderTradeDelivery/>
    let delivery = first_child_by_local_name(trx, "ApplicableHeaderTradeDelivery")
        .ok_or(ParseError::MissingElement("ApplicableHeaderTradeDelivery"))?;

    let settlement = first_child_by_local_name(trx, "ApplicableHeaderTradeSettlement").ok_or(
        ParseError::MissingElement("ApplicableHeaderTradeSettlement"),
    )?;

    let header = parse_header(exchanged_doc, agreement, settlement, delivery)?;
    let (seller, buyer) = parse_parties(agreement)?;
    let lines = parse_lines(trx, profile)?;
    let sr = parse_settlement(settlement)?;

    let mut supporting_documents = Vec::new();
    let mut object_reference = None;
    for reference in children_by_local_name(agreement, "AdditionalReferencedDocument") {
        match child_text(reference, "TypeCode").as_deref() {
            Some("916") => supporting_documents.push(
                crate::parser::sections::references::supporting_document(reference)?,
            ),
            Some("130") => {
                if object_reference.is_some() {
                    return Err(ParseError::MissingField("at most one BT-18 reference"));
                }
                object_reference = Some(crate::parser::sections::references::object_reference(
                    reference,
                )?);
            }
            _ => {}
        }
    }

    let prepaid_amount = first_child_by_local_name(
        settlement,
        "SpecifiedTradeSettlementHeaderMonetarySummation",
    )
    .and_then(|sum| first_child_by_local_name(sum, "TotalPrepaidAmount"))
    .and_then(crate::parser::shared::parse_decimal);

    Ok(Invoice {
        prepaid_amount,
        supporting_documents,
        object_reference,
        payment_details: sr.payment_details,
        header,
        seller,
        buyer,
        lines,
        tax_breakdowns: sr.tax_breakdowns,
        allowances: sr.allowances,
        charges: sr.charges,
        payment_means: sr.payment_means,
        payment_terms: sr.payment_terms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tax::TaxCategoryCode;

    #[test]
    fn parse_en16931_golden() {
        let xml = include_str!("../../tests/golden/en16931/invoice.xml");

        let invoice = parse_cii_xml(xml, None).expect("parse should succeed");

        assert_eq!(invoice.header.id, "RE-2026-000123");
        assert_eq!(invoice.profile_or_detect(xml), ZugferdProfile::En16931);
        assert_eq!(invoice.lines.len(), 1);

        let tax = &invoice.tax_breakdowns[0];
        assert_eq!(tax.category_code, TaxCategoryCode::AE);
    }

    // Helper: detect profile from raw XML to keep test self-contained.
    trait InvoiceExt {
        fn profile_or_detect(&self, xml: &str) -> ZugferdProfile;
    }
    impl InvoiceExt for Invoice {
        fn profile_or_detect(&self, xml: &str) -> ZugferdProfile {
            detect_profile(xml).unwrap()
        }
    }
}
