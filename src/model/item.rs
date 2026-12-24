//! Invoice line items (BG-25) and product (BG-31).

use crate::model::tax::TaxCategoryCode;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// BG-31 product / article.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Product {
    /// BT-153 item name.
    pub name: String,
    /// BT-154 item description.
    pub description: Option<String>,
    /// BT-155 seller-assigned item identifier.
    pub seller_assigned_id: Option<String>,
    /// BT-156 buyer-assigned item identifier.
    pub buyer_assigned_id: Option<String>,
    /// BT-130 quantity unit code (UN/ECE Rec 20, e.g. "C62").
    pub unit_code: String,
    /// BT-151 VAT category code.
    pub vat_category_code: TaxCategoryCode,
    /// BT-152 VAT rate percent.
    pub vat_rate_percent: Decimal,
}

/// BG-27 line-level allowance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineAllowance {
    pub amount: Decimal,
    pub reason: Option<String>,
    pub reason_code: Option<String>,
}

/// BG-28 line-level charge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineCharge {
    pub amount: Decimal,
    pub reason: Option<String>,
    pub reason_code: Option<String>,
}

/// EXTENDED-only sub-line item (display-only; does not drive totals).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubLineItem {
    pub id: String,
    pub product: Product,
    pub quantity: Decimal,
    pub unit_price: Decimal,
}

/// BG-25 invoice line item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// BT-126 line identifier.
    pub id: String,
    /// BT-128 line object identifier.
    #[serde(default)]
    pub object_reference: Option<crate::model::document::ObjectReference>,
    /// BG-31 product details.
    pub product: Product,
    /// BT-129 invoiced quantity.
    pub quantity: Decimal,
    /// BT-146 net unit price.
    pub unit_price: Decimal,
    /// BG-27 line-level allowances.
    pub allowances: Option<Vec<LineAllowance>>,
    /// BG-28 line-level charges.
    pub charges: Option<Vec<LineCharge>>,
    /// BT-127 line note.
    pub note: Option<String>,
    /// EXTENDED profile only; ignored by others.
    pub sub_items: Option<Vec<SubLineItem>>,
}
