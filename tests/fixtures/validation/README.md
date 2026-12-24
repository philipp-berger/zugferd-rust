# Forbidden delivery-note fixture

`forbidden-delivery-note.xml` is an unmodified copy of
`ZUGFeRDv2/fail/XRechnung 722825203.XML` from ZUGFeRD/corpus commit
`82e886fb21369e3e83c1e97170a4ff406deceee7` (2026-10-13).

Source: https://github.com/ZUGFeRD/corpus/commit/82e886fb21369e3e83c1e97170a4ff406deceee7

The repository distributes this corpus under Apache-2.0; its license is retained
in `LICENSE-corpus`. No additional file-level notice was present in this XML.
Retrieved 2026-11-06. SHA-256:
`c0fc03c80d8a7ed60781cb871e6e3c56099e6184b6b41cab29382040ccde636e`.

The two line-level `DeliveryNoteReferencedDocument` elements are rejected by the
bundled EN16931 profile XSD. The standalone CEN rule CII-SR-335 reports this as a
warning, so a Schematron-only `valid` result is not a reason to accept the invoice.
The test removes just those two elements to prove that their findings disappear.
An unrelated PostalTradeAddress ordering error remains in the original corpus
invoice under the bundled profile XSD. A separate mutation of the known-valid
repository golden isolates the delivery-note rejection with a passing control.
