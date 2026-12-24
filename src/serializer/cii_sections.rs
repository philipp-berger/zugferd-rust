//! CII section builders — one function per major block.
//!
//! All functions push raw XML strings into a `Vec<String>` (the "buf") which
//! the caller joins into the final document.  This avoids lifetime headaches
//! with quick-xml's `Writer` while still keeping concerns separated.

use crate::model::invoice::{Invoice, ZugferdProfile};
use crate::model::item::Item;
use crate::model::party::TradeParty;
use crate::model::tax::{TaxBreakdown, TaxCategoryCode};
use crate::profile_urns::{profile_urn, UBL_PROFILE_ID};
use crate::utils::money::{
    compute_totals, round_half_up, to_decimal_string, AmountInput, LineInput,
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;

// ---------------------------------------------------------------------------
// Profile predicates
// ---------------------------------------------------------------------------

pub fn includes_lines(p: ZugferdProfile) -> bool {
    matches!(
        p,
        ZugferdProfile::Basic
            | ZugferdProfile::En16931
            | ZugferdProfile::Extended
            | ZugferdProfile::Xrechnung
    )
}

pub fn includes_tax_breakdown(p: ZugferdProfile) -> bool {
    !matches!(p, ZugferdProfile::Minimum)
}

pub fn includes_doc_allowance_charges(p: ZugferdProfile) -> bool {
    !matches!(p, ZugferdProfile::Minimum | ZugferdProfile::BasicWl)
}

pub fn includes_payment_details(p: ZugferdProfile) -> bool {
    !matches!(p, ZugferdProfile::Minimum)
}

pub fn includes_bic(p: ZugferdProfile) -> bool {
    matches!(
        p,
        ZugferdProfile::En16931 | ZugferdProfile::Extended | ZugferdProfile::Xrechnung
    )
}

pub fn includes_contact(p: ZugferdProfile) -> bool {
    matches!(
        p,
        ZugferdProfile::En16931 | ZugferdProfile::Extended | ZugferdProfile::Xrechnung
    )
}

pub fn includes_full_address(p: ZugferdProfile) -> bool {
    !matches!(p, ZugferdProfile::Minimum)
}

pub fn includes_elec_address(p: ZugferdProfile) -> bool {
    !matches!(p, ZugferdProfile::Minimum)
}

pub fn includes_line_total_in_summation(p: ZugferdProfile) -> bool {
    !matches!(p, ZugferdProfile::Minimum)
}

pub fn includes_sub_lines(p: ZugferdProfile) -> bool {
    matches!(p, ZugferdProfile::Extended)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

pub(crate) use crate::serializer::xml_escape;

/// Format a DateTime as YYYYMMDD (CII date format "102").
pub fn fmt_date(dt: &DateTime<Utc>) -> String {
    dt.format("%Y%m%d").to_string()
}

// ---------------------------------------------------------------------------
// ExchangedDocumentContext
// ---------------------------------------------------------------------------

pub fn write_exchanged_document_context(buf: &mut Vec<String>, profile: ZugferdProfile) {
    buf.push("  <rsm:ExchangedDocumentContext>".to_string());
    buf.push("    <ram:GuidelineSpecifiedDocumentContextParameter>".to_string());
    buf.push(format!(
        "      <ram:ID>{}</ram:ID>",
        xml_escape(profile_urn(profile))
    ));
    buf.push("    </ram:GuidelineSpecifiedDocumentContextParameter>".to_string());
    buf.push("  </rsm:ExchangedDocumentContext>".to_string());
}

/// XRechnung variant: BusinessProcess first, then Guideline.
pub fn write_exchanged_document_context_xrechnung(buf: &mut Vec<String>) {
    buf.push("  <rsm:ExchangedDocumentContext>".to_string());
    buf.push("    <ram:BusinessProcessSpecifiedDocumentContextParameter>".to_string());
    buf.push(format!(
        "      <ram:ID>{}</ram:ID>",
        xml_escape(UBL_PROFILE_ID)
    ));
    buf.push("    </ram:BusinessProcessSpecifiedDocumentContextParameter>".to_string());
    buf.push("    <ram:GuidelineSpecifiedDocumentContextParameter>".to_string());
    buf.push(format!(
        "      <ram:ID>{}</ram:ID>",
        xml_escape(profile_urn(ZugferdProfile::Xrechnung))
    ));
    buf.push("    </ram:GuidelineSpecifiedDocumentContextParameter>".to_string());
    buf.push("  </rsm:ExchangedDocumentContext>".to_string());
}

// ---------------------------------------------------------------------------
// ExchangedDocument
// ---------------------------------------------------------------------------

pub fn write_exchanged_document(buf: &mut Vec<String>, inv: &Invoice) {
    buf.push("  <rsm:ExchangedDocument>".to_string());
    buf.push(format!(
        "    <ram:ID>{}</ram:ID>",
        xml_escape(&inv.header.id)
    ));
    buf.push(format!(
        "    <ram:TypeCode>{}</ram:TypeCode>",
        inv.header.type_code.as_code()
    ));
    buf.push("    <ram:IssueDateTime>".to_string());
    buf.push(format!(
        "      <udt:DateTimeString format=\"102\">{}</udt:DateTimeString>",
        fmt_date(&inv.header.issue_date)
    ));
    buf.push("    </ram:IssueDateTime>".to_string());
    if let Some(note) = &inv.header.note {
        buf.push("    <ram:IncludedNote>".to_string());
        buf.push(format!(
            "      <ram:Content>{}</ram:Content>",
            xml_escape(note)
        ));
        buf.push("    </ram:IncludedNote>".to_string());
    }
    buf.push("  </rsm:ExchangedDocument>".to_string());
}

// ---------------------------------------------------------------------------
// Line items
// ---------------------------------------------------------------------------

fn write_line_item(
    buf: &mut Vec<String>,
    item: &Item,
    parent_id: Option<&str>,
    profile: ZugferdProfile,
) {
    buf.push("    <ram:IncludedSupplyChainTradeLineItem>".to_string());

    // AssociatedDocumentLineDocument
    buf.push("      <ram:AssociatedDocumentLineDocument>".to_string());
    buf.push(format!(
        "        <ram:LineID>{}</ram:LineID>",
        xml_escape(&item.id)
    ));
    if let Some(pid) = parent_id {
        buf.push(format!(
            "        <ram:ParentLineID>{}</ram:ParentLineID>",
            xml_escape(pid)
        ));
    }
    buf.push("      </ram:AssociatedDocumentLineDocument>".to_string());

    // SpecifiedTradeProduct
    buf.push("      <ram:SpecifiedTradeProduct>".to_string());
    buf.push(format!(
        "        <ram:Name>{}</ram:Name>",
        xml_escape(&item.product.name)
    ));
    if let Some(desc) = &item.product.description {
        buf.push(format!(
            "        <ram:Description>{}</ram:Description>",
            xml_escape(desc)
        ));
    }
    buf.push("      </ram:SpecifiedTradeProduct>".to_string());

    // SpecifiedLineTradeAgreement / NetPriceProductTradePrice
    buf.push("      <ram:SpecifiedLineTradeAgreement>".to_string());
    buf.push("        <ram:NetPriceProductTradePrice>".to_string());
    buf.push(format!(
        "          <ram:ChargeAmount>{}</ram:ChargeAmount>",
        to_decimal_string(item.unit_price, item.unit_price.scale().max(2))
    ));
    buf.push("        </ram:NetPriceProductTradePrice>".to_string());
    buf.push("      </ram:SpecifiedLineTradeAgreement>".to_string());

    // SpecifiedLineTradeDelivery
    buf.push("      <ram:SpecifiedLineTradeDelivery>".to_string());
    buf.push(format!(
        "        <ram:BilledQuantity unitCode=\"{}\">{}</ram:BilledQuantity>",
        xml_escape(&item.product.unit_code),
        to_decimal_string(item.quantity, 4)
    ));
    buf.push("      </ram:SpecifiedLineTradeDelivery>".to_string());

    // SpecifiedLineTradeSettlement
    buf.push("      <ram:SpecifiedLineTradeSettlement>".to_string());
    buf.push("        <ram:ApplicableTradeTax>".to_string());
    buf.push("          <ram:TypeCode>VAT</ram:TypeCode>".to_string());
    buf.push(format!(
        "          <ram:CategoryCode>{}</ram:CategoryCode>",
        item.product.vat_category_code.as_code()
    ));
    if item.product.vat_category_code != TaxCategoryCode::O {
        buf.push(format!(
            "          <ram:RateApplicablePercent>{}</ram:RateApplicablePercent>",
            to_decimal_string(item.product.vat_rate_percent, 2)
        ));
    }
    buf.push("        </ram:ApplicableTradeTax>".to_string());

    for allowance in item.allowances.iter().flatten() {
        write_allowance_charge(
            buf,
            false,
            allowance.amount,
            None,
            None,
            allowance.reason_code.as_deref(),
            allowance.reason.as_deref(),
            None,
            None,
            "        ",
        );
    }
    for charge in item.charges.iter().flatten() {
        write_allowance_charge(
            buf,
            true,
            charge.amount,
            None,
            None,
            charge.reason_code.as_deref(),
            charge.reason.as_deref(),
            None,
            None,
            "        ",
        );
    }

    // LineTotalAmount (all profiles that have lines — none of them are MINIMUM)
    let _ = profile; // currently all line-bearing profiles include LineTotalAmount
    let line_total = crate::utils::money::line_net_amount(
        item.unit_price,
        item.quantity,
        item.allowances.iter().flatten().map(|a| a.amount).sum(),
        item.charges.iter().flatten().map(|c| c.amount).sum(),
    );
    buf.push("        <ram:SpecifiedTradeSettlementLineMonetarySummation>".to_string());
    buf.push(format!(
        "          <ram:LineTotalAmount>{}</ram:LineTotalAmount>",
        to_decimal_string(line_total, 2)
    ));
    buf.push("        </ram:SpecifiedTradeSettlementLineMonetarySummation>".to_string());
    if matches!(
        profile,
        ZugferdProfile::En16931 | ZugferdProfile::Extended | ZugferdProfile::Xrechnung
    ) {
        if let Some(reference) = &item.object_reference {
            write_object_reference(buf, reference, "        ");
        }
    }
    buf.push("      </ram:SpecifiedLineTradeSettlement>".to_string());

    buf.push("    </ram:IncludedSupplyChainTradeLineItem>".to_string());
}

pub fn write_line_items(buf: &mut Vec<String>, inv: &Invoice, profile: ZugferdProfile) {
    if !includes_lines(profile) {
        return;
    }
    for item in &inv.lines {
        write_line_item(buf, item, None, profile);
        // EXTENDED sub-lines are siblings (XSD forbids nesting)
        if includes_sub_lines(profile) {
            if let Some(sub_items) = &item.sub_items {
                for sub in sub_items {
                    // Build a synthetic Item for the sub-line
                    let sub_item = Item {
                        object_reference: None,
                        id: sub.id.clone(),
                        product: sub.product.clone(),
                        quantity: sub.quantity,
                        unit_price: sub.unit_price,
                        allowances: None,
                        charges: None,
                        note: None,
                        sub_items: None,
                    };
                    write_line_item(buf, &sub_item, Some(&item.id), profile);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Trade parties
// ---------------------------------------------------------------------------

fn write_trade_party(
    buf: &mut Vec<String>,
    party: &TradeParty,
    indent: &str,
    profile: ZugferdProfile,
) {
    let i = indent;
    buf.push(format!(
        "{}<ram:Name>{}</ram:Name>",
        i,
        xml_escape(&party.name)
    ));

    // BT-33 seller additional legal information
    if let Some(description) = &party.description {
        buf.push(format!(
            "{}<ram:Description>{}</ram:Description>",
            i,
            xml_escape(description)
        ));
    }

    // SpecifiedLegalOrganization (if legal_registration_id present)
    // Also carries BT-28/BT-45 trading name without a legal registration ID.
    if party.legal_registration_id.is_some() || party.trading_name.is_some() {
        buf.push(format!("{}<ram:SpecifiedLegalOrganization>", i));
        if let Some(leg_id) = &party.legal_registration_id {
            match &party.legal_registration_scheme {
                Some(scheme) => buf.push(format!(
                    "{}  <ram:ID schemeID=\"{}\">{}</ram:ID>",
                    i,
                    xml_escape(scheme),
                    xml_escape(leg_id)
                )),
                None => buf.push(format!("{}  <ram:ID>{}</ram:ID>", i, xml_escape(leg_id))),
            }
        }
        if let Some(trading_name) = &party.trading_name {
            buf.push(format!(
                "{}  <ram:TradingBusinessName>{}</ram:TradingBusinessName>",
                i,
                xml_escape(trading_name)
            ));
        }
        buf.push(format!("{}</ram:SpecifiedLegalOrganization>", i));
    }

    // DefinedTradeContact (EN16931/EXTENDED/XRECHNUNG only)
    if includes_contact(profile) {
        if let Some(contact) = &party.contact {
            buf.push(format!("{}<ram:DefinedTradeContact>", i));
            if let Some(name) = &contact.name {
                buf.push(format!(
                    "{}  <ram:PersonName>{}</ram:PersonName>",
                    i,
                    xml_escape(name)
                ));
            }
            if let Some(phone) = &contact.phone {
                buf.push(format!("{}  <ram:TelephoneUniversalCommunication>", i));
                buf.push(format!(
                    "{}    <ram:CompleteNumber>{}</ram:CompleteNumber>",
                    i,
                    xml_escape(phone)
                ));
                buf.push(format!("{}  </ram:TelephoneUniversalCommunication>", i));
            }
            if let Some(email) = &contact.email {
                buf.push(format!("{}  <ram:EmailURIUniversalCommunication>", i));
                buf.push(format!(
                    "{}    <ram:URIID>{}</ram:URIID>",
                    i,
                    xml_escape(email)
                ));
                buf.push(format!("{}  </ram:EmailURIUniversalCommunication>", i));
            }
            buf.push(format!("{}</ram:DefinedTradeContact>", i));
        }
    }

    // PostalTradeAddress
    buf.push(format!("{}<ram:PostalTradeAddress>", i));
    if includes_full_address(profile) {
        buf.push(format!(
            "{}  <ram:PostcodeCode>{}</ram:PostcodeCode>",
            i,
            xml_escape(&party.address.zip)
        ));
        buf.push(format!(
            "{}  <ram:LineOne>{}</ram:LineOne>",
            i,
            xml_escape(&party.address.street)
        ));
        if let Some(line2) = &party.address.additional_street {
            buf.push(format!(
                "{}  <ram:LineTwo>{}</ram:LineTwo>",
                i,
                xml_escape(line2)
            ));
        }
        if let Some(third) = &party.address.third_line {
            buf.push(format!(
                "{}  <ram:LineThree>{}</ram:LineThree>",
                i,
                xml_escape(third)
            ));
        }
        buf.push(format!(
            "{}  <ram:CityName>{}</ram:CityName>",
            i,
            xml_escape(&party.address.city)
        ));
    }
    buf.push(format!(
        "{}  <ram:CountryID>{}</ram:CountryID>",
        i,
        xml_escape(&party.address.country_code)
    ));
    if includes_full_address(profile) {
        if let Some(subdiv) = &party.address.country_subdivision {
            buf.push(format!(
                "{}  <ram:CountrySubDivisionName>{}</ram:CountrySubDivisionName>",
                i,
                xml_escape(subdiv)
            ));
        }
    }
    buf.push(format!("{}</ram:PostalTradeAddress>", i));

    // URIUniversalCommunication (elec address; BASICWL+)
    if includes_elec_address(profile) {
        if let Some(ea) = &party.electronic_address {
            let scheme = ea.scheme.as_deref().unwrap_or("EM");
            buf.push(format!("{}<ram:URIUniversalCommunication>", i));
            buf.push(format!(
                "{}  <ram:URIID schemeID=\"{}\">{}</ram:URIID>",
                i,
                xml_escape(scheme),
                xml_escape(&ea.value)
            ));
            buf.push(format!("{}</ram:URIUniversalCommunication>", i));
        }
    }

    // SpecifiedTaxRegistration (VAT ID)
    if let Some(vat) = &party.vat_id {
        buf.push(format!("{}<ram:SpecifiedTaxRegistration>", i));
        buf.push(format!(
            "{}  <ram:ID schemeID=\"VA\">{}</ram:ID>",
            i,
            xml_escape(vat)
        ));
        buf.push(format!("{}</ram:SpecifiedTaxRegistration>", i));
    }
    // SpecifiedTaxRegistration (tax number / Steuernummer, BT-32, schemeID "FC").
    // A §19 Kleinunternehmer has no VAT id, so this is the tax identifier that
    // satisfies EN 16931 BR-E-2 for a category "E" seller.
    if let Some(tax_id) = &party.tax_registration_id {
        buf.push(format!("{}<ram:SpecifiedTaxRegistration>", i));
        buf.push(format!(
            "{}  <ram:ID schemeID=\"FC\">{}</ram:ID>",
            i,
            xml_escape(tax_id)
        ));
        buf.push(format!("{}</ram:SpecifiedTaxRegistration>", i));
    }
}

// ---------------------------------------------------------------------------
// ApplicableHeaderTradeAgreement
// ---------------------------------------------------------------------------

pub fn write_header_trade_agreement(
    buf: &mut Vec<String>,
    inv: &Invoice,
    profile: ZugferdProfile,
    buyer_reference_override: Option<&str>,
) {
    buf.push("    <ram:ApplicableHeaderTradeAgreement>".to_string());

    // BuyerReference
    let buyer_ref = buyer_reference_override.or(inv.header.buyer_reference.as_deref());
    if let Some(br) = buyer_ref {
        buf.push(format!(
            "      <ram:BuyerReference>{}</ram:BuyerReference>",
            xml_escape(br)
        ));
    }

    // SellerTradeParty
    buf.push("      <ram:SellerTradeParty>".to_string());
    write_trade_party(buf, &inv.seller, "        ", profile);
    buf.push("      </ram:SellerTradeParty>".to_string());

    // BuyerTradeParty
    buf.push("      <ram:BuyerTradeParty>".to_string());
    write_trade_party(buf, &inv.buyer, "        ", profile);
    buf.push("      </ram:BuyerTradeParty>".to_string());

    // BuyerOrderReferencedDocument
    if let Some(po_ref) = &inv.header.purchase_order_ref {
        buf.push("      <ram:BuyerOrderReferencedDocument>".to_string());
        buf.push(format!(
            "        <ram:IssuerAssignedID>{}</ram:IssuerAssignedID>",
            xml_escape(po_ref)
        ));
        buf.push("      </ram:BuyerOrderReferencedDocument>".to_string());
    }

    if matches!(
        profile,
        ZugferdProfile::En16931 | ZugferdProfile::Extended | ZugferdProfile::Xrechnung
    ) {
        if let Some(reference) = &inv.object_reference {
            write_object_reference(buf, reference, "      ");
        }
        for document in &inv.supporting_documents {
            write_supporting_document(buf, document);
        }
    }
    buf.push("    </ram:ApplicableHeaderTradeAgreement>".to_string());
}

// ---------------------------------------------------------------------------
// ApplicableHeaderTradeDelivery
// ---------------------------------------------------------------------------

pub fn write_header_trade_delivery(buf: &mut Vec<String>, inv: &Invoice, profile: ZugferdProfile) {
    // MINIMUM defines HeaderTradeDeliveryType without children.
    let delivery_date = match profile {
        ZugferdProfile::Minimum => None,
        _ => inv.header.delivery_date.as_ref(),
    };
    let country = if matches!(
        profile,
        ZugferdProfile::En16931 | ZugferdProfile::Extended | ZugferdProfile::Xrechnung
    ) {
        inv.header.delivery_country_code.as_ref()
    } else {
        None
    };
    if delivery_date.is_some() || country.is_some() {
        buf.push("    <ram:ApplicableHeaderTradeDelivery>".into());
        if let Some(country) = country {
            buf.push(format!("      <ram:ShipToTradeParty><ram:PostalTradeAddress><ram:CountryID>{}</ram:CountryID></ram:PostalTradeAddress></ram:ShipToTradeParty>", xml_escape(country)));
        }
        if let Some(dd) = delivery_date {
            buf.push(format!("      <ram:ActualDeliverySupplyChainEvent><ram:OccurrenceDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:OccurrenceDateTime></ram:ActualDeliverySupplyChainEvent>", fmt_date(dd)));
        }
        buf.push("    </ram:ApplicableHeaderTradeDelivery>".into());
    } else {
        buf.push("    <ram:ApplicableHeaderTradeDelivery/>".into());
    }
}

// ---------------------------------------------------------------------------
// ApplicableHeaderTradeSettlement
// ---------------------------------------------------------------------------

fn write_tax_breakdown(buf: &mut Vec<String>, tb: &TaxBreakdown, indent: &str) {
    let i = indent;
    buf.push(format!("{}<ram:ApplicableTradeTax>", i));
    buf.push(format!(
        "{}  <ram:CalculatedAmount>{}</ram:CalculatedAmount>",
        i,
        to_decimal_string(tb.calculated_amount, 2)
    ));
    buf.push(format!("{}  <ram:TypeCode>VAT</ram:TypeCode>", i));
    if let Some(reason) = &tb.exemption_reason {
        buf.push(format!(
            "{}  <ram:ExemptionReason>{}</ram:ExemptionReason>",
            i,
            xml_escape(reason)
        ));
    }
    buf.push(format!(
        "{}  <ram:BasisAmount>{}</ram:BasisAmount>",
        i,
        to_decimal_string(tb.basis_amount, 2)
    ));
    buf.push(format!(
        "{}  <ram:CategoryCode>{}</ram:CategoryCode>",
        i,
        tb.category_code.as_code()
    ));
    if let Some(code) = &tb.exemption_reason_code {
        buf.push(format!(
            "{}  <ram:ExemptionReasonCode>{}</ram:ExemptionReasonCode>",
            i,
            xml_escape(code)
        ));
    }
    if tb.category_code != TaxCategoryCode::O {
        buf.push(format!(
            "{}  <ram:RateApplicablePercent>{}</ram:RateApplicablePercent>",
            i,
            to_decimal_string(tb.rate_percent, 2)
        ));
    }
    buf.push(format!("{}</ram:ApplicableTradeTax>", i));
}

#[allow(clippy::too_many_arguments)]
fn write_allowance_charge(
    buf: &mut Vec<String>,
    is_charge: bool,
    amount: Decimal,
    is_percent: Option<bool>,
    base_amount: Option<Decimal>,
    reason_code: Option<&str>,
    reason: Option<&str>,
    tax_category_code: Option<&str>,
    tax_rate_percent: Option<Decimal>,
    indent: &str,
) {
    let i = indent;
    buf.push(format!("{}<ram:SpecifiedTradeAllowanceCharge>", i));
    buf.push(format!("{}  <ram:ChargeIndicator>", i));
    buf.push(format!(
        "{}    <udt:Indicator>{}</udt:Indicator>",
        i,
        if is_charge { "true" } else { "false" }
    ));
    buf.push(format!("{}  </ram:ChargeIndicator>", i));

    // CalculationPercent only if is_percent and base_amount provided
    if is_percent.unwrap_or(false) {
        if let Some(base) = base_amount {
            if !base.is_zero() {
                let pct = round_half_up(amount / base * Decimal::from(100), 2);
                buf.push(format!(
                    "{}  <ram:CalculationPercent>{}</ram:CalculationPercent>",
                    i,
                    to_decimal_string(pct, 2)
                ));
            }
        }
    }

    if let Some(base) = base_amount {
        buf.push(format!(
            "{}  <ram:BasisAmount>{}</ram:BasisAmount>",
            i,
            to_decimal_string(base, 2)
        ));
    }

    buf.push(format!(
        "{}  <ram:ActualAmount>{}</ram:ActualAmount>",
        i,
        to_decimal_string(amount, 2)
    ));

    if let Some(rc) = reason_code {
        buf.push(format!(
            "{}  <ram:ReasonCode>{}</ram:ReasonCode>",
            i,
            xml_escape(rc)
        ));
    }
    if let Some(r) = reason {
        buf.push(format!("{}  <ram:Reason>{}</ram:Reason>", i, xml_escape(r)));
    }

    if let Some(cat) = tax_category_code {
        buf.push(format!("{}  <ram:CategoryTradeTax>", i));
        buf.push(format!("{}    <ram:TypeCode>VAT</ram:TypeCode>", i));
        buf.push(format!(
            "{}    <ram:CategoryCode>{}</ram:CategoryCode>",
            i,
            xml_escape(cat)
        ));
        if let Some(rate) = tax_rate_percent.filter(|_| cat != "O") {
            buf.push(format!(
                "{}    <ram:RateApplicablePercent>{}</ram:RateApplicablePercent>",
                i,
                to_decimal_string(rate, 2)
            ));
        }
        buf.push(format!("{}  </ram:CategoryTradeTax>", i));
    }

    buf.push(format!("{}</ram:SpecifiedTradeAllowanceCharge>", i));
}

pub fn write_header_trade_settlement(
    buf: &mut Vec<String>,
    inv: &Invoice,
    profile: ZugferdProfile,
) {
    buf.push("    <ram:ApplicableHeaderTradeSettlement>".to_string());

    if includes_payment_details(profile) {
        if let Some(reference) = &inv.payment_details.creditor_reference {
            buf.push(format!(
                "      <ram:CreditorReferenceID>{}</ram:CreditorReferenceID>",
                xml_escape(reference)
            ));
        }
        if let Some(reference) = inv
            .payment_means
            .as_ref()
            .and_then(|p| p.payment_reference.as_ref())
        {
            buf.push(format!(
                "      <ram:PaymentReference>{}</ram:PaymentReference>",
                xml_escape(reference)
            ));
        }
    }
    // TaxCurrencyCode
    if let Some(tc) = &inv.header.tax_currency {
        buf.push(format!(
            "      <ram:TaxCurrencyCode>{}</ram:TaxCurrencyCode>",
            xml_escape(tc)
        ));
    }

    // InvoiceCurrencyCode
    buf.push(format!(
        "      <ram:InvoiceCurrencyCode>{}</ram:InvoiceCurrencyCode>",
        xml_escape(&inv.header.currency)
    ));

    // SpecifiedTradeSettlementPaymentMeans (BASICWL+)
    if includes_payment_details(profile) {
        for pm in inv
            .payment_means
            .iter()
            .chain(&inv.payment_details.additional_means)
        {
            buf.push("      <ram:SpecifiedTradeSettlementPaymentMeans>".to_string());
            buf.push(format!(
                "        <ram:TypeCode>{}</ram:TypeCode>",
                xml_escape(&pm.type_code)
            ));
            if let Some(iban) = &pm.payee_iban {
                buf.push("        <ram:PayeePartyCreditorFinancialAccount>".to_string());
                buf.push(format!(
                    "          <ram:IBANID>{}</ram:IBANID>",
                    xml_escape(iban)
                ));
                if let Some(name) = &pm.payee_account_name {
                    buf.push(format!(
                        "          <ram:AccountName>{}</ram:AccountName>",
                        xml_escape(name)
                    ));
                }
                buf.push("        </ram:PayeePartyCreditorFinancialAccount>".to_string());
            }
            // BIC: EN16931/EXTENDED/XRECHNUNG only
            if includes_bic(profile) {
                if let Some(bic) = &pm.payee_bic {
                    buf.push(
                        "        <ram:PayeeSpecifiedCreditorFinancialInstitution>".to_string(),
                    );
                    buf.push(format!(
                        "          <ram:BICID>{}</ram:BICID>",
                        xml_escape(bic)
                    ));
                    buf.push(
                        "        </ram:PayeeSpecifiedCreditorFinancialInstitution>".to_string(),
                    );
                }
            }
            buf.push("      </ram:SpecifiedTradeSettlementPaymentMeans>".to_string());
        }
    }

    // ApplicableTradeTax* (BASICWL+)
    if includes_tax_breakdown(profile) {
        for tb in &inv.tax_breakdowns {
            write_tax_breakdown(buf, tb, "      ");
        }
    }

    if includes_payment_details(profile) {
        if let Some(period) = &inv.payment_details.billing_period {
            buf.push("      <ram:BillingSpecifiedPeriod>".into());
            for (name, date) in [
                ("StartDateTime", &period.start),
                ("EndDateTime", &period.end),
            ] {
                if let Some(date) = date {
                    buf.push(format!("        <ram:{name}><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:{name}>", fmt_date(date)));
                }
            }
            buf.push("      </ram:BillingSpecifiedPeriod>".into());
        }
    }

    // SpecifiedTradeAllowanceCharge* (BASIC+): allowances first, then charges
    if includes_doc_allowance_charges(profile) {
        if let Some(allowances) = &inv.allowances {
            for a in allowances {
                write_allowance_charge(
                    buf,
                    false,
                    a.amount,
                    a.is_percent,
                    a.base_amount,
                    a.reason_code.as_deref(),
                    a.reason.as_deref(),
                    a.tax_category_code.as_ref().map(|c| c.as_code()),
                    a.tax_rate_percent,
                    "      ",
                );
            }
        }
        if let Some(charges) = &inv.charges {
            for c in charges {
                write_allowance_charge(
                    buf,
                    true,
                    c.amount,
                    c.is_percent,
                    c.base_amount,
                    c.reason_code.as_deref(),
                    c.reason.as_deref(),
                    c.tax_category_code.as_ref().map(|cc| cc.as_code()),
                    c.tax_rate_percent,
                    "      ",
                );
            }
        }
    }

    // SpecifiedTradePaymentTerms
    let due_date = inv
        .header
        .due_date
        .as_ref()
        .or_else(|| inv.payment_terms.as_ref().and_then(|p| p.due_date.as_ref()));
    if includes_payment_details(profile) && (inv.payment_terms.is_some() || due_date.is_some()) {
        buf.push("      <ram:SpecifiedTradePaymentTerms>".to_string());
        if let Some(desc) = inv
            .payment_terms
            .as_ref()
            .and_then(|p| p.description.as_ref())
        {
            buf.push(format!(
                "        <ram:Description>{}</ram:Description>",
                xml_escape(desc)
            ));
        }
        if let Some(dd) = due_date {
            buf.push("        <ram:DueDateDateTime>".to_string());
            buf.push(format!(
                "          <udt:DateTimeString format=\"102\">{}</udt:DateTimeString>",
                fmt_date(dd)
            ));
            buf.push("        </ram:DueDateDateTime>".to_string());
        }
        buf.push("      </ram:SpecifiedTradePaymentTerms>".to_string());
    }

    if profile == ZugferdProfile::Extended {
        for discount in &inv.payment_details.cash_discounts {
            buf.push("      <ram:SpecifiedTradePaymentTerms>".into());
            if let Some(date) = &discount.due_date {
                buf.push(format!("        <ram:DueDateDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:DueDateDateTime>", fmt_date(date)));
            }
            buf.push("        <ram:ApplicableTradePaymentDiscountTerms>".into());
            if let Some(date) = &discount.basis_date {
                buf.push(format!("          <ram:BasisDateTime><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:BasisDateTime>", fmt_date(date)));
            }
            if let Some(period) = discount.basis_period {
                let unit = discount
                    .basis_period_unit
                    .as_ref()
                    .map(|u| format!(" unitCode=\"{}\"", xml_escape(u)))
                    .unwrap_or_default();
                buf.push(format!(
                    "          <ram:BasisPeriodMeasure{unit}>{period}</ram:BasisPeriodMeasure>"
                ));
            }
            for (name, value) in [
                ("BasisAmount", discount.basis_amount),
                ("CalculationPercent", discount.percent),
                ("ActualDiscountAmount", discount.amount),
            ] {
                if let Some(value) = value {
                    buf.push(format!("          <ram:{name}>{value}</ram:{name}>"));
                }
            }
            buf.push("        </ram:ApplicableTradePaymentDiscountTerms>".into());
            buf.push("      </ram:SpecifiedTradePaymentTerms>".into());
        }
    }

    // SpecifiedTradeSettlementHeaderMonetarySummation
    let line_inputs: Vec<LineInput> = inv
        .lines
        .iter()
        .map(|item| LineInput {
            unit_price: item.unit_price,
            quantity: item.quantity,
            vat_rate_percent: item.product.vat_rate_percent,
            allowances: item
                .allowances
                .as_ref()
                .map(|v| v.iter().map(|a| a.amount).collect())
                .unwrap_or_default(),
            charges: item
                .charges
                .as_ref()
                .map(|v| v.iter().map(|c| c.amount).collect())
                .unwrap_or_default(),
        })
        .collect();

    let doc_allowances: Vec<AmountInput> = inv
        .allowances
        .as_ref()
        .map(|v| v.iter().map(|a| AmountInput { amount: a.amount }).collect())
        .unwrap_or_default();

    let doc_charges: Vec<AmountInput> = inv
        .charges
        .as_ref()
        .map(|v| v.iter().map(|c| AmountInput { amount: c.amount }).collect())
        .unwrap_or_default();

    let totals = compute_totals(&line_inputs, &doc_allowances, &doc_charges);

    buf.push("      <ram:SpecifiedTradeSettlementHeaderMonetarySummation>".to_string());
    if includes_line_total_in_summation(profile) {
        buf.push(format!(
            "        <ram:LineTotalAmount>{}</ram:LineTotalAmount>",
            to_decimal_string(totals.line_total, 2)
        ));
    }
    buf.push(format!(
        "        <ram:TaxBasisTotalAmount>{}</ram:TaxBasisTotalAmount>",
        to_decimal_string(totals.tax_basis_total, 2)
    ));
    buf.push(format!(
        "        <ram:TaxTotalAmount currencyID=\"{}\">{}</ram:TaxTotalAmount>",
        xml_escape(&inv.header.currency),
        to_decimal_string(totals.tax_total, 2)
    ));
    buf.push(format!(
        "        <ram:GrandTotalAmount>{}</ram:GrandTotalAmount>",
        to_decimal_string(totals.grand_total, 2)
    ));
    if let Some(prepaid) = inv.prepaid_amount {
        buf.push(format!(
            "        <ram:TotalPrepaidAmount>{}</ram:TotalPrepaidAmount>",
            to_decimal_string(prepaid, 2)
        ));
    }
    buf.push(format!(
        "        <ram:DuePayableAmount>{}</ram:DuePayableAmount>",
        to_decimal_string(
            totals.due_amount - inv.prepaid_amount.unwrap_or_default(),
            2
        )
    ));
    buf.push("      </ram:SpecifiedTradeSettlementHeaderMonetarySummation>".to_string());

    // InvoiceReferencedDocument (BG-3: BT-25 preceding invoice, BT-26 its date)
    if let Some(preceding) = &inv.header.preceding_invoice {
        buf.push("      <ram:InvoiceReferencedDocument>".to_string());
        buf.push(format!(
            "        <ram:IssuerAssignedID>{}</ram:IssuerAssignedID>",
            xml_escape(&preceding.id)
        ));
        if let Some(date) = &preceding.issue_date {
            buf.push("        <ram:FormattedIssueDateTime>".to_string());
            buf.push(format!(
                "          <qdt:DateTimeString format=\"102\">{}</qdt:DateTimeString>",
                fmt_date(date)
            ));
            buf.push("        </ram:FormattedIssueDateTime>".to_string());
        }
        buf.push("      </ram:InvoiceReferencedDocument>".to_string());
    }

    buf.push("    </ram:ApplicableHeaderTradeSettlement>".to_string());
}

fn write_object_reference(
    buf: &mut Vec<String>,
    reference: &crate::model::document::ObjectReference,
    indent: &str,
) {
    buf.push(format!("{indent}<ram:AdditionalReferencedDocument>"));
    buf.push(format!(
        "{indent}  <ram:IssuerAssignedID>{}</ram:IssuerAssignedID>",
        xml_escape(&reference.id)
    ));
    buf.push(format!("{indent}  <ram:TypeCode>130</ram:TypeCode>"));
    if let Some(scheme) = &reference.scheme {
        buf.push(format!(
            "{indent}  <ram:ReferenceTypeCode>{}</ram:ReferenceTypeCode>",
            xml_escape(scheme)
        ));
    }
    buf.push(format!("{indent}</ram:AdditionalReferencedDocument>"));
}

fn write_supporting_document(
    buf: &mut Vec<String>,
    document: &crate::model::document::SupportingDocument,
) {
    buf.push("      <ram:AdditionalReferencedDocument>".into());
    buf.push(format!(
        "        <ram:IssuerAssignedID>{}</ram:IssuerAssignedID>",
        xml_escape(&document.id)
    ));
    if let Some(uri) = &document.uri {
        buf.push(format!(
            "        <ram:URIID>{}</ram:URIID>",
            xml_escape(uri)
        ));
    }
    buf.push("        <ram:TypeCode>916</ram:TypeCode>".into());
    if let Some(description) = &document.description {
        buf.push(format!(
            "        <ram:Name>{}</ram:Name>",
            xml_escape(description)
        ));
    }
    if let Some(a) = &document.attachment {
        buf.push(format!("        <ram:AttachmentBinaryObject mimeCode=\"{}\" filename=\"{}\">{}</ram:AttachmentBinaryObject>", xml_escape(&a.mime_code), xml_escape(&a.filename), xml_escape(&a.base64_data)));
    }
    buf.push("      </ram:AdditionalReferencedDocument>".into());
}
