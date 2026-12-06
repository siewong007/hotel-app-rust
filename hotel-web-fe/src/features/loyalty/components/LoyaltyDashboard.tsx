import React, { useState, useEffect, useRef, useCallback } from 'react';
import {
  Box,
  Card,
  CardContent,
  Collapse,
  Typography,
  Grid,
  LinearProgress,
  Chip,
  CircularProgress,
  Button,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  TextField,
  Alert,
  Avatar,
  List,
  ListItem,
  ListItemText,
  ListItemAvatar,
  Divider,
  IconButton,
  Tooltip,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableRow,
  useTheme,
} from '@mui/material';
import {
  EmojiEvents as TrophyIcon,
  Stars as StarsIcon,
  CardGiftcard as GiftIcon,
  History as HistoryIcon,
  TrendingUp as TrendingUpIcon,
  Info as InfoIcon,
  LocalHotel as HotelIcon,
  Restaurant as RestaurantIcon,
  Spa as SpaIcon,
  AttachMoney as MoneyIcon,
  CheckCircle as CheckCircleIcon,
  Lock as LockIcon,
  Redeem as RedeemIcon,
  Edit as EditIcon,
  Delete as DeleteIcon,
  Add as AddIcon,
} from '@mui/icons-material';
import { EkycService, LoyaltyService } from '../../../api';
import { HTTPError } from 'ky';
import { useAuth } from '../../../auth/AuthContext';
import { LoyaltyReward, RewardUpdateInput } from '../../../types';
import { LogoLoader, ResponsiveTabs } from '../../../components';
import type { ResponsiveTabItem } from '../../../components';
import { useCurrency } from '../../../hooks/useCurrency';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { errorMessage } from '../../../utils';
import { useTranslation } from '../../../i18n/useTranslation';
import { statusLabel } from '../../../i18n';
import { formatStatusLabel } from '../../../utils/formatters';
import { formatLocalDate } from '../../../utils/date';
import { getHotelSettings } from '../../../utils/hotelSettings';
import { downloadCsvBlob, exportSafeCsvBytes } from '../../../wasm/csvClient';
import { downloadPdfBlob, renderTableReportPdf } from '../../../wasm/pdfClient';
import {
  canRedeem as rewardIsRedeemable,
  formatDate,
  formatCategoryLabel,
  formatNumber,
  getTierConfig,
  getTierProgress,
  isTierLocked,
  TIER_CONFIG,
  type UserLoyaltyMembership,
} from '../utils';

interface TabPanelProps {
  children?: React.ReactNode;
  index: number;
  value: number;
}

function TabPanel(props: TabPanelProps) {
  const { children, value, index, ...other } = props;
  return (
    <div
      role="tabpanel"
      hidden={value !== index}
      id={`loyalty-tabpanel-${index}`}
      aria-labelledby={`loyalty-tab-${index}`}
      {...other}
    >
      {value === index && <Box sx={{ pt: 3 }}>{children}</Box>}
    </div>
  );
}

const CATEGORY_ICONS: Record<string, React.ReactElement> = {
  room_upgrade: <HotelIcon />,
  service: <GiftIcon />,
  discount: <MoneyIcon />,
  dining: <RestaurantIcon />,
  spa: <SpaIcon />,
  gift: <GiftIcon />,
  experience: <TrophyIcon />,
};

const LoyaltyDashboard: React.FC = () => {
  const { t, tOr } = useTranslation('loyalty');
  const muiTheme = useTheme();
  const colorMode = muiTheme.palette.mode;
  const isPhone = useIsPhone();
  const { hasPermission } = useAuth();
  const { symbol: currencySymbol } = useCurrency();
  const isAdmin = hasPermission('loyalty:manage');
  const loadingRef = useRef(false);

  const [activeTab, setActiveTab] = useState(0);
  const [expandedTermsId, setExpandedTermsId] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [membership, setMembership] = useState<UserLoyaltyMembership | null>(null);
  const [rewards, setRewards] = useState<LoyaltyReward[]>([]);
  const [allRewards, setAllRewards] = useState<LoyaltyReward[]>([]);
  const [selectedReward, setSelectedReward] = useState<LoyaltyReward | null>(null);
  const [redeemDialogOpen, setRedeemDialogOpen] = useState(false);
  const [editDialogOpen, setEditDialogOpen] = useState(false);
  const [deleteDialogOpen, setDeleteDialogOpen] = useState(false);
  const [redeemNotes, setRedeemNotes] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [successMessage, setSuccessMessage] = useState<string | null>(null);
  const [filterCategory, setFilterCategory] = useState<string>('all');
  const [editingReward, setEditingReward] = useState<Partial<LoyaltyReward>>({});
  const [ekycStatus, setEkycStatus] = useState<string | null>(null);
  const [ekycRequired, setEkycRequired] = useState(false);

  const tierName = (level: number): string => {
    const config = getTierConfig(level, colorMode);
    return tOr(config.nameKey, config.name);
  };
  const categoryLabel = (category: string): string =>
    tOr(`categories.${category}`, formatCategoryLabel(category));

  const loadLoyaltyData = useCallback(async () => {
    try {
      setLoading(true);
      setError(null);

      if (isAdmin) {
        // Admins see all rewards (no membership needed, no eKYC check)
        try {
          const allRewardsData = await LoyaltyService.getRewards();
          setAllRewards(allRewardsData);
        } catch (err) {
          console.error('Failed to load rewards:', err);
          setError(errorMessage(err, t('dashboard.loadRewardsFailed')));
        }
      } else {
        // Check eKYC status for guests
        try {
          const ekycData = await EkycService.getEkycStatus();

          // Handle case where ekycData might be null (no eKYC record)
          if (!ekycData || ekycData === null) {
            setEkycStatus('not_started');
            setEkycRequired(true);
            setLoading(false);
            return;
          }

          setEkycStatus(ekycData.status);

          // Require eKYC to be approved for loyalty program access
          if (ekycData.status !== 'approved') {
            setEkycRequired(true);
            setLoading(false);
            return;
          }
        } catch (err) {
          // If eKYC endpoint fails, assume eKYC is required
          console.warn('Failed to check eKYC status:', err);
          setEkycRequired(true);
          setLoading(false);
          return;
        }

        // Regular users see membership and user-specific rewards (if eKYC approved)
        let membershipData: UserLoyaltyMembership | null = null;
        let rewardsData: LoyaltyReward[] = [];

        try {
          membershipData = await LoyaltyService.getUserLoyaltyMembership();
        } catch (err) {
          // 404 = no membership yet; leave membershipData null
          if (!(err instanceof HTTPError && err.response.status === 404)) {
            throw err;
          }
        }

        // Load rewards regardless of membership status (after eKYC)
        // This allows users to see what rewards they can earn
        try {
          rewardsData = await LoyaltyService.getLoyaltyRewards();
        } catch (err) {
          console.warn('Failed to load rewards:', err);
        }

        setMembership(membershipData);
        setRewards(rewardsData);
      }
    } catch (err) {
      console.error('Failed to load loyalty data:', err);
      setError(errorMessage(err, t('dashboard.loadFailed')));
    } finally {
      setLoading(false);
    }
  }, [isAdmin, t]);

  useEffect(() => {
    if (!loadingRef.current) {
      loadingRef.current = true;
      loadLoyaltyData();
    }
  }, [loadLoyaltyData]);

  const handleRedeemClick = (reward: LoyaltyReward) => {
    setSelectedReward(reward);
    setRedeemDialogOpen(true);
    setRedeemNotes('');
  };

  const handleRedeemConfirm = async () => {
    if (!selectedReward || !membership) return;

    try {
      setLoading(true);
      await LoyaltyService.redeemReward({
        reward_id: selectedReward.id,
        notes: redeemNotes || undefined,
      });

      setSuccessMessage(t('dashboard.redeemed', { name: selectedReward.name }));
      setRedeemDialogOpen(false);
      setSelectedReward(null);
      setRedeemNotes('');

      // Reload data
      await loadLoyaltyData();
    } catch (err) {
      setError(errorMessage(err, t('dashboard.redeemFailed')));
    } finally {
      setLoading(false);
    }
  };

  // Admin reward management handlers
  const handleEditClick = (reward: LoyaltyReward) => {
    setEditingReward(reward);
    setEditDialogOpen(true);
  };

  const handleCreateClick = () => {
    setEditingReward({
      name: '',
      description: '',
      category: 'service',
      points_cost: 0,
      minimum_tier_level: 1,
    });
    setEditDialogOpen(true);
  };

  const handleSaveReward = async () => {
    try {
      setLoading(true);
      if (editingReward.id) {
        // Extract only valid update fields (exclude id, created_at, updated_at)
        const updateData: RewardUpdateInput = {
          name: editingReward.name,
          description: editingReward.description,
          category: editingReward.category,
          points_cost: editingReward.points_cost,
          monetary_value: editingReward.monetary_value,
          minimum_tier_level: editingReward.minimum_tier_level,
          is_active: editingReward.is_active,
          stock_quantity: editingReward.stock_quantity,
          image_url: editingReward.image_url,
          terms_conditions: editingReward.terms_conditions,
        };
        await LoyaltyService.updateReward(editingReward.id, updateData);
        setSuccessMessage(t('dashboard.rewardUpdated'));
      } else {
        await LoyaltyService.createReward({
          name: editingReward.name ?? '',
          description: editingReward.description,
          category: editingReward.category ?? 'general',
          points_cost: editingReward.points_cost ?? 0,
          monetary_value: editingReward.monetary_value,
          minimum_tier_level: editingReward.minimum_tier_level ?? 1,
          stock_quantity: editingReward.stock_quantity,
          image_url: editingReward.image_url,
          terms_conditions: editingReward.terms_conditions,
        });
        setSuccessMessage(t('dashboard.rewardCreated'));
      }
      setEditDialogOpen(false);
      await loadLoyaltyData();
    } catch (err) {
      setError(errorMessage(err, t('dashboard.rewardSaveFailed')));
    } finally {
      setLoading(false);
    }
  };

  const handleDeleteClick = (reward: LoyaltyReward) => {
    setSelectedReward(reward);
    setDeleteDialogOpen(true);
  };

  const handleDeleteConfirm = async () => {
    if (!selectedReward) return;
    try {
      setLoading(true);
      await LoyaltyService.deleteReward(selectedReward.id);
      setSuccessMessage(t('dashboard.rewardDeleted'));
      setDeleteDialogOpen(false);
      setSelectedReward(null);
      await loadLoyaltyData();
    } catch (err) {
      setError(errorMessage(err, t('dashboard.rewardDeleteFailed')));
    } finally {
      setLoading(false);
    }
  };

  const filteredRewards = filterCategory === 'all'
    ? rewards
    : rewards.filter(r => r.category === filterCategory);

  const categories = Array.from(new Set(rewards.map(r => r.category)));

  const handleExportLoyaltyCsv = async () => {
    const today = formatLocalDate();
    if (isAdmin) {
      if (allRewards.length === 0) return;
      const rows: string[][] = [
        [t('dashboard.colName'), t('dashboard.colCategory'), t('dashboard.colPointsCost'), t('dashboard.colMinTier'), t('dashboard.colStock')],
        ...allRewards.map((r) => [
          r.name,
          categoryLabel(r.category),
          String(r.points_cost),
          tierName(r.minimum_tier_level ?? 1),
          r.stock_quantity != null ? String(r.stock_quantity) : '∞',
        ]),
      ];
      const bytes = await exportSafeCsvBytes(rows, { includeBom: true });
      downloadCsvBlob(bytes, `loyalty-rewards-${today}.csv`);
      return;
    }
    const txRows = membership?.recent_transactions ?? [];
    if (txRows.length === 0) return;
    const rows: string[][] = [
      [t('common:field.date'), t('common:field.type'), t('common:field.description'), t('dashboard.pointsUnit')],
      ...txRows.map((tx) => [
        formatDate(tx.created_at),
        tx.transaction_type,
        tx.description || '-',
        String(tx.points_amount),
      ]),
    ];
    const bytes = await exportSafeCsvBytes(rows, { includeBom: true });
    downloadCsvBlob(bytes, `loyalty-history-${today}.csv`);
  };

  const handleExportLoyaltyPdf = async () => {
    const today = formatLocalDate();
    const hotelName = getHotelSettings().hotel_name || t('dashboard.title');
    if (isAdmin) {
      if (allRewards.length === 0) return;
      const bytes = await renderTableReportPdf({
        orientation: 'portrait',
        title: t('dashboard.adminTitle'),
        subtitle_lines: [{ text: `${hotelName} · ${today}`, size: 9 }],
        sections: [
          {
            show_head: true,
            head: [t('dashboard.colName'), t('dashboard.colCategory'), t('dashboard.colPointsCost'), t('dashboard.colMinTier')],
            body: allRewards.map((r) => [
              r.name,
              categoryLabel(r.category),
              formatNumber(r.points_cost),
              tierName(r.minimum_tier_level ?? 1),
            ]),
            columns: [{ align: 'left' }, { width_mm: 32, align: 'left' }, { width_mm: 28, align: 'right' }, { width_mm: 28, align: 'left' }],
          },
        ],
        footer_template: `${hotelName} · {page} / {total}`,
      });
      downloadPdfBlob(bytes, `loyalty-rewards-${today}.pdf`);
      return;
    }
    const txRows = membership?.recent_transactions ?? [];
    if (txRows.length === 0) return;
    const bytes = await renderTableReportPdf({
      orientation: 'portrait',
      title: t('dashboard.title'),
      subtitle_lines: [{ text: `${hotelName} · #${membership?.membership_number ?? ''}`, size: 9 }],
      sections: [
        {
          show_head: true,
          head: [t('common:field.date'), t('common:field.type'), t('common:field.description'), t('dashboard.pointsUnit')],
          body: txRows.map((tx) => [
            formatDate(tx.created_at),
            tx.transaction_type,
            tx.description || '-',
            formatNumber(tx.points_amount),
          ]),
          columns: [{ width_mm: 32, align: 'left' }, { width_mm: 24, align: 'left' }, { align: 'left' }, { width_mm: 24, align: 'right' }],
        },
      ],
      footer_template: `${hotelName} · {page} / {total}`,
    });
    downloadPdfBlob(bytes, `loyalty-history-${today}.pdf`);
  };

  if (loading && !membership && !isAdmin) {
    return <LogoLoader variant="page" minHeight="60vh" size={72} />;
  }

  // Show eKYC requirement for guests
  if (ekycRequired && !isAdmin) {
    const isEkycPending = [
      'pending',
      'submitted',
      'automated_review',
      'pending_manual_review',
      'in_review',
      'escalated',
      'under_review',
    ].includes(ekycStatus ?? '');
    const showButton = !isEkycPending;

    return (
      <Box sx={{ m: 3 }}>
        <Alert severity="warning" sx={{ mb: 2 }}>
          <Typography variant="h6" component="h1" gutterBottom>
            {t('dashboard.ekycTitle')}
          </Typography>
          <Typography variant="body2" sx={{
            marginBottom: "16px"
          }}>
            {t('dashboard.ekycBody')}
          </Typography>
          <Typography variant="body2" sx={{
            marginBottom: "16px"
          }}>
            {t('dashboard.ekycStatus', { status: ekycStatus ? statusLabel(t, 'ekyc', ekycStatus) : t('dashboard.ekycNotStarted') })}
          </Typography>
          {isEkycPending && (
            <Typography variant="body2" sx={{
              color: "text.secondary"
            }}>
              {t('dashboard.ekycUnderReview')}
            </Typography>
          )}
          {ekycStatus === 'rejected' && (
            <Typography variant="body2" color="error">
              {t('dashboard.ekycRejected')}
            </Typography>
          )}
          {(!ekycStatus || ekycStatus === 'not_started' || ekycStatus === 'unverified') && (
            <Typography variant="body2" sx={{
              color: "text.secondary"
            }}>
              {t('dashboard.ekycComplete')}
            </Typography>
          )}
        </Alert>
        {showButton && (
          <Button
            variant="contained"
            color="primary"
            href="/profile"
            sx={{ mt: 2 }}
          >
            {t('dashboard.ekycGoToProfile')}
          </Button>
        )}
      </Box>
    );
  }

  if (error && !membership && !isAdmin) {
    return (
      <Alert severity="error" sx={{ m: 3 }}>
        {error}
      </Alert>
    );
  }

  if (!membership && !isAdmin) {
    // User completed eKYC but hasn't enrolled in loyalty program yet
    // Show available rewards and current points (0)
    return (
      <Box>
        {successMessage && (
          <Alert severity="success" onClose={() => setSuccessMessage(null)} sx={{ mb: 2 }}>
            {successMessage}
          </Alert>
        )}
        <Box sx={{ mb: 4 }}>
          <Typography variant="h4" component="h1" gutterBottom sx={{ fontWeight: 700, color: 'primary.main' }}>
            {t('dashboard.title')}
          </Typography>
          <Typography variant="body1" sx={{
            color: "text.secondary"
          }}>
            {t('dashboard.guestSubtitle')}
          </Typography>
        </Box>
        {/* Current Points Card - Showing 0 for non-enrolled users */}
        <Card sx={{ mb: 4, background: 'var(--hotel-surface-raised)', color: 'var(--hotel-text)' }}>
          <CardContent sx={{ p: 3 }}>
            <Grid container spacing={3} sx={{
              alignItems: "center"
            }}>
              <Grid size={{ xs: 12, md: 6 }}>
                <Box sx={{ display: 'flex', alignItems: 'center', gap: 2 }}>
                  <Avatar sx={{ width: 64, height: 64, bgcolor: 'var(--hotel-hover)' }}>
                    <StarsIcon sx={{ fontSize: 32 }} />
                  </Avatar>
                  <Box>
                    <Typography variant="body2" sx={{ opacity: 0.9, mb: 0.5 }}>
                      {t('dashboard.pointsBalance')}
                    </Typography>
                    <Typography variant="h3" component="div" sx={{ fontWeight: 700 }}>
                      0
                    </Typography>
                  </Box>
                </Box>
              </Grid>
              <Grid size={{ xs: 12, md: 6 }}>
                <Alert severity="info" sx={{ bgcolor: 'var(--hotel-hover)', color: 'var(--hotel-text)', '& .MuiAlert-icon': { color: 'var(--hotel-text)' } }}>
                  <Typography variant="body2">
                    <strong>{t('dashboard.notEnrolledTitle')}</strong> {t('dashboard.notEnrolledBody')}
                  </Typography>
                </Alert>
              </Grid>
            </Grid>
          </CardContent>
        </Card>
        {/* Available Rewards */}
        <Box sx={{ mb: 3 }}>
          <Typography variant="h5" component="h2" gutterBottom sx={{ fontWeight: 600 }}>
            {t('dashboard.availableRewards')}
          </Typography>
          <Typography
            variant="body2"
            sx={{
              color: "text.secondary",
              marginBottom: "16px"
            }}>
            {t('dashboard.availableRewardsHint')}
          </Typography>
        </Box>
        {rewards.length === 0 ? (
          <Alert severity="info">
            {t('dashboard.noRewards')}
          </Alert>
        ) : (
          <Grid container spacing={3}>
            {rewards.map((reward) => {
              const tierConfig = getTierConfig(reward.minimum_tier_level ?? 1, colorMode);

              return (
                <Grid key={reward.id} size={{ xs: 12, sm: 6, md: 4 }}>
                  <Card
                    sx={{
                      height: '100%',
                      display: 'flex',
                      flexDirection: 'column',
                      position: 'relative',
                      transition: 'all 0.3s ease',
                      '&:hover': {
                        transform: 'translateY(-4px)',
                        boxShadow: 6,
                      },
                    }}
                  >
                    {/* Tier Badge */}
                    <Box
                      sx={{
                        position: 'absolute',
                        top: 10,
                        right: 10,
                        zIndex: 1,
                      }}
                    >
                      <Chip
                        label={tOr(tierConfig.nameKey, tierConfig.name)}
                        size="small"
                        sx={{
                          bgcolor: tierConfig.bgColor,
                          color: tierConfig.color,
                          fontWeight: 600,
                        }}
                      />
                    </Box>

                    {/* Stock Info */}
                    {reward.stock_quantity !== null && reward.stock_quantity !== undefined && (
                      <Box
                        sx={{
                          position: 'absolute',
                          top: 10,
                          left: 10,
                          zIndex: 1,
                        }}
                      >
                        <Chip
                          label={t('dashboard.stockLeft', { count: reward.stock_quantity })}
                          size="small"
                          color={reward.stock_quantity < 10 ? 'error' : 'default'}
                          sx={{ fontWeight: 600 }}
                        />
                      </Box>
                    )}

                    {/* Image/Icon */}
                    <Box
                      sx={{
                        height: 200,
                        background: reward.image_url
                          ? `url(${reward.image_url})`
                          : `color-mix(in srgb, ${tierConfig.color} 16%, var(--hotel-surface-raised))`,
                        backgroundSize: 'cover',
                        backgroundPosition: 'center',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'center',
                      }}
                    >
                      {!reward.image_url && (
                        <Box sx={{ fontSize: '5rem', opacity: 0.3 }}>
                          {CATEGORY_ICONS[reward.category] || <GiftIcon sx={{ fontSize: 80 }} />}
                        </Box>
                      )}
                    </Box>

                    <CardContent sx={{ flexGrow: 1, display: 'flex', flexDirection: 'column' }}>
                      <Box sx={{ mb: 2 }}>
                        <Typography variant="h6" component="h3" gutterBottom sx={{ fontWeight: 600 }}>
                          {reward.name}
                        </Typography>
                        <Typography
                          variant="body2"
                          sx={{
                            color: "text.secondary",
                            mb: 2
                          }}>
                          {reward.description}
                        </Typography>
                      </Box>

                      <Box sx={{ mt: 'auto' }}>
                        <Divider sx={{ mb: 2 }} />
                        <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', mb: 2 }}>
                          <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5 }}>
                            <StarsIcon sx={{ color: 'warning.main', fontSize: 20 }} />
                            <Typography variant="h6" component="div" sx={{ fontWeight: 700 }}>
                              {formatNumber(reward.points_cost)}
                            </Typography>
                            <Typography variant="caption" sx={{
                              color: "text.secondary"
                            }}>
                              {t('dashboard.pointsUnit')}
                            </Typography>
                          </Box>
                          {reward.monetary_value && (
                            <Typography
                              variant="body2"
                              sx={{
                                color: "success.main",
                                fontWeight: 600
                              }}>
                              {t('dashboard.valueSuffix', { symbol: currencySymbol, amount: formatNumber(reward.monetary_value) })}
                            </Typography>
                          )}
                        </Box>

                        <Button
                          fullWidth
                          variant="outlined"
                          disabled
                          startIcon={<LockIcon />}
                        >
                          {t('dashboard.joinToRedeem')}
                        </Button>
                      </Box>
                    </CardContent>
                  </Card>
                </Grid>
              );
            })}
          </Grid>
        )}
      </Box>
    );
  }

  // Admin View - Rewards Management
  if (isAdmin) {
    return (
      <Box>
        {successMessage && (
          <Alert severity="success" onClose={() => setSuccessMessage(null)} sx={{ mb: 2 }}>
            {successMessage}
          </Alert>
        )}
        {error && (
          <Alert severity="error" onClose={() => setError(null)} sx={{ mb: 2 }}>
            {error}
          </Alert>
        )}
        <Box sx={{ mb: { xs: 2.5, md: 4 }, display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 1.5 }}>
          <Box>
            <Typography variant="h4" component="h1" gutterBottom sx={{ fontWeight: 700, color: 'primary.main' }}>
              {t('dashboard.adminTitle')}
            </Typography>
            <Typography variant="body1" sx={{
              color: "text.secondary"
            }}>
              {t('dashboard.adminSubtitle')}
            </Typography>
          </Box>
          <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
            {allRewards.length > 0 && (
              <>
                <Button variant="outlined" size="small" onClick={() => void handleExportLoyaltyCsv()}>
                  {t('common:actions.exportCsv')}
                </Button>
                <Button variant="outlined" size="small" onClick={() => void handleExportLoyaltyPdf()}>
                  {t('common:actions.exportPdf')}
                </Button>
              </>
            )}
            <Button
              variant="contained"
              startIcon={<AddIcon />}
              onClick={handleCreateClick}
            >
              {t('dashboard.createReward')}
            </Button>
          </Box>
        </Box>
        <Card>
          {isPhone ? (
            <Box>
              {allRewards.map((reward) => (
                <Box
                  key={reward.id}
                  sx={{ borderBottom: '1px solid', borderColor: 'divider', '&:last-child': { borderBottom: 0 } }}
                >
                  <MobileCardRow
                    title={reward.name}
                    subtitle={t('dashboard.subtitlePts', { category: categoryLabel(reward.category), points: formatNumber(reward.points_cost) })}
                    meta={t('dashboard.metaStock', {
                      tier: tierName(reward.minimum_tier_level ?? 1),
                      stock: reward.stock_quantity !== null && reward.stock_quantity !== undefined ? formatNumber(reward.stock_quantity) : '∞',
                    }) + (reward.monetary_value ? t('dashboard.metaValue', { symbol: currencySymbol, amount: formatNumber(reward.monetary_value) }) : '')}
                    footer={
                      <>
                        <IconButton size="small" onClick={() => handleEditClick(reward)} color="primary" aria-label={t('dashboard.editRewardAria', { name: reward.name })}>
                          <EditIcon />
                        </IconButton>
                        <IconButton size="small" onClick={() => handleDeleteClick(reward)} color="error" aria-label={t('dashboard.deleteRewardAria', { name: reward.name })}>
                          <DeleteIcon />
                        </IconButton>
                      </>
                    }
                  />
                </Box>
              ))}
            </Box>
          ) : (
          <TableContainer>
            <Table>
              <TableHead>
                <TableRow>
                  <TableCell>{t('dashboard.colName')}</TableCell>
                  <TableCell>{t('dashboard.colCategory')}</TableCell>
                  <TableCell>{t('dashboard.colPointsCost')}</TableCell>
                  <TableCell>{t('dashboard.colMinTier')}</TableCell>
                  <TableCell>{t('dashboard.colStock')}</TableCell>
                  <TableCell>{t('dashboard.colValue')}</TableCell>
                  <TableCell>{t('dashboard.colActions')}</TableCell>
                </TableRow>
              </TableHead>
              <TableBody>
                {allRewards.map((reward) => (
                  <TableRow key={reward.id}>
                    <TableCell>
                      <Typography variant="body2" sx={{
                        fontWeight: 600
                      }}>
                        {reward.name}
                      </Typography>
                      <Typography variant="caption" sx={{
                        color: "text.secondary"
                      }}>
                        {reward.description}
                      </Typography>
                    </TableCell>
                    <TableCell>
                      <Chip
                        icon={CATEGORY_ICONS[reward.category]}
                        label={categoryLabel(reward.category)}
                        size="small"
                      />
                    </TableCell>
                    <TableCell>{formatNumber(reward.points_cost)}</TableCell>
                    <TableCell>
                      <Chip
                        label={tierName(reward.minimum_tier_level ?? 1)}
                        size="small"
                        sx={{
                          bgcolor: getTierConfig(reward.minimum_tier_level ?? 1, colorMode).bgColor,
                          color: getTierConfig(reward.minimum_tier_level ?? 1, colorMode).color,
                        }}
                      />
                    </TableCell>
                    <TableCell>
                      {reward.stock_quantity !== null && reward.stock_quantity !== undefined ? formatNumber(reward.stock_quantity) : '∞'}
                    </TableCell>
                    <TableCell>
                      {reward.monetary_value ? `${currencySymbol}${formatNumber(reward.monetary_value)}` : '-'}
                    </TableCell>
                    <TableCell>
                      <IconButton size="small" onClick={() => handleEditClick(reward)} color="primary" aria-label={t('dashboard.editRewardAria', { name: reward.name })}>
                        <EditIcon />
                      </IconButton>
                      <IconButton size="small" onClick={() => handleDeleteClick(reward)} color="error" aria-label={t('dashboard.deleteRewardAria', { name: reward.name })}>
                        <DeleteIcon />
                      </IconButton>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </TableContainer>
          )}
        </Card>
        {/* Edit/Create Dialog */}
        <Dialog open={editDialogOpen} onClose={() => setEditDialogOpen(false)} maxWidth="sm" fullWidth>
          <DialogTitle>
            {editingReward.id ? t('dashboard.editReward') : t('dashboard.createReward')}
          </DialogTitle>
          <DialogContent>
            <Grid container spacing={2} sx={{ mt: 1 }}>
              <Grid size={12}>
                <TextField
                  fullWidth
                  label={t('dashboard.fieldName')}
                  value={editingReward.name || ''}
                  onChange={(e) => setEditingReward({ ...editingReward, name: e.target.value })}
                />
              </Grid>
              <Grid size={12}>
                <TextField
                  fullWidth
                  label={t('dashboard.fieldDescription')}
                  multiline
                  rows={3}
                  value={editingReward.description || ''}
                  onChange={(e) => setEditingReward({ ...editingReward, description: e.target.value })}
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  label={t('dashboard.fieldCategory')}
                  select
                  value={editingReward.category || 'service'}
                  onChange={(e) => setEditingReward({ ...editingReward, category: e.target.value as LoyaltyReward['category'] })}
                  slotProps={{
                    select: { native: true }
                  }}
                >
                  <option value="service">{t('categories.service')}</option>
                  <option value="room_upgrade">{t('categories.room_upgrade')}</option>
                  <option value="dining">{t('categories.dining')}</option>
                  <option value="spa">{t('categories.spa')}</option>
                  <option value="discount">{t('categories.discount')}</option>
                  <option value="gift">{t('categories.gift')}</option>
                  <option value="experience">{t('categories.experience')}</option>
                </TextField>
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  label={t('dashboard.fieldPointsCost')}
                  type="number"
                  value={editingReward.points_cost || 0}
                  onChange={(e) => setEditingReward({ ...editingReward, points_cost: parseInt(e.target.value) })}
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  label={t('dashboard.fieldMinTier')}
                  type="number"
                  value={editingReward.minimum_tier_level || 1}
                  onChange={(e) => setEditingReward({ ...editingReward, minimum_tier_level: parseInt(e.target.value) })}
                  slotProps={{
                    htmlInput: { min: 1, max: 4 }
                  }}
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  label={t('dashboard.fieldStock')}
                  type="number"
                  value={editingReward.stock_quantity || ''}
                  onChange={(e) => setEditingReward({ ...editingReward, stock_quantity: e.target.value ? parseInt(e.target.value) : undefined })}
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  label={t('dashboard.fieldMonetary', { symbol: currencySymbol })}
                  type="number"
                  value={editingReward.monetary_value || ''}
                  onChange={(e) => setEditingReward({ ...editingReward, monetary_value: e.target.value ? parseFloat(e.target.value) : undefined })}
                />
              </Grid>
              <Grid size={12}>
                <TextField
                  fullWidth
                  label={t('dashboard.fieldTerms')}
                  multiline
                  rows={2}
                  value={editingReward.terms_conditions || ''}
                  onChange={(e) => setEditingReward({ ...editingReward, terms_conditions: e.target.value })}
                />
              </Grid>
            </Grid>
          </DialogContent>
          <DialogActions sx={{ px: { xs: 2, sm: 3 }, pb: { xs: 'calc(16px + var(--sab, 0px))', sm: 2 } }}>
            <Button onClick={() => setEditDialogOpen(false)}>{t('common:actions.cancel')}</Button>
            <Button onClick={handleSaveReward} variant="contained" disabled={loading}>
              {editingReward.id ? t('common:actions.update') : t('common:actions.create')}
            </Button>
          </DialogActions>
        </Dialog>
        {/* Delete Confirmation Dialog */}
        <Dialog open={deleteDialogOpen} onClose={() => setDeleteDialogOpen(false)}>
          <DialogTitle>{t('dashboard.deleteTitle')}</DialogTitle>
          <DialogContent>
            <Typography>
              {t('dashboard.deleteConfirm', { name: selectedReward?.name ?? '' })}
            </Typography>
          </DialogContent>
          <DialogActions sx={{ px: { xs: 2, sm: 3 }, pb: { xs: 'calc(16px + var(--sab, 0px))', sm: 2 } }}>
            <Button onClick={() => setDeleteDialogOpen(false)}>{t('common:actions.cancel')}</Button>
            <Button onClick={handleDeleteConfirm} color="error" variant="contained" disabled={loading}>
              {t('common:actions.delete')}
            </Button>
          </DialogActions>
        </Dialog>
      </Box>
    );
  }

  // All `!membership && !isAdmin` and isAdmin-only branches have returned above,
  // so at this point membership must be present.
  if (!membership) return null;

  const tierConfig = getTierConfig(membership.tier_level, colorMode);
  const tierProgress = getTierProgress(membership);

  return (
    <Box>
      {/* Success/Error Messages */}
      {successMessage && (
        <Alert severity="success" onClose={() => setSuccessMessage(null)} sx={{ mb: 2 }}>
          {successMessage}
        </Alert>
      )}
      {error && (
        <Alert severity="error" onClose={() => setError(null)} sx={{ mb: 2 }}>
          {error}
        </Alert>
      )}
      {/* Header */}
      <Box sx={{ mb: { xs: 2, md: 4 }, display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', flexWrap: 'wrap', gap: 1.5 }}>
        <Box>
          <Typography variant="h4" component="h1" gutterBottom sx={{ fontWeight: 700, color: 'primary.main' }}>
            {t('dashboard.title')}
          </Typography>
          <Typography variant="body1" sx={{
            color: "text.secondary"
          }}>
            {t('dashboard.memberSubtitle')}
          </Typography>
        </Box>
        {membership.recent_transactions.length > 0 && (
          <Box sx={{ display: 'flex', gap: 1 }}>
            <Button variant="outlined" size="small" onClick={() => void handleExportLoyaltyCsv()}>
              {t('common:actions.exportCsv')}
            </Button>
            <Button variant="outlined" size="small" onClick={() => void handleExportLoyaltyPdf()}>
              {t('common:actions.exportPdf')}
            </Button>
          </Box>
        )}
      </Box>
      {/* Tier Status Card */}
      <Card
        sx={{
          mb: 3,
          background: tierConfig.gradient,
          color: 'var(--hotel-text)',
          position: 'relative',
          overflow: 'hidden',
        }}
      >
        <Box
          sx={{
            position: 'absolute',
            top: -50,
            right: -50,
            fontSize: '200px',
            opacity: 0.1,
          }}
        >
          {tierConfig.icon}
        </Box>
        <CardContent sx={{ position: 'relative', zIndex: 1, p: { xs: 2, sm: 3 } }}>
          <Grid container spacing={{ xs: 2, sm: 3 }} sx={{
            alignItems: "center"
          }}>
            <Grid size={{ xs: 12, md: 4 }}>
              <Box sx={{ display: 'flex', alignItems: 'center', mb: { xs: 1, sm: 2 } }}>
                <Avatar
                  sx={{
                    width: { xs: 56, sm: 80 },
                    height: { xs: 56, sm: 80 },
                    bgcolor: 'var(--hotel-hover)',
                    fontSize: { xs: '2rem', sm: '3rem' },
                    mr: 2,
                  }}
                >
                  {tierConfig.icon}
                </Avatar>
                <Box>
                  <Typography variant="h5" component="div" sx={{ fontWeight: 700 }}>
                    {t('dashboard.tierMember', { tier: tierName(membership.tier_level) })}
                  </Typography>
                  <Typography variant="body2" sx={{ opacity: 0.9 }}>
                    {t('dashboard.memberSince', { date: formatDate(membership.enrolled_date) })}
                  </Typography>
                  <Typography variant="caption" sx={{ opacity: 0.8 }}>
                    #{membership.membership_number}
                  </Typography>
                </Box>
              </Box>
            </Grid>

            <Grid size={{ xs: 12, md: 4 }}>
              <Box sx={{ textAlign: 'center' }}>
                <Typography variant="h3" component="div" sx={{ fontWeight: 700, mb: 1 }}>
                  {formatNumber(membership.points_balance)}
                </Typography>
                <Typography variant="body1" sx={{ opacity: 0.9 }}>
                  {t('dashboard.availablePoints')}
                </Typography>
                <Typography variant="caption" sx={{ opacity: 0.7 }}>
                  {t('dashboard.lifetimePoints', { count: formatNumber(membership.lifetime_points) })}
                </Typography>
              </Box>
            </Grid>

            <Grid size={{ xs: 12, md: 4 }}>
              {membership.next_tier ? (
                <Box>
                  <Box sx={{ display: 'flex', justifyContent: 'space-between', mb: 1 }}>
                    <Typography variant="body2">
                      {t('dashboard.progressTo', { tier: membership.next_tier.tier_name })}
                    </Typography>
                    <Typography variant="body2" sx={{ fontWeight: 600 }}>
                      {Math.round(tierProgress)}%
                    </Typography>
                  </Box>
                  <LinearProgress
                    variant="determinate"
                    value={tierProgress}
                    aria-label={t('dashboard.progressTo', { tier: membership.next_tier.tier_name })}
                    sx={{
                      height: 10,
                      borderRadius: 5,
                      bgcolor: 'var(--hotel-active)',
                      '& .MuiLinearProgress-bar': {
                        bgcolor: 'var(--hotel-text)',
                        borderRadius: 5,
                      },
                    }}
                  />
                  <Typography variant="caption" sx={{ opacity: 0.8, mt: 1, display: 'block' }}>
                    {t('dashboard.morePointsNeeded', { count: formatNumber(membership.points_to_next_tier || 0) })}
                  </Typography>
                </Box>
              ) : (
                <Box sx={{ textAlign: 'center' }}>
                  <TrophyIcon sx={{ fontSize: 48, mb: 1 }} />
                  <Typography variant="body1">
                    {t('dashboard.highestTier')}
                  </Typography>
                </Box>
              )}
            </Grid>
          </Grid>
        </CardContent>
      </Card>
      {/* Tabs */}
      <Card sx={{ mb: 3 }}>
        <Box sx={{ borderBottom: 1, borderColor: 'divider', px: { xs: 1, sm: 0 }, py: { xs: 0.75, sm: 0 } }}>
          <ResponsiveTabs
            tabs={[
              { value: '0', label: t('dashboard.tabRewards'), icon: <GiftIcon /> },
              { value: '1', label: t('dashboard.tabBenefits'), icon: <TrophyIcon /> },
              { value: '2', label: t('dashboard.tabHistory'), icon: <HistoryIcon /> },
            ] satisfies ResponsiveTabItem[]}
            value={String(activeTab)}
            onChange={(value) => setActiveTab(Number(value))}
            ariaLabel={t('dashboard.title')}
            idPrefix="loyalty"
          />
        </Box>
      </Card>
      {/* Rewards Catalog Tab */}
      <TabPanel value={activeTab} index={0}>
        {/* Category Filter */}
        <Box
          sx={{
            mb: 3,
            display: 'flex',
            gap: 1,
            flexWrap: { xs: 'nowrap', sm: 'wrap' },
            overflowX: { xs: 'auto', sm: 'visible' },
            scrollbarWidth: 'none',
            '&::-webkit-scrollbar': { display: 'none' },
            '& .MuiChip-root': { flexShrink: 0 },
          }}
        >
          <Chip
            label={t('dashboard.allRewards')}
            onClick={() => setFilterCategory('all')}
            color={filterCategory === 'all' ? 'primary' : 'default'}
            sx={{ fontWeight: filterCategory === 'all' ? 600 : 400 }}
          />
          {categories.map((category) => (
            <Chip
              key={category}
              icon={CATEGORY_ICONS[category]}
              label={categoryLabel(category)}
              onClick={() => setFilterCategory(category)}
              color={filterCategory === category ? 'primary' : 'default'}
              sx={{ fontWeight: filterCategory === category ? 600 : 400 }}
            />
          ))}
        </Box>

        {/* Rewards Grid */}
        <Grid container spacing={3}>
          {filteredRewards.map((reward) => {
            const canRedeem = rewardIsRedeemable(reward, membership);
            const isLocked = isTierLocked(reward, membership);

            return (
              <Grid key={reward.id} size={{ xs: 12, sm: 6, md: 4 }}>
                <Card
                  sx={{
                    height: '100%',
                    display: 'flex',
                    flexDirection: 'column',
                    position: 'relative',
                    transition: 'all 0.3s ease',
                    opacity: isLocked ? 0.6 : 1,
                    '&:hover': {
                      transform: isLocked ? 'none' : 'translateY(-4px)',
                      boxShadow: isLocked ? undefined : 6,
                    },
                  }}
                >
                  {isLocked && (
                    <Box
                      sx={{
                        position: 'absolute',
                        top: 10,
                        right: 10,
                        zIndex: 1,
                      }}
                    >
                      <Tooltip title={t('dashboard.requiresTier', { tier: tierName(reward.minimum_tier_level ?? 1) })}>
                        <Chip
                          icon={<LockIcon />}
                          label={tierName(reward.minimum_tier_level ?? 1)}
                          size="small"
                          sx={{
                            bgcolor: 'var(--hotel-surface-sunken)',
                            color: 'var(--hotel-text)',
                            border: '1px solid var(--hotel-border)',
                          }}
                        />
                      </Tooltip>
                    </Box>
                  )}

                  {reward.stock_quantity !== null && reward.stock_quantity !== undefined && (
                    <Box
                      sx={{
                        position: 'absolute',
                        top: 10,
                        left: 10,
                        zIndex: 1,
                      }}
                    >
                      <Chip
                        label={t('dashboard.stockLeft', { count: reward.stock_quantity })}
                        size="small"
                        color={reward.stock_quantity < 10 ? 'error' : 'default'}
                        sx={{ fontWeight: 600 }}
                      />
                    </Box>
                  )}

                  <Box
                    sx={{
                      height: 200,
                      background: reward.image_url
                        ? `url(${reward.image_url})`
                        : `color-mix(in srgb, ${getTierConfig(reward.minimum_tier_level ?? 1, colorMode).color} 16%, var(--hotel-surface-raised))`,
                      backgroundSize: 'cover',
                      backgroundPosition: 'center',
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                    }}
                  >
                    {!reward.image_url && (
                      <Box sx={{ fontSize: '5rem', opacity: 0.3 }}>
                        {CATEGORY_ICONS[reward.category] || <GiftIcon sx={{ fontSize: 80 }} />}
                      </Box>
                    )}
                  </Box>

                  <CardContent sx={{ flexGrow: 1, display: 'flex', flexDirection: 'column' }}>
                    <Box sx={{ mb: 2 }}>
                      <Typography variant="h6" component="h2" gutterBottom sx={{ fontWeight: 600 }}>
                        {reward.name}
                      </Typography>
                      <Typography
                        variant="body2"
                        sx={{
                          color: "text.secondary",
                          mb: 2
                        }}>
                        {reward.description}
                      </Typography>
                    </Box>

                    <Box sx={{ mt: 'auto' }}>
                      <Divider sx={{ mb: 2 }} />
                      <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', mb: 2 }}>
                        <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5 }}>
                          <StarsIcon sx={{ color: 'warning.main', fontSize: 20 }} />
                          <Typography variant="h6" component="div" sx={{ fontWeight: 700 }}>
                            {formatNumber(reward.points_cost)}
                          </Typography>
                          <Typography variant="caption" sx={{
                            color: "text.secondary"
                          }}>
                            {t('dashboard.pointsUnit')}
                          </Typography>
                        </Box>
                        {reward.monetary_value && (
                          <Typography variant="caption" sx={{
                            color: "text.secondary"
                          }}>
                            {t('dashboard.value', { symbol: currencySymbol, amount: formatNumber(reward.monetary_value) })}
                          </Typography>
                        )}
                      </Box>

                      <Button
                        fullWidth
                        variant={canRedeem ? 'contained' : 'outlined'}
                        disabled={!canRedeem || loading}
                        onClick={() => handleRedeemClick(reward)}
                        startIcon={isLocked ? <LockIcon /> : <RedeemIcon />}
                      >
                        {isLocked
                          ? t('dashboard.tierLocked')
                          : !canRedeem
                          ? t('dashboard.insufficientPoints')
                          : t('dashboard.redeemNow')}
                      </Button>

                      {reward.terms_conditions && (
                        <>
                          <Box sx={{ mt: 1, display: 'flex', alignItems: 'center' }}>
                            <Tooltip title={reward.terms_conditions}>
                              <IconButton
                                size="small"
                                aria-label={t('dashboard.termsLabel')}
                                aria-expanded={expandedTermsId === reward.id}
                                onClick={() => setExpandedTermsId((curr) => (curr === reward.id ? null : reward.id))}
                                sx={{ minWidth: { xs: 44 }, minHeight: { xs: 44 } }}
                              >
                                <InfoIcon fontSize="small" />
                              </IconButton>
                            </Tooltip>
                          </Box>
                          <Collapse in={expandedTermsId === reward.id} unmountOnExit>
                            <Typography variant="caption" sx={{ color: 'text.secondary', display: 'block', pt: 0.5 }}>
                              {reward.terms_conditions}
                            </Typography>
                          </Collapse>
                        </>
                      )}
                    </Box>
                  </CardContent>
                </Card>
              </Grid>
            );
          })}
        </Grid>

        {filteredRewards.length === 0 && (
          <Alert severity="info">
            {t('dashboard.noRewardsInCategory')}
          </Alert>
        )}
      </TabPanel>
      {/* Benefits Tab */}
      <TabPanel value={activeTab} index={1}>
        <Grid container spacing={3}>
          <Grid size={{ xs: 12, md: 6 }}>
            <Card>
              <CardContent>
                <Typography variant="h6" component="h2" gutterBottom sx={{ fontWeight: 600, display: 'flex', alignItems: 'center', gap: 1 }}>
                  <TrophyIcon color="primary" />
                  {t('dashboard.currentTierBenefits')}
                </Typography>
                <List>
                  {membership.current_tier_benefits.map((benefit, index) => (
                    <ListItem key={index}>
                      <ListItemAvatar>
                        <Avatar sx={{ bgcolor: tierConfig.bgColor, color: tierConfig.color }}>
                          <CheckCircleIcon />
                        </Avatar>
                      </ListItemAvatar>
                      <ListItemText primary={benefit} />
                    </ListItem>
                  ))}
                </List>
              </CardContent>
            </Card>
          </Grid>

          {membership.next_tier && (
            <Grid size={{ xs: 12, md: 6 }}>
              <Card sx={{ border: 2, borderColor: 'primary.main' }}>
                <CardContent>
                  <Typography variant="h6" component="h2" gutterBottom sx={{ fontWeight: 600, display: 'flex', alignItems: 'center', gap: 1 }}>
                    <TrendingUpIcon color="primary" />
                    {t('dashboard.unlockAt', { tier: membership.next_tier.tier_name })}
                  </Typography>
                  <Box sx={{ mb: 2 }}>
                    <LinearProgress
                      variant="determinate"
                      value={tierProgress}
                      aria-label={t('dashboard.progressTo', { tier: membership.next_tier.tier_name })}
                      sx={{ height: 8, borderRadius: 4, mb: 1 }}
                    />
                    <Typography variant="body2" sx={{
                      color: "text.secondary"
                    }}>
                      {t('dashboard.pointsAway', { count: formatNumber(membership.points_to_next_tier || 0) })}
                    </Typography>
                  </Box>
                  <Alert severity="info" icon={<TrophyIcon />}>
                    {t('dashboard.multiplierAlert', { multiplier: membership.next_tier.points_multiplier, tier: membership.next_tier.tier_name })}
                  </Alert>
                </CardContent>
              </Card>
            </Grid>
          )}

          {/* Tier Comparison */}
          <Grid size={12}>
            <Card>
              <CardContent>
                <Typography variant="h6" component="h2" gutterBottom sx={{ fontWeight: 600 }}>
                  {t('dashboard.tierComparison')}
                </Typography>
                <Grid container spacing={2}>
                  {[1, 2, 3, 4].map((tier) => {
                    const config = getTierConfig(tier, colorMode);
                    const isCurrent = tier === membership.tier_level;
                    const isLocked = tier > membership.tier_level;

                    return (
                      <Grid key={tier} size={{ xs: 12, sm: 6, md: 3 }}>
                        <Card
                          sx={{
                            background: isCurrent ? config.gradient : undefined,
                            color: isCurrent ? config.color : undefined,
                            border: isCurrent ? 3 : 1,
                            borderColor: isCurrent ? config.color : 'divider',
                            opacity: isLocked ? 0.7 : 1,
                          }}
                        >
                          <CardContent>
                            <Box sx={{ textAlign: 'center' }}>
                              <Typography variant="h2" component="div">{config.icon}</Typography>
                              <Typography variant="h6" component="h3" sx={{ fontWeight: 600, mt: 1 }}>
                                {tOr(config.nameKey, config.name)}
                              </Typography>
                              {isCurrent && (
                                <Chip
                                  label={t('dashboard.current')}
                                  size="small"
                                  sx={{ mt: 1, bgcolor: 'var(--hotel-active)', color: 'var(--hotel-text)' }}
                                />
                              )}
                              {isLocked && (
                                <Chip
                                  icon={<LockIcon />}
                                  label={t('dashboard.locked')}
                                  size="small"
                                  sx={{ mt: 1 }}
                                />
                              )}
                            </Box>
                          </CardContent>
                        </Card>
                      </Grid>
                    );
                  })}
                </Grid>
              </CardContent>
            </Card>
          </Grid>
        </Grid>
      </TabPanel>
      {/* Points History Tab */}
      <TabPanel value={activeTab} index={2}>
        <Card>
          <CardContent>
            <Typography variant="h6" component="h2" gutterBottom sx={{ fontWeight: 600, mb: 3 }}>
              {t('dashboard.recentTransactions')}
            </Typography>
            <List>
              {membership.recent_transactions.map((transaction, index) => {
                const isEarn = transaction.transaction_type === 'earn';
                const isRedeem = transaction.transaction_type === 'redeem';

                return (
                  <React.Fragment key={transaction.id}>
                    {index > 0 && <Divider />}
                    <ListItem>
                      <ListItemAvatar>
                        <Avatar
                          sx={{
                            bgcolor: isEarn ? 'var(--hotel-success-bg)' : isRedeem ? 'var(--hotel-danger-bg)' : 'var(--hotel-neutral-bg)',
                            color: isEarn ? 'var(--hotel-success)' : isRedeem ? 'var(--hotel-danger)' : 'var(--hotel-text-secondary)',
                          }}
                        >
                          {isEarn ? <TrendingUpIcon /> : <RedeemIcon />}
                        </Avatar>
                      </ListItemAvatar>
                      <ListItemText
                        primary={
                          <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                            <Typography variant="body1">
                              {transaction.description || tOr(`dashboard.txTypes.${transaction.transaction_type}`, formatStatusLabel(transaction.transaction_type))}
                            </Typography>
                            <Typography
                              variant="h6"
                              component="div"
                              sx={{
                                color: isEarn ? 'success.main' : 'error.main',
                                fontWeight: 600,
                              }}
                            >
                              {isEarn ? '+' : ''}{formatNumber(transaction.points_amount)}
                            </Typography>
                          </Box>
                        }
                        secondary={
                          <Box sx={{ display: 'flex', justifyContent: 'space-between', mt: 0.5 }}>
                            <Typography variant="caption" sx={{
                              color: "text.secondary"
                            }}>
                              {formatDate(transaction.created_at)}
                            </Typography>
                            <Typography variant="caption" sx={{
                              color: "text.secondary"
                            }}>
                              {t('dashboard.balance', { amount: formatNumber(transaction.balance_after) })}
                            </Typography>
                          </Box>
                        }
                      />
                    </ListItem>
                  </React.Fragment>
                );
              })}
            </List>

            {membership.recent_transactions.length === 0 && (
              <Alert severity="info">
                {t('dashboard.noTransactions')}
              </Alert>
            )}
          </CardContent>
        </Card>
      </TabPanel>
      {/* Redeem Dialog */}
      <Dialog
        open={redeemDialogOpen}
        onClose={() => setRedeemDialogOpen(false)}
        maxWidth="sm"
        fullWidth
      >
        <DialogTitle>
          {t('dashboard.redeemTitle')}
        </DialogTitle>
        <DialogContent>
          {selectedReward && (
            <Box>
              <Typography variant="h6" component="h3" gutterBottom>
                {selectedReward.name}
              </Typography>
              <Typography
                variant="body2"
                sx={{
                  color: "text.secondary",
                  marginBottom: "16px"
                }}>
                {selectedReward.description}
              </Typography>

              <Box sx={{ bgcolor: 'background.default', p: 2, borderRadius: 2, mb: 2 }}>
                <Typography variant="body2" gutterBottom>
                  {t('dashboard.pointsToDeduct')}
                </Typography>
                <Typography variant="h5" component="div" sx={{ fontWeight: 700, color: 'primary.main' }}>
                  {t('dashboard.pointsCount', { count: formatNumber(selectedReward.points_cost) })}
                </Typography>
                <Typography variant="caption" sx={{
                  color: "text.secondary"
                }}>
                  {t('dashboard.newBalance', { count: formatNumber((membership?.points_balance || 0) - selectedReward.points_cost) })}
                </Typography>
              </Box>

              <TextField
                fullWidth
                label={t('dashboard.notesLabel')}
                multiline
                rows={3}
                value={redeemNotes}
                onChange={(e) => setRedeemNotes(e.target.value)}
                placeholder={t('dashboard.notesPlaceholder')}
                sx={{ mb: 2 }}
              />

              {selectedReward.terms_conditions && (
                <Alert severity="info" icon={<InfoIcon />}>
                  <Typography variant="caption">
                    <strong>{t('dashboard.termsLabel')}</strong> {selectedReward.terms_conditions}
                  </Typography>
                </Alert>
              )}
            </Box>
          )}
        </DialogContent>
        <DialogActions sx={{ px: { xs: 2, sm: 3 }, pb: { xs: 'calc(16px + var(--sab, 0px))', sm: 2 } }}>
          <Button onClick={() => setRedeemDialogOpen(false)}>
            {t('common:actions.cancel')}
          </Button>
          <Button
            onClick={handleRedeemConfirm}
            variant="contained"
            disabled={loading}
            startIcon={loading ? <CircularProgress size={18} color="inherit" /> : <RedeemIcon />}
          >
            {t('dashboard.confirmRedemption')}
          </Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
};

export default LoyaltyDashboard;
