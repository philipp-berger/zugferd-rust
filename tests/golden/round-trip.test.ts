/**
 * Round-trip stability tests (PARSE-04).
 *
 * For each ZUGFeRD/Factur-X profile: read the golden CII XML →
 * parseCiiXml (auto-detecting the profile) → serializeToXml → assert the
 * re-emitted XML is identical to the golden (after normalizeXml).
 *
 * Q1 Option 2 decision: MINIMUM and BASICWL omit line items, so their totals
 * are not regenerable from `computeTotals([])`. For these two lineless
 * profiles the SpecifiedTradeSettlementHeaderMonetarySummation block is
 * excluded from the identical assertion (via stripMonetarySummation);
 * everything else must still match byte-for-byte. BASIC/EN16931/EXTENDED get
 * the full identical round-trip including totals.
 */
import * as fs from 'fs';
import * as path from 'path';
import { describe, expect, it } from 'vitest';
import { parseCiiXml, detectProfile } from '../../src/parser/cii.js';
import { serializeToXml } from '../../src/serializer/cii.js';
import { ZugferdProfile } from '../../src/model/invoice.js';
import { normalizeXml, stripMonetarySummation } from '../helpers/xml.js';

function readGolden(dir: string): string {
  return fs.readFileSync(
    path.join(__dirname, dir, 'invoice.xml'),
    'utf-8',
  );
}

describe('CII round-trip (PARSE-04)', () => {
  const fullIdentity: Array<[string, ZugferdProfile]> = [
    ['basic', ZugferdProfile.BASIC],
    ['en16931', ZugferdProfile.EN16931],
    ['extended', ZugferdProfile.EXTENDED],
  ];

  for (const [dir, profile] of fullIdentity) {
    it(`${dir}: serialize→parse→serialize is identical`, () => {
      const golden = readGolden(dir);
      expect(detectProfile(golden)).toBe(profile);
      const parsed = parseCiiXml(golden);
      const reserialized = serializeToXml(parsed, profile);
      expect(normalizeXml(reserialized)).toBe(normalizeXml(golden));
    });
  }

  const linelessProfiles: Array<[string, ZugferdProfile]> = [
    ['minimum', ZugferdProfile.MINIMUM],
    ['basicwl', ZugferdProfile.BASICWL],
  ];

  for (const [dir, profile] of linelessProfiles) {
    it(`${dir}: round-trip identical except MonetarySummation (Q1 Opt 2)`, () => {
      const golden = readGolden(dir);
      expect(detectProfile(golden)).toBe(profile);
      const parsed = parseCiiXml(golden);
      const reserialized = serializeToXml(parsed, profile);
      expect(stripMonetarySummation(normalizeXml(reserialized))).toBe(
        stripMonetarySummation(normalizeXml(golden)),
      );
    });
  }
});
