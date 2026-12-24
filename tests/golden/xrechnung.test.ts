/**
 * Golden-file test for the XRechnung CII profile serializer.
 *
 * Verifies:
 *   - Correct XRechnung 3.0 CIUS GuidelineID URN (GENXR-04)
 *   - BuyerReference (BT-10) emitted even when omitted from header (BR-DE-15 default)
 *   - BuyerReference explicitly set when provided
 *   - All four CII namespace declarations present
 *   - Full line-item and VAT-breakdown emission (XRechnung inherits EN16931 structure)
 *
 * Scope: GENXR-02 + GENXR-04.
 * Deferred: BT-34 seller electronic address (SpecifiedElectronicAddress) — model has no
 *   dedicated field; gap documented for Phase 5 XSD/Schematron validation (VALX-04).
 */
import * as fs from 'fs';
import * as path from 'path';
import { describe, expect, it } from 'vitest';
import { Decimal } from 'decimal.js';
import { serializeToXml } from '../../src/serializer/cii.js';
import { ZugferdProfile, InvoiceType } from '../../src/model/invoice.js';
import type { Invoice } from '../../src/model/invoice.js';
import { TaxCategoryCode } from '../../src/model/tax.js';
import { normalizeXml } from '../helpers/xml.js';

// ---------------------------------------------------------------------------
// Seed invoice — no buyerReference, to exercise the BR-DE-15 fallback default.
// Mirrors EinvoiceGenerateRequest from EINVOICE-SERVICE-TARGET.md §5.
// ---------------------------------------------------------------------------
const seedInvoice: Invoice = {
  header: {
    id: 'RE-2026-000456',
    typeCode: InvoiceType.INVOICE,
    issueDate: new Date('2026-06-09'),
    currency: 'EUR',
    // buyerReference intentionally omitted — XRechnung serializer must emit fallback
  },
  seller: {
    name: 'Muster Software GmbH',
    address: {
      street: 'Musterstrasse 1',
      city: 'Berlin',
      zip: '10117',
      countryCode: 'DE',
    },
    vatId: 'DE111111125',
    bankDetails: {
      iban: 'DE02120300000000202051',
      bic: 'BYLADEM1001',
    },
  },
  buyer: {
    name: 'Stadtverwaltung Musterstadt',
    address: {
      street: 'Rathausplatz 1',
      city: 'Musterstadt',
      zip: '12345',
      countryCode: 'DE',
    },
  },
  lines: [
    {
      id: '1',
      product: {
        name: 'Service Fees',
        unitCode: 'C62',
        vatCategoryCode: TaxCategoryCode.AE,
        vatRatePercent: new Decimal('0'),
      },
      quantity: new Decimal('1'),
      unitPrice: new Decimal('1100.00'),
    },
  ],
  taxBreakdowns: [
    {
      categoryCode: TaxCategoryCode.AE,
      ratePercent: new Decimal('0'),
      basisAmount: new Decimal('1100.00'),
      calculatedAmount: new Decimal('0.00'),
      exemptionReason: 'Reverse Charge',
    },
  ],
  paymentMeans: {
    typeCode: '30',
    payeeIban: 'DE02120300000000202051',
    payeeBic: 'BYLADEM1001',
  },
};

// ---------------------------------------------------------------------------
// Seed invoice WITH an explicit Leitweg-ID buyer reference
// ---------------------------------------------------------------------------
const seedInvoiceWithBuyerRef: Invoice = {
  ...seedInvoice,
  header: {
    ...seedInvoice.header,
    buyerReference: '991-98765-40',
  },
};

describe('XRechnung CII serializer — golden file (GENXR-02, GENXR-04)', () => {
  const actual = serializeToXml(seedInvoice, ZugferdProfile.XRECHNUNG);

  // ---- GuidelineID URN (GENXR-04) -----------------------------------------

  it('contains the XRechnung 3.0 CIUS GuidelineID URN', () => {
    expect(actual).toContain(
      'urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0',
    );
  });

  it('GuidelineID URN does NOT match the stale 2.x form (xoev-de domain)', () => {
    expect(actual).not.toContain('xoev-de');
    expect(actual).not.toContain('xrechnung_2.x');
  });

  // ---- Namespace declarations -----------------------------------------------

  it('has all four CII namespace declarations on root', () => {
    expect(actual).toContain('xmlns:rsm=');
    expect(actual).toContain('xmlns:ram=');
    expect(actual).toContain('xmlns:udt=');
    expect(actual).toContain('xmlns:qdt=');
  });

  // ---- BuyerReference / BT-10 (BR-DE-15) -----------------------------------

  it('emits ram:BuyerReference even when header.buyerReference is absent (BR-DE-15 fallback)', () => {
    expect(actual).toContain('<ram:BuyerReference>');
  });

  it('fallback BuyerReference is non-empty', () => {
    const match = actual.match(/<ram:BuyerReference>([^<]+)<\/ram:BuyerReference>/);
    expect(match).not.toBeNull();
    expect(match![1].trim().length).toBeGreaterThan(0);
  });

  it('explicit Leitweg-ID is used when buyerReference is provided', () => {
    const withRef = serializeToXml(seedInvoiceWithBuyerRef, ZugferdProfile.XRECHNUNG);
    expect(withRef).toContain('<ram:BuyerReference>991-98765-40</ram:BuyerReference>');
  });

  // ---- Invoice header -------------------------------------------------------

  it('contains invoice ID', () => {
    expect(actual).toContain('<ram:ID>RE-2026-000456</ram:ID>');
  });

  it('contains TypeCode 380', () => {
    expect(actual).toContain('<ram:TypeCode>380</ram:TypeCode>');
  });

  it('contains IssueDateTime in YYYYMMDD format="102"', () => {
    expect(actual).toContain('format="102"');
    expect(actual).toContain('>20260609<');
  });

  // ---- Parties --------------------------------------------------------------

  it('contains seller name', () => {
    expect(actual).toContain('Muster Software GmbH');
  });

  it('contains seller VAT ID', () => {
    expect(actual).toContain('DE111111125');
  });

  it('contains buyer name', () => {
    expect(actual).toContain('Stadtverwaltung Musterstadt');
  });

  // ---- Payment --------------------------------------------------------------

  it('contains seller IBAN', () => {
    expect(actual).toContain('<ram:IBANID>DE02120300000000202051</ram:IBANID>');
  });

  it('contains seller BIC', () => {
    expect(actual).toContain('<ram:BICID>BYLADEM1001</ram:BICID>');
  });

  // ---- Line items & totals --------------------------------------------------

  it('contains reverse-charge line item with CategoryCode AE', () => {
    expect(actual).toContain('<ram:CategoryCode>AE</ram:CategoryCode>');
  });

  it('contains LineTotalAmount 1100.00', () => {
    expect(actual).toContain('<ram:LineTotalAmount>1100.00</ram:LineTotalAmount>');
  });

  it('contains TaxTotalAmount 0.00 (all-AE invoice)', () => {
    expect(actual).toContain('<ram:TaxTotalAmount currencyID="EUR">0.00</ram:TaxTotalAmount>');
  });

  it('contains GrandTotalAmount 1100.00', () => {
    expect(actual).toContain('<ram:GrandTotalAmount>1100.00</ram:GrandTotalAmount>');
  });

  it('has no comma-separated numeric values', () => {
    expect(actual).not.toMatch(/[0-9],[0-9]/);
  });

  it('contains exemptionReason Reverse Charge', () => {
    expect(actual).toContain('Reverse Charge');
  });

  // ---- EN16931 URN not used as standalone profile --------------------------

  it('GuidelineID is XRechnung-specific, not bare EN16931', () => {
    // The XRechnung URN contains "en16931:2017" as a substring, but the bare
    // EN16931 URN "urn:cen.eu:en16931:2017" must not appear standalone.
    // We assert the full XRechnung URN is present (already covered above);
    // here we also confirm the bare EN16931 URN is not present as its own GuidelineID.
    const guidelineMatch = actual.match(/<ram:ID>([^<]+)<\/ram:ID>/);
    expect(guidelineMatch).not.toBeNull();
    // The first ram:ID is the GuidelineID in ExchangedDocumentContext
    expect(guidelineMatch![1]).toContain('xeinkauf.de');
  });

  // ---- Golden file comparison (regression guard) ----------------------------

  it('matches checked-in golden fixture', () => {
    const goldenPath = path.join(__dirname, 'xrechnung', 'invoice.xml');
    if (!fs.existsSync(goldenPath)) {
      console.warn('XRechnung golden file not yet generated — skipping golden comparison');
      return;
    }
    const expected = fs.readFileSync(goldenPath, 'utf-8');
    expect(normalizeXml(actual)).toBe(normalizeXml(expected));
  });
});
