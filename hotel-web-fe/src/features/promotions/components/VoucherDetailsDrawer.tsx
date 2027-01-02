import BlockIcon from '@mui/icons-material/Block';
import CheckIcon from '@mui/icons-material/Check';
import CloseIcon from '@mui/icons-material/Close';
import ContentCopyIcon from '@mui/icons-material/ContentCopy';
import EventRepeatOutlinedIcon from '@mui/icons-material/EventRepeatOutlined';
import KeyOutlinedIcon from '@mui/icons-material/KeyOutlined';
import LockOutlinedIcon from '@mui/icons-material/LockOutlined';
import PrintOutlinedIcon from '@mui/icons-material/PrintOutlined';
import PublicOutlinedIcon from '@mui/icons-material/PublicOutlined';
import {
  Alert,
  Box,
  Button,
  Chip,
  Divider,
  Drawer,
  IconButton,
  LinearProgress,
  Paper,
  Skeleton,
  Stack,
  Tab,
  Tabs,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import { useState } from 'react';
import { useTranslation } from '../../../i18n';
import { getQueryErrorMessage } from '../../../api/queryConfig';
import WasmQrCode from '../../../components/common/WasmQrCode';
import { emitApiNotification } from '../../../utils/apiNotifications';
import { formatStatusLabel } from '../../../utils/formatters';
import { useAllRoomTypes } from '../../rooms/hooks';
import {
  useAdminPromotion,
  useAdminVoucher,
  useRevealVoucher,
  useUpdateVoucherExpiry,
  useVoucherRedemptions,
} from '../hooks/usePromotionAdmin';
import {
  formatCurrencyAmount,
  formatPromotionDate,
  formatPromotionDiscount,
  guestDisplayName,
  relativeExpiryLabel,
  voucherCodeLabel,
  voucherDisplayStatus,
  voucherKindLabel,
  voucherSourceLabel,
} from '../utils';
import { VoucherStatusChip } from './VoucherStatusChip';
import { useResetOnChange } from '../../../hooks/useResetOnChange';

interface VoucherDetailsDrawerProps {
  voucherId: number | null;
  open: boolean;
  canManage: boolean;
  isRevoking: boolean;
  onClose: () => void;
  onRevoke: (voucherId: number, displayCode: string, reason?: string) => void;
}

function InfoRow({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <Box
      sx={{
        display: 'grid',
        gridTemplateColumns: '110px 1fr',
        gap: 1,
        alignItems: 'baseline',
      }}
    >
      <Typography variant="caption" sx={{ color: 'text.secondary' }}>
        {label}
      </Typography>
      <Box sx={{ minWidth: 0 }}>{children}</Box>
    </Box>
  );
}

function LifecycleItem({
  label,
  value,
  hint,
  tone = 'text.primary',
}: {
  label: string;
  value?: string | null;
  hint?: string | null;
  tone?: string;
}) {
  return (
    <Stack direction="row" spacing={1.25} sx={{ alignItems: 'flex-start' }}>
      <Box
        sx={{
          width: 8,
          height: 8,
          borderRadius: '50%',
          bgcolor: value ? 'primary.main' : 'divider',
          mt: 0.7,
          flexShrink: 0,
        }}
      />
      <Box sx={{ minWidth: 0 }}>
        <Typography variant="body2" sx={{ fontWeight: 600, color: tone }}>
          {label}
        </Typography>
        <Typography variant="caption" sx={{ color: 'text.secondary' }}>
          {value ?? '—'}
        </Typography>
        {hint ? (
          <Typography
            variant="caption"
            sx={{ color: 'text.secondary', display: 'block' }}
          >
            {hint}
          </Typography>
        ) : null}
      </Box>
    </Stack>
  );
}

export function VoucherDetailsDrawer({
  voucherId,
  open,
  canManage,
  isRevoking,
  onClose,
  onRevoke,
}: VoucherDetailsDrawerProps) {
  const { t, tOr } = useTranslation('promotions');
  const [drawerTab, setDrawerTab] = useState<'details' | 'redemptions'>('details');
  const voucherQuery = useAdminVoucher(voucherId, open);
  const voucher = voucherQuery.data;
  const promotionQuery = useAdminPromotion(
    voucher?.promotion_id ?? null,
    open && voucher != null,
  );
  const promotion = promotionQuery.data;
  const roomTypesQuery = useAllRoomTypes(open);
  const redemptionsQuery = useVoucherRedemptions(
    voucherId,
    open && drawerTab === 'redemptions',
  );
  const revealMutation = useRevealVoucher();
  const extendExpiryMutation = useUpdateVoucherExpiry();

  const [copied, setCopied] = useState(false);
  const [revealedCode, setRevealedCode] = useState<string | null>(null);
  const [confirmingReveal, setConfirmingReveal] = useState(false);
  const [revealReason, setRevealReason] = useState('');
  const [editingExpiry, setEditingExpiry] = useState(false);
  const [nextExpiry, setNextExpiry] = useState('');
  const [expiryReason, setExpiryReason] = useState('');
  const [expiryError, setExpiryError] = useState<string | null>(null);
  const [confirmingRevoke, setConfirmingRevoke] = useState(false);
  const [reason, setReason] = useState('');

  useResetOnChange([open, voucherId], () => {
    if (open) {
      setDrawerTab('details');
      setCopied(false);
      setRevealedCode(null);
      setConfirmingReveal(false);
      setRevealReason('');
      setEditingExpiry(false);
      setNextExpiry('');
      setExpiryReason('');
      setExpiryError(null);
      setConfirmingRevoke(false);
      setReason('');
      revealMutation.reset();
      extendExpiryMutation.reset();
    }
  });

  const displayCode = voucher ? voucherCodeLabel(voucher) : '';
  const activeCode = revealedCode ?? voucher?.code?.trim() ?? null;
  const expired = voucher ? voucherDisplayStatus(voucher) === 'expired' : false;
  const canRevoke =
    canManage && voucher?.status === 'available' && !expired;
  const canExtendExpiry = canManage && voucher?.status !== 'revoked';

  const copyCode = async () => {
    if (!activeCode) return;
    try {
      await navigator.clipboard.writeText(activeCode);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard unavailable (non-secure context).
    }
  };

  const handleRevealConfirm = () => {
    if (!voucher) return;
    revealMutation.mutate(
      {
        voucherId: voucher.id,
        input: revealReason.trim() ? { reason: revealReason.trim() } : undefined,
      },
      {
        onSuccess: (revealed) => {
          const code = revealed.code?.trim() ?? null;
          setRevealedCode(code);
          setConfirmingReveal(false);
          setRevealReason('');
          emitApiNotification({
            message: t('vouchers.revealAuditedNotice'),
            severity: 'info',
          });
        },
      },
    );
  };

  const handleExtendExpiry = () => {
    if (!voucher) return;
    if (!nextExpiry) {
      setExpiryError(t('vouchers.expiryRequired'));
      return;
    }
    const parsed = new Date(nextExpiry);
    if (Number.isNaN(parsed.getTime()) || parsed.getTime() <= Date.now()) {
      setExpiryError(t('issue.errors.expiryFuture'));
      return;
    }
    setExpiryError(null);
    extendExpiryMutation.mutate(
      {
        voucherId: voucher.id,
        input: {
          expires_at: parsed.toISOString(),
          reason: expiryReason.trim() || undefined,
        },
      },
      {
        onSuccess: () => {
          setEditingExpiry(false);
          setNextExpiry('');
          setExpiryReason('');
          emitApiNotification({
            message: t('notify.voucherExpiryUpdated'),
            severity: 'success',
          });
        },
      },
    );
  };

  const roomTypeNames = (() => {
    if (!promotion?.room_type_ids?.length) return t('vouchers.rules.allRoomTypes');
    const byId = new Map(
      (roomTypesQuery.data ?? []).map((roomType) => [roomType.id, roomType.name]),
    );
    return promotion.room_type_ids
      .map((id) => byId.get(id) ?? t('vouchers.rules.roomTypeNumber', { id }))
      .join(', ');
  })();

  const claimProgress =
    promotion?.claim_limit != null && promotion.claim_limit > 0
      ? Math.min(100, (promotion.claimed_count / promotion.claim_limit) * 100)
      : null;

  return (
    <Drawer
      anchor="right"
      open={open}
      onClose={onClose}
      slotProps={{
        paper: {
          sx: { width: { xs: '100%', sm: 440 } },
        },
      }}
    >
      <Stack
        direction="row"
        spacing={1}
        sx={{
          alignItems: 'center',
          px: 2.5,
          py: 2,
          borderBottom: 1,
          borderColor: 'divider',
        }}
      >
        {voucher ? (
          <Chip
            size="small"
            variant="outlined"
            label={activeCode ?? displayCode}
            sx={{ fontFamily: 'monospace', letterSpacing: '0.04em' }}
          />
        ) : (
          <Skeleton variant="text" width={110} />
        )}
        {activeCode ? (
          <Tooltip title={copied ? t('vouchers.copied') : t('vouchers.copyCode')}>
            <span>
              <IconButton
                size="small"
                aria-label={copied ? t('vouchers.copied') : t('vouchers.copyVoucherCode')}
                onClick={copyCode}
                disabled={!voucher}
              >
                {copied ? (
                  <CheckIcon fontSize="small" color="success" />
                ) : (
                  <ContentCopyIcon sx={{ fontSize: 16 }} />
                )}
              </IconButton>
            </span>
          </Tooltip>
        ) : canManage && voucher ? (
          <Tooltip title={t('vouchers.revealCode')}>
            <IconButton
              size="small"
              aria-label={t('vouchers.revealCode')}
              onClick={() => setConfirmingReveal(true)}
            >
              <KeyOutlinedIcon sx={{ fontSize: 16 }} />
            </IconButton>
          </Tooltip>
        ) : null}
        {voucher ? <VoucherStatusChip voucher={voucher} /> : null}
        <Box sx={{ flex: 1 }} />
        <IconButton
          size="small"
          aria-label={t('vouchers.closeDetails')}
          onClick={onClose}
        >
          <CloseIcon fontSize="small" />
        </IconButton>
      </Stack>

      <Box sx={{ px: 2.5, pt: 2.5, pb: 'calc(16px + var(--sab, 0px))', overflowY: 'auto' }}>
        {voucherQuery.isLoading ? (
          <Stack spacing={2}>
            <Skeleton variant="text" width="60%" sx={{ fontSize: '1.2rem' }} />
            <Skeleton variant="rectangular" height={110} sx={{ borderRadius: 2 }} />
            <Skeleton variant="rectangular" height={150} sx={{ borderRadius: 2 }} />
          </Stack>
        ) : voucherQuery.error ? (
          <Alert
            severity="error"
            action={
              <Button
                size="small"
                onClick={() => void voucherQuery.refetch()}
              >
                {t('common:actions.retry')}
              </Button>
            }
          >
            {getQueryErrorMessage(
              voucherQuery.error,
              t('vouchers.loadError'),
            )}
          </Alert>
        ) : voucher ? (
          <Stack spacing={2.5}>
            <Tabs
              value={drawerTab}
              onChange={(_, next) => setDrawerTab(next)}
              sx={{ borderBottom: 1, borderColor: 'divider' }}
            >
              <Tab value="details" label={t('vouchers.tabDetails')} />
              <Tab value="redemptions" label={t('vouchers.tabRedemptions')} />
            </Tabs>

            {drawerTab === 'redemptions' ? (
              <Stack spacing={1.5}>
                {redemptionsQuery.isLoading ? (
                  <Stack spacing={1}>
                    <Skeleton variant="rounded" height={72} />
                    <Skeleton variant="rounded" height={72} />
                  </Stack>
                ) : redemptionsQuery.error ? (
                  <Alert severity="error">
                    {getQueryErrorMessage(
                      redemptionsQuery.error,
                      t('vouchers.redemptionsLoadError'),
                    )}
                  </Alert>
                ) : (redemptionsQuery.data?.items.length ?? 0) === 0 ? (
                  <Typography variant="body2" sx={{ color: 'text.secondary', py: 2 }}>
                    {t('vouchers.noRedemptions')}
                  </Typography>
                ) : (
                  (redemptionsQuery.data?.items ?? []).map((item) => {
                    const curr = voucher.currency ?? promotion?.currency ?? 'USD';
                    return (
                      <Paper key={item.id} variant="outlined" sx={{ p: 1.5 }}>
                        <Stack direction="row" sx={{ justifyContent: 'space-between', alignItems: 'center', mb: 0.75 }}>
                          <Typography variant="body2" sx={{ fontWeight: 700 }}>
                            {item.booking_number}
                          </Typography>
                          <Chip
                            size="small"
                            color={item.status === 'applied' ? 'success' : 'default'}
                            label={formatStatusLabel(item.status)}
                          />
                        </Stack>
                        <Typography variant="caption" sx={{ color: 'text.secondary', display: 'block' }}>
                          {item.guest_name ?? t('vouchers.guestNumber', { id: item.guest_id })} ·{' '}
                          {formatPromotionDate(item.applied_at) ?? '—'}
                        </Typography>
                        <Stack direction="row" spacing={2} sx={{ mt: 1, flexWrap: 'wrap' }}>
                          <Typography variant="caption">
                            {t('vouchers.redemptionDiscount')}:{' '}
                            <strong>-{formatCurrencyAmount(item.discount_amount, curr)}</strong>
                          </Typography>
                          <Typography variant="caption">
                            {t('vouchers.redemptionNet')}:{' '}
                            <strong>{formatCurrencyAmount(item.net_total, curr)}</strong>
                          </Typography>
                          {item.balance_before != null && item.balance_after != null ? (
                            <Typography variant="caption">
                              {t('vouchers.balanceTransition', {
                                before: formatCurrencyAmount(item.balance_before, curr),
                                after: formatCurrencyAmount(item.balance_after, curr),
                              })}
                            </Typography>
                          ) : null}
                        </Stack>
                        {item.reversal_reason ? (
                          <Typography variant="caption" color="error.main" sx={{ display: 'block', mt: 0.5 }}>
                            {item.reversal_reason}
                          </Typography>
                        ) : null}
                      </Paper>
                    );
                  })
                )}
              </Stack>
            ) : (
              <>
                {confirmingReveal ? (
                  <Paper variant="outlined" sx={{ p: 1.5, bgcolor: 'var(--hotel-surface-sunken)' }}>
                    <Stack spacing={1.25}>
                      <Alert severity="info" variant="outlined">
                        {t('vouchers.revealWarning')}
                      </Alert>
                      <TextField
                        size="small"
                        label={t('vouchers.revealReason')}
                        value={revealReason}
                        onChange={(e) => setRevealReason(e.target.value)}
                        fullWidth
                      />
                      {revealMutation.error ? (
                        <Alert severity="error">
                          {getQueryErrorMessage(revealMutation.error, t('vouchers.revealError'))}
                        </Alert>
                      ) : null}
                      <Stack direction="row" spacing={1}>
                        <Button
                          size="small"
                          variant="contained"
                          disabled={revealMutation.isPending}
                          onClick={handleRevealConfirm}
                        >
                          {revealMutation.isPending
                            ? t('vouchers.revealing')
                            : t('vouchers.confirmReveal')}
                        </Button>
                        <Button
                          size="small"
                          onClick={() => setConfirmingReveal(false)}
                          disabled={revealMutation.isPending}
                        >
                          {t('common:actions.cancel')}
                        </Button>
                      </Stack>
                    </Stack>
                  </Paper>
                ) : null}

                {revealedCode ? (
                  <Alert severity="success" variant="outlined">
                    {t('vouchers.revealAuditedNotice')}
                  </Alert>
                ) : null}

                <Paper variant="outlined" sx={{ p: 2, textAlign: 'center', bgcolor: 'var(--hotel-surface-sunken)' }}>
                  {activeCode ? (
                    <Stack spacing={1.25} sx={{ alignItems: 'center' }}>
                      <Box sx={{ p: 1, bgcolor: '#ffffff', borderRadius: 1.5, display: 'inline-flex' }}>
                        <WasmQrCode
                          value={activeCode}
                          size={140}
                          marginSize={2}
                          title={t('vouchers.qrTitle', { code: activeCode })}
                        />
                      </Box>
                      <Typography variant="body2" sx={{ fontFamily: 'monospace', fontWeight: 700, letterSpacing: '0.06em' }}>
                        {activeCode}
                      </Typography>
                      <Stack direction="row" spacing={1}>
                        <Button
                          size="small"
                          variant="outlined"
                          startIcon={copied ? <CheckIcon /> : <ContentCopyIcon />}
                          onClick={copyCode}
                        >
                          {copied ? t('vouchers.copied') : t('vouchers.copyCode')}
                        </Button>
                        <Button
                          size="small"
                          variant="outlined"
                          startIcon={<PrintOutlinedIcon />}
                          onClick={() => window.print()}
                        >
                          {t('vouchers.printQr')}
                        </Button>
                      </Stack>
                    </Stack>
                  ) : (
                    <Stack spacing={1} sx={{ alignItems: 'center' }}>
                      <Typography variant="body2" sx={{ color: 'text.secondary' }}>
                        {t('vouchers.qrLockedHint')}
                      </Typography>
                      {canManage && !confirmingReveal ? (
                        <Button
                          size="small"
                          variant="outlined"
                          startIcon={<KeyOutlinedIcon />}
                          onClick={() => setConfirmingReveal(true)}
                        >
                          {t('vouchers.revealCode')}
                        </Button>
                      ) : null}
                    </Stack>
                  )}
                </Paper>

                <Stack spacing={1.25}>
                  <InfoRow label={t('vouchers.fieldOffer')}>
                    <Typography variant="body2" sx={{ fontWeight: 600 }}>
                      {voucher.promotion_name}
                    </Typography>
                    <Typography
                      variant="caption"
                      sx={{ color: 'text.secondary', fontFamily: 'monospace' }}
                    >
                      {voucher.promotion_slug}
                    </Typography>
                  </InfoRow>
                  <InfoRow label={t('vouchers.fieldKind')}>
                    <Chip
                      size="small"
                      variant="outlined"
                      label={voucherKindLabel(voucher.voucher_kind, tOr)}
                    />
                  </InfoRow>
                  {voucher.initial_value != null || voucher.remaining_balance != null ? (
                    <InfoRow label={t('vouchers.fieldBalance')}>
                      <Typography variant="body2" sx={{ fontWeight: 700 }}>
                        {formatCurrencyAmount(
                          voucher.remaining_balance ?? 0,
                          voucher.currency ?? promotion?.currency ?? 'USD',
                        )}
                        {voucher.initial_value != null
                          ? ` / ${formatCurrencyAmount(
                              voucher.initial_value,
                              voucher.currency ?? promotion?.currency ?? 'USD',
                            )}`
                          : ''}
                      </Typography>
                    </InfoRow>
                  ) : null}
                  {voucher.max_uses != null ? (
                    <InfoRow label={t('vouchers.fieldUses')}>
                      <Typography variant="body2">
                        {t('vouchers.usesCount', {
                          uses: voucher.uses_count ?? 0,
                          max: voucher.max_uses,
                        })}
                      </Typography>
                    </InfoRow>
                  ) : null}
                  <InfoRow label={t('vouchers.fieldGuest')}>
                    <Typography variant="body2">
                      {guestDisplayName(voucher, t)}
                    </Typography>
                  </InfoRow>
                  <InfoRow label={t('vouchers.fieldSource')}>
                    <Typography variant="body2">
                      {voucherSourceLabel(voucher.source, tOr)}
                    </Typography>
                  </InfoRow>
                  <InfoRow label={t('vouchers.fieldIssued')}>
                    <Typography variant="body2">
                      {formatPromotionDate(voucher.claimed_at ?? voucher.created_at) ??
                        '—'}
                    </Typography>
                  </InfoRow>
                </Stack>

                {voucher.is_cancellable === false ? (
                  <Alert severity="warning" variant="outlined">
                    {t('vouchers.nonCancellable')}
                  </Alert>
                ) : null}

                <Box>
                  <Typography
                    variant="subtitle2"
                    sx={{ fontWeight: 700, mb: 1.5 }}
                  >
                    {t('vouchers.lifecycle')}
                  </Typography>
                  <Stack spacing={1.5}>
                    <LifecycleItem
                      label={t('vouchers.fieldIssued')}
                      value={formatPromotionDate(
                        voucher.claimed_at ?? voucher.created_at,
                      )}
                    />
                    {voucher.redeemed_at ? (
                      <LifecycleItem
                        label={t('vouchers.fieldRedeemed')}
                        value={formatPromotionDate(voucher.redeemed_at)}
                      />
                    ) : null}
                    {voucher.revoked_at ? (
                      <LifecycleItem
                        label={t('vouchers.fieldRevoked')}
                        value={formatPromotionDate(voucher.revoked_at)}
                        hint={voucher.revocation_reason ?? undefined}
                        tone="error.main"
                      />
                    ) : null}
                    <LifecycleItem
                      label={t('vouchers.colExpires')}
                      value={formatPromotionDate(voucher.expires_at)}
                      hint={relativeExpiryLabel(voucher.expires_at, t)}
                      tone={expired ? 'error.main' : 'text.primary'}
                    />
                  </Stack>

                  {canExtendExpiry ? (
                    <Box sx={{ mt: 1.5 }}>
                      {editingExpiry ? (
                        <Stack spacing={1.25} sx={{ mt: 1 }}>
                          <TextField
                            size="small"
                            type="datetime-local"
                            label={t('vouchers.newExpiry')}
                            value={nextExpiry}
                            onChange={(e) => setNextExpiry(e.target.value)}
                            slotProps={{ inputLabel: { shrink: true } }}
                            fullWidth
                          />
                          <TextField
                            size="small"
                            label={t('vouchers.expiryReason')}
                            value={expiryReason}
                            onChange={(e) => setExpiryReason(e.target.value)}
                            fullWidth
                          />
                          {expiryError ? <Alert severity="error">{expiryError}</Alert> : null}
                          {extendExpiryMutation.error ? (
                            <Alert severity="error">
                              {getQueryErrorMessage(
                                extendExpiryMutation.error,
                                t('vouchers.expiryUpdateError'),
                              )}
                            </Alert>
                          ) : null}
                          <Stack direction="row" spacing={1}>
                            <Button
                              size="small"
                              variant="contained"
                              disabled={extendExpiryMutation.isPending}
                              onClick={handleExtendExpiry}
                            >
                              {extendExpiryMutation.isPending
                                ? t('common:actions.saving')
                                : t('vouchers.saveExpiry')}
                            </Button>
                            <Button
                              size="small"
                              onClick={() => setEditingExpiry(false)}
                              disabled={extendExpiryMutation.isPending}
                            >
                              {t('common:actions.cancel')}
                            </Button>
                          </Stack>
                        </Stack>
                      ) : (
                        <Button
                          size="small"
                          variant="outlined"
                          startIcon={<EventRepeatOutlinedIcon />}
                          onClick={() => setEditingExpiry(true)}
                        >
                          {t('vouchers.extendExpiry')}
                        </Button>
                      )}
                    </Box>
                  ) : null}
                </Box>

                <Divider />

                <Box>
                  <Typography
                    variant="subtitle2"
                    sx={{ fontWeight: 700, mb: 1.5 }}
                  >
                    {t('vouchers.rules.title')}
                  </Typography>
                  {promotionQuery.isLoading ? (
                    <Stack spacing={1}>
                      <Skeleton variant="text" width="70%" />
                      <Skeleton variant="text" width="55%" />
                      <Skeleton variant="text" width="62%" />
                    </Stack>
                  ) : promotion ? (
                    <Stack spacing={1.25}>
                      <InfoRow label={t('vouchers.rules.discount')}>
                        <Typography
                          variant="body2"
                          sx={{ fontWeight: 700, color: 'primary.main' }}
                        >
                          {formatPromotionDiscount(promotion, t)}
                        </Typography>
                      </InfoRow>
                      <InfoRow label={t('vouchers.rules.claimWindow')}>
                        <Typography variant="body2">
                          {formatPromotionDate(promotion.claim_starts_at) ?? t('vouchers.rules.anyTime')}
                          {' → '}
                          {formatPromotionDate(promotion.claim_ends_at) ?? t('vouchers.rules.openEnded')}
                        </Typography>
                      </InfoRow>
                      <InfoRow label={t('vouchers.rules.stayDates')}>
                        <Typography variant="body2">
                          {formatPromotionDate(promotion.stay_starts_on) ?? t('vouchers.rules.any')}
                          {' → '}
                          {formatPromotionDate(promotion.stay_ends_on) ?? t('vouchers.rules.any')}
                        </Typography>
                      </InfoRow>
                      <InfoRow label={t('vouchers.rules.stayLength')}>
                        <Typography variant="body2">
                          {t('vouchers.rules.stayLengthValue', { count: promotion.min_nights ?? 1 })}
                          {promotion.max_nights
                            ? t('vouchers.rules.upTo', { max: promotion.max_nights })
                            : ''}
                        </Typography>
                      </InfoRow>
                      {promotion.min_subtotal ? (
                        <InfoRow label={t('vouchers.rules.minSubtotal')}>
                          <Typography variant="body2">
                            {formatCurrencyAmount(
                              promotion.min_subtotal,
                              promotion.currency,
                            )}
                          </Typography>
                        </InfoRow>
                      ) : null}
                      <InfoRow label={t('vouchers.rules.roomTypes')}>
                        <Typography variant="body2">{roomTypeNames}</Typography>
                      </InfoRow>
                      <InfoRow label={t('vouchers.rules.perGuest')}>
                        <Typography variant="body2">
                          {t('vouchers.rules.perGuestValue', { count: promotion.per_guest_limit })}
                        </Typography>
                      </InfoRow>
                      <InfoRow label={t('vouchers.rules.visibility')}>
                        <Chip
                          size="small"
                          variant="outlined"
                          icon={
                            promotion.is_public ? (
                              <PublicOutlinedIcon />
                            ) : (
                              <LockOutlinedIcon />
                            )
                          }
                          label={promotion.is_public ? t('campaigns.public') : t('campaigns.private')}
                        />
                      </InfoRow>
                      <Box sx={{ pt: 0.5 }}>
                        <Typography variant="body2" sx={{ fontWeight: 600 }}>
                          {promotion.claim_limit
                            ? t('campaigns.claimedOf', { claimed: promotion.claimed_count, limit: promotion.claim_limit })
                            : t('campaigns.claimedOnly', { claimed: promotion.claimed_count })}
                        </Typography>
                        {claimProgress !== null ? (
                          <LinearProgress
                            variant="determinate"
                            value={claimProgress}
                            aria-label={t('campaigns.claimProgress', { percent: Math.round(claimProgress) })}
                            sx={{ mt: 0.75, height: 5, borderRadius: 99 }}
                          />
                        ) : (
                          <Typography
                            variant="caption"
                            sx={{ color: 'text.secondary' }}
                          >
                            {t('campaigns.noLimit')}
                          </Typography>
                        )}
                      </Box>
                    </Stack>
                  ) : (
                    <Typography variant="body2" sx={{ color: 'text.secondary' }}>
                      {t('vouchers.rules.unavailable')}
                    </Typography>
                  )}
                </Box>

                {canRevoke ? (
                  <>
                    <Divider />
                    {confirmingRevoke ? (
                      <Stack spacing={1.5}>
                        <Alert severity="warning" variant="outlined">
                          {t('vouchers.revokeWarning')}
                        </Alert>
                        <TextField
                          label={t('vouchers.revokeReason')}
                          size="small"
                          value={reason}
                          onChange={(event) => setReason(event.target.value)}
                          slotProps={{ htmlInput: { maxLength: 1000 } }}
                          fullWidth
                        />
                        <Stack direction="row" spacing={1}>
                          <Button
                            variant="contained"
                            color="error"
                            disabled={isRevoking}
                            onClick={() =>
                              onRevoke(
                                voucher.id,
                                displayCode,
                                reason.trim() || undefined,
                              )
                            }
                          >
                            {isRevoking ? t('vouchers.revoking') : t('vouchers.confirmRevoke')}
                          </Button>
                          <Button
                            onClick={() => setConfirmingRevoke(false)}
                            disabled={isRevoking}
                          >
                            {t('vouchers.keepVoucher')}
                          </Button>
                        </Stack>
                      </Stack>
                    ) : (
                      <Button
                        variant="outlined"
                        color="error"
                        startIcon={<BlockIcon />}
                        onClick={() => setConfirmingRevoke(true)}
                      >
                        {t('vouchers.revokeVoucher')}
                      </Button>
                    )}
                  </>
                ) : null}
              </>
            )}
          </Stack>
        ) : null}
      </Box>
    </Drawer>
  );
}
