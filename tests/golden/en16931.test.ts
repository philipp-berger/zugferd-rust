/**
 * Golden-file test for the EN16931 (COMFORT) CII serializer.
 *
 * RED phase: many assertions will fail until the full serializer is implemented.
 * The structural assertions (toContain / not.toMatch) are the correctness gate.
 * The golden-file comparison (normalizeXml) catches future regressions.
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
// Seed invoice — matches EinvoiceGenerateRequest semantics from
// EINVOICE-SERVICE-TARGET.md §5 + Plan 03 spec.
// ---------------------------------------------------------------------------
const seedInvoice: Invoice = {
  header: {
    id: 'RE-2026-000123',
    typeCode: InvoiceType.INVOICE,
    issueDate: new Date('2026-06-08'),
    currency: 'EUR',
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
    contact: {
      name: 'Rechnungsstelle',
      phone: '+49 30 1234567',
      email: 'rechnung@example.com',
    },
    electronicAddress: { value: 'rechnung@example.com', scheme: 'EM' },
    bankDetails: {
      iban: 'DE02120300000000202051',
      bic: 'BYLADEM1001',
    },
  },
  buyer: {
    name: 'Hotel Beispiel GmbH',
    address: {
      street: 'Hotelstrasse 15',
      city: 'Muenchen',
      zip: '80333',
      countryCode: 'DE',
    },
    vatId: 'DE123456789',
    electronicAddress: { value: 'rechnung@hotel-beispiel.de', scheme: 'EM' },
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

describe('EN16931 CII serializer — golden file', () => {
  const actual = serializeToXml(seedInvoice, ZugferdProfile.EN16931);

  // ---- Structural assertions (correctness gate — not tautological) ---------

  it('returns an XML string', () => {
    expect(actual).toMatch(/^<\?xml/);
  });

  it('has all four CII namespace declarations on root', () => {
    expect(actual).toContain('xmlns:rsm=');
    expect(actual).toContain('xmlns:ram=');
    expect(actual).toContain('xmlns:udt=');
    expect(actual).toContain('xmlns:qdt=');
  });

  it('contains EN16931 GuidelineID URN', () => {
    expect(actual).toContain('urn:cen.eu:en16931:2017');
  });

  it('contains invoice ID', () => {
    expect(actual).toContain('<ram:ID>RE-2026-000123</ram:ID>');
  });

  it('contains TypeCode 380', () => {
    expect(actual).toContain('<ram:TypeCode>380</ram:TypeCode>');
  });

  it('contains IssueDateTime in YYYYMMDD format="102"', () => {
    expect(actual).toContain('format="102"');
    expect(actual).toContain('>20260608<');
  });

  it('contains seller name', () => {
    expect(actual).toContain('Muster Software GmbH');
  });

  it('contains seller VAT ID', () => {
    expect(actual).toContain('DE111111125');
  });

  it('contains seller IBAN in PayeePartyCreditorFinancialAccount', () => {
    expect(actual).toContain('<ram:IBANID>DE02120300000000202051</ram:IBANID>');
  });

  it('contains seller BIC in PayeeFinancialInstitution', () => {
    expect(actual).toContain('<ram:BICID>BYLADEM1001</ram:BICID>');
  });

  it('contains reverse-charge line item with CategoryCode AE', () => {
    expect(actual).toContain('<ram:CategoryCode>AE</ram:CategoryCode>');
  });

  it('contains AE line RateApplicablePercent 0.00', () => {
    expect(actual).toContain('<ram:RateApplicablePercent>0.00</ram:RateApplicablePercent>');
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

  // ---- Golden file comparison (regression guard) ---------------------------

  it('matches checked-in golden fixture', () => {
    const goldenPath = path.join(__dirname, 'en16931', 'invoice.xml');
    if (!fs.existsSync(goldenPath)) {
      console.warn('Golden file not yet generated — skipping golden comparison');
      return;
    }
    const expected = fs.readFileSync(goldenPath, 'utf-8');
    expect(normalizeXml(actual)).toBe(normalizeXml(expected));
  });
});
