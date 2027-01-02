import { useCallback, useMemo } from "react";
import ArchiveIcon from "@mui/icons-material/Archive";
import CampaignOutlinedIcon from "@mui/icons-material/CampaignOutlined";
import CancelOutlinedIcon from "@mui/icons-material/CancelOutlined";
import ConfirmationNumberOutlinedIcon from "@mui/icons-material/ConfirmationNumberOutlined";
import ContentCopyIcon from "@mui/icons-material/ContentCopy";
import EditIcon from "@mui/icons-material/Edit";
import InsightsOutlinedIcon from "@mui/icons-material/InsightsOutlined";
import LockOutlinedIcon from "@mui/icons-material/LockOutlined";
import PauseCircleOutlineIcon from "@mui/icons-material/PauseCircleOutlined";
import PlayCircleOutlineIcon from "@mui/icons-material/PlayCircleOutlined";
import PublicOutlinedIcon from "@mui/icons-material/PublicOutlined";
import ScienceOutlinedIcon from "@mui/icons-material/ScienceOutlined";
import {
  Box,
  Button,
  Chip,
  IconButton,
  LinearProgress,
  Stack,
  TablePagination,
  Tooltip,
  Typography,
} from "@mui/material";
import type { Promotion, PromotionLifecycle, PromotionLifecycleAction } from "../types";
import { formatPromotionDate, formatPromotionDiscount } from "../utils";
import { statusLabel, useTranslation } from "../../../i18n";
import { LogoLoader } from "../../../components";
import { ActionsMenu } from "../../../components/common/ActionsMenu";
import { DataTable, type ColumnDef } from "../../../components/data-table/DataTable";
import { MobileCardRow } from "../../../components/data-table/MobileCardRow";

interface PromotionAdminTableProps {
  promotions: Promotion[];
  total: number;
  page: number;
  pageSize: number;
  isLoading: boolean;
  canManage: boolean;
  canApprove: boolean;
  isTransitioning: boolean;
  isCloning?: boolean;
  onEdit: (promotion: Promotion) => void;
  onClone?: (promotion: Promotion) => void;
  onSimulate?: (promotion: Promotion) => void;
  onViewVouchers?: (promotion: Promotion) => void;
  onViewPerformance?: (promotion: Promotion) => void;
  onCancel: (promotion: Promotion) => void;
  onTransition: (
    promotion: Promotion,
    action: PromotionLifecycleAction,
  ) => void;
  onPageChange: (page: number) => void;
  onPageSizeChange: (pageSize: number) => void;
}

export const lifecycleColor: Record<
  PromotionLifecycle,
  "default" | "info" | "success" | "warning" | "error"
> = {
  draft: "default",
  scheduled: "info",
  live: "success",
  paused: "warning",
  expired: "default",
  cancelled: "error",
  archived: "default",
};

export function PromotionAdminTable({
  promotions,
  total,
  page,
  pageSize,
  isLoading,
  canManage,
  canApprove,
  isTransitioning,
  isCloning = false,
  onEdit,
  onClone,
  onSimulate,
  onViewVouchers,
  onViewPerformance,
  onCancel,
  onTransition,
  onPageChange,
  onPageSizeChange,
}: PromotionAdminTableProps) {
  const { t } = useTranslation('promotions');

  const rowActions = useCallback(
    (promotion: Promotion) => (
      <>
        {onSimulate ? (
          <Tooltip title={t('campaigns.simulate')}>
            <IconButton
              size="small"
              aria-label={t('campaigns.simulate')}
              onClick={() => onSimulate(promotion)}
            >
              <ScienceOutlinedIcon fontSize="small" />
            </IconButton>
          </Tooltip>
        ) : null}
        {onViewVouchers ? (
          <Tooltip title={t('campaigns.viewVouchers')}>
            <IconButton size="small" onClick={() => onViewVouchers(promotion)}>
              <ConfirmationNumberOutlinedIcon fontSize="small" />
            </IconButton>
          </Tooltip>
        ) : null}
        {onViewPerformance ? (
          <Tooltip title={t('campaigns.viewPerformance')}>
            <IconButton size="small" onClick={() => onViewPerformance(promotion)}>
              <InsightsOutlinedIcon fontSize="small" />
            </IconButton>
          </Tooltip>
        ) : null}
        {canManage ? (
          <>
            <Tooltip title={t('common:actions.edit')}>
              <IconButton size="small" onClick={() => onEdit(promotion)}>
                <EditIcon fontSize="small" />
              </IconButton>
            </Tooltip>
            {onClone ? (
              <Tooltip title={t('campaigns.clone')}>
                <IconButton
                  size="small"
                  disabled={isCloning}
                  aria-label={t('campaigns.clone')}
                  onClick={() => onClone(promotion)}
                >
                  <ContentCopyIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            ) : null}
            {canApprove &&
            (promotion.status === "draft" ||
            promotion.status === "paused") ? (
              <Tooltip title={t('campaigns.publish')}>
                <IconButton
                  size="small"
                  color="success"
                  disabled={isTransitioning}
                  onClick={() => onTransition(promotion, "publish")}
                >
                  <PlayCircleOutlineIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            ) : null}
            {promotion.status === "published" ? (
              <Tooltip title={t('campaigns.pause')}>
                <IconButton
                  size="small"
                  color="warning"
                  disabled={isTransitioning}
                  onClick={() => onTransition(promotion, "pause")}
                >
                  <PauseCircleOutlineIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            ) : null}
            {promotion.status === "draft" ||
            promotion.status === "published" ||
            promotion.status === "paused" ? (
              <Tooltip title={t('campaigns.cancel')}>
                <IconButton
                  size="small"
                  color="error"
                  disabled={isTransitioning}
                  onClick={() => onCancel(promotion)}
                >
                  <CancelOutlinedIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            ) : null}
            {promotion.status !== "archived" &&
            promotion.status !== "cancelled" ? (
              <Tooltip title={t('campaigns.archive')}>
                <IconButton
                  size="small"
                  disabled={isTransitioning}
                  onClick={() => onTransition(promotion, "archive")}
                >
                  <ArchiveIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            ) : null}
          </>
        ) : (
          <Typography variant="caption" sx={{ color: "text.secondary" }}>
            {t('campaigns.readOnly')}
          </Typography>
        )}
      </>
    ),
    [canApprove, canManage, isCloning, isTransitioning, onCancel, onClone, onEdit, onSimulate, onTransition, onViewPerformance, onViewVouchers, t],
  );

  const columns = useMemo<ColumnDef<Promotion>[]>(
    () => [
      {
        accessorKey: 'name',
        header: t('campaigns.colPromotion'),
        cell: ({ row }) => {
          const promotion = row.original;
          return (
            <>
              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                {promotion.name}
              </Typography>
              <Stack
                direction="row"
                spacing={0.75}
                sx={{ alignItems: "center", mt: 0.5 }}
              >
                <Chip
                  size="small"
                  variant="outlined"
                  label={promotion.slug}
                  sx={{
                    height: 22,
                    maxWidth: 170,
                    fontFamily: "monospace",
                    "& .MuiChip-label": { px: 0.75 },
                  }}
                />
                {promotion.description ? (
                  <Typography
                    variant="caption"
                    noWrap
                    sx={{ color: "text.secondary", maxWidth: 180 }}
                  >
                    {promotion.description}
                  </Typography>
                ) : null}
              </Stack>
            </>
          );
        },
      },
      {
        accessorKey: 'promotion_kind',
        header: t('campaigns.colType'),
        cell: ({ row }) => (
          <Chip
            size="small"
            variant="outlined"
            label={
              row.original.promotion_kind === "voucher"
                ? t('campaigns.voucherOffer')
                : t('campaigns.deal')
            }
          />
        ),
      },
      {
        id: 'discount',
        header: t('campaigns.colDiscount'),
        accessorFn: (row) => formatPromotionDiscount(row, t),
        cell: ({ row }) => {
          const promotion = row.original;
          return (
            <>
              <Typography variant="body2" sx={{ fontWeight: 700, color: "primary.main" }}>
                {formatPromotionDiscount(promotion, t)}
              </Typography>
              {promotion.min_nights ? (
                <Typography variant="caption" sx={{ color: "text.secondary" }}>
                  {t('campaigns.minNights', { count: promotion.min_nights })}
                </Typography>
              ) : null}
            </>
          );
        },
      },
      {
        id: 'status',
        header: t('campaigns.colStatus'),
        accessorFn: (row) =>
          row.lifecycle ?? (row.status === "published" ? "live" : row.status),
        cell: ({ row }) => {
          const promotion = row.original;
          const availabilityEnd = formatPromotionDate(promotion.claim_ends_at);
          const lifecycle: PromotionLifecycle =
            promotion.lifecycle ??
            (promotion.status === "published" ? "live" : promotion.status);
          return (
            <>
              <Chip
                size="small"
                label={statusLabel(t, 'promotion', lifecycle)}
                color={lifecycleColor[lifecycle] ?? "default"}
              />
              {availabilityEnd ? (
                <Typography
                  variant="caption"
                  sx={{ color: "text.secondary", display: "block", mt: 0.5 }}
                >
                  {t('campaigns.untilDate', { date: availabilityEnd })}
                </Typography>
              ) : null}
            </>
          );
        },
      },
      {
        accessorKey: 'claimed_count',
        header: t('campaigns.colClaims'),
        cell: ({ row }) => {
          const promotion = row.original;
          const claimProgress = promotion.claim_limit
            ? Math.min(100, (promotion.claimed_count / promotion.claim_limit) * 100)
            : null;
          return (
            <Stack spacing={0.5} sx={{ minWidth: 110 }}>
              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                {promotion.claim_limit
                  ? t('campaigns.claimedOf', { claimed: promotion.claimed_count, limit: promotion.claim_limit })
                  : String(promotion.claimed_count)}
              </Typography>
              {claimProgress !== null ? (
                <LinearProgress
                  variant="determinate"
                  value={claimProgress}
                  aria-label={t('campaigns.claimProgress', { percent: Math.round(claimProgress) })}
                  sx={{ height: 5, borderRadius: 99 }}
                />
              ) : (
                <Typography variant="caption" sx={{ color: "text.secondary" }}>
                  {t('campaigns.noLimit')}
                </Typography>
              )}
            </Stack>
          );
        },
      },
      {
        id: 'visibility',
        header: t('campaigns.colVisibility'),
        accessorFn: (row) => (row.is_public ? 1 : 0),
        cell: ({ row }) => (
          <Chip
            size="small"
            variant="outlined"
            icon={row.original.is_public ? <PublicOutlinedIcon /> : <LockOutlinedIcon />}
            label={row.original.is_public ? t('campaigns.public') : t('campaigns.private')}
            color={row.original.is_public ? "success" : "default"}
          />
        ),
      },
      {
        id: 'actions',
        header: t('campaigns.colActions'),
        enableSorting: false,
        meta: { align: 'right', stopRowClick: true },
        cell: ({ row }) => (
          <Stack
            direction="row"
            spacing={0.25}
            sx={{ justifyContent: "flex-end", alignItems: "center" }}
          >
            {rowActions(row.original)}
          </Stack>
        ),
      },
    ],
    [rowActions, t],
  );

  if (isLoading) {
    return (
      <Box
        sx={{
          display: "flex",
          justifyContent: "center",
          alignItems: "center",
          gap: 1.5,
          py: 9,
        }}
      >
        <LogoLoader variant="inline" label={t('campaigns.loading')} />
      </Box>
    );
  }

  return (
    <>
      <DataTable
        data={promotions}
        columns={columns}
        getRowId={(row) => String(row.id)}
        tableProps={{ size: "small", sx: { minWidth: 920 } }}
        containerProps={{ component: Box, sx: { overflowX: "auto", borderRadius: 0 } }}
        getRowProps={(promotion) => ({
          hover: true,
          sx: {
            opacity:
              promotion.status === "archived" || promotion.status === "cancelled"
                ? 0.68
                : 1,
          },
        })}
        emptyMessage={
          <Box sx={{ py: 4, textAlign: "center" }}>
            <CampaignOutlinedIcon color="disabled" sx={{ fontSize: 44, mb: 1 }} />
            <Typography sx={{ fontWeight: 650 }}>{t('campaigns.empty')}</Typography>
            <Typography variant="body2" sx={{ color: "text.secondary" }}>
              {t('campaigns.emptyHint')}
            </Typography>
          </Box>
        }
        mobileCardFlush
        renderMobileCard={(promotion) => {
          const lifecycle: PromotionLifecycle =
            promotion.lifecycle ??
            (promotion.status === "published" ? "live" : promotion.status);
          const availabilityEnd = formatPromotionDate(promotion.claim_ends_at);
          const cardClick = onViewPerformance
            ? () => onViewPerformance(promotion)
            : canManage
              ? () => onEdit(promotion)
              : undefined;
          const phoneActions = [
            ...(onSimulate
              ? [{ id: 'simulate', label: t('campaigns.simulate'), icon: <ScienceOutlinedIcon fontSize="small" />, onClick: () => onSimulate(promotion) }]
              : []),
            ...(onViewPerformance
              ? [{ id: 'perf', label: t('campaigns.viewPerformance'), icon: <InsightsOutlinedIcon fontSize="small" />, onClick: () => onViewPerformance(promotion) }]
              : []),
            ...(onViewVouchers
              ? [{ id: 'vouchers', label: t('campaigns.viewVouchers'), icon: <ConfirmationNumberOutlinedIcon fontSize="small" />, onClick: () => onViewVouchers(promotion) }]
              : []),
            ...(canManage
              ? [
                  { id: 'edit', label: t('common:actions.edit'), icon: <EditIcon fontSize="small" />, onClick: () => onEdit(promotion) },
                  ...(onClone
                    ? [{ id: 'clone', label: t('campaigns.clone'), icon: <ContentCopyIcon fontSize="small" />, disabled: isCloning, onClick: () => onClone(promotion) }]
                    : []),
                  ...(canApprove && (promotion.status === 'draft' || promotion.status === 'paused')
                    ? [{ id: 'publish', label: t('campaigns.publish'), icon: <PlayCircleOutlineIcon fontSize="small" />, disabled: isTransitioning, onClick: () => onTransition(promotion, 'publish') }]
                    : []),
                  ...(promotion.status === 'published'
                    ? [{ id: 'pause', label: t('campaigns.pause'), icon: <PauseCircleOutlineIcon fontSize="small" />, disabled: isTransitioning, onClick: () => onTransition(promotion, 'pause') }]
                    : []),
                  ...(promotion.status !== 'archived' && promotion.status !== 'cancelled'
                    ? [{ id: 'archive', label: t('campaigns.archive'), icon: <ArchiveIcon fontSize="small" />, disabled: isTransitioning, onClick: () => onTransition(promotion, 'archive') }]
                    : []),
                  ...(promotion.status === 'draft' || promotion.status === 'published' || promotion.status === 'paused'
                    ? [{ id: 'cancel', label: t('campaigns.cancel'), icon: <CancelOutlinedIcon fontSize="small" />, destructive: true, disabled: isTransitioning, onClick: () => onCancel(promotion) }]
                    : []),
                ]
              : []),
          ];
          return (
            <Box
              sx={{
                opacity:
                  promotion.status === "archived" || promotion.status === "cancelled"
                    ? 0.68
                    : 1,
              }}
            >
              <MobileCardRow
                title={promotion.name}
                subtitle={t('campaigns.rowSubtitle', {
                  slug: promotion.slug,
                  kind: promotion.promotion_kind === "voucher" ? t('campaigns.voucherOffer') : t('campaigns.deal'),
                  discount: formatPromotionDiscount(promotion, t),
                })}
                wrapSubtitle
                meta={t('campaigns.rowMeta', {
                  claimed: promotion.claimed_count,
                  limit: promotion.claim_limit ? t('campaigns.ofLimit', { limit: promotion.claim_limit }) : '',
                  until: availabilityEnd ? t('campaigns.until', { date: availabilityEnd }) : '',
                  visibility: promotion.is_public ? t('campaigns.public') : t('campaigns.private'),
                })}
                wrapMeta
                status={
                  <Chip
                    size="small"
                    label={statusLabel(t, 'promotion', lifecycle)}
                    color={lifecycleColor[lifecycle] ?? "default"}
                  />
                }
                onClick={cardClick}
                footer={
                  canManage ? (
                    <Stack direction="row" spacing={1} sx={{ alignItems: 'center', justifyContent: 'space-between', width: '100%' }}>
                      <Button size="small" variant="outlined" onClick={() => onEdit(promotion)}>
                        {t('common:actions.edit')}
                      </Button>
                      <ActionsMenu actions={phoneActions} />
                    </Stack>
                  ) : (
                    <Stack direction="row" spacing={1} sx={{ alignItems: 'center', justifyContent: 'space-between', width: '100%' }}>
                      <Typography variant="caption" sx={{ color: "text.secondary" }}>
                        {t('campaigns.readOnly')}
                      </Typography>
                      {phoneActions.length > 0 && <ActionsMenu actions={phoneActions} />}
                    </Stack>
                  )
                }
              />
            </Box>
          );
        }}
      />
      <TablePagination
        component="div"
        count={total}
        page={page}
        rowsPerPage={pageSize}
        rowsPerPageOptions={[10, 25, 50]}
        onPageChange={(_, nextPage) => onPageChange(nextPage)}
        onRowsPerPageChange={(event) =>
          onPageSizeChange(Number(event.target.value))
        }
        sx={{
          '& .MuiTablePagination-toolbar': {
            flexWrap: { xs: 'wrap', sm: 'nowrap' },
            justifyContent: { xs: 'flex-end', sm: 'normal' },
            px: { xs: 1, sm: 2 },
            gap: 0.5,
          },
          '& .MuiTablePagination-spacer': { display: { xs: 'none', sm: 'block' } },
        }}
      />
    </>
  );
}
