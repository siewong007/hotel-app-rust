import {
  Alert,
  Box,
  Button,
  FormControl,
  Grid,
  InputLabel,
  MenuItem,
  Pagination,
  Select,
  Stack,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
} from '@mui/material';
import { LogoLoader } from '../../../components';
import { useEffect, useMemo, useState } from 'react';
import { useNavigate } from '../../../router';
import { useAutoFocusError } from '../../../hooks/useAutoFocusError';
import { guestErrorMessage } from '../../guest-portal/utils/feedback';
import { useTranslation, type UseTranslationResult } from '../../../i18n';
import { PromotionsApi } from '../api/promotionsApi';
import {
  useClaimPromotion,
  useGuestPromotionCatalog,
  usePromotionCatalog,
} from '../hooks/usePromotionCatalog';
import type { GuestPromotion, PromotionKind, PublicRoomTypeOption } from '../types';
import { PromotionCard } from './PromotionCard';

interface PromotionCatalogProps {
  token?: string;
}

const CATALOG_PAGE_SIZE = 9;

/** Localizes the backend's `claim_unavailable_*` code; falls back to the
 *  server-supplied English reason for codes this build doesn't know. */
function claimUnavailableLabel(
  entry: GuestPromotion,
  t: UseTranslationResult['t'],
): string | null | undefined {
  switch (entry.claim_unavailable_code) {
    case 'insufficient_points':
      return t('offers.needPoints', { points: entry.claim_unavailable_points ?? 0 });
    case 'not_configured':
      return t('offers.notConfigured');
    default:
      return entry.claim_unavailable_reason;
  }
}

function createClaimRequestId(): string {
  if (typeof crypto !== 'undefined' && 'randomUUID' in crypto) {
    return crypto.randomUUID();
  }
  return `claim-${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

export function PromotionCatalog({ token }: PromotionCatalogProps) {
  const { t } = useTranslation('guestPortal');
  const navigate = useNavigate();
  const isPortal = Boolean(token);
  const publicQuery = usePromotionCatalog({ page: 1, page_size: 50 }, !isPortal);
  const portalQuery = useGuestPromotionCatalog(
    token,
    { page: 1, page_size: 50 },
    isPortal
  );
  const claimMutation = useClaimPromotion(token);
  const [successMessage, setSuccessMessage] = useState<string | null>(null);
  const [kindFilter, setKindFilter] = useState<'all' | PromotionKind>('all');
  const [roomTypeFilter, setRoomTypeFilter] = useState<string>('all');
  const [page, setPage] = useState(1);
  const [roomTypes, setRoomTypes] = useState<PublicRoomTypeOption[]>([]);
  const claimErrorRef = useAutoFocusError(claimMutation.error);

  useEffect(() => {
    let cancelled = false;
    void PromotionsApi.listPublicRoomTypes()
      .then((items) => {
        if (!cancelled && Array.isArray(items)) {
          setRoomTypes(items);
        }
      })
      .catch(() => {
        // Room-type names are a progressive enhancement on the public catalog.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const roomTypeNamesById = useMemo(() => {
    const map = new Map<number, string>();
    for (const rt of roomTypes) {
      map.set(rt.id, rt.name);
    }
    return map;
  }, [roomTypes]);

  const entries: GuestPromotion[] = useMemo(
    () =>
      isPortal
        ? portalQuery.data?.items ?? []
        : (publicQuery.data?.items ?? []).map((promotion) => ({
            promotion,
            can_claim: false,
            has_voucher: false,
          })),
    [isPortal, portalQuery.data?.items, publicQuery.data?.items],
  );

  const filteredEntries = useMemo(() => {
    return entries.filter((entry) => {
      if (kindFilter !== 'all' && entry.promotion.promotion_kind !== kindFilter) {
        return false;
      }
      if (roomTypeFilter !== 'all') {
        const selectedId = Number(roomTypeFilter);
        if (
          entry.promotion.room_type_ids.length > 0 &&
          !entry.promotion.room_type_ids.includes(selectedId)
        ) {
          return false;
        }
      }
      return true;
    });
  }, [entries, kindFilter, roomTypeFilter]);

  const totalPages = Math.max(1, Math.ceil(filteredEntries.length / CATALOG_PAGE_SIZE));
  const safePage = Math.min(page, totalPages);
  const pagedEntries = useMemo(() => {
    const start = (safePage - 1) * CATALOG_PAGE_SIZE;
    return filteredEntries.slice(start, start + CATALOG_PAGE_SIZE);
  }, [filteredEntries, safePage]);

  const isLoading = isPortal ? portalQuery.isLoading : publicQuery.isLoading;
  const error = isPortal ? portalQuery.error : publicQuery.error;

  if (isLoading) {
    return <LogoLoader variant="page" />;
  }

  if (error) {
    return (
      <Alert
        severity="error"
        role="alert"
        action={
          <Button
            color="inherit"
            size="small"
            onClick={() =>
              void (isPortal ? portalQuery.refetch() : publicQuery.refetch())
            }
          >
            {t('common:actions.retry')}
          </Button>
        }
      >
        {guestErrorMessage(error, t('offers.loadFailed'))}
      </Alert>
    );
  }

  if (entries.length === 0) {
    return (
      <Box sx={{ textAlign: 'center', py: 7 }}>
        <Typography variant="h6">{t('offers.emptyTitle')}</Typography>
        <Typography variant="body2" sx={{
          color: "text.secondary"
        }}>
          {t('offers.emptyBody')}
        </Typography>
      </Box>
    );
  }

  const handleClaim = (entry: GuestPromotion) => {
    setSuccessMessage(null);
    claimMutation.reset();
    claimMutation.mutate(
      {
        promotionId: entry.promotion.id,
        input: { client_request_id: createClaimRequestId() },
      },
      {
        onSuccess: (voucher) => {
          setSuccessMessage(
            voucher.code
              ? t('offers.claimSuccessWithCode', { name: entry.promotion.name, code: voucher.code })
              : t('offers.claimSuccess', { name: entry.promotion.name })
          );
        },
      }
    );
  };

  return (
    <Stack spacing={2.5}>
      <Stack
        direction={{ xs: 'column', sm: 'row' }}
        spacing={1.5}
        sx={{ alignItems: { sm: 'center' }, justifyContent: 'space-between' }}
      >
        <ToggleButtonGroup
          size="small"
          exclusive
          value={kindFilter}
          onChange={(_, next: 'all' | PromotionKind | null) => {
            if (!next) return;
            setKindFilter(next);
            setPage(1);
          }}
          aria-label={t('offers.filters.kindAria')}
        >
          <ToggleButton value="all">{t('offers.filters.all')}</ToggleButton>
          <ToggleButton value="deal">{t('offers.filters.deals')}</ToggleButton>
          <ToggleButton value="voucher">{t('offers.filters.vouchers')}</ToggleButton>
        </ToggleButtonGroup>

        {roomTypes.length > 0 ? (
          <FormControl size="small" sx={{ minWidth: 220 }}>
            <InputLabel id="offers-room-type-filter">
              {t('offers.filters.roomType')}
            </InputLabel>
            <Select
              labelId="offers-room-type-filter"
              label={t('offers.filters.roomType')}
              value={roomTypeFilter}
              onChange={(e) => {
                setRoomTypeFilter(e.target.value);
                setPage(1);
              }}
            >
              <MenuItem value="all">{t('offers.filters.allRoomTypes')}</MenuItem>
              {roomTypes.map((rt) => (
                <MenuItem key={rt.id} value={String(rt.id)}>
                  {rt.name}
                </MenuItem>
              ))}
            </Select>
          </FormControl>
        ) : null}
      </Stack>

      {successMessage ? (
        <Alert severity="success" role="alert" onClose={() => setSuccessMessage(null)}>
          {successMessage}
        </Alert>
      ) : null}
      {claimMutation.error ? (
        <Alert severity="error" role="alert" ref={claimErrorRef} tabIndex={-1} onClose={() => claimMutation.reset()}>
          {guestErrorMessage(claimMutation.error, t('offers.claimFailed'))}
        </Alert>
      ) : null}

      {pagedEntries.length === 0 ? (
        <Box sx={{ textAlign: 'center', py: 5 }}>
          <Typography variant="h6">{t('offers.filters.noMatchesTitle')}</Typography>
          <Typography variant="body2" sx={{ color: 'text.secondary', mt: 0.5 }}>
            {t('offers.filters.noMatchesBody')}
          </Typography>
        </Box>
      ) : (
        <Grid container spacing={2}>
          {pagedEntries.map((entry) => (
            <Grid size={{ xs: 12, sm: 6, lg: 4 }} key={entry.promotion.id}>
              <PromotionCard
                promotion={entry.promotion}
                roomTypeNamesById={roomTypeNamesById}
                isPortal={isPortal}
                canClaim={entry.can_claim}
                hasVoucher={entry.has_voucher}
                claimUnavailableReason={claimUnavailableLabel(entry, t)}
                isClaiming={
                  claimMutation.isPending &&
                  claimMutation.variables?.promotionId === entry.promotion.id
                }
                onClaim={() => handleClaim(entry)}
                onSignIn={() => navigate('/login')}
                onBookWithOffer={() =>
                  navigate(
                    `/guest-portal?view=booking&offer=${encodeURIComponent(entry.promotion.slug)}`
                  )
                }
              />
            </Grid>
          ))}
        </Grid>
      )}

      {totalPages > 1 ? (
        <Box sx={{ display: 'flex', justifyContent: 'center', pt: 1 }}>
          <Pagination
            count={totalPages}
            page={safePage}
            onChange={(_, nextPage) => setPage(nextPage)}
            color="primary"
          />
        </Box>
      ) : null}
    </Stack>
  );
}
