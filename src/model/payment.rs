//! Payment means (BG-16) and payment terms (BT-20 / BT-9).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// UNTDID 4461 payment means type code (e.g. "30" credit transfer, "58" SEPA).
pub type PaymentMeansTypeCode = String;

/// BG-16 payment means.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaymentMeans {
    /// BT-81 payment means type code.
    pub type_code: PaymentMeansTypeCode,
    /// BT-84 payee IBAN.
    pub payee_iban: Option<String>,
    /// BT-86 payee BIC / SWIFT.
    pub payee_bic: Option<String>,
    /// BT-85 payee account name.
    pub payee_account_name: Option<String>,
    /// BT-83 remittance information / payment reference.
    pub payment_reference: Option<String>,
}

/// BT-20 / BT-9 payment terms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaymentTerms {
    /// BT-20 free-text payment terms description.
    pub description: Option<String>,
    /// BT-9 payment due date.
    pub due_date: Option<DateTime<Utc>>,
}

/// Additional settlement information. The first payment means remains in
/// `Invoice::payment_means`; subsequent entries retain document order here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PaymentDetails {
    #[serde(default)]
    pub additional_means: Vec<PaymentMeans>,
    pub creditor_reference: Option<String>,
    pub billing_period: Option<BillingPeriod>,
    /// Structured discounts are CII EXTENDED-only; other serializers omit them.
    #[serde(default)]
    pub cash_discounts: Vec<CashDiscount>,
}

/// BG-14 invoicing period, including credit notes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BillingPeriod {
    pub start: Option<DateTime<Utc>>,
    pub end: Option<DateTime<Utc>>,
}

/// CII EXTENDED cash-discount terms, separate from the invoice due date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CashDiscount {
    pub due_date: Option<DateTime<Utc>>,
    pub basis_date: Option<DateTime<Utc>>,
    pub basis_period: Option<rust_decimal::Decimal>,
    pub basis_period_unit: Option<String>,
    pub basis_amount: Option<rust_decimal::Decimal>,
    pub percent: Option<rust_decimal::Decimal>,
    pub amount: Option<rust_decimal::Decimal>,
}
