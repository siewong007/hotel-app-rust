import React, { useMemo, useState } from 'react';
import { Box, Container } from '@mui/material';
import AlarmIcon from '@mui/icons-material/Alarm';
import RoomServiceOutlinedIcon from '@mui/icons-material/RoomServiceOutlined';
import { useQuery } from '@tanstack/react-query';
import { ConciergeService } from '../../../api/concierge.service';
import { queryKeys } from '../../../api/queryKeys';
import { PageHeader, ResponsiveTabs, StatStrip } from '../../../components';
import { useTranslation } from '../../../i18n';
import { ServiceRequestsTab } from '../components/ServiceRequestsTab';
import { WakeupCallsTab } from '../components/WakeupCallsTab';

const ConciergePage: React.FC = () => {
  const { t } = useTranslation('operations');
  const [tab, setTab] = useState<'requests' | 'wakeup'>('requests');

  const { data: summary } = useQuery({
    queryKey: queryKeys.concierge.summary(),
    queryFn: () => ConciergeService.getSummary(),
  });

  const kpis = useMemo(
    () => [
      {
        key: 'open',
        label: t('concierge.kpi.openRequests'),
        value: summary?.requests_open ?? 0,
        color: 'var(--hotel-primary)',
      },
      {
        key: 'overdue',
        label: t('concierge.kpi.overdueRequests'),
        value: summary?.requests_overdue ?? 0,
        color: 'var(--hotel-error)',
      },
      {
        key: 'dueNextHour',
        label: t('concierge.kpi.dueNextHour'),
        value: summary?.wakeup_due_next_hour ?? 0,
        color: 'var(--hotel-info)',
      },
      {
        key: 'triggered',
        label: t('concierge.kpi.triggeredOrSnoozed'),
        value: (summary?.wakeup_triggered ?? 0) + (summary?.wakeup_snoozed ?? 0),
        color: 'var(--hotel-warning)',
      },
    ],
    [summary, t],
  );

  return (
    <Container maxWidth="xl" sx={{ py: 3 }}>
      <PageHeader
        kicker={t('concierge.kicker')}
        title={t('concierge.title')}
        subtitle={t('concierge.subtitle')}
      />

      <StatStrip items={kpis} sx={{ mb: 2.5 }} />

      <ResponsiveTabs
        tabs={[
          {
            value: 'requests',
            label: t('concierge.tabs.requests'),
            icon: <RoomServiceOutlinedIcon fontSize="small" />,
            badge: summary?.requests_open || undefined,
          },
          {
            value: 'wakeup',
            label: t('concierge.tabs.wakeup'),
            icon: <AlarmIcon fontSize="small" />,
            badge: summary?.wakeup_due_next_hour || undefined,
          },
        ]}
        value={tab}
        onChange={(next) => setTab(next as 'requests' | 'wakeup')}
        idPrefix="concierge-hub"
      />

      <Box
        role="tabpanel"
        id="concierge-hub-tabpanel-requests"
        aria-labelledby="concierge-hub-tab-requests"
        hidden={tab !== 'requests'}
        sx={{ mt: 2 }}
      >
        {tab === 'requests' && <ServiceRequestsTab />}
      </Box>
      <Box
        role="tabpanel"
        id="concierge-hub-tabpanel-wakeup"
        aria-labelledby="concierge-hub-tab-wakeup"
        hidden={tab !== 'wakeup'}
        sx={{ mt: 2 }}
      >
        {tab === 'wakeup' && <WakeupCallsTab />}
      </Box>
    </Container>
  );
};

export default ConciergePage;
