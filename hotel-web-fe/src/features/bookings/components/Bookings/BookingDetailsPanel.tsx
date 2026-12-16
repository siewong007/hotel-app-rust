import React from 'react';
import {
  Box,
  Button,
  Card,
  Chip,
  Divider,
  IconButton,
  Stack,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  ExitToApp as CheckOutIcon,
  ArrowForward as ArrowForwardIcon,
  Payment as PaymentIcon,
  Receipt as ReceiptIcon,
  Block as VoidIcon,
  Login as LoginIcon,
  MoreTime as EarlyCheckInIcon,
  Restore as RestoreIcon,
  History as HistoryIcon,
  Edit as EditIcon,
  Close as CloseIcon,
  MeetingRoom as RoomIcon,
  MoreVert as MoreVertIcon,
  OpenInNewOutlined as OpenFullIcon,
} from '@mui/icons-material';
import { BookingChannelChip, BillingChip, NightAuditChip } from './BookingMetaChips';
import { SmokingPreferenceChip } from '../SmokingPreferenceChip';
import { BookingGroupSection } from './BookingGroupSection';
import BookingFolioServicesSection from './BookingFolioServicesSection';
import type { BookingWithDetails } from '../../../../types';
import { useCurrency } from '../../../../hooks/useCurrency';
import { useIsPhone } from '../../../../hooks/useIsPhone';
import ActionsMenu from '../../../../components/common/ActionsMenu';
import { StickyActionBar } from '../../../../components/common/StickyActionBar';
import type { ActionMenuItem } from '../../../../components/common/ActionsMenu';
import { statusLabel, useTranslation } from '../../../../i18n';
import { formatStatusLabel } from '../../../../utils/formatters';
import { isPositiveMoney, toMoneyNumber } from '../../../../utils/money';
import { isInHouseBookingStatus } from '../../../../constants/booking.constants';
import { getHotelSettings } from '../../../../utils/hotelSettings';
import { getBookedViaText, getBookingChannelInfo } from '../../utils/bookingChannel';
import {
  canCheckIn,
  canCheckOut,
  canReactivate,
  canRelease,
  canVoid,
  formatShortDate,
  getBillingChipLabel,
  getBookingBalance,
  getBookingTotal,
  getGuestInitials,
  getNights,
  isEarlyCheckIn,
  isNightAuditInvolved,
  statusDotColor,
} from '../../utils/bookingPageUtils';

interface BookingDetailsPanelProps {
  booking: BookingWithDetails;
  isAdmin: boolean;
  canPayGroup?: boolean;
  onClose: () => void;
  onCheckIn: (booking: BookingWithDetails) => void;
  onCheckOut: (booking: BookingWithDetails) => void;
  onPayment: (booking: BookingWithDetails) => void;
  onWorkflow: (booking: BookingWithDetails) => void;
  onEdit: (booking: BookingWithDetails) => void;
  onInvoice: (booking: BookingWithDetails) => void;
  onRelease: (booking: BookingWithDetails) => void;
  onVoid: (booking: BookingWithDetails) => void;
  onReactivate: (booking: BookingWithDetails) => void;
  /** Refresh hook after a staff group action (cancel / check in / check out all). */
  onGroupChanged?: () => void | Promise<void>;
  /** Drawer mode only — jumps to /bookings/$bookingId. Absent on the detail page. */
  onOpenFullDetails?: (booking: BookingWithDetails) => void;
  /** Drawer mode only — inline quick-edit section rendered between Charges and Actions. */
  quickEdit?: React.ReactNode;
  /**
   * Drawer mode. The panel fills its parent and scrolls the body (header stays
   * put). The detail page leaves this off so the document scrolls instead.
   */
  scrollWithinParent?: boolean;
}

const BookingDetailsPanel: React.FC<BookingDetailsPanelProps> = ({
  booking,
  isAdmin,
  canPayGroup,
  onClose,
  onCheckIn,
  onCheckOut,
  onPayment,
  onWorkflow,
  onEdit,
  onInvoice,
  onRelease,
  onVoid,
  onReactivate,
  onGroupChanged,
  onOpenFullDetails,
  quickEdit,
  scrollWithinParent = false,
}) => {
  const { format: formatCurrency } = useCurrency();
  const isPhone = useIsPhone();
  const { t } = useTranslation('bookings');

  // Action availability gates — evaluated once so the desktop button row and
  // the phone grouping stay in lockstep.
  const showCheckIn = canCheckIn(booking);
  const earlyCheckIn = isEarlyCheckIn(booking, getHotelSettings().check_in_time);
  const showCheckOut = canCheckOut(booking);
  // Standalone payment entry is only for pre-arrival bookings
  // (confirmed/pending) that have no invoice yet. Once checked in, out, or
  // completed, payments are recorded inside the invoice (checkout preview /
  // receipt). Locked once fully settled.
  const [groupFor, setGroupFor] = React.useState<{ id: number | string; inGroup: boolean } | null>(null);
  const inGroup = groupFor != null && String(groupFor.id) === String(booking.id) && groupFor.inGroup;
  const showPayment = !inGroup
    && !booking.is_complimentary
    && isPositiveMoney(getBookingBalance(booking))
    && !isInHouseBookingStatus(booking.status)
    && !['checked_out', 'completed'].includes(booking.status);
  const showInvoice = ['checked_out', 'completed'].includes(booking.status);
  const showRelease = canRelease(booking);
  const showVoid = canVoid(booking);
  const showReactivate = canReactivate(booking) && !inGroup;

  // Money already on the row and previously discarded. `balance_due` excludes
  // deposit payment types by design, so the deposit is shown as its own held
  // line rather than folded into what the guest owes.
  const totalPaid = toMoneyNumber(booking.total_paid);
  const totalRefunded = toMoneyNumber(booking.total_refunded);
  const depositHeld = toMoneyNumber(booking.deposit_amount);

  // Occupancy. Reads 1 adult when the columns are absent, matching the board.
  const adults = Number(booking.adults ?? 1);
  const children = Number(booking.children ?? 0);
  const occupancyLabel = children > 0
    ? t('details.occupancyWithChildren', { adults, children })
    : t('details.occupancy', { adults });

  // Secondary metadata chips under the folio line — the channel / billing /
  // night-audit markers the phone list rows dropped stay reachable here, on
  // the detail page, at every viewport width.
  const channelInfo = getBookingChannelInfo(booking);
  const billingChipLabel = getBillingChipLabel(booking, t);
  const nightAuditInvolved = isNightAuditInvolved(booking);

  const foldEditIntoMenu = isPhone && showPayment && isAdmin;
  const stickyPrimaryAction: React.ReactNode =
    isPhone && !scrollWithinParent
      ? showCheckIn
        ? (
          <Button
            variant="contained"
            color="success"
            startIcon={earlyCheckIn ? <EarlyCheckInIcon /> : <LoginIcon />}
            onClick={() => onCheckIn(booking)}
          >
            {earlyCheckIn ? t('details.earlyCheckIn') : t('details.checkInAction')}
          </Button>
        )
        : showCheckOut
          ? (
            <Button
              variant="contained"
              color="warning"
              startIcon={<CheckOutIcon />}
              onClick={() => onCheckOut(booking)}
            >
              {t('details.checkOutAction')}
            </Button>
          )
          : null
      : null;

  // Phone overflow menu: everything past the lifecycle CTA + Payment/Edit.
  const menuActions: ActionMenuItem[] = [
    {
      id: 'edit',
      label: t('details.edit'),
      icon: <EditIcon fontSize="small" />,
      onClick: () => onEdit(booking),
      hidden: !foldEditIntoMenu,
    },
    {
      id: 'workflow',
      label: t('details.workflow'),
      icon: <HistoryIcon fontSize="small" />,
      onClick: () => onWorkflow(booking),
    },
    {
      id: 'invoice',
      label: t('details.invoice'),
      icon: <ReceiptIcon fontSize="small" />,
      onClick: () => onInvoice(booking),
      hidden: !showInvoice,
    },
    {
      id: 'release',
      label: t('details.releaseRoom'),
      icon: <VoidIcon fontSize="small" />,
      onClick: () => onRelease(booking),
      hidden: !showRelease,
    },
    {
      id: 'reactivate',
      label: t('details.reactivate'),
      icon: <RestoreIcon fontSize="small" />,
      onClick: () => onReactivate(booking),
      hidden: !showReactivate,
    },
    {
      id: 'void',
      label: t('details.void'),
      icon: <VoidIcon fontSize="small" />,
      onClick: () => onVoid(booking),
      destructive: true,
      hidden: !showVoid,
    },
  ];

  const actionsContent = (
    <>
      <Typography variant="overline" sx={{ color: 'text.secondary', fontWeight: 900 }}>{t('details.actions')}</Typography>
      {isPhone ? (
        // Phone: the first available lifecycle action gets the full-width
        // contained CTA, Payment + Edit stay outlined, and the rest
        // (Workflow, Invoice, Release, Void, Reactivate — same gates as
        // desktop) collapse into an ActionsMenu bottom sheet.
        <Stack spacing={1} sx={{ mt: 1 }}>
          {!stickyPrimaryAction && (showCheckIn ? (
            earlyCheckIn ? (
              <Tooltip title={t('details.earlyCheckInTooltip', { time: getHotelSettings().check_in_time || '15:00' })} arrow>
                <Button fullWidth variant="contained" color="success" startIcon={<EarlyCheckInIcon />} onClick={() => onCheckIn(booking)}>{t('details.earlyCheckIn')}</Button>
              </Tooltip>
            ) : (
              <Button fullWidth variant="contained" color="success" startIcon={<LoginIcon />} onClick={() => onCheckIn(booking)}>{t('details.checkInAction')}</Button>
            )
          ) : showCheckOut ? (
            <Button fullWidth variant="contained" color="warning" startIcon={<CheckOutIcon />} onClick={() => onCheckOut(booking)}>{t('details.checkOutAction')}</Button>
          ) : null)}
          <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
            {showPayment && (
              <Button variant="outlined" color="success" startIcon={<PaymentIcon />} sx={{ flex: 1 }} onClick={() => onPayment(booking)}>{t('details.payment')}</Button>
            )}
            {isAdmin && !foldEditIntoMenu && (
              <Button variant="outlined" startIcon={<EditIcon />} sx={{ flex: 1 }} onClick={() => onEdit(booking)}>{t('details.edit')}</Button>
            )}
            <ActionsMenu
              trigger={
                <Button variant="outlined" startIcon={<MoreVertIcon />} sx={{ flex: showPayment || (isAdmin && !foldEditIntoMenu) ? undefined : 1 }}>
                  {t('details.more')}
                </Button>
              }
              actions={menuActions}
            />
          </Stack>
        </Stack>
      ) : (
        <Stack
          direction="row"
          spacing={1}
          useFlexGap
          sx={{
            flexWrap: "wrap",
            mt: 1
          }}>
          {showCheckIn && (
            earlyCheckIn ? (
              <Tooltip title={t('details.earlyCheckInTooltip', { time: getHotelSettings().check_in_time || '15:00' })} arrow>
                <Button variant="contained" color="success" startIcon={<EarlyCheckInIcon />} onClick={() => onCheckIn(booking)}>{t('details.earlyCheckIn')}</Button>
              </Tooltip>
            ) : (
              <Button variant="contained" color="success" startIcon={<LoginIcon />} onClick={() => onCheckIn(booking)}>{t('details.checkInAction')}</Button>
            )
          )}
          {showCheckOut && (
            <Button variant="contained" color="warning" startIcon={<CheckOutIcon />} onClick={() => onCheckOut(booking)}>{t('details.checkOutAction')}</Button>
          )}
          {/* Standalone payment entry is only for pre-arrival bookings
              (confirmed/pending) that have no invoice yet. Once checked in,
              out, or completed, payments are recorded inside the invoice
              (checkout preview / receipt). Locked once fully settled. */}
          {showPayment && (
            <Button variant="outlined" color="success" startIcon={<PaymentIcon />} onClick={() => onPayment(booking)}>{t('details.payment')}</Button>
          )}
          <Button variant="outlined" startIcon={<HistoryIcon />} onClick={() => onWorkflow(booking)}>{t('details.workflow')}</Button>
          {isAdmin && <Button variant="outlined" startIcon={<EditIcon />} onClick={() => onEdit(booking)}>{t('details.edit')}</Button>}
          {showInvoice && (
            <Button variant="outlined" startIcon={<ReceiptIcon />} onClick={() => onInvoice(booking)}>{t('details.invoice')}</Button>
          )}
          {showRelease && (
            <Button variant="outlined" color="warning" startIcon={<VoidIcon />} onClick={() => onRelease(booking)}>{t('details.releaseRoom')}</Button>
          )}
          {showVoid && (
            <Button variant="outlined" color="error" startIcon={<VoidIcon />} onClick={() => onVoid(booking)}>{t('details.void')}</Button>
          )}
          {showReactivate && (
            <Button variant="outlined" color="success" startIcon={<RestoreIcon />} onClick={() => onReactivate(booking)}>{t('details.reactivate')}</Button>
          )}
        </Stack>
      )}
    </>
  );

  return (
    <Card
      elevation={0}
      sx={scrollWithinParent
        ? {
            // Parent drawer paper is a fixed-height flex column. minHeight 0
            // lets this card shrink below its content so the body can scroll
            // instead of being clipped by overflow:hidden.
            height: '100%',
            minHeight: 0,
            maxWidth: '100%',
            flex: '1 1 auto',
            display: 'flex',
            flexDirection: 'column',
            overflow: 'hidden',
          }
        : { height: '100%', minHeight: 520, overflow: 'hidden' }}
    >
      <>
        <Box sx={{ p: 2.5, borderBottom: '1px solid', borderColor: 'divider', flexShrink: 0 }}>
          <Stack
            direction="row"
            spacing={1}
            sx={{
              justifyContent: "space-between",
              alignItems: "flex-start"
            }}>
            <Chip
              size="small"
              label={statusLabel(t, 'booking', booking.status)}
              sx={{ bgcolor: `color-mix(in srgb, ${statusDotColor(booking.status)} 12%, transparent)`, color: statusDotColor(booking.status), fontWeight: 900 }}
            />
            <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
              {onOpenFullDetails && (
                <Tooltip title={t('details.openFullPage')} arrow>
                  <IconButton size="small" aria-label={t('details.openFullPage')} onClick={() => onOpenFullDetails(booking)}>
                    <OpenFullIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              )}
              <Tooltip title={t('details.closeAria')} arrow>
                <IconButton size="small" aria-label={t('details.closeAria')} onClick={onClose}>
                  <CloseIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            </Stack>
          </Stack>
          <Stack
            direction="row"
            spacing={2}
            sx={{
              alignItems: "center",
              mt: 3
            }}>
            <Box sx={{ width: 58, height: 58, borderRadius: '50%', bgcolor: 'var(--hotel-primary-subtle)', color: 'var(--hotel-primary-text)', display: 'flex', alignItems: 'center', justifyContent: 'center', fontWeight: 900, fontSize: '1.1rem' }}>
              {getGuestInitials(booking.guest_name)}
            </Box>
            <Box sx={{ minWidth: 0 }}>
              <Typography variant="h6" component="h2" sx={{ fontWeight: 900, lineHeight: 1.1 }}>{booking.guest_name}</Typography>
              <Typography
                variant="body2"
                sx={{
                  color: "text.secondary",
                  fontFamily: 'monospace'
                }}>
                {booking.invoice_number || booking.folio_number || booking.booking_number || `#${booking.id}`}
              </Typography>
              {(booking.guest_email || booking.company_name) && (
                <Typography
                  variant="body2"
                  sx={{ color: 'text.secondary', overflowWrap: 'anywhere' }}
                >
                  {[booking.guest_email, booking.company_name].filter(Boolean).join(' · ')}
                </Typography>
              )}
              {(channelInfo || billingChipLabel || nightAuditInvolved || booking.smoking_preference) && (
                <Stack
                  direction="row"
                  spacing={0.75}
                  useFlexGap
                  sx={{
                    flexWrap: "wrap",
                    mt: 0.75
                  }}>
                  {channelInfo && <BookingChannelChip channel={channelInfo} />}
                  {billingChipLabel && <BillingChip label={billingChipLabel} />}
                  {nightAuditInvolved && <NightAuditChip />}
                  <SmokingPreferenceChip
                    preference={booking.smoking_preference}
                    roomIsSmoking={booking.room_is_smoking}
                    sx={{ alignSelf: 'center' }}
                  />
                </Stack>
              )}
            </Box>
          </Stack>
        </Box>

        <Box
          data-testid="booking-details-scroll"
          sx={scrollWithinParent
            ? {
                flex: 1,
                minHeight: 0,
                minWidth: 0,
                maxWidth: '100%',
                overflowY: 'auto',
                overflowX: 'hidden',
                WebkitOverflowScrolling: 'touch',
              }
            : undefined}
        >
          <Box sx={{ p: 2.5, borderBottom: '1px solid', borderColor: 'divider' }}>
            <Typography variant="overline" sx={{ color: 'text.secondary', fontWeight: 900 }}>{t('details.stay')}</Typography>
            <Box sx={{ display: 'grid', gridTemplateColumns: '1fr auto 1fr', gap: 2, alignItems: 'center', mt: 1 }}>
              <Box>
                <Typography variant="caption" sx={{
                  color: "text.secondary"
                }}>{t('details.checkIn')}</Typography>
                <Typography variant="subtitle1" component="div" sx={{ fontWeight: 900 }}>{formatShortDate(booking.check_in_date)}</Typography>
              </Box>
              <Box sx={{ textAlign: 'center', color: 'text.secondary' }}>
                <Typography variant="body2" sx={{ fontWeight: 900 }}>{t('details.nightsAbbrev', { count: getNights(booking) })}</Typography>
                <ArrowForwardIcon fontSize="small" />
              </Box>
              <Box sx={{ textAlign: 'right' }}>
                <Typography variant="caption" sx={{
                  color: "text.secondary"
                }}>{t('details.checkOut')}</Typography>
                <Typography variant="subtitle1" component="div" sx={{ fontWeight: 900 }}>{formatShortDate(booking.check_out_date)}</Typography>
              </Box>
            </Box>
            <Box sx={{ mt: 2, p: 1.5, borderRadius: 2, bgcolor: 'action.hover', display: 'flex', alignItems: 'center', gap: 1.5 }}>
              <Box sx={{ width: 38, height: 38, borderRadius: 1.5, bgcolor: 'background.paper', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
                <RoomIcon fontSize="small" />
              </Box>
              <Box>
                <Typography variant="subtitle2" component="div" sx={{ fontWeight: 900 }}>{booking.room_type || t('details.roomFallback')}</Typography>
                <Typography variant="body2" sx={{
                  color: "text.secondary"
                }}>
                  {t('details.roomNumber', { number: booking.room_number || '-' })}
                  {occupancyLabel ? ` · ${occupancyLabel}` : ''}
                </Typography>
              </Box>
            </Box>
          </Box>

          <BookingGroupSection
            bookingId={booking.id}
            canManage={isAdmin}
            canPay={canPayGroup ?? isAdmin}
            onChanged={onGroupChanged}
            onGroup={(grouped) => setGroupFor({ id: booking.id, inGroup: grouped })}
          />

          <Box sx={{ p: 2.5, borderBottom: '1px solid', borderColor: 'divider' }}>
            <Typography variant="overline" sx={{ color: 'text.secondary', fontWeight: 900 }}>{t('details.charges')}</Typography>
            <Stack spacing={1.2} sx={{ mt: 1 }}>
              <Stack direction="row" sx={{
                justifyContent: "space-between"
              }}>
                <Typography sx={{
                  color: "text.secondary"
                }}>{t('details.roomNights', { nights: getNights(booking), rate: formatCurrency(toMoneyNumber(booking.price_per_night)) })}</Typography>
                <Typography sx={{ fontWeight: 800 }}>{formatCurrency(getBookingTotal(booking))}</Typography>
              </Stack>
              <Stack direction="row" sx={{
                justifyContent: "space-between"
              }}>
                <Typography sx={{
                  color: "text.secondary"
                }}>{t('details.taxAndFees')}</Typography>
                <Typography sx={{
                  color: "text.secondary"
                }}>{t('details.included')}</Typography>
              </Stack>
              <Divider />
              <Stack direction="row" sx={{
                justifyContent: "space-between"
              }}>
                <Typography variant="subtitle1" component="div">{t('details.total')}</Typography>
                <Typography variant="subtitle1" component="div" sx={{ fontWeight: 900 }}>{formatCurrency(getBookingTotal(booking))}</Typography>
              </Stack>
              {isPositiveMoney(totalPaid) && (
                <Stack direction="row" sx={{ justifyContent: "space-between" }}>
                  <Typography sx={{ color: "text.secondary" }}>{t('details.paid')}</Typography>
                  <Typography sx={{ fontWeight: 800, color: 'var(--hotel-success)' }}>
                    {formatCurrency(totalPaid)}
                  </Typography>
                </Stack>
              )}
              {isPositiveMoney(totalRefunded) && (
                <Stack direction="row" sx={{ justifyContent: "space-between" }}>
                  <Typography sx={{ color: "text.secondary" }}>{t('details.refunded')}</Typography>
                  <Typography sx={{ fontWeight: 800 }}>{formatCurrency(totalRefunded)}</Typography>
                </Stack>
              )}
              {isPositiveMoney(depositHeld) && (
                <Stack direction="row" sx={{ justifyContent: "space-between", alignItems: 'baseline' }}>
                  {/* Held, not applied. `balance_due` deliberately excludes
                      deposit payment types, so folding this into the balance
                      would change what the guest appears to owe -- shown as its
                      own line instead. The figure is the booking's deposit
                      mirror, which covers historical stays that predate the
                      deposit `payments` row. */}
                  <Typography sx={{ color: "text.secondary" }}>{t('details.depositHeld')}</Typography>
                  <Typography sx={{ fontWeight: 800 }}>{formatCurrency(depositHeld)}</Typography>
                </Stack>
              )}
              <Box sx={{ p: 1.5, borderRadius: 1.5, bgcolor: isPositiveMoney(getBookingBalance(booking)) ? 'var(--hotel-danger-bg)' : 'var(--hotel-selected)', color: isPositiveMoney(getBookingBalance(booking)) ? 'var(--hotel-danger)' : 'var(--hotel-success)', fontWeight: 900 }}>
                {isPositiveMoney(getBookingBalance(booking))
                  ? t('details.due', { amount: formatCurrency(getBookingBalance(booking)) })
                  : booking.payment_method
                    ? t('details.fullyPaidVia', { method: formatStatusLabel(booking.payment_method) })
                    : t('details.fullyPaid')}
              </Box>
            </Stack>
          </Box>

          <BookingFolioServicesSection
            bookingId={booking.id}
            defaultWindow={booking.company_id ? 'company' : 'guest'}
            canEdit={isAdmin && !['voided', 'comp_void', 'no_show'].includes(booking.status)}
            onChanged={onGroupChanged}
          />

          {(booking.special_requests?.trim() || booking.remarks?.trim() || booking.payment_note?.trim()) && (
            <Box sx={{ p: 2.5, borderBottom: '1px solid', borderColor: 'divider' }}>
              <Typography variant="overline" sx={{ color: 'text.secondary', fontWeight: 900 }}>
                {t('details.notes')}
              </Typography>
              <Stack spacing={1.5} sx={{ mt: 1 }}>
                {booking.special_requests?.trim() && (
                  <Box>
                    <Typography variant="caption" sx={{ color: 'text.secondary', fontWeight: 800 }}>
                      {t('details.specialRequests')}
                    </Typography>
                    <Typography variant="body2" sx={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>
                      {booking.special_requests}
                    </Typography>
                  </Box>
                )}
                {booking.remarks?.trim() && (
                  <Box>
                    <Typography variant="caption" sx={{ color: 'text.secondary', fontWeight: 800 }}>
                      {t('details.remarks')}
                    </Typography>
                    <Typography variant="body2" sx={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>
                      {booking.remarks}
                    </Typography>
                  </Box>
                )}
                {booking.payment_note?.trim() && (
                  <Box>
                    <Typography variant="caption" sx={{ color: 'text.secondary', fontWeight: 800 }}>
                      {t('details.paymentNote')}
                    </Typography>
                    <Typography variant="body2" sx={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>
                      {booking.payment_note}
                    </Typography>
                  </Box>
                )}
              </Stack>
            </Box>
          )}

          {quickEdit}

          <Box sx={{ p: 2.5 }}>
            <Box sx={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 2 }}>
              <Box>
                <Typography variant="caption" sx={{
                  color: "text.secondary"
                }}>{t('details.bookedVia')}</Typography>
                <Typography variant="body2" sx={{ fontWeight: 800, textTransform: 'capitalize' }}>{getBookedViaText(booking, t)}</Typography>
              </Box>
              <Box>
                <Typography variant="caption" sx={{
                  color: "text.secondary"
                }}>{t('details.paymentStatus')}</Typography>
                <Typography variant="body2" sx={{ fontWeight: 800 }}>{statusLabel(t, 'payment', booking.payment_status)}</Typography>
              </Box>
            </Box>
          </Box>

          {!scrollWithinParent && (
            <Box sx={{ p: 2.5, pt: 0 }}>
              {actionsContent}
            </Box>
          )}
        </Box>

        {scrollWithinParent && (
          <Box sx={{ px: 2, pt: 2, pb: { xs: 'calc(16px + var(--sab, 0px))', sm: 2 }, borderTop: '1px solid', borderColor: 'divider', bgcolor: 'background.paper', flexShrink: 0 }}>
            {actionsContent}
          </Box>
        )}
        {stickyPrimaryAction && (
          <StickyActionBar
            summary={
              <Box>
                <Typography variant="caption" color="text.secondary" sx={{ display: 'block' }}>
                  {statusLabel(t, 'booking', booking.status)}
                </Typography>
                <Typography variant="subtitle2" sx={{ fontWeight: 800 }}>
                  {formatCurrency(getBookingTotal(booking))}
                </Typography>
              </Box>
            }
            primary={stickyPrimaryAction}
          />
        )}
      </>
    </Card>
  );
};

export default BookingDetailsPanel;
