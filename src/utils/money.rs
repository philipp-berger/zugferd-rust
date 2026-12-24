//! Monetary arithmetic — HALF_UP rounding and EN16931 totals (BR-CO-10/14/15).
//!
//! All arithmetic uses [`rust_decimal::Decimal`]; never floating point.

use rust_decimal::{Decimal, RoundingStrategy};
use std::collections::BTreeMap;

/// Round `value` HALF_UP (away from zero at .5) to `dp` fractional digits.
pub fn round_half_up(value: Decimal, dp: u32) -> Decimal {
    value.round_dp_with_strategy(dp, RoundingStrategy::MidpointAwayFromZero)
}

/// Format `value` as a fixed-point string with exactly `dp` fractional digits,
/// HALF_UP rounded, dot separator, no thousands separators.
pub fn to_decimal_string(value: Decimal, dp: u32) -> String {
    let rounded = round_half_up(value, dp);
    format!("{:.*}", dp as usize, rounded)
}

/// Line net amount: round once after quantity, line allowances and charges.
pub fn line_net_amount(
    price: Decimal,
    quantity: Decimal,
    allowances: Decimal,
    charges: Decimal,
) -> Decimal {
    round_half_up(price * quantity - allowances + charges, 2)
}

/// Minimal per-line input for [`compute_totals`].
#[derive(Debug, Clone)]
pub struct LineInput {
    pub unit_price: Decimal,
    pub quantity: Decimal,
    pub vat_rate_percent: Decimal,
    pub allowances: Vec<Decimal>,
    pub charges: Vec<Decimal>,
}

/// Document-level allowance/charge amount input.
#[derive(Debug, Clone)]
pub struct AmountInput {
    pub amount: Decimal,
}

/// Computed invoice totals (BT-106/109/110/112/115).
#[derive(Debug, Clone, PartialEq)]
pub struct Totals {
    /// BT-106 sum of line net amounts.
    pub line_total: Decimal,
    /// BT-109 tax basis total.
    pub tax_basis_total: Decimal,
    /// BT-110 total VAT.
    pub tax_total: Decimal,
    /// BT-112 invoice total with VAT.
    pub grand_total: Decimal,
    /// BT-115 amount due for payment.
    pub due_amount: Decimal,
}

/// Compute EN16931 totals from line inputs and document allowances/charges.
///
/// Rounds HALF_UP to 2 dp at every boundary (BR-CO-10/14/15). Per-rate basis is
/// scaled proportionally to the tax basis total when document allowances/charges
/// are present.
pub fn compute_totals(
    lines: &[LineInput],
    doc_allowances: &[AmountInput],
    doc_charges: &[AmountInput],
) -> Totals {
    // Step 1: per-line net amounts.
    let mut line_nets: Vec<Decimal> = Vec::with_capacity(lines.len());
    for line in lines {
        let net = line_net_amount(
            line.unit_price,
            line.quantity,
            line.allowances.iter().copied().sum(),
            line.charges.iter().copied().sum(),
        );
        line_nets.push(net);
    }

    // Step 2: sum of line nets.
    let line_total: Decimal = line_nets.iter().copied().sum();

    // Step 3: tax basis total.
    let allowance_sum: Decimal = doc_allowances
        .iter()
        .map(|a| round_half_up(a.amount, 2))
        .sum();
    let charge_sum: Decimal = doc_charges.iter().map(|c| round_half_up(c.amount, 2)).sum();
    let tax_basis_total = line_total - allowance_sum + charge_sum;

    // Step 4: group by VAT rate, scale proportionally, compute per-group tax.
    // Key on the rate string (4 dp) to mirror the TS Map keying.
    let mut groups: BTreeMap<String, (Decimal, Decimal)> = BTreeMap::new();
    for (i, line) in lines.iter().enumerate() {
        let key = format!("{:.4}", line.vat_rate_percent);
        let entry = groups
            .entry(key)
            .or_insert((Decimal::ZERO, line.vat_rate_percent));
        entry.0 += line_nets[i];
    }

    let mut tax_total = Decimal::ZERO;
    for (basis, rate) in groups.values() {
        let scaled = if !line_total.is_zero() {
            round_half_up(*basis * tax_basis_total / line_total, 2)
        } else {
            *basis
        };
        let group_tax = round_half_up(scaled * *rate / Decimal::from(100), 2);
        tax_total += group_tax;
    }

    // Step 5 & 6.
    let grand_total = round_half_up(tax_basis_total + tax_total, 2);
    let due_amount = grand_total;

    Totals {
        line_total,
        tax_basis_total,
        tax_total,
        grand_total,
        due_amount,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn line(price: Decimal, qty: Decimal, rate: Decimal) -> LineInput {
        LineInput {
            unit_price: price,
            quantity: qty,
            vat_rate_percent: rate,
            allowances: vec![],
            charges: vec![],
        }
    }

    #[test]
    fn round_half_up_cases() {
        assert_eq!(round_half_up(dec!(0.125), 2), dec!(0.13));
        assert_eq!(round_half_up(dec!(0.124), 2), dec!(0.12));
        assert_eq!(round_half_up(dec!(2.5), 0), dec!(3));
    }

    #[test]
    fn to_decimal_string_pads_and_rounds() {
        assert_eq!(to_decimal_string(dec!(119.005), 2), "119.01");
        assert_eq!(to_decimal_string(dec!(0.1), 4), "0.1000");
        assert_eq!(to_decimal_string(dec!(5), 2), "5.00");
    }

    #[test]
    fn single_19pct_line() {
        let t = compute_totals(&[line(dec!(1100.00), dec!(1), dec!(19))], &[], &[]);
        assert_eq!(t.line_total, dec!(1100.00));
        assert_eq!(t.tax_basis_total, dec!(1100.00));
        assert_eq!(t.tax_total, dec!(209.00));
        assert_eq!(t.grand_total, dec!(1309.00));
    }

    #[test]
    fn two_rates() {
        let t = compute_totals(
            &[
                line(dec!(1000.00), dec!(1), dec!(19)),
                line(dec!(500.00), dec!(1), dec!(7)),
            ],
            &[],
            &[],
        );
        assert_eq!(t.line_total, dec!(1500.00));
        assert_eq!(t.tax_total, dec!(225.00));
        assert_eq!(t.grand_total, dec!(1725.00));
    }

    #[test]
    fn doc_allowance() {
        let t = compute_totals(
            &[line(dec!(1000.00), dec!(1), dec!(19))],
            &[AmountInput {
                amount: dec!(100.00),
            }],
            &[],
        );
        assert_eq!(t.tax_basis_total, dec!(900.00));
        assert_eq!(t.tax_total, dec!(171.00));
        assert_eq!(t.grand_total, dec!(1071.00));
    }

    #[test]
    fn doc_charge() {
        let t = compute_totals(
            &[line(dec!(1000.00), dec!(1), dec!(19))],
            &[],
            &[AmountInput {
                amount: dec!(50.00),
            }],
        );
        assert_eq!(t.tax_basis_total, dec!(1050.00));
        assert_eq!(t.tax_total, dec!(199.50));
        assert_eq!(t.grand_total, dec!(1249.50));
    }

    #[test]
    fn zero_rate() {
        let t = compute_totals(&[line(dec!(1100.00), dec!(1), dec!(0))], &[], &[]);
        assert_eq!(t.tax_total, dec!(0.00));
        assert_eq!(t.grand_total, dec!(1100.00));
    }
}
