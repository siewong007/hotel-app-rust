-- Hotel-wide seasonal theme setting.
--
-- Public because unauthenticated surfaces (login, guest portal, 3D landing
-- page) read `/settings/public` at boot and on focus to apply the hotel's
-- active season (`normal`, `christmas`, `hari_raya`, `chinese_new_year`,
-- `deepavali`). Fresh installs get the row from seed.sql; this patch converges
-- installed V1 databases. `default_value` is written on insert so the
-- settings-reset endpoint can restore 'normal'; an existing row's recorded
-- default and live value are preserved. Idempotent.
INSERT INTO system_settings (key, value, value_type, category, description, is_public, default_value)
VALUES (
    'seasonal_theme',
    'normal',
    'string',
    'general',
    'Active hotel-wide seasonal theme across web interfaces. One of: normal, christmas, hari_raya, chinese_new_year, deepavali.',
    true,
    'normal'
)
ON CONFLICT (key) DO UPDATE SET
    value_type = EXCLUDED.value_type,
    category = EXCLUDED.category,
    description = EXCLUDED.description,
    is_public = EXCLUDED.is_public,
    default_value = COALESCE(system_settings.default_value, EXCLUDED.default_value),
    updated_at = CURRENT_TIMESTAMP
WHERE system_settings.value_type IS DISTINCT FROM EXCLUDED.value_type
   OR system_settings.category IS DISTINCT FROM EXCLUDED.category
   OR system_settings.description IS DISTINCT FROM EXCLUDED.description
   OR system_settings.is_public IS DISTINCT FROM EXCLUDED.is_public
   OR system_settings.default_value IS NULL;
