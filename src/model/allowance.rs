//! Document-level allowances (BG-20) and charges (BG-21).

use crate::model::tax::TaxCategoryCode;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// BG-20 document-level allowance (reduces invoice total).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Allowance {
    /// Actual amount of the allowance.
    pub amount: Decimal,
    /// If true, `amount` is computed as a percentage of `base_amount`.
    pub is_percent: Option<bool>,
    /// Base amount for percentage calculation.
    pub base_amount: Option<Decimal>,
    /// Free-text reason.
    pub reason: Option<String>,
    /// UNCL 5189 reason code.
    pub reason_code: Option<String>,
    /// VAT category code applicable to this allowance.
    pub tax_category_code: Option<TaxCategoryCode>,
    /// VAT rate percent applicable to this allowance.
    pub tax_rate_percent: Option<Decimal>,
}

/// BG-21 document-level charge (increases invoice total).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Charge {
    /// Actual amount of the charge.
    pub amount: Decimal,
    /// If true, `amount` is computed as a percentage of `base_amount`.
    pub is_percent: Option<bool>,
    /// Base amount for percentage calculation.
    pub base_amount: Option<Decimal>,
    /// Free-text reason.
    pub reason: Option<String>,
    /// UNCL 7161 reason code.
    pub reason_code: Option<String>,
    /// VAT category code applicable to this charge.
    pub tax_category_code: Option<TaxCategoryCode>,
    /// VAT rate percent applicable to this charge.
    pub tax_rate_percent: Option<Decimal>,
}
