# Interoperability changes

## API migration

`Invoice` gains `payment_details: PaymentDetails`. Rust struct literals must add
`payment_details: Default::default()`. Existing serialized JSON without this field
still deserializes. The original `payment_means` remains the first means; later
means are in `payment_details.additional_means` in document order.

CII has one settlement-level payment reference. When serializing several means,
the first means supplies that shared reference. UBL retains each means' own reference.
`header.due_date` takes precedence over `payment_terms.due_date` when writing.
CII cash-discount due dates never become the invoice due date. BT-20 comes from the
first terms element without discount terms; if there is none or it has no Description, the first
Description on a discount-bearing terms element is used. Only one Description is
kept, so further Descriptions are dropped, and the CII writer emits it on a separate
terms element from the discounts. Structured cash
discounts are parsed and written for CII EXTENDED only; UBL and other CII profiles
do not serialize these fields. This is not a claim of lossless cross-profile conversion.
Billing periods apply equally to invoices and credit notes. UBL creditor references
are read only from seller PartyIdentification IDs whose scheme is `SEPA`.

The adapter keeps its request DTO shape. Exempt categories E, AE, K, G and O now
require `generate_einvoice_with_exemptions` with caller-provided text or code.
`generate_einvoice` returns an error for these categories rather than inventing a
reason. Nonzero rates for non-taxable categories are rejected. The existing Rust
`TaxCategoryCode::IC` variant now emits the correct wire code `K`; parsing accepts
both K and the historical IC spelling. Reasons are data supplied by the caller,
not legal advice or a guarantee of business-rule validity.

Syntax detection parses the root and namespace, accepts namespace-free roots for
compatibility, and rejects malformed XML. UBL no longer assumes EUR when the
required currency is missing. Date parsing must not panic on malformed UTF-8 text.

## Price representation

The existing `Item.unit_price` remains a net price per one invoiced unit. Parsers
normalize explicit CII BasisQuantity and UBL BaseQuantity into that representation;
zero or negative price bases fail. The original gross-price and price-discount
presentation is not retained, and non-terminating division is limited by Decimal
precision. Serializers preserve the resulting decimal scale instead of rounding
unit prices to cents. Line allowances and charges remain distinct from price
allowances and are applied once. Missing UBL net prices now fail rather than
misusing the line total as a unit price. This is not a lossless price-metadata model.

`PostalAddress` adds defaulted `third_line: Option<String>`; Rust literals need
`third_line: None`. Legal registration schemes remain optional and absent schemes
are omitted rather than emitted as empty attributes. UBL now retains supplied schemes.

## Supporting documents

`Invoice` gains defaulted `supporting_documents` and `object_reference`; `Item`
gains defaulted `object_reference`. Rust literals need `Vec::new()` and `None`.
BG-24 embedded documents and URIs, BT-18 and BT-128 are parsed and serialized for
CII EN16931/EXTENDED/XRechnung and UBL. Lower CII profiles omit these fields.
Embedded content remains base64 text, with filename and MIME code. This API does
not decode content, write filenames to disk, fetch URIs, or validate media types.
No generic CII extensions or French EXTENDED-CTC-FR support is implied.

## Evaluated optional scope (2026-11-06)

- Producer part number BT-X-532: no feature added. Mustang commit
  [68520f6](https://github.com/ZUGFeRD/mustangproject/commit/68520f6e03cf1815eb5b22a4ad690d2ffc07eaed)
  emits IndustryAssignedID only for EXTENDED; our vendored EXTENDED schema also
  contains it. No concrete consumer requirement was supplied. Revisit with a
  consumer and EXTENDED round-trip/validation fixtures; schema availability alone
  does not establish model support.
- French EXTENDED-CTC-FR: unsupported. Akretion's
  [7068282](https://github.com/akretion/factur-x/commit/7068282fa8f36be6f66d55c32ba7315f0778361f)
  changes a dedicated French ruleset, while
  [67d2788](https://github.com/akretion/factur-x/commit/67d278831fb060260100898bd5eab2a242f1d497)
  explicitly rejects certain generation routes for that level. This library has
  no corresponding profile, schemas or rule configuration. Track separately from
  ordinary Factur-X upgrades; no French compliance claim is made.
- G26/M68: no enum expansion or new typed-code fixtures. Product.unit_code is an
  unrestricted String, and no typed code validation was introduced. The upstream
  [C# enum addition](https://github.com/stephanstapel/ZUGFeRD-csharp/commit/7776ecc816b8296f7464c06ea670bbcf7a3d1769)
  therefore has no equivalent required code change here. Revisit if typed unit
  validation is added; acceptance by the model is not code-list validation.
- [phive-rules](https://github.com/phax/phive-rules) Peppol logistics and shared-module
  changes remain monitoring only. This invoice library neither consumes its Java
  modules nor models Peppol logistics documents. Revisit only with an explicit
  logistics consumer or validator-integration requirement.

The mixed-tax regression independently reconstructs the 100-at-19-percent and
44-exempt values from FaultierSP's Apache-2.0
[example change](https://github.com/FaultierSP/zugferd_rust/commit/912d812e0938d33535db8d60120151ccc685409e).
No upstream fixture or implementation was copied. Existing Vec<TaxBreakdown>
requires no container migration.

`InvoiceHeader` adds defaulted `delivery_country_code: Option<String>` (BT-80).
Rust literals need `None`. Delivery country is distinct from buyer country.
`generate_einvoice_with_options` exposes delivery country and seller legal ID
alongside exemptions. K requests require a delivery country; O requests require a
seller legal identifier. No value is inferred. The caller still owns other
business-rule requirements, including VAT identifiers appropriate to the category.

## Lower-profile payment metadata

CII MINIMUM intentionally omits creditor references, remittance references,
billing periods and payment terms (BT-20 description and BT-9 due date, whether set
in `payment_terms` or `header.due_date`), matching its restricted settlement schema. BASICWL, BASIC,
EN16931, EXTENDED and XRechnung retain these values. Serializing to MINIMUM is
therefore not a lossless conversion for these fields. Nonempty-field regressions
validate each field separately and together against all six profile selections;
XRechnung uses the existing EN16931 XSD mapping, not complete CIUS validation.

CII line object-reference parsing searches all AdditionalReferencedDocument siblings
for TypeCode 130. More than one matching BT-128 reference returns DuplicateField,
including repeated identical values, because the model holds only one reference.
Unrelated reference types do not hide the supported reference and remain outside
this line-object model. ParseError also gains InvalidBoolean for malformed UBL line
charge indicators; callers with exhaustive error matches must handle these variants.

## Fallible UBL percentage serialization

`serialize_to_ubl` and `doc_allowance_charge_xml` now return
`Result<String, SerializeError>`. Callers must propagate or handle the error (for
example, `let xml = serialize_to_ubl(&invoice)?;`). This is a Rust source API change.
Both division and multiplication in document allowance/charge percentage
reconstruction are checked. An unrepresentable result returns
`SerializeError::UnrepresentablePercentage("allowance" | "charge")` before output
or total construction. This policy does not silently omit or clamp a percentage.
With a missing or zero base,
MultiplierFactorNumeric is omitted; before this change the amount was written. Other serializer
arithmetic and CII percentage reconstruction are outside this focused change.
