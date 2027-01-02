//! Analytics and reporting repository
//!
//! Query-heavy report generation for analytics dashboards.

use crate::core::db::{DbPool, DbRow, hotel_today};
use crate::core::error::ApiError;
use crate::core::tax_schedule_cache;
use crate::models::ReportQuery;
use crate::models::row_mappers;
use crate::utils::date::parse_date_flexible;
use crate::utils::report_labels::{payment_account_label, payment_journal_account_label};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::Row;

fn decimal_to_f64(value: Decimal) -> f64 {
    value.to_string().parse::<f64>().unwrap_or(0.0)
}

fn row_i64(row: &DbRow, col: &str) -> i64 {
    row.try_get::<i64, _>(col)
        .or_else(|_| row.try_get::<i32, _>(col).map(i64::from))
        .unwrap_or(0)
}

fn row_i32(row: &DbRow, col: &str) -> i32 {
    row.try_get::<i32, _>(col)
        .or_else(|_| row.try_get::<i64, _>(col).map(|value| value as i32))
        .unwrap_or(0)
}

pub async fn occupancy_report(pool: &DbPool) -> Result<serde_json::Value, ApiError> {
    let rooms_fut = async {
        sqlx::query_as::<_, (i64, i64)>(
            "SELECT COUNT(*), COUNT(*) FILTER (WHERE status = 'available') \
             FROM rooms WHERE is_active = true",
        )
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    };

    let bookings_fut = async {
        sqlx::query_as::<_, (i64, Decimal)>(
            r#"
            SELECT COUNT(DISTINCT room_id), COALESCE(SUM(total_amount), 0)
            FROM bookings
            WHERE status NOT IN ('voided', 'comp_void', 'no_show')
            AND check_in_date <= CURRENT_DATE
            AND check_out_date > CURRENT_DATE
            "#,
        )
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    };

    let ((total_rooms, available_rooms), (occupied_rooms, revenue)) =
        tokio::try_join!(rooms_fut, bookings_fut)?;

    let occupancy_rate = if total_rooms > 0 {
        (occupied_rooms as f64 / total_rooms as f64) * 100.0
    } else {
        0.0
    };

    Ok(serde_json::json!({
        "totalRooms": total_rooms,
        "occupiedRooms": occupied_rooms,
        "occupancyRate": occupancy_rate,
        "availableRooms": available_rooms,
        "utilization": occupancy_rate,
        "revenue": revenue.to_string().parse::<f64>().unwrap_or(0.0)
    }))
}

pub async fn booking_analytics(pool: &DbPool) -> Result<serde_json::Value, ApiError> {
    let totals_fut = async {
        sqlx::query_as::<_, (i64, Option<Decimal>)>(
            "SELECT COUNT(*), SUM(total_amount) \
             FROM bookings WHERE status NOT IN ('voided', 'comp_void', 'no_show')",
        )
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    };

    let by_type_fut = async {
        sqlx::query(
            r#"
            SELECT rt.name, COUNT(*) as count
            FROM bookings b
            INNER JOIN rooms r ON b.room_id = r.id
            INNER JOIN room_types rt ON r.room_type_id = rt.id
            WHERE b.status NOT IN ('voided', 'comp_void', 'no_show')
            GROUP BY rt.name
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    };

    let monthly_fut = async {
        sqlx::query(
            r#"
            SELECT
                to_char(month_start, 'Mon YYYY') as month_label,
                bookings,
                revenue
            FROM (
                SELECT
                    date_trunc('month', check_in_date)::date as month_start,
                    COUNT(*)::BIGINT as bookings,
                    COALESCE(SUM(total_amount), 0) as revenue
                FROM bookings
                WHERE status NOT IN ('voided', 'comp_void', 'no_show')
                  AND check_in_date >= (date_trunc('month', CURRENT_DATE) - INTERVAL '5 months')::date
                GROUP BY month_start
            ) trend
            ORDER BY month_start
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    };

    let peak_hour_fut = async {
        sqlx::query(
            r#"
            SELECT EXTRACT(HOUR FROM created_at)::INTEGER as hour, COUNT(*)::BIGINT as bookings
            FROM bookings
            WHERE status NOT IN ('voided', 'comp_void', 'no_show')
              AND created_at IS NOT NULL
            GROUP BY hour
            ORDER BY bookings DESC, hour
            LIMIT 6
            "#,
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))
    };

    let (
        (total_bookings, revenue_result),
        bookings_by_type_rows,
        monthly_trend_rows,
        peak_hour_rows,
    ) = tokio::try_join!(totals_fut, by_type_fut, monthly_fut, peak_hour_fut)?;

    let total_revenue = revenue_result.unwrap_or_default();

    let average_booking_value = if total_bookings > 0 {
        total_revenue / Decimal::from(total_bookings)
    } else {
        Decimal::ZERO
    };

    let bookings_by_room_type: serde_json::Map<String, serde_json::Value> = bookings_by_type_rows
        .into_iter()
        .map(|row| {
            let room_type: String = row.get("name");
            let count: i64 = row.get("count");
            (room_type, serde_json::Value::Number(count.into()))
        })
        .collect();

    let monthly_trends: Vec<serde_json::Value> = monthly_trend_rows
        .into_iter()
        .map(|row| {
            let month: String = row.get("month_label");
            let bookings = row_i64(&row, "bookings");
            let revenue = decimal_to_f64(row_mappers::get_decimal(&row, "revenue"));
            serde_json::json!({
                "month": month,
                "bookings": bookings,
                "revenue": revenue
            })
        })
        .collect();

    let peak_booking_hours: Vec<i32> = peak_hour_rows
        .into_iter()
        .map(|row| row_i32(&row, "hour"))
        .collect();

    Ok(serde_json::json!({
        "totalBookings": total_bookings,
        "averageBookingValue": decimal_to_f64(average_booking_value),
        "totalRevenue": decimal_to_f64(total_revenue),
        "bookingsByRoomType": bookings_by_room_type,
        "peakBookingHours": peak_booking_hours,
        "monthlyTrends": monthly_trends
    }))
}

pub async fn benchmark_report(pool: &DbPool) -> Result<serde_json::Value, ApiError> {
    let (occupancy, bookings) = tokio::try_join!(occupancy_report(pool), booking_analytics(pool))?;

    let total_rooms = occupancy
        .get("totalRooms")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let occupied_rooms = occupancy
        .get("occupiedRooms")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let occupancy_rate = occupancy
        .get("occupancyRate")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0);
    let total_revenue = bookings
        .get("totalRevenue")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0);
    let total_bookings = bookings
        .get("totalBookings")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let average_booking_value = bookings
        .get("averageBookingValue")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0);
    let revenue_per_room = if total_rooms > 0 {
        total_revenue / total_rooms as f64
    } else {
        0.0
    };
    let revenue_per_occupied_room = if occupied_rooms > 0 {
        total_revenue / occupied_rooms as f64
    } else {
        0.0
    };

    let occupancy_target = 70.0;
    let booking_value_target = 150.0;
    let revenue_per_room_target = 100.0;

    let performance_band = if occupancy_rate >= occupancy_target + 10.0 {
        "above_target"
    } else if occupancy_rate >= occupancy_target {
        "on_target"
    } else if occupancy_rate >= occupancy_target - 15.0 {
        "watch"
    } else {
        "below_target"
    };

    Ok(serde_json::json!({
        "generatedAt": chrono::Utc::now().to_rfc3339(),
        "summary": {
            "totalRooms": total_rooms,
            "occupiedRooms": occupied_rooms,
            "occupancyRate": occupancy_rate,
            "totalBookings": total_bookings,
            "totalRevenue": total_revenue,
            "averageBookingValue": average_booking_value,
            "revenuePerRoom": revenue_per_room,
            "revenuePerOccupiedRoom": revenue_per_occupied_room,
            "performanceBand": performance_band
        },
        "benchmarks": [
            {
                "metric": "Occupancy rate",
                "value": occupancy_rate,
                "target": occupancy_target,
                "variance": occupancy_rate - occupancy_target,
                "unit": "percent"
            },
            {
                "metric": "Average booking value",
                "value": average_booking_value,
                "target": booking_value_target,
                "variance": average_booking_value - booking_value_target,
                "unit": "currency"
            },
            {
                "metric": "Revenue per room",
                "value": revenue_per_room,
                "target": revenue_per_room_target,
                "variance": revenue_per_room - revenue_per_room_target,
                "unit": "currency"
            }
        ],
        "source": {
            "occupancy": occupancy,
            "bookingAnalytics": bookings
        }
    }))
}

fn report_period_start(today: NaiveDate, period: &str) -> NaiveDate {
    let days = match period {
        "week" => 7,
        "quarter" => 90,
        "year" => 365,
        _ => 30,
    };
    today - chrono::Duration::days(days)
}

fn recent_booking_json(row: &DbRow) -> serde_json::Value {
    serde_json::json!({
        "id": row_i64(row, "id"),
        "guest_name": row.try_get::<String, _>("guest_name").unwrap_or_else(|_| "Guest".to_string()),
        "room_number": row.try_get::<String, _>("room_number").unwrap_or_else(|_| "-".to_string()),
        "room_type": row.try_get::<String, _>("room_type").unwrap_or_else(|_| "Room".to_string()),
        "check_in": row.try_get::<String, _>("check_in").unwrap_or_default(),
        "check_out": row.try_get::<String, _>("check_out").unwrap_or_default(),
        "total_price": row.try_get::<String, _>("total_price").unwrap_or_else(|_| "0".to_string()),
        "status": row.try_get::<String, _>("status").unwrap_or_else(|_| "unknown".to_string())
    })
}

// Personalized report handler - generates reports tailored to user role and context
pub async fn personalized_report(
    pool: &DbPool,
    user_id: i64,
    has_full_analytics: bool,
    params: std::collections::HashMap<String, String>,
) -> Result<serde_json::Value, ApiError> {
    let report_scope = if has_full_analytics {
        "all"
    } else {
        "personal"
    };
    let period = params.get("period").map(String::as_str).unwrap_or("month");
    let period_start = report_period_start(hotel_today(pool).await?, period);

    let user_roles: Vec<String> = sqlx::query(
        r#"
        SELECT r.name
        FROM user_roles ur
        INNER JOIN roles r ON ur.role_id = r.id
        WHERE ur.user_id = $1
        ORDER BY r.priority DESC, r.name
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?
    .into_iter()
    .filter_map(|row| row.try_get::<String, _>("name").ok())
    .collect();

    let total_rooms: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rooms")
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let occupied_rooms: i64 = {
        let mut query = String::from(
            r#"
            SELECT COUNT(DISTINCT b.room_id)
            FROM bookings b
            INNER JOIN guests g ON b.guest_id = g.id
            WHERE b.status NOT IN ('voided', 'comp_void', 'no_show')
              AND b.check_in_date <= CURRENT_DATE
              AND b.check_out_date > CURRENT_DATE
            "#,
        );
        if !has_full_analytics {
            query.push_str(
                r#"
              AND (
                  b.created_by = $1
                  OR b.guest_id = (SELECT guest_id FROM users WHERE id = $1)
                  OR LOWER(COALESCE(g.email, '')) = (SELECT LOWER(COALESCE(email, '')) FROM users WHERE id = $1)
              )
                "#,
            );
        }

        let mut sql = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(&*query));
        if !has_full_analytics {
            sql = sql.bind(user_id);
        }
        sql.fetch_one(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?
    };

    let (total_bookings, total_revenue) = {
        let row = if has_full_analytics {
            sqlx::query(
                r#"
                SELECT COUNT(*)::BIGINT as total_bookings, COALESCE(SUM(total_amount), 0) as total_revenue
                FROM bookings
                WHERE status NOT IN ('voided', 'comp_void', 'no_show')
                  AND check_in_date >= $1
                "#,
            )
            .bind(period_start)
            .fetch_one(pool)
            .await
        } else {
            sqlx::query(
                r#"
                SELECT COUNT(*)::BIGINT as total_bookings, COALESCE(SUM(b.total_amount), 0) as total_revenue
                FROM bookings b
                INNER JOIN guests g ON b.guest_id = g.id
                WHERE b.status NOT IN ('voided', 'comp_void', 'no_show')
                  AND b.check_in_date >= $1
                  AND (
                      b.created_by = $2
                      OR b.guest_id = (SELECT guest_id FROM users WHERE id = $2)
                      OR LOWER(COALESCE(g.email, '')) = (SELECT LOWER(COALESCE(email, '')) FROM users WHERE id = $2)
                  )
                "#,
            )
            .bind(period_start)
            .bind(user_id)
            .fetch_one(pool)
            .await
        }
        .map_err(|e| ApiError::Database(e.to_string()))?;

        (
            row_i64(&row, "total_bookings"),
            row_mappers::get_decimal(&row, "total_revenue"),
        )
    };

    let recent_booking_rows = if has_full_analytics {
        sqlx::query(
            r#"
            SELECT
                b.id,
                COALESCE(g.nick_name, b.guest_name, 'Guest') as guest_name,
                r.room_number,
                COALESCE(rt.name, 'Room') as room_type,
                b.check_in_date::text as check_in,
                b.check_out_date::text as check_out,
                COALESCE(b.total_amount, 0)::text as total_price,
                b.status
            FROM bookings b
            INNER JOIN guests g ON b.guest_id = g.id
            INNER JOIN rooms r ON b.room_id = r.id
            LEFT JOIN room_types rt ON r.room_type_id = rt.id
            WHERE b.status NOT IN ('voided', 'comp_void', 'no_show')
              AND b.check_in_date >= $1
            ORDER BY b.created_at DESC
            LIMIT 5
            "#,
        )
        .bind(period_start)
        .fetch_all(pool)
        .await
    } else {
        sqlx::query(
            r#"
            SELECT
                b.id,
                COALESCE(g.nick_name, b.guest_name, 'Guest') as guest_name,
                r.room_number,
                COALESCE(rt.name, 'Room') as room_type,
                b.check_in_date::text as check_in,
                b.check_out_date::text as check_out,
                COALESCE(b.total_amount, 0)::text as total_price,
                b.status
            FROM bookings b
            INNER JOIN guests g ON b.guest_id = g.id
            INNER JOIN rooms r ON b.room_id = r.id
            LEFT JOIN room_types rt ON r.room_type_id = rt.id
            WHERE b.status NOT IN ('voided', 'comp_void', 'no_show')
              AND b.check_in_date >= $1
              AND (
                  b.created_by = $2
                  OR b.guest_id = (SELECT guest_id FROM users WHERE id = $2)
                  OR LOWER(COALESCE(g.email, '')) = (SELECT LOWER(COALESCE(email, '')) FROM users WHERE id = $2)
              )
            ORDER BY b.created_at DESC
            LIMIT 5
            "#,
        )
        .bind(period_start)
        .bind(user_id)
        .fetch_all(pool)
        .await
    }
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let recent_bookings: Vec<serde_json::Value> = recent_booking_rows
        .iter()
        .map(recent_booking_json)
        .collect();
    let total_revenue_value = decimal_to_f64(total_revenue);
    let average_booking_value = if total_bookings > 0 {
        total_revenue_value / total_bookings as f64
    } else {
        0.0
    };
    let occupancy_rate = if total_rooms > 0 {
        (occupied_rooms as f64 / total_rooms as f64) * 100.0
    } else {
        0.0
    };

    let insights = if total_bookings == 0 {
        vec![format!(
            "No {} bookings were found for the selected {} period.",
            report_scope, period
        )]
    } else if has_full_analytics {
        vec![
            format!(
                "{} booking(s) generated revenue during this {} period.",
                total_bookings, period
            ),
            format!("Current occupancy is {:.1}%.", occupancy_rate),
        ]
    } else {
        vec![format!(
            "{} booking(s) are linked to your account during this {} period.",
            total_bookings, period
        )]
    };

    Ok(serde_json::json!({
        "reportScope": report_scope,
        "hasFullAccess": has_full_analytics,
        "userRoles": user_roles,
        "period": period,
        "summary": {
            "totalRooms": total_rooms,
            "occupiedRooms": occupied_rooms,
            "occupancyRate": occupancy_rate,
            "totalBookings": total_bookings,
            "totalRevenue": total_revenue_value,
            "averageBookingValue": average_booking_value
        },
        "recentBookings": recent_bookings,
        "insights": insights,
        "generatedAt": chrono::Utc::now().to_rfc3339()
    }))
}

// ============================================================================
// REPORT GENERATION HANDLERS
// ============================================================================

pub async fn generate_report(
    pool: &DbPool,
    params: ReportQuery,
) -> Result<serde_json::Value, ApiError> {
    let start_date = parse_date_flexible(&params.start_date)
        .map_err(|e| ApiError::BadRequest(format!("Invalid start_date: {}", e)))?;
    let end_date = parse_date_flexible(&params.end_date)
        .map_err(|e| ApiError::BadRequest(format!("Invalid end_date: {}", e)))?;
    if end_date < start_date {
        return Err(ApiError::BadRequest(
            "end_date cannot be before start_date".to_string(),
        ));
    }
    if (end_date - start_date).num_days() > 366 {
        return Err(ApiError::BadRequest(
            "Date range cannot exceed 366 days".to_string(),
        ));
    }

    let report_data = match params.report_type.as_str() {
        // Legacy accounting reports
        "balance_sheet" => generate_balance_sheet(pool, start_date, end_date).await?,
        "journal_by_type" => generate_journal_by_type(pool, start_date, end_date).await?,
        "shift_report" => {
            generate_shift_report(
                pool,
                start_date,
                end_date,
                params.shift.as_deref(),
                params.drawer.as_deref(),
            )
            .await?
        }
        "rooms_sold" => generate_rooms_sold_report(pool, start_date, end_date).await?,
        "general_journal" => generate_general_journal(pool, start_date, end_date).await?,
        "company_ledger_statement" => {
            generate_company_ledger_statement(
                pool,
                start_date,
                end_date,
                params.company_name.as_deref(),
            )
            .await?
        }
        // New hotel management reports
        "daily_operations" => generate_daily_operations_report(pool, start_date).await?,
        "occupancy" => generate_occupancy_report(pool, start_date, end_date).await?,
        "revenue" => generate_revenue_report(pool, start_date, end_date).await?,
        "channel_net_revenue" | "ota_commission" => {
            super::channel_net_revenue::generate(pool, &params, start_date, end_date).await?
        }
        "ota_monthly_statement" => {
            super::channel_net_revenue::generate_monthly_statement(
                pool, &params, start_date, end_date,
            )
            .await?
        }
        "payment_status" => generate_payment_status_report(pool, start_date, end_date).await?,
        "complimentary" => generate_complimentary_report(pool, start_date, end_date).await?,
        "guest_statistics" => generate_guest_statistics_report(pool, start_date, end_date).await?,
        "room_performance" => generate_room_performance_report(pool, start_date, end_date).await?,
        _ => {
            return Err(ApiError::BadRequest(format!(
                "Unknown report type: {}",
                params.report_type
            )));
        }
    };

    Ok(report_data)
}

// Balance Sheet Report
async fn generate_balance_sheet(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    // Get total room revenue
    let room_revenue_row = sqlx::query(
        "SELECT COALESCE(SUM(total_amount), 0) AS room_revenue FROM bookings
         WHERE check_in_date >= $1 AND check_in_date <= $2 AND status IN ('confirmed', 'partial_complimentary', 'fully_complimentary', 'checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed')"
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    let room_revenue = row_mappers::get_decimal(&room_revenue_row, "room_revenue");

    // Get deposit total (simplified - you'd track actual deposits in production)
    let deposits_row = sqlx::query(
        "SELECT COALESCE(SUM(total_amount * 0.2), 0) AS deposits FROM bookings
         WHERE check_in_date >= $1 AND check_in_date <= $2 AND status IN ('confirmed', 'pending')",
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    let deposits = row_mappers::get_decimal(&deposits_row, "deposits");

    let tax_rate_pct = tax_schedule_cache::resolve_service_tax_rate_for_date(pool, end_date).await;
    let tax_rate = tax_rate_pct / Decimal::new(100, 0);
    let net_room_revenue = (room_revenue / (Decimal::ONE + tax_rate)).round_dp(2);
    let service_tax = room_revenue - net_room_revenue;

    let accounts = vec![
        serde_json::json!({
            "name": "Guest Ledger",
            "debit": room_revenue,
            "credit": 0,
            "balance": room_revenue
        }),
        serde_json::json!({
            "name": "Deposits Pending",
            "debit": 0,
            "credit": deposits,
            "balance": -deposits
        }),
        serde_json::json!({
            "name": "Room Revenue",
            "debit": 0,
            "credit": net_room_revenue,
            "balance": -net_room_revenue
        }),
        serde_json::json!({
            "name": "Sales Tax Payable",
            "debit": 0,
            "credit": service_tax,
            "balance": -service_tax
        }),
    ];

    let total_debit = room_revenue;
    let total_credit = net_room_revenue + deposits + service_tax;
    let total_balance = total_debit - total_credit;

    Ok(serde_json::json!({
        "accounts": accounts,
        "totalDebit": total_debit,
        "totalCredit": total_credit,
        "totalBalance": total_balance,
    }))
}

// Journal By Type Report
async fn generate_journal_by_type(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    let rows = sqlx::query(
        "SELECT
            b.id,
            b.check_in_date as date,
            b.booking_number as folio,
            r.room_number as room,
            b.total_amount,
            b.status,
            g.nick_name as guest_name
         FROM bookings b
         JOIN rooms r ON b.room_id = r.id
         LEFT JOIN guests g ON b.guest_id = g.id
         WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
           AND COALESCE(b.status, 'pending') NOT IN ('voided', 'comp_void', 'no_show')
         ORDER BY b.check_in_date, b.id",
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let mut transactions = Vec::new();
    let mut total_debit = Decimal::ZERO;
    let mut total_credit = Decimal::ZERO;

    for row in rows {
        let amount = row_mappers::get_decimal(&row, "total_amount");
        let folio: Option<String> = row.get("folio");
        let room: String = row.get("room");
        let date: NaiveDate = row.get("date");

        let date_rfc3339 = date
            .and_time(chrono::NaiveTime::from_hms_opt(8, 0, 0).unwrap_or(chrono::NaiveTime::MIN))
            .and_utc()
            .to_rfc3339();

        // Debit entry (Room Charge)
        transactions.push(serde_json::json!({
            "date": date_rfc3339,
            "folio": folio.clone().unwrap_or_default(),
            "account_code": "100",
            "description": "[Room Charge]",
            "debit": amount,
            "credit": 0,
            "room": room.clone(),
        }));
        total_debit += amount;

        // Credit entries: extract service tax & net room revenue from tax-inclusive amount
        let tax_rate = tax_schedule_cache::resolve_service_tax_rate_for_date(pool, date).await
            / Decimal::new(100, 0);
        let room_charge = (amount / (Decimal::ONE + tax_rate)).round_dp(2);
        let service_tax = amount - room_charge;
        transactions.push(serde_json::json!({
            "date": date_rfc3339,
            "folio": folio.clone().unwrap_or_default(),
            "account_code": "400",
            "description": "[Room Revenue]",
            "debit": 0,
            "credit": room_charge,
            "room": room.clone(),
        }));
        total_credit += room_charge;
        transactions.push(serde_json::json!({
            "date": date_rfc3339,
            "folio": folio.unwrap_or_default(),
            "account_code": "105",
            "description": "[Service Tax]",
            "debit": 0,
            "credit": service_tax,
            "room": room,
        }));
        total_credit += service_tax;
    }

    Ok(serde_json::json!({
        "transactions": transactions,
        "totalDebit": total_debit,
        "totalCredit": total_credit,
    }))
}

async fn hotel_timezone(pool: &DbPool) -> String {
    sqlx::query_scalar::<_, String>("SELECT value FROM system_settings WHERE key = 'timezone'")
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "UTC".to_string())
}

/// Live payment status from the room-charge ledger (falling back to desk
/// payments), matching `GET_BOOKINGS_BASE_QUERY`. Stored
/// `bookings.payment_status` is often still `unpaid` after a Company Ledger
/// settlement.
const LIVE_PAYMENT_STATUS_EXPR: &str = r#"
        CASE
            WHEN b.status = 'voided' THEN 'voided'
            WHEN b.total_amount + COALESCE(b.tourism_tax_amount, 0) + COALESCE(b.extra_bed_charge, 0) <= 0 THEN 'paid'
            WHEN COALESCE(bk_charge.paid_amount, COALESCE(bk_pay.completed_paid, 0))
                 >= COALESCE(bk_charge.amount, b.total_amount + COALESCE(b.tourism_tax_amount, 0) + COALESCE(b.extra_bed_charge, 0))
                 THEN 'paid'
            WHEN COALESCE(bk_charge.paid_amount, COALESCE(bk_pay.completed_paid, 0)) > 0 THEN 'partial'
            ELSE 'unpaid'
        END
"#;

const LIVE_BALANCE_EXPR: &str = r#"
        CASE WHEN COALESCE(bk_charge.amount, b.total_amount + COALESCE(b.tourism_tax_amount, 0) + COALESCE(b.extra_bed_charge, 0))
                  - COALESCE(bk_charge.paid_amount, COALESCE(bk_pay.completed_paid, 0)) > 0
             THEN COALESCE(bk_charge.amount, b.total_amount + COALESCE(b.tourism_tax_amount, 0) + COALESCE(b.extra_bed_charge, 0))
                  - COALESCE(bk_charge.paid_amount, COALESCE(bk_pay.completed_paid, 0))
             ELSE 0
        END
"#;

const LIVE_PAYMENT_LATERAL_JOINS: &str = r#"
        LEFT JOIN LATERAL (
            SELECT cl.amount, cl.paid_amount, cl.payment_method
            FROM customer_ledgers cl
            WHERE cl.booking_id = b.id
              AND cl.post_type = 'room_charge'
              AND cl.status <> 'void'
              AND cl.void_at IS NULL
              AND COALESCE(cl.is_reversal, FALSE) = FALSE
            ORDER BY cl.created_at DESC
            LIMIT 1
        ) bk_charge ON TRUE
        LEFT JOIN LATERAL (
            SELECT
                GREATEST(
                    COALESCE(SUM(p.amount) FILTER (
                        WHERE p.status = 'completed'
                          AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                    ), 0)
                    - COALESCE(SUM(p.amount) FILTER (
                        WHERE p.status <> 'void'
                          AND COALESCE(p.payment_type, 'booking') = 'refund'
                          AND COALESCE(p.notes, '') LIKE 'Room charge refunded%'
                    ), 0),
                    0
                ) AS completed_paid
            FROM payments p
            WHERE p.booking_id = b.id
        ) bk_pay ON TRUE
"#;

// Shift Report
async fn generate_shift_report(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
    shift: Option<&str>,
    drawer: Option<&str>,
) -> Result<serde_json::Value, ApiError> {
    let shift_filter = shift.map(str::trim).filter(|s| !s.is_empty());
    let drawer_filter = drawer.map(str::trim).filter(|s| !s.is_empty());
    let timezone = hotel_timezone(pool).await;
    let status_sql = LIVE_PAYMENT_STATUS_EXPR.trim();
    let joins = LIVE_PAYMENT_LATERAL_JOINS.trim();
    let stay_sql = format!(
        r#"SELECT
            b.booking_number,
            b.check_in_date,
            b.check_out_date,
            g.nick_name as guest_name,
            r.room_number,
            rt.name as room_type,
            b.total_amount,
            CASE
                WHEN COALESCE(bk_charge.paid_amount, 0) > 0
                THEN COALESCE(NULLIF(BTRIM(bk_charge.payment_method), ''), b.payment_method)
                ELSE b.payment_method
            END AS payment_method,
            {status_sql} AS payment_status,
            b.deposit_amount,
            b.deposit_paid,
            b.status as booking_status,
            b.source,
            b.created_at
        FROM bookings b
        JOIN guests g ON b.guest_id = g.id
        JOIN rooms r ON b.room_id = r.id
        LEFT JOIN room_types rt ON r.room_type_id = rt.id
        {joins}
        WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
        AND b.status IN ('confirmed', 'partial_complimentary', 'fully_complimentary', 'checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed')
        AND (
            ($3::text IS NULL AND $4::text IS NULL)
            OR EXISTS (
                SELECT 1
                FROM cashier_shifts cs
                WHERE cs.shift_date >= $1
                  AND cs.shift_date <= $2
                  AND ($3::text IS NULL OR LOWER(cs.shift_name) = LOWER($3) OR cs.id::text = $3)
                  AND ($4::text IS NULL OR UPPER(cs.drawer_code) = UPPER($4))
                  AND (
                      EXISTS (
                          SELECT 1 FROM payments p2
                          WHERE p2.booking_id = b.id
                            AND p2.status = 'completed'
                            AND p2.created_at >= cs.opened_at
                            AND p2.created_at <= COALESCE(cs.closed_at, CURRENT_TIMESTAMP)
                      )
                      OR EXISTS (
                          SELECT 1 FROM customer_ledgers cl2
                          JOIN customer_ledger_payments clp2 ON clp2.ledger_id = cl2.id
                          WHERE cl2.booking_id = b.id
                            AND cl2.void_at IS NULL
                            AND clp2.payment_date >= cs.opened_at
                            AND clp2.payment_date <= COALESCE(cs.closed_at, CURRENT_TIMESTAMP)
                      )
                  )
            )
        )
        ORDER BY b.check_in_date ASC, b.created_at ASC"#
    );

    // Get detailed payment records from bookings (live ledger status/tender)
    let rows = sqlx::query(sqlx::AssertSqlSafe(&*stay_sql))
        .bind(start_date)
        .bind(end_date)
        .bind(shift_filter)
        .bind(drawer_filter)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let mut payments: Vec<serde_json::Value> = Vec::new();
    let mut total_revenue = Decimal::ZERO;
    let mut total_deposits = Decimal::ZERO;
    let mut payment_by_method: std::collections::HashMap<String, Decimal> =
        std::collections::HashMap::new();

    for row in &rows {
        let booking_number: String = row.get("booking_number");
        let check_in_date: NaiveDate = row.get("check_in_date");
        let guest_name: String = row.get("guest_name");
        let room_number: String = row.get("room_number");
        let room_type: Option<String> = row.get("room_type");
        let total_amount = row_mappers::get_decimal(row, "total_amount");
        let payment_method: Option<String> = row.get("payment_method");
        let payment_status: Option<String> = row.get("payment_status");
        let deposit_amount = row_mappers::get_opt_decimal(row, "deposit_amount");
        let deposit_paid: Option<bool> = row.get("deposit_paid");
        let booking_status: String = row.get("booking_status");
        let source: Option<String> = row.get("source");

        total_revenue += total_amount;
        if let Some(dep) = deposit_amount
            && deposit_paid.unwrap_or(false)
        {
            total_deposits += dep;
        }

        let method = payment_method
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "unspecified".to_string());
        *payment_by_method
            .entry(method.clone())
            .or_insert(Decimal::ZERO) += total_amount;

        payments.push(serde_json::json!({
            "booking_number": booking_number,
            "date": check_in_date.format("%Y-%m-%d").to_string(),
            "guest_name": guest_name,
            "room_number": room_number,
            "room_type": room_type.unwrap_or_default(),
            "amount": total_amount,
            "payment_method": method,
            "payment_status": payment_status.unwrap_or_else(|| "unpaid".to_string()),
            "deposit_amount": deposit_amount.unwrap_or(Decimal::ZERO),
            "deposit_paid": deposit_paid.unwrap_or(false),
            "booking_status": booking_status,
            "source": source.unwrap_or_else(|| "walk_in".to_string()),
        }));
    }

    // Collections in the report window: desk payments plus city-ledger
    // receipts, dated in the hotel timezone. This is what the shift summary
    // should show (a 26 Nov cash receipt appears on 26 Nov, not only on
    // the check-in date).
    let collection_rows = sqlx::query(
        r#"
        SELECT method, SUM(amount) AS amount, COUNT(*)::bigint AS count
        FROM (
            SELECT COALESCE(NULLIF(BTRIM(p.payment_method), ''), 'unspecified') AS method,
                   p.amount
            FROM payments p
            JOIN bookings b ON p.booking_id = b.id
            WHERE p.status = 'completed'
              AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
              AND b.status <> 'voided'
              AND (
                  (
                      $4::text IS NULL AND $5::text IS NULL
                      AND p.created_at >= ($1::date::timestamp AT TIME ZONE $3)
                      AND p.created_at < (($2::date + 1)::timestamp AT TIME ZONE $3)
                  )
                  OR (
                      ($4::text IS NOT NULL OR $5::text IS NOT NULL)
                      AND EXISTS (
                          SELECT 1
                          FROM cashier_shifts cs
                          WHERE cs.shift_date >= $1
                            AND cs.shift_date <= $2
                            AND ($4::text IS NULL OR LOWER(cs.shift_name) = LOWER($4) OR cs.id::text = $4)
                            AND ($5::text IS NULL OR UPPER(cs.drawer_code) = UPPER($5))
                            AND p.created_at >= cs.opened_at
                            AND p.created_at <= COALESCE(cs.closed_at, CURRENT_TIMESTAMP)
                      )
                  )
              )
            UNION ALL
            SELECT COALESCE(NULLIF(BTRIM(clp.payment_method), ''), 'unspecified') AS method,
                   clp.payment_amount
            FROM customer_ledger_payments clp
            JOIN customer_ledgers cl ON clp.ledger_id = cl.id
            WHERE cl.void_at IS NULL
              AND (
                  (
                      $4::text IS NULL AND $5::text IS NULL
                      AND clp.payment_date >= ($1::date::timestamp AT TIME ZONE $3)
                      AND clp.payment_date < (($2::date + 1)::timestamp AT TIME ZONE $3)
                  )
                  OR (
                      ($4::text IS NOT NULL OR $5::text IS NOT NULL)
                      AND EXISTS (
                          SELECT 1
                          FROM cashier_shifts cs
                          WHERE cs.shift_date >= $1
                            AND cs.shift_date <= $2
                            AND ($4::text IS NULL OR LOWER(cs.shift_name) = LOWER($4) OR cs.id::text = $4)
                            AND ($5::text IS NULL OR UPPER(cs.drawer_code) = UPPER($5))
                            AND clp.payment_date >= cs.opened_at
                            AND clp.payment_date <= COALESCE(cs.closed_at, CURRENT_TIMESTAMP)
                      )
                  )
              )
        ) receipts
        GROUP BY method
        ORDER BY method
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .bind(&timezone)
    .bind(shift_filter)
    .bind(drawer_filter)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let mut collections: Vec<serde_json::Value> = Vec::new();
    let mut collections_total = Decimal::ZERO;
    for row in &collection_rows {
        let raw_method: String = row.get("method");
        let method = payment_journal_account_label(Some("booking"), Some(&raw_method));
        let amount = row_mappers::get_decimal(row, "amount");
        let count = row.try_get::<i64, _>("count").unwrap_or(0);
        collections_total += amount;
        collections.push(serde_json::json!({
            "method": method,
            "amount": amount,
            "count": count
        }));
    }

    // Stay-day method totals (kept for the booking list). Collections, not
    // stay revenue, are what `by_payment_method` reports so Cash / Bank
    // Transfer include company-ledger receipts on the payment date.
    let _stay_method_totals = payment_by_method;

    Ok(serde_json::json!({
        "period": {
            "start": start_date.format("%Y-%m-%d").to_string(),
            "end": end_date.format("%Y-%m-%d").to_string(),
        },
        "payments": payments,
        "summary": {
            "total_bookings": payments.len(),
            "total_revenue": total_revenue,
            "total_deposits": total_deposits,
            "total_collections": collections_total,
        },
        "by_payment_method": collections,
        "collections": collections,
    }))
}

// Rooms Sold Detail Report
async fn generate_rooms_sold_report(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    let rows = sqlx::query(
        "SELECT
            b.id,
            b.check_in_date,
            b.check_out_date,
            COALESCE(b.adults, 1) as adults,
            COALESCE(b.children, 0) as children,
            COALESCE(b.infants, 0) as infants,
            b.booking_number,
            b.post_type,
            NULL::VARCHAR as rate_code,
            r.room_number,
            rt.name as room_type,
            g.nick_name as guest_name
         FROM bookings b
         JOIN rooms r ON b.room_id = r.id
         JOIN room_types rt ON r.room_type_id = rt.id
         LEFT JOIN guests g ON b.guest_id = g.id
         WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
           AND COALESCE(b.status, 'pending') NOT IN ('voided', 'comp_void', 'no_show')
         ORDER BY b.check_in_date",
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let mut bookings = Vec::new();
    for row in &rows {
        let check_in: NaiveDate = row.get("check_in_date");
        let check_out: NaiveDate = row.get("check_out_date");
        let post_type: Option<String> = row.get("post_type");
        let is_same_day = post_type.as_deref() == Some("same_day");

        bookings.push(serde_json::json!({
            "check_in_date": check_in.to_string(),
            "check_out_date": check_out.to_string(),
            "room_number": row.get::<String, _>("room_number"),
            "room_type": row.get::<String, _>("room_type"),
            "folio": row.try_get::<Option<String>, _>("booking_number").ok().flatten().unwrap_or_default(),
            "guest_name": row.try_get::<Option<String>, _>("guest_name").ok().flatten().unwrap_or_else(|| "Guest".to_string()),
            "post_type": if is_same_day { "Same Day" } else { "Normal Stay" },
            "adult_count": row.try_get::<i32, _>("adults").unwrap_or(1),
            "child_count": row.try_get::<i32, _>("children").unwrap_or(0),
            "infant_count": row.try_get::<i32, _>("infants").unwrap_or(0),
            "rate_plan": row.try_get::<Option<String>, _>("rate_code").ok().flatten().unwrap_or_else(|| "RACK".to_string()),
        }));
    }

    Ok(serde_json::json!({
        "bookings": bookings,
        "total_rooms": rows.len(),
    }))
}

// General Journal Report - Double-entry accounting format
async fn generate_general_journal(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    // Get all bookings within the date range with payment details
    let rows = sqlx::query(
        r#"
        SELECT
            b.id,
            b.check_in_date as date,
            b.booking_number as folio,
            b.subtotal,
            b.total_amount,
            b.room_rate,
            COALESCE(b.tax_amount, 0) as tax_amount,
            -- PostgreSQL 19 baseline VIRTUAL generated column (migration 019): tourism_tax_amount
            -- gated on is_tourist, so non-tourist bookings never post tourism tax.
            b.tourism_billable_amount as tourism_tax_amount,
            b.payment_status,
            b.payment_method,
            b.source,
            b.remarks as booking_remarks,
            COALESCE(b.deposit_amount, 0) as deposit_amount,
            b.deposit_paid,
            r.room_number,
            g.nick_name as guest_name
        FROM bookings b
        JOIN rooms r ON b.room_id = r.id
        LEFT JOIN guests g ON b.guest_id = g.id
        WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
          AND b.status IN ('confirmed', 'partial_complimentary', 'fully_complimentary', 'checked_in', 'auto_checked_in', 'late_checkout', 'checked_out', 'completed')
        ORDER BY b.check_in_date, b.id
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // Initialize section data
    let deposit_ledger_entries: Vec<serde_json::Value> = Vec::new();
    let mut guest_ledger_entries: Vec<serde_json::Value> = Vec::new();
    let mut deposits_pending_entries: Vec<serde_json::Value> = Vec::new();
    let mut room_revenue_entries: Vec<serde_json::Value> = Vec::new();
    let mut sales_tax_entries: Vec<serde_json::Value> = Vec::new();

    let deposit_ledger_debit = Decimal::ZERO;
    let deposit_ledger_credit = Decimal::ZERO;
    let mut guest_ledger_debit = Decimal::ZERO;
    let mut guest_ledger_credit = Decimal::ZERO;
    let mut deposits_pending_debit = Decimal::ZERO;
    let deposits_pending_credit = Decimal::ZERO;
    let room_revenue_debit = Decimal::ZERO;
    let mut room_revenue_credit = Decimal::ZERO;
    let sales_tax_debit = Decimal::ZERO;
    let mut sales_tax_credit = Decimal::ZERO;

    for row in rows {
        let date: NaiveDate = row.get("date");
        let total_amount = row_mappers::get_decimal(&row, "total_amount");
        let room_rate = row_mappers::get_decimal(&row, "room_rate");
        let tax_amount = row_mappers::get_decimal(&row, "tax_amount");
        let tourism_tax_amount = row_mappers::get_decimal(&row, "tourism_tax_amount");
        let payment_status: Option<String> = row.get("payment_status");
        let payment_method: Option<String> = row.get("payment_method");
        let source: Option<String> = row.get("source");
        let booking_remarks: Option<String> = row.get("booking_remarks");
        let deposit_amount_val = row_mappers::get_decimal(&row, "deposit_amount");
        let room_number: String = row.get("room_number");
        let date_str = date.format("%d/%m/%Y").to_string();

        // Use actual values from booking instead of hardcoded calculations
        let service_tax = tax_amount;
        let tourism_tax = tourism_tax_amount;
        let room_charge = row_mappers::get_opt_decimal(&row, "subtotal").unwrap_or(room_rate);

        // Use actual deposit amount from booking
        let deposit_amount = deposit_amount_val;

        let paid_amount = if payment_status.as_deref() == Some("paid") {
            total_amount
        } else {
            Decimal::ZERO
        };

        // Guest Ledger entries: payments/platforms debit, charges and taxes credit.
        // Room Charge
        guest_ledger_entries.push(serde_json::json!({
            "date": date_str,
            "account": "Room Charge",
            "debit": 0,
            "credit": room_charge,
            "contra_account": "Room Revenue",
            "contra_amount": room_charge,
            "room_number": room_number
        }));
        guest_ledger_credit += room_charge;

        // Service Tax
        guest_ledger_entries.push(serde_json::json!({
            "date": date_str,
            "account": "Service Tax",
            "debit": 0,
            "credit": service_tax,
            "contra_account": "Sales Tax Payable",
            "contra_amount": service_tax,
            "room_number": room_number
        }));
        guest_ledger_credit += service_tax;

        // Tourism Tax (if applicable)
        if tourism_tax > Decimal::ZERO {
            guest_ledger_entries.push(serde_json::json!({
                "date": date_str,
                "account": "Tourism Tax",
                "debit": 0,
                "credit": tourism_tax,
                "contra_account": "Tourism Tax Payable",
                "contra_amount": tourism_tax,
                "room_number": room_number
            }));
            guest_ledger_credit += tourism_tax;
        }

        // Payment entries based on payment method (use actual amount paid)
        if (payment_status.as_deref() == Some("paid")
            || payment_status.as_deref() == Some("partial"))
            && paid_amount > Decimal::ZERO
        {
            let account_name = payment_account_label(
                payment_method.as_deref(),
                source.as_deref(),
                booking_remarks.as_deref(),
            );
            guest_ledger_entries.push(serde_json::json!({
                "date": date_str,
                "account": account_name,
                "debit": paid_amount,
                "credit": 0,
                "contra_account": "Deposits Pending",
                "contra_amount": paid_amount,
                "room_number": room_number
            }));
            guest_ledger_debit += paid_amount;
        }

        // Room card deposit entry (only if deposit exists)
        if deposit_amount > Decimal::ZERO {
            guest_ledger_entries.push(serde_json::json!({
                "date": date_str,
                "account": "Room Card Deposit",
                "debit": deposit_amount,
                "credit": 0,
                "contra_account": "Deposits Pending",
                "contra_amount": deposit_amount,
                "room_number": room_number
            }));
            guest_ledger_debit += deposit_amount;
        }

        // Deposits Pending (Credits)
        if deposit_amount > Decimal::ZERO {
            let account_name = payment_account_label(
                payment_method.as_deref(),
                source.as_deref(),
                booking_remarks.as_deref(),
            );
            deposits_pending_entries.push(serde_json::json!({
                "date": date_str,
                "account": account_name,
                "debit": deposit_amount,
                "credit": 0,
                "contra_account": "Guest Ledger",
                "contra_amount": 0,
                "room_number": room_number
            }));
            deposits_pending_debit += deposit_amount;
        }

        // Room Revenue (Credits)
        room_revenue_entries.push(serde_json::json!({
            "date": date_str,
            "account": "Room Charge",
            "debit": 0,
            "credit": room_charge,
            "contra_account": "Guest Ledger",
            "contra_amount": room_charge,
            "room_number": room_number
        }));
        room_revenue_credit += room_charge;

        // Sales Tax Payable (Credits)
        if service_tax > Decimal::ZERO {
            sales_tax_entries.push(serde_json::json!({
                "date": date_str,
                "account": "Service Tax",
                "debit": 0,
                "credit": service_tax,
                "contra_account": "Guest Ledger",
                "contra_amount": service_tax,
                "room_number": room_number
            }));
            sales_tax_credit += service_tax;
        }

        // Tourism Tax Payable (Credits)
        if tourism_tax > Decimal::ZERO {
            sales_tax_entries.push(serde_json::json!({
                "date": date_str,
                "account": "Tourism Tax",
                "debit": 0,
                "credit": tourism_tax,
                "contra_account": "Guest Ledger",
                "contra_amount": tourism_tax,
                "room_number": room_number
            }));
            sales_tax_credit += tourism_tax;
        }
    }

    let refund_rows = sqlx::query(
        r#"
        SELECT
            (p.created_at::date) as date,
            p.amount,
            r.room_number
        FROM payments p
        JOIN bookings b ON p.booking_id = b.id
        JOIN rooms r ON b.room_id = r.id
        WHERE p.payment_type = 'refund'
          AND p.status = 'refunded'
          AND b.status != 'voided'
          AND p.created_at >= ($1::date::timestamp AT TIME ZONE current_setting('TimeZone'))
          AND p.created_at < (($2::date + 1)::timestamp AT TIME ZONE current_setting('TimeZone'))
        ORDER BY p.created_at, p.id
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    for row in refund_rows {
        let date: NaiveDate = row.get("date");
        let amount = row_mappers::get_decimal(&row, "amount");
        let room_number: String = row.get("room_number");
        guest_ledger_entries.push(serde_json::json!({
            "date": date.format("%d/%m/%Y").to_string(),
            "account": "Deposit Refund",
            "debit": 0,
            "credit": amount,
            "contra_account": "Guest Ledger",
            "contra_amount": 0,
            "room_number": room_number
        }));
        guest_ledger_credit += amount;
    }

    // Build sections array
    let mut sections = Vec::new();

    // Deposit Ledger section
    sections.push(serde_json::json!({
        "name": "Deposit Ledger",
        "entries": deposit_ledger_entries,
        "total_debit": deposit_ledger_debit,
        "total_credit": deposit_ledger_credit,
        "net_amount": deposit_ledger_debit - deposit_ledger_credit
    }));

    // Guest Ledger section
    let guest_net = guest_ledger_debit - guest_ledger_credit;
    sections.push(serde_json::json!({
        "name": "Guest Ledger",
        "entries": guest_ledger_entries,
        "total_debit": guest_ledger_debit,
        "total_credit": guest_ledger_credit,
        "net_amount": guest_net
    }));

    // City Ledger receipts in the window: debit the tender and credit AR.
    let timezone = hotel_timezone(pool).await;
    let clp_rows = sqlx::query(
        r#"
        SELECT
            (clp.payment_date AT TIME ZONE $3)::date AS date,
            clp.payment_amount,
            COALESCE(clp.payment_method, '') AS payment_method,
            COALESCE(cl.room_number, '') AS room_number,
            cl.company_name,
            COALESCE(cl.invoice_number, '') AS invoice_number,
            COALESCE(clp.payment_reference, '') AS payment_reference
        FROM customer_ledger_payments clp
        JOIN customer_ledgers cl ON clp.ledger_id = cl.id
        WHERE cl.void_at IS NULL
          AND clp.payment_date >= ($1::date::timestamp AT TIME ZONE $3)
          AND clp.payment_date < (($2::date + 1)::timestamp AT TIME ZONE $3)
        ORDER BY clp.payment_date, cl.company_name, clp.id
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .bind(&timezone)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let mut city_ledger_entries: Vec<serde_json::Value> = Vec::new();
    let mut city_ledger_debit = Decimal::ZERO;
    let mut city_ledger_credit = Decimal::ZERO;
    for row in clp_rows {
        let date: NaiveDate = row.get("date");
        let date_str = date.format("%d/%m/%Y").to_string();
        let amount = row_mappers::get_decimal(&row, "payment_amount");
        let payment_method: String = row.get("payment_method");
        let room_number: String = row.get("room_number");
        let company_name: String = row.get("company_name");
        let invoice_number: String = row.get("invoice_number");
        let payment_reference: String = row.get("payment_reference");
        let tender = payment_journal_account_label(Some("booking"), Some(&payment_method));
        let mut memo_parts = vec![company_name];
        if !invoice_number.trim().is_empty() {
            memo_parts.push(invoice_number.trim().to_string());
        }
        if !payment_reference.trim().is_empty() {
            memo_parts.push(format!("Ref {}", payment_reference.trim()));
        }
        let memo = memo_parts.join(", ");

        city_ledger_entries.push(serde_json::json!({
            "date": date_str,
            "account": tender,
            "debit": amount,
            "credit": 0,
            "contra_account": "City Ledger",
            "contra_amount": amount,
            "room_number": room_number,
            "description": memo,
        }));
        city_ledger_debit += amount;

        city_ledger_entries.push(serde_json::json!({
            "date": date_str,
            "account": "City Ledger",
            "debit": 0,
            "credit": amount,
            "contra_account": tender,
            "contra_amount": amount,
            "room_number": room_number,
            "description": memo,
        }));
        city_ledger_credit += amount;
    }

    sections.push(serde_json::json!({
        "name": "City Ledger",
        "entries": city_ledger_entries,
        "total_debit": city_ledger_debit,
        "total_credit": city_ledger_credit,
        "net_amount": city_ledger_debit - city_ledger_credit
    }));

    // Deposits Pending section
    sections.push(serde_json::json!({
        "name": "Deposits Pending",
        "entries": deposits_pending_entries,
        "total_debit": deposits_pending_debit,
        "total_credit": deposits_pending_credit,
        "net_amount": deposits_pending_debit - deposits_pending_credit
    }));

    // Room Revenue section
    sections.push(serde_json::json!({
        "name": "Room Revenue",
        "entries": room_revenue_entries,
        "total_debit": room_revenue_debit,
        "total_credit": room_revenue_credit,
        "net_amount": room_revenue_debit - room_revenue_credit
    }));

    // Sales Tax Payable section
    sections.push(serde_json::json!({
        "name": "Sales Tax Payable",
        "entries": sales_tax_entries,
        "total_debit": sales_tax_debit,
        "total_credit": sales_tax_credit,
        "net_amount": sales_tax_debit - sales_tax_credit
    }));

    // Calculate overall balance
    let total_debits = deposit_ledger_debit
        + guest_ledger_debit
        + deposits_pending_debit
        + room_revenue_debit
        + sales_tax_debit;
    let total_credits = deposit_ledger_credit
        + guest_ledger_credit
        + deposits_pending_credit
        + room_revenue_credit
        + sales_tax_credit;
    let balance = total_debits - total_credits;

    Ok(serde_json::json!({
        "sections": sections,
        "total_debits": total_debits,
        "total_credits": total_credits,
        "balance": balance
    }))
}

// ============================================================================
// NEW HOTEL MANAGEMENT REPORTS
// ============================================================================

// Daily Operations Report - Today's hotel activity snapshot
async fn generate_daily_operations_report(
    pool: &DbPool,
    date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    // Today's arrivals (expected check-ins)
    let arrivals: Vec<(i64, String, String, String, Option<String>)> = sqlx::query_as(
        r#"
        SELECT b.id, b.booking_number, g.nick_name, r.room_number, b.payment_status
        FROM bookings b
        JOIN guests g ON b.guest_id = g.id
        JOIN rooms r ON b.room_id = r.id
        WHERE b.check_in_date = $1 AND b.status IN ('confirmed', 'pending')
        ORDER BY r.room_number
        "#,
    )
    .bind(date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // Today's departures (expected check-outs)
    let departures: Vec<(i64, String, String, String, Option<String>)> = sqlx::query_as(
        r#"
        SELECT b.id, b.booking_number, g.nick_name, r.room_number, b.payment_status
        FROM bookings b
        JOIN guests g ON b.guest_id = g.id
        JOIN rooms r ON b.room_id = r.id
        WHERE b.check_out_date = $1 AND b.status IN ('checked_in', 'auto_checked_in', 'late_checkout')
        ORDER BY r.room_number
        "#
    )
    .bind(date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // In-house guests (currently occupied)
    let in_house: Vec<(i64, String, String, String, NaiveDate, NaiveDate)> = sqlx::query_as(
        r#"
        SELECT b.id, b.booking_number, g.nick_name, r.room_number, b.check_in_date, b.check_out_date
        FROM bookings b
        JOIN guests g ON b.guest_id = g.id
        JOIN rooms r ON b.room_id = r.id
        WHERE b.status IN ('checked_in', 'auto_checked_in', 'late_checkout')
        ORDER BY r.room_number
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // Room status breakdown
    let room_status: Vec<(String, i64)> = sqlx::query_as(
        "SELECT COALESCE(status, 'available'), COUNT(*)::bigint FROM rooms WHERE is_active = true GROUP BY COALESCE(status, 'available')",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // Total rooms
    let total_rooms: Option<i64> =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM rooms WHERE is_active = true")
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;
    let total_rooms = total_rooms.unwrap_or(0);

    // Tonight's expected occupancy
    let tonight_occupied: Option<i64> = sqlx::query_scalar(
        r#"
        SELECT COUNT(DISTINCT room_id)::bigint FROM bookings
        WHERE check_in_date <= $1 AND check_out_date > $1
        AND status NOT IN ('voided', 'comp_void', 'no_show')
        "#,
    )
    .bind(date)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    let tonight_occupied = tonight_occupied.unwrap_or(0);

    let occupancy_rate = if total_rooms > 0 {
        (tonight_occupied as f64 / total_rooms as f64) * 100.0
    } else {
        0.0
    };

    let arrivals_json: Vec<serde_json::Value> = arrivals
        .into_iter()
        .map(
            |(id, booking_number, guest_name, room_number, payment_status)| {
                serde_json::json!({
                    "id": id,
                    "booking_number": booking_number,
                    "guest_name": guest_name,
                    "room_number": room_number,
                    "payment_status": payment_status
                })
            },
        )
        .collect();

    let departures_json: Vec<serde_json::Value> = departures
        .into_iter()
        .map(
            |(id, booking_number, guest_name, room_number, payment_status)| {
                serde_json::json!({
                    "id": id,
                    "booking_number": booking_number,
                    "guest_name": guest_name,
                    "room_number": room_number,
                    "payment_status": payment_status
                })
            },
        )
        .collect();

    let in_house_json: Vec<serde_json::Value> = in_house
        .into_iter()
        .map(
            |(id, booking_number, guest_name, room_number, check_in, check_out)| {
                serde_json::json!({
                    "id": id,
                    "booking_number": booking_number,
                    "guest_name": guest_name,
                    "room_number": room_number,
                    "check_in_date": check_in.to_string(),
                    "check_out_date": check_out.to_string()
                })
            },
        )
        .collect();

    let room_status_map: serde_json::Map<String, serde_json::Value> = room_status
        .into_iter()
        .map(|(status, count)| (status, serde_json::Value::Number(count.into())))
        .collect();

    Ok(serde_json::json!({
        "date": date.to_string(),
        "arrivals": arrivals_json,
        "arrivals_count": arrivals_json.len(),
        "departures": departures_json,
        "departures_count": departures_json.len(),
        "in_house": in_house_json,
        "in_house_count": in_house_json.len(),
        "room_status": room_status_map,
        "total_rooms": total_rooms,
        "tonight_occupied": tonight_occupied,
        "occupancy_rate": occupancy_rate
    }))
}

// Occupancy Report - Occupancy metrics over a date range
async fn generate_occupancy_report(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    // Total active rooms
    let total_rooms: Option<i64> =
        sqlx::query_scalar("SELECT COUNT(*)::bigint FROM rooms WHERE is_active = true")
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::Database(e.to_string()))?;
    let total_rooms = total_rooms.unwrap_or(0);

    // Rooms sold (occupied room-nights overlapping [start_date, end_date]) and prorated revenue
    let stats = sqlx::query(
        r#"
        SELECT
            COALESCE(SUM(GREATEST(0, LEAST(check_out_date, ($2::date + 1)) - GREATEST(check_in_date, $1::date))), 0)::bigint AS rooms_sold,
            COALESCE(SUM(
                total_amount * GREATEST(0, LEAST(check_out_date, ($2::date + 1)) - GREATEST(check_in_date, $1::date))::numeric
                / GREATEST(check_out_date - check_in_date, 1)
            ), 0) AS total_revenue
        FROM bookings
        WHERE check_in_date <= $2 AND check_out_date > $1
        AND status NOT IN ('voided', 'comp_void', 'no_show')
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let rooms_sold = row_i64(&stats, "rooms_sold");
    let total_revenue =
        row_mappers::get_opt_decimal(&stats, "total_revenue").unwrap_or(Decimal::ZERO);

    // Calculate days in range
    let days_in_range = (end_date - start_date).num_days() + 1;
    let available_room_nights = total_rooms * days_in_range;

    // ADR and RevPAR
    let adr = if rooms_sold > 0 {
        total_revenue / Decimal::from(rooms_sold)
    } else {
        Decimal::ZERO
    };

    let revpar = if available_room_nights > 0 {
        total_revenue / Decimal::from(available_room_nights)
    } else {
        Decimal::ZERO
    };

    let occupancy_rate = if available_room_nights > 0 {
        (rooms_sold as f64 / available_room_nights as f64) * 100.0
    } else {
        0.0
    };

    // Occupancy by room type
    let by_room_type = sqlx::query(
        r#"
        SELECT
            rt.name AS room_type,
            COALESCE(SUM(GREATEST(0, LEAST(b.check_out_date, ($2::date + 1)) - GREATEST(b.check_in_date, $1::date))), 0)::bigint AS bookings,
            COALESCE(SUM(
                b.total_amount * GREATEST(0, LEAST(b.check_out_date, ($2::date + 1)) - GREATEST(b.check_in_date, $1::date))::numeric
                / GREATEST(b.check_out_date - b.check_in_date, 1)
            ), 0) AS revenue
        FROM bookings b
        JOIN rooms r ON b.room_id = r.id
        JOIN room_types rt ON r.room_type_id = rt.id
        WHERE b.check_in_date <= $2 AND b.check_out_date > $1
        AND b.status NOT IN ('voided', 'comp_void', 'no_show')
        GROUP BY rt.name
        ORDER BY bookings DESC
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let by_room_type_json: Vec<serde_json::Value> = by_room_type
        .iter()
        .map(|row| {
            let revenue = row_mappers::get_opt_decimal(row, "revenue").unwrap_or(Decimal::ZERO);
            serde_json::json!({
                "room_type": row.get::<String, _>("room_type"),
                "bookings": row_i64(row, "bookings"),
                "revenue": revenue.to_string().parse::<f64>().unwrap_or(0.0)
            })
        })
        .collect();

    // Daily breakdown
    let daily_data = sqlx::query(
        r#"
        SELECT check_in_date, COUNT(*) AS bookings, SUM(total_amount) AS revenue
        FROM bookings
        WHERE check_in_date >= $1 AND check_in_date <= $2
        AND status NOT IN ('voided', 'comp_void', 'no_show')
        GROUP BY check_in_date
        ORDER BY check_in_date
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let daily_json: Vec<serde_json::Value> = daily_data
        .iter()
        .map(|row| {
            let date: NaiveDate = row.get("check_in_date");
            let count = row_i64(row, "bookings");
            let revenue = row_mappers::get_opt_decimal(row, "revenue").unwrap_or(Decimal::ZERO);
            serde_json::json!({
                "date": date.to_string(),
                "bookings": count,
                "revenue": revenue.to_string().parse::<f64>().unwrap_or(0.0),
                "occupancy_rate": if total_rooms > 0 { (count as f64 / total_rooms as f64) * 100.0 } else { 0.0 }
            })
        })
        .collect();

    Ok(serde_json::json!({
        "period": {
            "start": start_date.to_string(),
            "end": end_date.to_string(),
            "days": days_in_range
        },
        "summary": {
            "total_rooms": total_rooms,
            "rooms_sold": rooms_sold,
            "available_room_nights": available_room_nights,
            "occupancy_rate": occupancy_rate,
            "total_revenue": total_revenue.to_string().parse::<f64>().unwrap_or(0.0),
            "adr": adr.to_string().parse::<f64>().unwrap_or(0.0),
            "revpar": revpar.to_string().parse::<f64>().unwrap_or(0.0)
        },
        "by_room_type": by_room_type_json,
        "daily": daily_json
    }))
}

// Revenue Report - Revenue breakdown and analysis
async fn generate_revenue_report(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    // Allocate the booking's gross total across its stay dates. Rounded
    // cumulative slices telescope exactly to `total_amount` while spreading
    // fractional cents across nights. Compute each night index against the
    // original stay length, expanding only nights inside the requested window.
    let rows = sqlx::query(
        r#"
        WITH stay_nights AS (
            SELECT b.id AS booking_id, rt.name AS room_type, b.source,
                   b.payment_status, b.total_amount,
                   GREATEST(b.check_out_date - b.check_in_date, 1)::int AS nights,
                   gs::date AS stay_date,
                   (gs::date - b.check_in_date + 1)::int AS night_number
            FROM bookings b
            JOIN rooms r ON r.id = b.room_id
            JOIN room_types rt ON rt.id = r.room_type_id
            CROSS JOIN LATERAL generate_series(
                GREATEST(b.check_in_date, $1),
                LEAST(GREATEST(b.check_out_date - 1, b.check_in_date), $2),
                interval '1 day'
            ) AS gs
            WHERE b.status NOT IN ('voided', 'comp_void', 'no_show')
              AND b.check_in_date <= $2
              AND b.check_out_date >= $1
        ),
        allocated AS (
            SELECT booking_id, room_type, source, payment_status, stay_date,
                   ROUND(total_amount * night_number / nights, 2)
                     - ROUND(total_amount * (night_number - 1) / nights, 2) AS revenue
            FROM stay_nights
        ),
        grouped AS (
            SELECT 'total'::text AS section, NULL::text AS label, NULL::date AS stay_date,
                   COUNT(DISTINCT booking_id)::bigint AS bookings,
                   COALESCE(SUM(revenue), 0) AS revenue
            FROM allocated
            UNION ALL
            SELECT 'room_type', room_type, NULL::date,
                   COUNT(DISTINCT booking_id)::bigint, COALESCE(SUM(revenue), 0)
            FROM allocated GROUP BY room_type
            UNION ALL
            SELECT 'source', source, NULL::date,
                   COUNT(DISTINCT booking_id)::bigint, COALESCE(SUM(revenue), 0)
            FROM allocated GROUP BY source
            UNION ALL
            SELECT 'payment_status', payment_status, NULL::date,
                   COUNT(DISTINCT booking_id)::bigint, COALESCE(SUM(revenue), 0)
            FROM allocated GROUP BY payment_status
            UNION ALL
            SELECT 'daily', NULL::text, stay_date,
                   COUNT(*)::bigint, COALESCE(SUM(revenue), 0)
            FROM allocated GROUP BY stay_date
        )
        SELECT section, label, stay_date, bookings, revenue
        FROM grouped
        ORDER BY section,
                 CASE WHEN section = 'daily' THEN stay_date END NULLS FIRST,
                 revenue DESC, label NULLS FIRST
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let mut total = Decimal::ZERO;
    let mut by_room_type_json = Vec::new();
    let mut by_source_json = Vec::new();
    let mut by_payment_status_json = Vec::new();
    let mut daily_json = Vec::new();
    for row in &rows {
        let section: String = row.try_get("section").map_err(ApiError::from)?;
        let revenue: Decimal = row.try_get("revenue").map_err(ApiError::from)?;
        let bookings: i64 = row.try_get("bookings").map_err(ApiError::from)?;
        match section.as_str() {
            "total" => total = revenue,
            "room_type" => {
                let label: String = row.try_get("label").map_err(ApiError::from)?;
                by_room_type_json.push(serde_json::json!({
                    "room_type": label,
                    "bookings": bookings,
                    "revenue": decimal_to_f64(revenue)
                }));
            }
            "source" => {
                let label: Option<String> = row.try_get("label").map_err(ApiError::from)?;
                by_source_json.push(serde_json::json!({
                    "source": label.unwrap_or_else(|| "unknown".to_string()),
                    "bookings": bookings,
                    "revenue": decimal_to_f64(revenue)
                }));
            }
            "payment_status" => {
                let label: Option<String> = row.try_get("label").map_err(ApiError::from)?;
                by_payment_status_json.push(serde_json::json!({
                    "payment_status": label.unwrap_or_else(|| "unknown".to_string()),
                    "bookings": bookings,
                    "revenue": decimal_to_f64(revenue)
                }));
            }
            "daily" => {
                let date: NaiveDate = row.try_get("stay_date").map_err(ApiError::from)?;
                daily_json.push(serde_json::json!({
                    "date": date.to_string(),
                    "bookings": bookings,
                    "revenue": decimal_to_f64(revenue)
                }));
            }
            _ => unreachable!("the revenue query emits only known sections"),
        }
    }

    Ok(serde_json::json!({
        "period": {
            "start": start_date.to_string(),
            "end": end_date.to_string()
        },
        "total_revenue": decimal_to_f64(total),
        "by_room_type": by_room_type_json,
        "by_source": by_source_json,
        "by_payment_status": by_payment_status_json,
        "daily": daily_json
    }))
}

// Payment Status Report - Outstanding payments and payment performance
async fn generate_payment_status_report(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    let status_sql = LIVE_PAYMENT_STATUS_EXPR.trim();
    let balance_sql = LIVE_BALANCE_EXPR.trim();
    let joins = LIVE_PAYMENT_LATERAL_JOINS.trim();

    // Derive status & balance once per stay in the period instead of running the
    // LATERAL joins twice across separate by-status and outstanding queries.
    let period_sql = format!(
        r#"
        WITH scoped AS (
            SELECT b.total_amount,
                   ({status_sql}) AS payment_status,
                   ({balance_sql}) AS balance_due
            FROM bookings b
            {joins}
            WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
              AND b.status NOT IN ('voided', 'comp_void', 'no_show')
        )
        SELECT payment_status,
               COUNT(*) AS bookings,
               SUM(total_amount) AS total_amount,
               COALESCE(SUM(balance_due) FILTER (WHERE payment_status IN ('unpaid', 'unpaid_deposit', 'partial')), 0) AS outstanding_balance
        FROM scoped
        GROUP BY payment_status
        ORDER BY COUNT(*) DESC
        "#
    );
    let by_status = sqlx::query(sqlx::AssertSqlSafe(&*period_sql))
        .bind(start_date)
        .bind(end_date)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let outstanding: Decimal = by_status
        .iter()
        .map(|row| {
            row_mappers::get_opt_decimal(row, "outstanding_balance").unwrap_or(Decimal::ZERO)
        })
        .sum();

    // Overdue payments (past check-out with live unpaid/partial status): pre-aggregate
    // payments/ledgers once and resolve guest/room names only for the top 50 rows.
    let overdue_sql = format!(
        r#"
        WITH bk_charge AS (
            SELECT DISTINCT ON (cl.booking_id)
                   cl.booking_id, cl.amount, cl.paid_amount
            FROM customer_ledgers cl
            WHERE cl.post_type = 'room_charge'
              AND cl.status <> 'void'
              AND cl.void_at IS NULL
              AND COALESCE(cl.is_reversal, FALSE) = FALSE
            ORDER BY cl.booking_id, cl.created_at DESC
        ),
        bk_pay AS (
            SELECT p.booking_id,
                   GREATEST(
                       COALESCE(SUM(p.amount - COALESCE(p.refund_amount, 0)) FILTER (
                           WHERE p.status = 'completed'
                             AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                       ), 0)
                       - GREATEST(
                           COALESCE(SUM(p.amount) FILTER (
                               WHERE p.status <> 'void'
                                 AND COALESCE(p.payment_type, 'booking') = 'refund'
                                 AND COALESCE(p.notes, '') LIKE 'Room charge refunded%'
                           ), 0)
                           - COALESCE(SUM(GREATEST(p.amount - COALESCE(p.refund_amount, 0), 0)) FILTER (
                               WHERE p.status = 'refunded'
                                 AND COALESCE(p.payment_type, 'booking') NOT IN ('refund', 'deposit', 'deposit_forfeited', 'service', 'damage')
                           ), 0),
                           0
                       ),
                       0
                   ) AS completed_paid
            FROM payments p
            GROUP BY p.booking_id
        ),
        overdue_ids AS (
            SELECT b.id, b.booking_number, b.guest_id, b.room_id,
                   b.total_amount, b.check_out_date,
                   {status_sql} AS payment_status
            FROM bookings b
            LEFT JOIN bk_charge ON bk_charge.booking_id = b.id
            LEFT JOIN bk_pay ON bk_pay.booking_id = b.id
            WHERE b.check_out_date < CURRENT_DATE
              AND b.status NOT IN ('voided', 'comp_void', 'no_show')
              AND ({status_sql}) IN ('unpaid', 'unpaid_deposit', 'partial')
            ORDER BY b.check_out_date DESC
            LIMIT 50
        )
        SELECT b.id, b.booking_number, g.nick_name AS guest_name, r.room_number,
               b.total_amount, b.check_out_date, b.payment_status
        FROM overdue_ids b
        JOIN guests g ON b.guest_id = g.id
        JOIN rooms r ON b.room_id = r.id
        ORDER BY b.check_out_date DESC
        "#
    );
    let overdue = sqlx::query(sqlx::AssertSqlSafe(&*overdue_sql))
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

    let by_status_json: Vec<serde_json::Value> = by_status
        .iter()
        .map(|row| {
            let amount = row_mappers::get_opt_decimal(row, "total_amount").unwrap_or(Decimal::ZERO);
            serde_json::json!({
                "payment_status": row.try_get::<Option<String>, _>("payment_status").ok().flatten().unwrap_or_else(|| "unknown".to_string()),
                "count": row_i64(row, "bookings"),
                "total_amount": amount.to_string().parse::<f64>().unwrap_or(0.0)
            })
        })
        .collect();

    let overdue_json: Vec<serde_json::Value> = overdue
        .iter()
        .map(|row| {
            let amount = row_mappers::get_decimal(row, "total_amount");
            let check_out: NaiveDate = row.get("check_out_date");
            serde_json::json!({
                "id": row.get::<i64, _>("id"),
                "booking_number": row.get::<String, _>("booking_number"),
                "guest_name": row.get::<String, _>("guest_name"),
                "room_number": row.get::<String, _>("room_number"),
                "total_amount": amount.to_string().parse::<f64>().unwrap_or(0.0),
                "check_out_date": check_out.to_string(),
                "payment_status": row.try_get::<Option<String>, _>("payment_status").ok().flatten()
            })
        })
        .collect();

    Ok(serde_json::json!({
        "period": {
            "start": start_date.to_string(),
            "end": end_date.to_string()
        },
        "by_status": by_status_json,
        "outstanding_balance": outstanding.to_string().parse::<f64>().unwrap_or(0.0),
        "overdue": overdue_json,
        "overdue_count": overdue_json.len()
    }))
}

// Complimentary Report - Track complimentary stays
async fn generate_complimentary_report(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    // All complimentary bookings
    let complimentary = sqlx::query(
        r#"
        SELECT b.id, b.booking_number, COALESCE(g.nick_name, '') AS guest_name, COALESCE(r.room_number, '') AS room_number,
               b.check_in_date, b.check_out_date,
               b.is_complimentary, b.complimentary_reason,
               b.complimentary_start_date, b.complimentary_end_date,
               b.original_total_amount, b.total_amount, b.complimentary_nights,
               COALESCE(b.status, 'confirmed') AS status
        FROM bookings b
        JOIN guests g ON b.guest_id = g.id
        JOIN rooms r ON b.room_id = r.id
        WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
        AND b.is_complimentary = true
        AND b.status NOT IN ('voided', 'comp_void')
        ORDER BY b.check_in_date DESC
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // Summary stats
    let mut total_complimentary_nights = 0i32;
    let mut total_original_amount = Decimal::ZERO;
    let mut total_actual_amount = Decimal::ZERO;
    let mut partial_count = 0i64;
    let mut full_count = 0i64;
    let mut reasons_map: std::collections::HashMap<String, i64> = std::collections::HashMap::new();

    let bookings_json: Vec<serde_json::Value> = complimentary
        .iter()
        .map(|row| {
            let id: i64 = row.get("id");
            let booking_number: String = row.get("booking_number");
            let guest_name: String = row.get("guest_name");
            let room_number: String = row.get("room_number");
            let check_in: NaiveDate = row.get("check_in_date");
            let check_out: NaiveDate = row.get("check_out_date");
            let is_complimentary: Option<bool> = row.try_get("is_complimentary").ok().flatten();
            let reason: Option<String> = row.try_get("complimentary_reason").ok().flatten();
            let comp_start: Option<NaiveDate> = row.try_get("complimentary_start_date").ok().flatten();
            let comp_end: Option<NaiveDate> = row.try_get("complimentary_end_date").ok().flatten();
            let original = row_mappers::get_opt_decimal(row, "original_total_amount");
            let actual = row_mappers::get_decimal(row, "total_amount");
            let nights: Option<i32> = row.try_get("complimentary_nights").ok().flatten();
            let status: String = row.try_get::<Option<String>, _>("status").ok().flatten().unwrap_or_default();

            total_complimentary_nights += nights.unwrap_or(0);
            total_original_amount += original.unwrap_or(Decimal::ZERO);
            total_actual_amount += actual;

            if status == "fully_complimentary" {
                full_count += 1;
            } else if status == "partial_complimentary" {
                partial_count += 1;
            }

            let reason_key = reason.clone().unwrap_or_else(|| "Not specified".to_string());
            *reasons_map.entry(reason_key).or_insert(0) += 1;

            serde_json::json!({
                "id": id,
                "booking_number": booking_number,
                "guest_name": guest_name,
                "room_number": room_number,
                "check_in_date": check_in.to_string(),
                "check_out_date": check_out.to_string(),
                "is_complimentary": is_complimentary,
                "complimentary_reason": reason,
                "complimentary_start_date": comp_start.map(|d| d.to_string()),
                "complimentary_end_date": comp_end.map(|d| d.to_string()),
                "original_amount": original.unwrap_or(Decimal::ZERO).to_string().parse::<f64>().unwrap_or(0.0),
                "actual_amount": actual.to_string().parse::<f64>().unwrap_or(0.0),
                "complimentary_nights": nights,
                "status": status
            })
        })
        .collect();

    let discount_given = total_original_amount - total_actual_amount;

    let reasons_json: Vec<serde_json::Value> = reasons_map
        .into_iter()
        .map(|(reason, count)| serde_json::json!({ "reason": reason, "count": count }))
        .collect();

    Ok(serde_json::json!({
        "period": {
            "start": start_date.to_string(),
            "end": end_date.to_string()
        },
        "summary": {
            "total_bookings": bookings_json.len(),
            "partial_complimentary": partial_count,
            "fully_complimentary": full_count,
            "total_complimentary_nights": total_complimentary_nights,
            "original_revenue": total_original_amount.to_string().parse::<f64>().unwrap_or(0.0),
            "actual_revenue": total_actual_amount.to_string().parse::<f64>().unwrap_or(0.0),
            "discount_given": discount_given.to_string().parse::<f64>().unwrap_or(0.0)
        },
        "by_reason": reasons_json,
        "bookings": bookings_json
    }))
}

// Guest Statistics Report - Guest demographics and patterns
async fn generate_guest_statistics_report(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    // Total unique guests in period
    let unique_guests: Option<i64> = sqlx::query_scalar(
        r#"
        SELECT COUNT(DISTINCT guest_id)::bigint FROM bookings
        WHERE check_in_date >= $1 AND check_in_date <= $2
        AND status NOT IN ('voided', 'comp_void', 'no_show')
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    let unique_guests = unique_guests.unwrap_or(0);

    // New vs returning guests
    let new_guests: Option<i64> = sqlx::query_scalar(
        r#"
        SELECT COUNT(DISTINCT b.guest_id)::bigint
        FROM bookings b
        WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
        AND b.status NOT IN ('voided', 'comp_void', 'no_show')
        AND NOT EXISTS (
            SELECT 1 FROM bookings prev
            WHERE prev.guest_id = b.guest_id
            AND prev.check_in_date < $1
            AND prev.status NOT IN ('voided', 'comp_void', 'no_show')
        )
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;
    let new_guests = new_guests.unwrap_or(0);

    let returning_guests = unique_guests - new_guests;

    // Tourist vs non-tourist (is_tourist is in bookings table)
    let tourist_stats: Vec<(Option<bool>, i64)> = sqlx::query_as(
        r#"
        SELECT b.is_tourist, COUNT(DISTINCT b.guest_id)::bigint
        FROM bookings b
        WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
        AND b.status NOT IN ('voided', 'comp_void', 'no_show')
        GROUP BY b.is_tourist
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let mut tourists = 0i64;
    let mut non_tourists = 0i64;
    for (is_tourist, count) in tourist_stats {
        if is_tourist.unwrap_or(false) {
            tourists += count;
        } else {
            non_tourists += count;
        }
    }

    // Average stay duration
    let avg_stay: Option<f64> = sqlx::query_scalar(
        r#"
        SELECT AVG(check_out_date - check_in_date)::float
        FROM bookings
        WHERE check_in_date >= $1 AND check_in_date <= $2
        AND status NOT IN ('voided', 'comp_void', 'no_show')
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // Nationality breakdown (if available)
    let by_nationality: Vec<(Option<String>, i64)> = sqlx::query_as(
        r#"
        SELECT g.nationality, COUNT(DISTINCT b.guest_id)
        FROM bookings b
        JOIN guests g ON b.guest_id = g.id
        WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
        AND b.status NOT IN ('voided', 'comp_void', 'no_show')
        AND g.nationality IS NOT NULL
        GROUP BY g.nationality
        ORDER BY COUNT(*) DESC
        LIMIT 10
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let by_nationality_json: Vec<serde_json::Value> = by_nationality
        .into_iter()
        .map(|(nationality, count)| {
            serde_json::json!({
                "nationality": nationality.unwrap_or_else(|| "Unknown".to_string()),
                "count": count
            })
        })
        .collect();

    // Top guests by bookings
    let top_guests = sqlx::query(
        r#"
        SELECT g.id, g.nick_name, COUNT(*) AS booking_count, SUM(b.total_amount) AS total_spent
        FROM bookings b
        JOIN guests g ON b.guest_id = g.id
        WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
        AND b.status NOT IN ('voided', 'comp_void', 'no_show')
        GROUP BY g.id, g.nick_name
        ORDER BY COUNT(*) DESC
        LIMIT 10
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let top_guests_json: Vec<serde_json::Value> = top_guests
        .iter()
        .map(|row| {
            let revenue = row_mappers::get_opt_decimal(row, "total_spent").unwrap_or(Decimal::ZERO);
            serde_json::json!({
                "id": row.get::<i64, _>("id"),
                "name": row.get::<String, _>("nick_name"),
                "bookings": row_i64(row, "booking_count"),
                "total_spent": revenue.to_string().parse::<f64>().unwrap_or(0.0)
            })
        })
        .collect();

    Ok(serde_json::json!({
        "period": {
            "start": start_date.to_string(),
            "end": end_date.to_string()
        },
        "summary": {
            "unique_guests": unique_guests,
            "new_guests": new_guests,
            "returning_guests": returning_guests,
            "tourists": tourists,
            "non_tourists": non_tourists,
            "average_stay_nights": avg_stay.unwrap_or(0.0)
        },
        "by_nationality": by_nationality_json,
        "top_guests": top_guests_json
    }))
}

// Room Performance Report - Room and room type analysis
async fn generate_room_performance_report(
    pool: &DbPool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<serde_json::Value, ApiError> {
    // Performance by room number
    let by_room = sqlx::query(
        r#"
        SELECT r.room_number, rt.name as room_type, COUNT(*) AS bookings, SUM(b.total_amount) AS revenue
        FROM bookings b
        JOIN rooms r ON b.room_id = r.id
        JOIN room_types rt ON r.room_type_id = rt.id
        WHERE b.check_in_date >= $1 AND b.check_in_date <= $2
        AND b.status NOT IN ('voided', 'comp_void', 'no_show')
        GROUP BY r.room_number, rt.name
        ORDER BY SUM(b.total_amount) DESC
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // Performance by room type
    let by_type = sqlx::query(
        r#"
        SELECT rt.name AS room_type, COUNT(DISTINCT r.id) AS room_count,
               COUNT(b.id) AS bookings, SUM(b.total_amount) AS revenue
        FROM rooms r
        JOIN room_types rt ON r.room_type_id = rt.id
        LEFT JOIN bookings b ON b.room_id = r.id
            AND b.check_in_date >= $1 AND b.check_in_date <= $2
            AND b.status NOT IN ('voided', 'comp_void', 'no_show')
        WHERE r.is_active = true
        GROUP BY rt.name
        ORDER BY SUM(b.total_amount) DESC NULLS LAST
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // Underperforming rooms (rooms with 0 or few bookings)
    let underperforming: Vec<(String, String, i64)> = sqlx::query_as(
        r#"
        SELECT r.room_number, rt.name, COUNT(b.id)
        FROM rooms r
        JOIN room_types rt ON r.room_type_id = rt.id
        LEFT JOIN bookings b ON b.room_id = r.id
            AND b.check_in_date >= $1 AND b.check_in_date <= $2
            AND b.status NOT IN ('voided', 'comp_void', 'no_show')
        WHERE r.is_active = true
        GROUP BY r.room_number, rt.name
        HAVING COUNT(b.id) < 2
        ORDER BY COUNT(b.id) ASC, r.room_number
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let by_room_json: Vec<serde_json::Value> = by_room
        .iter()
        .map(|row| {
            let revenue = row_mappers::get_opt_decimal(row, "revenue").unwrap_or(Decimal::ZERO);
            serde_json::json!({
                "room_number": row.get::<String, _>("room_number"),
                "room_type": row.get::<String, _>("room_type"),
                "bookings": row_i64(row, "bookings"),
                "revenue": revenue.to_string().parse::<f64>().unwrap_or(0.0)
            })
        })
        .collect();

    let by_type_json: Vec<serde_json::Value> = by_type
        .iter()
        .map(|row| {
            let revenue = row_mappers::get_opt_decimal(row, "revenue").unwrap_or(Decimal::ZERO);
            serde_json::json!({
                "room_type": row.get::<String, _>("room_type"),
                "room_count": row_i64(row, "room_count"),
                "bookings": row_i64(row, "bookings"),
                "revenue": revenue.to_string().parse::<f64>().unwrap_or(0.0)
            })
        })
        .collect();

    let underperforming_json: Vec<serde_json::Value> = underperforming
        .into_iter()
        .map(|(room_number, room_type, bookings)| {
            serde_json::json!({
                "room_number": room_number,
                "room_type": room_type,
                "bookings": bookings
            })
        })
        .collect();

    Ok(serde_json::json!({
        "period": {
            "start": start_date.to_string(),
            "end": end_date.to_string()
        },
        "by_room": by_room_json,
        "by_type": by_type_json,
        "underperforming": underperforming_json
    }))
}

// Company Ledger Statement Report - Per-company account statement
async fn generate_company_ledger_statement(
    pool: &DbPool,
    _start_date: NaiveDate,
    end_date: NaiveDate,
    company_name: Option<&str>,
) -> Result<serde_json::Value, ApiError> {
    // If no company specified, return list of companies with ledgers
    if company_name.is_none() {
        let companies = sqlx::query(
            r#"
            SELECT company_name, COUNT(*) as entry_count, COALESCE(SUM(balance_due), 0) as total_balance
            FROM customer_ledgers
            WHERE status NOT IN ('void')
            GROUP BY company_name
            ORDER BY company_name
            LIMIT 1000
            "#
        )
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::Database(e.to_string()))?;

        let company_list: Vec<serde_json::Value> = companies
            .iter()
            .map(|row| {
                serde_json::json!({
                    "company_name": row.get::<String, _>("company_name"),
                    "entry_count": row_i64(row, "entry_count"),
                    "total_balance": row_mappers::get_decimal(row, "total_balance")
                })
            })
            .collect();

        return Ok(serde_json::json!({
            "type": "company_list",
            "companies": company_list
        }));
    }

    let company =
        company_name.ok_or_else(|| ApiError::BadRequest("Company name is required".to_string()))?;

    // Get company details from the most recent ledger entry
    #[allow(clippy::type_complexity)]
    let company_info: Option<(
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = sqlx::query_as(
        r#"
        SELECT
            company_name, company_registration_number, contact_person, contact_email, contact_phone,
            billing_address_line1, billing_city, billing_state, billing_postal_code, billing_country
        FROM customer_ledgers
        WHERE company_name = $1
        ORDER BY customer_ledgers.created_at DESC
        LIMIT 1
        "#,
    )
    .bind(company)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let (
        comp_name,
        reg_number,
        contact_person,
        contact_email,
        contact_phone,
        address_line1,
        city,
        state,
        postal_code,
        country,
    ) = company_info.ok_or_else(|| {
        ApiError::NotFound(format!("No ledger entries found for company: {}", company))
    })?;

    // Get all ledger entries for this company
    let ledger_entries = sqlx::query(
        r#"
        SELECT
            customer_ledgers.id,
            customer_ledgers.description,
            customer_ledgers.expense_type,
            customer_ledgers.amount,
            customer_ledgers.paid_amount,
            customer_ledgers.balance_due,
            customer_ledgers.status,
            customer_ledgers.invoice_number,
            customer_ledgers.invoice_date,
            customer_ledgers.due_date,
            (customer_ledgers.created_at AT TIME ZONE current_setting('TimeZone'))::date AS created_date,
            b.check_in_date,
            b.check_out_date
        FROM customer_ledgers
        LEFT JOIN bookings b ON b.id = customer_ledgers.booking_id
        WHERE customer_ledgers.company_name = $1
          AND customer_ledgers.status NOT IN ('void')
          AND COALESCE(
              customer_ledgers.invoice_date,
              (customer_ledgers.created_at AT TIME ZONE current_setting('TimeZone'))::date
          ) <= $2
        ORDER BY customer_ledgers.created_at DESC
        LIMIT 5000
        "#,
    )
    .bind(company)
    .bind(end_date)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    // Calculate aging buckets based on invoice_date or created_at,
    // anchored to the hotel business day (session timezone), not server OS time
    let today = hotel_today(pool).await?;
    let mut open_balance = Decimal::ZERO;
    let mut days_31_60 = Decimal::ZERO;
    let mut days_61_90 = Decimal::ZERO;
    let mut days_91_120 = Decimal::ZERO;
    let mut over_120_days = Decimal::ZERO;

    let mut transactions: Vec<serde_json::Value> = Vec::new();
    let mut total_original = Decimal::ZERO;
    let mut total_payments = Decimal::ZERO;
    let mut total_open = Decimal::ZERO;

    for entry in &ledger_entries {
        let id: i64 = entry.get("id");
        let description: String = entry.get("description");
        let expense_type: String = entry.get("expense_type");
        let amount = row_mappers::get_decimal(entry, "amount");
        let paid_amount = row_mappers::get_decimal(entry, "paid_amount");
        let balance_due = row_mappers::get_decimal(entry, "balance_due");
        let status: String = entry.get("status");
        let invoice_number: Option<String> = entry.try_get("invoice_number").ok();
        let invoice_date: Option<NaiveDate> = entry.try_get("invoice_date").ok();
        let due_date: Option<NaiveDate> = entry.try_get("due_date").ok();
        let check_in_date: Option<NaiveDate> = entry.try_get("check_in_date").ok();
        let check_out_date: Option<NaiveDate> = entry.try_get("check_out_date").ok();
        let created_date: NaiveDate = entry.get("created_date");

        // Calculate days old
        let entry_date = invoice_date.unwrap_or(created_date);
        let days_old = (today - entry_date).num_days();

        // Categorize into aging buckets
        if balance_due > Decimal::ZERO {
            if days_old <= 30 {
                open_balance += balance_due;
            } else if days_old <= 60 {
                days_31_60 += balance_due;
            } else if days_old <= 90 {
                days_61_90 += balance_due;
            } else if days_old <= 120 {
                days_91_120 += balance_due;
            } else {
                over_120_days += balance_due;
            }
        }

        total_original += amount;
        total_payments += paid_amount;
        total_open += balance_due;

        transactions.push(serde_json::json!({
            "id": id,
            "invoice_date": invoice_date.map(|d| d.format("%d/%m/%y").to_string()),
            "voucher": description,
            "invoice": invoice_number,
            "reference": expense_type,
            "original_amount": amount,
            "payments_received": paid_amount,
            "finance_charges": 0,
            "open_amount": balance_due,
            "status": status,
            "due_date": due_date.map(|d| d.format("%d/%m/%y").to_string()),
            "check_in_date": check_in_date.map(|d| d.format("%d/%m/%y").to_string()),
            "check_out_date": check_out_date.map(|d| d.format("%d/%m/%y").to_string()),
            "days_old": days_old
        }));
    }

    // Get last payment info
    let last_payment = sqlx::query(
        r#"
        SELECT payment_amount,
               clp.payment_date::date AS payment_date
        FROM customer_ledger_payments clp
        INNER JOIN customer_ledgers cl ON clp.ledger_id = cl.id
        WHERE cl.company_name = $1
        ORDER BY clp.payment_date DESC, clp.created_at DESC
        LIMIT 1
        "#,
    )
    .bind(company)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::Database(e.to_string()))?;

    let (last_payment_amount, last_payment_date) = last_payment
        .as_ref()
        .map(|row| {
            let amount = row_mappers::get_decimal(row, "payment_amount");
            let date: NaiveDate = row.get("payment_date");
            (amount, Some(date.format("%d/%m/%Y").to_string()))
        })
        .unwrap_or((Decimal::ZERO, None));

    Ok(serde_json::json!({
        "type": "company_statement",
        "company": {
            "name": comp_name,
            "registration_number": reg_number,
            "contact_person": contact_person,
            "contact_email": contact_email,
            "contact_phone": contact_phone,
            "address": {
                "line1": address_line1,
                "city": city,
                "state": state,
                "postal_code": postal_code,
                "country": country
            }
        },
        "statement_date": end_date.format("%d/%m/%Y").to_string(),
        "balance_due": total_open,
        "last_payment": {
            "amount": last_payment_amount,
            "date": last_payment_date
        },
        "existing_credit": 0,
        "aging": {
            "open_balance": open_balance,
            "days_31_60": days_31_60,
            "days_61_90": days_61_90,
            "days_91_120": days_91_120,
            "over_120_days": over_120_days
        },
        "transactions": transactions,
        "totals": {
            "original_amount": total_original,
            "payments_received": total_payments,
            "open_amount": total_open
        }
    }))
}

#[cfg(test)]
mod stay_date_telescoping_property_tests {
    use proptest::prelude::*;
    use rust_decimal::{Decimal, RoundingStrategy};

    fn night_slice(total: Decimal, nights: i64, k: i64) -> Decimal {
        let n = Decimal::from(nights);
        let cur = (total * Decimal::from(k) / n)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
        let prev = (total * Decimal::from(k - 1) / n)
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
        cur - prev
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(96))]

        #[test]
        fn prop_stay_date_telescoping_conserves_total_and_is_window_additive(
            cents in 0i64..=10_000_000,
            nights in 1i64..=365,
            split_frac in 0usize..=100,
        ) {
            let total = Decimal::new(cents, 2);
            let slices: Vec<Decimal> = (1..=nights)
                .map(|k| night_slice(total, nights, k))
                .collect();
            let sum_all: Decimal = slices.iter().copied().sum();
            prop_assert_eq!(sum_all, total);

            let split = (nights as usize * split_frac) / 100;
            let left: Decimal = slices[..split].iter().copied().sum();
            let right: Decimal = slices[split..].iter().copied().sum();
            prop_assert_eq!(left + right, total);

            let min_s = slices.iter().copied().min().expect("non-empty slices");
            let max_s = slices.iter().copied().max().expect("non-empty slices");
            prop_assert!(max_s - min_s <= Decimal::new(1, 2));
        }
    }
}
