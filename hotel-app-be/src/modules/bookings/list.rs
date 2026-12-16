//! Booking list query planning.
//!
//! Keeps filter and sort SQL construction separate from handler orchestration.

use chrono::{Datelike, NaiveDate};

use crate::core::sorting::{
    DEFAULT_MAX_SORT_KEYS, SortColumn, SortDirection, SortExpr, resolve_sort,
};
use crate::models::BookingPaginationParams;
use crate::utils::pagination::Pagination;

const BOOKING_SORT_COLUMNS: &[SortColumn] = &[
    SortColumn::new(
        "check_in_date",
        SortExpr::Column("b.check_in_date"),
        SortDirection::Desc,
    ),
    SortColumn::new(
        "check_out_date",
        SortExpr::Column("b.check_out_date"),
        SortDirection::Desc,
    ),
    SortColumn::new(
        "guest_name",
        SortExpr::Column("g.nick_name"),
        SortDirection::Asc,
    ),
    SortColumn::new(
        "room_number",
        SortExpr::NaturalRoom("r.room_number"),
        SortDirection::Asc,
    )
    .with_nulls_last(),
    SortColumn::new("status", SortExpr::Column("b.status"), SortDirection::Asc),
    SortColumn::new(
        "folio_number",
        SortExpr::Column("b.booking_number"),
        SortDirection::Asc,
    )
    .with_aliases(&["booking_number"]),
    SortColumn::new(
        "invoice_number",
        SortExpr::Column("invoice_number"),
        SortDirection::Asc,
    )
    .with_nulls_last()
    .with_full_query(),
    SortColumn::new(
        "created_at",
        SortExpr::Column("b.created_at"),
        SortDirection::Desc,
    ),
    SortColumn::new(
        "total_amount",
        SortExpr::Column("b.total_amount"),
        SortDirection::Desc,
    ),
    SortColumn::new(
        "balance_due",
        SortExpr::Column("balance_due"),
        SortDirection::Desc,
    )
    .with_full_query(),
];

/// Dynamic SQL and bind values for the booking list endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingListQuery {
    pub count_sql: String,
    pub data_sql: String,
    pub binds: BookingListBinds,
}

/// Bind values are stored in SQL placeholder order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BookingListBinds {
    pub status: Option<String>,
    pub search: Option<String>,
    pub room_number: Option<String>,
    pub payment_method: Option<String>,
    // Payment-date window. Bound immediately after `payment_method` because the
    // EXISTS that matches a payment of the given method also constrains its date.
    pub payment_date_from: Option<NaiveDate>,
    pub payment_date_to: Option<NaiveDate>,
    pub online_channel: Option<String>,
    pub date_search: Option<NaiveDate>,
    pub check_in_from: Option<NaiveDate>,
    pub check_in_to: Option<NaiveDate>,
    pub month_search_first_day: Option<NaiveDate>,
    pub month_search_last_day: Option<NaiveDate>,
}

/// Build the SQL query text and ordered bind values for booking lists.
pub fn build_booking_list_query(
    params: &BookingPaginationParams,
    base_query: &str,
    pagination: Pagination,
) -> BookingListQuery {
    let search = params.search.as_deref().filter(|s| !s.trim().is_empty());
    let status = params.status.as_deref().filter(|s| !s.trim().is_empty());
    let room_number = params
        .room_number
        .as_deref()
        .filter(|s| !s.trim().is_empty());
    let payment_method = params
        .payment_method
        .as_deref()
        .filter(|s| !s.trim().is_empty());
    let online_channel = params
        .online_channel
        .as_deref()
        .filter(|s| !s.trim().is_empty());

    let like_op = like_operator();
    let mut conditions: Vec<String> = Vec::new();
    let mut param_idx = 0i32;
    let mut binds = BookingListBinds::default();

    // Status: explicit filter, "all" to include every status, or default exclude voided.
    if let Some(s) = status {
        if s.eq_ignore_ascii_case("all") {
            // Include every status, including voided.
        } else {
            param_idx += 1;
            conditions.push(format!("b.status = {}", param_placeholder(param_idx)));
            binds.status = Some(s.to_string());
        }
    } else {
        conditions.push("b.status != 'voided'".to_string());
    }

    if let Some(s) = search {
        param_idx += 1;
        let p = param_placeholder(param_idx);
        conditions.push(format!(
            "(CAST(b.id AS TEXT) {like_op} {p} ESCAPE '\\' \
              OR g.nick_name {like_op} {p} ESCAPE '\\' \
              OR b.booking_number {like_op} {p} ESCAPE '\\' \
              OR b.folio_number {like_op} {p} ESCAPE '\\' \
              OR r.room_number {like_op} {p} ESCAPE '\\' \
              OR ('room ' || r.room_number) {like_op} {p} ESCAPE '\\' \
              OR ('rm ' || r.room_number) {like_op} {p} ESCAPE '\\' \
              OR EXISTS (SELECT 1 FROM invoices inv WHERE inv.booking_id = b.id AND inv.invoice_number {like_op} {p} ESCAPE '\\') \
              OR EXISTS (SELECT 1 FROM booking_channels bc WHERE bc.id = b.booking_channel_id AND bc.name {like_op} {p} ESCAPE '\\') \
              OR EXISTS (SELECT 1 FROM booking_groups bgs WHERE bgs.id = b.booking_group_id AND bgs.group_number {like_op} {p} ESCAPE '\\') \
              OR EXISTS ( \
                  SELECT 1 FROM customer_ledgers cl \
                  WHERE cl.booking_id = b.id \
                    AND ( \
                        CAST(cl.id AS TEXT) {like_op} {p} ESCAPE '\\' \
                        OR COALESCE(cl.invoice_number, '') {like_op} {p} ESCAPE '\\' \
                        OR COALESCE(cl.folio_number, '') {like_op} {p} ESCAPE '\\' \
                        OR COALESCE(cl.reference_number, '') {like_op} {p} ESCAPE '\\' \
                        OR COALESCE(cl.transaction_code, '') {like_op} {p} ESCAPE '\\' \
                        OR COALESCE(cl.payment_reference, '') {like_op} {p} ESCAPE '\\' \
                        OR COALESCE(cl.company_name, '') {like_op} {p} ESCAPE '\\' \
                        OR COALESCE(cl.contact_person, '') {like_op} {p} ESCAPE '\\' \
                        OR COALESCE(cl.description, '') {like_op} {p} ESCAPE '\\' \
                        OR COALESCE(cl.room_number, '') {like_op} {p} ESCAPE '\\' \
                    ) \
              ))"
        ));
        binds.search = Some(format!(
            "%{}%",
            crate::utils::sanitization::Sanitizer::escape_like_pattern(s.trim())
        ));
    }

    if let Some(rn) = room_number {
        param_idx += 1;
        let p = param_placeholder(param_idx);
        conditions.push(format!("r.room_number {like_op} {p} ESCAPE '\\'"));
        binds.room_number = Some(format!(
            "%{}%",
            crate::utils::sanitization::Sanitizer::escape_like_pattern(rn.trim())
        ));
    }

    // When a payment method is filtered, the date filter targets the *payment*
    // date (the `payments.created_at` day, in hotel-local time via the session
    // timezone) instead of the booking's stay window. So a "23 Jun + Visa" filter
    // returns bookings that took a Visa payment on 23 Jun, not bookings merely
    // staying on 23 Jun that happen to carry a Visa payment from another day.
    let (pay_date_from, pay_date_to) = if payment_method.is_some() {
        payment_date_window(params)
    } else {
        (None, None)
    };
    let payment_date_active = pay_date_from.is_some() || pay_date_to.is_some();

    if let Some(pm) = payment_method {
        param_idx += 1;
        let p = param_placeholder(param_idx);
        binds.payment_method = Some(pm.trim().to_string());

        // EXISTS predicate over the booking's non-void payments of this method.
        // LOWER() on both sides keeps the (free-typed) filter case-insensitive.
        // The same placeholder is referenced twice — both PostgreSQL ($N) and
        let mut pay_exists = format!(
            "LOWER(pay.payment_method) = LOWER({p}) \
             AND pay.status NOT IN ('void', 'voided', 'failed')"
        );

        // Fold the payment-date window into the EXISTS so a single payment row
        // must satisfy both the method and the date. Placeholders are assigned
        // here (right after the method bind) to keep numbering aligned with the
        // bind order in `apply_binds!`.
        if let Some(from) = pay_date_from {
            param_idx += 1;
            let dp = param_placeholder(param_idx);
            pay_exists.push_str(&format!(" AND {} >= {dp}", date_cast("pay.created_at")));
            binds.payment_date_from = Some(from);
        }
        if let Some(to) = pay_date_to {
            param_idx += 1;
            let dp = param_placeholder(param_idx);
            pay_exists.push_str(&format!(" AND {} <= {dp}", date_cast("pay.created_at")));
            binds.payment_date_to = Some(to);
        }

        if payment_date_active {
            // A date constraint requires an actual payment row on that day; the
            // booking's own `payment_method` column carries no date, so it can't
            // participate.
            conditions.push(format!(
                "EXISTS (SELECT 1 FROM payments pay WHERE pay.booking_id = b.id AND {pay_exists})"
            ));
        } else {
            // No date filter: match the booking's own payment_method column OR any
            // non-void payment recorded against it. Methods like MAE/DuitNow are
            // frequently captured as `payments` rows at check-in/checkout and never
            // written back to `bookings.payment_method`, so a column-only match
            // misses them.
            conditions.push(format!(
                "(LOWER(b.payment_method) = LOWER({p}) \
                  OR EXISTS (SELECT 1 FROM payments pay \
                             WHERE pay.booking_id = b.id AND {pay_exists}))"
            ));
        }
    }

    // Online booking channel. Three places carry the channel, and a booking may
    // only have one of them:
    //
    // * `bookings.booking_channel_id` — the structured link, set by the guest
    //   web-booking module and by the staff edit form's Channel select;
    // * `bookings.remarks` — the channel name as a free-text prefix
    //   (e.g. "Booking.com - Ref: ABC123");
    // * `bookings.source` — a coarse token ('website', 'walk_in', 'online').
    //
    // Matching `source`/`remarks` alone made every web booking unfindable:
    // guest_booking writes `source = 'website'` plus the "Direct Website"
    // channel id, and no ILIKE of the channel's own name ("Direct Website")
    // matches the token 'website'. The EXISTS resolves the id to its name so
    // the filter agrees with the channel label the list actually displays.
    if let Some(oc) = online_channel {
        param_idx += 1;
        let p = param_placeholder(param_idx);
        conditions.push(format!(
            "(b.source {like_op} {p} ESCAPE '\\' OR b.remarks {like_op} {p} ESCAPE '\\' \
              OR EXISTS (SELECT 1 FROM booking_channels bc WHERE bc.id = b.booking_channel_id AND bc.name {like_op} {p} ESCAPE '\\'))"
        ));
        binds.online_channel = Some(format!(
            "%{}%",
            crate::utils::sanitization::Sanitizer::escape_like_pattern(oc.trim())
        ));
    }

    if matches!(params.company_billed, Some(true)) {
        conditions.push("b.company_id IS NOT NULL".to_string());
    }

    // Bookings board view. The predicate comes from the same function the
    // summary counts are built from, so "76 due" opens exactly those 76 rows.
    // A view always excludes voided bookings, even alongside `status=all`,
    // because the summary it has to agree with does.
    let board_view = params
        .view
        .as_deref()
        .and_then(super::summary::board_view_filter);
    if let Some(ref filter) = board_view {
        conditions.push(format!("({})", filter.predicate));
        if status.is_some_and(|s| s.eq_ignore_ascii_case("all")) {
            conditions.push("b.status <> 'voided'".to_string());
        }
    }

    // Month filter: skipped when the date has been redirected to the payment date above.
    // Month filter: find bookings overlapping the specified month.
    if payment_date_active {
        // Stay-window filtering is intentionally suppressed: the selected date is
        // applied to the payment, not the stay.
    } else if let Some(ms) = params.month_search {
        // Month filter: find bookings overlapping the specified month.
        // ms is a date in YYYY-MM-01 format (first day of the month).
        // We compute the last day of the month for the range check.
        let year = ms.year();
        let month = ms.month();
        // Clamp instead of unwrap: chrono parses extended years from the query
        // string (e.g. +262142-12-01), and from_ymd_opt(MAX_YEAR + 1, ..) is None.
        let last_day = if month == 12 {
            chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1)
                .and_then(|d| d.pred_opt())
                .unwrap_or(chrono::NaiveDate::MAX)
        } else {
            chrono::NaiveDate::from_ymd_opt(year, month + 1, 1)
                .and_then(|d| d.pred_opt())
                .unwrap_or(chrono::NaiveDate::MAX)
        };
        param_idx += 1;
        let last_p = param_placeholder(param_idx);
        param_idx += 1;
        let first_p = param_placeholder(param_idx);
        let col_in = date_cast("b.check_in_date");
        let col_out = date_cast("b.check_out_date");
        conditions.push(format!(
            "({col_in} <= {last_p} AND ({col_out} > {first_p} OR ({col_in} = {col_out} AND {col_in} >= {first_p})))"
        ));
        binds.month_search_first_day = Some(ms);
        binds.month_search_last_day = Some(last_day);
    } else if let Some(ds) = params.date_search {
        param_idx += 1;
        let p = param_placeholder(param_idx);
        let col_in = date_cast("b.check_in_date");
        let col_out = date_cast("b.check_out_date");
        conditions.push(format!(
            "({col_in} <= {p} AND ({col_out} > {p} OR ({col_in} = {col_out} AND {col_in} = {p})))"
        ));
        binds.date_search = Some(ds);
    } else {
        if let (Some(from), Some(to)) = (params.check_in_from, params.check_in_to) {
            param_idx += 1;
            let from_p = param_placeholder(param_idx);
            param_idx += 1;
            let to_p = param_placeholder(param_idx);
            let col_in = date_cast("b.check_in_date");
            let col_out = date_cast("b.check_out_date");
            let window_pred = format!(
                "(({col_in} <= {to_p} AND {col_out} > {from_p}) \
                  OR ({col_in} = {col_out} AND {col_in} >= {from_p} AND {col_in} <= {to_p}))"
            );
            if params.include_in_house.unwrap_or(false) {
                conditions.push(format!(
                    "(b.status IN ('checked_in', 'auto_checked_in') OR {window_pred})"
                ));
            } else {
                conditions.push(window_pred);
            }
            binds.check_in_from = Some(from);
            binds.check_in_to = Some(to);
        } else if let Some(from) = params.check_in_from {
            param_idx += 1;
            let p = param_placeholder(param_idx);
            let col = date_cast("b.check_in_date");
            conditions.push(format!("{col} >= {p}"));
            binds.check_in_from = Some(from);
        } else if let Some(to) = params.check_in_to {
            param_idx += 1;
            let p = param_placeholder(param_idx);
            let col = date_cast("b.check_in_date");
            conditions.push(format!("{col} <= {p}"));
            binds.check_in_to = Some(to);
        }
    }

    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };

    let resolved_sort = resolve_sort(
        params.sort.as_deref(),
        params.sort_by.as_deref(),
        params.sort_order.as_deref(),
        BOOKING_SORT_COLUMNS,
        &[("created_at", SortDirection::Desc)],
        "b.id DESC",
        DEFAULT_MAX_SORT_KEYS,
    );

    // The count query joins only guests and rooms. A balance view's predicate
    // reads `bk_charge` / `bk_pay`, which live in the data query's base — so
    // when such a view is active the count has to bring those LATERALs along or
    // the alias is unresolved.
    let count_balance_joins = match board_view {
        Some(ref f) if f.needs_balance_joins => super::summary::BALANCE_LATERAL_JOINS,
        _ => "",
    };
    let count_sql = format!(
        "SELECT COUNT(*) FROM bookings b \
         INNER JOIN guests g ON b.guest_id = g.id \
         INNER JOIN rooms r ON b.room_id = r.id {}{}",
        count_balance_joins, where_clause
    );
    // The data query carries NO windowed total. An earlier version injected
    // `COUNT(*) OVER()` here to fetch the page and its total in one round-trip,
    // but a window function is evaluated over the whole filtered set before
    // LIMIT applies, so it blocks LIMIT pushdown: the planner abandons the
    // `idx_bookings_dates` backward index scan for a sequential scan and drives
    // all four LATERAL joins across every matching row to return one page.
    //
    // Measured on a 2,756-booking dataset, default unfiltered list, page 1 of 50
    // (EXPLAIN (ANALYZE, BUFFERS), 3 runs, warm cache):
    //
    //     with COUNT(*) OVER():  22,552 shared buffers   13.3-18.2 ms
    //     page query alone:         718 shared buffers    0.52 ms
    //     + standalone count_sql: 1,031 shared buffers    0.87 ms
    //
    // So the "saved" round-trip cost 12.9x the buffer traffic. Buffer counts are
    // deterministic and identical on every repetition; the timings are the
    // observed range. The effect scales with how many rows the filter admits, so
    // it is worst on exactly the view the page opens on and negligible on a
    // selective search.
    //
    // `count_sql` is now always issued (see `BookingRepository`), not just as an
    // empty-page fallback. It stays cheap because it omits the LATERAL joins.
    let can_push_pagination_before_laterals = pagination.offset > 0
        && !board_view.as_ref().is_some_and(|f| f.needs_balance_joins)
        && !resolved_sort.requires_full_query
        && !base_query.trim_start().starts_with("WITH ");

    let data_sql = if can_push_pagination_before_laterals {
        // Resolve the requested page of booking ids before evaluating the five
        // LATERAL balance/invoice subqueries so deep OFFSET pages do not compute
        // LATERAL joins for rows discarded by OFFSET.
        format!(
            "WITH _paged_bookings AS (\
                SELECT b.id FROM bookings b \
                INNER JOIN guests g ON b.guest_id = g.id \
                INNER JOIN rooms r ON b.room_id = r.id \
                {where_clause} \
                ORDER BY {} \
                LIMIT {} OFFSET {}\
             ) \
             {base_query} \
             INNER JOIN _paged_bookings _pb ON _pb.id = b.id \
             ORDER BY {}",
            resolved_sort.order_by, pagination.page_size, pagination.offset, resolved_sort.order_by
        )
    } else {
        format!(
            "{}{} ORDER BY {} LIMIT {} OFFSET {}",
            base_query,
            where_clause,
            resolved_sort.order_by,
            pagination.page_size,
            pagination.offset
        )
    };

    BookingListQuery {
        count_sql,
        data_sql,
        binds,
    }
}

fn param_placeholder(idx: i32) -> String {
    format!("${}", idx)
}

fn like_operator() -> &'static str {
    "ILIKE"
}

/// Resolve the payment-date window from the request's date filters.
///
/// The frontend sends either a single `date_search` or a `check_in_from`/
/// `check_in_to` range. When a payment method is also filtered, that date is
/// reinterpreted as the payment date: a single day collapses to an inclusive
/// `[day, day]` window; a range is carried through as-is (either bound optional).
fn payment_date_window(params: &BookingPaginationParams) -> (Option<NaiveDate>, Option<NaiveDate>) {
    if let Some(ds) = params.date_search {
        (Some(ds), Some(ds))
    } else {
        (params.check_in_from, params.check_in_to)
    }
}

fn date_cast(col: &str) -> String {
    format!("{}::date", col)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> BookingPaginationParams {
        BookingPaginationParams {
            page: None,
            page_size: None,
            search: None,
            status: None,
            room_number: None,
            payment_method: None,
            online_channel: None,
            company_billed: None,
            date_search: None,
            check_in_from: None,
            check_in_to: None,
            include_in_house: None,
            month_search: None,
            view: None,
            sort_by: None,
            sort_order: None,
            sort: None,
        }
    }

    fn pagination() -> Pagination {
        Pagination {
            page: 1,
            page_size: 50,
            offset: 0,
        }
    }

    #[test]
    fn default_query_excludes_voided_bookings() {
        let query = build_booking_list_query(&params(), "SELECT * FROM bookings b ", pagination());

        assert!(query.count_sql.contains("WHERE b.status != 'voided'"));
        assert!(query.data_sql.ends_with(
            "WHERE b.status != 'voided' ORDER BY b.created_at DESC, b.id DESC LIMIT 50 OFFSET 0"
        ));
        assert_eq!(query.binds, BookingListBinds::default());
    }

    #[test]
    fn status_all_keeps_voided_bookings_visible() {
        let mut params = params();
        params.status = Some("all".to_string());

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());

        assert!(!query.count_sql.contains("b.status !="));
        assert!(!query.count_sql.contains("b.status ="));
        assert_eq!(query.binds.status, None);
    }

    #[test]
    fn filters_are_bound_in_placeholder_order() {
        let mut params = params();
        params.status = Some("confirmed".to_string());
        params.search = Some("  INV-10  ".to_string());
        params.room_number = Some(" 101 ".to_string());
        params.check_in_from = NaiveDate::from_ymd_opt(2026, 5, 1);
        params.check_in_to = NaiveDate::from_ymd_opt(2026, 5, 31);

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());

        assert!(
            query
                .count_sql
                .contains(&format!("b.status = {}", param_placeholder(1)))
        );
        assert!(query.count_sql.contains(&format!(
            "g.nick_name {} {}",
            like_operator(),
            param_placeholder(2)
        )));
        assert!(query.count_sql.contains(&format!(
            "CAST(b.id AS TEXT) {} {}",
            like_operator(),
            param_placeholder(2)
        )));
        assert!(query.count_sql.contains(&format!(
            "r.room_number {} {}",
            like_operator(),
            param_placeholder(3)
        )));
        assert!(query.count_sql.contains(&format!(
            "{} <= {}",
            date_cast("b.check_in_date"),
            param_placeholder(5)
        )));
        assert!(query.count_sql.contains(&format!(
            "{} > {}",
            date_cast("b.check_out_date"),
            param_placeholder(4)
        )));
        assert_eq!(query.binds.status.as_deref(), Some("confirmed"));
        assert_eq!(query.binds.search.as_deref(), Some("%INV-10%"));
        assert_eq!(query.binds.room_number.as_deref(), Some("%101%"));
        assert_eq!(query.binds.date_search, None);
        assert_eq!(query.binds.check_in_from, params.check_in_from);
        assert_eq!(query.binds.check_in_to, params.check_in_to);
    }

    #[test]
    fn payment_method_filter_binds_after_room_number() {
        let mut params = params();
        params.room_number = Some("101".to_string());
        params.payment_method = Some(" Cash ".to_string());

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());

        assert!(query.count_sql.contains(&format!(
            "r.room_number {} {}",
            like_operator(),
            param_placeholder(1)
        )));
        assert!(query.count_sql.contains(&format!(
            "LOWER(b.payment_method) = LOWER({})",
            param_placeholder(2)
        )));
        // The payments-table branch reuses the same numbered placeholder.
        assert!(query.count_sql.contains(&format!(
            "LOWER(pay.payment_method) = LOWER({})",
            param_placeholder(2)
        )));
        assert_eq!(query.binds.payment_method.as_deref(), Some("Cash"));
    }

    #[test]
    fn payment_method_with_date_search_filters_by_payment_date() {
        let mut params = params();
        params.payment_method = Some("Visa".to_string());
        params.date_search = NaiveDate::from_ymd_opt(2026, 6, 23);

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());

        // The method is bound first ($1), then the payment-date window ($2 = $3 = day).
        let pay_date = date_cast("pay.created_at");
        assert!(query.count_sql.contains(&format!(
            "EXISTS (SELECT 1 FROM payments pay WHERE pay.booking_id = b.id AND LOWER(pay.payment_method) = LOWER({})",
            param_placeholder(1)
        )));
        assert!(
            query
                .count_sql
                .contains(&format!("{pay_date} >= {}", param_placeholder(2)))
        );
        assert!(
            query
                .count_sql
                .contains(&format!("{pay_date} <= {}", param_placeholder(3)))
        );
        // The stay-window date filter must NOT be applied.
        assert!(!query.count_sql.contains(&date_cast("b.check_in_date")));
        assert_eq!(query.binds.payment_method.as_deref(), Some("Visa"));
        assert_eq!(query.binds.payment_date_from, params.date_search);
        assert_eq!(query.binds.payment_date_to, params.date_search);
        assert_eq!(query.binds.date_search, None);
    }

    #[test]
    fn payment_method_with_date_range_filters_payment_date_range() {
        let mut params = params();
        params.payment_method = Some("Cash".to_string());
        params.check_in_from = NaiveDate::from_ymd_opt(2026, 6, 1);
        params.check_in_to = NaiveDate::from_ymd_opt(2026, 6, 30);

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());
        let pay_date = date_cast("pay.created_at");

        assert!(
            query
                .count_sql
                .contains(&format!("{pay_date} >= {}", param_placeholder(2)))
        );
        assert!(
            query
                .count_sql
                .contains(&format!("{pay_date} <= {}", param_placeholder(3)))
        );
        assert!(!query.count_sql.contains(&date_cast("b.check_in_date")));
        assert_eq!(query.binds.payment_date_from, params.check_in_from);
        assert_eq!(query.binds.payment_date_to, params.check_in_to);
        assert_eq!(query.binds.check_in_from, None);
        assert_eq!(query.binds.check_in_to, None);
    }

    #[test]
    fn payment_method_without_date_keeps_column_or_payment_match() {
        let mut params = params();
        params.payment_method = Some("Visa".to_string());

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());

        // No date filter → preserve the column-OR-payment match (no date predicate).
        assert!(query.count_sql.contains(&format!(
            "LOWER(b.payment_method) = LOWER({})",
            param_placeholder(1)
        )));
        assert!(!query.count_sql.contains(&date_cast("pay.created_at")));
        assert_eq!(query.binds.payment_date_from, None);
        assert_eq!(query.binds.payment_date_to, None);
    }

    #[test]
    fn online_channel_filter_matches_source_remarks_or_linked_channel() {
        let mut params = params();
        params.online_channel = Some("  Booking.com  ".to_string());

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());
        let p = param_placeholder(1);

        let like = like_operator();
        assert!(query.count_sql.contains(&format!(
            "(b.source {like} {p} ESCAPE '\\' OR b.remarks {like} {p} ESCAPE '\\'"
        )));
        // A booking whose channel is only recorded as `booking_channel_id`
        // (every guest web booking) must still match by channel name.
        assert!(query.count_sql.contains(&format!(
            "EXISTS (SELECT 1 FROM booking_channels bc WHERE bc.id = b.booking_channel_id AND bc.name {like} {p} ESCAPE '\\')"
        )));
        assert_eq!(query.binds.online_channel.as_deref(), Some("%Booking.com%"));
    }

    #[test]
    fn text_search_matches_booking_channel_name() {
        let mut params = params();
        params.search = Some("Direct Website".to_string());

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());
        let p = param_placeholder(1);

        assert!(query.count_sql.contains(&format!(
            "EXISTS (SELECT 1 FROM booking_channels bc WHERE bc.id = b.booking_channel_id AND bc.name {} {} ESCAPE '\\')",
            like_operator(),
            p
        )));
        assert_eq!(query.binds.search.as_deref(), Some("%Direct Website%"));
    }

    #[test]
    fn text_search_matches_room_prefix_phrases() {
        let mut params = params();
        params.search = Some("room 103".to_string());

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());
        let p = param_placeholder(1);

        assert!(query.count_sql.contains(&format!(
            "('room ' || r.room_number) {} {} ESCAPE '\\'",
            like_operator(),
            p
        )));
        assert!(query.count_sql.contains(&format!(
            "('rm ' || r.room_number) {} {} ESCAPE '\\'",
            like_operator(),
            p
        )));
        assert_eq!(query.binds.search.as_deref(), Some("%room 103%"));
    }

    #[test]
    fn date_range_filters_bookings_that_overlap_the_stay_window() {
        let mut params = params();
        params.check_in_from = NaiveDate::from_ymd_opt(2026, 6, 14);
        params.check_in_to = NaiveDate::from_ymd_opt(2026, 6, 18);

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());
        let col_in = date_cast("b.check_in_date");
        let col_out = date_cast("b.check_out_date");

        assert!(query.count_sql.contains(&format!(
            "({col_in} <= {} AND {col_out} > {})",
            param_placeholder(2),
            param_placeholder(1)
        )));
        assert!(query.count_sql.contains(&format!(
            "({col_in} = {col_out} AND {col_in} >= {} AND {col_in} <= {})",
            param_placeholder(1),
            param_placeholder(2)
        )));
        assert_eq!(query.binds.check_in_from, params.check_in_from);
        assert_eq!(query.binds.check_in_to, params.check_in_to);
    }

    #[test]
    fn date_search_overrides_range_filters() {
        let mut params = params();
        params.date_search = NaiveDate::from_ymd_opt(2026, 5, 26);
        params.check_in_from = NaiveDate::from_ymd_opt(2026, 5, 1);
        params.check_in_to = NaiveDate::from_ymd_opt(2026, 5, 31);

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());

        assert!(query.count_sql.contains(&format!(
            "{} <= {}",
            date_cast("b.check_in_date"),
            param_placeholder(1)
        )));
        assert_eq!(query.binds.date_search, params.date_search);
        assert_eq!(query.binds.check_in_from, None);
        assert_eq!(query.binds.check_in_to, None);
    }

    #[test]
    fn month_search_filters_bookings_overlapping_the_month() {
        let mut params = params();
        params.month_search = NaiveDate::from_ymd_opt(2026, 2, 1);

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());
        let col_in = date_cast("b.check_in_date");
        let col_out = date_cast("b.check_out_date");

        assert!(query.count_sql.contains(&format!(
            "({col_in} <= {last_p} AND ({col_out} > {first_p} OR ({col_in} = {col_out} AND {col_in} >= {first_p})))",
            last_p = param_placeholder(1),
            first_p = param_placeholder(2),
        )));
        assert_eq!(
            query.binds.month_search_first_day,
            NaiveDate::from_ymd_opt(2026, 2, 1)
        );
        // 2026 is not a leap year, so February's last day is the 28th.
        assert_eq!(
            query.binds.month_search_last_day,
            NaiveDate::from_ymd_opt(2026, 2, 28)
        );
    }

    #[test]
    fn month_search_handles_december_year_rollover() {
        let mut params = params();
        params.month_search = NaiveDate::from_ymd_opt(2026, 12, 1);

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());

        assert_eq!(
            query.binds.month_search_first_day,
            NaiveDate::from_ymd_opt(2026, 12, 1)
        );
        assert_eq!(
            query.binds.month_search_last_day,
            NaiveDate::from_ymd_opt(2026, 12, 31)
        );
    }

    #[test]
    fn month_search_overrides_date_search_and_range_filters() {
        let mut params = params();
        params.month_search = NaiveDate::from_ymd_opt(2026, 3, 1);
        params.date_search = NaiveDate::from_ymd_opt(2026, 5, 26);
        params.check_in_from = NaiveDate::from_ymd_opt(2026, 5, 1);
        params.check_in_to = NaiveDate::from_ymd_opt(2026, 5, 31);

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());

        assert_eq!(
            query.binds.month_search_first_day,
            NaiveDate::from_ymd_opt(2026, 3, 1)
        );
        assert_eq!(query.binds.date_search, None);
        assert_eq!(query.binds.check_in_from, None);
        assert_eq!(query.binds.check_in_to, None);
    }

    #[test]
    fn sort_options_are_whitelisted() {
        let mut params = params();
        params.sort_by = Some("guest_name".to_string());
        params.sort_order = Some("asc".to_string());

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());

        assert!(
            query
                .data_sql
                .ends_with("ORDER BY g.nick_name ASC, b.id DESC LIMIT 50 OFFSET 0")
        );

        params.sort_by = Some("created_at; DROP TABLE bookings".to_string());
        params.sort_order = Some("ASC".to_string());
        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());

        assert!(
            query
                .data_sql
                .ends_with("ORDER BY b.created_at DESC, b.id DESC LIMIT 50 OFFSET 0")
        );
    }

    #[test]
    fn multi_sort_supports_natural_room_and_disables_cte_pushdown_for_computed_columns() {
        let mut params = params();
        params.sort = Some("check_in_date:desc,room_number:asc,guest_name:asc".to_string());
        let query = build_booking_list_query(
            &params,
            "SELECT b.id FROM bookings b ",
            Pagination {
                page: 2,
                page_size: 50,
                offset: 50,
            },
        );
        assert!(query.data_sql.starts_with("WITH _paged_bookings AS ("));
        assert!(query.data_sql.contains(
            "ORDER BY b.check_in_date DESC, substring(r.room_number FROM '^[^0-9]*') ASC NULLS LAST"
        ));
        assert!(query.data_sql.contains("g.nick_name ASC, b.id DESC"));

        params.sort = Some("balance_due:desc,check_in_date:asc".to_string());
        let computed = build_booking_list_query(
            &params,
            "SELECT b.id FROM bookings b ",
            Pagination {
                page: 2,
                page_size: 50,
                offset: 50,
            },
        );
        assert!(!computed.data_sql.starts_with("WITH _paged_bookings AS ("));
        assert!(computed.data_sql.ends_with(
            "ORDER BY balance_due DESC, b.check_in_date ASC, b.id DESC LIMIT 50 OFFSET 50"
        ));
    }

    #[test]
    fn data_query_has_no_window_function_so_limit_can_push_down() {
        let query = build_booking_list_query(&params(), "SELECT * FROM bookings b ", pagination());

        // No windowed total on the data query: a window function is evaluated
        // over the whole filtered set and would stop LIMIT from pushing down to
        // an index scan. Regressing this costs ~12.9x the buffer traffic on the
        // default list view -- see the comment in build_booking_list_query.
        assert!(!query.data_sql.contains("OVER()"));
        assert!(!query.data_sql.contains("total_count"));
        assert!(query.data_sql.contains("LIMIT 50 OFFSET 0"));
        // The total comes from the standalone count, which stays a plain COUNT.
        assert!(query.count_sql.contains("SELECT COUNT(*)"));
        assert!(!query.count_sql.contains("OVER()"));
    }

    #[test]
    fn include_in_house_retains_checked_in_bookings_with_date_range() {
        let mut params = params();
        params.check_in_from = NaiveDate::from_ymd_opt(2026, 6, 14);
        params.check_in_to = NaiveDate::from_ymd_opt(2026, 6, 18);
        params.include_in_house = Some(true);

        let query = build_booking_list_query(&params, "SELECT * FROM bookings b ", pagination());
        assert!(
            query
                .count_sql
                .contains("b.status IN ('checked_in', 'auto_checked_in') OR")
        );
    }

    #[test]
    fn non_zero_offset_paginates_ids_in_cte_before_joining() {
        let query = build_booking_list_query(
            &params(),
            "SELECT b.id FROM bookings b ",
            Pagination {
                page: 2,
                page_size: 50,
                offset: 50,
            },
        );
        assert!(query.data_sql.starts_with("WITH _paged_bookings AS ("));
        assert!(
            query
                .data_sql
                .contains("INNER JOIN _paged_bookings _pb ON _pb.id = b.id")
        );
    }
}
