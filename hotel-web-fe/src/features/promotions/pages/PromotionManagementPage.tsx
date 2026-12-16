import AddIcon from "@mui/icons-material/Add";
import BlockIcon from "@mui/icons-material/Block";
import CampaignOutlinedIcon from "@mui/icons-material/CampaignOutlined";
import CloseIcon from "@mui/icons-material/Close";
import ConfirmationNumberOutlinedIcon from "@mui/icons-material/ConfirmationNumberOutlined";
import DownloadIcon from "@mui/icons-material/Download";
import EventRepeatOutlinedIcon from "@mui/icons-material/EventRepeatOutlined";
import LayersOutlinedIcon from "@mui/icons-material/LayersOutlined";
import RefreshIcon from "@mui/icons-material/Refresh";
import ScienceOutlinedIcon from "@mui/icons-material/ScienceOutlined";
import SearchIcon from "@mui/icons-material/Search";
import VerifiedOutlinedIcon from "@mui/icons-material/VerifiedOutlined";
import {
  Alert,
  Box,
  Button,
  Chip,
  Container,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControl,
  IconButton,
  InputAdornment,
  InputLabel,
  MenuItem,
  Paper,
  Select,
  Stack,
  TextField,
  Tooltip,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
} from "@mui/material";
import { useDeferredValue, useMemo, useState } from "react";
import { getQueryErrorMessage } from "../../../api/queryConfig";
import { useAuth } from "../../../auth/AuthContext";
import { emitApiNotification } from "../../../utils/apiNotifications";
import { statusLabel, useTranslation } from "../../../i18n";
import { downloadCsvBlob } from "../../../wasm/csvClient";
import { PromotionsApi } from "../api/promotionsApi";
import { VOUCHER_KIND_OPTIONS } from "../constants";
import {
  useAdminPromotions,
  useAdminVouchers,
  useBulkExtendVouchers,
  useBulkRevokeVouchers,
  useClonePromotion,
  useCreatePromotion,
  useIssueVoucher,
  usePromotionTransition,
  useRevealVoucher,
  useRevokeVoucher,
  useUpdatePromotion,
  useVoucherBatches,
  useVoucherSummary,
} from "../hooks/usePromotionAdmin";
import type {
  Promotion,
  PromotionInput,
  PromotionLifecycle,
  PromotionLifecycleAction,
  Voucher,
  VoucherBatch,
  VoucherIssueInput,
  VoucherKind,
  VoucherStatusFilter,
} from "../types";
import { formatCurrencyAmount, voucherCodeLabel } from "../utils";
import { CampaignPerformanceDrawer } from "../components/CampaignPerformanceDrawer";
import { CancelCampaignDialog } from "../components/CancelCampaignDialog";
import { PromotionAdminTable } from "../components/PromotionAdminTable";
import { PromotionEditorDialog } from "../components/PromotionEditorDialog";
import { PromotionSimulatorDrawer } from "../components/PromotionSimulatorDrawer";
import { VoucherAdminTable } from "../components/VoucherAdminTable";
import { VoucherBatchDialog } from "../components/VoucherBatchDialog";
import { VoucherBatchTable } from "../components/VoucherBatchTable";
import { VoucherDetailsDrawer } from "../components/VoucherDetailsDrawer";
import { VoucherIssueDialog } from "../components/VoucherIssueDialog";
import { VoucherRedeemDrawer } from "../components/VoucherRedeemDrawer";
import { useConfirm } from "../../../components/common/ConfirmProvider";
import PageHeader from "../../../components/common/PageHeader";
import { ResponsiveTabs } from "../../../components/common/ResponsiveTabs";
import StatStrip from "../../../components/common/StatStrip";
import type { StatStripItem } from "../../../components/common/StatStrip";
import { useIsPhone } from "../../../hooks/useIsPhone";

type WorkspaceTab = "campaigns" | "vouchers" | "batches";

const CAMPAIGN_FILTER_VALUES: Array<PromotionLifecycle | "all"> = [
  "all",
  "draft",
  "scheduled",
  "live",
  "paused",
  "expired",
  "cancelled",
  "archived",
];

const VOUCHER_FILTER_VALUES: Array<VoucherStatusFilter | "all"> = [
  "all",
  "available",
  "expiring_soon",
  "expired",
  "redeemed",
  "revoked",
];

export default function PromotionManagementPage() {
  const { t } = useTranslation('promotions');
  const isPhone = useIsPhone();
  const { hasPermission } = useAuth();
  const confirm = useConfirm();
  const canReadPromotions =
    hasPermission("promotions:read") || hasPermission("promotions:manage");
  const canManagePromotions = hasPermission("promotions:manage");
  // Publishing is the approval step — `promotions:approve` (implied by
  // `promotions:manage`) gates the publish action specifically.
  const canApprovePromotions = hasPermission("promotions:approve");
  const canReadVouchers =
    hasPermission("vouchers:read") || hasPermission("vouchers:manage");
  const canManageVouchers = hasPermission("vouchers:manage");

  const [tab, setTab] = useState<WorkspaceTab>("campaigns");
  const [search, setSearch] = useState("");
  const deferredSearch = useDeferredValue(search.trim());
  const [promotionStatus, setPromotionStatus] = useState<
    PromotionLifecycle | "all"
  >("all");
  const [voucherStatus, setVoucherStatus] = useState<
    VoucherStatusFilter | "all"
  >("all");
  const [promotionPage, setPromotionPage] = useState(0);
  const [promotionPageSize, setPromotionPageSize] = useState(25);
  const [voucherPage, setVoucherPage] = useState(0);
  const [voucherPageSize, setVoucherPageSize] = useState(25);
  const [editorOpen, setEditorOpen] = useState(false);
  const [selectedPromotion, setSelectedPromotion] = useState<Promotion | null>(
    null,
  );
  const [issueDialogOpen, setIssueDialogOpen] = useState(false);
  const [cancelTarget, setCancelTarget] = useState<Promotion | null>(null);
  const [performanceTarget, setPerformanceTarget] = useState<Promotion | null>(
    null,
  );
  const [drawerVoucherId, setDrawerVoucherId] = useState<number | null>(null);
  const [voucherPromotionId, setVoucherPromotionId] = useState<number | null>(
    null,
  );
  const [voucherBatchId, setVoucherBatchId] = useState<number | null>(null);
  const [voucherKind, setVoucherKind] = useState<VoucherKind | "all">("all");
  const [batchPage, setBatchPage] = useState(0);
  const [batchPageSize, setBatchPageSize] = useState(25);
  const [batchDialogOpen, setBatchDialogOpen] = useState(false);
  const [redeemDrawerOpen, setRedeemDrawerOpen] = useState(false);
  const [simulatorOpen, setSimulatorOpen] = useState(false);
  const [simulatorPromotionId, setSimulatorPromotionId] = useState<number | null>(null);
  const [selectedVoucherIds, setSelectedVoucherIds] = useState<number[]>([]);
  const [bulkRevokeOpen, setBulkRevokeOpen] = useState(false);
  const [bulkRevokeReason, setBulkRevokeReason] = useState("");
  const [bulkExtendOpen, setBulkExtendOpen] = useState(false);
  const [bulkExtendDays, setBulkExtendDays] = useState("30");
  const [bulkExtendDate, setBulkExtendDate] = useState("");
  const [bulkExtendError, setBulkExtendError] = useState<string | null>(null);
  const [isExportingCsv, setIsExportingCsv] = useState(false);

  const promotionParams = useMemo(
    () => ({
      page: promotionPage + 1,
      page_size: promotionPageSize,
      search: deferredSearch || undefined,
      status: promotionStatus === "all" ? undefined : promotionStatus,
    }),
    [deferredSearch, promotionPage, promotionPageSize, promotionStatus],
  );
  const voucherParams = useMemo(
    () => ({
      page: voucherPage + 1,
      page_size: voucherPageSize,
      search: deferredSearch || undefined,
      status: voucherStatus === "all" ? undefined : voucherStatus,
      promotion_id: voucherPromotionId ?? undefined,
      batch_id: voucherBatchId ?? undefined,
      voucher_kind: voucherKind === "all" ? undefined : voucherKind,
    }),
    [
      deferredSearch,
      voucherPage,
      voucherPageSize,
      voucherStatus,
      voucherPromotionId,
      voucherBatchId,
      voucherKind,
    ],
  );
  const batchParams = useMemo(
    () => ({
      page: batchPage + 1,
      page_size: batchPageSize,
      search: deferredSearch || undefined,
      voucher_kind: voucherKind === "all" ? undefined : voucherKind,
    }),
    [batchPage, batchPageSize, deferredSearch, voucherKind],
  );

  const promotionsQuery = useAdminPromotions(
    promotionParams,
    canReadPromotions,
  );
  const issuePromotionOptionsQuery = useAdminPromotions(
    { page: 1, page_size: 100, status: "live" },
    canReadPromotions && (tab === "vouchers" || tab === "batches"),
  );
  const vouchersQuery = useAdminVouchers(voucherParams, canReadVouchers);
  const batchesQuery = useVoucherBatches(
    batchParams,
    canReadVouchers && tab === "batches",
  );
  const voucherSummaryQuery = useVoucherSummary(canReadVouchers);
  const createMutation = useCreatePromotion();
  const updateMutation = useUpdatePromotion();
  const cloneMutation = useClonePromotion();
  const transitionMutation = usePromotionTransition();
  const issueMutation = useIssueVoucher();
  const revokeMutation = useRevokeVoucher();
  const revealMutation = useRevealVoucher();
  const bulkRevokeMutation = useBulkRevokeVouchers();
  const bulkExtendMutation = useBulkExtendVouchers();

  const promotionMutationError =
    createMutation.error ||
    updateMutation.error ||
    cloneMutation.error ||
    transitionMutation.error;
  const voucherMutationError =
    issueMutation.error ||
    revokeMutation.error ||
    bulkRevokeMutation.error ||
    bulkExtendMutation.error;
  const isSavingPromotion =
    createMutation.isPending || updateMutation.isPending;

  const openCreate = () => {
    setSelectedPromotion(null);
    setEditorOpen(true);
  };

  const openEdit = (promotion: Promotion) => {
    setSelectedPromotion(promotion);
    setEditorOpen(true);
  };

  const openSimulator = (promotionId: number | null = null) => {
    setSimulatorPromotionId(promotionId);
    setSimulatorOpen(true);
  };

  const handleClonePromotion = (promotion: Promotion) => {
    if (!canManagePromotions) return;
    cloneMutation.mutate(
      { promotionId: promotion.id },
      {
        onSuccess: (cloned) => {
          emitApiNotification({
            message: t('notify.promotionCloned', { name: cloned.name }),
            severity: "success",
          });
        },
      },
    );
  };

  const savePromotion = (input: PromotionInput) => {
    if (!canManagePromotions) return;
    if (selectedPromotion) {
      updateMutation.mutate(
        { promotionId: selectedPromotion.id, input },
        {
          onSuccess: () => {
            setEditorOpen(false);
            emitApiNotification({
              message: t('notify.promotionUpdated'),
              severity: "success",
            });
          },
        },
      );
      return;
    }

    createMutation.mutate(input, {
      onSuccess: () => {
        setEditorOpen(false);
        emitApiNotification({
          message: t('notify.draftCreated'),
          severity: "success",
        });
      },
    });
  };

  const LIFECYCLE_PAST_TENSE: Record<PromotionLifecycleAction, string> = {
    publish: t('notify.state.published'),
    pause: t('notify.state.paused'),
    cancel: t('notify.state.cancelled'),
    archive: t('notify.state.archived'),
  };

  const transitionPromotion = async (
    promotion: Promotion,
    action: PromotionLifecycleAction,
    reason?: string,
  ) => {
    if (!canManagePromotions) return;
    if (
      action === "archive" &&
      !(await confirm({
        title: t('confirm.archiveTitle'),
        message: t('confirm.archiveMessage', { name: promotion.name }),
        confirmText: t('confirm.archiveAction'),
        severity: "warning",
      }))
    ) {
      return;
    }
    transitionMutation.mutate(
      {
        promotionId: promotion.id,
        action,
        expectedVersion: promotion.version,
        reason,
      },
      {
        onSuccess: () => {
          emitApiNotification({
            message: t('notify.campaignTransitioned', { state: LIFECYCLE_PAST_TENSE[action] }),
            severity: "success",
          });
        },
      },
    );
  };

  /** Cancellation collects a reason first — the dialog owns the confirm. */
  const cancelPromotion = (promotion: Promotion, reason?: string) => {
    setCancelTarget(null);
    void transitionPromotion(promotion, "cancel", reason);
  };

  const issueVoucher = (input: VoucherIssueInput) => {
    if (!canManageVouchers) return;
    issueMutation.mutate(input, {
      onSuccess: (voucher) => {
        setIssueDialogOpen(false);
        setDrawerVoucherId(voucher.id);
        emitApiNotification({ message: t('notify.voucherIssued'), severity: "success" });
      },
    });
  };

  const performRevoke = (voucherId: number, reason?: string) => {
    revokeMutation.mutate(
      { voucherId, input: reason ? { reason } : {} },
      {
        onSuccess: () => {
          emitApiNotification({
            message: t('notify.voucherRevoked'),
            severity: "success",
          });
        },
      },
    );
  };

  const revokeVoucher = async (voucherId: number, label: string) => {
    if (!canManageVouchers) return;
    if (
      !(await confirm({
        title: t('confirm.revokeTitle'),
        message: t('confirm.revokeMessage', { label }),
        confirmText: t('confirm.revokeAction'),
        severity: "error",
      }))
    ) {
      return;
    }
    performRevoke(voucherId, "Revoked by administrator");
  };

  /** The drawer already ran its own inline confirm — revoke directly. */
  const revokeVoucherFromDrawer = (
    voucherId: number,
    _label: string,
    reason?: string,
  ) => {
    if (!canManageVouchers) return;
    performRevoke(voucherId, reason);
  };

  const resetPageForSearch = (value: string) => {
    setSearch(value);
    if (tab === "campaigns") setPromotionPage(0);
    else if (tab === "vouchers") setVoucherPage(0);
    else setBatchPage(0);
  };

  const availablePromotions = useMemo(
    () => issuePromotionOptionsQuery.data?.items ?? [],
    [issuePromotionOptionsQuery.data?.items],
  );
  const activeQuery =
    tab === "campaigns"
      ? promotionsQuery
      : tab === "vouchers"
        ? vouchersQuery
        : batchesQuery;
  const queryError = activeQuery.error;
  const activeTotal = activeQuery.data?.total ?? 0;

  const handleRevealAndCopy = async (voucher: Voucher) => {
    if (!canManageVouchers) return;
    const confirmed = await confirm({
      title: t('confirm.revealTitle'),
      message: t('confirm.revealMessage', { code: voucherCodeLabel(voucher) }),
      confirmText: t('confirm.revealAction'),
      severity: "info",
    });
    if (!confirmed) return;
    try {
      const revealed = await revealMutation.mutateAsync({ voucherId: voucher.id });
      const plaintext = revealed.code?.trim();
      if (plaintext && navigator.clipboard) {
        await navigator.clipboard.writeText(plaintext);
      }
      emitApiNotification({
        message: t('vouchers.revealAuditedNotice'),
        severity: "success",
      });
    } catch (error) {
      emitApiNotification({
        message: getQueryErrorMessage(error, t('vouchers.revealError')) ?? t('vouchers.revealError'),
        severity: "error",
      });
    }
  };

  const handleBulkRevoke = () => {
    if (!canManageVouchers || selectedVoucherIds.length === 0) return;
    bulkRevokeMutation.mutate(
      {
        voucher_ids: selectedVoucherIds,
        reason: bulkRevokeReason.trim() || undefined,
      },
      {
        onSuccess: (res) => {
          setBulkRevokeOpen(false);
          setBulkRevokeReason("");
          setSelectedVoucherIds([]);
          emitApiNotification({
            message: t('notify.bulkRevoked', { count: res.updated_count }),
            severity: "success",
          });
        },
      },
    );
  };

  const handleBulkExtend = () => {
    if (!canManageVouchers || selectedVoucherIds.length === 0) return;
    if (bulkExtendDate) {
      const parsed = new Date(bulkExtendDate);
      if (Number.isNaN(parsed.getTime()) || parsed.getTime() <= Date.now()) {
        setBulkExtendError(t('issue.errors.expiryFuture'));
        return;
      }
      setBulkExtendError(null);
      bulkExtendMutation.mutate(
        {
          voucher_ids: selectedVoucherIds,
          expires_at: parsed.toISOString(),
        },
        {
          onSuccess: (res) => {
            setBulkExtendOpen(false);
            setBulkExtendDate("");
            setSelectedVoucherIds([]);
            emitApiNotification({
              message: t('notify.bulkExtended', { count: res.updated_count }),
              severity: "success",
            });
          },
        },
      );
      return;
    }

    const days = Number(bulkExtendDays);
    if (!Number.isInteger(days) || days < 1 || days > 3650) {
      setBulkExtendError(t('vouchers.bulkExtendDaysRange'));
      return;
    }
    setBulkExtendError(null);
    bulkExtendMutation.mutate(
      {
        voucher_ids: selectedVoucherIds,
        extend_days: days,
      },
      {
        onSuccess: (res) => {
          setBulkExtendOpen(false);
          setSelectedVoucherIds([]);
          emitApiNotification({
            message: t('notify.bulkExtended', { count: res.updated_count }),
            severity: "success",
          });
        },
      },
    );
  };

  const exportVouchersCsv = async () => {
    if (isExportingCsv) return;
    setIsExportingCsv(true);
    try {
      const csv = await PromotionsApi.exportVouchersCsv({
        search: deferredSearch || undefined,
        status: voucherStatus === "all" ? undefined : voucherStatus,
        promotion_id: voucherPromotionId ?? undefined,
        batch_id: voucherBatchId ?? undefined,
        voucher_kind: voucherKind === "all" ? undefined : voucherKind,
      });
      const bytes = new TextEncoder().encode(csv);
      downloadCsvBlob(bytes, 'vouchers-export.csv');
    } catch (error) {
      emitApiNotification({
        message: getQueryErrorMessage(error, t('vouchers.exportError')) ?? t('vouchers.exportError'),
        severity: "error",
      });
    } finally {
      setIsExportingCsv(false);
    }
  };
  const summary = voucherSummaryQuery.data;
  const summaryValue = (value?: number) =>
    voucherSummaryQuery.isLoading
      ? "…"
      : value != null
        ? String(value)
        : "—";
  const discountsGiven = voucherSummaryQuery.isLoading
    ? "…"
    : summary?.discount_given.length
      ? summary.discount_given
          .map((discount) =>
            formatCurrencyAmount(discount.amount, discount.currency),
          )
          .join(" · ")
      : "—";
  const statusFilterLabel = (value: string): string => {
    if (value === "all") return t('filters.all');
    if (value === "expiring_soon") return t('vouchers.expiringSoon');
    return statusLabel(t, tab === "campaigns" ? "promotion" : "voucher", value);
  };

  const applyVoucherStatus = (value: VoucherStatusFilter | "all") => {
    setVoucherStatus(value);
    setVoucherPage(0);
  };
  const viewVouchersForPromotion = (promotion: Promotion) => {
    setTab("vouchers");
    setVoucherPromotionId(promotion.id);
    setVoucherBatchId(null);
    setVoucherPage(0);
    setSelectedVoucherIds([]);
  };
  const viewVouchersForBatch = (batch: VoucherBatch) => {
    setTab("vouchers");
    setVoucherBatchId(batch.id);
    setVoucherPromotionId(null);
    setVoucherPage(0);
    setSelectedVoucherIds([]);
  };
  const voucherPromotionName = useMemo(() => {
    if (voucherPromotionId == null) return null;
    const match = [...promotionsQuery.data?.items ?? [], ...availablePromotions].find(
      (promotion) => promotion.id === voucherPromotionId,
    );
    return match?.name ?? t('vouchers.offerNumber', { id: voucherPromotionId });
  }, [voucherPromotionId, promotionsQuery.data?.items, availablePromotions, t]);
  const activeStatus = tab === "campaigns" ? promotionStatus : voucherStatus;
  const hasActiveFilters =
    search.trim().length > 0 ||
    (tab === "campaigns" && promotionStatus !== "all") ||
    (tab === "vouchers" &&
      (voucherStatus !== "all" ||
        voucherPromotionId != null ||
        voucherBatchId != null ||
        voucherKind !== "all")) ||
    (tab === "batches" && voucherKind !== "all");

  const statItems: StatStripItem[] =
    tab === "vouchers"
      ? [
          {
            key: "total",
            label: t('stats.totalVouchers'),
            value: summaryValue(summary?.total),
            hint: t('stats.totalVouchersHint'),
          },
          {
            key: "available",
            label: t('stats.availableNow'),
            value: summaryValue(summary?.available),
            hint: t('stats.availableNowHint'),
            onClick: () => applyVoucherStatus("available"),
            active: voucherStatus === "available",
          },
          {
            key: "expiring",
            label: t('stats.expiringSoon'),
            value: summaryValue(summary?.expiring_soon),
            hint: t('stats.expiringSoonHint'),
            onClick: () => applyVoucherStatus("expiring_soon"),
            active: voucherStatus === "expiring_soon",
          },
          {
            key: "expired",
            label: t('stats.expired'),
            value: summaryValue(summary?.expired),
            hint: t('stats.expiredHint'),
            onClick: () => applyVoucherStatus("expired"),
            active: voucherStatus === "expired",
          },
          {
            key: "redeemed",
            label: t('stats.redeemed'),
            value: summaryValue(summary?.redeemed),
            hint: t('stats.redeemedHint', { count: summary?.redemption_count ?? 0 }),
            onClick: () => applyVoucherStatus("redeemed"),
            active: voucherStatus === "redeemed",
          },
          {
            key: "discounts",
            label: t('stats.discountsGiven'),
            value: discountsGiven,
            hint: t('stats.discountsGivenHint'),
          },
        ]
      : [
          {
            key: "campaigns",
            label: t('stats.campaigns'),
            value: promotionsQuery.isLoading
              ? "…"
              : String(promotionsQuery.data?.total ?? 0),
            hint: hasActiveFilters
              ? t('stats.campaignsFilteredHint')
              : t('stats.campaignsHint'),
          },
          {
            key: "vouchers",
            label: t('stats.vouchersIssued'),
            value: summaryValue(summary?.total),
            hint: t('stats.vouchersIssuedHint'),
          },
          {
            key: "redemptions",
            label: t('stats.redemptions'),
            value: summaryValue(summary?.redemption_count),
            hint: t('stats.redemptionsHint'),
          },
          {
            key: "discounts",
            label: t('stats.discountsGiven'),
            value: discountsGiven,
            hint: t('stats.discountsGivenHint'),
          },
        ];

  const clearFilters = () => {
    setSearch("");
    if (tab === "campaigns") {
      setPromotionStatus("all");
      setPromotionPage(0);
    } else if (tab === "vouchers") {
      setVoucherStatus("all");
      setVoucherPromotionId(null);
      setVoucherBatchId(null);
      setVoucherKind("all");
      setVoucherPage(0);
    } else {
      setVoucherKind("all");
      setBatchPage(0);
    }
  };

  const canValidateRedeem =
    canReadVouchers || canManageVouchers || hasPermission("bookings:update");

  const headerActions =
    tab === "campaigns" ? (
      <Stack direction="row" spacing={1} sx={{ flexWrap: "wrap" }}>
        {canReadPromotions ? (
          <Button
            variant="outlined"
            startIcon={<ScienceOutlinedIcon />}
            onClick={() => openSimulator(null)}
            sx={{ whiteSpace: "nowrap" }}
          >
            {t('campaigns.simulate')}
          </Button>
        ) : null}
        {canManagePromotions ? (
          <Button
            variant="contained"
            startIcon={<AddIcon />}
            onClick={openCreate}
            sx={{ whiteSpace: "nowrap" }}
          >
            {t('page.createCampaign')}
          </Button>
        ) : null}
      </Stack>
    ) : (
      <Stack direction="row" spacing={1} sx={{ flexWrap: "wrap" }}>
        {canValidateRedeem ? (
          <Button
            variant="outlined"
            startIcon={<VerifiedOutlinedIcon />}
            onClick={() => setRedeemDrawerOpen(true)}
            sx={{ whiteSpace: "nowrap" }}
          >
            {t('redeem.openButton')}
          </Button>
        ) : null}
        {canManageVouchers ? (
          <>
            <Button
              variant="outlined"
              startIcon={<LayersOutlinedIcon />}
              onClick={() => setBatchDialogOpen(true)}
              sx={{ whiteSpace: "nowrap" }}
            >
              {t('batches.generateButton')}
            </Button>
            <Button
              variant="contained"
              startIcon={<AddIcon />}
              onClick={() => setIssueDialogOpen(true)}
              sx={{ whiteSpace: "nowrap" }}
            >
              {t('page.issueVoucher')}
            </Button>
          </>
        ) : null}
      </Stack>
    );

  const primaryHeaderAction =
    tab === "campaigns" && canManagePromotions ? (
      <Button
        variant="contained"
        startIcon={<AddIcon />}
        onClick={openCreate}
        sx={{ whiteSpace: "nowrap" }}
      >
        {t('page.createCampaign')}
      </Button>
    ) : tab !== "campaigns" && canManageVouchers ? (
      <Button
        variant="contained"
        startIcon={<AddIcon />}
        onClick={() =>
          tab === "batches" ? setBatchDialogOpen(true) : setIssueDialogOpen(true)
        }
        sx={{ whiteSpace: "nowrap" }}
      >
        {tab === "batches" ? t('batches.generateButton') : t('page.issueVoucher')}
      </Button>
    ) : undefined;

  return (
    <Container maxWidth="xl" disableGutters={isPhone} sx={{ py: { xs: 1, md: 3 } }}>
      <PageHeader
        kicker={t('page.kicker')}
        title={
          tab === "campaigns"
            ? t('page.campaignsTitle')
            : tab === "vouchers"
              ? t('page.vouchersTitle')
              : t('page.batchesTitle')
        }
        subtitle={
          tab === "campaigns"
            ? t('page.campaignsSubtitle')
            : tab === "vouchers"
              ? t('page.vouchersSubtitle')
              : t('page.batchesSubtitle')
        }
        sx={{ mb: 0 }}
        mobilePrimaryAction={primaryHeaderAction}
        actions={headerActions}
      />
      <Stack spacing={2.5} sx={{ mt: 2.5 }}>
        <StatStrip items={statItems} />

        {tab === "campaigns" && !canManagePromotions ? (
          <Alert severity="info">
            {t('page.readOnlyCampaigns')}
          </Alert>
        ) : null}
        {tab === "vouchers" && !canManageVouchers ? (
          <Alert severity="info">{t('page.readOnlyVouchers')}</Alert>
        ) : null}
        {queryError ? (
          <Alert
            severity="error"
            action={
              <Button
                color="inherit"
                size="small"
                onClick={() => void activeQuery.refetch()}
                disabled={activeQuery.isFetching}
              >
                {t('common:actions.retry')}
              </Button>
            }
          >
            {getQueryErrorMessage(queryError, tab === "campaigns" ? t('page.loadCampaignsFailed') : t('page.loadVouchersFailed'))}
          </Alert>
        ) : null}
        {tab === "campaigns" && promotionMutationError ? (
          <Alert severity="error">
            {getQueryErrorMessage(
              promotionMutationError,
              t('page.updateCampaignFailed'),
            )}
          </Alert>
        ) : null}
        {tab === "vouchers" && voucherMutationError ? (
          <Alert severity="error">
            {getQueryErrorMessage(
              voucherMutationError,
              t('page.updateVoucherFailed'),
            )}
          </Alert>
        ) : null}

        <Paper
          variant="outlined"
          sx={{ overflow: "hidden", borderRadius: 2.5 }}
        >
          <Box sx={{ px: { xs: 1, sm: 1.5 }, borderBottom: 1, borderColor: "divider" }}>
            <ResponsiveTabs
              value={tab}
              onChange={(value) => {
                setTab(value as WorkspaceTab);
                setSearch("");
                setSelectedVoucherIds([]);
              }}
              phoneMode="scroll"
              tabs={[
                {
                  value: "campaigns",
                  icon: <CampaignOutlinedIcon fontSize="small" />,
                  label: t('page.campaignsTitle'),
                },
                ...(canReadVouchers
                  ? [
                      {
                        value: "vouchers",
                        icon: <ConfirmationNumberOutlinedIcon fontSize="small" />,
                        label: t('page.vouchersTitle'),
                      },
                      {
                        value: "batches",
                        icon: <LayersOutlinedIcon fontSize="small" />,
                        label: t('page.batchesTitle'),
                      },
                    ]
                  : []),
              ]}
            />
          </Box>

          <Box
            sx={{
              p: { xs: 1.5, sm: 2 },
              bgcolor: "background.default",
              borderBottom: 1,
              borderColor: "divider",
            }}
          >
            <Stack
              direction="row"
              spacing={1}
              sx={{
                alignItems: "center"
              }}
            >
              <TextField
                size="small"
                placeholder={
                  tab === "campaigns"
                    ? t('filters.searchCampaigns')
                    : tab === "vouchers"
                      ? t('filters.searchVouchers')
                      : t('filters.searchBatches')
                }
                value={search}
                onChange={(event) => resetPageForSearch(event.target.value)}
                aria-label={t('filters.searchAria', { area: tab === "campaigns" ? t('page.campaignsTitle') : t('page.vouchersTitle') })}
                slotProps={{
                  input: {
                    startAdornment: (
                      <InputAdornment position="start">
                        <SearchIcon fontSize="small" color="action" />
                      </InputAdornment>
                    ),
                    endAdornment: search ? (
                      <InputAdornment position="end">
                        <IconButton
                          size="small"
                          aria-label={t('filters.clearSearch')}
                          onClick={() => resetPageForSearch("")}
                        >
                          <CloseIcon fontSize="small" />
                        </IconButton>
                      </InputAdornment>
                    ) : undefined,
                  },
                }}
                sx={{ minWidth: { md: 320 }, flex: 1 }}
              />
              <Tooltip title={t('filters.refresh')}>
                <span>
                  <IconButton
                    onClick={() => void activeQuery.refetch()}
                    disabled={activeQuery.isFetching}
                    aria-label={t('filters.refreshAria', { area: tab === "campaigns" ? t('page.campaignsTitle') : t('page.vouchersTitle') })}
                    sx={{
                      border: 1,
                      borderColor: "divider",
                      borderRadius: 1.5,
                      minWidth: 44,
                      minHeight: 44,
                    }}
                  >
                    <RefreshIcon />
                  </IconButton>
                </span>
              </Tooltip>
            </Stack>

            <Stack
              direction={{ xs: "column", sm: "row" }}
              sx={{
                alignItems: { sm: "center" },
                justifyContent: "space-between",
                gap: 1,
                mt: 1.5
              }}>
              {tab === "batches" ? (
                <FormControl size="small" sx={{ minWidth: 180 }}>
                  <InputLabel id="batch-kind-filter-label">
                    {t('batches.voucherKind')}
                  </InputLabel>
                  <Select
                    labelId="batch-kind-filter-label"
                    label={t('batches.voucherKind')}
                    value={voucherKind}
                    onChange={(event) => {
                      setVoucherKind(event.target.value as VoucherKind | "all");
                      setBatchPage(0);
                    }}
                  >
                    <MenuItem value="all">{t('filters.all')}</MenuItem>
                    {VOUCHER_KIND_OPTIONS.map((opt) => (
                      <MenuItem key={opt.value} value={opt.value}>
                        {t(opt.labelKey)}
                      </MenuItem>
                    ))}
                  </Select>
                </FormControl>
              ) : isPhone ? (
                <FormControl size="small" fullWidth>
                  <InputLabel id="promotions-status-filter-label">
                    {t('campaigns.colStatus')}
                  </InputLabel>
                  <Select
                    labelId="promotions-status-filter-label"
                    label={t('campaigns.colStatus')}
                    value={activeStatus}
                    onChange={(event) => {
                      const next = event.target.value as PromotionLifecycle | VoucherStatusFilter | "all";
                      if (tab === "campaigns") {
                        setPromotionStatus(next as PromotionLifecycle | "all");
                        setPromotionPage(0);
                      } else {
                        applyVoucherStatus(next as VoucherStatusFilter | "all");
                      }
                    }}
                  >
                    {(tab === "campaigns"
                      ? CAMPAIGN_FILTER_VALUES
                      : VOUCHER_FILTER_VALUES
                    ).map((value) => (
                      <MenuItem key={value} value={value}>
                        {statusFilterLabel(value)}
                      </MenuItem>
                    ))}
                  </Select>
                </FormControl>
              ) : (
              <Box sx={{ overflowX: "auto", pb: 0.25 }}>
                <ToggleButtonGroup
                  exclusive
                  size="small"
                  value={activeStatus}
                  onChange={(
                    _,
                    value: PromotionLifecycle | VoucherStatusFilter | "all" | null,
                  ) => {
                    if (value === null) return;
                    if (tab === "campaigns") {
                      setPromotionStatus(value as PromotionLifecycle | "all");
                      setPromotionPage(0);
                    } else {
                      applyVoucherStatus(value as VoucherStatusFilter | "all");
                    }
                  }}
                  aria-label={t('filters.statusAria', { area: tab === "campaigns" ? t('page.campaignsTitle') : t('page.vouchersTitle') })}
                  sx={{ whiteSpace: "nowrap" }}
                >
                  {(tab === "campaigns"
                    ? CAMPAIGN_FILTER_VALUES
                    : VOUCHER_FILTER_VALUES
                  ).map((value) => (
                    <ToggleButton
                      key={value}
                      value={value}
                      sx={{ px: 1.5 }}
                    >
                      {statusFilterLabel(value)}
                    </ToggleButton>
                  ))}
                </ToggleButtonGroup>
              </Box>
              )}
              <Stack direction="row" spacing={1} sx={{
                alignItems: "center",
                flexWrap: "wrap",
              }}>
                {tab === "vouchers" ? (
                  <FormControl size="small" sx={{ minWidth: 140 }}>
                    <InputLabel id="voucher-kind-filter-label">
                      {t('batches.voucherKind')}
                    </InputLabel>
                    <Select
                      labelId="voucher-kind-filter-label"
                      label={t('batches.voucherKind')}
                      value={voucherKind}
                      onChange={(event) => {
                        setVoucherKind(event.target.value as VoucherKind | "all");
                        setVoucherPage(0);
                      }}
                    >
                      <MenuItem value="all">{t('filters.all')}</MenuItem>
                      {VOUCHER_KIND_OPTIONS.map((opt) => (
                        <MenuItem key={opt.value} value={opt.value}>
                          {t(opt.labelKey)}
                        </MenuItem>
                      ))}
                    </Select>
                  </FormControl>
                ) : null}
                {tab === "vouchers" && voucherPromotionId != null ? (
                  <Chip
                    size="small"
                    color="primary"
                    variant="outlined"
                    label={t('vouchers.offerChip', { name: voucherPromotionName ?? `#${voucherPromotionId}` })}
                    onDelete={() => {
                      setVoucherPromotionId(null);
                      setVoucherPage(0);
                    }}
                  />
                ) : null}
                {tab === "vouchers" && voucherBatchId != null ? (
                  <Chip
                    size="small"
                    color="primary"
                    variant="outlined"
                    label={t('vouchers.batchChip', { id: voucherBatchId })}
                    onDelete={() => {
                      setVoucherBatchId(null);
                      setVoucherPage(0);
                    }}
                  />
                ) : null}
                <Chip
                  size="small"
                  variant="outlined"
                  label={t('filters.resultCount', { count: activeTotal })}
                />
                {tab === "vouchers" && canManageVouchers ? (
                  <Button
                    size="small"
                    variant="outlined"
                    startIcon={<DownloadIcon />}
                    disabled={isExportingCsv || activeTotal === 0}
                    onClick={() => void exportVouchersCsv()}
                  >
                    {t('vouchers.exportCsv')}
                  </Button>
                ) : null}
                {hasActiveFilters ? (
                  <Button size="small" color="inherit" onClick={clearFilters}>
                    {t('filters.clearFilters')}
                  </Button>
                ) : null}
              </Stack>
            </Stack>
            {tab === "vouchers" && canManageVouchers && selectedVoucherIds.length > 0 ? (
              <Stack
                direction="row"
                spacing={1}
                sx={{
                  mt: 1.5,
                  pt: 1.25,
                  borderTop: 1,
                  borderColor: "divider",
                  alignItems: "center",
                  flexWrap: "wrap",
                }}
              >
                <Chip
                  size="small"
                  color="primary"
                  label={t('vouchers.selectedBulkCount', {
                    count: selectedVoucherIds.length,
                  })}
                />
                <Button
                  size="small"
                  variant="outlined"
                  startIcon={<EventRepeatOutlinedIcon />}
                  onClick={() => {
                    setBulkExtendError(null);
                    setBulkExtendOpen(true);
                  }}
                >
                  {t('vouchers.bulkExtend')}
                </Button>
                <Button
                  size="small"
                  variant="outlined"
                  color="error"
                  startIcon={<BlockIcon />}
                  onClick={() => setBulkRevokeOpen(true)}
                >
                  {t('vouchers.bulkRevoke')}
                </Button>
                <Button
                  size="small"
                  color="inherit"
                  onClick={() => setSelectedVoucherIds([])}
                >
                  {t('vouchers.clearSelection')}
                </Button>
              </Stack>
            ) : null}
          </Box>

          {tab === "campaigns" ? (
            <PromotionAdminTable
              promotions={promotionsQuery.data?.items ?? []}
              total={promotionsQuery.data?.total ?? 0}
              page={promotionPage}
              pageSize={promotionPageSize}
              isLoading={promotionsQuery.isLoading}
              canManage={canManagePromotions}
              canApprove={canApprovePromotions}
              isTransitioning={transitionMutation.isPending}
              isCloning={cloneMutation.isPending}
              onEdit={openEdit}
              onClone={handleClonePromotion}
              onSimulate={(promotion) => openSimulator(promotion.id)}
              onViewVouchers={
                canReadVouchers ? viewVouchersForPromotion : undefined
              }
              onViewPerformance={setPerformanceTarget}
              onCancel={setCancelTarget}
              onTransition={transitionPromotion}
              onPageChange={setPromotionPage}
              onPageSizeChange={(pageSize) => {
                setPromotionPageSize(pageSize);
                setPromotionPage(0);
              }}
            />
          ) : tab === "vouchers" ? (
            <VoucherAdminTable
              vouchers={vouchersQuery.data?.items ?? []}
              total={vouchersQuery.data?.total ?? 0}
              page={voucherPage}
              pageSize={voucherPageSize}
              isLoading={vouchersQuery.isLoading}
              canManage={canManageVouchers}
              isRevoking={revokeMutation.isPending}
              selectedIds={selectedVoucherIds}
              onSelectionChange={setSelectedVoucherIds}
              onView={(voucher) => setDrawerVoucherId(voucher.id)}
              onReveal={(voucher) => void handleRevealAndCopy(voucher)}
              onRevoke={revokeVoucher}
              onPageChange={setVoucherPage}
              onPageSizeChange={(pageSize) => {
                setVoucherPageSize(pageSize);
                setVoucherPage(0);
              }}
            />
          ) : (
            <VoucherBatchTable
              batches={batchesQuery.data?.items ?? []}
              total={batchesQuery.data?.total ?? 0}
              page={batchPage}
              pageSize={batchPageSize}
              isLoading={batchesQuery.isLoading}
              onViewVouchers={viewVouchersForBatch}
              onPageChange={setBatchPage}
              onPageSizeChange={(pageSize) => {
                setBatchPageSize(pageSize);
                setBatchPage(0);
              }}
            />
          )}
        </Paper>
      </Stack>
      <PromotionEditorDialog
        open={editorOpen}
        promotion={selectedPromotion}
        isSaving={isSavingPromotion}
        onClose={() => setEditorOpen(false)}
        onSave={savePromotion}
      />
      <VoucherIssueDialog
        open={issueDialogOpen}
        promotions={availablePromotions}
        isSaving={issueMutation.isPending}
        errorMessage={
          issueMutation.error
            ? getQueryErrorMessage(
                issueMutation.error,
                t('page.issueVoucherFailed'),
              )
            : null
        }
        onClose={() => setIssueDialogOpen(false)}
        onIssue={issueVoucher}
      />
      <VoucherDetailsDrawer
        voucherId={drawerVoucherId}
        open={drawerVoucherId != null}
        canManage={canManageVouchers}
        isRevoking={revokeMutation.isPending}
        onClose={() => setDrawerVoucherId(null)}
        onRevoke={revokeVoucherFromDrawer}
      />
      <CancelCampaignDialog
        promotion={cancelTarget}
        isCancelling={transitionMutation.isPending}
        onClose={() => setCancelTarget(null)}
        onConfirm={cancelPromotion}
      />
      <CampaignPerformanceDrawer
        promotion={performanceTarget}
        open={performanceTarget != null}
        onClose={() => setPerformanceTarget(null)}
      />
      <PromotionSimulatorDrawer
        open={simulatorOpen}
        initialPromotionId={simulatorPromotionId}
        promotions={promotionsQuery.data?.items ?? []}
        onClose={() => setSimulatorOpen(false)}
      />
      <VoucherBatchDialog
        open={batchDialogOpen}
        promotions={availablePromotions}
        onClose={() => setBatchDialogOpen(false)}
      />
      <VoucherRedeemDrawer
        open={redeemDrawerOpen}
        onClose={() => setRedeemDrawerOpen(false)}
      />
      <Dialog
        open={bulkRevokeOpen}
        onClose={bulkRevokeMutation.isPending ? undefined : () => setBulkRevokeOpen(false)}
        maxWidth="xs"
        fullWidth
      >
        <DialogTitle>{t('vouchers.bulkRevokeTitle')}</DialogTitle>
        <DialogContent dividers>
          <Stack spacing={1.5} sx={{ pt: 0.5 }}>
            <Typography variant="body2">
              {t('vouchers.bulkRevokeBody', { count: selectedVoucherIds.length })}
            </Typography>
            <TextField
              size="small"
              label={t('vouchers.revokeReason')}
              value={bulkRevokeReason}
              onChange={(e) => setBulkRevokeReason(e.target.value)}
              fullWidth
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button
            onClick={() => setBulkRevokeOpen(false)}
            disabled={bulkRevokeMutation.isPending}
          >
            {t('common:actions.cancel')}
          </Button>
          <Button
            variant="contained"
            color="error"
            onClick={handleBulkRevoke}
            disabled={bulkRevokeMutation.isPending}
          >
            {bulkRevokeMutation.isPending
              ? t('vouchers.revoking')
              : t('vouchers.confirmRevoke')}
          </Button>
        </DialogActions>
      </Dialog>
      <Dialog
        open={bulkExtendOpen}
        onClose={bulkExtendMutation.isPending ? undefined : () => setBulkExtendOpen(false)}
        maxWidth="xs"
        fullWidth
      >
        <DialogTitle>{t('vouchers.bulkExtendTitle')}</DialogTitle>
        <DialogContent dividers>
          <Stack spacing={1.5} sx={{ pt: 0.5 }}>
            <Typography variant="body2">
              {t('vouchers.bulkExtendBody', { count: selectedVoucherIds.length })}
            </Typography>
            <TextField
              size="small"
              type="number"
              label={t('vouchers.bulkExtendDays')}
              value={bulkExtendDays}
              onChange={(e) => setBulkExtendDays(e.target.value)}
              disabled={Boolean(bulkExtendDate)}
              slotProps={{ htmlInput: { min: 1, max: 3650, step: 1 } }}
              fullWidth
            />
            <TextField
              size="small"
              type="datetime-local"
              label={t('vouchers.bulkExtendDateOptional')}
              value={bulkExtendDate}
              onChange={(e) => setBulkExtendDate(e.target.value)}
              slotProps={{ inputLabel: { shrink: true } }}
              fullWidth
            />
            {bulkExtendError ? <Alert severity="error">{bulkExtendError}</Alert> : null}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button
            onClick={() => setBulkExtendOpen(false)}
            disabled={bulkExtendMutation.isPending}
          >
            {t('common:actions.cancel')}
          </Button>
          <Button
            variant="contained"
            onClick={handleBulkExtend}
            disabled={bulkExtendMutation.isPending}
          >
            {bulkExtendMutation.isPending
              ? t('common:actions.saving')
              : t('vouchers.saveExpiry')}
          </Button>
        </DialogActions>
      </Dialog>
    </Container>
  );
}
