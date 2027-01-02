import React, { useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Alert,
  Box,
  Button,
  Chip,
  Collapse,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Divider,
  FormControl,
  Grid,
  IconButton,
  InputLabel,
  MenuItem,
  Select,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Add as AddIcon,
  Block as VoidIcon,
  Close as CloseIcon,
  RoomService as ServiceIcon,
} from '@mui/icons-material';
import { BookingsService } from '../../../../api';
import type {
  BookingServiceItem,
  ServiceCatalogItem,
  ServiceFolioWindow,
} from '../../../../types/booking.types';
import { LogoLoader } from '../../../../components';
import { useCurrency } from '../../../../hooks/useCurrency';
import { useTranslation } from '../../../../i18n';
import { formatStatusLabel } from '../../../../utils/formatters';
import { sumMoney, toMoneyNumber } from '../../../../utils/money';
import { emitApiNotification } from '../../../../utils/apiNotifications';
import { errorMessage } from '../../../../utils/errorMessage';

interface BookingFolioServicesSectionProps {
  bookingId: string | number;
  defaultWindow?: ServiceFolioWindow;
  canEdit?: boolean;
  onChanged?: () => void | Promise<void>;
  compact?: boolean;
}

const BookingFolioServicesSection: React.FC<BookingFolioServicesSectionProps> = ({
  bookingId,
  defaultWindow = 'guest',
  canEdit = true,
  onChanged,
  compact = true,
}) => {
  const { t } = useTranslation('bookings');
  const { format: formatCurrency } = useCurrency();
  const queryClient = useQueryClient();
  const normalizedId = String(bookingId);

  const [showAddForm, setShowAddForm] = useState(false);
  const [selectedServiceId, setSelectedServiceId] = useState<string>('');
  const [quantity, setQuantity] = useState<number>(1);
  const [folioWindow, setFolioWindow] = useState<ServiceFolioWindow>(defaultWindow);
  const [notes, setNotes] = useState('');

  const [voidTarget, setVoidTarget] = useState<BookingServiceItem | null>(null);
  const [voidReason, setVoidReason] = useState('');

  const servicesQuery = useQuery({
    queryKey: ['booking-services', normalizedId],
    queryFn: () => BookingsService.getBookingServices(normalizedId),
    enabled: Boolean(normalizedId),
  });

  const catalogQuery = useQuery({
    queryKey: ['services-catalog', 'active'],
    queryFn: () => BookingsService.getServiceCatalog({ active_only: true }),
    enabled: canEdit && showAddForm,
  });

  const catalogMap = useMemo(() => {
    const map = new Map<number, ServiceCatalogItem>();
    for (const item of catalogQuery.data ?? []) {
      map.set(item.id, item);
    }
    return map;
  }, [catalogQuery.data]);

  const invalidateServices = async () => {
    await queryClient.invalidateQueries({ queryKey: ['booking-services', normalizedId] });
    if (onChanged) {
      await onChanged();
    }
  };

  const addMutation = useMutation({
    mutationFn: () =>
      BookingsService.addBookingService(normalizedId, {
        service_id: Number(selectedServiceId),
        quantity: Math.max(1, Math.min(1000, Math.round(quantity || 1))),
        folio_window: folioWindow,
        notes: notes.trim() || undefined,
      }),
    onSuccess: async () => {
      emitApiNotification({ severity: 'success', message: t('folioExtras.added') });
      setShowAddForm(false);
      setSelectedServiceId('');
      setQuantity(1);
      setNotes('');
      setFolioWindow(defaultWindow);
      await invalidateServices();
    },
    onError: (err) => {
      emitApiNotification({
        severity: 'error',
        message: errorMessage(err, t('folioExtras.addFailed')),
      });
    },
  });

  const voidMutation = useMutation({
    mutationFn: ({ itemId, reason }: { itemId: string; reason: string }) =>
      BookingsService.voidBookingService(normalizedId, itemId, reason),
    onSuccess: async () => {
      emitApiNotification({ severity: 'success', message: t('folioExtras.voided') });
      setVoidTarget(null);
      setVoidReason('');
      await invalidateServices();
    },
    onError: (err) => {
      emitApiNotification({
        severity: 'error',
        message: errorMessage(err, t('folioExtras.voidFailed')),
      });
    },
  });

  const items = servicesQuery.data?.items ?? [];
  const totals = servicesQuery.data?.totals;
  const guestWindowTotal = totals
    ? sumMoney([toMoneyNumber(totals.guest_subtotal), toMoneyNumber(totals.guest_tax)])
    : 0;
  const companyWindowTotal = totals
    ? sumMoney([toMoneyNumber(totals.company_subtotal), toMoneyNumber(totals.company_tax)])
    : 0;
  const grandTotal = totals ? toMoneyNumber(totals.grand_total) : 0;

  const selectedCatalogItem = selectedServiceId ? catalogMap.get(Number(selectedServiceId)) : undefined;

  const handleOpenAdd = () => {
    setFolioWindow(defaultWindow);
    setShowAddForm((prev) => !prev);
  };

  return (
    <Box
      sx={
        compact
          ? { p: 2.5, borderBottom: '1px solid', borderColor: 'divider' }
          : {
              border: '1px solid var(--hotel-border)',
              borderRadius: 1,
              overflow: 'hidden',
              mb: 3,
              p: 2,
              bgcolor: 'background.paper',
            }
      }
      data-testid="booking-folio-services-section"
    >
      <Stack direction="row" spacing={1} sx={{ justifyContent: 'space-between', alignItems: 'center', mb: 1.5 }}>
        <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
          <ServiceIcon fontSize="small" color="primary" />
          <Typography variant="overline" sx={{ color: 'text.secondary', fontWeight: 900 }}>
            {t('folioExtras.title')}
          </Typography>
        </Stack>
        {canEdit && (
          <Button
            size="small"
            variant={showAddForm ? 'outlined' : 'contained'}
            startIcon={showAddForm ? <CloseIcon /> : <AddIcon />}
            onClick={handleOpenAdd}
          >
            {showAddForm ? t('common:actions.cancel') : t('folioExtras.addButton')}
          </Button>
        )}
      </Stack>

      <Collapse in={canEdit && showAddForm} unmountOnExit>
        <Box
          sx={{
            p: 1.75,
            mb: 2,
            borderRadius: 1.5,
            border: '1px solid var(--hotel-border)',
            bgcolor: 'var(--hotel-surface-raised)',
          }}
        >
          {catalogQuery.isPending ? (
            <LogoLoader variant="inline" minHeight={48} />
          ) : catalogQuery.error ? (
            <Alert severity="error">{t('folioExtras.catalogLoadFailed')}</Alert>
          ) : (
            <Grid container spacing={1.5}>
              <Grid size={{ xs: 12, sm: compact ? 12 : 6 }}>
                <FormControl fullWidth size="small">
                  <InputLabel id={`service-select-${normalizedId}`}>
                    {t('folioExtras.serviceLabel')}
                  </InputLabel>
                  <Select
                    labelId={`service-select-${normalizedId}`}
                    value={selectedServiceId}
                    label={t('folioExtras.serviceLabel')}
                    onChange={(e) => setSelectedServiceId(String(e.target.value))}
                  >
                    {(catalogQuery.data ?? []).map((svc) => (
                      <MenuItem key={svc.id} value={String(svc.id)}>
                        {svc.name} ({formatCurrency(toMoneyNumber(svc.unit_price))})
                      </MenuItem>
                    ))}
                  </Select>
                </FormControl>
              </Grid>
              <Grid size={{ xs: 6, sm: compact ? 6 : 3 }}>
                <TextField
                  fullWidth
                  size="small"
                  type="number"
                  label={t('folioExtras.quantityLabel')}
                  value={quantity}
                  onChange={(e) => setQuantity(Math.max(1, Number(e.target.value) || 1))}
                  slotProps={{ htmlInput: { min: 1, max: 1000, step: 1 } }}
                />
              </Grid>
              <Grid size={{ xs: 6, sm: compact ? 6 : 3 }}>
                <FormControl fullWidth size="small">
                  <InputLabel id={`window-select-${normalizedId}`}>
                    {t('folioExtras.windowLabel')}
                  </InputLabel>
                  <Select
                    labelId={`window-select-${normalizedId}`}
                    value={folioWindow}
                    label={t('folioExtras.windowLabel')}
                    onChange={(e) => setFolioWindow(e.target.value as ServiceFolioWindow)}
                  >
                    <MenuItem value="guest">{t('folioExtras.windowGuest')}</MenuItem>
                    <MenuItem value="company">{t('folioExtras.windowCompany')}</MenuItem>
                  </Select>
                </FormControl>
              </Grid>
              <Grid size={12}>
                <TextField
                  fullWidth
                  size="small"
                  label={t('folioExtras.notesLabel')}
                  placeholder={t('folioExtras.notesPlaceholder')}
                  value={notes}
                  onChange={(e) => setNotes(e.target.value)}
                />
              </Grid>
              {selectedCatalogItem && (
                <Grid size={12}>
                  <Typography variant="caption" color="text.secondary">
                    {t('folioExtras.previewLine', {
                      price: formatCurrency(toMoneyNumber(selectedCatalogItem.unit_price)),
                      tax: selectedCatalogItem.is_taxable ? `${toMoneyNumber(selectedCatalogItem.tax_rate)}%` : '0%',
                    })}
                  </Typography>
                </Grid>
              )}
              <Grid size={12} sx={{ display: 'flex', justifyContent: 'flex-end', gap: 1 }}>
                <Button
                  size="small"
                  variant="contained"
                  disabled={!selectedServiceId || addMutation.isPending}
                  onClick={() => addMutation.mutate()}
                >
                  {addMutation.isPending ? t('common:state.saving') : t('folioExtras.postCharge')}
                </Button>
              </Grid>
            </Grid>
          )}
        </Box>
      </Collapse>

      {servicesQuery.isPending ? (
        <LogoLoader variant="inline" minHeight={56} />
      ) : servicesQuery.error ? (
        <Alert severity="warning">{t('folioExtras.loadFailed')}</Alert>
      ) : items.length === 0 ? (
        <Typography variant="body2" color="text.secondary">
          {t('folioExtras.empty')}
        </Typography>
      ) : (
        <Stack spacing={1.25}>
          {items.map((item) => {
            const isVoided = item.status === 'void';
            return (
              <Box
                key={item.id}
                sx={{
                  p: 1.25,
                  borderRadius: 1.5,
                  border: '1px solid var(--hotel-border-subtle)',
                  bgcolor: isVoided ? 'var(--hotel-surface-sunken)' : 'background.paper',
                  opacity: isVoided ? 0.68 : 1,
                }}
              >
                <Stack direction="row" spacing={1} sx={{ justifyContent: 'space-between', alignItems: 'flex-start' }}>
                  <Box sx={{ minWidth: 0, flex: 1 }}>
                    <Stack direction="row" spacing={0.75} useFlexGap sx={{ flexWrap: 'wrap', alignItems: 'center' }}>
                      <Typography
                        variant="body2"
                        sx={{
                          fontWeight: 700,
                          textDecoration: isVoided ? 'line-through' : 'none',
                        }}
                      >
                        {item.service_name} × {item.quantity}
                      </Typography>
                      <Chip
                        size="small"
                        variant="outlined"
                        label={
                          item.folio_window === 'company'
                            ? t('folioExtras.windowCompany')
                            : t('folioExtras.windowGuest')
                        }
                      />
                      <Chip
                        size="small"
                        color={isVoided ? 'default' : item.status === 'completed' ? 'success' : 'info'}
                        label={formatStatusLabel(item.status)}
                      />
                    </Stack>
                    <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mt: 0.25 }}>
                      {t('folioExtras.unitAndTax', {
                        unit: formatCurrency(toMoneyNumber(item.unit_price)),
                        tax: formatCurrency(toMoneyNumber(item.tax_amount)),
                      })}
                    </Typography>
                    {item.notes && (
                      <Typography variant="caption" color="text.secondary" sx={{ display: 'block' }}>
                        {item.notes}
                      </Typography>
                    )}
                    {isVoided && item.void_reason && (
                      <Typography variant="caption" color="error" sx={{ display: 'block' }}>
                        {t('folioExtras.voidReasonLine', { reason: item.void_reason })}
                      </Typography>
                    )}
                  </Box>
                  <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center', flexShrink: 0 }}>
                    <Typography
                      variant="body2"
                      sx={{
                        fontWeight: 800,
                        textDecoration: isVoided ? 'line-through' : 'none',
                      }}
                    >
                      {formatCurrency(toMoneyNumber(item.total_price))}
                    </Typography>
                    {canEdit && !isVoided && (
                      <Tooltip title={t('folioExtras.voidAction')} arrow>
                        <IconButton
                          size="small"
                          color="error"
                          aria-label={t('folioExtras.voidAction')}
                          onClick={() => {
                            setVoidTarget(item);
                            setVoidReason('');
                          }}
                        >
                          <VoidIcon fontSize="small" />
                        </IconButton>
                      </Tooltip>
                    )}
                  </Stack>
                </Stack>
              </Box>
            );
          })}

          {totals && (
            <>
              <Divider />
              <Grid container spacing={1}>
                <Grid size={{ xs: 12, sm: compact ? 12 : 4 }}>
                  <Stack direction="row" sx={{ justifyContent: 'space-between' }}>
                    <Typography variant="caption" color="text.secondary">
                      {t('folioExtras.guestWindowTotal')}
                    </Typography>
                    <Typography variant="body2" sx={{ fontWeight: 700 }}>
                      {formatCurrency(guestWindowTotal)}
                    </Typography>
                  </Stack>
                </Grid>
                <Grid size={{ xs: 12, sm: compact ? 12 : 4 }}>
                  <Stack direction="row" sx={{ justifyContent: 'space-between' }}>
                    <Typography variant="caption" color="text.secondary">
                      {t('folioExtras.companyWindowTotal')}
                    </Typography>
                    <Typography variant="body2" sx={{ fontWeight: 700 }}>
                      {formatCurrency(companyWindowTotal)}
                    </Typography>
                  </Stack>
                </Grid>
                <Grid size={{ xs: 12, sm: compact ? 12 : 4 }}>
                  <Stack direction="row" sx={{ justifyContent: 'space-between' }}>
                    <Typography variant="body2" sx={{ fontWeight: 800 }}>
                      {t('folioExtras.extrasTotal')}
                    </Typography>
                    <Typography variant="body2" sx={{ fontWeight: 900, color: 'var(--hotel-primary-text)' }}>
                      {formatCurrency(grandTotal)}
                    </Typography>
                  </Stack>
                </Grid>
              </Grid>
            </>
          )}
        </Stack>
      )}

      <Dialog
        open={Boolean(voidTarget)}
        onClose={() => !voidMutation.isPending && setVoidTarget(null)}
        maxWidth="xs"
        fullWidth
      >
        <DialogTitle>{t('folioExtras.voidDialogTitle')}</DialogTitle>
        <DialogContent>
          <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
            {t('folioExtras.voidDialogBody', {
              name: voidTarget?.service_name ?? '',
            })}
          </Typography>
          <TextField
            fullWidth
            required
            size="small"
            label={t('folioExtras.voidReasonLabel')}
            placeholder={t('folioExtras.voidReasonPlaceholder')}
            value={voidReason}
            onChange={(e) => setVoidReason(e.target.value)}
            multiline
            rows={2}
          />
        </DialogContent>
        <DialogActions>
          <Button
            onClick={() => setVoidTarget(null)}
            disabled={voidMutation.isPending}
          >
            {t('common:actions.cancel')}
          </Button>
          <Button
            color="error"
            variant="contained"
            disabled={!voidReason.trim() || !voidTarget || voidMutation.isPending}
            onClick={() => {
              if (voidTarget && voidReason.trim()) {
                voidMutation.mutate({ itemId: voidTarget.id, reason: voidReason.trim() });
              }
            }}
          >
            {voidMutation.isPending ? t('common:state.saving') : t('folioExtras.confirmVoid')}
          </Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
};

export default BookingFolioServicesSection;
