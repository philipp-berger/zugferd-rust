//! UBL 2.1 parser — `parse_ubl_xml(&str) -> Result<Invoice, ParseError>`.

use crate::error::ParseError;
use crate::model::allowance::{Allowance, Charge};
use crate::model::invoice::{Invoice, InvoiceHeader, InvoiceType, PrecedingInvoiceReference};
use crate::model::item::{Item, LineAllowance, LineCharge, Product};
use crate::model::party::{ElectronicAddress, PostalAddress, TradeParty};
use crate::model::payment::{PaymentMeans, PaymentTerms};
use crate::model::tax::{TaxBreakdown, TaxCategoryCode};
use crate::parser::shared::unqualified_attribute;
use chrono::{NaiveDate, TimeZone, Utc};
use roxmltree::{Document, Node};
use rust_decimal::Decimal;
use std::str::FromStr;

// ── namespace constants ──────────────────────────────────────────────────────
const NS_CBC: &str = "urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2";
const NS_CAC: &str = "urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2";

// ── tiny helpers ─────────────────────────────────────────────────────────────

fn child_text<'a>(node: Node<'a, '_>, local: &str, ns: &str) -> Option<&'a str> {
    node.children()
        .find(|n| {
            n.is_element() && n.tag_name().name() == local && n.tag_name().namespace() == Some(ns)
        })
        .and_then(|n| n.text())
}

fn parse_decimal(s: &str) -> Result<Decimal, ParseError> {
    Decimal::from_str(s.trim()).map_err(|_| ParseError::InvalidDecimal(s.to_string()))
}

fn parse_date(s: &str) -> Result<chrono::DateTime<Utc>, ParseError> {
    // Accept YYYY-MM-DD (UBL) — slice first 10 chars defensively.
    let date_str = s
        .trim()
        .get(..10)
        .ok_or_else(|| ParseError::MalformedDate(s.to_owned()))?;
    let nd = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
        .map_err(|_| ParseError::MalformedDate(s.to_string()))?;
    Ok(Utc.from_utc_datetime(&nd.and_hms_opt(0, 0, 0).unwrap()))
}

/// Find a direct cac: child by local name.
fn cac_child<'a>(node: Node<'a, '_>, local: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|n| {
        n.is_element() && n.tag_name().name() == local && n.tag_name().namespace() == Some(NS_CAC)
    })
}

/// Find a direct cbc: child by local name.
fn cbc_child<'a>(node: Node<'a, '_>, local: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|n| {
        n.is_element() && n.tag_name().name() == local && n.tag_name().namespace() == Some(NS_CBC)
    })
}

/// Collect all direct children with a given (local, ns).
fn children_ns<'a>(node: Node<'a, '_>, local: &str, ns: &str) -> Vec<Node<'a, 'a>> {
    node.children()
        .filter(|n| {
            n.is_element() && n.tag_name().name() == local && n.tag_name().namespace() == Some(ns)
        })
        .collect()
}

// ── party ────────────────────────────────────────────────────────────────────

fn parse_party(wrapper: Node) -> Result<TradeParty, ParseError> {
    let party = cac_child(wrapper, "Party").ok_or(ParseError::MissingElement("Party"))?;

    // ElectronicAddress / EndpointID
    let electronic_address = cbc_child(party, "EndpointID").map(|n| {
        let scheme = unqualified_attribute(n, "schemeID").map(|s| s.to_string());
        ElectronicAddress {
            value: n.text().unwrap_or("").to_string(),
            scheme,
        }
    });

    // PartyName
    let party_name_node =
        cac_child(party, "PartyName").ok_or(ParseError::MissingElement("PartyName"))?;
    let name = child_text(party_name_node, "Name", NS_CBC)
        .ok_or(ParseError::MissingElement("PartyName/Name"))?
        .to_string();

    // PostalAddress
    let addr_node =
        cac_child(party, "PostalAddress").ok_or(ParseError::MissingElement("PostalAddress"))?;
    let street = child_text(addr_node, "StreetName", NS_CBC)
        .unwrap_or("")
        .to_string();
    let additional_street =
        child_text(addr_node, "AdditionalStreetName", NS_CBC).map(|s| s.to_string());
    let city = child_text(addr_node, "CityName", NS_CBC)
        .unwrap_or("")
        .to_string();
    let zip = child_text(addr_node, "PostalZone", NS_CBC)
        .unwrap_or("")
        .to_string();
    let country_code = cac_child(addr_node, "Country")
        .and_then(|c| child_text(c, "IdentificationCode", NS_CBC))
        .unwrap_or("")
        .to_string();

    // PartyTaxScheme — pick the one where TaxScheme/ID == "VAT"
    let vat_id = children_ns(party, "PartyTaxScheme", NS_CAC)
        .into_iter()
        .find(|pts| {
            cac_child(*pts, "TaxScheme").and_then(|ts| child_text(ts, "ID", NS_CBC)) == Some("VAT")
        })
        .and_then(|pts| child_text(pts, "CompanyID", NS_CBC))
        .map(|s| s.to_string());

    // PartyLegalEntity
    let legal_registration_id = cac_child(party, "PartyLegalEntity")
        .and_then(|le| child_text(le, "CompanyID", NS_CBC))
        .map(|s| s.to_string());

    Ok(TradeParty {
        trading_name: None,
        description: None,
        tax_registration_id: None,
        name,
        address: PostalAddress {
            street,
            additional_street,
            third_line: cac_child(addr_node, "AddressLine")
                .and_then(|a| child_text(a, "Line", NS_CBC))
                .map(str::to_owned),
            city,
            zip,
            country_code,
            country_subdivision: None,
        },
        vat_id,
        legal_registration_id,
        legal_registration_scheme: cac_child(party, "PartyLegalEntity")
            .and_then(|p| cbc_child(p, "CompanyID"))
            .and_then(|id| unqualified_attribute(id, "schemeID"))
            .map(str::to_owned),
        contact: None,
        electronic_address,
        bank_details: None,
    })
}

fn parse_object_reference(
    node: Node,
) -> Result<crate::model::document::ObjectReference, ParseError> {
    let id = cbc_child(node, "ID").ok_or(ParseError::MissingField("DocumentReference/ID"))?;
    Ok(crate::model::document::ObjectReference {
        id: id
            .text()
            .ok_or(ParseError::MissingField("DocumentReference/ID"))?
            .to_owned(),
        scheme: unqualified_attribute(id, "schemeID").map(str::to_owned),
    })
}

fn parse_supporting_document(
    node: Node,
) -> Result<crate::model::document::SupportingDocument, ParseError> {
    let attachment_node = cac_child(node, "Attachment");
    let attachment = attachment_node
        .and_then(|a| cbc_child(a, "EmbeddedDocumentBinaryObject"))
        .map(|a| {
            Ok::<_, ParseError>(crate::model::document::EmbeddedDocument {
                base64_data: a.text().unwrap_or("").to_owned(),
                mime_code: unqualified_attribute(a, "mimeCode")
                    .ok_or(ParseError::MissingField(
                        "EmbeddedDocumentBinaryObject/@mimeCode",
                    ))?
                    .to_owned(),
                filename: unqualified_attribute(a, "filename")
                    .ok_or(ParseError::MissingField(
                        "EmbeddedDocumentBinaryObject/@filename",
                    ))?
                    .to_owned(),
            })
        })
        .transpose()?;
    Ok(crate::model::document::SupportingDocument {
        id: child_text(node, "ID", NS_CBC)
            .ok_or(ParseError::MissingField("SupportingDocument/ID"))?
            .to_owned(),
        description: child_text(node, "DocumentDescription", NS_CBC).map(str::to_owned),
        uri: attachment_node
            .and_then(|a| cac_child(a, "ExternalReference"))
            .and_then(|a| child_text(a, "URI", NS_CBC))
            .map(str::to_owned),
        attachment,
    })
}

// ── payment means ─────────────────────────────────────────────────────────────

fn parse_payment_means(node: Node) -> Result<PaymentMeans, ParseError> {
    let type_code = child_text(node, "PaymentMeansCode", NS_CBC)
        .unwrap_or("")
        .to_string();
    let payment_reference = child_text(node, "PaymentID", NS_CBC).map(|s| s.to_string());

    let (payee_iban, payee_bic) = if let Some(pfa) = cac_child(node, "PayeeFinancialAccount") {
        let iban = child_text(pfa, "ID", NS_CBC).map(|s| s.to_string());
        let bic = cac_child(pfa, "FinancialInstitutionBranch")
            .and_then(|fib| child_text(fib, "ID", NS_CBC))
            .map(|s| s.to_string());
        (iban, bic)
    } else {
        (None, None)
    };

    Ok(PaymentMeans {
        type_code,
        payee_iban,
        payee_bic,
        payee_account_name: cac_child(node, "PayeeFinancialAccount")
            .and_then(|a| child_text(a, "Name", NS_CBC))
            .map(str::to_owned),
        payment_reference,
    })
}

// ── tax total ────────────────────────────────────────────────────────────────

fn parse_tax_total(node: Node) -> Result<Vec<TaxBreakdown>, ParseError> {
    let mut breakdowns = Vec::new();
    for sub in children_ns(node, "TaxSubtotal", NS_CAC) {
        let taxable_amount = child_text(sub, "TaxableAmount", NS_CBC)
            .map(parse_decimal)
            .transpose()?
            .unwrap_or(Decimal::ZERO);
        let tax_amount = child_text(sub, "TaxAmount", NS_CBC)
            .map(parse_decimal)
            .transpose()?
            .unwrap_or(Decimal::ZERO);

        let (cat_code, rate_pct) = if let Some(tc) = cac_child(sub, "TaxCategory") {
            let code_str = child_text(tc, "ID", NS_CBC).unwrap_or("S");
            let code = TaxCategoryCode::from_str(code_str)?;
            let pct = child_text(tc, "Percent", NS_CBC)
                .map(parse_decimal)
                .transpose()?
                .unwrap_or(Decimal::ZERO);
            (code, pct)
        } else {
            (TaxCategoryCode::S, Decimal::ZERO)
        };

        breakdowns.push(TaxBreakdown {
            category_code: cat_code,
            rate_percent: rate_pct,
            basis_amount: taxable_amount,
            calculated_amount: tax_amount,
            exemption_reason: cac_child(sub, "TaxCategory")
                .and_then(|tc| child_text(tc, "TaxExemptionReason", NS_CBC))
                .map(str::to_owned),
            exemption_reason_code: cac_child(sub, "TaxCategory")
                .and_then(|tc| child_text(tc, "TaxExemptionReasonCode", NS_CBC))
                .map(str::to_owned),
        });
    }
    Ok(breakdowns)
}

// ── document-level AllowanceCharge ──────────────────────────────────────────

fn parse_doc_allowance_charges(root: Node) -> (Vec<Allowance>, Vec<Charge>) {
    let mut allowances = Vec::new();
    let mut charges = Vec::new();

    for ac in children_ns(root, "AllowanceCharge", NS_CAC) {
        let is_charge = child_text(ac, "ChargeIndicator", NS_CBC)
            .map(|s| s.trim() == "true")
            .unwrap_or(false);
        let reason = child_text(ac, "AllowanceChargeReason", NS_CBC).map(|s| s.to_string());
        let reason_code =
            child_text(ac, "AllowanceChargeReasonCode", NS_CBC).map(|s| s.to_string());
        let amount = child_text(ac, "Amount", NS_CBC)
            .and_then(|s| parse_decimal(s).ok())
            .unwrap_or(Decimal::ZERO);
        let base_amount = child_text(ac, "BaseAmount", NS_CBC).and_then(|s| parse_decimal(s).ok());
        let is_percent = child_text(ac, "MultiplierFactorNumeric", NS_CBC).map(|_| true);

        let (tax_category_code, tax_rate_percent) = if let Some(tc) = cac_child(ac, "TaxCategory") {
            let code = child_text(tc, "ID", NS_CBC).and_then(|s| TaxCategoryCode::from_str(s).ok());
            let pct = child_text(tc, "Percent", NS_CBC).and_then(|s| parse_decimal(s).ok());
            (code, pct)
        } else {
            (None, None)
        };

        if is_charge {
            charges.push(Charge {
                amount,
                is_percent,
                base_amount,
                reason,
                reason_code,
                tax_category_code,
                tax_rate_percent,
            });
        } else {
            allowances.push(Allowance {
                amount,
                is_percent,
                base_amount,
                reason,
                reason_code,
                tax_category_code,
                tax_rate_percent,
            });
        }
    }

    (allowances, charges)
}

// ── line items ────────────────────────────────────────────────────────────────

fn parse_line(line_node: Node, qty_elem: &str) -> Result<Item, ParseError> {
    let id = child_text(line_node, "ID", NS_CBC)
        .unwrap_or("")
        .to_string();
    let note = child_text(line_node, "Note", NS_CBC).map(|s| s.to_string());

    let qty_node = cbc_child(line_node, qty_elem);
    let quantity = qty_node
        .and_then(|n| n.text())
        .map(parse_decimal)
        .transpose()?
        .unwrap_or(Decimal::ONE);
    let unit_code = qty_node
        .and_then(|n| unqualified_attribute(n, "unitCode"))
        .unwrap_or("C62")
        .to_string();

    // Price comes from PriceAmount; still reject a malformed LineExtensionAmount.
    child_text(line_node, "LineExtensionAmount", NS_CBC)
        .map(parse_decimal)
        .transpose()?;

    // Item
    let item_node = cac_child(line_node, "Item").ok_or(ParseError::MissingElement("Item"))?;
    let product_name = child_text(item_node, "Name", NS_CBC)
        .unwrap_or("")
        .to_string();
    let product_description = child_text(item_node, "Description", NS_CBC).map(|s| s.to_string());
    let seller_assigned_id = cac_child(item_node, "SellersItemIdentification")
        .and_then(|n| child_text(n, "ID", NS_CBC))
        .map(|s| s.to_string());
    let buyer_assigned_id = cac_child(item_node, "BuyersItemIdentification")
        .and_then(|n| child_text(n, "ID", NS_CBC))
        .map(|s| s.to_string());

    let (vat_category_code, vat_rate_percent) =
        if let Some(ctc) = cac_child(item_node, "ClassifiedTaxCategory") {
            let code = child_text(ctc, "ID", NS_CBC)
                .map(TaxCategoryCode::from_str)
                .transpose()?
                .unwrap_or(TaxCategoryCode::S);
            let pct = child_text(ctc, "Percent", NS_CBC)
                .map(parse_decimal)
                .transpose()?
                .unwrap_or(Decimal::ZERO);
            (code, pct)
        } else {
            (TaxCategoryCode::S, Decimal::ZERO)
        };

    // Price + line-level AllowanceCharge (INSIDE Price)
    let price_node = cac_child(line_node, "Price");
    let unit_price = price_node
        .as_ref()
        .and_then(|p| child_text(*p, "PriceAmount", NS_CBC))
        .map(parse_decimal)
        .transpose()?
        .ok_or(ParseError::MissingElement("Price/PriceAmount"))?; // fallback
    let basis = price_node
        .and_then(|p| child_text(p, "BaseQuantity", NS_CBC))
        .map(parse_decimal)
        .transpose()?
        .unwrap_or(Decimal::ONE);
    if basis <= Decimal::ZERO {
        return Err(ParseError::InvalidDecimal(
            "BaseQuantity must be positive".into(),
        ));
    }
    let unit_price = unit_price.checked_div(basis).ok_or_else(|| {
        ParseError::InvalidDecimal(
            "net unit price divided by BaseQuantity is not representable".into(),
        )
    })?;

    let (mut line_allowances, mut line_charges) = (Vec::new(), Vec::new());
    {
        for ac in children_ns(line_node, "AllowanceCharge", NS_CAC) {
            let indicator = child_text(ac, "ChargeIndicator", NS_CBC).ok_or(
                ParseError::MissingElement("AllowanceCharge/ChargeIndicator"),
            )?;
            let is_charge = match indicator.trim() {
                "true" | "1" => true,
                "false" | "0" => false,
                other => return Err(ParseError::InvalidBoolean(other.to_owned())),
            };
            let reason = child_text(ac, "AllowanceChargeReason", NS_CBC).map(|s| s.to_string());
            let reason_code =
                child_text(ac, "AllowanceChargeReasonCode", NS_CBC).map(|s| s.to_string());
            let amount = child_text(ac, "Amount", NS_CBC)
                .and_then(|s| parse_decimal(s).ok())
                .unwrap_or(Decimal::ZERO);
            if is_charge {
                line_charges.push(LineCharge {
                    amount,
                    reason,
                    reason_code,
                });
            } else {
                line_allowances.push(LineAllowance {
                    amount,
                    reason,
                    reason_code,
                });
            }
        }
    }

    Ok(Item {
        object_reference: children_ns(line_node, "DocumentReference", NS_CAC)
            .into_iter()
            .find(|n| child_text(*n, "DocumentTypeCode", NS_CBC) == Some("130"))
            .map(parse_object_reference)
            .transpose()?,
        id,
        product: Product {
            name: product_name,
            description: product_description,
            seller_assigned_id,
            buyer_assigned_id,
            unit_code,
            vat_category_code,
            vat_rate_percent,
        },
        quantity,
        unit_price,
        allowances: if line_allowances.is_empty() {
            None
        } else {
            Some(line_allowances)
        },
        charges: if line_charges.is_empty() {
            None
        } else {
            Some(line_charges)
        },
        note,
        sub_items: None,
    })
}

// ── public entry point ────────────────────────────────────────────────────────

/// Parse a UBL 2.1 Invoice or CreditNote XML string into an [`Invoice`].
pub fn parse_ubl_xml(xml: &str) -> Result<Invoice, ParseError> {
    let doc = Document::parse(xml).map_err(|e| ParseError::MalformedXml(e.to_string()))?;
    parse_ubl_root(doc.root_element())
}

/// [`parse_ubl_xml`] on an already parsed root element.
pub(crate) fn parse_ubl_root(root: Node<'_, '_>) -> Result<Invoice, ParseError> {
    let root_local = root.tag_name().name();

    let is_credit = match root_local {
        "Invoice" => false,
        "CreditNote" => true,
        _ => return Err(ParseError::MissingRoot),
    };

    let (type_code_elem, line_elem, qty_elem) = if is_credit {
        ("CreditNoteTypeCode", "CreditNoteLine", "CreditedQuantity")
    } else {
        ("InvoiceTypeCode", "InvoiceLine", "InvoicedQuantity")
    };

    // Header fields
    let id = child_text(root, "ID", NS_CBC)
        .ok_or(ParseError::MissingElement("ID"))?
        .to_string();

    let type_code_str =
        child_text(root, type_code_elem, NS_CBC).unwrap_or(if is_credit { "381" } else { "380" });
    let type_code = if is_credit {
        InvoiceType::CreditNote
    } else {
        InvoiceType::from_str(type_code_str)?
    };

    let issue_date = child_text(root, "IssueDate", NS_CBC)
        .ok_or(ParseError::MissingElement("IssueDate"))
        .and_then(parse_date)?;

    let due_date = child_text(root, "DueDate", NS_CBC)
        .or_else(|| {
            children_ns(root, "PaymentTerms", NS_CAC)
                .into_iter()
                .find_map(|p| child_text(p, "PaymentDueDate", NS_CBC))
        })
        .map(parse_date)
        .transpose()?;

    let currency = child_text(root, "DocumentCurrencyCode", NS_CBC)
        .filter(|s| !s.trim().is_empty())
        .ok_or(ParseError::MissingElement("DocumentCurrencyCode"))?
        .to_string();

    let tax_currency = child_text(root, "TaxCurrencyCode", NS_CBC).map(|s| s.to_string());

    let buyer_reference = child_text(root, "BuyerReference", NS_CBC).and_then(|s| {
        if s == "Leitweg-Id nicht angegeben" {
            None
        } else {
            Some(s.to_string())
        }
    });

    let purchase_order_ref = cac_child(root, "OrderReference")
        .and_then(|or| child_text(or, "ID", NS_CBC))
        .map(|s| s.to_string());

    let note = child_text(root, "Note", NS_CBC).map(|s| s.to_string());

    // BG-3 preceding invoice
    let preceding_invoice = cac_child(root, "BillingReference")
        .and_then(|br| cac_child(br, "InvoiceDocumentReference"))
        .and_then(|doc| {
            Some(PrecedingInvoiceReference {
                id: child_text(doc, "ID", NS_CBC)?.to_string(),
                issue_date: child_text(doc, "IssueDate", NS_CBC).and_then(|d| parse_date(d).ok()),
            })
        });

    // Delivery date
    let delivery_date = cac_child(root, "Delivery")
        .and_then(|d| child_text(d, "ActualDeliveryDate", NS_CBC))
        .map(parse_date)
        .transpose()?;

    // Parties
    let supplier_wrapper = cac_child(root, "AccountingSupplierParty")
        .ok_or(ParseError::MissingElement("AccountingSupplierParty"))?;
    let seller = parse_party(supplier_wrapper)?;

    let customer_wrapper = cac_child(root, "AccountingCustomerParty")
        .ok_or(ParseError::MissingElement("AccountingCustomerParty"))?;
    let buyer = parse_party(customer_wrapper)?;

    // PaymentMeans (first occurrence)
    let mut means = children_ns(root, "PaymentMeans", NS_CAC)
        .into_iter()
        .map(parse_payment_means)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter();
    let payment_means = means.next();
    let supplier = cac_child(root, "AccountingSupplierParty").and_then(|p| cac_child(p, "Party"));
    let creditor_reference = supplier.and_then(|p| {
        children_ns(p, "PartyIdentification", NS_CAC)
            .into_iter()
            .find_map(|id| {
                cbc_child(id, "ID")
                    .filter(|id| unqualified_attribute(*id, "schemeID") == Some("SEPA"))
                    .and_then(|id| id.text())
                    .map(str::to_owned)
            })
    });
    let billing_period = cac_child(root, "InvoicePeriod")
        .map(|p| {
            Ok::<_, ParseError>(crate::model::payment::BillingPeriod {
                start: child_text(p, "StartDate", NS_CBC)
                    .map(parse_date)
                    .transpose()?,
                end: child_text(p, "EndDate", NS_CBC)
                    .map(parse_date)
                    .transpose()?,
            })
        })
        .transpose()?;
    let payment_details = crate::model::payment::PaymentDetails {
        additional_means: means.collect(),
        creditor_reference,
        billing_period,
        cash_discounts: Vec::new(),
    };

    // PaymentTerms
    let payment_terms = cac_child(root, "PaymentTerms").map(|pt| {
        let description = child_text(pt, "Note", NS_CBC).map(|s| s.to_string());
        PaymentTerms {
            description,
            due_date: None,
        }
    });

    // Document-level AllowanceCharge (before TaxTotal in XSD)
    let (allowances_vec, charges_vec) = parse_doc_allowance_charges(root);
    let allowances = if allowances_vec.is_empty() {
        None
    } else {
        Some(allowances_vec)
    };
    let charges = if charges_vec.is_empty() {
        None
    } else {
        Some(charges_vec)
    };

    // TaxTotal (first only)
    let tax_breakdowns = cac_child(root, "TaxTotal")
        .map(parse_tax_total)
        .transpose()?
        .unwrap_or_default();

    // Lines
    let mut lines = Vec::new();
    for line_node in children_ns(root, line_elem, NS_CAC) {
        lines.push(parse_line(line_node, qty_elem)?);
    }

    let mut supporting_documents = Vec::new();
    let mut object_reference = None;
    for reference in children_ns(root, "AdditionalDocumentReference", NS_CAC) {
        if child_text(reference, "DocumentTypeCode", NS_CBC) == Some("130") {
            if object_reference.is_some() {
                return Err(ParseError::MissingField("at most one BT-18 reference"));
            }
            object_reference = Some(parse_object_reference(reference)?);
        } else {
            supporting_documents.push(parse_supporting_document(reference)?);
        }
    }

    Ok(Invoice {
        prepaid_amount: None,
        supporting_documents,
        object_reference,
        payment_details,
        header: InvoiceHeader {
            preceding_invoice,
            delivery_country_code: cac_child(root, "Delivery")
                .and_then(|d| cac_child(d, "DeliveryLocation"))
                .and_then(|l| cac_child(l, "Address"))
                .and_then(|a| cac_child(a, "Country"))
                .and_then(|c| child_text(c, "IdentificationCode", NS_CBC))
                .map(str::to_owned),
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
        },
        seller,
        buyer,
        lines,
        tax_breakdowns,
        allowances,
        charges,
        payment_means,
        payment_terms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespace_attributes_do_not_override_ubl_values() {
        let source = include_str!("../../tests/golden/ubl/invoice.xml");
        for (attributes, expected_scheme, expected_unit) in [
            ("e:schemeID=\"wrong\" schemeID=\"EM\"", Some("EM"), "KGM"),
            ("e:schemeID=\"wrong\"", None, "C62"),
        ] {
            let unit = if expected_scheme.is_some() {
                "e:unitCode=\"wrong\" unitCode=\"KGM\""
            } else {
                "e:unitCode=\"wrong\""
            };
            let xml = source.replacen("<cac:Party>", &format!("<cac:Party><cbc:EndpointID xmlns:e=\"urn:extension\" {attributes}>seller@example.org</cbc:EndpointID>"), 1)
                .replace("unitCode=\"C62\"", &format!("xmlns:e=\"urn:extension\" {unit}"));
            let invoice = parse_ubl_xml(&xml).unwrap();
            assert_eq!(
                invoice.seller.electronic_address.unwrap().scheme.as_deref(),
                expected_scheme
            );
            assert_eq!(invoice.lines[0].product.unit_code, expected_unit);
        }
    }
}
