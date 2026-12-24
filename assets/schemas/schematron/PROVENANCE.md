# EN16931 CII validation artifacts

Source: https://github.com/ConnectingEurope/eInvoicing-EN16931/releases/tag/validation-1.3.17
Release: validation-1.3.17 (2026-10-12). Retrieved 2026-11-06.
Archive: en16931-cii-1.3.17.zip. Files are copied without modification.
License: EUPL-1.2; original headers and license text retained.

| Local file | Archive path | SHA-256 |
| --- | --- | --- |
| en16931-cii.sch | schematron/preprocessed/EN16931-CII-validation-preprocessed.sch | `74fa94df0513881b9c8e369650bb2282f9c8a30bb52ce4ce43d1219e88ccedc2` |
| en16931-cii.xslt | xslt/EN16931-CII-validation.xslt | `0757f07909938b1b297b8356ab7b66406c89f1b342325385d6a2def998c817f0` |

Archive SHA-256: `e5f3235824b6b38454b1d54cf3f14e01efb5b33971fbefc4e64997d0ef619e89`.

The native XPath 1.0 evaluator remains partial. The compiled XSLT requires
an XSLT 2.0 engine. These standalone CEN artifacts do not replace the CEN
files or severity overrides inside a KoSIT XRechnung configuration.
