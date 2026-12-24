/**
 * Golden-file test for the EXTENDED CII profile.
 *
 * EXTENDED adds sub-line items (D22B SubLineID) and document-level
 * allowances/charges on top of EN16931. Plan 05: GENCII-04.
 */
import * as fs from 'fs';
import * as path from 'path';
import { describe, expect, it } from 'vitest';
import { Decimal } from 'decimal.js';
import { serializeToXml } from '../../src/serializer/cii.js';
import { ZugferdProfile, InvoiceType } from '../../src/model/invoice.js';
import type { Invoice } from '../../src/model/invoice.js';
import type { Item } from '../../src/model/item.js';
import { TaxCategoryCode } from '../../src/model/tax.js';
import { normalizeXml } from '../helpers/xml.js';

// ---------------------------------------------------------------------------
// EXTENDED seed invoice — base seed + sub-line item + document-level charge.
// ---------------------------------------------------------------------------
const lineWithSubItem: Item = {
  id: '1',
  product: {
    name: 'Service Fees',
    unitCode: 'C62',
    vatCategoryCode: TaxCategoryCode.AE,
    vatRatePercent: new Decimal('0'),
  },
  quantity: new Decimal('1'),
  unitPrice: new Decimal('1100.00'),
  subItems: [
    {
      id: '1.1',
      product: {
        name: 'Setup Fee',
        unitCode: 'C62',
        vatCategoryCode: TaxCategoryCode.AE,
        vatRatePercent: new Decimal('0'),
      },
      quantity: new Decimal('1'),
      unitPrice: new Decimal('200.00'),
    },
  ],
};

const extendedInvoice: Invoice = {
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
  lines: [lineWithSubItem],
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
  charges: [
    {
      amount: new Decimal('50.00'),
      reason: 'Processing Fee',
      taxCategoryCode: TaxCategoryCode.AE,
      taxRatePercent: new Decimal('0'),
    },
  ],
};

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
describe('EXTENDED CII profile', () => {
  const actual = serializeToXml(extendedInvoice, ZugferdProfile.EXTENDED);

  it('contains EXTENDED GuidelineID URN', () => {
    expect(actual).toContain(
      'urn:cen.eu:en16931:2017#conformant#urn:factur-x.eu:1p0:extended',
    );
  });

  it('contains parent line item', () => {
    expect(actual).toContain('IncludedSupplyChainTradeLineItem');
    expect(actual).toContain('Service Fees');
  });

  it('contains sub-line item as sibling line with ParentLineID', () => {
    // Sub-lines are emitted as sibling top-level IncludedSupplyChainTradeLineItem
    // elements linked to their parent via ParentLineID (CII forbids nested lines).
    expect(actual).toContain('<ram:LineID>1.1</ram:LineID>');
    expect(actual).toContain('<ram:ParentLineID>1</ram:ParentLineID>');
    expect(actual).toContain('Setup Fee');
  });

  it('contains document-level charge with ChargeIndicator true', () => {
    expect(actual).toContain('SpecifiedTradeAllowanceCharge');
    expect(actual).toContain('<udt:Indicator>true</udt:Indicator>');
  });

  it('contains Processing Fee reason', () => {
    expect(actual).toContain('Processing Fee');
  });

  it('contains charge ActualAmount 50.00', () => {
    expect(actual).toContain('<ram:ActualAmount>50.00</ram:ActualAmount>');
  });

  it('contains seller IBAN', () => {
    expect(actual).toContain('<ram:IBANID>DE02120300000000202051</ram:IBANID>');
  });

  it('contains reverse-charge exemption reason', () => {
    expect(actual).toContain('Reverse Charge');
  });

  it('has no comma-separated numeric values', () => {
    expect(actual).not.toMatch(/[0-9],[0-9]/);
  });

  it('all four CII namespace declarations present on root', () => {
    expect(actual).toContain('xmlns:rsm=');
    expect(actual).toContain('xmlns:ram=');
    expect(actual).toContain('xmlns:udt=');
    expect(actual).toContain('xmlns:qdt=');
  });

  // ---- Regression: EN16931 output unchanged by EXTENDED additions ----------

  it('EN16931 output is unchanged (no regression from EXTENDED additions)', () => {
    const en16931Invoice: Invoice = {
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
        bankDetails: { iban: 'DE02120300000000202051', bic: 'BYLADEM1001' },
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
      paymentMeans: { typeCode: '30', payeeIban: 'DE02120300000000202051', payeeBic: 'BYLADEM1001' },
    };
    const en16931Actual = serializeToXml(en16931Invoice, ZugferdProfile.EN16931);
    const goldenPath = path.join(__dirname, 'en16931', 'invoice.xml');
    const expected = fs.readFileSync(goldenPath, 'utf-8');
    expect(normalizeXml(en16931Actual)).toBe(normalizeXml(expected));
  });

  // ---- Golden file comparison ----------------------------------------------

  it('matches checked-in EXTENDED golden fixture', () => {
    const goldenPath = path.join(__dirname, 'extended', 'invoice.xml');
    const expected = fs.readFileSync(goldenPath, 'utf-8');
    expect(normalizeXml(actual)).toBe(normalizeXml(expected));
  });
});
