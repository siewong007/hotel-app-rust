//! Staff notifications + read markers. Ported from staging.sql §80.
//! subjects/bodies reference booking numbers and ticket numbers as text only —
//! no FKs beyond users.

use crate::engine::Tx;

pub async fn seed(tx: &mut Tx<'_>) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(SQL).execute(&mut **tx).await?;
    Ok(())
}

const SQL: &str = r#"
INSERT INTO public.staff_notifications (id, audience_permission, kind, subject, title, body, created_at)
OVERRIDING SYSTEM VALUE VALUES
    (808801, 'bookings:read', 'booking', 'B-STG-1012', 'Unpaid online hold aging', 'Booking B-STG-1012 has an unpaid hold approaching the 24h release window.', (SELECT today-4 FROM staging_ref)::timestamptz),
    (808802, 'housekeeping:read', 'housekeeping', NULL, 'Overdue housekeeping task', 'Deep clean of room 405 was due yesterday.', (SELECT today-1 FROM staging_ref)::timestamptz),
    (808803, 'maintenance:read', 'maintenance', 'MT-STG-0002', 'Critical ticket open: Vanity water leak', 'Room 805 is out of order pending leak repair.', (SELECT today-2 FROM staging_ref)::timestamptz),
    (808804, 'payments:read', 'payment', 'B-STG-1012', 'Payment failed — card declined', 'Guest was sent a retry link for booking B-STG-1012.', (SELECT today-4 FROM staging_ref)::timestamptz),
    (808805, 'bookings:read', 'booking', 'B-STG-1014', 'No-show recorded', 'Booking B-STG-1014 marked no-show; deposit forfeited.', (SELECT today-1 FROM staging_ref)::timestamptz + interval '6 hours'),
    -- Notifications v2 actionable kinds matching `modules/system/notifications.rs::derive_meta`.
    (808806, 'payments:approve', 'bank_transfer_pending', 'PAY-804161', 'Bank transfer claim awaiting verification', 'Guest submitted bank transfer TT-STG-GUEST-01 for B-STG-1011.', (SELECT today FROM staging_ref)::timestamptz + interval '7 hours'),
    (808807, 'payments:approve', 'payment_receipt_uploaded', 'PAY-804162', 'Bank transfer receipt uploaded', 'Receipt slip uploaded for B-STG-1031 (RM194.40) — ready to approve.', (SELECT today FROM staging_ref)::timestamptz + interval '9 hours'),
    (808808, 'bookings:read', 'guest_support_conversation', 'SUP-STG-0001', 'Cancellation request', 'Emily Wilson requested night cancellation on B-STG-1002.', (SELECT today FROM staging_ref)::timestamptz + interval '9 hours'),
    (808809, 'bookings:read', 'guest_support_message', 'SUP-STG-0005:808969', 'New guest message on SUP-STG-0005', 'Aisha Rahman reported thermostat issue in Suite 803.', (SELECT today FROM staging_ref)::timestamptz - interval '3 hours'),
    (808810, 'bookings:read', 'support_sla_breached', 'SUP-STG-0005:breached', 'Support SLA breached: SUP-STG-0005', 'First response SLA exceeded on urgent ticket SUP-STG-0005.', (SELECT today FROM staging_ref)::timestamptz - interval '1 hour'),
    (808811, 'bookings:read', 'support_sla_at_risk', 'SUP-STG-0006:at_risk', 'Support SLA at risk: SUP-STG-0006', 'High-priority loyalty ticket SUP-STG-0006 approaches response deadline.', (SELECT today FROM staging_ref)::timestamptz + interval '11 hours 35 minutes'),
    (808812, 'maintenance:read', 'maintenance_critical', 'MT-STG-0002', 'Critical maintenance ticket MT-STG-0002', 'Vanity water leak keeps Room 805 out of order.', (SELECT today-2 FROM staging_ref)::timestamptz + interval '14 hours'),
    (808813, 'maintenance:read', 'maintenance_high', 'MT-STG-0003', 'High-priority maintenance ticket MT-STG-0003', 'AC compressor noise inspection requested in Room 706.', (SELECT today-1 FROM staging_ref)::timestamptz + interval '15 hours'),
    (808814, 'bookings:read', 'online_booking_created', 'B-STG-0201', 'New online booking B-STG-0201', 'Website reservation B-STG-0201 created for Direct Website.', (SELECT today-2 FROM staging_ref)::timestamptz + interval '10 hours'),
    (808815, 'settings:manage', 'job_failure', 'email_delivery_worker', 'Background job failed: email_delivery_worker', 'SMTP relay 421 temporary throttle during batch flush.', (SELECT today FROM staging_ref)::timestamptz - interval '1 hour'),
    (808816, 'payments:read', 'paypal_webhook_conflict', '802112', 'PayPal webhook conflict requires review', 'Webhook capture conflict detected for B-STG-1012 (PAYID-STGORDER0000001).', (SELECT today-1 FROM staging_ref)::timestamptz + interval '11 hours');

INSERT INTO public.staff_notification_reads (notification_id, user_id, read_at) VALUES
    (808801, 800002, (SELECT today-4 FROM staging_ref)::timestamptz + interval '30 minutes'),
    (808801, 800003, (SELECT today-4 FROM staging_ref)::timestamptz + interval '45 minutes'),
    (808802, 800004, (SELECT today-1 FROM staging_ref)::timestamptz + interval '2 hours'),
    (808804, 800006, (SELECT today-4 FROM staging_ref)::timestamptz + interval '1 hour'),
    (808806, 800006, (SELECT today FROM staging_ref)::timestamptz + interval '8 hours'),
    (808814, 800003, (SELECT today-2 FROM staging_ref)::timestamptz + interval '11 hours');
"#;
