import {
  Alert,
  Box,
  Button,
  Container,
  FormControl,
  IconButton,
  InputLabel,
  MenuItem,
  Paper,
  Select,
  Stack,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import { Refresh as RefreshIcon, Search as SearchIcon } from '@mui/icons-material';
import { useDeferredValue, useMemo, useState } from 'react';
import { useAuth } from '../../../auth/AuthContext';
import { getQueryErrorMessage } from '../../../api/queryConfig';
import { ResponsiveTabs, SearchAndFilters } from '../../../components';
import type { ResponsiveTabItem } from '../../../components';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n/useTranslation';
import { statusLabel } from '../../../i18n/statusLabel';
import type {
  SupportActionPayload,
  SupportConversationListParams,
  SupportConversationStatus,
  SupportQueueMetrics,
  SupportPriority,
  SupportQueue,
} from '../types';
import {
  SUPPORT_PRIORITY_OPTIONS,
  SUPPORT_QUEUE_TABS,
  SUPPORT_STATUS_OPTIONS,
} from '../types';
import {
  useSendSupportMessage,
  useSupportAction,
  useSupportAgents,
  useSupportConversation,
  useSupportConversations,
} from '../hooks/useSupportQueries';
import SupportConversationDetail from './SupportConversationDetail';
import SupportConversationList from './SupportConversationList';
import { useResetOnChange } from '../../../hooks/useResetOnChange';
import { useBrowserSearchParams } from '../../../router/compat';

const VALID_SUPPORT_QUEUES = new Set<SupportQueue>([
  'unassigned',
  'mine',
  'waiting_for_staff',
  'waiting_for_guest',
  'at_risk',
  'resolved',
  'closed',
]);

const INITIAL_PARAMS: SupportConversationListParams = {
  queue: 'waiting_for_staff',
  page: 1,
  page_size: 20,
};

function metricForQueue(queue: SupportQueue, metrics?: SupportQueueMetrics): number | undefined {
  switch (queue) {
    case 'unassigned':
      return metrics?.unassigned;
    case 'waiting_for_staff':
      return metrics?.waiting_for_staff;
    case 'waiting_for_guest':
      return metrics?.waiting_for_guest;
    case 'at_risk':
      return metrics?.at_risk ?? metrics?.breached;
    default:
      return undefined;
  }
}

export default function SupportManagementPage() {
  const { hasPermission, user } = useAuth();
  const { t } = useTranslation('support');
  const isPhone = useIsPhone();
  const pageSearchParams = useBrowserSearchParams();
  const routedSearch = pageSearchParams.get('search')?.trim() || '';
  const routedQueue = pageSearchParams.get('queue')?.trim() || '';
  const [params, setParams] = useState<SupportConversationListParams>(() => ({
    ...INITIAL_PARAMS,
    queue: VALID_SUPPORT_QUEUES.has(routedQueue as SupportQueue)
      ? (routedQueue as SupportQueue)
      : INITIAL_PARAMS.queue,
    search: routedSearch || undefined,
  }));
  const [selectedConversationId, setSelectedConversationId] = useState<number>();
  const [mobileShowDetail, setMobileShowDetail] = useState(false);
  const [autoSelectedSearch, setAutoSelectedSearch] = useState('');
  const deferredSearch = useDeferredValue(params.search);
  const queryParams = useMemo(() => ({ ...params, search: deferredSearch }), [deferredSearch, params]);

  useResetOnChange([routedSearch, routedQueue], () => {
    if (!routedSearch && !routedQueue) return;
    setParams(current => ({
      ...current,
      queue: VALID_SUPPORT_QUEUES.has(routedQueue as SupportQueue)
        ? (routedQueue as SupportQueue)
        : current.queue,
      search: routedSearch || current.search,
      page: 1,
    }));
  });

  const canWrite = hasPermission('support:write') || hasPermission('support:manage');
  const canAssign = hasPermission('support:assign') || hasPermission('support:manage');
  const canEscalate = hasPermission('support:escalate') || hasPermission('support:manage');
  const canManage = hasPermission('support:manage');
  const queueQuery = useSupportConversations(queryParams);
  const detailQuery = useSupportConversation(selectedConversationId);
  const agentsQuery = useSupportAgents(canAssign);
  const actionMutation = useSupportAction();
  const messageMutation = useSendSupportMessage();
  const isBusy = actionMutation.isPending || messageMutation.isPending;

  const listData = queueQuery.data;
  const conversations = useMemo(() => listData?.items ?? [], [listData]);
  const queryError = queueQuery.error || detailQuery.error || agentsQuery.error;

  useResetOnChange([conversations, selectedConversationId, routedSearch, autoSelectedSearch], () => {
    if (!routedSearch && autoSelectedSearch) {
      setAutoSelectedSearch('');
    }
    if (routedSearch && autoSelectedSearch !== routedSearch && conversations.length > 0) {
      const exact = conversations.find(
        conversation => conversation.conversation_number?.toLowerCase() === routedSearch.toLowerCase(),
      );
      if (exact) {
        setAutoSelectedSearch(routedSearch);
        setSelectedConversationId(exact.id);
        setMobileShowDetail(true);
        return;
      }
    }
    if (!selectedConversationId && conversations[0]) {
      setSelectedConversationId(conversations[0].id);
    }
  });

  const updateParams = (updates: Partial<SupportConversationListParams>) => {
    setParams(current => ({ ...current, ...updates, page: updates.page ?? 1 }));
  };

  const handleQueueChange = (queueValue: string) => {
    setMobileShowDetail(false);
    updateParams({ queue: queueValue as SupportQueue, page: 1 });
  };

  const queueTabs = useMemo<ResponsiveTabItem[]>(
    () =>
      SUPPORT_QUEUE_TABS.map((tab) => ({
        value: tab.value,
        label: t(tab.labelKey),
        badge: metricForQueue(tab.value, listData?.metrics),
      })),
    [listData?.metrics, t],
  );
  const activeFilterCount = (params.status ? 1 : 0) + (params.priority ? 1 : 0);
  const showPhoneDetail = isPhone && mobileShowDetail && Boolean(selectedConversationId);

  const handleAction = async (payload: SupportActionPayload) => {
    if (!selectedConversationId) throw new Error(t('detail.actionFailed'));
    await actionMutation.mutateAsync({ conversationId: selectedConversationId, payload });
  };

  const handleSendMessage = async (payload: { message: string; client_message_id: string; expected_version: number }) => {
    if (!selectedConversationId) throw new Error(t('detail.sendFailed'));
    await messageMutation.mutateAsync({ conversationId: selectedConversationId, payload });
  };

  const refresh = () => {
    void queueQuery.refetch();
    if (selectedConversationId) void detailQuery.refetch();
  };

  return (
    <Container maxWidth="xl" disableGutters={isPhone} sx={{ py: { xs: 1, sm: 3 } }}>
      <Stack spacing={2}>
        <Stack
          direction="row"
          sx={{
            justifyContent: "space-between",
            alignItems: 'center',
            gap: 1
          }}>
          <Box sx={{ minWidth: 0 }}>
            <Typography variant="h5">{t('page.title')}</Typography>
            <Typography variant="body2" sx={{
              color: "text.secondary"
            }}>
              {t('page.subtitle')}
            </Typography>
          </Box>
          <Tooltip title={t('page.refreshTooltip')}>
            <span>
              <IconButton
                aria-label={t('page.refreshAria')}
                onClick={refresh}
                disabled={queueQuery.isFetching || detailQuery.isFetching}
                sx={{ minWidth: { xs: 44 }, minHeight: { xs: 44 } }}
              >
                <RefreshIcon />
              </IconButton>
            </span>
          </Tooltip>
        </Stack>

        {!canWrite ? (
          <Alert severity="info">{t('page.readOnly')}</Alert>
        ) : null}
        {queryError ? (
          <Alert severity="error">{getQueryErrorMessage(queryError, t('page.loadFailed'))}</Alert>
        ) : null}

        <Paper variant="outlined" sx={{ overflow: 'hidden' }}>
          {!showPhoneDetail && (
            <>
              <Box sx={{ px: { xs: 1.5, sm: 1 }, py: { xs: 1, sm: 0 }, borderBottom: 1, borderColor: 'divider' }}>
                <ResponsiveTabs
                  tabs={queueTabs}
                  value={params.queue ?? 'waiting_for_staff'}
                  onChange={handleQueueChange}
                  ariaLabel={t('page.tabsAria')}
                />
              </Box>

              <Box sx={{ p: 1.5, bgcolor: 'background.default', borderBottom: 1, borderColor: 'divider' }}>
                <SearchAndFilters
                  activeFilterCount={activeFilterCount}
                  onReset={() => setParams(INITIAL_PARAMS)}
                  search={
                    <TextField
                      fullWidth
                      size="small"
                      label={t('page.searchLabel')}
                      placeholder={t('page.searchPlaceholder')}
                      value={params.search ?? ''}
                      onChange={(event) => updateParams({ search: event.target.value })}
                      slotProps={{
                        input: { startAdornment: <SearchIcon fontSize="small" sx={{ mr: 1, color: 'text.secondary' }} /> }
                      }}
                    />
                  }
                >
                  <FormControl size="small" fullWidth>
                    <InputLabel id="support-status-filter">{t('page.statusLabel')}</InputLabel>
                    <Select
                      labelId="support-status-filter"
                      label={t('page.statusLabel')}
                      value={params.status ?? 'all'}
                      onChange={(event) => updateParams({
                        status: event.target.value === 'all' ? undefined : event.target.value as SupportConversationStatus,
                      })}
                    >
                      <MenuItem value="all">{t('page.allStatuses')}</MenuItem>
                      {SUPPORT_STATUS_OPTIONS.map(status => (
                        <MenuItem key={status} value={status}>{statusLabel(t, 'support', status)}</MenuItem>
                      ))}
                    </Select>
                  </FormControl>
                  <FormControl size="small" fullWidth>
                    <InputLabel id="support-priority-filter">{t('page.priorityLabel')}</InputLabel>
                    <Select
                      labelId="support-priority-filter"
                      label={t('page.priorityLabel')}
                      value={params.priority ?? 'all'}
                      onChange={(event) => updateParams({
                        priority: event.target.value === 'all' ? undefined : event.target.value as SupportPriority,
                      })}
                    >
                      <MenuItem value="all">{t('page.allPriorities')}</MenuItem>
                      {SUPPORT_PRIORITY_OPTIONS.map(priority => (
                        <MenuItem key={priority} value={priority}>{statusLabel(t, 'priority', priority)}</MenuItem>
                      ))}
                    </Select>
                  </FormControl>
                  {!isPhone && (
                    <Button variant="text" onClick={() => setParams(INITIAL_PARAMS)}>{t('common:actions.reset')}</Button>
                  )}
                </SearchAndFilters>
              </Box>
            </>
          )}

          <Box
            sx={{
              display: 'grid',
              gridTemplateColumns: { xs: '1fr', lg: 'minmax(340px, 40%) minmax(0, 1fr)' },
              height: { xs: 'auto', lg: 'calc(100vh - 300px)' },
              minHeight: { lg: 580 },
            }}
          >
            {(!isPhone || !showPhoneDetail) && (
              <Box sx={{ minHeight: { xs: 360, lg: 0 }, borderRight: { lg: 1 }, borderColor: 'divider' }}>
                <SupportConversationList
                  conversations={conversations}
                  selectedConversationId={selectedConversationId}
                  isLoading={queueQuery.isLoading}
                  isFetching={queueQuery.isFetching}
                  total={listData?.total ?? 0}
                  page={listData?.page ?? params.page ?? 1}
                  pageSize={listData?.page_size ?? params.page_size ?? 20}
                  onSelect={(conversationId) => {
                    setSelectedConversationId(conversationId);
                    if (isPhone) setMobileShowDetail(true);
                  }}
                  onPageChange={(page) => updateParams({ page })}
                  onPageSizeChange={(pageSize) => updateParams({ page_size: pageSize, page: 1 })}
                />
              </Box>
            )}
            {(!isPhone || showPhoneDetail) && (
              <Box sx={{ minHeight: { xs: 420, lg: 0 }, borderColor: 'divider' }}>
                <SupportConversationDetail
                  detail={detailQuery.data}
                  isLoading={detailQuery.isLoading}
                  agents={agentsQuery.data ?? []}
                  currentUserId={user?.id === undefined ? undefined : Number(user.id)}
                  canWrite={canWrite}
                  canAssign={canAssign}
                  canEscalate={canEscalate}
                  canManage={canManage}
                  isBusy={isBusy}
                  onBack={isPhone ? () => setMobileShowDetail(false) : undefined}
                  onAction={handleAction}
                  onSendMessage={handleSendMessage}
                />
              </Box>
            )}
          </Box>
        </Paper>
      </Stack>
    </Container>
  );
}
