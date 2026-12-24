# zugferd-rust

A pure-Rust library for the German/EU **eRechnung** (e-invoice) family:
**ZUGFeRD 2.x / Factur-X** (hybrid PDF/A-3 + CII XML) and **XRechnung**
(XML-only B2G, UBL and CII syntaxes). It generates compliant invoice XML, embeds
it into PDFs (PDF/A-3b), parses it back, and validates (XSD + EN16931
Schematron + a PDF/A-3b structural subset).

This is a Rust port of [zugferd-ts](https://github.com/philipp-berger/zugferd-ts).

## Status

`cargo build`, `cargo clippy` (zero warnings), and `cargo test` (97 tests) are
green. All five CII profiles (MINIMUM, BASICWL, BASIC, EN16931, EXTENDED) plus
the XRechnung CII CIUS serialize and validate against the vendored Factur-X 1.09.2
schema set (1.08 remains available for explicit compatibility checks); the EN16931 profile additionally passes the EN16931 Schematron.

## Install

Not yet published to crates.io. Use it from git. The package is named
`zugferd-rs` because `zugferd` is taken on crates.io; the library is still
imported as `zugferd`:

```toml
[dependencies]
zugferd = { package = "zugferd-rs", git = "https://github.com/philipp-berger/zugferd-rust" }
```

### System dependency

Validation links against **libxml2** (via the `libxml` crate). On Debian/Ubuntu:
`apt-get install libxml2-dev`. On macOS it ships with the system / Xcode tools
(`brew install libxml2` if needed).

## Usage

```rust
use chrono::TimeZone;
use rust_decimal_macros::dec;
use zugferd::{
    serialize_to_xml, serialize_to_ubl,        // generate
    parse_cii_xml, receive_invoice,            // parse / unified receive
    embed_xml, extract_xml, EmbedOptions,      // PDF/A-3b embed / extract
    validate_xml, ValidateXmlOptions,          // validate (XSD + Schematron)
    Invoice, InvoiceHeader, InvoiceType, ZugferdProfile,
    TradeParty, PostalAddress, ElectronicAddress, BankDetails,
    Item, Product, TaxBreakdown, TaxCategoryCode,
    PaymentMeans, PaymentTerms, ReceiverInput,
};

fn issued(y: i32, m: u32, d: u32) -> chrono::DateTime<chrono::Utc> {
    chrono::Utc.with_ymd_and_hms(y, m, d, 0, 0, 0).unwrap()
}

let invoice = Invoice {
    header: InvoiceHeader {
        id: "RE-2026-000777".into(),
        type_code: InvoiceType::Invoice,
        issue_date: issued(2026, 6, 9),
        due_date: None,
        delivery_date: Some(issued(2026, 6, 9)), // BT-72
        currency: "EUR".into(),
        tax_currency: None,
        buyer_reference: None,
        purchase_order_ref: None,
        note: None,
    },
    seller: TradeParty {
        name: "Muster Software GmbH".into(),
        address: PostalAddress {
            street: "Musterstrasse 1".into(),
            additional_street: None,
            city: "Berlin".into(),
            zip: "10117".into(),
            country_code: "DE".into(),
            country_subdivision: None,
        },
        vat_id: Some("DE111111125".into()),
        legal_registration_id: None,
        legal_registration_scheme: None,
        contact: None,
        electronic_address: Some(ElectronicAddress {
            value: "rechnung@example.com".into(),
            scheme: Some("EM".into()),
        }),
        bank_details: Some(BankDetails {
            iban: "DE02120300000000202051".into(),
            bic: Some("BYLADEM1001".into()),
            account_name: None,
        }),
    },
    buyer: TradeParty {
        name: "Hotel Beispiel GmbH".into(),
        address: PostalAddress {
            street: "Hotelstrasse 15".into(),
            additional_street: None,
            city: "Muenchen".into(),
            zip: "80333".into(),
            country_code: "DE".into(),
            country_subdivision: None,
        },
        vat_id: Some("DE123456789".into()),
        legal_registration_id: None,
        legal_registration_scheme: None,
        contact: None,
        electronic_address: Some(ElectronicAddress {
            value: "rechnung@hotel-beispiel.de".into(),
            scheme: Some("EM".into()),
        }),
        bank_details: None,
    },
    lines: vec![Item {
        id: "1".into(),
        product: Product {
            name: "Service Fees".into(),
            description: None,
            seller_assigned_id: None,
            buyer_assigned_id: None,
            unit_code: "C62".into(),
            vat_category_code: TaxCategoryCode::S,
            vat_rate_percent: dec!(19),
        },
        quantity: dec!(1),
        unit_price: dec!(1000.00),
        allowances: None,
        charges: None,
        note: None,
        sub_items: None,
    }],
    tax_breakdowns: vec![TaxBreakdown {
        category_code: TaxCategoryCode::S,
        rate_percent: dec!(19),
        basis_amount: dec!(1000.00),
        calculated_amount: dec!(190.00),
        exemption_reason: None,
        exemption_reason_code: None,
    }],
    allowances: None,
    charges: None,
    payment_means: Some(PaymentMeans {
        type_code: "30".into(),
        payee_iban: Some("DE02120300000000202051".into()),
        payee_bic: Some("BYLADEM1001".into()),
        payee_account_name: None,
        payment_reference: None,
    }),
    payment_terms: Some(PaymentTerms {
        description: Some("Zahlbar 14 Tage netto".into()),
        due_date: Some(issued(2026, 6, 23)),
    }),
};

// Generate CII (Factur-X / ZUGFeRD) for any profile.
let cii_xml = serialize_to_xml(&invoice, ZugferdProfile::En16931);

// Generate XRechnung (UBL 2.1).
let ubl_xml = serialize_to_ubl(&invoice)?;

// Embed into an existing PDF -> PDF/A-3b, then read it back.
let pdf = embed_xml(&existing_pdf_bytes, &cii_xml, EmbedOptions::default())?;
let recovered = extract_xml(&pdf)?;

// Unified receive: a ZUGFeRD PDF or a standalone XRechnung XML -> typed Invoice.
let parsed = receive_invoice(ReceiverInput::Bytes(pdf))?;        // or ::Text(xml)
let _ = parse_cii_xml(&cii_xml, None)?;                          // CII directly

// Validate (CII XSD + EN16931 Schematron).
let report = validate_xml(cii_xml.as_bytes(), ValidateXmlOptions::default())?;
assert!(report.valid); // No errors in the evaluated checks; not proof of completeness.
assert!(!report.is_complete()); // Native Schematron is partial.
```

## Validation

| Layer | Engine |
|---|---|
| XSD (Factur-X 1.09.2 / ZUGFeRD 2.5.2, legacy 1.08 + UBL 2.1) | libxml2 (`libxml` crate) |
| EN16931 Schematron (XPath 1.0 rules) | libxml2 XPath |
| PDF/A-3b structural (ZUGFeRD ~21-rule subset) | in-house veraPDF-lite (`lopdf`) |

Schemas live under `assets/schemas/`. The validator locates them via the
`ZUGFERD_SCHEMAS_DIR` environment variable, then `./assets/schemas`, then a
directory next to the executable.

For opt-in complete CEN rule execution with Saxon-HE, see
[validation scope and setup](docs/validation.md). This does not add XRechnung
BR-DE or PDF/A validation.

### Known limitations

- **Schematron XPath 2.0 rules are not evaluated.** libxml2 implements XPath 1.0,
  so EN16931 rules using XPath 2.0 constructs (`xs:decimal`, `every … satisfies`,
  `matches`, `tokenize`, …) are reported as informational `SKIP:` notices instead
  of being checked. XPath 1.0 rules are fully evaluated; the EN16931 golden passes
  with zero errors. `valid` means no errors in evaluated checks;
  `is_complete_valid()` also requires complete coverage of the requested layer.
  Native Schematron results are always incomplete. XSD-only completeness does not
  imply business-rule compliance. Full XPath 2.0 Schematron requires a suitable engine.
- **KoSIT XRechnung BR-DE rules are not bundled.** The upstream
  [XRechnung Schematron is Apache-2.0 licensed](https://github.com/itplr-kosit/xrechnung-schematron/blob/v2.6.0/LICENSE).
  The limitation is the native XPath 1.0 engine, not proprietary rules. Bundled
  CEN Schematron is separately licensed under EUPL-1.2; XSD distribution terms
  are separate (see `NOTICE`).

## Building

```bash
cargo build
cargo test          # 97 tests (lib + integration)
cargo clippy --all-targets
```

## License

Apache-2.0. See [LICENSE](./LICENSE) and [NOTICE](./NOTICE).

### Building without native XML validation

The `validation` feature is enabled by default and requires libxml2. Applications
that only generate or parse invoices and embed/extract PDFs can disable default
features:

```toml
zugferd = { package = "zugferd-rs", version = "0.2.1", default-features = false }
```

With that configuration the `validator` module, XML validation reexports and
external validation integrations are unavailable; generation, parsing, embedding
and PDF/A checks remain available. No libxml dependency is linked.

This feature configuration requires the compatibility changes described here;
the original published 0.2.1 release does not expose the feature.

The camelCase invoice adapter accepts the existing service fields, including
`prepaidInFull`, `precedingInvoice`, `servicePeriod`, party legal/contact metadata
and caller-provided line `vatExemptionReason`. Category-level exemption options
remain supported. Conflicting reasons for one category are rejected; missing
exemptions and delivery countries are never inferred. The service period end
supplies the delivery date when no explicit `deliveryDate` is supplied.

CII generation and parsing preserve paid amounts and preceding invoice references.
UBL prepayment conversion remains unchanged and does not preserve paid amounts;
use CII for those invoices. Adding the model/adapter fields requires Rust struct
literal callers to initialize the new fields; absent optional JSON fields remain
accepted.
