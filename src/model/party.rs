//! Trade party model (BG-4 seller / BG-7 buyer).

use serde::{Deserialize, Serialize};

/// BG-5 / BG-8 postal address.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostalAddress {
    /// BT-35 / BT-50 street address line 1.
    pub street: String,
    /// BT-36 / BT-51 additional street line.
    pub additional_street: Option<String>,
    /// BT-162 / BT-164 third address line.
    #[serde(default)]
    pub third_line: Option<String>,
    /// BT-37 / BT-52 city.
    pub city: String,
    /// BT-38 / BT-53 postal code.
    pub zip: String,
    /// BT-40 / BT-55 ISO 3166-1 alpha-2 country code.
    pub country_code: String,
    /// BT-39 / BT-54 country subdivision.
    pub country_subdivision: Option<String>,
}

/// BG-6 / BG-9 contact person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    /// BT-41 / BT-56 contact name.
    pub name: Option<String>,
    /// BT-42 / BT-57 phone.
    pub phone: Option<String>,
    /// BT-43 / BT-58 email.
    pub email: Option<String>,
}

/// Seller payee bank details.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BankDetails {
    /// IBAN of payee account.
    pub iban: String,
    /// BIC / SWIFT code.
    pub bic: Option<String>,
    /// Account holder name.
    pub account_name: Option<String>,
}

/// BT-34 / BT-49 electronic address (endpoint). Scheme is an EAS code (default "EM").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElectronicAddress {
    pub value: String,
    pub scheme: Option<String>,
}

/// BG-4 seller / BG-7 buyer trade party.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeParty {
    /// BT-27 / BT-44 party name.
    pub name: String,
    /// BT-28 / BT-45 trading name.
    #[serde(default)]
    pub trading_name: Option<String>,
    /// BT-33 seller additional legal information.
    #[serde(default)]
    pub description: Option<String>,
    /// BG-5 / BG-8 postal address.
    pub address: PostalAddress,
    /// BT-31 / BT-48 VAT identification number.
    pub vat_id: Option<String>,
    /// BT-30 / BT-47 legal registration identifier.
    pub legal_registration_id: Option<String>,
    /// Scheme for `legal_registration_id` (e.g. "0002").
    pub legal_registration_scheme: Option<String>,
    /// BT-32 tax registration identifier (CII schemeID "FC").
    #[serde(default)]
    pub tax_registration_id: Option<String>,
    /// BG-6 / BG-9 contact person.
    pub contact: Option<Contact>,
    /// BT-34 / BT-49 electronic address.
    pub electronic_address: Option<ElectronicAddress>,
    /// Payee bank details (seller only, used for PaymentMeans).
    pub bank_details: Option<BankDetails>,
}
