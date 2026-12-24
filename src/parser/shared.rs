//! XML helper utilities shared by CII and UBL parsers.

use crate::error::ParseError;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use roxmltree::Node;
use rust_decimal::Decimal;
use std::str::FromStr;

/// Return the trimmed text content of a node, or `None` if absent / empty.
pub(crate) fn get_text(node: Node<'_, '_>) -> Option<String> {
    let t = node.text().unwrap_or("").trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

/// Return the trimmed value of a named attribute, or `None` if absent / empty.
pub(crate) fn get_attr<'a>(node: Node<'a, '_>, name: &str) -> Option<String> {
    node.attributes()
        .find(|a| a.name() == name)
        .map(|a| a.value().trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Parse the text content of `node` as a `Decimal`. Never goes through `f64`.
pub(crate) fn parse_decimal(node: Node<'_, '_>) -> Option<Decimal> {
    get_text(node).and_then(|s| Decimal::from_str(&s).ok())
}

/// Parse a CII date wrapper node.
///
/// Expects a child `DateTimeString` with `format="102"` and 8-digit `YYYYMMDD` text.
/// Returns a `DateTime<Utc>` at midnight UTC.
pub(crate) fn parse_cii_date(wrapper: Node<'_, '_>) -> Result<DateTime<Utc>, ParseError> {
    let dts = first_child_by_local_name(wrapper, "DateTimeString")
        .ok_or(ParseError::MissingElement("DateTimeString"))?;

    let fmt = get_attr(dts, "format").unwrap_or_default();
    if fmt != "102" {
        return Err(ParseError::UnsupportedDateFormat(fmt));
    }

    let raw =
        get_text(dts).ok_or_else(|| ParseError::MalformedDate("empty DateTimeString".into()))?;

    if raw.len() != 8 || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ParseError::MalformedDate(raw));
    }

    let year: i32 = raw[0..4]
        .parse()
        .map_err(|_| ParseError::MalformedDate(raw.clone()))?;
    let month: u32 = raw[4..6]
        .parse()
        .map_err(|_| ParseError::MalformedDate(raw.clone()))?;
    let day: u32 = raw[6..8]
        .parse()
        .map_err(|_| ParseError::MalformedDate(raw.clone()))?;

    NaiveDate::from_ymd_opt(year, month, day)
        .ok_or_else(|| ParseError::MalformedDate(raw.clone()))
        .map(|d| Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap()))
}

/// Return the first direct child whose **local name** (namespace prefix stripped) matches.
pub(crate) fn first_child_by_local_name<'a, 'input>(
    parent: Node<'a, 'input>,
    local: &str,
) -> Option<Node<'a, 'input>> {
    parent
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == local)
}

/// Collect all direct children whose local name matches.
pub(crate) fn children_by_local_name<'a, 'input>(
    parent: Node<'a, 'input>,
    local: &str,
) -> Vec<Node<'a, 'input>> {
    parent
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == local)
        .collect()
}

/// First `SpecifiedTradePaymentTerms` without `ApplicableTradePaymentDiscountTerms`.
pub(crate) fn plain_payment_terms<'a, 'input>(
    settlement: Node<'a, 'input>,
) -> Option<Node<'a, 'input>> {
    children_by_local_name(settlement, "SpecifiedTradePaymentTerms")
        .into_iter()
        .find(|pt| first_child_by_local_name(*pt, "ApplicableTradePaymentDiscountTerms").is_none())
}

/// Descend one level: `parent / child_local / grandchild_local`.
pub(crate) fn child_text(parent: Node<'_, '_>, child_local: &str) -> Option<String> {
    first_child_by_local_name(parent, child_local).and_then(get_text)
}

/// `parent / child / grandchild` text.
pub(crate) fn grandchild_text(
    parent: Node<'_, '_>,
    child_local: &str,
    grandchild_local: &str,
) -> Option<String> {
    first_child_by_local_name(parent, child_local)
        .and_then(|c| first_child_by_local_name(c, grandchild_local))
        .and_then(get_text)
}

// roxmltree 0.21 matches unqualified lookup strings by local name alone.
// Invoice and Schematron attributes here must remain in no namespace.
pub(crate) fn unqualified_attribute<'a>(
    node: roxmltree::Node<'a, '_>,
    name: &str,
) -> Option<&'a str> {
    node.attributes()
        .find(|attribute| attribute.namespace().is_none() && attribute.name() == name)
        .map(|attribute| attribute.value())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cii_date_requires_eight_ascii_digits() {
        for raw in ["202é123", "202a1231", "+0261231", "20260230", "2026123"] {
            let xml = format!("<Date><DateTimeString format=\"102\">{raw}</DateTimeString></Date>");
            let doc = roxmltree::Document::parse(&xml).unwrap();
            assert!(matches!(
                parse_cii_date(doc.root_element()),
                Err(ParseError::MalformedDate(_))
            ));
        }
        let doc = roxmltree::Document::parse(
            "<Date><DateTimeString format=\"102\">20261231</DateTimeString></Date>",
        )
        .unwrap();
        assert_eq!(
            parse_cii_date(doc.root_element())
                .unwrap()
                .format("%Y%m%d")
                .to_string(),
            "20261231"
        );
    }
}
