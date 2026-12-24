//! UBL 2.1 section builders (called by ubl.rs).

use crate::error::SerializeError;
use crate::model::allowance::{Allowance, Charge};
use crate::model::invoice::InvoiceType;
use crate::model::item::Item;
use crate::model::party::TradeParty;
use crate::model::payment::{PaymentMeans, PaymentTerms};
use crate::model::tax::{TaxBreakdown, TaxCategoryCode};
use crate::serializer::xml_escape;
use crate::utils::money::{to_decimal_string, Totals};

pub fn party_xml(
    wrapper_tag: &str,
    party: &TradeParty,
    currency: &str,
    creditor_reference: Option<&str>,
) -> String {
    let _ = currency; // currency not used in party block
    let mut s = String::new();
    s.push_str(&format!("  <cac:{}>\n    <cac:Party>\n", wrapper_tag));

    // 1. EndpointID (electronic address)
    if let Some(ea) = &party.electronic_address {
        let scheme = ea.scheme.as_deref().unwrap_or("EM");
        s.push_str(&format!(
            "      <cbc:EndpointID schemeID=\"{}\">{}</cbc:EndpointID>\n",
            xml_escape(scheme),
            xml_escape(&ea.value)
        ));
    }

    if let Some(reference) = creditor_reference {
        s.push_str(&format!("      <cac:PartyIdentification><cbc:ID schemeID=\"SEPA\">{}</cbc:ID></cac:PartyIdentification>\n", xml_escape(reference)));
    }

    // 2. PartyName
    s.push_str(&format!(
        "      <cac:PartyName>\n        <cbc:Name>{}</cbc:Name>\n      </cac:PartyName>\n",
        xml_escape(&party.name)
    ));

    // 3. PostalAddress
    s.push_str("      <cac:PostalAddress>\n");
    s.push_str(&format!(
        "        <cbc:StreetName>{}</cbc:StreetName>\n",
        xml_escape(&party.address.street)
    ));
    if let Some(add) = &party.address.additional_street {
        s.push_str(&format!(
            "        <cbc:AdditionalStreetName>{}</cbc:AdditionalStreetName>\n",
            xml_escape(add)
        ));
    }
    s.push_str(&format!(
        "        <cbc:CityName>{}</cbc:CityName>\n",
        xml_escape(&party.address.city)
    ));
    s.push_str(&format!(
        "        <cbc:PostalZone>{}</cbc:PostalZone>\n",
        xml_escape(&party.address.zip)
    ));
    if let Some(third) = &party.address.third_line {
        s.push_str(&format!(
            "        <cac:AddressLine><cbc:Line>{}</cbc:Line></cac:AddressLine>\n",
            xml_escape(third)
        ));
    }
    s.push_str(&format!(
        "        <cac:Country>\n          <cbc:IdentificationCode>{}</cbc:IdentificationCode>\n        </cac:Country>\n",
        xml_escape(&party.address.country_code)
    ));
    s.push_str("      </cac:PostalAddress>\n");

    // 4. PartyTaxScheme (VAT)
    if let Some(vat) = &party.vat_id {
        s.push_str(&format!(
            "      <cac:PartyTaxScheme>\n        <cbc:CompanyID>{}</cbc:CompanyID>\n        <cac:TaxScheme>\n          <cbc:ID>VAT</cbc:ID>\n        </cac:TaxScheme>\n      </cac:PartyTaxScheme>\n",
            xml_escape(vat)
        ));
    }

    // 5. PartyLegalEntity
    if let Some(reg) = &party.legal_registration_id {
        let scheme = party
            .legal_registration_scheme
            .as_ref()
            .map(|s| format!(" schemeID=\"{}\"", xml_escape(s)))
            .unwrap_or_default();
        s.push_str(&format!("      <cac:PartyLegalEntity>\n        <cbc:CompanyID{scheme}>{}</cbc:CompanyID>\n      </cac:PartyLegalEntity>\n", xml_escape(reg)));
    }

    s.push_str(&format!("    </cac:Party>\n  </cac:{}>\n", wrapper_tag));
    s
}

pub fn payment_means_xml(pm: &PaymentMeans) -> String {
    let mut s = String::new();
    s.push_str("  <cac:PaymentMeans>\n");
    s.push_str(&format!(
        "    <cbc:PaymentMeansCode>{}</cbc:PaymentMeansCode>\n",
        xml_escape(&pm.type_code)
    ));
    if let Some(ref_id) = &pm.payment_reference {
        s.push_str(&format!(
            "    <cbc:PaymentID>{}</cbc:PaymentID>\n",
            xml_escape(ref_id)
        ));
    }
    if let Some(iban) = &pm.payee_iban {
        s.push_str("    <cac:PayeeFinancialAccount>\n");
        s.push_str(&format!("      <cbc:ID>{}</cbc:ID>\n", xml_escape(iban)));
        if let Some(name) = &pm.payee_account_name {
            s.push_str(&format!(
                "      <cbc:Name>{}</cbc:Name>\n",
                xml_escape(name)
            ));
        }
        if let Some(bic) = &pm.payee_bic {
            s.push_str(&format!(
                "      <cac:FinancialInstitutionBranch>\n        <cbc:ID>{}</cbc:ID>\n      </cac:FinancialInstitutionBranch>\n",
                xml_escape(bic)
            ));
        }
        s.push_str("    </cac:PayeeFinancialAccount>\n");
    }
    s.push_str("  </cac:PaymentMeans>\n");
    s
}

pub fn payment_terms_xml(pt: &PaymentTerms) -> String {
    let mut s = String::new();
    if let Some(desc) = &pt.description {
        s.push_str(&format!(
            "  <cac:PaymentTerms>\n    <cbc:Note>{}</cbc:Note>\n  </cac:PaymentTerms>\n",
            xml_escape(desc)
        ));
    }
    s
}

/// `<cbc:Percent>` line, omitted for category O (not subject to VAT).
fn tax_percent_xml(
    category: TaxCategoryCode,
    percent: rust_decimal::Decimal,
    indent: &str,
) -> String {
    if category == TaxCategoryCode::O {
        String::new()
    } else {
        format!(
            "{indent}<cbc:Percent>{}</cbc:Percent>\n",
            to_decimal_string(percent, 2)
        )
    }
}

fn document_percentage(
    amount: rust_decimal::Decimal,
    basis: rust_decimal::Decimal,
    kind: &'static str,
) -> Result<rust_decimal::Decimal, SerializeError> {
    amount
        .checked_div(basis)
        .and_then(|ratio| ratio.checked_mul(rust_decimal::Decimal::from(100)))
        .ok_or(SerializeError::UnrepresentablePercentage(kind))
}

pub fn doc_allowance_charge_xml(
    allowances: &[Allowance],
    charges: &[Charge],
    currency: &str,
) -> Result<String, SerializeError> {
    let mut s = String::new();

    // Allowances first (ChargeIndicator false)
    for a in allowances {
        s.push_str("  <cac:AllowanceCharge>\n");
        s.push_str("    <cbc:ChargeIndicator>false</cbc:ChargeIndicator>\n");
        if let Some(rc) = &a.reason_code {
            s.push_str(&format!(
                "    <cbc:AllowanceChargeReasonCode>{}</cbc:AllowanceChargeReasonCode>\n",
                xml_escape(rc)
            ));
        }
        if let Some(r) = &a.reason {
            s.push_str(&format!(
                "    <cbc:AllowanceChargeReason>{}</cbc:AllowanceChargeReason>\n",
                xml_escape(r)
            ));
        }
        if let Some(base) = a
            .base_amount
            .filter(|b| a.is_percent == Some(true) && !b.is_zero())
        {
            s.push_str(&format!(
                "    <cbc:MultiplierFactorNumeric>{}</cbc:MultiplierFactorNumeric>\n",
                to_decimal_string(document_percentage(a.amount, base, "allowance")?, 2)
            ));
        }
        s.push_str(&format!(
            "    <cbc:Amount currencyID=\"{}\">{}</cbc:Amount>\n",
            xml_escape(currency),
            to_decimal_string(a.amount, 2)
        ));
        if let Some(base) = &a.base_amount {
            s.push_str(&format!(
                "    <cbc:BaseAmount currencyID=\"{}\">{}</cbc:BaseAmount>\n",
                xml_escape(currency),
                to_decimal_string(*base, 2)
            ));
        }

        if let Some(cc) = &a.tax_category_code {
            let pct = a.tax_rate_percent.unwrap_or_default();
            s.push_str(&format!(
                "    <cac:TaxCategory>\n      <cbc:ID>{}</cbc:ID>\n{}      <cac:TaxScheme>\n        <cbc:ID>VAT</cbc:ID>\n      </cac:TaxScheme>\n    </cac:TaxCategory>\n",
                xml_escape(cc.as_code()),
                tax_percent_xml(*cc, pct, "      ")
            ));
        }
        s.push_str("  </cac:AllowanceCharge>\n");
    }

    // Charges (ChargeIndicator true)
    for c in charges {
        s.push_str("  <cac:AllowanceCharge>\n");
        s.push_str("    <cbc:ChargeIndicator>true</cbc:ChargeIndicator>\n");
        if let Some(rc) = &c.reason_code {
            s.push_str(&format!(
                "    <cbc:AllowanceChargeReasonCode>{}</cbc:AllowanceChargeReasonCode>\n",
                xml_escape(rc)
            ));
        }
        if let Some(r) = &c.reason {
            s.push_str(&format!(
                "    <cbc:AllowanceChargeReason>{}</cbc:AllowanceChargeReason>\n",
                xml_escape(r)
            ));
        }
        if let Some(base) = c
            .base_amount
            .filter(|b| c.is_percent == Some(true) && !b.is_zero())
        {
            s.push_str(&format!(
                "    <cbc:MultiplierFactorNumeric>{}</cbc:MultiplierFactorNumeric>\n",
                to_decimal_string(document_percentage(c.amount, base, "charge")?, 2)
            ));
        }
        s.push_str(&format!(
            "    <cbc:Amount currencyID=\"{}\">{}</cbc:Amount>\n",
            xml_escape(currency),
            to_decimal_string(c.amount, 2)
        ));
        if let Some(base) = &c.base_amount {
            s.push_str(&format!(
                "    <cbc:BaseAmount currencyID=\"{}\">{}</cbc:BaseAmount>\n",
                xml_escape(currency),
                to_decimal_string(*base, 2)
            ));
        }

        if let Some(cc) = &c.tax_category_code {
            let pct = c.tax_rate_percent.unwrap_or_default();
            s.push_str(&format!(
                "    <cac:TaxCategory>\n      <cbc:ID>{}</cbc:ID>\n{}      <cac:TaxScheme>\n        <cbc:ID>VAT</cbc:ID>\n      </cac:TaxScheme>\n    </cac:TaxCategory>\n",
                xml_escape(cc.as_code()),
                tax_percent_xml(*cc, pct, "      ")
            ));
        }
        s.push_str("  </cac:AllowanceCharge>\n");
    }

    Ok(s)
}

pub fn tax_total_xml(tax_breakdowns: &[TaxBreakdown], currency: &str) -> String {
    let total_tax: rust_decimal::Decimal =
        tax_breakdowns.iter().map(|tb| tb.calculated_amount).sum();

    let mut s = String::new();
    s.push_str("  <cac:TaxTotal>\n");
    s.push_str(&format!(
        "    <cbc:TaxAmount currencyID=\"{}\">{}</cbc:TaxAmount>\n",
        xml_escape(currency),
        to_decimal_string(total_tax, 2)
    ));

    for tb in tax_breakdowns {
        s.push_str("    <cac:TaxSubtotal>\n");
        s.push_str(&format!(
            "      <cbc:TaxableAmount currencyID=\"{}\">{}</cbc:TaxableAmount>\n",
            xml_escape(currency),
            to_decimal_string(tb.basis_amount, 2)
        ));
        s.push_str(&format!(
            "      <cbc:TaxAmount currencyID=\"{}\">{}</cbc:TaxAmount>\n",
            xml_escape(currency),
            to_decimal_string(tb.calculated_amount, 2)
        ));
        s.push_str(&format!(
            "      <cac:TaxCategory>\n        <cbc:ID>{}</cbc:ID>\n",
            tb.category_code.as_code()
        ));
        if tb.category_code != TaxCategoryCode::O {
            s.push_str(&format!(
                "        <cbc:Percent>{}</cbc:Percent>\n",
                to_decimal_string(tb.rate_percent, 2)
            ));
        }
        if let Some(code) = &tb.exemption_reason_code {
            s.push_str(&format!(
                "        <cbc:TaxExemptionReasonCode>{}</cbc:TaxExemptionReasonCode>\n",
                xml_escape(code)
            ));
        }
        if let Some(reason) = &tb.exemption_reason {
            s.push_str(&format!(
                "        <cbc:TaxExemptionReason>{}</cbc:TaxExemptionReason>\n",
                xml_escape(reason)
            ));
        }
        s.push_str("        <cac:TaxScheme>\n          <cbc:ID>VAT</cbc:ID>\n        </cac:TaxScheme>\n      </cac:TaxCategory>\n");
        s.push_str("    </cac:TaxSubtotal>\n");
    }

    s.push_str("  </cac:TaxTotal>\n");
    s
}

pub fn legal_monetary_total_xml(
    totals: &Totals,
    has_allowances: bool,
    has_charges: bool,
    currency: &str,
) -> String {
    let mut s = String::new();
    s.push_str("  <cac:LegalMonetaryTotal>\n");
    s.push_str(&format!(
        "    <cbc:LineExtensionAmount currencyID=\"{}\">{}</cbc:LineExtensionAmount>\n",
        xml_escape(currency),
        to_decimal_string(totals.line_total, 2)
    ));
    s.push_str(&format!(
        "    <cbc:TaxExclusiveAmount currencyID=\"{}\">{}</cbc:TaxExclusiveAmount>\n",
        xml_escape(currency),
        to_decimal_string(totals.tax_basis_total, 2)
    ));
    s.push_str(&format!(
        "    <cbc:TaxInclusiveAmount currencyID=\"{}\">{}</cbc:TaxInclusiveAmount>\n",
        xml_escape(currency),
        to_decimal_string(totals.grand_total, 2)
    ));
    if has_allowances {
        // allowance total = line_total - tax_basis_total + charge_total
        // We store the net difference; compute simply as line_total - tax_basis_total when no charges
        // Actually: tax_basis = line_total - allowance_total + charge_total
        // So allowance_total appears here. We pass it from caller if needed.
        // For now emit zero placeholder — caller overrides via totals.
        // The correct value: totals.line_total - totals.tax_basis_total (if no charges)
        // is only correct without charges; caller should supply. We use the field in Totals.
        // Totals doesn't have allowance/charge totals separately, so we skip individual emit
        // and trust caller to pass correct values via the separate allowance_total / charge_total params.
        // Since we don't have them here, we fall through — see the variant below.
    }
    if has_charges {
        // same issue
    }
    s.push_str(&format!(
        "    <cbc:PayableAmount currencyID=\"{}\">{}</cbc:PayableAmount>\n",
        xml_escape(currency),
        to_decimal_string(totals.due_amount, 2)
    ));
    s.push_str("  </cac:LegalMonetaryTotal>\n");
    s
}

/// Full legal monetary total with explicit allowance/charge sums.
pub fn legal_monetary_total_xml_full(
    totals: &Totals,
    allowance_total: Option<rust_decimal::Decimal>,
    charge_total: Option<rust_decimal::Decimal>,
    currency: &str,
) -> String {
    let mut s = String::new();
    s.push_str("  <cac:LegalMonetaryTotal>\n");
    s.push_str(&format!(
        "    <cbc:LineExtensionAmount currencyID=\"{}\">{}</cbc:LineExtensionAmount>\n",
        xml_escape(currency),
        to_decimal_string(totals.line_total, 2)
    ));
    s.push_str(&format!(
        "    <cbc:TaxExclusiveAmount currencyID=\"{}\">{}</cbc:TaxExclusiveAmount>\n",
        xml_escape(currency),
        to_decimal_string(totals.tax_basis_total, 2)
    ));
    s.push_str(&format!(
        "    <cbc:TaxInclusiveAmount currencyID=\"{}\">{}</cbc:TaxInclusiveAmount>\n",
        xml_escape(currency),
        to_decimal_string(totals.grand_total, 2)
    ));
    if let Some(at) = allowance_total {
        s.push_str(&format!(
            "    <cbc:AllowanceTotalAmount currencyID=\"{}\">{}</cbc:AllowanceTotalAmount>\n",
            xml_escape(currency),
            to_decimal_string(at, 2)
        ));
    }
    if let Some(ct) = charge_total {
        s.push_str(&format!(
            "    <cbc:ChargeTotalAmount currencyID=\"{}\">{}</cbc:ChargeTotalAmount>\n",
            xml_escape(currency),
            to_decimal_string(ct, 2)
        ));
    }
    s.push_str(&format!(
        "    <cbc:PayableAmount currencyID=\"{}\">{}</cbc:PayableAmount>\n",
        xml_escape(currency),
        to_decimal_string(totals.due_amount, 2)
    ));
    s.push_str("  </cac:LegalMonetaryTotal>\n");
    s
}

pub fn line_xml(item: &Item, line_elem: &str, qty_elem: &str, currency: &str) -> String {
    let mut s = String::new();
    s.push_str(&format!("  <cac:{}>\n", line_elem));

    s.push_str(&format!("    <cbc:ID>{}</cbc:ID>\n", xml_escape(&item.id)));

    if let Some(note) = &item.note {
        s.push_str(&format!("    <cbc:Note>{}</cbc:Note>\n", xml_escape(note)));
    }

    let unit_code = &item.product.unit_code;
    s.push_str(&format!(
        "    <cbc:{} unitCode=\"{}\">{}</cbc:{}>\n",
        qty_elem,
        xml_escape(unit_code),
        to_decimal_string(item.quantity, 4),
        qty_elem
    ));

    // LineExtensionAmount = unit_price * qty - allowances + charges
    let mut line_ext = item.unit_price * item.quantity;
    if let Some(als) = &item.allowances {
        for a in als {
            line_ext -= a.amount;
        }
    }
    if let Some(chs) = &item.charges {
        for c in chs {
            line_ext += c.amount;
        }
    }
    use crate::utils::money::round_half_up;
    let line_ext = round_half_up(line_ext, 2);

    s.push_str(&format!(
        "    <cbc:LineExtensionAmount currencyID=\"{}\">{}</cbc:LineExtensionAmount>\n",
        xml_escape(currency),
        to_decimal_string(line_ext, 2)
    ));

    if let Some(reference) = &item.object_reference {
        s.push_str(&object_reference_xml(reference, "DocumentReference"));
    }

    // Line-level AllowanceCharge INSIDE Price
    // Correction: BG-27/28 belongs directly on the line; price discounts are separate.
    if let Some(als) = &item.allowances {
        for a in als {
            s.push_str("      <cac:AllowanceCharge>\n");
            s.push_str("        <cbc:ChargeIndicator>false</cbc:ChargeIndicator>\n");

            if let Some(rc) = &a.reason_code {
                s.push_str(&format!(
                    "        <cbc:AllowanceChargeReasonCode>{}</cbc:AllowanceChargeReasonCode>\n",
                    xml_escape(rc)
                ));
            }
            if let Some(r) = &a.reason {
                s.push_str(&format!(
                    "        <cbc:AllowanceChargeReason>{}</cbc:AllowanceChargeReason>\n",
                    xml_escape(r)
                ));
            }
            s.push_str(&format!(
                "        <cbc:Amount currencyID=\"{}\">{}</cbc:Amount>\n",
                xml_escape(currency),
                to_decimal_string(a.amount, 2)
            ));
            s.push_str("      </cac:AllowanceCharge>\n");
        }
    }
    if let Some(chs) = &item.charges {
        for c in chs {
            s.push_str("      <cac:AllowanceCharge>\n");
            s.push_str("        <cbc:ChargeIndicator>true</cbc:ChargeIndicator>\n");

            if let Some(rc) = &c.reason_code {
                s.push_str(&format!(
                    "        <cbc:AllowanceChargeReasonCode>{}</cbc:AllowanceChargeReasonCode>\n",
                    xml_escape(rc)
                ));
            }
            if let Some(r) = &c.reason {
                s.push_str(&format!(
                    "        <cbc:AllowanceChargeReason>{}</cbc:AllowanceChargeReason>\n",
                    xml_escape(r)
                ));
            }
            s.push_str(&format!(
                "        <cbc:Amount currencyID=\"{}\">{}</cbc:Amount>\n",
                xml_escape(currency),
                to_decimal_string(c.amount, 2)
            ));
            s.push_str("      </cac:AllowanceCharge>\n");
        }
    }

    // Item
    s.push_str("    <cac:Item>\n");
    s.push_str(&format!(
        "      <cbc:Name>{}</cbc:Name>\n",
        xml_escape(&item.product.name)
    ));
    if let Some(desc) = &item.product.description {
        s.push_str(&format!(
            "      <cbc:Description>{}</cbc:Description>\n",
            xml_escape(desc)
        ));
    }
    if let Some(sid) = &item.product.seller_assigned_id {
        s.push_str(&format!(
            "      <cac:SellersItemIdentification>\n        <cbc:ID>{}</cbc:ID>\n      </cac:SellersItemIdentification>\n",
            xml_escape(sid)
        ));
    }
    if let Some(bid) = &item.product.buyer_assigned_id {
        s.push_str(&format!(
            "      <cac:BuyersItemIdentification>\n        <cbc:ID>{}</cbc:ID>\n      </cac:BuyersItemIdentification>\n",
            xml_escape(bid)
        ));
    }
    s.push_str(&format!(
        "      <cac:ClassifiedTaxCategory>\n        <cbc:ID>{}</cbc:ID>\n{}        <cac:TaxScheme>\n          <cbc:ID>VAT</cbc:ID>\n        </cac:TaxScheme>\n      </cac:ClassifiedTaxCategory>\n",
        xml_escape(item.product.vat_category_code.as_code()),
        tax_percent_xml(item.product.vat_category_code, item.product.vat_rate_percent, "        ")
    ));
    s.push_str("    </cac:Item>\n");

    // Price
    s.push_str("    <cac:Price>\n");
    s.push_str(&format!(
        "      <cbc:PriceAmount currencyID=\"{}\">{}</cbc:PriceAmount>\n",
        xml_escape(currency),
        to_decimal_string(item.unit_price, item.unit_price.scale().max(2))
    ));

    s.push_str("    </cac:Price>\n");
    s.push_str(&format!("  </cac:{}>\n", line_elem));
    s
}

/// Determine if a type code makes this a CreditNote document.
pub fn is_credit_note(type_code: InvoiceType) -> bool {
    matches!(
        type_code,
        InvoiceType::Cancellation | InvoiceType::CreditNote
    )
}

pub fn object_reference_xml(
    reference: &crate::model::document::ObjectReference,
    tag: &str,
) -> String {
    let scheme = reference
        .scheme
        .as_ref()
        .map(|s| format!(" schemeID=\"{}\"", xml_escape(s)))
        .unwrap_or_default();
    format!("    <cac:{tag}><cbc:ID{scheme}>{}</cbc:ID><cbc:DocumentTypeCode>130</cbc:DocumentTypeCode></cac:{tag}>\n", xml_escape(&reference.id))
}

pub fn supporting_document_xml(document: &crate::model::document::SupportingDocument) -> String {
    let mut xml = format!(
        "  <cac:AdditionalDocumentReference><cbc:ID>{}</cbc:ID>",
        xml_escape(&document.id)
    );
    if let Some(description) = &document.description {
        xml.push_str(&format!(
            "<cbc:DocumentDescription>{}</cbc:DocumentDescription>",
            xml_escape(description)
        ));
    }
    if document.attachment.is_some() || document.uri.is_some() {
        xml.push_str("<cac:Attachment>");
        if let Some(a) = &document.attachment {
            xml.push_str(&format!("<cbc:EmbeddedDocumentBinaryObject mimeCode=\"{}\" filename=\"{}\">{}</cbc:EmbeddedDocumentBinaryObject>", xml_escape(&a.mime_code), xml_escape(&a.filename), xml_escape(&a.base64_data)));
        }
        if let Some(uri) = &document.uri {
            xml.push_str(&format!(
                "<cac:ExternalReference><cbc:URI>{}</cbc:URI></cac:ExternalReference>",
                xml_escape(uri)
            ));
        }
        xml.push_str("</cac:Attachment>");
    }
    xml.push_str("</cac:AdditionalDocumentReference>\n");
    xml
}
