//! # zugferd
//!
//! Pure-Rust ZUGFeRD 2.x / Factur-X + XRechnung e-invoice library: generate,
//! embed (PDF/A-3b), parse, and validate (XSD + EN16931 Schematron).
//!
//! Rust port of `@nexenio/zugferd-ts`.
//!
//! The default `validation` feature enables XML schema, Schematron and external
//! validation and requires system libxml2. Disable default features to generate,
//! parse and embed invoices without libxml2; PDF/A validation remains available.

pub mod error;
pub mod model;
pub mod profile_urns;
pub mod utils;

pub mod adapter;
pub mod parser;
pub mod pdf;
pub mod pdfa;
pub mod receiver;
pub mod serializer;
#[cfg(feature = "validation")]
pub mod validator;

// ── Error types ───────────────────────────────────────────────────────────────
pub use error::{EmbedError, ExtractError, ParseError, SerializeError, ValidationError};

// ── Model ─────────────────────────────────────────────────────────────────────
pub use model::allowance::{Allowance, Charge};
pub use model::document::{EmbeddedDocument, ObjectReference, SupportingDocument};
pub use model::invoice::{CurrencyCode, Invoice, InvoiceHeader, InvoiceType, ZugferdProfile};
pub use model::item::{Item, LineAllowance, LineCharge, Product, SubLineItem};
pub use model::party::{BankDetails, Contact, ElectronicAddress, PostalAddress, TradeParty};
pub use model::payment::{
    BillingPeriod, CashDiscount, PaymentDetails, PaymentMeans, PaymentMeansTypeCode, PaymentTerms,
};
pub use model::tax::{TaxBreakdown, TaxCategoryCode};

// ── Utils ─────────────────────────────────────────────────────────────────────
pub use utils::money::{compute_totals, round_half_up, to_decimal_string, Totals};

// ── Serializer ────────────────────────────────────────────────────────────────
pub use serializer::cii::serialize_to_xml;
pub use serializer::cii_xrechnung::serialize_cii_xrechnung;
pub use serializer::ubl::serialize_to_ubl;

// ── Parser ────────────────────────────────────────────────────────────────────
pub use parser::cii::parse_cii_xml;
pub use parser::ubl::parse_ubl_xml;
pub use profile_urns::{profile_urn, reverse_profile_urn};

// ── Receiver ─────────────────────────────────────────────────────────────────
pub use receiver::{
    detect_xml_syntax, parse_invoice_xml, receive_invoice, EinvoiceSyntax, ReceiverInput,
};

// ── PDF ───────────────────────────────────────────────────────────────────────
pub use pdf::embedder::{embed_xml, EmbedOptions};
pub use pdf::extract::extract_xml;

// ── PDF/A validator ───────────────────────────────────────────────────────────
pub use pdfa::{
    validate_pdf_a, PdfaIssue, PdfaSeverity, PdfaValidationResult, RuleDescriptor, RULES,
};

// ── XML validator ─────────────────────────────────────────────────────────────
#[cfg(feature = "validation")]
pub use validator::{
    summarize, validate_cii_xsd, validate_cii_xsd_version, validate_en16931_schematron,
    validate_ubl_xml, validate_xml, CiiSchemaVersion, ValidateXmlOptions, ValidationIssue,
    ValidationResult, ValidationSeverity, ValidationSource,
};

// ── Adapter ───────────────────────────────────────────────────────────────────
pub use adapter::{
    embed_cii_xml_into_pdf, generate_einvoice, generate_einvoice_with_exemptions,
    generate_einvoice_with_options, AdapterError, EinvoiceEmbedResponse, EinvoiceGenerateRequest,
    EinvoiceGenerateResponse, EinvoiceLine, EinvoiceOptions, EinvoiceSellerBuyer,
    EinvoiceTaxExemption,
};
