//! CII lines section parser (BG-25 invoice lines).

use crate::error::ParseError;
use crate::model::invoice::ZugferdProfile;
use crate::model::item::{Item, LineAllowance, LineCharge, Product, SubLineItem};
use crate::model::tax::TaxCategoryCode;
use crate::parser::shared::{
    child_text, children_by_local_name, first_child_by_local_name, get_attr, parse_decimal,
};
use roxmltree::Node;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::str::FromStr;

pub(crate) fn parse_lines(
    trx: Node<'_, '_>,
    profile: ZugferdProfile,
) -> Result<Vec<Item>, ParseError> {
    let raw_lines = children_by_local_name(trx, "IncludedSupplyChainTradeLineItem");

    let is_extended = profile == ZugferdProfile::Extended;

    if is_extended {
        parse_extended_lines(raw_lines)
    } else {
        raw_lines.iter().map(|n| parse_single_line(*n)).collect()
    }
}

fn parse_single_line(node: Node<'_, '_>) -> Result<Item, ParseError> {
    // BT-126 line id
    let id = first_child_by_local_name(node, "AssociatedDocumentLineDocument")
        .and_then(|d| child_text(d, "LineID"))
        .ok_or(ParseError::MissingField("LineID"))?;

    // Note on line
    let note = first_child_by_local_name(node, "AssociatedDocumentLineDocument")
        .and_then(|d| child_text(d, "IncludedNote"))
        .or_else(|| {
            first_child_by_local_name(node, "AssociatedDocumentLineDocument").and_then(|d| {
                first_child_by_local_name(d, "IncludedNote").and_then(|n| child_text(n, "Content"))
            })
        });

    // BG-31 product
    let product_node = first_child_by_local_name(node, "SpecifiedTradeProduct")
        .ok_or(ParseError::MissingField("SpecifiedTradeProduct"))?;
    let name = child_text(product_node, "Name")
        .ok_or(ParseError::MissingField("SpecifiedTradeProduct/Name"))?;
    let description = child_text(product_node, "Description");

    // BT-146 unit price
    let agreement = first_child_by_local_name(node, "SpecifiedLineTradeAgreement")
        .ok_or(ParseError::MissingField("SpecifiedLineTradeAgreement"))?;
    let price_node = first_child_by_local_name(agreement, "NetPriceProductTradePrice")
        .ok_or(ParseError::MissingField("NetPriceProductTradePrice"))?;
    let unit_price = first_child_by_local_name(price_node, "ChargeAmount")
        .and_then(parse_decimal)
        .ok_or(ParseError::MissingField("ChargeAmount"))?;

    let basis = first_child_by_local_name(price_node, "BasisQuantity")
        .map(|n| {
            parse_decimal(n)
                .ok_or_else(|| ParseError::InvalidDecimal(n.text().unwrap_or("").into()))
        })
        .transpose()?
        .unwrap_or(Decimal::ONE);
    if basis <= Decimal::ZERO {
        return Err(ParseError::InvalidDecimal(
            "BasisQuantity must be positive".into(),
        ));
    }
    let unit_price = unit_price.checked_div(basis).ok_or_else(|| {
        ParseError::InvalidDecimal(
            "net unit price divided by BasisQuantity is not representable".into(),
        )
    })?;

    // BT-129 quantity + BT-130 unit code
    let delivery = first_child_by_local_name(node, "SpecifiedLineTradeDelivery")
        .ok_or(ParseError::MissingField("SpecifiedLineTradeDelivery"))?;
    let qty_node = first_child_by_local_name(delivery, "BilledQuantity")
        .ok_or(ParseError::MissingField("BilledQuantity"))?;
    let quantity =
        parse_decimal(qty_node).ok_or(ParseError::MissingField("BilledQuantity text"))?;
    let unit_code = get_attr(qty_node, "unitCode")
        .ok_or(ParseError::MissingField("BilledQuantity/@unitCode"))?;

    // BT-151/152 VAT from SpecifiedLineTradeSettlement/ApplicableTradeTax[0]
    let line_settlement = first_child_by_local_name(node, "SpecifiedLineTradeSettlement")
        .ok_or(ParseError::MissingField("SpecifiedLineTradeSettlement"))?;
    let (vat_category_code, vat_rate_percent) = parse_line_vat(line_settlement)?;

    let mut allowances = Vec::new();
    let mut charges = Vec::new();
    for ac in children_by_local_name(line_settlement, "SpecifiedTradeAllowanceCharge") {
        let amount = first_child_by_local_name(ac, "ActualAmount")
            .and_then(parse_decimal)
            .ok_or(ParseError::MissingField("LineAllowanceCharge/ActualAmount"))?;
        let reason = child_text(ac, "Reason");
        let reason_code = child_text(ac, "ReasonCode");
        let charge = first_child_by_local_name(ac, "ChargeIndicator")
            .and_then(|n| child_text(n, "Indicator"))
            .is_some_and(|v| v == "true" || v == "1");
        if charge {
            charges.push(LineCharge {
                amount,
                reason,
                reason_code,
            });
        } else {
            allowances.push(LineAllowance {
                amount,
                reason,
                reason_code,
            });
        }
    }

    let product = Product {
        name,
        description,
        seller_assigned_id: child_text(product_node, "SellerAssignedID"),
        buyer_assigned_id: child_text(product_node, "BuyerAssignedID"),
        unit_code,
        vat_category_code,
        vat_rate_percent,
    };

    let mut references = children_by_local_name(line_settlement, "AdditionalReferencedDocument")
        .into_iter()
        .filter(|node| child_text(*node, "TypeCode").as_deref() == Some("130"));
    let object_reference = references
        .next()
        .map(crate::parser::sections::references::object_reference)
        .transpose()?;
    if references.next().is_some() {
        return Err(ParseError::DuplicateField("BT-128 line object reference"));
    }

    Ok(Item {
        object_reference,
        id,
        product,
        quantity,
        unit_price,
        allowances: (!allowances.is_empty()).then_some(allowances),
        charges: (!charges.is_empty()).then_some(charges),
        note,
        sub_items: None,
    })
}

fn parse_line_vat(line_settlement: Node<'_, '_>) -> Result<(TaxCategoryCode, Decimal), ParseError> {
    let tax = first_child_by_local_name(line_settlement, "ApplicableTradeTax")
        .ok_or(ParseError::MissingField("ApplicableTradeTax"))?;

    let cat_str = child_text(tax, "CategoryCode")
        .ok_or(ParseError::MissingField("ApplicableTradeTax/CategoryCode"))?;
    let category = TaxCategoryCode::from_str(&cat_str)?;

    let rate = first_child_by_local_name(tax, "RateApplicablePercent")
        .and_then(parse_decimal)
        .unwrap_or(Decimal::ZERO);

    Ok((category, rate))
}

/// EXTENDED: split lines with ParentLineID (sub-lines) from parents.
/// Sub-lines are siblings; re-attach them to parent.sub_items by matching id.
fn parse_extended_lines(raw: Vec<Node<'_, '_>>) -> Result<Vec<Item>, ParseError> {
    // Separate parents and subs
    let mut parents: Vec<Item> = Vec::new();
    let mut subs: HashMap<String, Vec<SubLineItem>> = HashMap::new();

    for node in &raw {
        let assoc = first_child_by_local_name(*node, "AssociatedDocumentLineDocument");
        let parent_id = assoc.and_then(|d| child_text(d, "ParentLineID"));

        if let Some(pid) = parent_id {
            // This is a sub-line
            let sub = parse_sub_line(*node)?;
            subs.entry(pid).or_default().push(sub);
        } else {
            parents.push(parse_single_line(*node)?);
        }
    }

    // Attach subs to parents
    for item in &mut parents {
        if let Some(sub_list) = subs.remove(&item.id) {
            item.sub_items = Some(sub_list);
        }
    }

    // Any leftover subs have no matching parent
    if let Some((orphan_id, _)) = subs.into_iter().next() {
        return Err(ParseError::MissingParentLine(orphan_id));
    }

    Ok(parents)
}

fn parse_sub_line(node: Node<'_, '_>) -> Result<SubLineItem, ParseError> {
    let assoc = first_child_by_local_name(node, "AssociatedDocumentLineDocument");
    let id = assoc
        .and_then(|d| child_text(d, "LineID"))
        .ok_or(ParseError::MissingField("SubLine/LineID"))?;

    let product_node = first_child_by_local_name(node, "SpecifiedTradeProduct")
        .ok_or(ParseError::MissingField("SpecifiedTradeProduct"))?;
    let name = child_text(product_node, "Name")
        .ok_or(ParseError::MissingField("SpecifiedTradeProduct/Name"))?;
    let description = child_text(product_node, "Description");

    let agreement = first_child_by_local_name(node, "SpecifiedLineTradeAgreement")
        .ok_or(ParseError::MissingField("SpecifiedLineTradeAgreement"))?;
    let price_node = first_child_by_local_name(agreement, "NetPriceProductTradePrice")
        .ok_or(ParseError::MissingField("NetPriceProductTradePrice"))?;
    let unit_price = first_child_by_local_name(price_node, "ChargeAmount")
        .and_then(parse_decimal)
        .ok_or(ParseError::MissingField("ChargeAmount"))?;

    let delivery = first_child_by_local_name(node, "SpecifiedLineTradeDelivery")
        .ok_or(ParseError::MissingField("SpecifiedLineTradeDelivery"))?;
    let qty_node = first_child_by_local_name(delivery, "BilledQuantity")
        .ok_or(ParseError::MissingField("BilledQuantity"))?;
    let quantity =
        parse_decimal(qty_node).ok_or(ParseError::MissingField("BilledQuantity text"))?;
    let unit_code = get_attr(qty_node, "unitCode")
        .ok_or(ParseError::MissingField("BilledQuantity/@unitCode"))?;

    let line_settlement = first_child_by_local_name(node, "SpecifiedLineTradeSettlement")
        .ok_or(ParseError::MissingField("SpecifiedLineTradeSettlement"))?;
    let (vat_category_code, vat_rate_percent) = parse_line_vat(line_settlement)?;

    let product = Product {
        name,
        description,
        seller_assigned_id: child_text(product_node, "SellerAssignedID"),
        buyer_assigned_id: child_text(product_node, "BuyerAssignedID"),
        unit_code,
        vat_category_code,
        vat_rate_percent,
    };

    Ok(SubLineItem {
        id,
        product,
        quantity,
        unit_price,
    })
}
