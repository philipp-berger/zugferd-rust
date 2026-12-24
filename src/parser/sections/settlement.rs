//! CII settlement section parser (tax breakdowns, payment, allowances/charges).

use crate::error::ParseError;
use crate::model::allowance::{Allowance, Charge};
use crate::model::payment::{
    BillingPeriod, CashDiscount, PaymentDetails, PaymentMeans, PaymentTerms,
};
use crate::model::tax::{TaxBreakdown, TaxCategoryCode};
use crate::parser::shared::{
    child_text, children_by_local_name, first_child_by_local_name, parse_cii_date, parse_decimal,
    plain_payment_terms, unqualified_attribute,
};
use roxmltree::Node;
use rust_decimal::Decimal;
use std::str::FromStr;

pub(crate) struct SettlementResult {
    pub payment_means: Option<PaymentMeans>,
    pub payment_terms: Option<PaymentTerms>,
    pub payment_details: PaymentDetails,
    pub tax_breakdowns: Vec<TaxBreakdown>,
    pub allowances: Option<Vec<Allowance>>,
    pub charges: Option<Vec<Charge>>,
}

pub(crate) fn parse_settlement(settlement: Node<'_, '_>) -> Result<SettlementResult, ParseError> {
    let mut means = children_by_local_name(settlement, "SpecifiedTradeSettlementPaymentMeans")
        .into_iter()
        .map(|node| parse_payment_means(node, settlement))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter();
    let payment_means = means.next();
    let period = first_child_by_local_name(settlement, "BillingSpecifiedPeriod");
    let mut payment_details = PaymentDetails {
        additional_means: means.collect(),
        creditor_reference: child_text(settlement, "CreditorReferenceID"),
        billing_period: period
            .map(|p| {
                Ok::<_, ParseError>(BillingPeriod {
                    start: first_child_by_local_name(p, "StartDateTime")
                        .map(parse_cii_date)
                        .transpose()?,
                    end: first_child_by_local_name(p, "EndDateTime")
                        .map(parse_cii_date)
                        .transpose()?,
                })
            })
            .transpose()?,
        cash_discounts: Vec::new(),
    };
    for pt in children_by_local_name(settlement, "SpecifiedTradePaymentTerms") {
        if let Some(discount) = first_child_by_local_name(pt, "ApplicableTradePaymentDiscountTerms")
        {
            let period = first_child_by_local_name(discount, "BasisPeriodMeasure");
            payment_details.cash_discounts.push(CashDiscount {
                due_date: first_child_by_local_name(pt, "DueDateDateTime")
                    .map(parse_cii_date)
                    .transpose()?,
                basis_date: first_child_by_local_name(discount, "BasisDateTime")
                    .map(parse_cii_date)
                    .transpose()?,
                basis_period: period.and_then(parse_decimal),
                basis_period_unit: period
                    .and_then(|p| unqualified_attribute(p, "unitCode"))
                    .map(str::to_owned),
                basis_amount: first_child_by_local_name(discount, "BasisAmount")
                    .and_then(parse_decimal),
                percent: first_child_by_local_name(discount, "CalculationPercent")
                    .and_then(parse_decimal),
                amount: first_child_by_local_name(discount, "ActualDiscountAmount")
                    .and_then(parse_decimal),
            });
        }
    }
    let payment_terms = parse_payment_terms(settlement);
    let tax_breakdowns = parse_tax_breakdowns(settlement)?;
    let (allowances, charges) = parse_allowances_charges(settlement)?;

    Ok(SettlementResult {
        payment_means,
        payment_details,
        payment_terms,
        tax_breakdowns,
        allowances,
        charges,
    })
}

fn parse_payment_means(
    pm: Node<'_, '_>,
    settlement: Node<'_, '_>,
) -> Result<PaymentMeans, ParseError> {
    let type_code =
        child_text(pm, "TypeCode").ok_or(ParseError::MissingField("PaymentMeans/TypeCode"))?;

    let payee_iban = first_child_by_local_name(pm, "PayeePartyCreditorFinancialAccount")
        .and_then(|a| child_text(a, "IBANID"));

    let payee_bic = first_child_by_local_name(pm, "PayeeSpecifiedCreditorFinancialInstitution")
        .and_then(|i| child_text(i, "BICID"));

    let payment_reference = child_text(settlement, "PaymentReference");

    Ok(PaymentMeans {
        type_code,
        payee_iban,
        payee_bic,
        payee_account_name: first_child_by_local_name(pm, "PayeePartyCreditorFinancialAccount")
            .and_then(|a| child_text(a, "AccountName")),
        payment_reference,
    })
}

fn parse_payment_terms(settlement: Node<'_, '_>) -> Option<PaymentTerms> {
    let pt = plain_payment_terms(settlement);

    // BT-20 falls back to the first discount terms Description; BT-9 never does.
    let description = pt.and_then(|pt| child_text(pt, "Description")).or_else(|| {
        children_by_local_name(settlement, "SpecifiedTradePaymentTerms")
            .into_iter()
            .filter(|pt| {
                first_child_by_local_name(*pt, "ApplicableTradePaymentDiscountTerms").is_some()
            })
            .find_map(|pt| child_text(pt, "Description"))
    });
    let due_date = pt
        .and_then(|pt| first_child_by_local_name(pt, "DueDateDateTime"))
        .and_then(|ddt| parse_cii_date(ddt).ok());

    if description.is_none() && due_date.is_none() {
        return None;
    }

    Some(PaymentTerms {
        description,
        due_date,
    })
}

fn parse_tax_breakdowns(settlement: Node<'_, '_>) -> Result<Vec<TaxBreakdown>, ParseError> {
    let nodes = children_by_local_name(settlement, "ApplicableTradeTax");
    let mut result = Vec::with_capacity(nodes.len());

    for tax in nodes {
        let calculated_amount = first_child_by_local_name(tax, "CalculatedAmount")
            .and_then(parse_decimal)
            .ok_or(ParseError::MissingField(
                "ApplicableTradeTax/CalculatedAmount",
            ))?;

        let basis_amount = first_child_by_local_name(tax, "BasisAmount")
            .and_then(parse_decimal)
            .ok_or(ParseError::MissingField("ApplicableTradeTax/BasisAmount"))?;

        let cat_str = child_text(tax, "CategoryCode")
            .ok_or(ParseError::MissingField("ApplicableTradeTax/CategoryCode"))?;
        let category_code = TaxCategoryCode::from_str(&cat_str)?;

        let rate_percent = first_child_by_local_name(tax, "RateApplicablePercent")
            .and_then(parse_decimal)
            .unwrap_or(Decimal::ZERO);

        let exemption_reason = child_text(tax, "ExemptionReason");
        let exemption_reason_code = child_text(tax, "ExemptionReasonCode");

        result.push(TaxBreakdown {
            category_code,
            rate_percent,
            basis_amount,
            calculated_amount,
            exemption_reason,
            exemption_reason_code,
        });
    }

    Ok(result)
}

#[allow(clippy::type_complexity)]
fn parse_allowances_charges(
    settlement: Node<'_, '_>,
) -> Result<(Option<Vec<Allowance>>, Option<Vec<Charge>>), ParseError> {
    let nodes = children_by_local_name(settlement, "SpecifiedTradeAllowanceCharge");

    let mut allowances: Vec<Allowance> = Vec::new();
    let mut charges: Vec<Charge> = Vec::new();

    for ac in nodes {
        let is_charge = first_child_by_local_name(ac, "ChargeIndicator")
            .and_then(|ci| child_text(ci, "Indicator"))
            .map(|v| v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

        let amount = first_child_by_local_name(ac, "ActualAmount")
            .and_then(parse_decimal)
            .ok_or(ParseError::MissingField(
                "SpecifiedTradeAllowanceCharge/ActualAmount",
            ))?;

        let base_amount = first_child_by_local_name(ac, "BasisAmount").and_then(parse_decimal);

        let calc_pct = first_child_by_local_name(ac, "CalculationPercent").and_then(parse_decimal);

        let is_percent = if calc_pct.is_some() && base_amount.is_some() {
            Some(true)
        } else {
            None
        };

        let reason = child_text(ac, "Reason");
        let reason_code = child_text(ac, "ReasonCode");

        // CategoryTradeTax
        let (tax_category_code, tax_rate_percent) = ac
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "CategoryTradeTax")
            .map(|tax| {
                let cat = child_text(tax, "CategoryCode")
                    .and_then(|s| TaxCategoryCode::from_str(&s).ok());
                let rate =
                    first_child_by_local_name(tax, "RateApplicablePercent").and_then(parse_decimal);
                (cat, rate)
            })
            .unwrap_or((None, None));

        if is_charge {
            charges.push(Charge {
                amount,
                is_percent,
                base_amount,
                reason,
                reason_code,
                tax_category_code,
                tax_rate_percent,
            });
        } else {
            allowances.push(Allowance {
                amount,
                is_percent,
                base_amount,
                reason,
                reason_code,
                tax_category_code,
                tax_rate_percent,
            });
        }
    }

    Ok((
        if allowances.is_empty() {
            None
        } else {
            Some(allowances)
        },
        if charges.is_empty() {
            None
        } else {
            Some(charges)
        },
    ))
}
