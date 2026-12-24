//! VAT / tax model (BG-23 tax breakdown, BT-118..121).

use crate::error::ParseError;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// UNCL 5305 VAT category code. All seven EN16931-mandated codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TaxCategoryCode {
    /// Standard rate.
    S,
    /// Zero rated goods.
    Z,
    /// Exempt from tax.
    E,
    /// Reverse charge (VAT due by buyer).
    AE,
    /// Intra-community supply.
    IC,
    /// Free export item, tax not charged.
    G,
    /// Services outside scope of tax.
    O,
}

impl TaxCategoryCode {
    /// The UNCL 5305 string code as emitted in XML.
    pub fn as_code(&self) -> &'static str {
        match self {
            TaxCategoryCode::S => "S",
            TaxCategoryCode::Z => "Z",
            TaxCategoryCode::E => "E",
            TaxCategoryCode::AE => "AE",
            TaxCategoryCode::IC => "K",
            TaxCategoryCode::G => "G",
            TaxCategoryCode::O => "O",
        }
    }
}

impl fmt::Display for TaxCategoryCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_code())
    }
}

impl FromStr for TaxCategoryCode {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "S" => Ok(TaxCategoryCode::S),
            "Z" => Ok(TaxCategoryCode::Z),
            "E" => Ok(TaxCategoryCode::E),
            "AE" => Ok(TaxCategoryCode::AE),
            "K" | "IC" => Ok(TaxCategoryCode::IC),
            "G" => Ok(TaxCategoryCode::G),
            "O" => Ok(TaxCategoryCode::O),
            other => Err(ParseError::InvalidTaxCategory(other.to_string())),
        }
    }
}

/// BG-23 VAT breakdown — one entry per distinct (category, rate).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaxBreakdown {
    /// BT-118 VAT category code.
    pub category_code: TaxCategoryCode,
    /// BT-119 VAT rate percent (0 for AE/E/Z/G/O).
    pub rate_percent: Decimal,
    /// BT-116 tax basis amount.
    pub basis_amount: Decimal,
    /// BT-117 calculated VAT amount.
    pub calculated_amount: Decimal,
    /// BT-120 exemption reason text.
    pub exemption_reason: Option<String>,
    /// BT-121 exemption reason code.
    pub exemption_reason_code: Option<String>,
}
