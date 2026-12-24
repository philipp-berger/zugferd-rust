//! Error types for the zugferd crate.

use thiserror::Error;

/// Parsing / receiving errors (CII, UBL, receiver dispatch).
#[derive(Debug, Error)]
pub enum ParseError {
    #[error("malformed XML: {0}")]
    MalformedXml(String),
    #[error("missing required element: {0}")]
    MissingElement(&'static str),
    #[error("missing document root (CrossIndustryInvoice / Invoice / CreditNote)")]
    MissingRoot,
    #[error("missing GuidelineSpecifiedDocumentContextParameter ID")]
    MissingGuidelineId,
    #[error("unknown profile URN: {0}")]
    UnknownProfileUrn(String),
    #[error("invalid invoice type code: {0}")]
    InvalidInvoiceType(String),
    #[error("invalid tax category code: {0}")]
    InvalidTaxCategory(String),
    #[error("malformed date: {0}")]
    MalformedDate(String),
    #[error("unsupported date format (expected 102/YYYYMMDD): {0}")]
    UnsupportedDateFormat(String),
    #[error("invalid decimal: {0}")]
    InvalidDecimal(String),
    #[error("invalid XML boolean: {0}")]
    InvalidBoolean(String),
    #[error("missing field {0}")]
    MissingField(&'static str),
    #[error("duplicate field {0}")]
    DuplicateField(&'static str),
    #[error("missing parent line for sub-line: {0}")]
    MissingParentLine(String),
    #[error("unrecognized e-invoice syntax")]
    UnrecognizedSyntax,
    #[error("input is not a PDF")]
    NotAPdf,
    #[error("PDF extraction error: {0}")]
    PdfExtraction(String),
}

/// Invoice serialization errors.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SerializeError {
    #[error("document {0} percentage is not representable as Decimal")]
    UnrepresentablePercentage(&'static str),
}

/// PDF embedding errors.
#[derive(Debug, Error)]
pub enum EmbedError {
    #[error("XRECHNUNG is an XML-only profile and cannot be embedded in a PDF")]
    XRechnungProfile,
    #[error("failed to load PDF: {0}")]
    PdfLoad(String),
    #[error("PDF I/O error: {0}")]
    Io(String),
    #[error("XML encoding error: {0}")]
    XmlEncoding(String),
}

/// PDF XML extraction errors.
#[derive(Debug, Error)]
pub enum ExtractError {
    #[error("failed to load PDF: {0}")]
    PdfLoad(String),
    #[error("no embedded XML file found")]
    NoEmbeddedFile,
    #[error("failed to decode embedded stream: {0}")]
    Decode(String),
}

/// Validation infrastructure errors (schema load, libxml init).
#[derive(Debug, Error)]
pub enum ValidationError {
    #[error("could not locate schemas directory")]
    SchemasDirNotFound,
    #[error("schema load error: {0}")]
    SchemaLoad(String),
    #[error("validation engine error: {0}")]
    Engine(String),
    #[error("I/O error: {0}")]
    Io(String),
}
