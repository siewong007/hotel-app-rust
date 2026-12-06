import { useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  List,
  ListItem,
  ListItemText,
  MenuItem,
  Paper,
  Skeleton,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

import { ActionsMenu } from '../../../components';
import type { ActionMenuItem } from '../../../components';
import EmptyState from '../../../components/common/EmptyState';
import PageHeader from '../../../components/common/PageHeader';
import { DataTable, type ColumnDef } from '../../../components/data-table/DataTable';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { useConfirm } from '../../../components/common/ConfirmProvider';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useAuth } from '../../../auth/AuthContext';
import { formatHotelDate, formatLocalDate } from '../../../utils/date';
import { getHotelSettings } from '../../../utils/hotelSettings';
import { downloadCsvBlob, exportSafeCsvBytes } from '../../../wasm/csvClient';
import { downloadPdfBlob, renderTableReportPdf } from '../../../wasm/pdfClient';
import { SegmentsApi } from '../api';
import { segmentFieldMeta, NO_VALUE_OPS } from '../constants';
import type { SegmentCondition, SegmentSummary } from '../types';
import { SegmentEditorDialog } from '../components/SegmentEditorDialog';
import { useTranslation, type UseTranslationResult } from '../../../i18n';

/** "country is Malaysia · total stays at least 3" — one line per condition. */
const describeCondition = (t: UseTranslationResult['t'], c: SegmentCondition): string => {
  const meta = segmentFieldMeta(c.field);
  const field = meta ? t(meta.labelKey) : c.field;
  const opMeta = meta?.ops.find((o) => o.op === c.op);
  const op = opMeta ? t(opMeta.labelKey) : c.op;
  if (NO_VALUE_OPS.has(c.op)) return `${field} ${op}`;
  const value = Array.isArray(c.value) ? c.value.join(', ') : String(c.value ?? '');
  return `${field} ${op} ${value}`;
};

const describeRules = (t: UseTranslationResult['t'], s: SegmentSummary): string =>
  s.rules.groups
    .map((g) => g.conditions.map((c) => describeCondition(t, c)).join(' · '))
    .join(`  ${t('builder.or')}  `);

const SegmentsPage = () => {
  const { t } = useTranslation('segments');
  const isPhone = useIsPhone();
  const { hasPermission } = useAuth();
  const confirm = useConfirm();
  const queryClient = useQueryClient();
  const canManage = hasPermission('segments:manage');

  const [search, setSearch] = useState('');
  const [activeFilter, setActiveFilter] = useState<'all' | 'active' | 'inactive'>('all');
  const [editor, setEditor] = useState<{ open: boolean; segment: SegmentSummary | null }>({
    open: false,
    segment: null,
  });
  const [previewFor, setPreviewFor] = useState<SegmentSummary | null>(null);
  const [error, setError] = useState<string | null>(null);

  const segments = useQuery({
    queryKey: ['segments', 'list', search, activeFilter],
    queryFn: () =>
      SegmentsApi.list({
        search: search || undefined,
        is_active: activeFilter === 'all' ? undefined : activeFilter === 'active',
        page_size: 50,
      }),
  });

  const preview = useQuery({
    queryKey: ['segments', 'preview', previewFor?.id],
    queryFn: () => SegmentsApi.preview(previewFor!.id),
    enabled: previewFor !== null,
  });

  const toggleActive = useMutation({
    mutationFn: (segment: SegmentSummary) =>
      SegmentsApi.update(segment.id, {
        name: segment.name,
        description: segment.description,
        rules: segment.rules,
        is_active: !segment.is_active,
      }),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ['segments'] }),
    onError: (e) => setError(e instanceof Error ? e.message : t('page.updateFailed')),
  });

  const remove = useMutation({
    mutationFn: (id: number) => SegmentsApi.remove(id),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ['segments'] }),
    onError: (e) => setError(e instanceof Error ? e.message : t('page.deleteFailed')),
  });

  const segmentItems = segments.data?.items ?? [];

  const handleExportCsv = async () => {
    if (segmentItems.length === 0) return;
    const rows: string[][] = [
      [t('common:field.name'), t('page.colRules'), t('page.colMembers'), t('common:field.status')],
      ...segmentItems.map((s) => [
        s.name,
        describeRules(t, s),
        String(s.member_count ?? 0),
        s.is_active ? t('page.filterActive') : t('page.filterInactive'),
      ]),
    ];
    const bytes = await exportSafeCsvBytes(rows, { includeBom: true });
    downloadCsvBlob(bytes, `segments-${formatLocalDate()}.csv`);
  };

  const handleExportPdf = async () => {
    if (segmentItems.length === 0) return;
    const hotelName = getHotelSettings().hotel_name || t('page.title');
    const bytes = await renderTableReportPdf({
      orientation: 'portrait',
      title: t('page.title'),
      subtitle_lines: [{ text: `${hotelName} · ${formatLocalDate()}`, size: 9 }],
      sections: [
        {
          show_head: true,
          head: [t('common:field.name'), t('page.colRules'), t('page.colMembers'), t('common:field.status')],
          body: segmentItems.map((s) => [
            s.name,
            describeRules(t, s),
            String(s.member_count ?? 0),
            s.is_active ? t('page.filterActive') : t('page.filterInactive'),
          ]),
          columns: [
            { width_mm: 40, align: 'left' },
            { align: 'left' },
            { width_mm: 24, align: 'right' },
            { width_mm: 24, align: 'left' },
          ],
        },
      ],
      footer_template: `${hotelName} · {page} / {total}`,
    });
    downloadPdfBlob(bytes, `segments-${formatLocalDate()}.pdf`);
  };

  return (
    <Box>
      <PageHeader
        kicker={t('page.kicker')}
        title={t('page.title')}
        subtitle={t('page.subtitle')}
        actions={
          <Stack direction="row" spacing={1} sx={{ flexWrap: 'wrap' }}>
            {segmentItems.length > 0 && (
              <>
                <Button variant="outlined" size="small" onClick={() => void handleExportCsv()}>
                  {t('common:actions.exportCsv')}
                </Button>
                <Button variant="outlined" size="small" onClick={() => void handleExportPdf()}>
                  {t('common:actions.exportPdf')}
                </Button>
              </>
            )}
            {canManage ? (
              <Button
                variant="contained"
                startIcon={<AddIcon />}
                onClick={() => setEditor({ open: true, segment: null })}
              >
                {t('page.newSegment')}
              </Button>
            ) : null}
          </Stack>
        }
      />
      {error && (
        <Alert severity="error" onClose={() => setError(null)} sx={{ mb: 2 }}>
          {error}
        </Alert>
      )}
      <Paper sx={{ p: { xs: 1.5, sm: 2 } }}>
        <Stack direction={{ xs: 'column', sm: 'row' }} spacing={{ xs: 1.25, sm: 2 }} sx={{ mb: 2 }}>
          <TextField
            size="small"
            fullWidth={isPhone}
            label={t('common:actions.search')}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          <TextField
            select
            size="small"
            fullWidth={isPhone}
            label={t('common:field.status')}
            value={activeFilter}
            onChange={(e) => setActiveFilter(e.target.value as typeof activeFilter)}
            sx={{ minWidth: { xs: 0, sm: 140 } }}
          >
            <MenuItem value="all">{t('page.filterAll')}</MenuItem>
            <MenuItem value="active">{t('page.filterActive')}</MenuItem>
            <MenuItem value="inactive">{t('page.filterInactive')}</MenuItem>
          </TextField>
        </Stack>
        <DataTable
          data={segments.data?.items ?? []}
          loading={segments.isLoading}
          loadingRowCount={5}
          getRowId={(s) => String(s.id)}
          tableProps={{ size: 'small' }}
          containerProps={{ component: Box, sx: { overflowX: 'auto', borderRadius: 0 } }}
          getRowProps={() => ({ hover: true })}
          mobileCardFlush
          emptyMessage={
            <EmptyState
              title={t('page.emptyTitle')}
              description={t('page.emptyDescription')}
            />
          }
          columns={[
            {
              accessorKey: 'name',
              header: t('common:field.name'),
              cell: ({ row }) => (
                <>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {row.original.name}
                  </Typography>
                  {row.original.description && (
                    <Typography variant="caption" color="text.secondary">
                      {row.original.description}
                    </Typography>
                  )}
                </>
              ),
            },
            {
              id: 'rules',
              header: t('page.colRules'),
              accessorFn: (s) => describeRules(t, s),
              cell: ({ row }) => (
                <Typography variant="caption" color="text.secondary">
                  {describeRules(t, row.original)}
                </Typography>
              ),
            },
            {
              accessorKey: 'member_count',
              header: t('page.colMembers'),
            },
            {
              id: 'status',
              header: t('common:field.status'),
              accessorFn: (s) => (s.is_active ? 1 : 0),
              cell: ({ row }) => (
                <Chip
                  size="small"
                  label={row.original.is_active ? t('page.filterActive') : t('page.filterInactive')}
                  color={row.original.is_active ? 'success' : 'default'}
                />
              ),
            },
            {
              accessorKey: 'updated_at',
              header: t('page.colUpdated'),
              cell: ({ row }) => formatHotelDate(row.original.updated_at),
            },
            {
              id: 'actions',
              header: t('common:field.actions'),
              enableSorting: false,
              meta: { align: 'right', stopRowClick: true },
              cell: ({ row }) => {
                const s = row.original;
                return (
                  <Stack direction="row" spacing={1} sx={{ justifyContent: 'flex-end' }}>
                    <Button size="small" onClick={() => setPreviewFor(s)}>
                      {t('page.preview')}
                    </Button>
                    {canManage && (
                      <>
                        <Button
                          size="small"
                          onClick={() => setEditor({ open: true, segment: s })}
                        >
                          {t('common:actions.edit')}
                        </Button>
                        <Button
                          size="small"
                          onClick={() => toggleActive.mutate(s)}
                          disabled={toggleActive.isPending}
                        >
                          {s.is_active ? t('page.deactivate') : t('page.activate')}
                        </Button>
                        <Button
                          size="small"
                          color="error"
                          disabled={remove.isPending}
                          onClick={async () => {
                            if (
                              !(await confirm({
                                title: t('page.deleteTitle'),
                                message: t('page.deleteConfirm', { name: s.name }),
                                confirmText: t('common:actions.delete'),
                                severity: 'warning',
                              }))
                            ) {
                              return;
                            }
                            remove.mutate(s.id);
                          }}
                        >
                          {t('common:actions.delete')}
                        </Button>
                      </>
                    )}
                  </Stack>
                );
              },
            },
          ] as ColumnDef<SegmentSummary>[]}
          renderMobileCard={(s) => {
            const rowActions: ActionMenuItem[] = [
              {
                id: 'edit',
                label: t('common:actions.edit'),
                hidden: !canManage,
                onClick: () => setEditor({ open: true, segment: s }),
              },
              {
                id: 'toggle',
                label: s.is_active ? t('page.deactivate') : t('page.activate'),
                hidden: !canManage,
                disabled: toggleActive.isPending,
                onClick: () => toggleActive.mutate(s),
              },
              {
                id: 'delete',
                label: t('common:actions.delete'),
                destructive: true,
                hidden: !canManage,
                disabled: remove.isPending,
                onClick: async () => {
                  if (
                    !(await confirm({
                      title: t('page.deleteTitle'),
                      message: t('page.deleteConfirm', { name: s.name }),
                      confirmText: t('common:actions.delete'),
                      severity: 'warning',
                    }))
                  ) {
                    return;
                  }
                  remove.mutate(s.id);
                },
              },
            ];
            return (
              <MobileCardRow
                title={s.name}
                subtitle={s.description || describeRules(t, s)}
                wrapSubtitle
                meta={t('page.cardMeta', { count: s.member_count, date: formatHotelDate(s.updated_at) })}
                wrapMeta
                onClick={() => setPreviewFor(s)}
                status={
                  <Chip
                    size="small"
                    label={s.is_active ? t('page.filterActive') : t('page.filterInactive')}
                    color={s.is_active ? 'success' : 'default'}
                  />
                }
                footer={
                  <>
                    <Button size="small" onClick={() => setPreviewFor(s)} sx={{ minHeight: 36 }}>
                      {t('page.preview')}
                    </Button>
                    {canManage && (
                      <ActionsMenu actions={rowActions} title={s.name} />
                    )}
                  </>
                }
              />
            );
          }}
        />
      </Paper>

      {editor.open && (
        <SegmentEditorDialog
          open
          segment={editor.segment}
          onClose={() => {
            setEditor({ open: false, segment: null });
            queryClient.invalidateQueries({ queryKey: ['segments'] });
          }}
        />
      )}

      <Dialog open={previewFor !== null} onClose={() => setPreviewFor(null)}>
        <DialogTitle>{t('page.previewTitle', { name: previewFor?.name })}</DialogTitle>
        <DialogContent>
          {preview.isLoading ? (
            <Skeleton variant="rectangular" height={120} />
          ) : preview.isError ? (
            <Alert severity="error">{t('page.previewFailed')}</Alert>
          ) : (
            <Stack spacing={2} sx={{ minWidth: { xs: 0, sm: 320 } }}>
              <Typography variant="body2">
                {t('editor.previewCount', { count: preview.data?.count ?? 0 })}
              </Typography>
              {(preview.data?.sample.length ?? 0) > 0 && (
                <List dense>
                  {preview.data!.sample.map((g) => (
                    <ListItem key={g.id} disablePadding>
                      <ListItemText primary={g.name} secondary={t('page.guestNumber', { id: g.id })} />
                    </ListItem>
                  ))}
                </List>
              )}
            </Stack>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setPreviewFor(null)}>{t('common:actions.close')}</Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
};

export default SegmentsPage;
