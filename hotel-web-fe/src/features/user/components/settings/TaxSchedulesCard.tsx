import React, { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  Chip,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Divider,
  FormControl,
  FormControlLabel,
  Grid,
  IconButton,
  InputLabel,
  MenuItem,
  Select,
  Stack,
  Switch,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Add as AddIcon,
  CalendarMonth as ScheduleIcon,
  Edit as EditIcon,
} from '@mui/icons-material';
import type { TaxCode, TaxRateSchedule } from '../../../../api/taxSchedules.service';
import { LogoLoader } from '../../../../components';
import { useTranslation } from '../../../../i18n';
import { addLocalDays, formatLocalDate } from '../../../../utils/date';
import { errorMessage } from '../../../../utils/errorMessage';
import {
  useCreateTaxScheduleMutation,
  useTaxSchedulesQuery,
  useTaxStayPreviewQuery,
  useUpdateTaxScheduleMutation,
} from '../../hooks/useTaxSchedulesQueries';

interface TaxSchedulesCardProps {
  canManage: boolean;
  currencySymbol: string;
}

interface ScheduleDraft {
  id: number | null;
  taxCode: TaxCode;
  name: string;
  rate: string;
  effectiveFrom: string;
  effectiveTo: string;
  isActive: boolean;
  notes: string;
}

export const TaxSchedulesCard: React.FC<TaxSchedulesCardProps> = ({
  canManage,
  currencySymbol,
}) => {
  const { t } = useTranslation('admin');
  const todayStr = useMemo(() => formatLocalDate(new Date()), []);
  const defaultCheckOutStr = useMemo(() => formatLocalDate(addLocalDays(new Date(), 3)), []);

  const [filterTaxCode, setFilterTaxCode] = useState<'ALL' | TaxCode>('ALL');
  const [previewCheckIn, setPreviewCheckIn] = useState(todayStr);
  const [previewCheckOut, setPreviewCheckOut] = useState(defaultCheckOutStr);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [dialogError, setDialogError] = useState('');
  const [feedback, setFeedback] = useState<{ type: 'success' | 'error'; text: string } | null>(null);
  const [draft, setDraft] = useState<ScheduleDraft>({
    id: null,
    taxCode: 'SERVICE_TAX',
    name: '',
    rate: '8',
    effectiveFrom: todayStr,
    effectiveTo: '',
    isActive: true,
    notes: '',
  });

  const schedulesQuery = useTaxSchedulesQuery(
    filterTaxCode === 'ALL' ? undefined : filterTaxCode,
  );
  const previewQuery = useTaxStayPreviewQuery(
    previewCheckIn,
    previewCheckOut,
    Boolean(previewCheckIn && previewCheckOut && previewCheckOut >= previewCheckIn),
  );
  const createMutation = useCreateTaxScheduleMutation();
  const updateMutation = useUpdateTaxScheduleMutation();

  const openCreate = () => {
    setDraft({
      id: null,
      taxCode: filterTaxCode === 'ALL' ? 'SERVICE_TAX' : filterTaxCode,
      name: '',
      rate: filterTaxCode === 'TOURISM_TAX' ? '10' : '8',
      effectiveFrom: todayStr,
      effectiveTo: '',
      isActive: true,
      notes: '',
    });
    setDialogError('');
    setDialogOpen(true);
  };

  const openEdit = (row: TaxRateSchedule) => {
    setDraft({
      id: row.id,
      taxCode: (row.tax_code === 'TOURISM_TAX' ? 'TOURISM_TAX' : 'SERVICE_TAX') as TaxCode,
      name: row.name,
      rate: String(Number(row.rate)),
      effectiveFrom: row.effective_from,
      effectiveTo: row.effective_to ?? '',
      isActive: row.is_active,
      notes: row.notes ?? '',
    });
    setDialogError('');
    setDialogOpen(true);
  };

  const handleSave = async () => {
    setDialogError('');
    const parsedRate = Number(draft.rate);
    if (!Number.isFinite(parsedRate) || parsedRate < 0) {
      setDialogError(t('settings.taxes.invalidRate'));
      return;
    }

    try {
      if (draft.id === null) {
        await createMutation.mutateAsync({
          tax_code: draft.taxCode,
          name: draft.name,
          rate: parsedRate,
          effective_from: draft.effectiveFrom,
          effective_to: draft.effectiveTo.trim() ? draft.effectiveTo.trim() : null,
          is_active: draft.isActive,
          notes: draft.notes.trim() ? draft.notes.trim() : null,
        });
      } else {
        await updateMutation.mutateAsync({
          id: draft.id,
          input: {
            name: draft.name,
            rate: parsedRate,
            effective_from: draft.effectiveFrom,
            effective_to: draft.effectiveTo.trim() ? draft.effectiveTo.trim() : null,
            is_active: draft.isActive,
            notes: draft.notes.trim() ? draft.notes.trim() : null,
          },
        });
      }
      setDialogOpen(false);
      setFeedback({ type: 'success', text: t('settings.taxes.savedSuccess') });
    } catch (err) {
      setDialogError(errorMessage(err, t('settings.taxes.saveFailed')));
    }
  };

  const statusChip = (row: TaxRateSchedule) => {
    if (!row.is_active) {
      return <Chip size="small" label={t('settings.taxes.statusInactive')} />;
    }
    if (row.effective_to && row.effective_to < todayStr) {
      return <Chip size="small" label={t('settings.taxes.statusHistorical')} variant="outlined" />;
    }
    if (row.effective_from > todayStr) {
      return <Chip size="small" label={t('settings.taxes.statusUpcoming')} color="info" />;
    }
    return <Chip size="small" label={t('settings.taxes.statusActive')} color="success" />;
  };

  const schedules = schedulesQuery.data ?? [];

  return (
    <Stack spacing={3}>
      <Card>
        <CardContent>
          <Stack
            direction={{ xs: 'column', sm: 'row' }}
            spacing={2}
            sx={{ justifyContent: 'space-between', alignItems: { xs: 'flex-start', sm: 'center' }, mb: 2 }}
          >
            <Box>
              <Stack direction="row" spacing={1} sx={{ alignItems: 'center', mb: 0.5 }}>
                <ScheduleIcon color="primary" />
                <Typography variant="h6" component="h2">
                  {t('settings.taxes.title')}
                </Typography>
              </Stack>
              <Typography variant="body2" color="text.secondary">
                {t('settings.taxes.subtitle')}
              </Typography>
            </Box>

            <Stack direction="row" spacing={1.5} sx={{ alignItems: 'center' }}>
              <FormControl size="small" sx={{ minWidth: 180 }}>
                <InputLabel id="tax-filter-label">{t('settings.taxes.filterLabel')}</InputLabel>
                <Select
                  labelId="tax-filter-label"
                  label={t('settings.taxes.filterLabel')}
                  value={filterTaxCode}
                  onChange={(e) => setFilterTaxCode(e.target.value as 'ALL' | TaxCode)}
                >
                  <MenuItem value="ALL">{t('settings.taxes.filterAll')}</MenuItem>
                  <MenuItem value="SERVICE_TAX">{t('settings.taxes.typeServiceTax')}</MenuItem>
                  <MenuItem value="TOURISM_TAX">{t('settings.taxes.typeTourismTax')}</MenuItem>
                </Select>
              </FormControl>

              <Button
                variant="contained"
                startIcon={<AddIcon />}
                disabled={!canManage}
                onClick={openCreate}
              >
                {t('settings.taxes.addButton')}
              </Button>
            </Stack>
          </Stack>

          {feedback && (
            <Alert severity={feedback.type} sx={{ mb: 2 }} onClose={() => setFeedback(null)}>
              {feedback.text}
            </Alert>
          )}

          {!canManage && (
            <Alert severity="info" sx={{ mb: 2 }}>
              {t('settings.taxes.manageHint')}
            </Alert>
          )}

          {schedulesQuery.isLoading ? (
            <Box sx={{ py: 4, textAlign: 'center' }}>
              <LogoLoader variant="inline" />
            </Box>
          ) : schedules.length === 0 ? (
            <Typography variant="body2" color="text.secondary" sx={{ py: 3 }}>
              {t('settings.taxes.empty')}
            </Typography>
          ) : (
            <Box sx={{ overflowX: 'auto' }}>
              <Table size="small">
                <TableHead>
                  <TableRow>
                    <TableCell>{t('settings.taxes.colTaxCode')}</TableCell>
                    <TableCell>{t('settings.taxes.colName')}</TableCell>
                    <TableCell>{t('settings.taxes.colRate')}</TableCell>
                    <TableCell>{t('settings.taxes.colWindow')}</TableCell>
                    <TableCell>{t('settings.taxes.colStatus')}</TableCell>
                    <TableCell align="right">{t('settings.taxes.colActions')}</TableCell>
                  </TableRow>
                </TableHead>
                <TableBody>
                  {schedules.map((row) => {
                    const rateValue = Number(row.rate);
                    const formattedRate =
                      row.rate_type === 'percentage'
                        ? `${rateValue}%`
                        : `${currencySymbol}${rateValue.toFixed(2)}`;
                    return (
                      <TableRow key={row.id} hover>
                        <TableCell>
                          <Typography variant="body2" sx={{ fontWeight: 600 }}>
                            {row.tax_code === 'SERVICE_TAX'
                              ? t('settings.taxes.typeServiceTax')
                              : t('settings.taxes.typeTourismTax')}
                          </Typography>
                        </TableCell>
                        <TableCell>{row.name}</TableCell>
                        <TableCell>{formattedRate}</TableCell>
                        <TableCell>
                          {row.effective_from} — {row.effective_to ?? t('settings.taxes.openEnded')}
                        </TableCell>
                        <TableCell>{statusChip(row)}</TableCell>
                        <TableCell align="right">
                          <Tooltip title={t('settings.taxes.editAction')}>
                            <span>
                              <IconButton
                                size="small"
                                disabled={!canManage}
                                onClick={() => openEdit(row)}
                                aria-label={`${t('settings.taxes.editAction')} ${row.name}`}
                              >
                                <EditIcon fontSize="small" />
                              </IconButton>
                            </span>
                          </Tooltip>
                        </TableCell>
                      </TableRow>
                    );
                  })}
                </TableBody>
              </Table>
            </Box>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardContent>
          <Typography variant="h6" component="h3" gutterBottom>
            {t('settings.taxes.previewTitle')}
          </Typography>
          <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
            {t('settings.taxes.previewSubtitle')}
          </Typography>
          <Divider sx={{ mb: 2 }} />
          <Grid container spacing={2} sx={{ alignItems: 'center', mb: 2 }}>
            <Grid size={{ xs: 12, sm: 4 }}>
              <TextField
                fullWidth
                size="small"
                type="date"
                label={t('settings.taxes.previewCheckIn')}
                value={previewCheckIn}
                onChange={(e) => setPreviewCheckIn(e.target.value)}
                slotProps={{ inputLabel: { shrink: true } }}
              />
            </Grid>
            <Grid size={{ xs: 12, sm: 4 }}>
              <TextField
                fullWidth
                size="small"
                type="date"
                label={t('settings.taxes.previewCheckOut')}
                value={previewCheckOut}
                onChange={(e) => setPreviewCheckOut(e.target.value)}
                slotProps={{ inputLabel: { shrink: true } }}
              />
            </Grid>
            <Grid size={{ xs: 12, sm: 4 }}>
              {previewQuery.data && (
                <Chip
                  color="primary"
                  variant="outlined"
                  label={t('settings.taxes.previewSummary', {
                    nights: previewQuery.data.nights,
                    currency: currencySymbol,
                    total: previewQuery.data.total_tourism_tax,
                  })}
                />
              )}
            </Grid>
          </Grid>

          {previewQuery.isError && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {errorMessage(previewQuery.error, t('settings.taxes.previewFailed'))}
            </Alert>
          )}

          {previewQuery.data && (
            <Box sx={{ overflowX: 'auto' }}>
              <Table size="small">
                <TableHead>
                  <TableRow>
                    <TableCell>{t('settings.taxes.previewColDate')}</TableCell>
                    <TableCell>{t('settings.taxes.previewColServiceRate')}</TableCell>
                    <TableCell>{t('settings.taxes.previewColTourismTax')}</TableCell>
                  </TableRow>
                </TableHead>
                <TableBody>
                  {previewQuery.data.breakdown.map((night) => (
                    <TableRow key={night.date}>
                      <TableCell>{night.date}</TableCell>
                      <TableCell>{Number(night.service_tax_rate)}%</TableCell>
                      <TableCell>
                        {currencySymbol}
                        {Number(night.tourism_tax).toFixed(2)}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </Box>
          )}
        </CardContent>
      </Card>

      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} maxWidth="sm" fullWidth>
        <DialogTitle>
          {draft.id === null
            ? t('settings.taxes.createDialogTitle')
            : t('settings.taxes.editDialogTitle')}
        </DialogTitle>
        <DialogContent dividers>
          {dialogError && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {dialogError}
            </Alert>
          )}
          <Grid container spacing={2} sx={{ mt: 0 }}>
            <Grid size={{ xs: 12, sm: 6 }}>
              <FormControl fullWidth size="small" disabled={draft.id !== null}>
                <InputLabel id="tax-dialog-code-label">
                  {t('settings.taxes.fieldTaxCode')}
                </InputLabel>
                <Select
                  labelId="tax-dialog-code-label"
                  label={t('settings.taxes.fieldTaxCode')}
                  value={draft.taxCode}
                  onChange={(e) => setDraft({ ...draft, taxCode: e.target.value as TaxCode })}
                >
                  <MenuItem value="SERVICE_TAX">{t('settings.taxes.typeServiceTax')}</MenuItem>
                  <MenuItem value="TOURISM_TAX">{t('settings.taxes.typeTourismTax')}</MenuItem>
                </Select>
              </FormControl>
            </Grid>
            <Grid size={{ xs: 12, sm: 6 }}>
              <TextField
                fullWidth
                size="small"
                type="number"
                label={t('settings.taxes.fieldRate')}
                value={draft.rate}
                onChange={(e) => setDraft({ ...draft, rate: e.target.value })}
                slotProps={{ htmlInput: { min: 0, step: 0.01 } }}
              />
            </Grid>
            <Grid size={{ xs: 12 }}>
              <TextField
                fullWidth
                size="small"
                label={t('settings.taxes.fieldName')}
                value={draft.name}
                onChange={(e) => setDraft({ ...draft, name: e.target.value })}
              />
            </Grid>
            <Grid size={{ xs: 12, sm: 6 }}>
              <TextField
                fullWidth
                size="small"
                type="date"
                label={t('settings.taxes.fieldEffectiveFrom')}
                value={draft.effectiveFrom}
                onChange={(e) => setDraft({ ...draft, effectiveFrom: e.target.value })}
                slotProps={{ inputLabel: { shrink: true } }}
              />
            </Grid>
            <Grid size={{ xs: 12, sm: 6 }}>
              <TextField
                fullWidth
                size="small"
                type="date"
                label={t('settings.taxes.fieldEffectiveTo')}
                value={draft.effectiveTo}
                onChange={(e) => setDraft({ ...draft, effectiveTo: e.target.value })}
                slotProps={{ inputLabel: { shrink: true } }}
              />
            </Grid>
            <Grid size={{ xs: 12 }}>
              <TextField
                fullWidth
                size="small"
                multiline
                rows={2}
                label={t('settings.taxes.fieldNotes')}
                value={draft.notes}
                onChange={(e) => setDraft({ ...draft, notes: e.target.value })}
              />
            </Grid>
            <Grid size={{ xs: 12 }}>
              <FormControlLabel
                control={
                  <Switch
                    checked={draft.isActive}
                    onChange={(e) => setDraft({ ...draft, isActive: e.target.checked })}
                  />
                }
                label={t('settings.taxes.activeToggle')}
              />
            </Grid>
          </Grid>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>{t('common:actions.cancel')}</Button>
          <Button
            variant="contained"
            onClick={handleSave}
            disabled={createMutation.isPending || updateMutation.isPending}
          >
            {t('common:actions.save')}
          </Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
};

export default TaxSchedulesCard;
