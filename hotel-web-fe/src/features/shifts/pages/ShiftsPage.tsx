import React, { useState } from 'react';
import { Box, Container } from '@mui/material';
import EventNoteIcon from '@mui/icons-material/EventNote';
import PointOfSaleIcon from '@mui/icons-material/PointOfSale';
import { useAuth } from '../../../auth/AuthContext';
import { PageHeader, ResponsiveTabs } from '../../../components';
import { useTranslation } from '../../../i18n';
import { CashierTab } from '../components/CashierTab';
import { HandoversTab } from '../components/HandoversTab';

const ShiftsPage: React.FC = () => {
  const { t } = useTranslation('operations');
  const { hasPermission } = useAuth();
  const canReadHandovers = hasPermission('bookings:read');
  const canReadCashier = hasPermission('payments:read');

  const [tab, setTab] = useState<'handovers' | 'cashier'>(
    canReadHandovers ? 'handovers' : 'cashier',
  );

  const tabs = [
    ...(canReadHandovers
      ? [{ value: 'handovers', label: t('shifts.tabs.handovers'), icon: <EventNoteIcon fontSize="small" /> }]
      : []),
    ...(canReadCashier
      ? [{ value: 'cashier', label: t('shifts.tabs.cashier'), icon: <PointOfSaleIcon fontSize="small" /> }]
      : []),
  ];

  const activeTab = tabs.some((item) => item.value === tab)
    ? tab
    : (tabs[0]?.value as 'handovers' | 'cashier' | undefined) ?? 'handovers';

  return (
    <Container maxWidth="xl" sx={{ py: 3 }}>
      <PageHeader
        kicker={t('shifts.kicker')}
        title={t('shifts.title')}
        subtitle={t('shifts.subtitle')}
      />

      {tabs.length > 1 && (
        <ResponsiveTabs
          tabs={tabs}
          value={activeTab}
          onChange={(next) => setTab(next as 'handovers' | 'cashier')}
          idPrefix="shifts-hub"
        />
      )}

      {canReadHandovers && (
        <Box
          role="tabpanel"
          id="shifts-hub-tabpanel-handovers"
          aria-labelledby="shifts-hub-tab-handovers"
          hidden={activeTab !== 'handovers'}
          sx={{ mt: 2 }}
        >
          {activeTab === 'handovers' && <HandoversTab />}
        </Box>
      )}
      {canReadCashier && (
        <Box
          role="tabpanel"
          id="shifts-hub-tabpanel-cashier"
          aria-labelledby="shifts-hub-tab-cashier"
          hidden={activeTab !== 'cashier'}
          sx={{ mt: 2 }}
        >
          {activeTab === 'cashier' && <CashierTab />}
        </Box>
      )}
    </Container>
  );
};

export default ShiftsPage;
