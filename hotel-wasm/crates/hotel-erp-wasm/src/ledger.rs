use std::collections::HashMap;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::pricing::{dec_from_f64, to_f64};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerEntryInput {
    pub id: i64,
    pub company_name: String,
    pub amount: f64,
    pub paid_amount: f64,
    pub balance_due: f64,
    pub status: String,
    pub due_date: Option<String>,
    pub void_at: Option<String>,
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenInvoiceInput {
    pub id: i64,
    pub balance_due: f64,
    pub sort_date: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentAllocationInput {
    pub payment_amount: f64,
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
        let amount = dec_from_f64(entry.amount);
        let paid = dec_from_f64(entry.paid_amount);
        let balance = dec_from_f64(entry.balance_due);

        total_entries += 1;
        total_amount += amount;
        total_paid += paid;
        total_outstanding += balance;
        match entry.status.as_str() {
            "pending" => pending_count += 1,
            "partial" => partial_count += 1,
            "overdue" => overdue_count += 1,
            _ => {}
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
        if balance > Decimal::ZERO {
            acc.pending += 1;
        }
        if is_entry_overdue_ui(entry, balance, today_part) {
            acc.overdue += balance;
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
    let mut remaining = dec_from_f64(input.payment_amount).max(Decimal::ZERO);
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
        let due = dec_from_f64(inv.balance_due).max(Decimal::ZERO);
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

    #[test]
    fn excludes_voided_ledgers_and_tracks_overdue_aggregates() {
        let out = aggregate_customer_ledgers(&LedgerAggregateInput {
            today_ymd: "2026-12-06".to_string(),
            ledgers: vec![
                LedgerEntryInput {
                    id: 1,
                    company_name: "Acme".into(),
                    amount: 100.10,
                    paid_amount: 0.0,
                    balance_due: 100.10,
                    status: "pending".into(),
                    due_date: Some("2026-12-01".into()),
                    void_at: None,
                },
                LedgerEntryInput {
                    id: 2,
                    company_name: "Acme".into(),
                    amount: 50.25,
                    paid_amount: 10.0,
                    balance_due: 40.25,
                    status: "partial".into(),
                    due_date: Some("2026-12-20".into()),
                    void_at: None,
                },
                LedgerEntryInput {
                    id: 3,
                    company_name: "Acme".into(),
                    amount: 999.0,
                    paid_amount: 0.0,
                    balance_due: 999.0,
                    status: "void".into(),
                    due_date: Some("2026-12-01".into()),
                    void_at: Some("2026-12-02".into()),
                },
            ],
        });
        assert_eq!(out.summary.total_entries, 2);
        assert_eq!(out.summary.total_outstanding, 140.35);
        assert_eq!(out.company_aggregates[0].overdue, 100.10);
        assert_eq!(out.company_aggregates[0].pending, 2);
    }

    #[test]
    fn allocates_company_payment_fifo_without_cent_drift() {
        let res = allocate_company_payment(&PaymentAllocationInput {
            payment_amount: 120.0,
            invoices: vec![
                OpenInvoiceInput {
                    id: 20,
                    balance_due: 80.55,
                    sort_date: Some("2026-12-05".into()),
                },
                OpenInvoiceInput {
                    id: 10,
                    balance_due: 50.25,
                    sort_date: Some("2026-12-01".into()),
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
}
