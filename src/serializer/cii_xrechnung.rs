//! XRechnung CII serializer variant.

use crate::model::invoice::Invoice;
use crate::model::invoice::ZugferdProfile;
use crate::serializer::cii_sections::{
    write_exchanged_document, write_exchanged_document_context_xrechnung,
    write_header_trade_agreement, write_header_trade_delivery, write_header_trade_settlement,
    write_line_items,
};

const XML_HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
const ROOT_OPEN: &str = r#"<rsm:CrossIndustryInvoice xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100" xmlns:ram="urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100" xmlns:udt="urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100" xmlns:qdt="urn:un:unece:uncefact:data:standard:QualifiedDataType:100">"#;
const ROOT_CLOSE: &str = "</rsm:CrossIndustryInvoice>";

/// Serialize an invoice as XRechnung CII XML.
///
/// Differences from generic CII:
/// - ExchangedDocumentContext emits BusinessProcess *before* Guideline.
/// - BuyerReference is mandatory; falls back to `"Leitweg-Id nicht angegeben"`.
pub fn serialize_cii_xrechnung(inv: &Invoice) -> String {
    let profile = ZugferdProfile::Xrechnung;

    let buyer_ref: String = inv
        .header
        .buyer_reference
        .clone()
        .unwrap_or_else(|| "Leitweg-Id nicht angegeben".to_string());

    let mut buf: Vec<String> = Vec::new();
    buf.push(XML_HEADER.to_string());
    buf.push(ROOT_OPEN.to_string());

    write_exchanged_document_context_xrechnung(&mut buf);
    write_exchanged_document(&mut buf, inv);

    buf.push("  <rsm:SupplyChainTradeTransaction>".to_string());
    write_line_items(&mut buf, inv, profile);
    write_header_trade_agreement(&mut buf, inv, profile, Some(&buyer_ref));
    write_header_trade_delivery(&mut buf, inv, profile);
    write_header_trade_settlement(&mut buf, inv, profile);
    buf.push("  </rsm:SupplyChainTradeTransaction>".to_string());

    buf.push(ROOT_CLOSE.to_string());
    buf.join("\n")
}
