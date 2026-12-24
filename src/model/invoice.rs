//! Invoice root model and document-level enums.

use crate::error::ParseError;
use crate::model::allowance::{Allowance, Charge};
use crate::model::item::Item;
use crate::model::party::TradeParty;
use crate::model::payment::{PaymentMeans, PaymentTerms};
use crate::model::tax::TaxBreakdown;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// ISO 4217 currency code (e.g. "EUR").
pub type CurrencyCode = String;

/// ZUGFeRD / Factur-X conformance profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZugferdProfile {
    Minimum,
    BasicWl,
    Basic,
    En16931,
    Extended,
    /// XRechnung CIUS (German B2G, XML-only — no PDF container).
    Xrechnung,
}

/// UNTDID 1001 document type code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InvoiceType {
    /// "380" standard commercial invoice.
    Invoice,
    /// "381" cancellation.
    Cancellation,
    /// "384" correction invoice.
    Correction,
    /// "389" self-billed invoice (credit note).
    CreditNote,
}

impl InvoiceType {
    /// The UNTDID 1001 string code.
    pub fn as_code(&self) -> &'static str {
        match self {
            InvoiceType::Invoice => "380",
            InvoiceType::Cancellation => "381",
            InvoiceType::Correction => "384",
            InvoiceType::CreditNote => "389",
        }
    }
}

impl FromStr for InvoiceType {
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "380" => Ok(InvoiceType::Invoice),
            "381" => Ok(InvoiceType::Cancellation),
            "384" => Ok(InvoiceType::Correction),
            "389" => Ok(InvoiceType::CreditNote),
            other => Err(ParseError::InvalidInvoiceType(other.to_string())),
        }
    }
}

/// Invoice header / document metadata (BT-1..BT-13, BT-22).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InvoiceHeader {
    /// BT-1 invoice number.
    pub id: String,
    /// BT-3 document type code.
    pub type_code: InvoiceType,
    /// BT-2 invoice issue date.
    pub issue_date: DateTime<Utc>,
    /// BT-9 payment due date (may also live in PaymentTerms).
    pub due_date: Option<DateTime<Utc>>,
    /// BT-72 actual delivery / tax point date.
    pub delivery_date: Option<DateTime<Utc>>,
    /// BT-80 delivery country, distinct from the buyer address.
    #[serde(default)]
    pub delivery_country_code: Option<String>,
    /// BT-5 invoice currency code.
    pub currency: CurrencyCode,
    /// BT-6 VAT accounting currency.
    pub tax_currency: Option<CurrencyCode>,
    /// BT-10 buyer reference (Leitweg-ID for XRechnung).
    pub buyer_reference: Option<String>,
    /// BT-13 purchase order reference.
    pub purchase_order_ref: Option<String>,
    /// BT-22 invoice note.
    pub note: Option<String>,
    /// BG-3 preceding invoice reference (BT-25, BT-26).
    #[serde(default)]
    pub preceding_invoice: Option<PrecedingInvoiceReference>,
}

/// BG-3 preceding invoice reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrecedingInvoiceReference {
    /// BT-25 preceding invoice number.
    pub id: String,
    /// BT-26 preceding invoice issue date.
    pub issue_date: Option<DateTime<Utc>>,
}

/// Full EN16931 invoice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Invoice {
    pub header: InvoiceHeader,
    /// BG-4 seller.
    pub seller: TradeParty,
    /// BG-7 buyer.
    pub buyer: TradeParty,
    /// BG-25 line items (empty for MINIMUM/BASICWL).
    pub lines: Vec<Item>,
    /// BG-23 VAT breakdown.
    pub tax_breakdowns: Vec<TaxBreakdown>,
    /// BG-20 document-level allowances.
    pub allowances: Option<Vec<Allowance>>,
    /// BG-21 document-level charges.
    pub charges: Option<Vec<Charge>>,
    /// BG-16 payment means.
    pub payment_means: Option<PaymentMeans>,
    /// Additional payment means, creditor reference, period and EXTENDED discounts.
    #[serde(default)]
    pub payment_details: crate::model::payment::PaymentDetails,
    /// BG-24 supporting documents (EN16931, EXTENDED and XRechnung CII; UBL).
    #[serde(default)]
    pub supporting_documents: Vec<crate::model::document::SupportingDocument>,
    /// BT-18 invoiced object identifier.
    #[serde(default)]
    pub object_reference: Option<crate::model::document::ObjectReference>,
    /// BT-20 / BT-9 payment terms.
    pub payment_terms: Option<PaymentTerms>,
    /// BT-113 paid amount.
    #[serde(default)]
    pub prepaid_amount: Option<Decimal>,
}
