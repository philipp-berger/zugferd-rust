# Validation scope

`ValidationResult.valid` retains its original meaning: no error-level findings
among the checks that ran. `is_complete()` and `is_complete_valid()` distinguish
coverage from errors. Warnings never silently become errors. Completeness applies
to the selected layer only; XSD success does not prove business-rule compliance.
The native Schematron evaluator always reports incomplete coverage because it
uses XPath 1.0 for an xslt2 rule set. Disabling both checks is also incomplete.

## CII schema releases

`validate_cii_xsd` (and the XSD layer of `validate_xml`) now selects the official
Factur-X 1.09.2 / ZUGFeRD 2.5.2 profile schemas. The five legacy 1.08 profile
closures remain bundled. Existing function signatures are unchanged; callers
that require the old syntax constraints can select them explicitly:

```rust,no_run
use zugferd::{validate_cii_xsd_version, CiiSchemaVersion};
# fn check(xml: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
let legacy = validate_cii_xsd_version(xml, &None, CiiSchemaVersion::FacturX108)?;
# let _ = legacy;
# Ok(()) }
```

Profile URNs do not identify a schema release, so the version is not inferred
from them. `None` still detects the profile. XRechnung still selects the EN16931
syntax profile; complete XRechnung validation requires its matching external
configuration. The default change can accept syntax rejected by 1.08: for
example, EXTENDED now permits omission of the line monetary summation and its
LineTotalAmount. Business rules can impose additional requirements. New schema
constructs such as EXTENDED financial adjustments are not automatically added
to the Rust invoice model, parser or serializer; this change does not promise
lossless round-tripping of every accepted XML element.

All 20 new XSDs are unmodified official archive members. See
[asset provenance](../assets/schemas/cii/factur-x-1.09.2-provenance.json) and
[notices](../assets/schemas/cii/NOTICE-1.09.2.md) for the archive hash, original
member paths, third-party corroboration and governing Apache-2.0 rights page.
This updates only syntax schemas: CEN 1.3.17 and the separately evaluated KoSIT
configuration retain their versions; no Factur-X profile Schematron or French
extension validation is introduced. Existing 1.08 golden invoices pass both
schema releases in the targeted compatibility tests.

## Complete EN16931 CII Schematron

Install Java and a trusted Saxon-HE distribution separately. The crate does not
download or execute an engine unless the caller explicitly constructs this runner:

```rust,no_run
use std::time::Duration;
use zugferd::validator::{SaxonValidator, validate_cii_xsd};
# fn check(xml: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
let xsd = validate_cii_xsd(xml, &None)?;
let engine = SaxonValidator {
    java: "/path/to/java".into(),
    classpath: "/path/to/Saxon-HE.jar:/path/to/xmlresolver.jar".into(),
    timeout: Duration::from_secs(30),
};
let rules = engine.validate_en16931(xml)?;
assert!(xsd.is_complete_valid() && rules.is_complete_valid());
# Ok(()) }
```

Use the platform classpath separator (`;` on Windows). The caller owns engine
installation, version pinning and updates. The tested engine is Saxon-HE 12.4
with xmlresolver 5.2.2. The runner evaluates the complete bundled CEN 1.3.17
CII stylesheet, including XPath 2.0 rules. It rejects DTD input and non-CII roots,
checks process status, enforces a deadline, rejects reports or stderr over 16 MiB, and rejects
missing, malformed or empty SVRL. Output size is checked while polling and again
after exit; 16 MiB is a rejection threshold, not a hard cap on temporary disk usage. SchXslt metadata is ignored; only SVRL findings
are interpreted, with their declared severity. Temporary invoice/report files
are removed on normal return, including errors (Unix directories use mode 0700).
An abrupt process termination can leave temporary files; use an appropriately
protected OS temporary directory. Java/classpath and schema directories are
trusted configuration, not invoice-controlled arguments.

This does **not** validate XRechnung BR-DE rules, Factur-X profile-specific rules,
French extensions or PDF/A. In particular, passing a CII XRechnung document to
this method only checks its EN16931 base rules. For XRechnung, use the complete
KoSIT validator with its matching configuration bundle.

## KoSIT evaluation

The v2026-08-31 XRechnung configuration was inspected alongside XRechnung
Schematron v2.6.0. The configuration includes CEN 1.3.16 and scenario-specific
severity overrides, including unit codes, identifier schemes and extension
rules. Replacing its CEN files with standalone 1.3.17 would change that contract.
This crate therefore does not assemble a mixed KoSIT rule set or claim a KoSIT
result. XRechnung Schematron is Apache-2.0; the CEN artifacts have EUPL-1.2
notices. Preserve each artifact license when deploying an external validator.

Sources:

- https://github.com/itplr-kosit/validator-configuration-xrechnung/releases/tag/v2026-08-31
- https://github.com/itplr-kosit/xrechnung-schematron/releases/tag/v2.6.0
- https://github.com/ConnectingEurope/eInvoicing-EN16931/releases/tag/validation-1.3.17

The opt-in real-engine regressions run with `SAXON_CLASSPATH` set, using
`cargo test --lib validator::external::tests::saxon_real_engine_accepts_golden_rejects_xpath2_failure -- --ignored`.

## Known upstream CEN 1.3.17 arithmetic gap

Executing every rule does not prove that the upstream rules detect every invalid
invoice. In the distributed CII stylesheet, BR-IP-08 and BR-IG-08 match the
`ApplicableTradeTax` element but quantify `../ram:RateApplicablePercent`.
Ordinary CII places the rate inside that tax element, not its parent. The empty
sequence therefore makes the quantified check true. A test invoice with IGIC
(category L, 7%) or IPSI (category M, 0%) and taxable basis changed from 1100.00
to 1100.01 produced no finding in those rules with Saxon-HE 12.4. The vendored
upstream bytes are preserved; no local business-rule override is claimed.
BR-IP-05 and BR-IG-05 rate regressions are covered separately. Applications that
require these taxable-basis checks need an independently verified rule correction.
