import { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  MenuItem,
  Paper,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Typography,
} from '@mui/material';

import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { TableScroll } from '../../../components/data-table/TableScroll';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n/useTranslation';
import ModernDatePicker from '../../../components/common/ModernDatePicker';
import { formatCurrency, toNumber } from '../../../utils/currency';
import { addLocalDays, formatLocalDate } from '../../../utils/date';
import { useRatePlans, useRateRoomTypes } from '../../rates/hooks/useRatePlans';
import { useChannelPreview } from '../hooks/useChannels';
import { simulateChannelPricingFast } from '../../../wasm/pricingClient';
import { useErpWasmReady } from '../../../hooks/useErpWasmReady';

interface Props {
  channelId: number;
}

const optNum = (value: string | number | null | undefined): number | null =>
  value === null || value === undefined ? null : toNumber(value);

/** Preview calculator: resolve one stay on this channel without writing. */
export const PreviewPanel = ({ channelId }: Props) => {
  const { t } = useTranslation('channels');
  const isPhone = useIsPhone();
  const roomTypes = useRateRoomTypes();
  const plans = useRatePlans();
  const preview = useChannelPreview();
  const wasmReady = useErpWasmReady();

  const [roomTypeId, setRoomTypeId] = useState('');
  const [ratePlanId, setRatePlanId] = useState('');
  const [checkIn, setCheckIn] = useState(() => formatLocalDate(new Date()));
  const [checkOut, setCheckOut] = useState(() =>
    formatLocalDate(addLocalDays(new Date(), 1)),
  );

  const canRun = roomTypeId !== '' && checkIn < checkOut;

  const run = () => {
    preview.mutate({
      channel_id: channelId,
      room_type_id: Number(roomTypeId),
      rate_plan_id: ratePlanId === '' ? null : Number(ratePlanId),
      check_in: checkIn,
      check_out: checkOut,
    });
  };

  const result = preview.data;
  const wasmSim = useMemo(() => {
    void wasmReady;
    if (!result?.nights?.length) return null;
    return simulateChannelPricingFast({
      nights: result.nights.map((n) => ({
        date: n.date,
        sourceRate: n.source_rate,
        sellingPrice: n.selling_price,
        netRate: n.net_rate,
      })),
    });
  }, [result, wasmReady]);
  const displaySellingSubtotal =
    optNum(result?.selling_subtotal) ??
    (wasmSim && wasmSim.totalSelling > 0 ? wasmSim.totalSelling : null);
  const displayCommission =
    optNum(result?.commission_amount) ??
    (wasmSim && wasmSim.totalCommission > 0 ? wasmSim.totalCommission : null);
  const displayNet =
    optNum(result?.net_revenue) ??
    (wasmSim && wasmSim.totalNet > 0 ? wasmSim.totalNet : null);

  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
      <Box
        sx={{
          display: 'grid',
          gridTemplateColumns: { xs: '1fr', sm: 'repeat(2, 1fr)', md: 'repeat(4, minmax(0, 1fr)) auto' },
          gap: 1.5,
          alignItems: 'center',
        }}
      >
        <TextField
          select
          size="small"
          fullWidth
          label={t('preview.roomType')}
          value={roomTypeId}
          onChange={(event) => setRoomTypeId(event.target.value)}
        >
          {(roomTypes.data ?? []).map((rt) => (
            <MenuItem key={rt.id} value={String(rt.id)}>
              {rt.name}
            </MenuItem>
          ))}
        </TextField>
        <TextField
          select
          size="small"
          fullWidth
          label={t('preview.ratePlan')}
          value={ratePlanId}
          onChange={(event) => setRatePlanId(event.target.value)}
        >
          <MenuItem value="">{t('rules.scopeAnyPlan')}</MenuItem>
          {(plans.data ?? []).map((plan) => (
            <MenuItem key={plan.id} value={String(plan.id)}>
              {plan.name}
            </MenuItem>
          ))}
        </TextField>
        <ModernDatePicker
          label={t('preview.checkIn')}
          value={checkIn}
          onChange={setCheckIn}
          margin="none"
          size="small"
        />
        <ModernDatePicker
          label={t('preview.checkOut')}
          value={checkOut}
          onChange={setCheckOut}
          margin="none"
          size="small"
        />
        <Button
          variant="contained"
          onClick={run}
          disabled={!canRun || preview.isPending}
          sx={{ width: { xs: '100%', md: 'auto' }, minHeight: { xs: 44, md: 40 }, gridColumn: { xs: '1 / -1', md: 'auto' } }}
        >
          {t('preview.run')}
        </Button>
      </Box>
      {checkIn >= checkOut && (
        <Alert severity="warning">{t('preview.windowError')}</Alert>
      )}
      {preview.error && <Alert severity="error">{t('preview.error')}</Alert>}

      {result && (
        <>
          {isPhone ? (
            <Paper variant="outlined" sx={{ overflow: 'hidden' }}>
              {result.nights.map((night) => {
                const sellDisplay =
                  optNum(night.selling_price) !== null
                    ? formatCurrency(toNumber(night.selling_price), result.currency)
                    : night.net_rate !== null
                      ? `${formatCurrency(toNumber(night.net_rate), result.currency)} ${t('matrix.netTag')}`
                      : '—';
                return (
                  <Box
                    key={night.date}
                    sx={{ borderBottom: '1px solid', borderColor: 'divider', '&:last-child': { borderBottom: 0 } }}
                  >
                    <MobileCardRow
                      title={night.date}
                      subtitle={night.rule_label}
                      wrapSubtitle
                      meta={`${t('preview.columns.sourceRate')}: ${formatCurrency(toNumber(night.source_rate), result.currency)}`}
                      status={
                        <Typography variant="body2" sx={{ fontWeight: 700, fontVariantNumeric: 'tabular-nums' }}>
                          {sellDisplay}
                        </Typography>
                      }
                    />
                  </Box>
                );
              })}
            </Paper>
          ) : (
          <TableScroll stickyFirstColumn>
            <Table size="small">
              <TableHead>
                <TableRow>
                  <TableCell>{t('preview.columns.date')}</TableCell>
                  <TableCell align="right">{t('preview.columns.sourceRate')}</TableCell>
                  <TableCell align="right">{t('preview.columns.sellingPrice')}</TableCell>
                  <TableCell>{t('preview.columns.rule')}</TableCell>
                </TableRow>
              </TableHead>
              <TableBody>
                {result.nights.map((night) => (
                  <TableRow key={night.date}>
                    <TableCell>{night.date}</TableCell>
                    <TableCell align="right">
                      {formatCurrency(toNumber(night.source_rate), result.currency)}
                    </TableCell>
                    <TableCell align="right">
                      {optNum(night.selling_price) !== null
                        ? formatCurrency(toNumber(night.selling_price), result.currency)
                        : night.net_rate !== null
                          ? `${formatCurrency(toNumber(night.net_rate), result.currency)} ${t('matrix.netTag')}`
                          : '—'}
                    </TableCell>
                    <TableCell>{night.rule_label}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </TableScroll>
          )}
          <Box sx={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
            <Typography variant="body2">
              {t('preview.sellingSubtotal')}:{' '}
              <strong>
                {displaySellingSubtotal !== null
                  ? formatCurrency(displaySellingSubtotal, result.currency)
                  : t('preview.channelManaged')}
              </strong>
            </Typography>
            <Typography variant="body2">
              {t('preview.estimatedCommission')}:{' '}
              <strong>
                {displayCommission !== null
                  ? formatCurrency(displayCommission, result.currency)
                  : '—'}
              </strong>
            </Typography>
            <Typography variant="body2">
              {t('preview.estimatedNet')}:{' '}
              <strong>
                {displayNet !== null
                  ? formatCurrency(displayNet, result.currency)
                  : '—'}
              </strong>
            </Typography>
          </Box>
          <Typography variant="caption" color="text.secondary">
            {t('preview.disclaimer')}
          </Typography>
        </>
      )}
    </Box>
  );
};
