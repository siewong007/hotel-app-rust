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
import { Edit as EditIcon, Numbers as NumbersIcon } from '@mui/icons-material';
import type { NumberSequenceView } from '../../../../api/numberSequences.service';
import { LogoLoader } from '../../../../components';
import { useTranslation } from '../../../../i18n';
import { formatLocalDate, parseLocalDate } from '../../../../utils/date';
import { errorMessage } from '../../../../utils/errorMessage';
import {
  useNumberSequencesQuery,
  useUpdateNumberSequenceMutation,
} from '../../hooks/useNumberSequencesQueries';

interface NumberSequencesCardProps {
  canManage: boolean;
}

interface SequenceDraft {
  name: string;
  prefix: string;
  separator: string;
  dateFormat: string;
  resetPeriod: string;
  padLength: number;
  nextStartValue: number;
  isActive: boolean;
}

function previewFormat(draft: SequenceDraft, currentCounter: number): string {
  const nextVal = Math.max(currentCounter + 1, Math.max(1, draft.nextStartValue));
  const width = Math.min(12, Math.max(1, draft.padLength));
  const numPart = String(nextVal).padStart(width, '0');
  const today = parseLocalDate(formatLocalDate(new Date()));
  const yyyy = String(today.getFullYear());
  const mm = String(today.getMonth() + 1).padStart(2, '0');
  const dd = String(today.getDate()).padStart(2, '0');
  const datePart =
    draft.dateFormat === 'YYYY'
      ? yyyy
      : draft.dateFormat === 'YYYYMM'
        ? `${yyyy}${mm}`
        : draft.dateFormat === 'YYYYMMDD'
          ? `${yyyy}${mm}${dd}`
          : '';
  return datePart
    ? `${draft.prefix}${draft.separator}${datePart}${draft.separator}${numPart}`
    : `${draft.prefix}${draft.separator}${numPart}`;
}

export const NumberSequencesCard: React.FC<NumberSequencesCardProps> = ({ canManage }) => {
  const { t } = useTranslation('admin');
  const sequencesQuery = useNumberSequencesQuery();
  const updateMutation = useUpdateNumberSequenceMutation();

  const [editing, setEditing] = useState<NumberSequenceView | null>(null);
  const [draft, setDraft] = useState<SequenceDraft>({
    name: '',
    prefix: '',
    separator: '-',
    dateFormat: 'YYYYMM',
    resetPeriod: 'monthly',
    padLength: 4,
    nextStartValue: 1,
    isActive: true,
  });
  const [dialogError, setDialogError] = useState('');
  const [feedback, setFeedback] = useState<{ type: 'success' | 'error'; text: string } | null>(null);

  const openEdit = (seq: NumberSequenceView) => {
    setEditing(seq);
    setDraft({
      name: seq.name,
      prefix: seq.prefix,
      separator: seq.separator,
      dateFormat: seq.date_format,
      resetPeriod: seq.reset_period,
      padLength: seq.pad_length,
      nextStartValue: seq.next_start_value,
      isActive: seq.is_active,
    });
    setDialogError('');
  };

  const livePreview = useMemo(
    () => (editing ? previewFormat(draft, editing.current_counter) : ''),
    [editing, draft],
  );

  const handleSave = async () => {
    if (!editing) return;
    setDialogError('');
    try {
      await updateMutation.mutateAsync({
        seqCode: editing.seq_code,
        input: {
          name: draft.name,
          prefix: draft.prefix,
          separator: draft.separator,
          date_format: draft.dateFormat,
          reset_period: draft.resetPeriod,
          pad_length: draft.padLength,
          next_start_value: draft.nextStartValue,
          is_active: draft.isActive,
        },
      });
      setEditing(null);
      setFeedback({ type: 'success', text: t('settings.sequences.savedSuccess') });
    } catch (err) {
      setDialogError(errorMessage(err, t('settings.sequences.saveFailed')));
    }
  };

  const resetLabel = (period: string) => {
    switch (period) {
      case 'never':
        return t('settings.sequences.resetNever');
      case 'yearly':
        return t('settings.sequences.resetYearly');
      case 'monthly':
        return t('settings.sequences.resetMonthly');
      case 'daily':
        return t('settings.sequences.resetDaily');
      default:
        return period;
    }
  };

  const sequences = sequencesQuery.data ?? [];

  return (
    <Card>
      <CardContent>
        <Stack direction="row" spacing={1} sx={{ alignItems: 'center', mb: 0.5 }}>
          <NumbersIcon color="primary" />
          <Typography variant="h6" component="h2">
            {t('settings.sequences.title')}
          </Typography>
        </Stack>
        <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
          {t('settings.sequences.subtitle')}
        </Typography>

        {feedback && (
          <Alert severity={feedback.type} sx={{ mb: 2 }} onClose={() => setFeedback(null)}>
            {feedback.text}
          </Alert>
        )}

        {!canManage && (
          <Alert severity="info" sx={{ mb: 2 }}>
            {t('settings.sequences.manageHint')}
          </Alert>
        )}

        {sequencesQuery.isLoading ? (
          <Box sx={{ py: 4, textAlign: 'center' }}>
            <LogoLoader variant="inline" />
          </Box>
        ) : sequences.length === 0 ? (
          <Typography variant="body2" color="text.secondary" sx={{ py: 3 }}>
            {t('settings.sequences.empty')}
          </Typography>
        ) : (
          <Box sx={{ overflowX: 'auto' }}>
            <Table size="small">
              <TableHead>
                <TableRow>
                  <TableCell>{t('settings.sequences.colCode')}</TableCell>
                  <TableCell>{t('settings.sequences.colName')}</TableCell>
                  <TableCell>{t('settings.sequences.colResetPeriod')}</TableCell>
                  <TableCell>{t('settings.sequences.colCurrentCounter')}</TableCell>
                  <TableCell>{t('settings.sequences.colNextSample')}</TableCell>
                  <TableCell>{t('settings.sequences.colStatus')}</TableCell>
                  <TableCell align="right">{t('settings.sequences.colActions')}</TableCell>
                </TableRow>
              </TableHead>
              <TableBody>
                {sequences.map((seq) => (
                  <TableRow key={seq.seq_code} hover>
                    <TableCell>
                      <Typography variant="body2" sx={{ fontWeight: 600 }}>
                        {seq.seq_code}
                      </Typography>
                    </TableCell>
                    <TableCell>{seq.name}</TableCell>
                    <TableCell>{resetLabel(seq.reset_period)}</TableCell>
                    <TableCell>
                      <Typography variant="body2">
                        {seq.current_counter} ({seq.current_period_key})
                      </Typography>
                    </TableCell>
                    <TableCell>
                      <Chip label={seq.sample_next} size="small" color="primary" variant="outlined" />
                    </TableCell>
                    <TableCell>
                      <Chip
                        size="small"
                        label={
                          seq.is_active
                            ? t('settings.sequences.activeStatus')
                            : t('settings.sequences.inactiveStatus')
                        }
                        color={seq.is_active ? 'success' : 'default'}
                      />
                    </TableCell>
                    <TableCell align="right">
                      <Tooltip title={t('settings.sequences.editAction')}>
                        <span>
                          <IconButton
                            size="small"
                            disabled={!canManage}
                            onClick={() => openEdit(seq)}
                            aria-label={`${t('settings.sequences.editAction')} ${seq.seq_code}`}
                          >
                            <EditIcon fontSize="small" />
                          </IconButton>
                        </span>
                      </Tooltip>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Box>
        )}

        <Dialog open={Boolean(editing)} onClose={() => setEditing(null)} maxWidth="sm" fullWidth>
          <DialogTitle>
            {editing ? t('settings.sequences.editDialogTitle', { code: editing.seq_code }) : ''}
          </DialogTitle>
          <DialogContent dividers>
            {dialogError && (
              <Alert severity="error" sx={{ mb: 2 }}>
                {dialogError}
              </Alert>
            )}
            <Grid container spacing={2} sx={{ mt: 0 }}>
              <Grid size={{ xs: 12 }}>
                <TextField
                  fullWidth
                  size="small"
                  label={t('settings.sequences.fieldName')}
                  value={draft.name}
                  onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  size="small"
                  label={t('settings.sequences.fieldPrefix')}
                  value={draft.prefix}
                  onChange={(e) => setDraft({ ...draft, prefix: e.target.value })}
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  size="small"
                  label={t('settings.sequences.fieldSeparator')}
                  value={draft.separator}
                  onChange={(e) => setDraft({ ...draft, separator: e.target.value })}
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <FormControl fullWidth size="small">
                  <InputLabel id="seq-date-format-label">
                    {t('settings.sequences.fieldDateFormat')}
                  </InputLabel>
                  <Select
                    labelId="seq-date-format-label"
                    label={t('settings.sequences.fieldDateFormat')}
                    value={draft.dateFormat}
                    onChange={(e) => setDraft({ ...draft, dateFormat: String(e.target.value) })}
                  >
                    <MenuItem value="">{t('settings.sequences.dateFormatNone')}</MenuItem>
                    <MenuItem value="YYYY">{t('settings.sequences.dateFormatYear')}</MenuItem>
                    <MenuItem value="YYYYMM">{t('settings.sequences.dateFormatYearMonth')}</MenuItem>
                    <MenuItem value="YYYYMMDD">{t('settings.sequences.dateFormatFull')}</MenuItem>
                  </Select>
                </FormControl>
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <FormControl fullWidth size="small">
                  <InputLabel id="seq-reset-period-label">
                    {t('settings.sequences.fieldResetPeriod')}
                  </InputLabel>
                  <Select
                    labelId="seq-reset-period-label"
                    label={t('settings.sequences.fieldResetPeriod')}
                    value={draft.resetPeriod}
                    onChange={(e) => setDraft({ ...draft, resetPeriod: String(e.target.value) })}
                  >
                    <MenuItem value="never">{t('settings.sequences.resetNever')}</MenuItem>
                    <MenuItem value="yearly">{t('settings.sequences.resetYearly')}</MenuItem>
                    <MenuItem value="monthly">{t('settings.sequences.resetMonthly')}</MenuItem>
                    <MenuItem value="daily">{t('settings.sequences.resetDaily')}</MenuItem>
                  </Select>
                </FormControl>
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  size="small"
                  type="number"
                  label={t('settings.sequences.fieldPadLength')}
                  value={draft.padLength}
                  slotProps={{ htmlInput: { min: 1, max: 12 } }}
                  onChange={(e) =>
                    setDraft({ ...draft, padLength: Math.max(1, parseInt(e.target.value, 10) || 1) })
                  }
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  size="small"
                  type="number"
                  label={t('settings.sequences.fieldNextStart')}
                  value={draft.nextStartValue}
                  slotProps={{ htmlInput: { min: 1 } }}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      nextStartValue: Math.max(1, parseInt(e.target.value, 10) || 1),
                    })
                  }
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
                  label={t('settings.sequences.activeToggle')}
                />
              </Grid>
              <Grid size={{ xs: 12 }}>
                <Alert severity="info">
                  <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
                    <Typography variant="body2">{t('settings.sequences.previewLabel')}</Typography>
                    <Chip label={livePreview} size="small" color="primary" />
                  </Stack>
                </Alert>
              </Grid>
            </Grid>
          </DialogContent>
          <DialogActions>
            <Button onClick={() => setEditing(null)}>{t('common:actions.cancel')}</Button>
            <Button
              variant="contained"
              onClick={handleSave}
              disabled={updateMutation.isPending}
            >
              {t('common:actions.save')}
            </Button>
          </DialogActions>
        </Dialog>
      </CardContent>
    </Card>
  );
};

export default NumberSequencesCard;
