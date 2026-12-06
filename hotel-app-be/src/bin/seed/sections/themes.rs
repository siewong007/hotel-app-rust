//! Seasonal theme schedules: completed historical window, active upcoming
//! overlapping priority windows, and a disabled draft window. `today` stays
//! intentionally unscheduled so the default UI remains in the `normal` theme.

use crate::engine::Tx;

pub async fn seed(tx: &mut Tx<'_>) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(SQL).execute(&mut **tx).await?;
    Ok(())
}

const SQL: &str = r#"
INSERT INTO public.seasonal_theme_schedules (
    id, season, label, starts_at, ends_at, priority,
    auto_revert_to, enabled, created_by, created_at, updated_at
)
OVERRIDING SYSTEM VALUE VALUES
    (810101, 'merdeka', 'Merdeka Month — Completed',
     (SELECT today - 120 FROM staging_ref)::timestamptz,
     (SELECT today - 105 FROM staging_ref)::timestamptz,
     10, 'normal', TRUE, 800001,
     (SELECT today - 130 FROM staging_ref)::timestamptz,
     (SELECT today - 105 FROM staging_ref)::timestamptz),
    (810102, 'christmas', 'Christmas Holiday Season',
     (SELECT today + 30 FROM staging_ref)::timestamptz,
     (SELECT today + 45 FROM staging_ref)::timestamptz,
     10, 'normal', TRUE, 800001,
     (SELECT today - 5 FROM staging_ref)::timestamptz,
     (SELECT today - 5 FROM staging_ref)::timestamptz),
    (810103, 'new_year', 'New Year Eve Countdown Override',
     (SELECT today + 44 FROM staging_ref)::timestamptz,
     (SELECT today + 48 FROM staging_ref)::timestamptz,
     20, 'normal', TRUE, 800002,
     (SELECT today - 3 FROM staging_ref)::timestamptz,
     (SELECT today - 3 FROM staging_ref)::timestamptz),
    (810104, 'chinese_new_year', 'Chinese New Year Draft Window',
     (SELECT today + 60 FROM staging_ref)::timestamptz,
     (SELECT today + 75 FROM staging_ref)::timestamptz,
     10, 'normal', FALSE, 800002,
     (SELECT today - 1 FROM staging_ref)::timestamptz,
     (SELECT today - 1 FROM staging_ref)::timestamptz);
"#;
