//! Java backend-einvoice adapter.

pub mod einvoice;

pub use einvoice::{
    embed_cii_xml_into_pdf, generate_einvoice, generate_einvoice_with_exemptions,
    generate_einvoice_with_options, AdapterError, EinvoiceEmbedResponse, EinvoiceGenerateRequest,
    EinvoiceGenerateResponse, EinvoiceLine, EinvoiceOptions, EinvoicePrecedingInvoice,
    EinvoiceSellerBuyer, EinvoiceServicePeriod, EinvoiceTaxExemption,
};
