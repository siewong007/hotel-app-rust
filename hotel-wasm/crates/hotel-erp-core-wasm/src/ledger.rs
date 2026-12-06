use std::collections::HashMap;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::pricing::{de_decimal_flexible, round_cents, to_f64};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerEntryInput {
    pub id: i64,
    pub company_name: String,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub amount: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub paid_amount: Decimal,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub balance_due: Decimal,
    pub status: String,
    pub due_date: Option<String>,
    pub void_at: Option<String>,
    #[serde(default)]
    pub transaction_type: Option<String>,
    #[serde(default)]
    pub is_reversal: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerAggregateInput {
    pub ledgers: Vec<LedgerEntryInput>,
    pub today_ymd: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LedgerSummaryOutput {
    pub total_entries: usize,
    pub total_amount: f64,
    pub total_paid: f64,
    pub total_outstanding: f64,
    pub pending_count: usize,
    pub partial_count: usize,
    pub overdue_count: usize,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompanyAggregateOutput {
    pub company_name: String,
    pub total: f64,
    pub paid: f64,
    pub due: f64,
    pub pending: usize,
    pub overdue: f64,
    pub count: usize,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LedgerAggregateOutput {
    pub summary: LedgerSummaryOutput,
    pub company_aggregates: Vec<CompanyAggregateOutput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenInvoiceInput {
    pub id: i64,
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub balance_due: Decimal,
    pub sort_date: Option<String>,
    #[serde(default)]
    pub transaction_type: Option<String>,
    #[serde(default)]
    pub is_reversal: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentAllocationInput {
    #[serde(deserialize_with = "de_decimal_flexible")]
    pub payment_amount: Decimal,
    pub invoices: Vec<OpenInvoiceInput>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AllocatedInvoiceOutput {
    pub id: i64,
    pub allocated: f64,
    pub remaining_balance: f64,
    pub fully_settled: bool,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PaymentAllocationOutput {
    pub total_allocated: f64,
    pub unallocated_excess: f64,
    pub items: Vec<AllocatedInvoiceOutput>,
}

fn date_part(raw: &str) -> &str {
    raw.split('T').next().unwrap_or(raw)
}

#[inline]
fn is_ledger_voided(entry: &LedgerEntryInput) -> bool {
    entry.void_at.as_deref().is_some_and(|s| !s.is_empty()) || entry.status == "void"
}

#[inline]
fn is_credit_or_reversal(is_reversal: bool, tx_type: Option<&str>) -> bool {
    is_reversal
        || matches!(
            tx_type.map(str::trim),
            Some("credit" | "reversal" | "credit_note" | "CR")
        )
}

fn is_entry_overdue_ui(entry: &LedgerEntryInput, balance: Decimal, today_ymd: &str) -> bool {
    if is_ledger_voided(entry) || balance <= Decimal::ZERO {
        return false;
    }
    if entry.status == "overdue" {
        return true;
    }
    entry
        .due_date
        .as_deref()
        .map(date_part)
        .is_some_and(|d| !d.is_empty() && d < today_ymd)
}

pub fn aggregate_customer_ledgers(input: &LedgerAggregateInput) -> LedgerAggregateOutput {
    let mut total_entries = 0usize;
    let mut total_amount = Decimal::ZERO;
    let mut total_paid = Decimal::ZERO;
    let mut total_outstanding = Decimal::ZERO;
    let mut pending_count = 0usize;
    let mut partial_count = 0usize;
    let mut overdue_count = 0usize;

    struct CompAcc {
        total: Decimal,
        paid: Decimal,
        due: Decimal,
        pending: usize,
        overdue: Decimal,
        count: usize,
    }
    let mut by_company: HashMap<String, CompAcc> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let today_part = date_part(&input.today_ymd);

    for entry in &input.ledgers {
        if is_ledger_voided(entry) {
            continue;
        }
        let credit_row =
            is_credit_or_reversal(entry.is_reversal, entry.transaction_type.as_deref());
        let mut amount = round_cents(entry.amount);
        let mut paid = round_cents(entry.paid_amount);
        let mut balance = round_cents(entry.balance_due);
        if credit_row {
            if amount > Decimal::ZERO {
                amount = -amount;
            }
            if paid > Decimal::ZERO {
                paid = -paid;
            }
            if balance > Decimal::ZERO {
                balance = -balance;
            }
        }

        total_entries += 1;
        total_amount += amount;
        total_paid += paid;
        total_outstanding += balance;
        if !credit_row && balance > Decimal::ZERO {
            match entry.status.as_str() {
                "pending" => pending_count += 1,
                "partial" => partial_count += 1,
                "overdue" => overdue_count += 1,
                _ => {}
            }
        }

        let acc = by_company
            .entry(entry.company_name.clone())
            .or_insert_with(|| {
                order.push(entry.company_name.clone());
                CompAcc {
                    total: Decimal::ZERO,
                    paid: Decimal::ZERO,
                    due: Decimal::ZERO,
                    pending: 0,
                    overdue: Decimal::ZERO,
                    count: 0,
                }
            });
        acc.total += amount;
        acc.paid += paid;
        acc.due += balance;
        acc.count += 1;
        if !credit_row && balance > Decimal::ZERO {
            acc.pending += 1;
            if is_entry_overdue_ui(entry, balance, today_part) {
                acc.overdue += balance;
            }
        }
    }

    let company_aggregates = order
        .into_iter()
        .filter_map(|company_name| {
            by_company
                .remove(&company_name)
                .map(|acc| CompanyAggregateOutput {
                    company_name,
                    total: to_f64(acc.total),
                    paid: to_f64(acc.paid),
                    due: to_f64(acc.due),
                    pending: acc.pending,
                    overdue: to_f64(acc.overdue),
                    count: acc.count,
                })
        })
        .collect();

    LedgerAggregateOutput {
        summary: LedgerSummaryOutput {
            total_entries,
            total_amount: to_f64(total_amount),
            total_paid: to_f64(total_paid),
            total_outstanding: to_f64(total_outstanding),
            pending_count,
            partial_count,
            overdue_count,
        },
        company_aggregates,
    }
}

pub fn allocate_company_payment(input: &PaymentAllocationInput) -> PaymentAllocationOutput {
    let mut remaining = round_cents(input.payment_amount).max(Decimal::ZERO);
    let mut sorted_indices: Vec<usize> = (0..input.invoices.len()).collect();
    sorted_indices.sort_by(|&a, &b| {
        let da = input.invoices[a]
            .sort_date
            .as_deref()
            .unwrap_or("9999-12-31");
        let db = input.invoices[b]
            .sort_date
            .as_deref()
            .unwrap_or("9999-12-31");
        da.cmp(db)
            .then_with(|| input.invoices[a].id.cmp(&input.invoices[b].id))
    });

    let mut total_allocated = Decimal::ZERO;
    let mut items = Vec::with_capacity(input.invoices.len());

    for idx in sorted_indices {
        let inv = &input.invoices[idx];
        if is_credit_or_reversal(inv.is_reversal, inv.transaction_type.as_deref()) {
            items.push(AllocatedInvoiceOutput {
                id: inv.id,
                allocated: 0.0,
                remaining_balance: 0.0,
                fully_settled: true,
            });
            continue;
        }
        let due = round_cents(inv.balance_due).max(Decimal::ZERO);
        let apply = remaining.min(due);
        remaining -= apply;
        total_allocated += apply;
        let rem_balance = due - apply;
        items.push(AllocatedInvoiceOutput {
            id: inv.id,
            allocated: to_f64(apply),
            remaining_balance: to_f64(rem_balance),
            fully_settled: rem_balance <= Decimal::ZERO,
        });
    }

    PaymentAllocationOutput {
        total_allocated: to_f64(total_allocated),
        unallocated_excess: to_f64(remaining),
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(v: &str) -> Decimal {
        v.parse::<Decimal>().expect("valid test decimal")
    }

    #[test]
    fn excludes_voided_ledgers_and_tracks_overdue_aggregates() {
        let out = aggregate_customer_ledgers(&LedgerAggregateInput {
            today_ymd: "2026-12-06".to_string(),
            ledgers: vec![
                LedgerEntryInput {
                    id: 1,
                    company_name: "Acme".into(),
                    amount: d("100.10"),
                    paid_amount: d("0"),
                    balance_due: d("100.10"),
                    status: "pending".into(),
                    due_date: Some("2026-12-01".into()),
                    void_at: None,
                    transaction_type: None,
                    is_reversal: false,
                },
                LedgerEntryInput {
                    id: 2,
                    company_name: "Acme".into(),
                    amount: d("50.25"),
                    paid_amount: d("10.00"),
                    balance_due: d("40.25"),
                    status: "partial".into(),
                    due_date: Some("2026-12-20".into()),
                    void_at: None,
                    transaction_type: None,
                    is_reversal: false,
                },
                LedgerEntryInput {
                    id: 3,
                    company_name: "Acme".into(),
                    amount: d("999.00"),
                    paid_amount: d("0"),
                    balance_due: d("999.00"),
                    status: "void".into(),
                    due_date: Some("2026-12-01".into()),
                    void_at: Some("2026-12-02".into()),
                    transaction_type: None,
                    is_reversal: false,
                },
                LedgerEntryInput {
                    id: 4,
                    company_name: "Acme".into(),
                    amount: d("10.00"),
                    paid_amount: d("0"),
                    balance_due: d("10.00"),
                    status: "pending".into(),
                    due_date: Some("2026-12-01".into()),
                    void_at: None,
                    transaction_type: Some("credit_note".into()),
                    is_reversal: true,
                },
            ],
        });
        assert_eq!(out.summary.total_entries, 3);
        assert_eq!(out.summary.total_outstanding, 130.35);
        assert_eq!(out.company_aggregates[0].overdue, 100.10);
        assert_eq!(out.company_aggregates[0].pending, 2);
    }

    #[test]
    fn allocates_company_payment_fifo_without_cent_drift() {
        let res = allocate_company_payment(&PaymentAllocationInput {
            payment_amount: d("120.00"),
            invoices: vec![
                OpenInvoiceInput {
                    id: 20,
                    balance_due: d("80.55"),
                    sort_date: Some("2026-12-05".into()),
                    transaction_type: None,
                    is_reversal: false,
                },
                OpenInvoiceInput {
                    id: 10,
                    balance_due: d("50.25"),
                    sort_date: Some("2026-12-01".into()),
                    transaction_type: None,
                    is_reversal: false,
                },
            ],
        });
        assert_eq!(res.items[0].id, 10);
        assert_eq!(res.items[0].allocated, 50.25);
        assert!(res.items[0].fully_settled);
        assert_eq!(res.items[1].id, 20);
        assert_eq!(res.items[1].allocated, 69.75);
        assert_eq!(res.items[1].remaining_balance, 10.80);
        assert!(!res.items[1].fully_settled);
        assert_eq!(res.total_allocated, 120.0);
        assert_eq!(res.unallocated_excess, 0.0);
    }

    mod property_tests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(96))]

            #[test]
            fn prop_fifo_allocation_conserves_payment_and_orders_strictly(
                payment_cents in 0i64..=10_000_000,
                invoices_spec in prop::collection::vec(
                    (1i64..=1000, 0i64..=500_000, prop::option::of("[0-9]{4}-[01][0-9]-[0-2][0-9]")),
                    0..=25,
                ),
            ) {
                let mut seen_ids = std::collections::HashSet::new();
                let invoices: Vec<OpenInvoiceInput> = invoices_spec
                    .into_iter()
                    .filter(|(id, _, _)| seen_ids.insert(*id))
                    .map(|(id, cents, sort_date)| OpenInvoiceInput {
                        id,
                        balance_due: Decimal::new(cents, 2),
                        sort_date,
                        transaction_type: None,
                        is_reversal: false,
                    })
                    .collect();

                let out = allocate_company_payment(&PaymentAllocationInput {
                    payment_amount: Decimal::new(payment_cents, 2),
                    invoices: invoices.clone(),
                });

                let payment_f64 = to_f64(Decimal::new(payment_cents, 2));
                prop_assert!(((out.total_allocated + out.unallocated_excess) - payment_f64).abs() <= 0.011);

                let due_by_id: std::collections::HashMap<i64, f64> = invoices
                    .iter()
                    .map(|inv| (inv.id, to_f64(inv.balance_due)))
                    .collect();

                let mut saw_partial = false;
                for item in &out.items {
                    let due = due_by_id.get(&item.id).copied().unwrap_or(0.0);
                    prop_assert!(item.allocated >= 0.0);
                    prop_assert!(item.allocated <= due + 0.001);
                    if saw_partial {
                        prop_assert_eq!(item.allocated, 0.0);
                    }
                    if !item.fully_settled {
                        saw_partial = true;
                    }
                }
            }

            #[test]
            fn prop_aggregate_ignores_voided_ledgers(
                active_cents in prop::collection::vec(1i64..=500_000, 0..=15),
                void_cents in prop::collection::vec(1i64..=500_000, 1..=10),
            ) {
                let base_entries: Vec<LedgerEntryInput> = active_entries(&active_cents);
                let mut with_voids = base_entries.clone();
                for (idx, c) in void_cents.into_iter().enumerate() {
                    with_voids.push(LedgerEntryInput {
                        id: 10_000 + idx as i64,
                        company_name: "Acme".to_string(),
                        amount: Decimal::new(c, 2),
                        paid_amount: Decimal::ZERO,
                        balance_due: Decimal::new(c, 2),
                        status: "void".to_string(),
                        due_date: Some("2026-12-01".to_string()),
                        void_at: Some("2026-12-02".to_string()),
                        transaction_type: None,
                        is_reversal: false,
                    });
                }

                let a = aggregate_customer_ledgers(&LedgerAggregateInput {
                    today_ymd: "2026-12-06".to_string(),
                    ledgers: base_entries,
                });
                let b = aggregate_customer_ledgers(&LedgerAggregateInput {
                    today_ymd: "2026-12-06".to_string(),
                    ledgers: with_voids,
                });
                prop_assert_eq!(a.summary, b.summary);
            }
        }

        fn active_entries(cents: &[i64]) -> Vec<LedgerEntryInput> {
            cents
                .iter()
                .enumerate()
                .map(|(i, &c)| LedgerEntryInput {
                    id: i as i64 + 1,
                    company_name: "Acme".to_string(),
                    amount: Decimal::new(c, 2),
                    paid_amount: Decimal::ZERO,
                    balance_due: Decimal::new(c, 2),
                    status: "pending".to_string(),
                    due_date: Some("2026-12-01".to_string()),
                    void_at: None,
                    transaction_type: None,
                    is_reversal: false,
                })
                .collect()
        }
    }
}
