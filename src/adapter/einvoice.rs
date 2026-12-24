//! Java backend-einvoice adapter.
//!
//! Provides [`generate_einvoice`] (DTO→Invoice→CII XML) and
//! [`embed_cii_xml_into_pdf`] (wraps [`crate::pdf::embed_xml`] with ZUGFeRD defaults).

use crate::error::EmbedError;
use crate::model::invoice::{
    Invoice, InvoiceHeader, InvoiceType, PrecedingInvoiceReference, ZugferdProfile,
};
use crate::model::item::{Item, Product};
use crate::model::party::{Contact, ElectronicAddress, PostalAddress, TradeParty};
use crate::model::payment::{BillingPeriod, PaymentDetails, PaymentMeans, PaymentTerms};
use crate::model::tax::{TaxBreakdown, TaxCategoryCode};
use crate::pdf::embedder::{embed_xml, EmbedOptions};
use crate::serializer::cii::serialize_to_xml;
use crate::serializer::cii_xrechnung::serialize_cii_xrechnung;
use crate::utils::money::{compute_totals, round_half_up, LineInput};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use rust_decimal::Decimal;
use std::str::FromStr;

// ── DTOs ─────────────────────────────────────────────────────────────────────

/// Seller or buyer party for the einvoice adapter.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EinvoiceSellerBuyer {
    pub name: String,
    pub vat_id: Option<String>,
    /// BT-32 tax registration id (Steuernummer, CII schemeID "FC"). The
    /// identifier a §19 Kleinunternehmer carries in place of a VAT id, required
    /// by EN 16931 BR-E-2 for a category "E" seller. Absent for most callers.
    #[serde(default)]
    pub tax_registration_id: Option<String>,
    pub street: String,
    pub zip: String,
    pub city: String,
    pub country: String,
    /// Seller IBAN — used to build PaymentMeans (typeCode "30").
    pub iban: Option<String>,
    pub bic: Option<String>,
    /// BT-39 / BT-54 country subdivision.
    #[serde(default)]
    pub country_subdivision: Option<String>,
    /// BT-28 / BT-45 trading name.
    #[serde(default)]
    pub trading_name: Option<String>,
    /// BT-30 / BT-47 legal registration identifier, emitted without a scheme.
    #[serde(default)]
    pub legal_registration_id: Option<String>,
    /// BT-33 seller additional legal information.
    #[serde(default)]
    pub additional_legal_info: Option<String>,
    /// BT-34 / BT-49 electronic address, emitted with schemeID "EM" (email).
    #[serde(default)]
    pub electronic_address: Option<String>,
    /// BT-41 / BT-56 contact name.
    #[serde(default)]
    pub contact_name: Option<String>,
    /// BT-43 / BT-58 contact email.
    #[serde(default)]
    pub contact_email: Option<String>,
}

/// A single line item for the einvoice adapter.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EinvoiceLine {
    pub name: String,
    /// Decimal string, e.g. `"1"` or `"2.5"`.
    pub quantity: String,
    /// UN/ECE Rec 20 unit code, e.g. `"C62"`.
    pub unit_code: String,
    /// Net unit price as decimal string, e.g. `"1100.00"`.
    pub unit_price_net: String,
    /// VAT rate percent as decimal string, e.g. `"19"` or `"0"`.
    pub vat_percent: String,
    /// UNCL 5305 VAT category code string, e.g. `"S"`, `"AE"` or `"E"`.
    pub vat_category: String,
    /// BT-120 VAT exemption reason text. EN 16931 BR-E-10 requires it for
    /// category `E`; optional otherwise. Applied to the line's tax breakdown.
    #[serde(default)]
    pub vat_exemption_reason: Option<String>,
}

/// Request DTO for [`generate_einvoice`].
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EinvoiceGenerateRequest {
    /// Profile name string. `"XRechnung"` / `"XRECHNUNG"` → Xrechnung;
    /// unknown → EN16931 default.
    pub profile: String,
    /// UNTDID 1001 document type code, e.g. `"380"` (commercial invoice) or
    /// `"389"` (self-billed invoice / Gutschrift). Absent → `"380"`, preserving
    /// the fee-invoice behaviour.
    #[serde(default)]
    pub invoice_type_code: Option<String>,
    pub invoice_number: String,
    /// ISO date string `"YYYY-MM-DD"`.
    pub issue_date: String,
    pub currency: String,
    pub seller: EinvoiceSellerBuyer,
    pub buyer: EinvoiceSellerBuyer,
    pub lines: Vec<EinvoiceLine>,
    /// Free-text payment terms (BT-20).
    pub payment_terms_text: Option<String>,
    /// BG-14 invoicing period; its end is also the delivery date (BT-72).
    #[serde(default)]
    pub service_period: Option<EinvoiceServicePeriod>,
    /// UNTDID 4461 payment means code (BT-81), emitted without an account.
    /// Absent → `"30"` with the seller IBAN.
    #[serde(default)]
    pub payment_means_code: Option<String>,
    /// The invoice total is already paid (BT-113 = BT-112, BT-115 = 0).
    #[serde(default)]
    pub prepaid_in_full: bool,
    /// BT-22 invoice note.
    #[serde(default)]
    pub note: Option<String>,
    /// BG-3 preceding invoice reference.
    #[serde(default)]
    pub preceding_invoice: Option<EinvoicePrecedingInvoice>,
    /// Actual delivery date, independent of the optional service period.
    #[serde(default)]
    pub delivery_date: Option<String>,
}

/// BG-3 preceding invoice: BT-25 number, BT-26 ISO issue date `"YYYY-MM-DD"`.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EinvoicePrecedingInvoice {
    pub invoice_number: String,
    #[serde(default)]
    pub issue_date: Option<String>,
}

/// Service period as ISO dates `"YYYY-MM-DD"` (BT-73, BT-74).
#[derive(Debug, Clone, serde::Deserialize)]
pub struct EinvoiceServicePeriod {
    pub start: String,
    pub end: String,
}

/// Caller-supplied exemption data for one VAT category (BT-120 / BT-121).
#[derive(Debug, Clone)]
pub struct EinvoiceTaxExemption {
    pub category: TaxCategoryCode,
    pub reason: Option<String>,
    pub reason_code: Option<String>,
}

/// Optional caller data required by particular tax categories. No address or
/// legal identifier is inferred from unrelated fields.
#[derive(Debug, Clone, Default)]
pub struct EinvoiceOptions {
    pub exemptions: Vec<EinvoiceTaxExemption>,
    pub seller_legal_registration_id: Option<String>,
    pub seller_legal_registration_scheme: Option<String>,
    pub delivery_country_code: Option<String>,
}

/// Response from [`generate_einvoice`].
#[derive(Debug, Clone)]
pub struct EinvoiceGenerateResponse {
    /// CII XML serialized in the requested profile.
    pub cii_xml: String,
    /// CII XML serialized in XRechnung profile (always, regardless of requested profile).
    pub xrechnung_xml: String,
}

/// Response from [`embed_cii_xml_into_pdf`].
#[derive(Debug, Clone)]
pub struct EinvoiceEmbedResponse {
    /// Raw PDF bytes with the ZUGFeRD XML embedded.
    pub zugferd_pdf: Vec<u8>,
}

// ── Adapter errors ────────────────────────────────────────────────────────────

/// Errors produced by the einvoice adapter.
#[derive(Debug)]
pub enum AdapterError {
    /// A required decimal string could not be parsed.
    InvalidDecimal {
        field: &'static str,
        value: String,
    },
    /// The issue_date or delivery_date string could not be parsed as YYYY-MM-DD.
    InvalidDate(String),
    /// An exempt category requires caller-provided text or a code.
    MissingTaxExemption(TaxCategoryCode),
    /// More than one exemption was supplied for a category.
    DuplicateTaxExemption(TaxCategoryCode),
    /// A non-taxable category was given a nonzero rate.
    InvalidTaxRate(TaxCategoryCode),
    /// The invoice currency must not be empty.
    MissingCurrency,
    /// The supplied document type is not a supported UNTDID 1001 code.
    InvalidInvoiceType(String),
    /// Lines or explicit options disagree on a category exemption.
    ConflictingTaxExemption(TaxCategoryCode),
    MissingDeliveryCountry,
    MissingSellerIdentifier,
    /// Embedding the XML into a PDF failed.
    Embed(EmbedError),
}

impl std::fmt::Display for AdapterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdapterError::InvalidDecimal { field, value } => {
                write!(f, "invalid decimal for field '{field}': {value:?}")
            }
            AdapterError::InvalidDate(s) => write!(f, "invalid date (expected YYYY-MM-DD): {s:?}"),
            AdapterError::MissingTaxExemption(c) => {
                write!(f, "VAT category {c} requires an exemption reason or code")
            }
            AdapterError::DuplicateTaxExemption(c) => {
                write!(f, "duplicate exemption for VAT category {c}")
            }
            AdapterError::InvalidTaxRate(c) => write!(f, "VAT category {c} requires a zero rate"),
            AdapterError::MissingDeliveryCountry => {
                write!(f, "VAT category K requires a delivery country")
            }
            AdapterError::MissingSellerIdentifier => {
                write!(f, "VAT category O requires a seller legal identifier")
            }
            AdapterError::InvalidInvoiceType(code) => {
                write!(f, "invalid invoice_type_code: {code:?}")
            }
            AdapterError::ConflictingTaxExemption(category) => {
                write!(f, "conflicting exemption for VAT category {category}")
            }
            AdapterError::MissingCurrency => write!(f, "invoice currency is required"),
            AdapterError::Embed(e) => write!(f, "embed error: {e}"),
        }
    }
}

impl std::error::Error for AdapterError {}

// ── Profile resolution ────────────────────────────────────────────────────────

fn resolve_profile(profile_str: &str) -> ZugferdProfile {
    match profile_str.to_uppercase().as_str() {
        "XRECHNUNG" => ZugferdProfile::Xrechnung,
        "EXTENDED" => ZugferdProfile::Extended,
        "BASIC" => ZugferdProfile::Basic,
        "BASICWL" | "BASIC WL" | "BASIC_WL" => ZugferdProfile::BasicWl,
        "MINIMUM" => ZugferdProfile::Minimum,
        "EN16931" | "EN 16931" | "EN_16931" => ZugferdProfile::En16931,
        _ => ZugferdProfile::En16931,
    }
}

// ── VAT category resolution ───────────────────────────────────────────────────

fn resolve_vat_category(cat: &str) -> TaxCategoryCode {
    match cat.to_uppercase().as_str() {
        "AE" => TaxCategoryCode::AE,
        "Z" => TaxCategoryCode::Z,
        "E" => TaxCategoryCode::E,
        "IC" | "K" => TaxCategoryCode::IC,
        "G" => TaxCategoryCode::G,
        "O" => TaxCategoryCode::O,
        _ => TaxCategoryCode::S, // "S" and unknown → S
    }
}

fn to_trade_party(party: &EinvoiceSellerBuyer) -> TradeParty {
    let contact =
        (party.contact_name.is_some() || party.contact_email.is_some()).then(|| Contact {
            name: party.contact_name.clone(),
            phone: None,
            email: party.contact_email.clone(),
        });
    TradeParty {
        name: party.name.clone(),
        trading_name: party.trading_name.clone(),
        description: party.additional_legal_info.clone(),
        address: PostalAddress {
            street: party.street.clone(),
            additional_street: None,
            third_line: None,
            city: party.city.clone(),
            zip: party.zip.clone(),
            country_code: party.country.clone(),
            country_subdivision: party.country_subdivision.clone(),
        },
        vat_id: party.vat_id.clone(),
        legal_registration_id: party.legal_registration_id.clone(),
        legal_registration_scheme: None,
        tax_registration_id: party.tax_registration_id.clone(),
        contact,
        electronic_address: party
            .electronic_address
            .as_ref()
            .map(|value| ElectronicAddress {
                value: value.clone(),
                scheme: Some("EM".to_string()),
            }),
        bank_details: None,
    }
}

// ── Core adapter ──────────────────────────────────────────────────────────────

fn parse_iso_date(value: &str) -> Result<DateTime<Utc>, AdapterError> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| AdapterError::InvalidDate(value.to_string()))
        .map(|d| Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap()))
}

/// Generate CII XML for the requested profile AND XRechnung from a single request DTO.
///
/// Mapping rules:
/// - Decimal strings are parsed immediately; a bad string returns [`AdapterError::InvalidDecimal`].
/// - Exempt categories require [`generate_einvoice_with_exemptions`] and caller-supplied reasons.
/// - `vat_category == "S"` (or unknown) → given rate used.
/// - `seller.iban` → `PaymentMeans { type_code: "30", payee_iban, payee_bic }`.
/// - `payment_terms_text` → `PaymentTerms.description`.
/// - `delivery_date` → `InvoiceHeader.delivery_date` (BT-72).
/// - Document totals are always computed from lines; any pre-computed totals in the
///   request are ignored (EN16931 BR-CO-10/14/15).
/// - Tax breakdowns are derived by grouping lines on `(category, rate)`.
pub fn generate_einvoice(
    req: EinvoiceGenerateRequest,
) -> Result<EinvoiceGenerateResponse, AdapterError> {
    generate_einvoice_with_exemptions(req, &[])
}

/// Generate invoices with explicit exemption data. No tax reason is inferred.
/// Exempt requests can supply a line reason or use this entry point.
pub fn generate_einvoice_with_exemptions(
    req: EinvoiceGenerateRequest,
    exemptions: &[EinvoiceTaxExemption],
) -> Result<EinvoiceGenerateResponse, AdapterError> {
    generate_einvoice_with_options(
        req,
        &EinvoiceOptions {
            exemptions: exemptions.to_vec(),
            ..Default::default()
        },
    )
}

/// Generate with caller-provided exemption, delivery and seller identity data.
pub fn generate_einvoice_with_options(
    req: EinvoiceGenerateRequest,
    options: &EinvoiceOptions,
) -> Result<EinvoiceGenerateResponse, AdapterError> {
    let mut supplied_exemptions = options.exemptions.clone();
    for line in &req.lines {
        if let Some(reason) = &line.vat_exemption_reason {
            let category = resolve_vat_category(&line.vat_category);
            if let Some(existing) = supplied_exemptions
                .iter_mut()
                .find(|e| e.category == category)
            {
                if existing
                    .reason
                    .as_ref()
                    .is_some_and(|value| value != reason)
                {
                    return Err(AdapterError::ConflictingTaxExemption(category));
                }
                existing.reason = Some(reason.clone());
            } else {
                supplied_exemptions.push(EinvoiceTaxExemption {
                    category,
                    reason: Some(reason.clone()),
                    reason_code: None,
                });
            }
        }
    }
    let exemptions = &supplied_exemptions;
    if req.currency.trim().is_empty() {
        return Err(AdapterError::MissingCurrency);
    }
    for (i, exemption) in exemptions.iter().enumerate() {
        if exemptions[..i]
            .iter()
            .any(|e| e.category == exemption.category)
        {
            return Err(AdapterError::DuplicateTaxExemption(exemption.category));
        }
    }
    let profile = resolve_profile(&req.profile);

    let type_code = req
        .invoice_type_code
        .as_deref()
        .map(InvoiceType::from_str)
        .transpose()
        .map_err(|_| AdapterError::InvalidInvoiceType(req.invoice_type_code.clone().unwrap()))?
        .unwrap_or(InvoiceType::Invoice);
    let preceding_invoice = req
        .preceding_invoice
        .as_ref()
        .map(|reference| {
            Ok::<_, AdapterError>(PrecedingInvoiceReference {
                id: reference.invoice_number.clone(),
                issue_date: reference
                    .issue_date
                    .as_deref()
                    .map(parse_iso_date)
                    .transpose()?,
            })
        })
        .transpose()?;
    let billing_period = req
        .service_period
        .as_ref()
        .map(|period| {
            Ok::<_, AdapterError>(BillingPeriod {
                start: Some(parse_iso_date(&period.start)?),
                end: Some(parse_iso_date(&period.end)?),
            })
        })
        .transpose()?;
    let issue_date = parse_iso_date(&req.issue_date)?;
    let delivery_date = req
        .delivery_date
        .as_deref()
        .map(parse_iso_date)
        .transpose()?
        .or_else(|| billing_period.as_ref().and_then(|period| period.end));

    // Parse lines
    struct ParsedLine {
        name: String,
        quantity: Decimal,
        unit_code: String,
        unit_price: Decimal,
        vat_rate: Decimal,
        vat_category: TaxCategoryCode,
    }

    let mut parsed_lines: Vec<ParsedLine> = Vec::with_capacity(req.lines.len());
    for l in &req.lines {
        let quantity =
            Decimal::from_str(&l.quantity).map_err(|_| AdapterError::InvalidDecimal {
                field: "quantity",
                value: l.quantity.clone(),
            })?;
        let unit_price =
            Decimal::from_str(&l.unit_price_net).map_err(|_| AdapterError::InvalidDecimal {
                field: "unit_price_net",
                value: l.unit_price_net.clone(),
            })?;
        let vat_category = resolve_vat_category(&l.vat_category);
        // AE: force rate 0 regardless of what was sent
        // Historical behavior above is replaced by validation: never alter caller tax rates.
        let vat_rate =
            Decimal::from_str(&l.vat_percent).map_err(|_| AdapterError::InvalidDecimal {
                field: "vat_percent",
                value: l.vat_percent.clone(),
            })?;
        if vat_category != TaxCategoryCode::S && !vat_rate.is_zero() {
            return Err(AdapterError::InvalidTaxRate(vat_category));
        }
        if matches!(
            vat_category,
            TaxCategoryCode::E
                | TaxCategoryCode::AE
                | TaxCategoryCode::IC
                | TaxCategoryCode::G
                | TaxCategoryCode::O
        ) {
            let exemption = exemptions.iter().find(|e| e.category == vat_category);
            if !exemption.is_some_and(|e| {
                [&e.reason, &e.reason_code]
                    .iter()
                    .any(|v| v.as_ref().is_some_and(|s| !s.trim().is_empty()))
            }) {
                return Err(AdapterError::MissingTaxExemption(vat_category));
            }
        }
        if vat_category == TaxCategoryCode::IC
            && options
                .delivery_country_code
                .as_ref()
                .is_none_or(|s| s.trim().is_empty())
        {
            return Err(AdapterError::MissingDeliveryCountry);
        }
        if vat_category == TaxCategoryCode::O
            && options
                .seller_legal_registration_id
                .as_ref()
                .or(req.seller.legal_registration_id.as_ref())
                .is_none_or(|s| s.trim().is_empty())
        {
            return Err(AdapterError::MissingSellerIdentifier);
        }
        parsed_lines.push(ParsedLine {
            name: l.name.clone(),
            quantity,
            unit_code: l.unit_code.clone(),
            unit_price,
            vat_rate,
            vat_category,
        });
    }

    // Compute totals
    let line_inputs: Vec<LineInput> = parsed_lines
        .iter()
        .map(|l| LineInput {
            unit_price: l.unit_price,
            quantity: l.quantity,
            vat_rate_percent: l.vat_rate,
            allowances: vec![],
            charges: vec![],
        })
        .collect();
    // totals computed here only to validate input; serializer recomputes from lines
    let totals = compute_totals(&line_inputs, &[], &[]);
    let prepaid_amount = req.prepaid_in_full.then_some(totals.grand_total);

    // Build tax breakdowns — group by (category, rate)
    use std::collections::BTreeMap;
    // key: (category_code_str, rate_4dp) → (basis_sum, rate, category)
    let mut tax_groups: BTreeMap<String, (Decimal, Decimal, TaxCategoryCode)> = BTreeMap::new();
    for pl in &parsed_lines {
        let line_net = round_half_up(pl.unit_price * pl.quantity, 2);
        let key = format!("{}_{:.4}", pl.vat_category.as_code(), pl.vat_rate);
        let entry = tax_groups
            .entry(key)
            .or_insert((Decimal::ZERO, pl.vat_rate, pl.vat_category));
        entry.0 += line_net;
    }

    let tax_breakdowns: Vec<TaxBreakdown> = tax_groups
        .values()
        .map(|(basis, rate, category)| {
            let calculated = round_half_up(*basis * *rate / Decimal::from(100), 2);
            let exemption = exemptions.iter().find(|e| e.category == *category);
            TaxBreakdown {
                category_code: *category,
                rate_percent: *rate,
                basis_amount: *basis,
                calculated_amount: calculated,
                exemption_reason: exemption.and_then(|e| e.reason.clone()),
                exemption_reason_code: exemption.and_then(|e| e.reason_code.clone()),
            }
        })
        .collect();

    // Build line items
    let items: Vec<Item> = parsed_lines
        .iter()
        .enumerate()
        .map(|(i, pl)| Item {
            object_reference: None,
            id: (i + 1).to_string(),
            product: Product {
                name: pl.name.clone(),
                description: None,
                seller_assigned_id: None,
                buyer_assigned_id: None,
                unit_code: pl.unit_code.clone(),
                vat_category_code: pl.vat_category,
                vat_rate_percent: pl.vat_rate,
            },
            quantity: pl.quantity,
            unit_price: pl.unit_price,
            allowances: None,
            charges: None,
            note: None,
            sub_items: None,
        })
        .collect();

    let mut seller = to_trade_party(&req.seller);
    if options.seller_legal_registration_id.is_some() {
        seller.legal_registration_id = options.seller_legal_registration_id.clone();
    }
    seller.legal_registration_scheme = options.seller_legal_registration_scheme.clone();
    let buyer = to_trade_party(&req.buyer);

    // Payment means — seller IBAN → typeCode "30"
    let payment_means = req.seller.iban.as_ref().map(|iban| PaymentMeans {
        type_code: "30".to_string(),
        payee_iban: Some(iban.clone()),
        payee_bic: req.seller.bic.clone(),
        payee_account_name: None,
        payment_reference: None,
    });

    let payment_means = match &req.payment_means_code {
        Some(code) => Some(PaymentMeans {
            type_code: code.clone(),
            payee_iban: None,
            payee_bic: None,
            payee_account_name: None,
            payment_reference: None,
        }),
        None => payment_means,
    };

    // Payment terms
    let payment_terms = req.payment_terms_text.as_ref().map(|text| PaymentTerms {
        description: Some(text.clone()),
        due_date: None,
    });

    // Store totals in the Invoice monetary summation fields via a synthetic
    // TaxBreakdown that already carries the computed amounts.
    // The serializer reads tax_breakdowns for the header settlement section.
    // We also need to surface totals — the serializer reads them from a helper.
    // Build the invoice with everything wired.
    let invoice = Invoice {
        supporting_documents: Vec::new(),
        object_reference: None,
        payment_details: PaymentDetails {
            billing_period,
            ..Default::default()
        },
        header: InvoiceHeader {
            delivery_country_code: options.delivery_country_code.clone(),
            id: req.invoice_number.clone(),
            type_code,
            issue_date,
            due_date: None,
            delivery_date,
            currency: req.currency.clone(),
            tax_currency: None,
            buyer_reference: None,
            purchase_order_ref: None,
            note: req.note.clone(),
            preceding_invoice,
        },
        seller,
        buyer,
        lines: items,
        tax_breakdowns,
        allowances: None,
        charges: None,
        payment_means,
        payment_terms,
        prepaid_amount,
    };

    let cii_xml = serialize_to_xml(&invoice, profile);
    let xrechnung_xml = serialize_cii_xrechnung(&invoice);

    Ok(EinvoiceGenerateResponse {
        cii_xml,
        xrechnung_xml,
    })
}

/// Embed a CII XML string into existing PDF bytes as a ZUGFeRD/Factur-X attachment.
///
/// Defaults: filename `"factur-x.xml"`, producer `"zugferd-rust"`, creator `"zugferd-rust"`,
/// profile `EN16931`. The caller may override any field via `opts`.
pub fn embed_cii_xml_into_pdf(
    pdf: &[u8],
    xml: &str,
    opts: Option<EmbedOptions>,
) -> Result<EinvoiceEmbedResponse, AdapterError> {
    let opts = opts.unwrap_or_else(|| EmbedOptions {
        filename: Some("factur-x.xml".to_string()),
        profile: Some(ZugferdProfile::En16931),
        conformance_level: None,
        producer: Some("zugferd-rust".to_string()),
        creator: Some("zugferd-rust".to_string()),
        document_type: None,
    });

    // Apply defaults for any None fields
    let opts = EmbedOptions {
        filename: Some(opts.filename.unwrap_or_else(|| "factur-x.xml".to_string())),
        profile: Some(opts.profile.unwrap_or(ZugferdProfile::En16931)),
        conformance_level: opts.conformance_level,
        producer: Some(opts.producer.unwrap_or_else(|| "zugferd-rust".to_string())),
        creator: Some(opts.creator.unwrap_or_else(|| "zugferd-rust".to_string())),
        document_type: opts.document_type,
    };

    let pdf_bytes = embed_xml(pdf, xml, opts).map_err(AdapterError::Embed)?;
    Ok(EinvoiceEmbedResponse {
        zugferd_pdf: pdf_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generate_einvoice(
        req: EinvoiceGenerateRequest,
    ) -> Result<EinvoiceGenerateResponse, AdapterError> {
        generate_einvoice_with_exemptions(
            req,
            &[EinvoiceTaxExemption {
                category: TaxCategoryCode::AE,
                reason: Some("Reverse Charge".into()),
                reason_code: None,
            }],
        )
    }

    #[test]
    fn exemption_categories_require_and_preserve_caller_data() {
        for (code, category) in [
            ("E", TaxCategoryCode::E),
            ("AE", TaxCategoryCode::AE),
            ("K", TaxCategoryCode::IC),
            ("G", TaxCategoryCode::G),
            ("O", TaxCategoryCode::O),
        ] {
            let mut line = ae_line();
            line.vat_category = code.into();
            let req = base_req("EN16931", line);
            assert!(matches!(
                super::generate_einvoice(req.clone()),
                Err(AdapterError::MissingTaxExemption(_))
            ));
            let response = generate_einvoice_with_options(
                req,
                &EinvoiceOptions {
                    exemptions: vec![EinvoiceTaxExemption {
                        category,
                        reason: Some("Caller & reason".into()),
                        reason_code: Some("VATEX-TEST".into()),
                    }],
                    seller_legal_registration_id: Some("HRB 123".into()),
                    delivery_country_code: Some("AT".into()),
                    ..Default::default()
                },
            )
            .unwrap();
            let parsed = crate::parse_cii_xml(&response.cii_xml, None).unwrap();
            assert_eq!(
                parsed.tax_breakdowns[0].exemption_reason.as_deref(),
                Some("Caller & reason")
            );
            assert_eq!(
                parsed.tax_breakdowns[0].exemption_reason_code.as_deref(),
                Some("VATEX-TEST")
            );
            assert!(response
                .cii_xml
                .contains(&format!("<ram:CategoryCode>{code}</ram:CategoryCode>")));
            if code == "O" {
                assert!(!response.cii_xml.contains("RateApplicablePercent"));
            }
        }
    }

    #[test]
    fn exemption_validation_and_mixed_tax_groups() {
        let mut req = base_req("EN16931", ae_line());
        req.lines[0].vat_percent = "19".into();
        assert!(matches!(
            generate_einvoice(req.clone()),
            Err(AdapterError::InvalidTaxRate(_))
        ));
        req.lines[0].vat_percent = "0".into();
        let blank = EinvoiceTaxExemption {
            category: TaxCategoryCode::AE,
            reason: Some("  ".into()),
            reason_code: None,
        };
        assert!(matches!(
            generate_einvoice_with_exemptions(req.clone(), &[blank]),
            Err(AdapterError::MissingTaxExemption(_))
        ));
        req.currency.clear();
        assert!(matches!(
            generate_einvoice(req.clone()),
            Err(AdapterError::MissingCurrency)
        ));
        req.currency = "EUR".into();
        req.lines.push(s_line_19());
        let xml = generate_einvoice(req).unwrap().cii_xml;
        let parsed = crate::parse_cii_xml(&xml, None).unwrap();
        assert_eq!(parsed.tax_breakdowns.len(), 2);
        assert_eq!(
            parsed
                .tax_breakdowns
                .iter()
                .map(|t| t.calculated_amount)
                .sum::<Decimal>(),
            Decimal::from(209)
        );
        let ubl = crate::serialize_to_ubl(&parsed).unwrap();
        let parsed_ubl = crate::parse_ubl_xml(&ubl).unwrap();
        assert_eq!(parsed_ubl.tax_breakdowns, parsed.tax_breakdowns);
    }

    fn seed_seller() -> EinvoiceSellerBuyer {
        EinvoiceSellerBuyer {
            tax_registration_id: None,
            country_subdivision: None,
            trading_name: None,
            legal_registration_id: None,
            additional_legal_info: None,
            electronic_address: None,
            contact_name: None,
            contact_email: None,
            name: "Muster Software GmbH".to_string(),
            vat_id: Some("DE111111125".to_string()),
            street: "Musterstrasse 1".to_string(),
            zip: "10117".to_string(),
            city: "Berlin".to_string(),
            country: "DE".to_string(),
            iban: Some("DE02120300000000202051".to_string()),
            bic: Some("BYLADEM1001".to_string()),
        }
    }

    fn seed_buyer() -> EinvoiceSellerBuyer {
        EinvoiceSellerBuyer {
            tax_registration_id: None,
            country_subdivision: None,
            trading_name: None,
            legal_registration_id: None,
            additional_legal_info: None,
            electronic_address: None,
            contact_name: None,
            contact_email: None,
            name: "Hotel Beispiel GmbH".to_string(),
            vat_id: Some("DE123456789".to_string()),
            street: "Hotelstrasse 15".to_string(),
            zip: "80333".to_string(),
            city: "Muenchen".to_string(),
            country: "DE".to_string(),
            iban: None,
            bic: None,
        }
    }

    fn ae_line() -> EinvoiceLine {
        EinvoiceLine {
            vat_exemption_reason: None,
            name: "Service Fees".to_string(),
            quantity: "1".to_string(),
            unit_code: "C62".to_string(),
            unit_price_net: "1100.00".to_string(),
            vat_percent: "0".to_string(),
            vat_category: "AE".to_string(),
        }
    }

    fn s_line_19() -> EinvoiceLine {
        EinvoiceLine {
            vat_exemption_reason: None,
            name: "Standard Service".to_string(),
            quantity: "1".to_string(),
            unit_code: "C62".to_string(),
            unit_price_net: "1100.00".to_string(),
            vat_percent: "19".to_string(),
            vat_category: "S".to_string(),
        }
    }

    fn base_req(profile: &str, line: EinvoiceLine) -> EinvoiceGenerateRequest {
        EinvoiceGenerateRequest {
            invoice_type_code: None,
            service_period: None,
            payment_means_code: None,
            note: None,
            preceding_invoice: None,
            prepaid_in_full: false,
            profile: profile.to_string(),
            invoice_number: "RE-2026-000123".to_string(),
            issue_date: "2026-06-08".to_string(),
            currency: "EUR".to_string(),
            seller: seed_seller(),
            buyer: seed_buyer(),
            lines: vec![line],
            payment_terms_text: None,
            delivery_date: None,
        }
    }

    #[test]
    fn ae_vat_zero_grand_total_equals_net() {
        let resp = generate_einvoice(base_req("EN16931", ae_line())).unwrap();
        assert!(
            resp.cii_xml
                .contains("<ram:CategoryCode>AE</ram:CategoryCode>"),
            "AE category missing"
        );
        assert!(
            resp.cii_xml
                .contains("<ram:CalculatedAmount>0.00</ram:CalculatedAmount>"),
            "AE calculated=0 missing"
        );
        assert!(
            resp.cii_xml
                .contains("<ram:GrandTotalAmount>1100.00</ram:GrandTotalAmount>"),
            "GrandTotal!=Net for AE"
        );
        assert!(
            resp.cii_xml.contains("Reverse Charge"),
            "exemption reason missing"
        );
    }

    #[test]
    fn s_19pct_vat_209() {
        let resp = generate_einvoice(base_req("EN16931", s_line_19())).unwrap();
        assert!(
            resp.cii_xml
                .contains("<ram:CalculatedAmount>209.00</ram:CalculatedAmount>"),
            "S 19% vat should be 209"
        );
        assert!(
            resp.cii_xml
                .contains("<ram:GrandTotalAmount>1309.00</ram:GrandTotalAmount>"),
            "grand total 1309 expected"
        );
    }

    #[test]
    fn payment_terms_emitted() {
        let mut req = base_req("EN16931", ae_line());
        req.payment_terms_text = Some("Zahlbar innerhalb 30 Tage".to_string());
        let resp = generate_einvoice(req).unwrap();
        assert!(
            resp.cii_xml.contains("Zahlbar innerhalb 30 Tage"),
            "payment_terms_text not emitted"
        );
    }

    #[test]
    fn delivery_date_fills_header_trade_delivery() {
        let mut req = base_req("EN16931", s_line_19());
        req.delivery_date = Some("2026-09-30".to_string());
        let resp = generate_einvoice(req).unwrap();
        for xml in [&resp.cii_xml, &resp.xrechnung_xml] {
            assert!(!xml.contains("<ram:ApplicableHeaderTradeDelivery/>"));
            assert!(
                xml.contains("<udt:DateTimeString format=\"102\">20260930</udt:DateTimeString>")
            );
        }
    }

    #[test]
    fn minimum_profile_omits_delivery_event() {
        let mut req = base_req("MINIMUM", s_line_19());
        req.delivery_date = Some("2026-09-30".to_string());
        let resp = generate_einvoice(req).unwrap();
        assert!(resp
            .cii_xml
            .contains("<ram:ApplicableHeaderTradeDelivery/>"));
        assert!(!resp.cii_xml.contains("ActualDeliverySupplyChainEvent"));
    }

    #[test]
    fn invalid_delivery_date_is_rejected() {
        let mut req = base_req("EN16931", s_line_19());
        req.delivery_date = Some("30.09.2026".to_string());
        assert!(matches!(
            generate_einvoice(req),
            Err(AdapterError::InvalidDate(_))
        ));
    }

    #[test]
    fn profile_routing_xrechnung() {
        let resp = generate_einvoice(base_req("XRechnung", ae_line())).unwrap();
        // cii_xml should be xrechnung profile
        assert!(
            resp.cii_xml.contains("xrechnung")
                || resp.cii_xml.contains("urn:cen.eu:en16931:2017#compliant"),
            "cii_xml should be xrechnung URN"
        );
    }

    #[test]
    fn profile_routing_unknown_defaults_en16931() {
        let resp = generate_einvoice(base_req("UNKNOWN_PROFILE", ae_line())).unwrap();
        assert!(
            resp.cii_xml.contains("urn:cen.eu:en16931:2017"),
            "unknown profile should default to EN16931 URN"
        );
    }

    #[test]
    fn xrechnung_xml_always_xrechnung() {
        // Even when profile=EN16931, xrechnung_xml must use xrechnung URN
        let resp = generate_einvoice(base_req("EN16931", ae_line())).unwrap();
        assert!(
            resp.xrechnung_xml.contains("xrechnung")
                || resp
                    .xrechnung_xml
                    .contains("urn:cen.eu:en16931:2017#compliant"),
            "xrechnung_xml must always be xrechnung profile"
        );
    }

    #[test]
    fn xrechnung_buyer_reference_fallback() {
        // No buyer_reference set → fallback text
        let resp = generate_einvoice(base_req("XRechnung", ae_line())).unwrap();
        assert!(
            resp.xrechnung_xml.contains("Leitweg-Id nicht angegeben"),
            "xrechnung should have BuyerReference fallback"
        );
    }

    #[test]
    fn seller_iban_becomes_payment_means_30() {
        let resp = generate_einvoice(base_req("EN16931", ae_line())).unwrap();
        assert!(
            resp.cii_xml.contains("<ram:TypeCode>30</ram:TypeCode>"),
            "typeCode 30 missing"
        );
        assert!(
            resp.cii_xml.contains("DE02120300000000202051"),
            "IBAN missing"
        );
        assert!(resp.cii_xml.contains("BYLADEM1001"), "BIC missing");
    }

    #[test]
    fn invalid_decimal_returns_error() {
        let mut req = base_req("EN16931", ae_line());
        req.lines[0].unit_price_net = "not-a-number".to_string();
        assert!(generate_einvoice(req).is_err());
    }

    #[test]
    fn invalid_date_returns_error() {
        let mut req = base_req("EN16931", ae_line());
        req.issue_date = "not-a-date".to_string();
        assert!(generate_einvoice(req).is_err());
    }
}
