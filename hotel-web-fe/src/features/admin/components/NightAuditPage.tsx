import React, { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { errorMessage } from '../../../utils';
import {
  Box,
  Typography,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TablePagination,
  TableRow,
  Paper,
  Card,
  CardContent,
  Checkbox,
  Chip,
  Button,
  TextField,
  CircularProgress,
  FormControlLabel,
  Grid,
  Alert,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  Tabs,
  Tab,
  IconButton,
  Collapse,
} from '@mui/material';
import {
  PlayArrow as RunIcon,
  Refresh as RefreshIcon,
  Warning as WarningIcon,
  CheckCircle as CheckIcon,
  KeyboardArrowDown as ExpandMoreIcon,
  KeyboardArrowUp as ExpandLessIcon,
  AccessTime as TimeIcon,
  Person as PersonIcon,
} from '@mui/icons-material';
import { NightAuditRun, AuditDetailsResponse, NightAuditService } from '../../../api';
import { sumMoneyFast } from '../../../wasm/pricingClient';
import { channelAbbreviation, PendingPreviewView, CompletedReportView } from './NightAuditReportViews';
import NightAuditPagePreflightCard from './NightAuditPagePreflightCard';
import { TabPanel, getTabA11yProps } from '../../../components/common/TabPanel';
import { LogoLoader } from '../../../components';
import PageHeader from '../../../components/common/PageHeader';
import { formatLocalDate } from '../../../utils/date';
import { dateFormatter } from '../../../i18n/format';
import { formatHotelDate, formatHotelDateTime } from '../../../utils/date';
import { statusLabel } from '../../../i18n/statusLabel';
import { useTranslation } from '../../../i18n/useTranslation';
import { getActiveLocale, translateFor } from '../../../i18n';
import {
  downloadPdfBlob,
  renderTableReportPdf,
  type PdfSectionSpec,
} from '../../../wasm/pdfClient';
import { downloadCsvBlob, exportSafeCsvBytes } from '../../../wasm/csvClient';
import { useAuth } from '../../../auth/AuthContext';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import {
  useNightAuditDetailsFetcher,
  useNightAuditPreview,
  useNightAuditRuns,
  useRunNightAudit,
} from '../hooks/useNightAuditQueries';

/** An audit's business day as the run endpoint takes it (`YYYY-MM-DD`). */
import { csvCell } from '../../../utils/csv';
export { csvCell };

const auditDay = (date: string) => date.split('T')[0];

const NightAuditPage: React.FC = () => {
  const { t } = useTranslation('nightAudit');
  const { hasPermission } = useAuth();
  // The run endpoint's own gate (POST /night-audit/run). Everyone who can open
  // this page can read previews and reports; only these staff get the controls.
  const canRun = hasPermission('night_audit:execute');
  const isPhone = useIsPhone();
  const runAtFormatter = dateFormatter({ dateStyle: 'medium', timeStyle: 'short' });
  const historyDateFormatter = dateFormatter({
    weekday: 'short',
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  });
  const monthFormatter = dateFormatter({ month: 'long' });
  const confirmDateFormatter = dateFormatter({ dateStyle: 'long' });
  // State
  const [tabValue, setTabValue] = useState(0);
  const [auditDate, setAuditDate] = useState(() => formatLocalDate());
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);
  
  // Filter state for audit history
  const [historyYear, setHistoryYear] = useState(() => new Date().getFullYear());
  const [historyMonth, setHistoryMonth] = useState(() => new Date().getMonth() + 1);
  const [historyPage, setHistoryPage] = useState(0);
  const [historyPageSize, setHistoryPageSize] = useState(25);

  const preflightQuery = useQuery({
    queryKey: ['night-audit', 'preflight', auditDate],
    queryFn: () => NightAuditService.getPreflight(auditDate),
    enabled: Boolean(auditDate),
  });
  const previewQuery = useNightAuditPreview(auditDate);
  const historyQuery = useNightAuditRuns({
    page: historyPage + 1,
    pageSize: historyPageSize,
    year: historyYear,
    month: historyMonth,
  });
  const runAuditMutation = useRunNightAudit();
  const fetchAuditDetails = useNightAuditDetailsFetcher();
  const preview = previewQuery.data ?? null;
  const auditHistory = historyQuery.data?.data ?? [];
  const historyTotal = historyQuery.data?.total ?? 0;
  const loading = previewQuery.isPending || previewQuery.isFetching;
  const historyLoading = historyQuery.isPending;
  const running = runAuditMutation.isPending;
  const queryError = previewQuery.error || historyQuery.error;
  const effectiveError = error || (queryError instanceof Error ? queryError.message : null);

  // Confirmation & force-rerun dialogs
  const [confirmDialogOpen, setConfirmDialogOpen] = useState(false);
  const [auditNotes, setAuditNotes] = useState('');
  const [sweepNoShows, setSweepNoShows] = useState(false);
  const [rerunDialogDate, setRerunDialogDate] = useState<string | null>(null);
  const [forceReason, setForceReason] = useState('');
  const [rerunNotes, setRerunNotes] = useState('');
  const [rerunSweepNoShows, setRerunSweepNoShows] = useState(false);

  // Expanded rows in history
  const [expandedRows, setExpandedRows] = useState<Set<number>>(new Set());

  // Audit details for journal sections (fetched when needed)
  const [auditDetails, setAuditDetails] = useState<Record<number, AuditDetailsResponse>>({});
  const [detailsLoading, setDetailsLoading] = useState<Set<number>>(new Set());

  const toggleRowExpansion = async (auditId: number) => {
    const isExpanding = !expandedRows.has(auditId);

    setExpandedRows(prev => {
      const newSet = new Set(prev);
      if (newSet.has(auditId)) {
        newSet.delete(auditId);
      } else {
        newSet.add(auditId);
      }
      return newSet;
    });

    // Fetch audit details if expanding and not already loaded
    if (isExpanding && !auditDetails[auditId] && !detailsLoading.has(auditId)) {
      setDetailsLoading(prev => new Set(prev).add(auditId));
      try {
        const details = await fetchAuditDetails(auditId);
        setAuditDetails(prev => ({ ...prev, [auditId]: details }));
      } catch (err) {
        console.error('Failed to fetch audit details:', err);
      } finally {
        setDetailsLoading(prev => {
          const newSet = new Set(prev);
          newSet.delete(auditId);
          return newSet;
        });
      }
    }
  };

  // Export single audit to CSV with booking details
  const exportAuditToCSV = async (audit: NightAuditRun) => {
    try {
      // Fetch full audit details including bookings
      const details = await fetchAuditDetails(audit.id);
      const bookings = details.posted_bookings;

      // Build CSV rows off the main thread via formula-safe RFC-4180 WASM serializer
      const rows: Array<Array<string | number>> = [];

      // Header section
      rows.push(['NIGHT AUDIT REPORT']);
      rows.push(['Audit Date', formatHotelDate(audit.audit_date)]);
      rows.push(['Run At', formatHotelDateTime(audit.run_at)]);
      rows.push(['Run By', audit.run_by_username || t('history.system')]);
      rows.push(['Status', audit.status]);
      rows.push([]);

      // Summary statistics
      rows.push(['SUMMARY STATISTICS']);
      rows.push(['Bookings Posted', audit.total_bookings_posted]);
      rows.push(['Check-ins', audit.total_checkins]);
      rows.push(['Check-outs', audit.total_checkouts]);
      rows.push(['Occupancy Rate', `${Number(audit.occupancy_rate).toFixed(1)}%`]);
      if (audit.notes) {
        rows.push(['Notes', audit.notes]);
      }
      rows.push([]);

      // Booking details
      rows.push(['POSTED BOOKINGS']);
      rows.push(['Booking #', 'Guest Name', 'Room', 'Room Type', 'Check-in', 'Check-out', 'Nights', 'Status', 'Payment Method', 'Payment Status', 'Channel']);

      bookings.forEach(booking => {
        rows.push([
          booking.booking_number,
          booking.guest_name,
          booking.room_number,
          booking.room_type,
          formatHotelDate(booking.check_in_date),
          formatHotelDate(booking.check_out_date),
          booking.nights,
          booking.status,
          booking.payment_method || 'N/A',
          booking.payment_status || 'N/A',
          booking.source || 'N/A'
        ]);
      });

      rows.push([]);
      rows.push(['Total Bookings', bookings.length]);

      // Journal Sections
      if (details.journal_sections && details.journal_sections.length > 0) {
        rows.push([]);
        rows.push(['JOURNAL ENTRIES']);

        details.journal_sections.forEach(section => {
          rows.push([]);
          rows.push([section.display_name.toUpperCase()]);
          rows.push(['Booking #', 'Room', 'Description', 'Debit', 'Credit']);

          section.entries.forEach(entry => {
            rows.push([
              entry.booking_number,
              entry.room_number,
              entry.description || '',
              Number(entry.debit) > 0 ? Number(entry.debit).toFixed(2) : '',
              Number(entry.credit) > 0 ? Number(entry.credit).toFixed(2) : ''
            ]);
          });

          rows.push([
            'Total',
            '',
            '',
            Number(section.total_debit) > 0 ? Number(section.total_debit).toFixed(2) : '',
            Number(section.total_credit) > 0 ? Number(section.total_credit).toFixed(2) : ''
          ]);
        });

        // Grand totals
        const grandDebit = sumMoneyFast(details.journal_sections.map((s) => s.total_debit)).total;
        const grandCredit = sumMoneyFast(details.journal_sections.map((s) => s.total_credit)).total;
        rows.push([]);
        rows.push(['GRAND TOTAL', '', '', grandDebit.toFixed(2), grandCredit.toFixed(2)]);

        // Guest Ledger summary (mirrors PDF page 2)
        rows.push([]);
        rows.push(['GUEST LEDGER']);
        rows.push(['Account', 'Debits', 'Credits']);
        details.journal_sections.forEach(section => {
          rows.push([
            section.display_name,
            Number(section.total_debit) > 0 ? Number(section.total_debit).toFixed(2) : '',
            Number(section.total_credit) > 0 ? Number(section.total_credit).toFixed(2) : ''
          ]);
        });
        rows.push(['Total', grandDebit.toFixed(2), grandCredit.toFixed(2)]);
      }

      // Room Sold Detail by Date (mirrors PDF page 2)
      if (bookings.length > 0) {
        rows.push([]);
        rows.push(['ROOM SOLD DETAIL BY DATE']);
        rows.push(['Room', 'Type', 'Guest Name']);
        bookings.forEach(b => {
          const abbr = channelAbbreviation(b);
          const guestName = abbr ? `${b.guest_name} (${abbr})` : b.guest_name;
          rows.push([
            b.room_number,
            b.room_type_code || b.room_type || '',
            guestName
          ]);
        });
        rows.push(['Total Room Sold', bookings.length, '']);
      }

      const csvBytes = await exportSafeCsvBytes(rows, { includeBom: true });
      downloadCsvBlob(csvBytes, `night_audit_${audit.audit_date}.csv`);
    } catch (err) {
      console.error('Failed to export audit to CSV:', err);
      setError(t('errors.exportCsv'));
    }
  };

  // Export single audit to PDF matching the night audit report format
  const exportAuditToPDF = async (audit: NightAuditRun) => {
    try {
      const details = await fetchAuditDetails(audit.id);
      const bookings = details.posted_bookings;
      const sections = details.journal_sections || [];
      const locale = getActiveLocale();
      const pdfT = (key: string, vars?: Record<string, string | number>) =>
        translateFor(locale, `nightAudit:pdf.${key}`, vars);

      const dateParts = audit.audit_date.split('-');
      const auditDateFormatted = `${dateParts[2]}.${dateParts[1]}.${dateParts[0]}`;
      const taxSection = sections.find((s) => s.entry_type === 'service_tax');
      const fmtDate = (d: string) => {
        const p = d.split('-');
        return `${p[2]}.${p[1]}.${p[0]}`;
      };

      const pdfSections: PdfSectionSpec[] = [];

      for (const section of sections) {
        if (section.entry_type === 'room_charge') {
          const rows: string[][] = section.entries.map((entry) => {
            const taxEntry = taxSection?.entries.find((e) => e.room_number === entry.room_number);
            const booking = bookings.find((b) => b.room_number === entry.room_number);
            return [
              pdfT('roomCharge'),
              entry.room_number,
              booking ? fmtDate(booking.check_in_date) : '',
              booking ? fmtDate(booking.check_out_date) : '',
              Number(entry.credit).toFixed(2),
              taxEntry ? Number(taxEntry.credit).toFixed(2) : '',
            ];
          });
          rows.push([
            '',
            '',
            '',
            '',
            pdfT('totals', { amount: Number(section.total_credit).toFixed(2) }),
            pdfT('totals', { amount: taxSection ? Number(taxSection.total_credit).toFixed(2) : '' }),
          ]);
          pdfSections.push({
            show_head: true,
            head: [
              translateFor(locale, 'nightAudit:journal.colDescription'),
              translateFor(locale, 'nightAudit:journal.colRoom'),
              pdfT('colCheckIn'),
              pdfT('colCheckOut'),
              pdfT('colCredit'),
              pdfT('colServiceTax'),
            ],
            body: rows,
            font_size: 8,
            cell_padding_mm: 2,
            columns: [
              { width_mm: 35 },
              { width_mm: 20, align: 'center', bold: true },
              { width_mm: 28, align: 'center' },
              { width_mm: 28, align: 'center' },
              { width_mm: 30, align: 'right' },
              { width_mm: 30, align: 'right' },
            ],
          });
          continue;
        }

        if (section.entry_type === 'service_tax') continue;

        const isCreditSideSection = [
          'extra_bed_charge',
          'extra_bed_tax',
          'tourism_tax',
          'deposit_refund',
        ].includes(section.entry_type);

        const rows: string[][] = section.entries.map((entry) => {
          const amount = isCreditSideSection ? Number(entry.credit) : Number(entry.debit);
          return [
            section.display_name,
            amount > 0 ? amount.toFixed(2) : '',
            entry.room_number,
          ];
        });
        const total = isCreditSideSection ? Number(section.total_credit) : Number(section.total_debit);
        rows.push(['', pdfT('totals', { amount: total.toFixed(2) }), '']);

        pdfSections.push({
          show_head: false,
          body: rows,
          font_size: 8,
          cell_padding_mm: 2,
          columns: [
            { width_mm: 60 },
            { width_mm: 55, align: 'right', bold: true },
            { width_mm: 35, align: 'right', bold: true },
          ],
        });
      }

      // Page 2: General Journal + Room Sold Detail
      let journalTotalDebit = 0;
      let journalTotalCredit = 0;
      const journalRows: string[][] = sections.map((section) => {
        const debitVal = Number(section.total_debit);
        const creditVal = Number(section.total_credit);
        journalTotalDebit += debitVal;
        journalTotalCredit += creditVal;
        return [
          section.display_name,
          debitVal > 0 ? debitVal.toFixed(2) : '',
          creditVal > 0 ? creditVal.toFixed(2) : '',
        ];
      });

      pdfSections.push({
        heading: translateFor(locale, 'nightAudit:ledger.title'),
        heading_size: 13,
        page_break_before: true,
        show_head: true,
        head: [
          translateFor(locale, 'nightAudit:ledger.colAccount'),
          translateFor(locale, 'nightAudit:ledger.colDebits'),
          translateFor(locale, 'nightAudit:ledger.colCredits'),
        ],
        body: journalRows,
        foot: [
          translateFor(locale, 'nightAudit:journal.total'),
          journalTotalDebit.toFixed(2),
          journalTotalCredit.toFixed(2),
        ],
        foot_fill: [240, 240, 240],
        font_size: 9,
        cell_padding_mm: 2.5,
        columns: [
          { width_mm: 70, bold: true },
          { width_mm: 45, align: 'right', bold: true },
          { width_mm: 45, align: 'right', bold: true },
        ],
      });

      const roomSoldRows: string[][] = bookings.map((b) => {
        const abbr = channelAbbreviation(b);
        return [
          b.room_number,
          b.room_type_code || b.room_type || '',
          abbr ? `${b.guest_name} (${abbr})` : b.guest_name,
        ];
      });
      roomSoldRows.push([
        translateFor(locale, 'nightAudit:roomSold.totalRow'),
        bookings.length.toString(),
        '',
      ]);

      pdfSections.push({
        heading: translateFor(locale, 'nightAudit:roomSold.title'),
        heading_size: 13,
        show_head: true,
        head: [
          translateFor(locale, 'nightAudit:roomSold.colRoom'),
          translateFor(locale, 'nightAudit:roomSold.colType'),
          translateFor(locale, 'nightAudit:roomSold.colGuest'),
        ],
        body: roomSoldRows,
        font_size: 9,
        cell_padding_mm: 2.5,
        columns: [
          { width_mm: 35, align: 'center', bold: true },
          { width_mm: 35, align: 'center' },
          {},
        ],
      });

      const pdfBytes = await renderTableReportPdf(
        {
          orientation: 'portrait',
          margin_mm: 14,
          title: pdfT('reportTitle'),
          title_align: 'center',
          title_size: 16,
          subtitle_lines: [
            { text: pdfT('auditDate', { date: auditDateFormatted }), size: 11, bold: true, align: 'center' },
          ],
          sections: pdfSections,
          footer_template: pdfT('footer', {
            time: formatHotelDateTime(new Date(), '-', locale),
            page: '{page}',
            total: '{total}',
          }),
        },
        locale,
      );

      downloadPdfBlob(pdfBytes, `night_audit_${audit.audit_date}.pdf`);
    } catch (err) {
      console.error('Failed to export audit to PDF:', err);
      setError(t('errors.exportPdf', { message: errorMessage(err, t('errors:status.requestFailed')) }));
    }
  };

  const fetchPreview = async () => {
    setError(null);
    await Promise.all([previewQuery.refetch(), preflightQuery.refetch()]);
  };

  const fetchHistory = async () => {
    await historyQuery.refetch();
  };

  // Run night audit
  const handleRunAudit = async (
    force: boolean = false,
    date: string = auditDate,
    options?: { notes?: string; forceReason?: string; sweepNoShows?: boolean },
  ) => {
    try {
      setError(null);
      setConfirmDialogOpen(false);
      setRerunDialogDate(null);

      const response = await runAuditMutation.mutateAsync({
        audit_date: date,
        notes: (options?.notes ?? auditNotes) || undefined,
        force,
        force_reason: force ? (options?.forceReason ?? forceReason).trim() || undefined : undefined,
        sweep_no_shows: options?.sweepNoShows ?? sweepNoShows,
      });

      setSuccess(force ? t('rerun.success') : response.message);
      setAuditNotes('');
      setSweepNoShows(false);
      setForceReason('');
      setRerunNotes('');
      setRerunSweepNoShows(false);

      // Refresh data
      await Promise.all([fetchPreview(), fetchHistory()]);

      // Auto-load journal details for the newly run audit so journal sections are immediately visible
      const newAuditId = response.audit_run.id;
      try {
        const details = await fetchAuditDetails(newAuditId);
        setAuditDetails(prev => ({ ...prev, [newAuditId]: details }));
      } catch (detailErr) {
        console.error('Failed to auto-load audit details:', detailErr);
      }
    } catch (err) {
      setError(errorMessage(err, t('errors.run')));
    }
  };

  // Open the force-rerun dialog so the operator supplies the required force_reason.
  const handleRerunAudit = (date: string) => {
    setForceReason('');
    setRerunNotes('');
    setRerunSweepNoShows(false);
    setRerunDialogDate(date);
  };

  const getStatusChip = (status: string) => {
    switch (status) {
      case 'completed':
        return <Chip label={statusLabel(t, 'night_audit', status)} color="success" size="small" icon={<CheckIcon />} />;
      case 'failed':
        return <Chip label={statusLabel(t, 'night_audit', status)} color="error" size="small" icon={<WarningIcon />} />;
      case 'in_progress':
        return <Chip label={statusLabel(t, 'night_audit', status)} color="warning" size="small" />;
      default:
        return <Chip label={statusLabel(t, 'night_audit', status)} size="small" />;
    }
  };

  return (
    <Box sx={{ p: { xs: 0, sm: 3 } }}>
      {/* Header */}
      <PageHeader
        title={t('title')}
        sx={{ mb: 3 }}
        actions={
          <IconButton onClick={() => { fetchPreview(); fetchHistory(); }} aria-label={t('actions.refresh')}>
            <RefreshIcon />
          </IconButton>
        }
      />
      {/* Alerts */}
      {effectiveError && (
        <Alert severity="error" sx={{ mb: 2 }} onClose={() => setError(null)}>
          {effectiveError}
        </Alert>
      )}
      {success && (
        <Alert severity="success" sx={{ mb: 2 }} onClose={() => setSuccess(null)}>
          {success}
        </Alert>
      )}
      {!canRun && (
        <Alert severity="info" sx={{ mb: 2 }}>
          {t('readOnly')}
        </Alert>
      )}
      {/* Tabs */}
      <Tabs value={tabValue} onChange={(_, v) => setTabValue(v)} sx={{ mb: 2 }} aria-label={t('tabs.aria')}>
        <Tab label={t('tabs.run')} {...getTabA11yProps(0, 'night-audit')} />
        <Tab label={t('tabs.history')} {...getTabA11yProps(1, 'night-audit')} />
      </Tabs>
      {/* Tab 1: Run Audit */}
      <TabPanel value={tabValue} index={0} idPrefix="night-audit" contentSx={{ pt: 2 }}>
        {/* Date Selector */}
        <Card sx={{ mb: 3 }}>
          <CardContent>
            <Grid container spacing={2} sx={{
              alignItems: "center"
            }}>
              <Grid size={{ xs: 12, md: 4 }}>
                <TextField
                  label={t('fields.auditDate')}
                  type="date"
                  value={auditDate}
                  onChange={(e) => setAuditDate(e.target.value)}
                  fullWidth
                  slotProps={{
                    inputLabel: { shrink: true }
                  }}
                />
              </Grid>
              <Grid size={{ xs: 12, md: 4 }}>
                <Button
                  variant="outlined"
                  onClick={fetchPreview}
                  disabled={loading}
                  startIcon={loading ? <CircularProgress size={16} /> : <RefreshIcon />}
                >
                  {t('actions.loadPreview')}
                </Button>
              </Grid>
              <Grid size={{ xs: 12, md: 4 }}>
                {preview?.already_run && (
                  <Chip
                    label={t('status.alreadyCompleted')}
                    color="success"
                    icon={<CheckIcon />}
                  />
                )}
              </Grid>
            </Grid>
          </CardContent>
        </Card>

        <NightAuditPagePreflightCard
          preflight={preflightQuery.data}
          isLoading={preflightQuery.isLoading}
          isError={preflightQuery.isError}
          onRetry={() => void preflightQuery.refetch()}
        />

        {loading ? (
          <LogoLoader variant="page" />
        ) : preview ? (
          preview.already_run ? (
            (() => {
              const completedAudit = auditHistory.find(a => auditDay(a.audit_date) === auditDay(auditDate));
              return completedAudit ? (
                <CompletedReportView
                  audit={completedAudit}
                  details={auditDetails[completedAudit.id]}
                  detailsLoading={detailsLoading.has(completedAudit.id)}
                  running={running}
                  onLoadDetails={async () => {
                    setDetailsLoading(prev => new Set(prev).add(completedAudit.id));
                    try {
                      const details = await fetchAuditDetails(completedAudit.id);
                      setAuditDetails(prev => ({ ...prev, [completedAudit.id]: details }));
                    } catch (err) {
                      console.error('Failed to fetch audit details:', err);
                    } finally {
                      setDetailsLoading(prev => {
                        const newSet = new Set(prev);
                        newSet.delete(completedAudit.id);
                        return newSet;
                      });
                    }
                  }}
                  onExportPDF={() => exportAuditToPDF(completedAudit)}
                  onExportCSV={() => exportAuditToCSV(completedAudit)}
                  onRerun={canRun ? () => handleRerunAudit(auditDate) : undefined}
                />
              ) : (
                <Alert severity="success">{t('status.completedSeeHistory')}</Alert>
              );
            })()
          ) : (
            <PendingPreviewView
              preview={preview}
              auditDate={auditDate}
              running={running}
              onRun={canRun ? () => setConfirmDialogOpen(true) : undefined}
            />
          )
        ) : null}
      </TabPanel>
      {/* Tab 2: Audit History */}
      <TabPanel value={tabValue} index={1} idPrefix="night-audit" contentSx={{ pt: 2 }}>
        {/* Year/Month Filter Controls */}
        <Box sx={{ display: 'flex', gap: 1.5, mb: 2, alignItems: 'center', flexWrap: 'wrap' }}>
          <TextField
            select
            label={t('fields.year')}
            value={historyYear}
            onChange={(e) => {
              setHistoryYear(Number(e.target.value));
              setHistoryPage(0);
            }}
            size="small"
            sx={{ minWidth: 120, flex: { xs: '1 1 120px', sm: '0 0 auto' } }}
            slotProps={{
              select: { native: true }
            }}
          >
            {Array.from({ length: 6 }, (_, i) => {
              const year = new Date().getFullYear() - i;
              return (
                <option key={year} value={year}>
                  {year}
                </option>
              );
            })}
          </TextField>

          <TextField
            select
            label={t('fields.month')}
            value={historyMonth}
            onChange={(e) => {
              setHistoryMonth(Number(e.target.value));
              setHistoryPage(0);
            }}
            size="small"
            sx={{ minWidth: 140, flex: { xs: '1 1 130px', sm: '0 0 auto' } }}
            slotProps={{
              select: { native: true }
            }}
          >
            {Array.from({ length: 12 }, (_, i) => (
              <option key={i + 1} value={i + 1}>
                {monthFormatter.format(new Date(0, i))}
              </option>
            ))}
          </TextField>

          <Typography
            variant="body2"
            sx={{
              color: "text.secondary",
              ml: 'auto'
            }}>
            {t('history.found', { count: historyTotal })}
          </Typography>
        </Box>

        {historyLoading ? (
          <LogoLoader variant="page" />
        ) : auditHistory.length > 0 ? (
          isPhone ? (
          <Paper variant="outlined">
            {auditHistory.map((audit) => {
              const isExpanded = expandedRows.has(audit.id);
              return (
                <Box
                  key={audit.id}
                  sx={{ borderBottom: '1px solid', borderColor: 'divider', '&:last-of-type': { borderBottom: 0 } }}
                >
                  <MobileCardRow
                    title={historyDateFormatter.format(new Date(audit.audit_date + 'T00:00:00'))}
                    subtitle={t('history.runByLine', {
                      runAt: runAtFormatter.format(new Date(audit.run_at)),
                      runBy: audit.run_by_username || t('history.system'),
                    })}
                    meta={t('history.metaLine', {
                      count: audit.total_bookings_posted,
                      pct: Number(audit.occupancy_rate).toFixed(0),
                    })}
                    status={getStatusChip(audit.status)}
                    onClick={() => toggleRowExpansion(audit.id)}
                  />
                  <Collapse in={isExpanded}>
                    <Box sx={{ bgcolor: 'var(--hotel-surface-sunken)', p: { xs: 1, sm: 2 } }}>
                      <CompletedReportView
                        audit={audit}
                        details={auditDetails[audit.id]}
                        detailsLoading={detailsLoading.has(audit.id)}
                        running={running}
                        onLoadDetails={async () => {
                          setDetailsLoading(prev => new Set(prev).add(audit.id));
                          try {
                            const details = await fetchAuditDetails(audit.id);
                            setAuditDetails(prev => ({ ...prev, [audit.id]: details }));
                          } catch (err) {
                            console.error('Failed to fetch audit details:', err);
                          } finally {
                            setDetailsLoading(prev => {
                              const newSet = new Set(prev);
                              newSet.delete(audit.id);
                              return newSet;
                            });
                          }
                        }}
                        onExportPDF={() => exportAuditToPDF(audit)}
                        onExportCSV={() => exportAuditToCSV(audit)}
                        onRerun={canRun ? () => handleRerunAudit(auditDay(audit.audit_date)) : undefined}
                      />
                    </Box>
                  </Collapse>
                </Box>
              );
            })}
            <TablePagination
              component="div"
              count={historyTotal}
              page={historyPage}
              onPageChange={(_, newPage) => setHistoryPage(newPage)}
              rowsPerPage={historyPageSize}
              rowsPerPageOptions={[10, 25, 50, 100]}
              onRowsPerPageChange={(e) => {
                setHistoryPageSize(parseInt(e.target.value, 10));
                setHistoryPage(0);
              }}
              labelRowsPerPage={t('history.perPage')}
            />
          </Paper>
          ) : (
          <TableContainer component={Paper} variant="outlined">
            <Table>
              <TableHead>
                <TableRow sx={{ bgcolor: 'var(--hotel-surface-sunken)' }}>
                  <TableCell sx={{ width: 48 }} />
                  <TableCell sx={{ fontWeight: 600 }}>{t('history.colDate')}</TableCell>
                  <TableCell sx={{ fontWeight: 600 }}>{t('history.colRunAt')}</TableCell>
                  <TableCell sx={{ fontWeight: 600 }}>{t('history.colRunBy')}</TableCell>
                  <TableCell sx={{ fontWeight: 600 }}>{t('history.colStatus')}</TableCell>
                  <TableCell sx={{ fontWeight: 600 }} align="right">{t('history.colBookings')}</TableCell>
                  <TableCell sx={{ fontWeight: 600 }} align="right">{t('history.colOccupancy')}</TableCell>
                </TableRow>
              </TableHead>
              <TableBody>
                {auditHistory.map((audit) => {
                  const isExpanded = expandedRows.has(audit.id);
                  return (
                    <React.Fragment key={audit.id}>
                      <TableRow
                        hover
                        onClick={() => toggleRowExpansion(audit.id)}
                        sx={{ cursor: 'pointer', '& > .MuiTableCell-root': { borderBottom: isExpanded ? 'none' : undefined } }}
                      >
                        <TableCell>
                          <IconButton size="small" aria-label={isExpanded ? t('history.collapseAria') : t('history.expandAria')}>
                            {isExpanded ? <ExpandLessIcon /> : <ExpandMoreIcon />}
                          </IconButton>
                        </TableCell>
                        <TableCell>
                          <Typography variant="body2" sx={{ fontWeight: 600 }}>
                            {historyDateFormatter.format(new Date(audit.audit_date + 'T00:00:00'))}
                          </Typography>
                        </TableCell>
                        <TableCell>
                          <Typography
                            variant="body2"
                            sx={{
                              color: "text.secondary",
                              display: 'flex',
                              alignItems: 'center',
                              gap: 0.5
                            }}>
                            <TimeIcon fontSize="small" />
                            {runAtFormatter.format(new Date(audit.run_at))}
                          </Typography>
                        </TableCell>
                        <TableCell>
                          <Typography
                            variant="body2"
                            sx={{
                              color: "text.secondary",
                              display: 'flex',
                              alignItems: 'center',
                              gap: 0.5
                            }}>
                            <PersonIcon fontSize="small" />
                            {audit.run_by_username || t('history.system')}
                          </Typography>
                        </TableCell>
                        <TableCell>{getStatusChip(audit.status)}</TableCell>
                        <TableCell align="right">{audit.total_bookings_posted}</TableCell>
                        <TableCell align="right">{Number(audit.occupancy_rate).toFixed(0)}%</TableCell>
                      </TableRow>
                      <TableRow>
                        <TableCell colSpan={7} sx={{ py: 0, borderBottom: isExpanded ? undefined : 'none' }}>
                          <Collapse in={isExpanded}>
                            <Box sx={{ bgcolor: 'var(--hotel-surface-sunken)', p: { xs: 1, sm: 2 } }}>
                              <CompletedReportView
                                audit={audit}
                                details={auditDetails[audit.id]}
                                detailsLoading={detailsLoading.has(audit.id)}
                                running={running}
                                onLoadDetails={async () => {
                                  setDetailsLoading(prev => new Set(prev).add(audit.id));
                                  try {
                                    const details = await fetchAuditDetails(audit.id);
                                    setAuditDetails(prev => ({ ...prev, [audit.id]: details }));
                                  } catch (err) {
                                    console.error('Failed to fetch audit details:', err);
                                  } finally {
                                    setDetailsLoading(prev => {
                                      const newSet = new Set(prev);
                                      newSet.delete(audit.id);
                                      return newSet;
                                    });
                                  }
                                }}
                                onExportPDF={() => exportAuditToPDF(audit)}
                                onExportCSV={() => exportAuditToCSV(audit)}
                                onRerun={canRun ? () => handleRerunAudit(auditDay(audit.audit_date)) : undefined}
                              />
                            </Box>
                          </Collapse>
                        </TableCell>
                      </TableRow>
                    </React.Fragment>
                  );
                })}
              </TableBody>
            </Table>
            <TablePagination
              component="div"
              count={historyTotal}
              page={historyPage}
              onPageChange={(_, newPage) => setHistoryPage(newPage)}
              rowsPerPage={historyPageSize}
              rowsPerPageOptions={[10, 25, 50, 100]}
              onRowsPerPageChange={(e) => {
                setHistoryPageSize(parseInt(e.target.value, 10));
                setHistoryPage(0);
              }}
              labelRowsPerPage={t('history.perPage')}
            />
          </TableContainer>
          )
        ) : (
          <Alert severity="info">{t('history.empty')}</Alert>
        )}
      </TabPanel>
      {/* Confirmation Dialog */}
      <Dialog open={confirmDialogOpen} onClose={() => setConfirmDialogOpen(false)} maxWidth="sm" fullWidth fullScreen={isPhone}>
        <DialogTitle>{t('confirm.title')}</DialogTitle>
        <DialogContent>
          <Typography sx={{ mb: 2 }}>
            {t('confirm.intro', {
              date: confirmDateFormatter.format(new Date(auditDate + 'T00:00:00')),
            })}
          </Typography>
          <Alert severity="warning" sx={{ mb: 2 }}>
            {t('confirm.willDo')}
            <ul>
              <li>{t('confirm.markPosted', { count: preview?.total_unposted || 0 })}</li>
              <li>{t('confirm.lockBookings')}</li>
              <li>{t('confirm.recordSnapshot')}</li>
            </ul>
            {t('confirm.cannotUndo')}
          </Alert>
          <TextField
            label={t('fields.notesOptional')}
            multiline
            rows={3}
            value={auditNotes}
            onChange={(e) => setAuditNotes(e.target.value)}
            fullWidth
            placeholder={t('fields.notesPlaceholder')}
            sx={{ mb: 2 }}
          />
          <FormControlLabel
            control={
              <Checkbox
                checked={sweepNoShows}
                onChange={(e) => setSweepNoShows(e.target.checked)}
              />
            }
            label={t('fields.sweepNoShows')}
          />
          <Typography variant="caption" color="text.secondary" sx={{ display: 'block', ml: 4 }}>
            {t('fields.sweepNoShowsHint')}
          </Typography>
        </DialogContent>
        <DialogActions sx={{ pb: 'calc(12px + var(--sab, 0px))' }}>
          <Button onClick={() => setConfirmDialogOpen(false)}>{t('common:actions.cancel')}</Button>
          <Button
            variant="contained"
            color="primary"
            onClick={() => handleRunAudit(false)}
            disabled={running}
            startIcon={running ? <CircularProgress size={16} color="inherit" /> : <RunIcon />}
          >
            {t('actions.runAudit')}
          </Button>
        </DialogActions>
      </Dialog>

      {/* Force Rerun Dialog */}
      <Dialog
        open={rerunDialogDate !== null}
        onClose={() => setRerunDialogDate(null)}
        maxWidth="sm"
        fullWidth
        fullScreen={isPhone}
      >
        <DialogTitle>{t('rerun.title')}</DialogTitle>
        <DialogContent>
          <Alert severity="warning" sx={{ mb: 2 }}>
            {t('rerun.message')}
          </Alert>
          <TextField
            label={t('fields.forceReason')}
            placeholder={t('fields.forceReasonPlaceholder')}
            value={forceReason}
            onChange={(e) => setForceReason(e.target.value)}
            required
            fullWidth
            helperText={t('fields.forceReasonRequired')}
            sx={{ mb: 2 }}
          />
          <TextField
            label={t('fields.notesOptional')}
            multiline
            rows={2}
            value={rerunNotes}
            onChange={(e) => setRerunNotes(e.target.value)}
            fullWidth
            placeholder={t('fields.notesPlaceholder')}
            sx={{ mb: 2 }}
          />
          <FormControlLabel
            control={
              <Checkbox
                checked={rerunSweepNoShows}
                onChange={(e) => setRerunSweepNoShows(e.target.checked)}
              />
            }
            label={t('fields.sweepNoShows')}
          />
        </DialogContent>
        <DialogActions sx={{ pb: 'calc(12px + var(--sab, 0px))' }}>
          <Button onClick={() => setRerunDialogDate(null)}>{t('common:actions.cancel')}</Button>
          <Button
            variant="contained"
            color="warning"
            onClick={() => {
              if (!rerunDialogDate || !forceReason.trim()) return;
              void handleRunAudit(true, rerunDialogDate, {
                notes: rerunNotes,
                forceReason,
                sweepNoShows: rerunSweepNoShows,
              });
            }}
            disabled={running || !forceReason.trim()}
            startIcon={running ? <CircularProgress size={16} color="inherit" /> : <RunIcon />}
          >
            {t('rerun.confirm')}
          </Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
};

export default NightAuditPage;
