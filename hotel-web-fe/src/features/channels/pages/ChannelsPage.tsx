import { useMemo, useState } from 'react';
import { useNavigate } from '@tanstack/react-router';
import {
  Alert,
  Box,
  Button,
  Paper,
  Skeleton,
  TextField,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';

import { ResponsiveTabs } from '../../../components';
import type { ResponsiveTabItem } from '../../../components';
import EmptyState from '../../../components/common/EmptyState';
import PageHeader from '../../../components/common/PageHeader';
import { useConfirm } from '../../../components/common/ConfirmProvider';
import { useAuth } from '../../../auth/AuthContext';
import { useTranslation } from '../../../i18n/useTranslation';
import { formatLocalDate } from '../../../utils/date';
import { getHotelSettings } from '../../../utils/hotelSettings';
import { downloadCsvBlob, exportSafeCsvBytes } from '../../../wasm/csvClient';
import { downloadPdfBlob, renderTableReportPdf } from '../../../wasm/pdfClient';
import { ChannelDialog } from '../components/ChannelDialog';
import { ChannelMatrix } from '../components/ChannelMatrix';
import { ChannelTable } from '../components/ChannelTable';
import { IcalSyncTab } from '../components/IcalSyncTab';
import { useChannelMatrix, useChannelMutations, useChannels } from '../hooks/useChannels';
import type { BookingChannel } from '../types';

type ChannelsTab = 'channels' | 'matrix' | 'ical';

const ChannelsPage = () => {
  const { t } = useTranslation('channels');
  const { hasPermission } = useAuth();
  const confirm = useConfirm();
  const navigate = useNavigate();
  const canWrite = hasPermission('channels:write') || hasPermission('channels:manage');
  const canManageIcal = hasPermission('channels:manage');

  const [tab, setTab] = useState<ChannelsTab>('channels');
  const [dialog, setDialog] = useState<{ open: boolean; channel: BookingChannel | null }>({
    open: false,
    channel: null,
  });
  const [matrixDate, setMatrixDate] = useState(() => formatLocalDate(new Date()));

  const channels = useChannels();
  const mutations = useChannelMutations();
  const matrix = useChannelMatrix(tab === 'matrix' ? matrixDate : undefined);

  const pageTabs: ResponsiveTabItem[] = useMemo(
    () => [
      { value: 'channels', label: t('tabs.channels') },
      { value: 'matrix', label: t('tabs.matrix') },
      { value: 'ical', label: t('tabs.ical') },
    ],
    [t],
  );

  const channelList = channels.data ?? [];

  const handleExportCsv = async () => {
    if (channelList.length === 0) return;
    const rows: string[][] = [
      [
        t('list.columns.name'),
        t('list.columns.type'),
        t('list.columns.status'),
        t('list.columns.commission'),
      ],
      ...channelList.map((ch) => [
        ch.name,
        ch.channel_type,
        ch.is_active ? t('status.active') : t('status.inactive'),
        `${ch.default_commission_type}: ${ch.default_commission_value}`,
      ]),
    ];
    const bytes = await exportSafeCsvBytes(rows, { includeBom: true });
    downloadCsvBlob(bytes, `channels-${formatLocalDate()}.csv`);
  };

  const handleExportPdf = async () => {
    if (channelList.length === 0) return;
    const hotelName = getHotelSettings().hotel_name || t('title');
    const bytes = await renderTableReportPdf({
      orientation: 'portrait',
      title: t('title'),
      subtitle_lines: [{ text: `${hotelName} · ${formatLocalDate()}`, size: 9 }],
      sections: [
        {
          show_head: true,
          head: [
            t('list.columns.name'),
            t('list.columns.type'),
            t('list.columns.status'),
            t('list.columns.commission'),
          ],
          body: channelList.map((ch) => [
            ch.name,
            ch.channel_type,
            ch.is_active ? t('status.active') : t('status.inactive'),
            `${ch.default_commission_type}: ${ch.default_commission_value}`,
          ]),
          columns: [
            { align: 'left' },
            { width_mm: 32, align: 'left' },
            { width_mm: 24, align: 'left' },
            { width_mm: 40, align: 'right' },
          ],
        },
      ],
      footer_template: `${hotelName} · {page} / {total}`,
    });
    downloadPdfBlob(bytes, `channels-${formatLocalDate()}.pdf`);
  };

  return (
    <Box>
      <PageHeader
        title={t('title')}
        subtitle={t('subtitle')}
        actions={
          <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
            {tab === 'channels' && channelList.length > 0 && (
              <>
                <Button variant="outlined" size="small" onClick={() => void handleExportCsv()}>
                  {t('common:actions.exportCsv')}
                </Button>
                <Button variant="outlined" size="small" onClick={() => void handleExportPdf()}>
                  {t('common:actions.exportPdf')}
                </Button>
              </>
            )}
            {tab === 'channels' && canWrite ? (
              <Button
                variant="contained"
                startIcon={<AddIcon />}
                onClick={() => setDialog({ open: true, channel: null })}
              >
                {t('actions.newChannel')}
              </Button>
            ) : null}
          </Box>
        }
        mobilePrimaryAction={
          tab === 'channels' && canWrite ? (
            <Button
              size="small"
              variant="contained"
              startIcon={<AddIcon />}
              onClick={() => setDialog({ open: true, channel: null })}
            >
              {t('actions.newChannel')}
            </Button>
          ) : undefined
        }
      />

      <Box sx={{ mb: 2 }}>
        <ResponsiveTabs
          tabs={pageTabs}
          value={tab}
          onChange={(value) => setTab(value as ChannelsTab)}
          ariaLabel={t('title')}
        />
      </Box>

      {tab === 'channels' && (
        <Paper variant="outlined" sx={{ borderRadius: 3, p: 2 }}>
          {channels.isLoading && <Skeleton variant="rounded" height={240} />}
          {channels.error && <Alert severity="error">{t('list.loadError')}</Alert>}
          {channels.data && channels.data.length === 0 && (
            <EmptyState title={t('list.emptyTitle')} description={t('list.emptyBody')} />
          )}
          {channels.data && channels.data.length > 0 && (
            <ChannelTable
              channels={channels.data}
              canWrite={canWrite}
              onOpen={(channel) =>
                navigate({ to: '/channels/$channelId', params: { channelId: String(channel.id) } })
              }
              onEdit={(channel) => setDialog({ open: true, channel })}
              onDeactivate={async (channel) => {
                if (
                  !(await confirm({
                    title: t('list.deactivateTitle'),
                    message: t('list.deactivateMessage', { name: channel.name }),
                    confirmText: t('list.deactivateConfirm'),
                    severity: 'warning',
                  }))
                ) {
                  return;
                }
                mutations.deactivate.mutate(channel.id);
              }}
            />
          )}
        </Paper>
      )}

      {tab === 'matrix' && (
        <Paper variant="outlined" sx={{ borderRadius: 3, p: 2 }}>
          <Box sx={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 1.5, mb: 2 }}>
            <TextField
              type="date"
              size="small"
              label={t('matrix.dateLabel')}
              value={matrixDate}
              onChange={(event) => setMatrixDate(event.target.value)}
              slotProps={{ inputLabel: { shrink: true } }}
            />
            <Typography variant="body2" color="text.secondary">
              {t('matrix.hint')}
            </Typography>
          </Box>
          {matrix.isLoading && <Skeleton variant="rounded" height={360} />}
          {matrix.error && <Alert severity="error">{t('matrix.loadError')}</Alert>}
          {matrix.data && <ChannelMatrix matrix={matrix.data} />}
        </Paper>
      )}

      {tab === 'ical' && <IcalSyncTab canManage={canManageIcal} />}

      <ChannelDialog
        open={dialog.open}
        channel={dialog.channel}
        saving={mutations.create.isPending || mutations.update.isPending}
        onClose={() => setDialog({ open: false, channel: null })}
        onSubmit={(input) => {
          const done = () => setDialog({ open: false, channel: null });
          if (dialog.channel) {
            mutations.update.mutate({ id: dialog.channel.id, input }, { onSuccess: done });
          } else {
            mutations.create.mutate(input, { onSuccess: done });
          }
        }}
      />
    </Box>
  );
};

export default ChannelsPage;
