import React, { useEffect, useRef, useState } from 'react';
import {
  Autocomplete,
  Badge,
  Box,
  Chip,
  FormControl,
  IconButton,
  InputAdornment,
  MenuItem,
  Select,
  Stack,
  TextField,
} from '@mui/material';
import {
  Clear as ClearIcon,
  Search as SearchIcon,
  Tune as TuneIcon,
} from '@mui/icons-material';
import { formatShortDate, formatShortMonth, type BookingView } from '../../utils/bookingPageUtils';
import { useIsPhone } from '../../../../hooks/useIsPhone';
import { useTranslation } from '../../../../i18n';
import { FilterSheet } from '../../../../components/common/FilterSheet';

interface BookingFiltersBarProps {
  searchQuery: string;
  onSearchQueryChange: (value: string) => void;
  paymentMethodFilter: string;
  onPaymentMethodFilterChange: (value: string) => void;
  onlineChannelFilter: string;
  onOnlineChannelFilterChange: (value: string) => void;
  searchDate: string;
  onSearchDateChange: (value: string) => void;
  onClearSearchDate: () => void;
  monthSearch: string;
  onMonthSearchChange: (value: string) => void;
  onClearMonthSearch: () => void;
  bookingView: BookingView;
  onSelectView: (view: BookingView) => void;
  viewCounts: { all: number; arriving: number; inHouse: number; departing: number; upcoming: number; due: number; normalDue: number; companyDue: number };
  hasActiveFilters: boolean;
  onClearFilters: () => void;
  paymentMethods: string[];
  onlineChannels: string[];
  monthOptions: { value: string; label: string }[];
}

const BookingFiltersBar: React.FC<BookingFiltersBarProps> = ({
  searchQuery,
  onSearchQueryChange,
  paymentMethodFilter,
  onPaymentMethodFilterChange,
  onlineChannelFilter,
  onOnlineChannelFilterChange,
  searchDate,
  onSearchDateChange,
  onClearSearchDate,
  monthSearch,
  onMonthSearchChange,
  onClearMonthSearch,
  bookingView,
  onSelectView,
  viewCounts,
  hasActiveFilters,
  onClearFilters,
  paymentMethods,
  onlineChannels,
  monthOptions,
}) => {
  const isPhone = useIsPhone();
  const { t } = useTranslation('bookings');
  const [filtersOpen, setFiltersOpen] = useState(false);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const slashFocusPendingRef = useRef(false);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== '/' || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName) || target.isContentEditable)
      ) {
        return;
      }
      e.preventDefault();
      slashFocusPendingRef.current = true;
      window.setTimeout(() => searchInputRef.current?.focus(), 0);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const searchField = (
    <TextField
      fullWidth
      size="medium"
      inputRef={searchInputRef}
      placeholder={t('filters.searchPlaceholder')}
      value={searchQuery}
      onChange={(e) => {
        if (slashFocusPendingRef.current) {
          slashFocusPendingRef.current = false;
          if (!searchQuery && e.target.value === '/') return;
        }
        onSearchQueryChange(e.target.value);
      }}
      onKeyDown={(e) => {
        slashFocusPendingRef.current = false;
        if (e.key === 'Escape' && searchQuery) {
          e.preventDefault();
          onSearchQueryChange('');
        }
      }}
      slotProps={{
        input: {
          startAdornment: (
            <InputAdornment position="start">
              <SearchIcon />
            </InputAdornment>
          ),
          endAdornment: searchQuery ? (
            <InputAdornment position="end">
              <IconButton
                size="small"
                aria-label={t('filters.clearSearchAria')}
                onClick={() => onSearchQueryChange('')}
              >
                <ClearIcon fontSize="small" />
              </IconButton>
            </InputAdornment>
          ) : !isPhone ? (
            <InputAdornment position="end">
              <Box
                component="kbd"
                sx={{
                  fontFamily: 'monospace',
                  fontSize: '0.7rem',
                  fontWeight: 700,
                  px: 0.75,
                  py: 0.2,
                  borderRadius: 0.75,
                  bgcolor: 'action.hover',
                  border: '1px solid',
                  borderColor: 'divider',
                  color: 'text.secondary',
                }}
              >
                /
              </Box>
            </InputAdornment>
          ) : undefined,
        }
      }}
    />
  );

  const secondaryFilters = (
    <>
      <Autocomplete<string, false, false, true>
        freeSolo
        fullWidth
        size="medium"
        options={paymentMethods}
        value={paymentMethodFilter || null}
        onChange={(_, value) => onPaymentMethodFilterChange(value ?? '')}
        renderInput={(params) => (
          <TextField {...params} label={t('filters.paymentMethod')} placeholder={t('filters.any')} />
        )}
      />
      <Autocomplete<string, false, false, true>
        freeSolo
        fullWidth
        size="medium"
        options={onlineChannels}
        value={onlineChannelFilter || null}
        onChange={(_, value) => onOnlineChannelFilterChange(value ?? '')}
        renderInput={(params) => (
          <TextField {...params} label={t('filters.onlineChannel')} placeholder={t('filters.any')} />
        )}
      />
      <TextField
        fullWidth
        size="medium"
        label={t('filters.searchDate')}
        type="date"
        value={searchDate}
        onChange={(e) => onSearchDateChange(e.target.value)}
        slotProps={{
          inputLabel: { shrink: true }
        }}
      />
      <FormControl fullWidth size="medium">
        <Select
          aria-label={t('filters.searchMonth')}
          value={monthSearch}
          displayEmpty
          onChange={(e) => onMonthSearchChange(e.target.value as string)}
        >
          <MenuItem value="">{t('filters.anyMonth')}</MenuItem>
          {monthOptions.map((option) => (
            <MenuItem key={option.value} value={option.value}>{option.label}</MenuItem>
          ))}
        </Select>
      </FormControl>
    </>
  );

  const sheetFilterCount =
    (paymentMethodFilter ? 1 : 0) +
    (onlineChannelFilter ? 1 : 0) +
    (searchDate ? 1 : 0) +
    (monthSearch ? 1 : 0);

  const chipsRow = (
    <Stack
      direction="row"
      spacing={1}
      useFlexGap
      sx={isPhone ? {
        mt: 1.25,
        flexWrap: 'nowrap',
        overflowX: 'auto',
        mx: -1.5,
        px: 1.5,
        scrollbarWidth: 'none',
        '&::-webkit-scrollbar': { display: 'none' },
        '& .MuiChip-root': { flexShrink: 0 },
      } : {
        flexWrap: "wrap",
        mt: 1.5
      }}>
      {[
        { key: 'all', label: t('filters.view.all'), count: viewCounts.all },
        { key: 'arriving', label: t('filters.view.arriving'), count: viewCounts.arriving },
        { key: 'in_house', label: t('filters.view.in_house'), count: viewCounts.inHouse },
        { key: 'departing', label: t('filters.view.departing'), count: viewCounts.departing },
        { key: 'upcoming', label: t('filters.view.upcoming'), count: viewCounts.upcoming },
        { key: 'balance', label: t('filters.view.balance'), count: viewCounts.due },
        { key: 'normal_balance', label: t('filters.view.normal_balance'), count: viewCounts.normalDue },
        { key: 'company_balance', label: t('filters.view.company_balance'), count: viewCounts.companyDue },
      ].map((filter) => (
        <Chip
          key={filter.key}
          label={`${filter.label}  ${filter.count}`}
          onClick={() => onSelectView(filter.key as BookingView)}
          sx={{
            height: 34,
            px: 0.5,
            fontWeight: 900,
            bgcolor: bookingView === filter.key ? 'text.primary' : 'background.paper',
            color: bookingView === filter.key ? 'background.paper' : 'text.primary',
            '&:hover, &:focus, &.Mui-focusVisible': {
              bgcolor: bookingView === filter.key ? 'text.primary' : 'action.hover',
            },
          }}
        />
      ))}
      {hasActiveFilters && (
        <Chip
          icon={<ClearIcon />}
          label={t('filters.clear')}
          variant="outlined"
          onClick={onClearFilters}
          sx={{ height: 34, fontWeight: 800 }}
        />
      )}
      {searchDate && (
        <Chip
          label={t('filters.dateChip', { date: formatShortDate(searchDate) })}
          onDelete={onClearSearchDate}
          sx={{ height: 34, fontWeight: 800 }}
        />
      )}
      {monthSearch && (
        <Chip
          label={t('filters.monthChip', { month: formatShortMonth(monthSearch) })}
          onDelete={onClearMonthSearch}
          sx={{ height: 34, fontWeight: 800 }}
        />
      )}
    </Stack>
  );

  if (isPhone) {
    return (
      <Box sx={{ p: 1.5, borderBottom: '1px solid', borderColor: 'divider' }}>
        <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
          <Box sx={{ flex: 1, minWidth: 0 }}>{searchField}</Box>
          <Badge badgeContent={sheetFilterCount} color="primary">
            <IconButton
              aria-label={t('filters.openAria')}
              onClick={() => setFiltersOpen(true)}
              sx={{
                border: '1px solid',
                borderColor: 'divider',
                borderRadius: 2,
              }}
            >
              <TuneIcon />
            </IconButton>
          </Badge>
        </Stack>
        {chipsRow}
        <FilterSheet
          open={filtersOpen}
          onClose={() => setFiltersOpen(false)}
          onReset={() => {
            onPaymentMethodFilterChange('all');
            onOnlineChannelFilterChange('all');
            onClearSearchDate();
            onClearMonthSearch();
          }}
        >
          {secondaryFilters}
        </FilterSheet>
      </Box>
    );
  }

  return (
    <Box sx={{ p: 2, borderBottom: '1px solid', borderColor: 'divider' }}>
      <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: 'repeat(2, minmax(0, 1fr))', lg: 'minmax(0, 1.9fr) repeat(4, minmax(0, 1fr))' }, gap: 1.25 }}>
        {searchField}
        {secondaryFilters}
      </Box>
      {chipsRow}
    </Box>
  );
};

export default BookingFiltersBar;
