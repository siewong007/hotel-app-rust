import ContentCopyIcon from '@mui/icons-material/ContentCopy';
import DownloadIcon from '@mui/icons-material/Download';
import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControl,
  FormHelperText,
  InputLabel,
  MenuItem,
  Select,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Typography,
} from '@mui/material';
import { useState } from 'react';
import { getQueryErrorMessage } from '../../../api/queryConfig';
import { TableScroll } from '../../../components/data-table/TableScroll';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useResetOnChange } from '../../../hooks/useResetOnChange';
import { useTranslation } from '../../../i18n';
import { emitApiNotification } from '../../../utils/apiNotifications';
import { downloadCsvBlob, exportSafeCsvBytes } from '../../../wasm/csvClient';
import { VOUCHER_KIND_OPTIONS } from '../constants';
import { useCreateVoucherBatch } from '../hooks/usePromotionAdmin';
import type {
  CreateVoucherBatchResponse,
  Promotion,
  VoucherKind,
} from '../types';
import { formatPromotionDiscount, promotionClaimIssue } from '../utils';

interface VoucherBatchDialogProps {
  open: boolean;
  promotions: Promotion[];
  onClose: () => void;
}

const PREFIX_PATTERN = /^[A-Z0-9]{1,16}$/;

function isPastOrInvalidTimestamp(value: string): boolean {
  const ms = new Date(value).getTime();
  return Number.isNaN(ms) || ms <= Date.now();
}

export function VoucherBatchDialog({
  open,
  promotions,
  onClose,
}: VoucherBatchDialogProps) {
  const { t } = useTranslation('promotions');
  const isPhone = useIsPhone();
  const batchMutation = useCreateVoucherBatch();

  const [promotionId, setPromotionId] = useState<number | ''>('');
  const [quantity, setQuantity] = useState('25');
  const [prefix, setPrefix] = useState('');
  const [voucherKind, setVoucherKind] = useState<VoucherKind>('promo');
  const [initialValue, setInitialValue] = useState('');
  const [maxUses, setMaxUses] = useState('1');
  const [expiresAt, setExpiresAt] = useState('');
  const [notes, setNotes] = useState('');
  const [localError, setLocalError] = useState<string | null>(null);
  const [createdBatch, setCreatedBatch] =
    useState<CreateVoucherBatchResponse | null>(null);

  useResetOnChange([open], () => {
    if (open) {
      setPromotionId('');
      setQuantity('25');
      setPrefix('');
      setVoucherKind('promo');
      setInitialValue('');
      setMaxUses('1');
      setExpiresAt('');
      setNotes('');
      setLocalError(null);
      setCreatedBatch(null);
      batchMutation.reset();
    }
  });

  const selectedPromotion =
    promotions.find((p) => p.id === promotionId) ?? null;
  const requiresInitialValue =
    voucherKind === 'gift_card' || voucherKind === 'stored_value';

  const handleGenerate = async () => {
    if (!selectedPromotion) {
      setLocalError(t('issue.errors.chooseOffer'));
      return;
    }
    const claimIssue = promotionClaimIssue(selectedPromotion, t);
    if (claimIssue) {
      setLocalError(claimIssue);
      return;
    }
    const parsedQty = Number(quantity);
    if (!Number.isInteger(parsedQty) || parsedQty < 1 || parsedQty > 500) {
      setLocalError(t('batches.errors.quantityRange'));
      return;
    }
    const normalizedPrefix = prefix.trim().toUpperCase().replace(/[\s-]/g, '');
    if (normalizedPrefix && !PREFIX_PATTERN.test(normalizedPrefix)) {
      setLocalError(t('batches.errors.prefixPattern'));
      return;
    }
    const parsedInitial = Number(initialValue);
    if (
      requiresInitialValue &&
      (!Number.isFinite(parsedInitial) || parsedInitial <= 0)
    ) {
      setLocalError(t('batches.errors.initialValueRequired'));
      return;
    }
    const parsedMaxUses = Number(maxUses);
    if (!Number.isInteger(parsedMaxUses) || parsedMaxUses < 1) {
      setLocalError(t('batches.errors.maxUsesMin'));
      return;
    }
    if (expiresAt && isPastOrInvalidTimestamp(expiresAt)) {
      setLocalError(t('issue.errors.expiryFuture'));
      return;
    }

    setLocalError(null);
    const result = await batchMutation.mutateAsync({
      promotion_id: selectedPromotion.id,
      quantity: parsedQty,
      prefix: normalizedPrefix || null,
      voucher_kind: voucherKind,
      initial_value: requiresInitialValue ? parsedInitial : null,
      max_uses: parsedMaxUses,
      expires_at: expiresAt ? new Date(expiresAt).toISOString() : null,
      notes: notes.trim() || null,
    });
    setCreatedBatch(result);
    emitApiNotification({
      message: t('notify.batchCreated', {
        count: result.vouchers.length,
      }),
      severity: 'success',
    });
  };

  const handleDownloadCsv = async () => {
    if (!createdBatch) return;
    const rows: string[][] = [
      ['Voucher ID', 'Code', 'Masked Code', 'Batch Code', 'Promotion', 'Kind'],
      ...createdBatch.vouchers.map((entry) => [
        String(entry.id),
        entry.code,
        entry.code_masked,
        createdBatch.batch.batch_code,
        createdBatch.batch.promotion_name,
        createdBatch.batch.voucher_kind,
      ]),
    ];
    const bytes = await exportSafeCsvBytes(rows, { includeBom: true });
    downloadCsvBlob(bytes, `${createdBatch.batch.batch_code}.csv`);
  };

  const handleCopyAll = async () => {
    if (!createdBatch) return;
    try {
      await navigator.clipboard.writeText(createdBatch.codes.join('\n'));
      emitApiNotification({
        message: t('batches.codesCopied'),
        severity: 'success',
      });
    } catch {
      // Clipboard unavailable.
    }
  };

  return (
    <Dialog
      open={open}
      onClose={batchMutation.isPending ? undefined : onClose}
      maxWidth="md"
      fullWidth
      fullScreen={isPhone}
    >
      <DialogTitle>{t('batches.dialogTitle')}</DialogTitle>
      <DialogContent dividers>
        {createdBatch ? (
          <Stack spacing={2}>
            <Alert severity="warning" variant="outlined">
              {t('batches.oneTimeWarning', {
                batch: createdBatch.batch.batch_code,
                count: createdBatch.vouchers.length,
              })}
            </Alert>
            <Stack direction="row" spacing={1} sx={{ flexWrap: 'wrap' }}>
              <Button
                variant="contained"
                startIcon={<DownloadIcon />}
                onClick={() => void handleDownloadCsv()}
              >
                {t('batches.downloadCsv')}
              </Button>
              <Button
                variant="outlined"
                startIcon={<ContentCopyIcon />}
                onClick={() => void handleCopyAll()}
              >
                {t('batches.copyAll')}
              </Button>
            </Stack>
            <TableScroll>
              <Table size="small">
                <TableHead>
                  <TableRow>
                    <TableCell>#</TableCell>
                    <TableCell>{t('batches.colPlaintextCode')}</TableCell>
                    <TableCell>{t('batches.colMaskedCode')}</TableCell>
                  </TableRow>
                </TableHead>
                <TableBody>
                  {createdBatch.vouchers.map((entry, idx) => (
                    <TableRow key={entry.id}>
                      <TableCell>{idx + 1}</TableCell>
                      <TableCell sx={{ fontFamily: 'monospace', fontWeight: 700 }}>
                        {entry.code}
                      </TableCell>
                      <TableCell sx={{ fontFamily: 'monospace', color: 'text.secondary' }}>
                        {entry.code_masked}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </TableScroll>
          </Stack>
        ) : (
          <Stack spacing={2} sx={{ pt: 0.5 }}>
            <FormControl fullWidth required>
              <InputLabel id="batch-offer-label">{t('issue.offerLabel')}</InputLabel>
              <Select
                labelId="batch-offer-label"
                label={t('issue.offerLabel')}
                value={promotionId}
                onChange={(event) =>
                  setPromotionId(event.target.value as number | '')
                }
              >
                {promotions.map((promotion) => {
                  const claimIssue = promotionClaimIssue(promotion, t);
                  const remaining =
                    promotion.claim_limit != null
                      ? promotion.claim_limit - promotion.claimed_count
                      : null;
                  return (
                    <MenuItem
                      key={promotion.id}
                      value={promotion.id}
                      disabled={claimIssue != null}
                      sx={{ whiteSpace: 'normal' }}
                    >
                      <Box>
                        <Typography variant="body2">{promotion.name}</Typography>
                        <Typography variant="caption" color="text.secondary">
                          {formatPromotionDiscount(promotion, t)}
                          {claimIssue
                            ? ` — ${claimIssue}`
                            : remaining != null
                              ? ` — ${t('issue.remainingLeft', { count: remaining })}`
                              : ''}
                        </Typography>
                      </Box>
                    </MenuItem>
                  );
                })}
              </Select>
              <FormHelperText>{t('issue.offerHelp')}</FormHelperText>
            </FormControl>

            <Stack direction={{ xs: 'column', sm: 'row' }} spacing={2}>
              <TextField
                label={t('batches.quantity')}
                type="number"
                value={quantity}
                onChange={(e) => setQuantity(e.target.value)}
                slotProps={{ htmlInput: { min: 1, max: 500, step: 1 } }}
                helperText={t('batches.quantityHelp')}
                required
                fullWidth
              />
              <TextField
                label={t('batches.prefix')}
                value={prefix}
                onChange={(e) => setPrefix(e.target.value)}
                slotProps={{ htmlInput: { maxLength: 16 } }}
                helperText={t('batches.prefixHelp')}
                fullWidth
              />
            </Stack>

            <Stack direction={{ xs: 'column', sm: 'row' }} spacing={2}>
              <FormControl fullWidth>
                <InputLabel id="batch-kind-label">{t('batches.voucherKind')}</InputLabel>
                <Select
                  labelId="batch-kind-label"
                  label={t('batches.voucherKind')}
                  value={voucherKind}
                  onChange={(e) => {
                    const next = e.target.value as VoucherKind;
                    setVoucherKind(next);
                    if (next === 'promo') setInitialValue('');
                  }}
                >
                  {VOUCHER_KIND_OPTIONS.map((option) => (
                    <MenuItem key={option.value} value={option.value}>
                      {t(option.labelKey)}
                    </MenuItem>
                  ))}
                </Select>
              </FormControl>
              {requiresInitialValue ? (
                <TextField
                  label={t('batches.initialValue', {
                    currency: selectedPromotion?.currency || 'MYR',
                  })}
                  type="number"
                  value={initialValue}
                  onChange={(e) => setInitialValue(e.target.value)}
                  slotProps={{ htmlInput: { min: 0.01, step: 0.01 } }}
                  required
                  fullWidth
                />
              ) : null}
              <TextField
                label={t('batches.maxUses')}
                type="number"
                value={maxUses}
                onChange={(e) => setMaxUses(e.target.value)}
                slotProps={{ htmlInput: { min: 1, step: 1 } }}
                fullWidth
              />
            </Stack>

            <TextField
              label={t('issue.expiresLabel')}
              type="datetime-local"
              value={expiresAt}
              onChange={(e) => setExpiresAt(e.target.value)}
              slotProps={{ inputLabel: { shrink: true } }}
              helperText={t('issue.expiresHelp')}
              fullWidth
            />

            <TextField
              label={t('batches.notes')}
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              multiline
              minRows={2}
              fullWidth
            />

            {localError ? <Alert severity="error">{localError}</Alert> : null}
            {batchMutation.error ? (
              <Alert severity="error">
                {getQueryErrorMessage(
                  batchMutation.error,
                  t('batches.createError'),
                )}
              </Alert>
            ) : null}
          </Stack>
        )}
      </DialogContent>
      <DialogActions sx={{ pb: 'calc(12px + var(--sab, 0px))' }}>
        {createdBatch ? (
          <Button variant="contained" onClick={onClose}>
            {t('common:actions.done')}
          </Button>
        ) : (
          <>
            <Button onClick={onClose} disabled={batchMutation.isPending}>
              {t('common:actions.cancel')}
            </Button>
            <Button
              variant="contained"
              onClick={() => void handleGenerate()}
              disabled={batchMutation.isPending}
            >
              {batchMutation.isPending
                ? t('batches.generating')
                : t('batches.generateAction')}
            </Button>
          </>
        )}
      </DialogActions>
    </Dialog>
  );
}
