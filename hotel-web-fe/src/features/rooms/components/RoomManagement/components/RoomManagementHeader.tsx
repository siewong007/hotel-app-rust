// Page header for Room Management: title + room/floor summary, today's date,
// quick status stat tiles, and the status / attribute filter rows.

import React, { useEffect, useMemo, useRef } from 'react';
import { Box, Button, IconButton, Paper, Typography, ToggleButton, ToggleButtonGroup, TextField, InputAdornment } from '@mui/material';
import {
  Close as CloseIcon,
  Hotel as HotelIcon,
  Block as BlockIcon,
  SmokingRooms as SmokingIcon,
  AutoAwesome as SparkleIcon,
  Search as SearchIcon,
  GridView as GridViewIcon,
  TableChart as RackViewIcon,
  CheckBox as BulkSelectIcon,
} from '@mui/icons-material';
import type { SortingState } from '@tanstack/react-table';
import type { Room } from '../../../../../types';
import { formatHotelDate } from '../../../../../utils/date';
import { useIsPhone } from '../../../../../hooks/useIsPhone';
import { SearchAndFilters } from '../../../../../components/common/SearchAndFilters';
import StatStrip from '../../../../../components/common/StatStrip';
import { SortControl } from '../../../../../components/data-table/SortControl';
import { useTranslation } from '../../../../../i18n/useTranslation';
import type { RoomStatusType } from '../../../config';
import { getStatusAccentColor } from '../../../config';
import {
  DEFAULT_ROOM_SORT,
  type RoomFilterOption,
  type RoomAttributeFilters,
} from '../../../hooks/useRoomManagementFilters';
import type { SortFieldOption, SortPreset } from '../../../../../utils/sorting';

/** Alpha-composite a color that may be a `var(--hotel-*)` token — MUI `alpha()`
 *  can't parse CSS variables, `color-mix` handles both hex and var(). */
const tint = (color: string, pct: number) =>
  `color-mix(in srgb, ${color} ${pct}%, transparent)`;

interface RoomManagementHeaderProps {
  rooms: Room[];
  occupancyRate: number;
  availableCount: number;
  occupiedCount: number;
  reservedCount: number;
  dirtyCount: number;
  maintenanceCount: number;
  statusFilter: RoomStatusType | 'all';
  onStatusFilterChange: (value: RoomStatusType | 'all') => void;
  filterOptions: RoomFilterOption[];
  attrFilters: RoomAttributeFilters;
  onToggleAttr: (key: keyof RoomAttributeFilters) => void;
  smokingCount: number;
  dailyCleaningCount: number;
  noCleaningCount: number;
  floors: number[];
  floorFilter: number | 'all';
  onFloorFilterChange: (value: number | 'all') => void;
  wings?: string[];
  wingFilter?: string;
  onWingFilterChange?: (value: string) => void;
  viewMode?: 'grid' | 'rack';
  onViewModeChange?: (mode: 'grid' | 'rack') => void;
  selectionMode?: boolean;
  onToggleSelectionMode?: () => void;
  roomSearch: string;
  onRoomSearchChange: (value: string) => void;
  sorting?: SortingState;
  onSortingChange?: (next: SortingState) => void;
  isDefaultSort?: boolean;
  onResetSort?: () => void;
  prioritySort?: boolean;
  onTogglePrioritySort?: () => void;
}

const RoomManagementHeader: React.FC<RoomManagementHeaderProps> = ({
  rooms,
  occupancyRate,
  availableCount,
  occupiedCount,
  reservedCount,
  dirtyCount,
  maintenanceCount,
  statusFilter,
  onStatusFilterChange,
  filterOptions,
  attrFilters,
  onToggleAttr,
  smokingCount,
  dailyCleaningCount,
  noCleaningCount,
  floors,
  floorFilter,
  onFloorFilterChange,
  wings = [],
  wingFilter = 'all',
  onWingFilterChange,
  viewMode = 'grid',
  onViewModeChange,
  selectionMode = false,
  onToggleSelectionMode,
  roomSearch,
  onRoomSearchChange,
  sorting = DEFAULT_ROOM_SORT,
  onSortingChange,
  isDefaultSort = true,
  onResetSort,
  prioritySort = false,
  onTogglePrioritySort,
}) => {
  const isPhone = useIsPhone();
  const { t } = useTranslation('rooms');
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

  // Non-default selections surfaced on the phone filter-button badge — the
  // same set handleResetFilters restores (status pills, attribute chips, floor
  // chip, attention-first sort; the room# search stays visible so it is not
  // counted).
  const sortCustomized = onSortingChange ? !isDefaultSort : prioritySort;

  const activeFilterCount =
    (statusFilter !== 'all' ? 1 : 0) +
    (attrFilters.smoking ? 1 : 0) +
    (attrFilters.daily ? 1 : 0) +
    (attrFilters.nodaily ? 1 : 0) +
    (floorFilter !== 'all' ? 1 : 0) +
    (wingFilter !== 'all' ? 1 : 0) +
    (sortCustomized ? 1 : 0);

  const handleResetFilters = () => {
    onStatusFilterChange('all');
    if (attrFilters.smoking) onToggleAttr('smoking');
    if (attrFilters.daily) onToggleAttr('daily');
    if (attrFilters.nodaily) onToggleAttr('nodaily');
    onFloorFilterChange('all');
    onWingFilterChange?.('all');
    onRoomSearchChange('');
    if (onResetSort) {
      onResetSort();
    } else if (prioritySort) {
      onTogglePrioritySort?.();
    }
  };

  const sortFields = useMemo<SortFieldOption[]>(
    () => [
      { id: 'room_number', label: t('sort.fields.roomNumber'), kind: 'alphanumeric' },
      { id: 'attention', label: t('sort.fields.attention'), kind: 'status' },
      { id: 'floor', label: t('sort.fields.floor'), kind: 'number', defaultDesc: false },
      { id: 'status', label: t('sort.fields.status'), kind: 'status' },
      { id: 'room_type', label: t('sort.fields.roomType'), kind: 'text' },
      { id: 'rate', label: t('sort.fields.rate'), kind: 'number' },
      { id: 'wing', label: t('sort.fields.wing'), kind: 'text' },
    ],
    [t],
  );

  const sortPresets = useMemo<SortPreset[]>(
    () => [
      { id: 'room-number', label: t('sort.presets.roomNumber'), sorting: DEFAULT_ROOM_SORT },
      {
        id: 'attention-first',
        label: t('sort.presets.attentionFirst'),
        sorting: [
          { id: 'attention', desc: false },
          { id: 'room_number', desc: false },
        ],
      },
      {
        id: 'status-room',
        label: t('sort.presets.statusRoom'),
        sorting: [
          { id: 'status', desc: false },
          { id: 'room_number', desc: false },
        ],
      },
      {
        id: 'highest-rate',
        label: t('sort.presets.highestRate'),
        sorting: [
          { id: 'rate', desc: true },
          { id: 'room_number', desc: false },
        ],
      },
      {
        id: 'floor-room',
        label: t('sort.presets.floorRoom'),
        sorting: [
          { id: 'floor', desc: false },
          { id: 'room_number', desc: false },
        ],
      },
    ],
    [t],
  );

  // --- Shared controlled filter controls ---------------------------------
  // Both layouts render these same elements: desktop lays them out in one
  // inline row, phone mounts them inside the SearchAndFilters FilterSheet.
  // Values/handlers all come from props, so the sheet's unmount-on-close is
  // safe — no local state lives inside these controls.

  const statusFilterGroup = (
    <ToggleButtonGroup
      exclusive
      size="small"
      value={statusFilter}
      onChange={(_, value) => {
        if (value) onStatusFilterChange(value);
      }}
      sx={{ gap: 0.75, rowGap: 0.75, flexWrap: 'wrap' }}
    >
      {filterOptions.map((item) => {
        const selected = statusFilter === item.value;
        return (
          <ToggleButton
            key={item.value}
            value={item.value}
            sx={{
              border: '1px solid !important',
              borderColor: selected ? `${tint(item.color === 'transparent' ? 'var(--hotel-text)' : item.color, 55)} !important` : 'divider',
              borderRadius: '999px !important',
              px: 1.5,
              py: 0.4,
              gap: 0.75,
              color: 'text.primary',
              bgcolor: selected
                ? (item.color === 'transparent' ? 'action.selected' : tint(item.color, 12))
                : 'background.paper',
              textTransform: 'none',
              '&:hover': { bgcolor: item.color === 'transparent' ? 'action.hover' : tint(item.color, 8) },
            }}
          >
            <Box
              sx={{
                width: 9,
                height: 9,
                borderRadius: '50%',
                bgcolor: item.color,
                border: item.value === 'all' ? '1px solid' : 0,
                borderColor: 'divider',
              }}
            />
            <Typography variant="caption" sx={{ fontWeight: 700 }}>{item.label}</Typography>
            <Typography variant="caption" sx={{ color: 'text.secondary', fontWeight: 500 }}>
              {item.count}
            </Typography>
          </ToggleButton>
        );
      })}
    </ToggleButtonGroup>
  );

  const attributeChips = ([
    { key: 'smoking' as const, label: t('header.attrSmoking'), count: smokingCount, color: 'var(--hotel-warning)', icon: <SmokingIcon sx={{ fontSize: 15 }} /> },
    { key: 'daily' as const, label: t('header.attrDaily'), count: dailyCleaningCount, color: 'var(--hotel-success)', icon: <SparkleIcon sx={{ fontSize: 15 }} /> },
    { key: 'nodaily' as const, label: t('header.attrNoDaily'), count: noCleaningCount, color: 'var(--hotel-neutral)', icon: <BlockIcon sx={{ fontSize: 15 }} /> },
  ]).map((item) => {
    const selected = attrFilters[item.key];
    return (
      <Box
        key={item.key}
        component="button"
        onClick={() => onToggleAttr(item.key)}
        sx={{
          display: 'inline-flex',
          alignItems: 'center',
          gap: 0.75,
          px: 1.5,
          py: 0.5,
          cursor: 'pointer',
          border: '1px solid',
          borderColor: selected ? tint(item.color, 55) : 'divider',
          borderRadius: '999px',
          color: 'text.primary',
          bgcolor: selected ? tint(item.color, 12) : 'background.paper',
          font: 'inherit',
          '&:hover': { bgcolor: selected ? tint(item.color, 18) : tint(item.color, 6) },
          '& svg': { color: item.color },
        }}
      >
        {item.icon}
        <Typography variant="caption" sx={{ fontWeight: 700 }}>{item.label}</Typography>
        <Typography variant="caption" sx={{ color: 'text.secondary', fontWeight: 500 }}>
          {item.count}
        </Typography>
      </Box>
    );
  });

  const floorChips = (['all', ...floors] as (number | 'all')[]).map((floor) => {
    const selected = floorFilter === floor;
    return (
      <Box
        key={floor}
        component="button"
        onClick={() => onFloorFilterChange(floor)}
        sx={{
          display: 'inline-flex',
          alignItems: 'center',
          px: 1.25,
          py: 0.5,
          cursor: 'pointer',
          border: '1px solid',
          borderColor: selected ? tint('var(--hotel-info)', 55) : 'divider',
          borderRadius: '999px',
          color: 'text.primary',
          bgcolor: selected ? 'var(--hotel-info-bg)' : 'background.paper',
          font: 'inherit',
          '&:hover': { bgcolor: selected ? tint('var(--hotel-info)', 18) : 'action.hover' },
        }}
      >
        <Typography variant="caption" sx={{ fontWeight: 700 }}>
          {floor === 'all' ? t('header.allFloors') : t('header.floorN', { floor })}
        </Typography>
      </Box>
    );
  });

  const wingChips = wings.length > 0 && onWingFilterChange
    ? (['all', ...wings] as string[]).map((wing) => {
        const selected = wingFilter === wing;
        return (
          <Box
            key={`wing-${wing}`}
            component="button"
            onClick={() => onWingFilterChange(wing)}
            sx={{
              display: 'inline-flex',
              alignItems: 'center',
              px: 1.25,
              py: 0.5,
              cursor: 'pointer',
              border: '1px solid',
              borderColor: selected ? tint('var(--hotel-primary)', 55) : 'divider',
              borderRadius: '999px',
              color: 'text.primary',
              bgcolor: selected ? 'var(--hotel-primary-subtle)' : 'background.paper',
              font: 'inherit',
              '&:hover': { bgcolor: selected ? tint('var(--hotel-primary)', 18) : 'action.hover' },
            }}
          >
            <Typography variant="caption" sx={{ fontWeight: 700 }}>
              {wing === 'all' ? t('header.allWings') : t('header.wingN', { wing })}
            </Typography>
          </Box>
        );
      })
    : null;

  const viewAndBulkControls = (onViewModeChange || onToggleSelectionMode) ? (
    <Box sx={{ display: 'inline-flex', alignItems: 'center', gap: 0.75 }}>
      {onViewModeChange && (
        <ToggleButtonGroup
          exclusive
          size="small"
          value={viewMode}
          onChange={(_e, next) => {
            if (next) onViewModeChange(next);
          }}
        >
          <ToggleButton value="grid" aria-label={t('header.viewGrid')} sx={{ py: 0.35, px: 1, fontSize: '0.72rem', textTransform: 'none', gap: 0.5 }}>
            <GridViewIcon sx={{ fontSize: 15 }} />
            {t('header.viewGrid')}
          </ToggleButton>
          <ToggleButton value="rack" aria-label={t('header.viewRack')} sx={{ py: 0.35, px: 1, fontSize: '0.72rem', textTransform: 'none', gap: 0.5 }}>
            <RackViewIcon sx={{ fontSize: 15 }} />
            {t('header.viewRack')}
          </ToggleButton>
        </ToggleButtonGroup>
      )}
      {onToggleSelectionMode && (
        <Box
          component="button"
          type="button"
          onClick={onToggleSelectionMode}
          aria-pressed={selectionMode}
          sx={{
            display: 'inline-flex',
            alignItems: 'center',
            gap: 0.5,
            px: 1.25,
            py: 0.5,
            cursor: 'pointer',
            border: '1px solid',
            borderColor: selectionMode ? tint('var(--hotel-primary)', 55) : 'divider',
            borderRadius: '999px',
            color: selectionMode ? 'var(--hotel-primary-text)' : 'text.primary',
            bgcolor: selectionMode ? 'var(--hotel-primary-subtle)' : 'background.paper',
            font: 'inherit',
            '&:hover': { bgcolor: 'action.hover' },
          }}
        >
          <BulkSelectIcon sx={{ fontSize: 15 }} />
          <Typography variant="caption" sx={{ fontWeight: 700 }}>
            {t('header.bulkSelect')}
          </Typography>
        </Box>
      )}
    </Box>
  ) : null;

  const searchField = (
    <TextField
      size="small"
      inputRef={searchInputRef}
      value={roomSearch}
      onChange={(e) => {
        if (slashFocusPendingRef.current) {
          slashFocusPendingRef.current = false;
          if (!roomSearch && e.target.value === '/') return;
        }
        onRoomSearchChange(e.target.value);
      }}
      onKeyDown={(e) => {
        slashFocusPendingRef.current = false;
        if (e.key === 'Escape' && roomSearch) {
          e.preventDefault();
          onRoomSearchChange('');
        }
      }}
      placeholder={t('header.roomSearchPlaceholder')}
      slotProps={{
        input: {
          startAdornment: (
            <InputAdornment position="start">
              <SearchIcon sx={{ fontSize: 16, color: 'text.secondary' }} />
            </InputAdornment>
          ),
          endAdornment: roomSearch ? (
            <InputAdornment position="end">
              <IconButton
                size="small"
                aria-label={t('header.clearSearchAria')}
                onClick={() => onRoomSearchChange('')}
                sx={{ p: 0.25 }}
              >
                <CloseIcon sx={{ fontSize: 14 }} />
              </IconButton>
            </InputAdornment>
          ) : !isPhone ? (
            <InputAdornment position="end">
              <Box
                component="kbd"
                sx={{
                  fontFamily: 'monospace',
                  fontSize: '0.65rem',
                  fontWeight: 700,
                  px: 0.6,
                  py: 0.1,
                  borderRadius: 0.75,
                  bgcolor: 'action.hover',
                  border: '1px solid',
                  borderColor: 'divider',
                  color: 'text.secondary',
                  lineHeight: 1.2,
                }}
              >
                /
              </Box>
            </InputAdornment>
          ) : undefined,
        },
        htmlInput: { 'aria-label': t('header.roomSearchAria') },
      }}
      sx={{
        width: isPhone ? '100%' : 220,
        '& .MuiInputBase-root': {
          borderRadius: 999,
          fontSize: isPhone ? '0.875rem' : '0.75rem',
          height: isPhone ? 40 : 30,
        },
      }}
    />
  );

  const sortControl = (
    <SortControl
      fields={sortFields}
      sorting={sorting}
      onChange={(next) => onSortingChange?.(next)}
      defaultSorting={DEFAULT_ROOM_SORT}
      presets={sortPresets}
    />
  );

  const sheetSectionLabel = (text: string) => (
    <Typography
      variant="caption"
      sx={{ display: 'block', fontWeight: 600, color: 'text.secondary', mb: 0.75 }}
    >
      {text}
    </Typography>
  );

  return (
    <Paper
      elevation={0}
      sx={{
        mb: 0,
        bgcolor: 'background.paper',
        border: '1px solid',
        borderColor: 'divider',
        borderRadius: 2,
        overflow: 'hidden',
      }}
    >
      {/* Title and Stats Row */}
      <Box sx={{
        display: 'flex',
        alignItems: 'center',
        flexWrap: 'wrap',
        gap: 2,
        px: 2.5,
        py: 2,
        borderBottom: '1px solid',
        borderColor: 'divider',
      }}>
        {/* Title Section with icon badge */}
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.5, minWidth: 0 }}>
          <Box
            sx={{
              width: 44,
              height: 44,
              borderRadius: 1.5,
              bgcolor: 'var(--hotel-primary-subtle)',
              color: 'var(--hotel-primary-text)',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              flexShrink: 0,
            }}
          >
            <HotelIcon sx={{ fontSize: 24 }} />
          </Box>
          <Box sx={{ minWidth: 0 }}>
            <Typography sx={{ fontWeight: 800, fontSize: '1.25rem', lineHeight: 1.15, letterSpacing: '-0.01em' }}>
              {t('header.title')}
            </Typography>
            <Typography variant="caption" sx={{ color: 'text.secondary', fontWeight: 500 }}>
              {t('header.roomsCount', { count: rooms.length })}
              {(() => {
                const floors = Array.from(
                  new Set(rooms.map((r) => r.floor).filter((f): f is number => f != null))
                ).sort((a, b) => a - b);
                if (floors.length === 0) return '';
                if (floors.length === 1) return ` · ${t('header.floorSingle', { floor: floors[0] })}`;
                return ` · ${t('header.floorRange', { first: floors[0], last: floors[floors.length - 1] })}`;
              })()}
              {' · '}
              {t('header.occupancy', { rate: occupancyRate })}
            </Typography>
          </Box>
        </Box>

        {/* Center: today's date */}
        <Box sx={{ flex: 1, display: 'flex', justifyContent: 'center' }}>
          <Typography variant="body2" sx={{ color: 'text.secondary', fontWeight: 600 }}>
            {formatHotelDate(new Date())} · {t('header.liveStatus')}
          </Typography>
        </Box>

        {/* Quick Stats - StatStrip on phone, interactive filter tiles on desktop */}
        {(() => {
          const statItems = ([
            { count: availableCount, label: t('header.statAvailable'), status: 'available' as const, show: true },
            { count: occupiedCount, label: t('header.statOccupied'), status: 'occupied' as const, show: true },
            { count: reservedCount, label: t('header.statReserved'), status: 'reserved' as const, show: true },
            { count: dirtyCount, label: t('header.statDirty'), status: 'dirty' as const, show: dirtyCount > 0 || statusFilter === 'dirty' },
            { count: maintenanceCount, label: t('header.statMaintenance'), status: 'maintenance' as const, show: maintenanceCount > 0 || statusFilter === 'maintenance' },
          ])
            .map((s) => ({ ...s, color: getStatusAccentColor(s.status) }))
            .filter((s) => s.show);

          if (isPhone) {
            return (
              <StatStrip
                sx={{ width: '100%' }}
                items={statItems.map((s) => ({
                  key: s.status,
                  label: s.label,
                  value: s.count,
                  color: s.color,
                  onClick: () => onStatusFilterChange(statusFilter === s.status ? 'all' : s.status),
                }))}
              />
            );
          }

          return (
            <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
              {statItems.map((s) => {
                const selected = statusFilter === s.status;
                return (
                  <Box
                    key={s.label}
                    component="button"
                    type="button"
                    aria-pressed={selected}
                    aria-label={t('header.statFilterAria', { status: s.label, count: s.count })}
                    onClick={() => onStatusFilterChange(selected ? 'all' : s.status)}
                    sx={{
                      px: 1.75,
                      py: 0.85,
                      minWidth: 64,
                      borderRadius: 1.5,
                      textAlign: 'center',
                      cursor: 'pointer',
                      font: 'inherit',
                      bgcolor: selected ? tint(s.color, 20) : tint(s.color, 12),
                      border: '1px solid',
                      borderColor: selected ? s.color : tint(s.color, 40),
                      boxShadow: selected ? `0 0 0 1px ${s.color}` : 'none',
                      color: s.color,
                      transition: 'transform 120ms ease, background-color 120ms ease, box-shadow 120ms ease',
                      '&:hover': {
                        bgcolor: tint(s.color, 20),
                        transform: 'translateY(-1px)',
                      },
                    }}
                  >
                    <Typography sx={{ fontWeight: 800, fontSize: '1.1rem', lineHeight: 1 }}>
                      {s.count}
                    </Typography>
                    <Typography variant="caption" sx={{ fontWeight: 600, fontSize: '0.65rem', letterSpacing: 0.3 }}>
                      {s.label}
                    </Typography>
                  </Box>
                );
              })}
            </Box>
          );
        })()}
      </Box>

      {/* Filters: phone → search + badged sheet via SearchAndFilters;
          desktop → the same controls in the original inline row. */}
      {isPhone ? (
        <SearchAndFilters
          search={searchField}
          activeFilterCount={activeFilterCount}
          onReset={handleResetFilters}
          sheetTitle={t('header.filtersTitle')}
        >
          <Box>
            {sheetSectionLabel(t('header.sectionStatus'))}
            {statusFilterGroup}
          </Box>
          <Box>
            {sheetSectionLabel(t('header.sectionAttributes'))}
            <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
              {attributeChips}
            </Box>
          </Box>
          {floors.length > 1 && (
            <Box>
              {sheetSectionLabel(t('header.sectionFloor'))}
              <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
                {floorChips}
              </Box>
            </Box>
          )}
          {wingChips && (
            <Box>
              {sheetSectionLabel(t('header.sectionWing'))}
              <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
                {wingChips}
              </Box>
            </Box>
          )}
          <Box>
            {sheetSectionLabel(t('header.sectionSort'))}
            {sortControl}
          </Box>
          {viewAndBulkControls && (
            <Box>
              {viewAndBulkControls}
            </Box>
          )}
        </SearchAndFilters>
      ) : (
        /* Status Filters */
        <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap', alignItems: 'center', px: 2.5, py: 1.25 }}>
          <Typography variant="caption" sx={{ fontWeight: 600, color: 'text.secondary', mr: 0.5 }}>
            {t('header.filter')}
          </Typography>
          {statusFilterGroup}

          {/* Divider between status filters and quick attribute filters */}
          <Box sx={{ width: '1px', height: 26, bgcolor: 'divider', mx: 0.5 }} />

          {/* Quick attribute filters (independent toggles) */}
          {attributeChips}

          {/* Floor filter — only useful when the property spans floors */}
          {floors.length > 1 && (
            <>
              <Box sx={{ width: '1px', height: 26, bgcolor: 'divider', mx: 0.5 }} />
              {floorChips}
            </>
          )}

          {wingChips && (
            <>
              <Box sx={{ width: '1px', height: 26, bgcolor: 'divider', mx: 0.5 }} />
              {wingChips}
            </>
          )}

          {/* Room-number search + multi-sort + view/bulk + reset */}
          <Box sx={{ ml: 'auto', display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
            {searchField}
            {sortControl}
            {viewAndBulkControls}
            {(activeFilterCount > 0 || Boolean(roomSearch.trim())) && (
              <Button
                size="small"
                onClick={handleResetFilters}
                sx={{ minHeight: 28, px: 1.25, borderRadius: 999, fontSize: '0.75rem', fontWeight: 700, textTransform: 'none' }}
              >
                {t('header.resetFilters')}
              </Button>
            )}
          </Box>
        </Box>
      )}
    </Paper>
  );
};

export default RoomManagementHeader;
