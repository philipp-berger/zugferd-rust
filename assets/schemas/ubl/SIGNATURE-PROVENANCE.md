# UBL 2.1 signature import repair

These six files close the imports reachable from the existing Invoice and
CreditNote schemas through UBL-ExtensionContentDataType-2.1.xsd. They were
downloaded unchanged from the official OASIS UBL 2.1 OS distribution on
2026-11-06. Original embedded notices are retained. The OASIS distribution and specification
notices are available at https://docs.oasis-open.org/ubl/os-UBL-2.1/UBL-2.1.html.

- The three UBL signature-component files include OASIS copyright and redistribution terms.
- The XMLDSig schema retains its Internet Society/W3C copyright and W3C Software License reference.
- The XAdES schemas are the OASIS-distributed ETSI copies, including original source/import-change comments; they are not relabeled Apache-2.0.

| File | Official source | SHA-256 |
| --- | --- | --- |
| `common/UBL-CommonSignatureComponents-2.1.xsd` | https://docs.oasis-open.org/ubl/os-UBL-2.1/xsd/common/UBL-CommonSignatureComponents-2.1.xsd | `3db472305f029bba5c1ae157bfd0178f715c3f9b94bd8e6c557dbce5e88da874` |
| `common/UBL-SignatureAggregateComponents-2.1.xsd` | https://docs.oasis-open.org/ubl/os-UBL-2.1/xsd/common/UBL-SignatureAggregateComponents-2.1.xsd | `17bb6b62d709b4fd81449a37655af36aa6a1276ad4fdb1b2e249a5ed4b7c2172` |
| `common/UBL-SignatureBasicComponents-2.1.xsd` | https://docs.oasis-open.org/ubl/os-UBL-2.1/xsd/common/UBL-SignatureBasicComponents-2.1.xsd | `cef924d7ba3d1d8ade14469325cde1364f8c174e46f0198ec02da8e9e748a489` |
| `common/UBL-xmldsig-core-schema-2.1.xsd` | https://docs.oasis-open.org/ubl/os-UBL-2.1/xsd/common/UBL-xmldsig-core-schema-2.1.xsd | `101909c9f06456d61ddcc4fb982f1d40dc357b439f393b1a2eb46e42acd60809` |
| `common/UBL-XAdESv132-2.1.xsd` | https://docs.oasis-open.org/ubl/os-UBL-2.1/xsd/common/UBL-XAdESv132-2.1.xsd | `a4f726bcf8cc3f7d9ffa4dab99e005535a8e8b60dced1e5d94578d2e05afa96e` |
| `common/UBL-XAdESv141-2.1.xsd` | https://docs.oasis-open.org/ubl/os-UBL-2.1/xsd/common/UBL-XAdESv141-2.1.xsd | `1fa4625e9cefcb7a9abb5ac1b64315547450031eece8a55bd584e4ba4b79dbc1` |

The schemas validate signature XML structure, not cryptographic validity,
certificate trust, or invoice business rules. The existing wildcard semantics
for other undeclared extension namespaces remain unchanged.
