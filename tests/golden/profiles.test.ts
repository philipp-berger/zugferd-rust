/**
 * Golden-file tests for MINIMUM, BASIC WL, and BASIC CII profiles.
 *
 * The same seed invoice (Muster Software GmbH / Hotel Beispiel GmbH / AE reverse-charge)
 * serializes differently per profile — proves the profile gate is in the serializer.
 *
 * Plan 04: GENCII-01 (BASIC), GENCII-03 (MINIMUM + BASICWL).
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
// Seed invoice — identical to EN16931 seed (Plan 03); same object, different profile.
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

// ---------------------------------------------------------------------------
// MINIMUM profile
// ---------------------------------------------------------------------------
describe('MINIMUM CII profile', () => {
  const actual = serializeToXml(seedInvoice, ZugferdProfile.MINIMUM);

  it('contains MINIMUM GuidelineID URN', () => {
    expect(actual).toContain('urn:factur-x.eu:1p0:minimum');
  });

  it('does NOT contain line items', () => {
    expect(actual).not.toContain('IncludedSupplyChainTradeLineItem');
  });

  it('does NOT contain VAT breakdown (ApplicableTradeTax in settlement)', () => {
    // The settlement section must not have ApplicableTradeTax
    // (line-level trade tax is absent since there are no lines)
    expect(actual).not.toContain('ApplicableTradeTax');
  });

  it('does NOT contain payment IBAN (no payment details for MINIMUM)', () => {
    expect(actual).not.toContain('IBANID');
  });

  it('contains GrandTotalAmount', () => {
    expect(actual).toContain('<ram:GrandTotalAmount>1100.00</ram:GrandTotalAmount>');
  });

  it('contains DuePayableAmount', () => {
    expect(actual).toContain('<ram:DuePayableAmount>1100.00</ram:DuePayableAmount>');
  });

  it('does NOT contain LineTotalAmount (MINIMUM monetary summary is abbreviated)', () => {
    expect(actual).not.toContain('LineTotalAmount');
  });

  it('has no comma-separated numeric values', () => {
    expect(actual).not.toMatch(/[0-9],[0-9]/);
  });

  it('matches checked-in golden fixture', () => {
    const goldenPath = path.join(__dirname, 'minimum', 'invoice.xml');
    const expected = fs.readFileSync(goldenPath, 'utf-8');
    expect(normalizeXml(actual)).toBe(normalizeXml(expected));
  });
});

// ---------------------------------------------------------------------------
// BASIC WL profile
// ---------------------------------------------------------------------------
describe('BASIC WL CII profile', () => {
  const actual = serializeToXml(seedInvoice, ZugferdProfile.BASICWL);

  it('contains BASICWL GuidelineID URN', () => {
    expect(actual).toContain('urn:factur-x.eu:1p0:basicwl');
  });

  it('does NOT contain line items', () => {
    expect(actual).not.toContain('IncludedSupplyChainTradeLineItem');
  });

  it('DOES contain VAT breakdown (ApplicableTradeTax in settlement)', () => {
    expect(actual).toContain('ApplicableTradeTax');
  });

  it('DOES contain CategoryCode AE in VAT breakdown', () => {
    expect(actual).toContain('<ram:CategoryCode>AE</ram:CategoryCode>');
  });

  it('contains LineTotalAmount', () => {
    expect(actual).toContain('<ram:LineTotalAmount>1100.00</ram:LineTotalAmount>');
  });

  it('contains TaxTotalAmount 0.00', () => {
    expect(actual).toContain('<ram:TaxTotalAmount currencyID="EUR">0.00</ram:TaxTotalAmount>');
  });

  it('has no comma-separated numeric values', () => {
    expect(actual).not.toMatch(/[0-9],[0-9]/);
  });

  it('matches checked-in golden fixture', () => {
    const goldenPath = path.join(__dirname, 'basicwl', 'invoice.xml');
    const expected = fs.readFileSync(goldenPath, 'utf-8');
    expect(normalizeXml(actual)).toBe(normalizeXml(expected));
  });
});

// ---------------------------------------------------------------------------
// BASIC profile
// ---------------------------------------------------------------------------
describe('BASIC CII profile', () => {
  const actual = serializeToXml(seedInvoice, ZugferdProfile.BASIC);

  it('contains BASIC GuidelineID URN', () => {
    expect(actual).toContain(
      'urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:basic',
    );
  });

  it('DOES contain line items', () => {
    expect(actual).toContain('IncludedSupplyChainTradeLineItem');
  });

  it('contains Service Fees product name', () => {
    expect(actual).toContain('Service Fees');
  });

  it('contains CategoryCode AE on line item', () => {
    expect(actual).toContain('<ram:CategoryCode>AE</ram:CategoryCode>');
  });

  it('contains LineTotalAmount 1100.00', () => {
    expect(actual).toContain('<ram:LineTotalAmount>1100.00</ram:LineTotalAmount>');
  });

  it('has no comma-separated numeric values', () => {
    expect(actual).not.toMatch(/[0-9],[0-9]/);
  });

  it('matches checked-in golden fixture', () => {
    const goldenPath = path.join(__dirname, 'basic', 'invoice.xml');
    const expected = fs.readFileSync(goldenPath, 'utf-8');
    expect(normalizeXml(actual)).toBe(normalizeXml(expected));
  });
});
