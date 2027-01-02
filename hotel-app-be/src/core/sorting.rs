//! Shared allow-listed multi-column SQL sorting utilities.
//!
//! Parses an optional `sort` query parameter (`field:dir,field2:dir`) with
//! backwards-compatible fallback to legacy `sort_by` / `sort_order` parameters
//! and per-endpoint defaults. Only static allow-listed SQL expressions are ever
//! emitted — raw user input is never interpolated into SQL.

use std::collections::HashSet;

/// Sort direction for a single `ORDER BY` clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Asc,
    Desc,
}

impl SortDirection {
    /// Parses `"asc"` / `"desc"` case-insensitively.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("asc") {
            Some(Self::Asc)
        } else if trimmed.eq_ignore_ascii_case("desc") {
            Some(Self::Desc)
        } else {
            None
        }
    }

    /// SQL keyword for this direction.
    pub const fn as_sql(self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
        }
    }
}

/// How an allow-listed sort key maps to PostgreSQL `ORDER BY` expressions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortExpr {
    /// Standard SQL column or select-list alias expression.
    Column(&'static str),
    /// Natural alphanumeric ordering for room numbers (`102` before `1001`, `A2` before `A10`).
    NaturalRoom(&'static str),
}

/// Allow-listed sort column descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortColumn {
    pub key: &'static str,
    pub aliases: &'static [&'static str],
    pub expr: SortExpr,
    pub default_dir: SortDirection,
    pub nulls_last: bool,
    pub requires_full_query: bool,
}

impl SortColumn {
    pub const fn new(key: &'static str, expr: SortExpr, default_dir: SortDirection) -> Self {
        Self {
            key,
            aliases: &[],
            expr,
            default_dir,
            nulls_last: false,
            requires_full_query: false,
        }
    }

    pub const fn with_aliases(mut self, aliases: &'static [&'static str]) -> Self {
        self.aliases = aliases;
        self
    }

    pub const fn with_nulls_last(mut self) -> Self {
        self.nulls_last = true;
        self
    }

    pub const fn with_full_query(mut self) -> Self {
        self.requires_full_query = true;
        self
    }

    fn matches(&self, candidate: &str) -> bool {
        self.key.eq_ignore_ascii_case(candidate)
            || self
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(candidate))
    }

    fn render_sql(&self, dir: SortDirection) -> String {
        let dir_sql = dir.as_sql();
        let nulls_suffix = if self.nulls_last { " NULLS LAST" } else { "" };
        match self.expr {
            SortExpr::Column(col) => format!("{col} {dir_sql}{nulls_suffix}"),
            SortExpr::NaturalRoom(col) => format!(
                "substring({col} FROM '^[^0-9]*') {dir_sql}{nulls_suffix}, \
                 NULLIF(substring({col} FROM '[0-9]{{1,18}}'), '')::bigint {dir_sql} NULLS LAST, \
                 {col} {dir_sql}{nulls_suffix}"
            ),
        }
    }
}

/// One resolved sort clause after allow-list validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedSortClause {
    pub key: &'static str,
    pub dir: SortDirection,
    pub requires_full_query: bool,
}

/// Complete resolved `ORDER BY` specification for a query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSort {
    /// Ready-to-use SQL expression list for `ORDER BY {order_by}`.
    pub order_by: String,
    pub clauses: Vec<ResolvedSortClause>,
    pub requires_full_query: bool,
}

pub const DEFAULT_MAX_SORT_KEYS: usize = 5;

fn find_column<'a>(allowed: &'a [SortColumn], key: &str) -> Option<&'a SortColumn> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    allowed.iter().find(|col| col.matches(trimmed))
}

/// Resolves multi-sort clauses from `sort` (or legacy `sort_by` + `sort_order`),
/// falling back to `defaults` and appending a deterministic `tie_breaker`.
pub fn resolve_sort(
    sort: Option<&str>,
    legacy_sort_by: Option<&str>,
    legacy_sort_order: Option<&str>,
    allowed: &[SortColumn],
    defaults: &[(&str, SortDirection)],
    tie_breaker: &str,
    max_keys: usize,
) -> ResolvedSort {
    let cap = max_keys.max(1);
    let mut selected: Vec<(&SortColumn, SortDirection)> = Vec::new();
    let mut seen: HashSet<&'static str> = HashSet::new();

    if let Some(raw_sort) = sort.map(str::trim).filter(|s| !s.is_empty()) {
        for token in raw_sort.split(',') {
            if selected.len() >= cap {
                break;
            }
            let token = token.trim();
            if token.is_empty() {
                continue;
            }
            let (raw_key, raw_dir) = match token.split_once(':') {
                Some((k, d)) => (k.trim(), Some(d.trim())),
                None => (token, None),
            };
            let Some(col) = find_column(allowed, raw_key) else {
                continue;
            };
            if !seen.insert(col.key) {
                continue;
            }
            let dir = raw_dir
                .and_then(SortDirection::parse)
                .unwrap_or(col.default_dir);
            selected.push((col, dir));
        }
    } else if let Some(raw_by) = legacy_sort_by.map(str::trim).filter(|s| !s.is_empty())
        && let Some(col) = find_column(allowed, raw_by)
    {
        let dir = legacy_sort_order
            .and_then(SortDirection::parse)
            .unwrap_or(col.default_dir);
        seen.insert(col.key);
        selected.push((col, dir));
    }

    if selected.is_empty() {
        for &(default_key, default_dir) in defaults {
            if selected.len() >= cap {
                break;
            }
            if let Some(col) = find_column(allowed, default_key)
                && seen.insert(col.key)
            {
                selected.push((col, default_dir));
            }
        }
    }

    if selected.is_empty()
        && let Some(first) = allowed.first()
    {
        selected.push((first, first.default_dir));
    }

    let mut sql_parts: Vec<String> = selected
        .iter()
        .map(|(col, dir)| col.render_sql(*dir))
        .collect();

    let tie_trimmed = tie_breaker.trim();
    if !tie_trimmed.is_empty() {
        let tie_col = tie_trimmed.split_whitespace().next().unwrap_or("");
        let already_sorted_by_tie = selected
            .iter()
            .any(|(col, _)| matches!(col.expr, SortExpr::Column(c) if c == tie_col));
        if !already_sorted_by_tie {
            sql_parts.push(tie_trimmed.to_string());
        }
    }

    let clauses: Vec<ResolvedSortClause> = selected
        .iter()
        .map(|(col, dir)| ResolvedSortClause {
            key: col.key,
            dir: *dir,
            requires_full_query: col.requires_full_query,
        })
        .collect();
    let requires_full_query = clauses.iter().any(|c| c.requires_full_query);

    ResolvedSort {
        order_by: sql_parts.join(", "),
        clauses,
        requires_full_query,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_COLUMNS: &[SortColumn] = &[
        SortColumn::new(
            "check_in_date",
            SortExpr::Column("b.check_in_date"),
            SortDirection::Desc,
        ),
        SortColumn::new(
            "room_number",
            SortExpr::NaturalRoom("r.room_number"),
            SortDirection::Asc,
        )
        .with_nulls_last(),
        SortColumn::new(
            "guest_name",
            SortExpr::Column("g.nick_name"),
            SortDirection::Asc,
        ),
        SortColumn::new(
            "invoice_number",
            SortExpr::Column("invoice_number"),
            SortDirection::Asc,
        )
        .with_aliases(&["inv_no"])
        .with_nulls_last()
        .with_full_query(),
        SortColumn::new("status", SortExpr::Column("b.status"), SortDirection::Asc),
        SortColumn::new(
            "created_at",
            SortExpr::Column("b.created_at"),
            SortDirection::Desc,
        ),
        SortColumn::new("id", SortExpr::Column("b.id"), SortDirection::Desc),
    ];

    #[test]
    fn parses_multi_sort_with_default_directions_and_tie_breaker() {
        let resolved = resolve_sort(
            Some("check_in_date:desc, room_number, guest_name:ASC"),
            None,
            None,
            TEST_COLUMNS,
            &[("created_at", SortDirection::Desc)],
            "b.id DESC",
            DEFAULT_MAX_SORT_KEYS,
        );

        assert_eq!(resolved.clauses.len(), 3);
        assert_eq!(resolved.clauses[0].key, "check_in_date");
        assert_eq!(resolved.clauses[0].dir, SortDirection::Desc);
        assert_eq!(resolved.clauses[1].key, "room_number");
        assert_eq!(resolved.clauses[1].dir, SortDirection::Asc);
        assert_eq!(resolved.clauses[2].key, "guest_name");
        assert_eq!(resolved.clauses[2].dir, SortDirection::Asc);
        assert!(!resolved.requires_full_query);
        assert!(resolved.order_by.starts_with(
            "b.check_in_date DESC, substring(r.room_number FROM '^[^0-9]*') ASC NULLS LAST"
        ));
        assert!(resolved.order_by.ends_with("g.nick_name ASC, b.id DESC"));
    }

    #[test]
    fn sort_overrides_legacy_params_and_falls_back_when_all_unknown() {
        let overridden = resolve_sort(
            Some("guest_name:desc"),
            Some("created_at"),
            Some("asc"),
            TEST_COLUMNS,
            &[("created_at", SortDirection::Desc)],
            "b.id DESC",
            DEFAULT_MAX_SORT_KEYS,
        );
        assert_eq!(overridden.order_by, "g.nick_name DESC, b.id DESC");

        let fallback = resolve_sort(
            Some("created_at; DROP TABLE bookings:asc, unknown:desc"),
            Some("guest_name"),
            Some("asc"),
            TEST_COLUMNS,
            &[("created_at", SortDirection::Desc)],
            "b.id DESC",
            DEFAULT_MAX_SORT_KEYS,
        );
        assert_eq!(fallback.order_by, "b.created_at DESC, b.id DESC");
    }

    #[test]
    fn legacy_params_work_when_sort_absent_or_blank() {
        let legacy = resolve_sort(
            Some("   "),
            Some("inv_no"),
            Some("desc"),
            TEST_COLUMNS,
            &[("created_at", SortDirection::Desc)],
            "b.id DESC",
            DEFAULT_MAX_SORT_KEYS,
        );
        assert_eq!(legacy.order_by, "invoice_number DESC NULLS LAST, b.id DESC");
        assert!(legacy.requires_full_query);
    }

    #[test]
    fn deduplicates_and_caps_at_max_keys() {
        let resolved = resolve_sort(
            Some(
                "status:asc, status:desc, guest_name:asc, check_in_date:desc, created_at:asc, room_number:asc, inv_no:asc",
            ),
            None,
            None,
            TEST_COLUMNS,
            &[("created_at", SortDirection::Desc)],
            "b.id DESC",
            5,
        );
        let keys: Vec<&str> = resolved.clauses.iter().map(|c| c.key).collect();
        assert_eq!(
            keys,
            vec![
                "status",
                "guest_name",
                "check_in_date",
                "created_at",
                "room_number"
            ]
        );
        assert!(!resolved.requires_full_query);
    }

    #[test]
    fn skips_duplicate_tie_breaker_when_id_already_selected() {
        let resolved = resolve_sort(
            Some("id:asc"),
            None,
            None,
            TEST_COLUMNS,
            &[("created_at", SortDirection::Desc)],
            "b.id DESC",
            DEFAULT_MAX_SORT_KEYS,
        );
        assert_eq!(resolved.order_by, "b.id ASC");
    }
}
