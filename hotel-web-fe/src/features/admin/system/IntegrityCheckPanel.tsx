import React, { useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  Chip,
  CircularProgress,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  List,
  ListItem,
  ListItemText,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableRow,
  Typography,
} from '@mui/material';
import AutoFixHighIcon from '@mui/icons-material/AutoFixHigh';
import FactCheckIcon from '@mui/icons-material/FactCheck';

import { useIntegrityCheck, useReconcileIntegrity } from './hooks';
import type { IntegrityOverallStatus, IntegritySeverity, ReconcileResponse } from './types';
import { useTranslation } from '../../../i18n';
import { formatNumber } from '../../../i18n/format';
import { errorMessage } from '../../../utils/errorMessage';

function statusColor(status: IntegrityOverallStatus): 'success' | 'warning' | 'error' {
  if (status === 'critical') return 'error';
  if (status === 'warning') return 'warning';
  return 'success';
}

function severityColor(severity: IntegritySeverity): 'success' | 'warning' | 'error' {
  if (severity === 'critical') return 'error';
  if (severity === 'warning') return 'warning';
  return 'success';
}

export const IntegrityCheckPanel: React.FC = () => {
  const { t } = useTranslation('admin');
  const report = useIntegrityCheck();
  const reconcileMutation = useReconcileIntegrity();
  const [dryRunPreview, setDryRunPreview] = useState<ReconcileResponse | null>(null);
  const [feedback, setFeedback] = useState<{
    severity: 'success' | 'error' | 'info';
    message: string;
  } | null>(null);

  const hasAutoHealableDrift =
    report.data?.checks.some((c) => c.auto_healable && c.drift_count > 0) ?? false;

  const handlePreviewAutoHeal = async () => {
    setFeedback(null);
    try {
      const preview = await reconcileMutation.mutateAsync({ dry_run: true });
      setDryRunPreview(preview);
    } catch (err) {
      setFeedback({
        severity: 'error',
        message: errorMessage(err, t('systemHealth.integrity.reconcileError')),
      });
    }
  };

  const handleConfirmAutoHeal = async () => {
    try {
      const result = await reconcileMutation.mutateAsync({ dry_run: false });
      const totalHealed = result.results.reduce((sum, item) => sum + item.healed_count, 0);
      setDryRunPreview(null);
      setFeedback({
        severity: 'success',
        message: t('systemHealth.integrity.reconcileSuccess', {
          count: formatNumber(totalHealed),
        }),
      });
    } catch (err) {
      setDryRunPreview(null);
      setFeedback({
        severity: 'error',
        message: errorMessage(err, t('systemHealth.integrity.reconcileError')),
      });
    }
  };

  const statusLabel = (status: IntegrityOverallStatus): string => {
    if (status === 'critical') return t('systemHealth.integrity.statusCritical');
    if (status === 'warning') return t('systemHealth.integrity.statusWarning');
    return t('systemHealth.integrity.statusHealthy');
  };

  return (
    <Card variant="outlined" sx={{ mb: 3 }}>
      <CardContent>
        <Box
          sx={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 1.5,
            mb: 1.5,
          }}
        >
          <Box>
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 0.5 }}>
              <FactCheckIcon fontSize="small" color="primary" />
              <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
                {t('systemHealth.integrity.title')}
              </Typography>
              {report.data && (
                <Chip
                  size="small"
                  color={statusColor(report.data.overall_status)}
                  label={statusLabel(report.data.overall_status)}
                />
              )}
            </Box>
            <Typography variant="body2" color="text.secondary">
              {t('systemHealth.integrity.subtitle')}
            </Typography>
          </Box>

          <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
            <Button
              variant="outlined"
              size="small"
              disabled={report.isFetching}
              onClick={() => {
                setFeedback(null);
                void report.refetch();
              }}
              startIcon={report.isFetching ? <CircularProgress size={14} /> : undefined}
            >
              {report.isFetching
                ? t('systemHealth.integrity.scanning')
                : t('systemHealth.integrity.runScan')}
            </Button>
            <Button
              variant="contained"
              size="small"
              color="warning"
              startIcon={<AutoFixHighIcon />}
              disabled={!hasAutoHealableDrift || reconcileMutation.isPending}
              onClick={() => {
                void handlePreviewAutoHeal();
              }}
            >
              {reconcileMutation.isPending
                ? t('systemHealth.integrity.reconciling')
                : t('systemHealth.integrity.autoHeal')}
            </Button>
          </Box>
        </Box>

        {feedback && (
          <Alert severity={feedback.severity} sx={{ mb: 1.5 }}>
            {feedback.message}
          </Alert>
        )}

        {report.isError && (
          <Alert severity="error" sx={{ mb: 1.5 }}>
            {t('systemHealth.integrity.loadError')}
          </Alert>
        )}

        {report.isPending && !report.data ? (
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, py: 2 }}>
            <CircularProgress size={18} />
            <Typography variant="body2" color="text.secondary">
              {t('systemHealth.integrity.scanning')}
            </Typography>
          </Box>
        ) : (
          report.data && (
            <>
              <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 1 }}>
                {t('systemHealth.integrity.summaryLine', {
                  total: formatNumber(report.data.total_checks),
                  failing: formatNumber(report.data.failing_checks),
                  drifts: formatNumber(report.data.total_drift_items),
                })}
              </Typography>
              <TableContainer>
                <Table size="small" aria-label={t('systemHealth.integrity.tableAria')}>
                  <TableHead>
                    <TableRow>
                      <TableCell>{t('systemHealth.integrity.colCheck')}</TableCell>
                      <TableCell>{t('systemHealth.integrity.colCategory')}</TableCell>
                      <TableCell>{t('systemHealth.integrity.colStatus')}</TableCell>
                      <TableCell align="right">{t('systemHealth.integrity.colDriftCount')}</TableCell>
                      <TableCell>{t('systemHealth.integrity.colMode')}</TableCell>
                      <TableCell>{t('systemHealth.integrity.colSummary')}</TableCell>
                    </TableRow>
                  </TableHead>
                  <TableBody>
                    {report.data.checks.map((check) => (
                      <TableRow key={check.id}>
                        <TableCell>
                          <Typography variant="body2" sx={{ fontWeight: 600 }}>
                            {check.title}
                          </Typography>
                        </TableCell>
                        <TableCell>
                          <Typography variant="caption" color="text.secondary">
                            {check.category}
                          </Typography>
                        </TableCell>
                        <TableCell>
                          <Chip
                            size="small"
                            color={severityColor(check.severity)}
                            label={check.severity}
                          />
                        </TableCell>
                        <TableCell align="right">{formatNumber(check.drift_count)}</TableCell>
                        <TableCell>
                          <Chip
                            size="small"
                            variant="outlined"
                            color={check.auto_healable ? 'primary' : 'default'}
                            label={
                              check.auto_healable
                                ? t('systemHealth.integrity.modeAutoHeal')
                                : t('systemHealth.integrity.modeManual')
                            }
                          />
                        </TableCell>
                        <TableCell>
                          <Typography variant="body2" color="text.secondary">
                            {check.summary}
                          </Typography>
                          {check.sample_ids.length > 0 && (
                            <Typography variant="caption" color="text.secondary">
                              {t('systemHealth.integrity.sampleIds', {
                                ids: check.sample_ids.join(', '),
                              })}
                            </Typography>
                          )}
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </TableContainer>
            </>
          )
        )}
      </CardContent>

      <Dialog
        open={dryRunPreview !== null}
        onClose={() => setDryRunPreview(null)}
        maxWidth="sm"
        fullWidth
      >
        <DialogTitle>{t('systemHealth.integrity.dialogTitle')}</DialogTitle>
        <DialogContent dividers>
          <Typography variant="body2" color="text.secondary" sx={{ mb: 1.5 }}>
            {t('systemHealth.integrity.dialogBody')}
          </Typography>
          <List dense>
            {dryRunPreview?.results.map((item) => (
              <ListItem key={item.check_id} disableGutters>
                <ListItemText
                  primary={item.check_id}
                  secondary={item.notes}
                />
              </ListItem>
            ))}
          </List>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDryRunPreview(null)}>
            {t('common:actions.cancel')}
          </Button>
          <Button
            variant="contained"
            color="warning"
            disabled={reconcileMutation.isPending}
            onClick={() => {
              void handleConfirmAutoHeal();
            }}
          >
            {t('systemHealth.integrity.confirmHeal')}
          </Button>
        </DialogActions>
      </Dialog>
    </Card>
  );
};
