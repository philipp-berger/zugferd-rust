# Changelog

All notable changes to this project are documented here. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); the project aims for
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.3]

### Changed

- Correct the package author and copyright line.
- The invoice adapter now writes `zugferd-rust` as the default PDF producer and creator. Set both options to keep another value.

## [0.2.2]

### Added

- Restore the camelCase invoice request contract used by web-app, including prepaid invoices, preceding invoice references, service periods and party tax/legal metadata.
- Preserve prepaid amounts and preceding invoice references when writing and parsing CII. Fully paid invoices retain a zero payable amount.
- Add the default-enabled `validation` feature. Consumers that only generate, parse or embed invoices can disable default features to avoid libxml2.

### Changed

- Rust struct literals for invoice models and adapter requests must initialize the added fields. Missing optional JSON fields remain accepted.
- Conflicting caller-supplied exemption reasons for the same VAT category return an error; exemption reasons are never inferred.

## [Unreleased]

## [0.2.1] - 2026-11-11

### Changed

- Breaking for git dependencies: the package is renamed to `zugferd-rs` because
  `zugferd` is taken on crates.io. The library name stays `zugferd`, so `use`
  paths do not change. Add `package = "zugferd-rs"` to the dependency entry.

## [0.2.0] - 2026-11-11

### Added

- Opt-in `validator::SaxonValidator` that runs every bundled CEN EN16931 CII rule
  through a caller-provided Java and Saxon-HE installation, with a timeout,
  output limits and a private temporary directory. See `docs/validation.md`.
- `EinvoiceGenerateRequest::delivery_date` (BT-72, `YYYY-MM-DD`). Without it the
  CII `ApplicableHeaderTradeDelivery` is empty, which triggers the
  PEPPOL-EN16931-R008 warning.
- PDF/A validator checks for clause 6.1.2 on the raw bytes: `%PDF-` at offset 0
  (`ISO_19005_3:6.1.2:1`) and a following `%` comment of at least four bytes
  > 127 (`ISO_19005_3:6.1.2:2`). They are not part of `RULES`.
- CI job that validates generated EN16931 and EXTENDED PDFs with Mustang-CLI
  2.26.0 (`examples/mustang_sample.rs`).
- Model types `PaymentDetails`, `BillingPeriod`, `CashDiscount`,
  `SupportingDocument`, `ObjectReference` and `EmbeddedDocument`, re-exported at
  the crate root.
- `ValidationResult::is_complete()` and `is_complete_valid()`. Native Schematron
  results always carry an `INCOMPLETE` notice because only the XPath 1.0 rules
  run; `valid` still means that no evaluated check failed.

### Changed

- The bundled EN16931 CII Schematron and its compiled XSLT are the CEN
  validation-1.3.17 release (ConnectingEurope/eInvoicing-EN16931), with
  provenance and the EUPL-1.2 license under `assets/schemas/schematron/`.
- Breaking: `EinvoiceGenerateRequest` has a new field, so struct literals need
  `delivery_date`. `lopdf` 0.34 → 0.47 (0.35 started writing the PDF/A binary
  header comment) changes the `lopdf::Document` type in public signatures,
  including `pdfa`.
- Breaking: the minimum supported Rust version rises from 1.80 to 1.88.
- Breaking: `validate_cii_xsd` checks against the Factur-X 1.09.2 profile schemas
  by default, which accept some syntax 1.08 rejected. The 1.08 schemas remain
  available through
  `validate_cii_xsd_version(.., CiiSchemaVersion::FacturX108)`.
- Breaking: `serialize_to_ubl` and `serializer::ubl_sections::doc_allowance_charge_xml`
  return `Result<String, SerializeError>`.
- Breaking: struct literals need the new fields `Invoice::payment_details`,
  `Invoice::supporting_documents`, `Invoice::object_reference`,
  `InvoiceHeader::delivery_country_code`, `Item::object_reference` and
  `PostalAddress::third_line`.
- Breaking: `TaxCategoryCode::IC` now writes the UNCL 5305 code `K`; parsing
  accepts `K` and `IC`. See `docs/interoperability.md` for the full migration notes.
- Breaking: `generate_einvoice` returns an error for `TaxCategoryCode` E, AE, IC,
  G and O unless the caller supplies an exemption reason or code through the new
  `generate_einvoice_with_exemptions`.
- `embed_cii_xml_into_pdf` defaults the attachment name to `factur-x.xml`
  instead of `ZUGFeRD-invoice.xml`, matching the Factur-X XMP.
- `AdapterError::InvalidDate` message no longer names `issue_date` only.
- The MINIMUM profile no longer emits a delivery event (its XSD forbids one).
- The MINIMUM profile no longer emits payment terms (BT-20/BT-9); its XSD forbids them.
- CII parsing takes BT-20 from a discount-bearing payment terms element when the
  ordinary terms element has no Description. Cash-discount deadlines never become BT-9.
- Parsing divides CII BasisQuantity and UBL BaseQuantity out of unit prices. An
  absent base counts as 1; zero or negative bases and a missing UBL net price
  return parse errors.
- `embed_xml` merges the existing descriptive XMP with the Factur-X properties
  instead of replacing the packet, and fills missing title, author, subject and
  keywords from the document information. Unreadable XMP, typed or non-document
  RDF subjects and `xml:base` return `EmbedError::XmlEncoding`.
- Breaking: `AdapterError` gains `MissingTaxExemption`, `DuplicateTaxExemption`,
  `InvalidTaxRate` and `MissingCurrency`.
- Breaking: `ParseError` gains `DuplicateField`.
- Breaking: `AdapterError` gains `MissingDeliveryCountry` and
  `MissingSellerIdentifier`.
- Breaking: `ParseError` gains `InvalidBoolean`.

### Fixed

- Embedded file `/Subtype` was written as `/text#232Fxml` (decoded
  `text#2Fxml`) because the name was escaped twice; it is now `text/xml`
  (PDF/A-3 clause 6.8).
- Embedded PDFs lacked the binary comment after `%PDF-x.y` (PDF/A clause
  6.1.2). A source PDF whose second line is not a valid binary comment gets
  one.
- The PDF/A validator failed to read unfiltered XMP metadata streams and so
  reported every correctly embedded PDF as invalid.
- UBL `MultiplierFactorNumeric` on percentage document allowances and charges was
  written with the amount itself; it is now amount / base * 100 and is omitted
  when the base is missing or zero.
- Re-embedding into a PDF that already carries an invoice dropped the existing
  attachment registrations. It now reuses the invoice FileSpec named by the XMP
  `DocumentFileName` and keeps unrelated attachments; a matching filename alone
  never replaces a supporting file.
- The bundled UBL 2.1 closure lacked the signature schemas imported by
  `UBL-ExtensionContentDataType-2.1.xsd`, so signature extensions were not
  checked. They are added unchanged from OASIS.

## [0.1.0]

Initial release. A Rust port of
[zugferd-ts](https://github.com/philipp-berger/zugferd-ts).

### Added

- ZUGFeRD 2.x / Factur-X (CII) generation for all five profiles (MINIMUM,
  BASICWL, BASIC, EN16931, EXTENDED) and the XRechnung CII CIUS.
- XRechnung UBL 2.1 generation (Invoice and CreditNote) and parsing.
- CII parsing with profile auto-detection, plus a unified receiver that accepts
  a ZUGFeRD PDF or a standalone XRechnung XML.
- PDF/A-3b embedding and extraction (`lopdf`), with the sRGB2014 ICC OutputIntent,
  associated-files name tree, and Factur-X XMP metadata.
- Validation: Factur-X 1.08 + UBL 2.1 XSD and EN16931 Schematron via libxml2,
  plus a structural PDF/A-3b subset (21 veraPDF rules) with an in-house
  expression evaluator.
- `einvoice` adapter mirroring the upstream backend service surface
  (`generate_einvoice`, `embed_cii_xml_into_pdf`).
- EN16931 totals (`compute_totals`) with HALF_UP rounding (BR-CO-10/14/15) on
  `rust_decimal`.

### Known limitations

- EN16931 Schematron rules using XPath 2.0 constructs are reported as `SKIP:`
  notices rather than evaluated (libxml2 is XPath 1.0). XPath 1.0 rules are fully
  checked; the EN16931 golden passes with zero errors.
- KoSIT XRechnung BR-DE Schematron is not bundled (proprietary Saxon stylesheet).
