import React, { useMemo, useState } from 'react';
import {
  Box,
  Button,
  Chip,
  FormControl,
  IconButton,
  MenuItem,
  Popover,
  Select,
  Stack,
  Typography,
} from '@mui/material';
import {
  Add as AddIcon,
  ArrowDownward as ArrowDownwardIcon,
  ArrowUpward as ArrowUpwardIcon,
  Close as CloseIcon,
  KeyboardArrowDown as MoveDownIcon,
  KeyboardArrowUp as MoveUpIcon,
  RestartAlt as ResetIcon,
  SwapVert as SwapVertIcon,
} from '@mui/icons-material';
import type { SortingState } from '@tanstack/react-table';
import { useIsPhone } from '../../hooks/useIsPhone';
import { useTranslation } from '../../i18n';
import {
  MAX_MULTI_SORT_LEVELS,
  areSortStatesEqual,
  getDefaultDescForKind,
  getSortDirectionLabel,
  normalizeSortingState,
  type SortFieldOption,
  type SortPreset,
} from '../../utils/sorting';
import { BottomSheet } from '../common/BottomSheet';

export interface SortControlProps {
  fields: SortFieldOption[];
  sorting: SortingState;
  onChange: (next: SortingState) => void;
  defaultSorting?: SortingState;
  presets?: SortPreset[];
  maxLevels?: number;
  showChips?: 'auto' | 'always' | 'never';
  size?: 'small' | 'medium';
  ariaLabel?: string;
}

const TOUCH_ICON_SX = {
  minWidth: 32,
  minHeight: 32,
  '@media (pointer: coarse)': { minWidth: 44, minHeight: 44 },
};

export const SortControl: React.FC<SortControlProps> = ({
  fields,
  sorting,
  onChange,
  defaultSorting = [],
  presets,
  maxLevels = MAX_MULTI_SORT_LEVELS,
  showChips = 'auto',
  size = 'small',
  ariaLabel,
}) => {
  const { t } = useTranslation('common');
  const isPhone = useIsPhone();
  const [anchorEl, setAnchorEl] = useState<HTMLElement | null>(null);
  const [sheetOpen, setSheetOpen] = useState(false);

  const fieldMap = useMemo(() => {
    const map = new Map<string, SortFieldOption>();
    for (const field of fields) {
      map.set(field.id, field);
    }
    return map;
  }, [fields]);

  const effectiveMax = Math.min(maxLevels, fields.length);
  const isDefault = useMemo(
    () => areSortStatesEqual(sorting, defaultSorting),
    [sorting, defaultSorting],
  );
  const isCustomized = !isDefault || sorting.length > 1;
  const isOpen = isPhone ? sheetOpen : Boolean(anchorEl);

  const handleOpen = (event: React.MouseEvent<HTMLButtonElement>) => {
    if (isPhone) {
      setSheetOpen(true);
    } else {
      setAnchorEl(event.currentTarget);
    }
  };

  const handleClose = () => {
    setSheetOpen(false);
    setAnchorEl(null);
  };

  const commit = (next: SortingState) => {
    onChange(normalizeSortingState(next, undefined, maxLevels));
  };

  const handleFieldChange = (index: number, nextId: string) => {
    const field = fieldMap.get(nextId);
    const nextDesc = field?.defaultDesc ?? getDefaultDescForKind(field?.kind);
    const next = sorting.map((item, i) =>
      i === index ? { id: nextId, desc: nextDesc } : item,
    );
    commit(next);
  };

  const handleToggleDirection = (index: number) => {
    const next = sorting.map((item, i) =>
      i === index ? { ...item, desc: !item.desc } : item,
    );
    commit(next);
  };

  const handleMove = (from: number, to: number) => {
    if (to < 0 || to >= sorting.length) return;
    const next = [...sorting];
    const [moved] = next.splice(from, 1);
    next.splice(to, 0, moved);
    commit(next);
  };

  const handleRemove = (index: number) => {
    const next = sorting.filter((_, i) => i !== index);
    commit(next);
  };

  const handleAddLevel = () => {
    if (sorting.length >= effectiveMax) return;
    const usedIds = new Set(sorting.map((s) => s.id));
    const nextField = fields.find((f) => !usedIds.has(f.id));
    if (!nextField) return;
    const desc = nextField.defaultDesc ?? getDefaultDescForKind(nextField.kind);
    commit([...sorting, { id: nextField.id, desc }]);
  };

  const handleReset = () => {
    onChange(defaultSorting);
  };

  const canAddMore = sorting.length < effectiveMax;
  const canReset = !isDefault || (defaultSorting.length === 0 && sorting.length > 0);
  const resetLabel = defaultSorting.length > 0 ? t('sort.reset') : t('sort.clear');

  const buttonLabel =
    sorting.length > 0
      ? t('sort.buttonCount', { count: sorting.length })
      : t('sort.button');

  const shouldRenderChips =
    sorting.length > 0 &&
    (showChips === 'always' ||
      (showChips === 'auto' && (sorting.length > 1 || !isDefault)));

  const builderBody = (
    <Stack spacing={1.75} sx={{ minWidth: isPhone ? undefined : 360, maxWidth: isPhone ? undefined : 440 }}>
      {!isPhone && (
        <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 1 }}>
          <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
            {t('sort.title')}
          </Typography>
          {canReset ? (
            <Button
              size="small"
              startIcon={<ResetIcon fontSize="small" />}
              onClick={handleReset}
              sx={{ minHeight: 28, textTransform: 'none' }}
            >
              {resetLabel}
            </Button>
          ) : null}
        </Box>
      )}

      {presets && presets.length > 0 ? (
        <Box>
          <Typography
            variant="caption"
            sx={{ display: 'block', fontWeight: 600, color: 'text.secondary', mb: 0.75 }}
          >
            {t('sort.presets')}
          </Typography>
          <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 0.75 }}>
            {presets.map((preset) => {
              const active = areSortStatesEqual(sorting, preset.sorting);
              return (
                <Chip
                  key={preset.id}
                  size="small"
                  label={preset.label}
                  clickable
                  onClick={() => onChange(preset.sorting)}
                  variant={active ? 'filled' : 'outlined'}
                  sx={{
                    fontWeight: active ? 650 : 500,
                    borderColor: active ? 'var(--hotel-primary-border)' : 'divider',
                    bgcolor: active
                      ? 'color-mix(in srgb, var(--hotel-primary) 16%, transparent)'
                      : 'transparent',
                    color: active ? 'var(--hotel-primary-text)' : 'text.primary',
                  }}
                />
              );
            })}
          </Box>
        </Box>
      ) : null}

      {sorting.length === 0 ? (
        <Typography variant="body2" sx={{ color: 'text.secondary', py: 0.5 }}>
          {t('sort.empty')}
        </Typography>
      ) : (
        <Stack spacing={1}>
          {sorting.map((clause, index) => {
            const fieldMeta = fieldMap.get(clause.id);
            const fieldLabel = fieldMeta?.label ?? clause.id;
            const dirLabel = getSortDirectionLabel(t, fieldMeta?.kind, Boolean(clause.desc));
            const usedElsewhere = new Set(
              sorting.filter((_, i) => i !== index).map((item) => item.id),
            );
            const availableFields = fields.filter(
              (f) => f.id === clause.id || !usedElsewhere.has(f.id),
            );

            return (
              <Box
                key={`${clause.id}-${index}`}
                sx={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 0.75,
                  flexWrap: { xs: 'wrap', sm: 'nowrap' },
                  p: 0.75,
                  borderRadius: 1.5,
                  border: '1px solid',
                  borderColor: 'divider',
                  bgcolor: 'var(--hotel-surface-sunken)',
                }}
              >
                <Box
                  aria-label={t('sort.priority', { rank: index + 1 })}
                  sx={{
                    width: 22,
                    height: 22,
                    borderRadius: '50%',
                    flexShrink: 0,
                    display: 'inline-flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    fontSize: '0.72rem',
                    fontWeight: 700,
                    bgcolor: 'color-mix(in srgb, var(--hotel-primary) 16%, transparent)',
                    color: 'var(--hotel-primary-text)',
                  }}
                >
                  {index + 1}
                </Box>

                <FormControl size="small" sx={{ minWidth: 130, flex: 1 }}>
                  <Select
                    value={clause.id}
                    onChange={(e) => handleFieldChange(index, String(e.target.value))}
                    inputProps={{ 'aria-label': index === 0 ? t('sort.sortBy') : t('sort.thenBy') }}
                    sx={{ bgcolor: 'background.paper' }}
                  >
                    {availableFields.map((opt) => (
                      <MenuItem key={opt.id} value={opt.id}>
                        {opt.label}
                      </MenuItem>
                    ))}
                  </Select>
                </FormControl>

                <Button
                  size="small"
                  variant="outlined"
                  onClick={() => handleToggleDirection(index)}
                  startIcon={
                    clause.desc ? (
                      <ArrowDownwardIcon sx={{ fontSize: 15 }} />
                    ) : (
                      <ArrowUpwardIcon sx={{ fontSize: 15 }} />
                    )
                  }
                  aria-label={`${fieldLabel}: ${dirLabel}. ${t('sort.flipDirection')}`}
                  sx={{
                    minHeight: { xs: 40, sm: 34 },
                    whiteSpace: 'nowrap',
                    textTransform: 'none',
                    borderColor: 'divider',
                    color: 'text.primary',
                    bgcolor: 'background.paper',
                  }}
                >
                  {dirLabel}
                </Button>

                <Box sx={{ display: 'inline-flex', alignItems: 'center', flexShrink: 0 }}>
                  {sorting.length > 1 ? (
                    <>
                      <IconButton
                        size="small"
                        disabled={index === 0}
                        onClick={() => handleMove(index, index - 1)}
                        aria-label={t('sort.moveUp')}
                        sx={TOUCH_ICON_SX}
                      >
                        <MoveUpIcon fontSize="small" />
                      </IconButton>
                      <IconButton
                        size="small"
                        disabled={index === sorting.length - 1}
                        onClick={() => handleMove(index, index + 1)}
                        aria-label={t('sort.moveDown')}
                        sx={TOUCH_ICON_SX}
                      >
                        <MoveDownIcon fontSize="small" />
                      </IconButton>
                    </>
                  ) : null}
                  <IconButton
                    size="small"
                    onClick={() => handleRemove(index)}
                    aria-label={t('sort.remove')}
                    sx={TOUCH_ICON_SX}
                  >
                    <CloseIcon fontSize="small" />
                  </IconButton>
                </Box>
              </Box>
            );
          })}
        </Stack>
      )}

      <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 1 }}>
        <Button
          size="small"
          variant="outlined"
          startIcon={<AddIcon fontSize="small" />}
          onClick={handleAddLevel}
          disabled={!canAddMore}
          sx={{ textTransform: 'none', minHeight: { xs: 40, sm: 32 } }}
        >
          {t('sort.addLevel')}
        </Button>
        {isPhone && canReset ? (
          <Button
            size="small"
            startIcon={<ResetIcon fontSize="small" />}
            onClick={handleReset}
            sx={{ textTransform: 'none', minHeight: 40 }}
          >
            {resetLabel}
          </Button>
        ) : null}
      </Box>
    </Stack>
  );

  return (
    <Box sx={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 0.75 }}>
      <Button
        size={size}
        variant="outlined"
        startIcon={<SwapVertIcon fontSize="small" />}
        onClick={handleOpen}
        aria-haspopup="dialog"
        aria-expanded={isOpen}
        aria-label={ariaLabel ?? buttonLabel}
        sx={{
          textTransform: 'none',
          fontWeight: isCustomized ? 650 : 500,
          borderColor: isCustomized ? 'var(--hotel-primary-border)' : 'divider',
          bgcolor: isCustomized
            ? 'color-mix(in srgb, var(--hotel-primary) 12%, transparent)'
            : 'background.paper',
          color: isCustomized ? 'var(--hotel-primary-text)' : 'text.primary',
          minHeight: { xs: 38, sm: 32 },
          whiteSpace: 'nowrap',
        }}
      >
        {buttonLabel}
      </Button>

      {shouldRenderChips ? (
        <Box sx={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 0.5 }}>
          {sorting.map((clause, index) => {
            const fieldMeta = fieldMap.get(clause.id);
            const fieldLabel = fieldMeta?.label ?? clause.id;
            const dirLabel = getSortDirectionLabel(t, fieldMeta?.kind, Boolean(clause.desc));

            return (
              <Chip
                key={`chip-${clause.id}`}
                size="small"
                variant={isCustomized ? 'filled' : 'outlined'}
                onClick={() => handleToggleDirection(index)}
                onDelete={() => handleRemove(index)}
                deleteIcon={
                  <CloseIcon
                    fontSize="small"
                    aria-label={`${t('sort.remove')} ${fieldLabel}`}
                  />
                }
                aria-label={`${fieldLabel}: ${dirLabel}. ${t('sort.flipDirection')}`}
                label={
                  <Box component="span" sx={{ display: 'inline-flex', alignItems: 'center', gap: 0.4 }}>
                    {sorting.length > 1 ? (
                      <Box
                        component="span"
                        aria-hidden="true"
                        sx={{
                          width: 15,
                          height: 15,
                          borderRadius: '50%',
                          display: 'inline-flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                          fontSize: '0.66rem',
                          fontWeight: 700,
                          bgcolor: 'color-mix(in srgb, var(--hotel-primary) 22%, transparent)',
                          color: 'var(--hotel-primary-text)',
                        }}
                      >
                        {index + 1}
                      </Box>
                    ) : null}
                    <Box component="span">{fieldLabel}</Box>
                    {clause.desc ? (
                      <ArrowDownwardIcon sx={{ fontSize: 13 }} aria-hidden="true" />
                    ) : (
                      <ArrowUpwardIcon sx={{ fontSize: 13 }} aria-hidden="true" />
                    )}
                  </Box>
                }
                sx={{
                  borderColor: isCustomized ? 'var(--hotel-primary-border)' : 'divider',
                  bgcolor: isCustomized
                    ? 'color-mix(in srgb, var(--hotel-primary) 12%, transparent)'
                    : 'transparent',
                  color: isCustomized ? 'var(--hotel-primary-text)' : 'text.primary',
                  fontWeight: 600,
                }}
              />
            );
          })}

          {canReset ? (
            <Button
              size="small"
              onClick={handleReset}
              sx={{ minHeight: 28, px: 1, textTransform: 'none', color: 'text.secondary' }}
            >
              {resetLabel}
            </Button>
          ) : null}
        </Box>
      ) : null}

      {isPhone ? (
        <BottomSheet
          open={sheetOpen}
          onClose={handleClose}
          title={t('sort.title')}
          headerAction={
            canReset ? (
              <Button size="small" onClick={handleReset} sx={{ textTransform: 'none' }}>
                {resetLabel}
              </Button>
            ) : null
          }
        >
          {builderBody}
        </BottomSheet>
      ) : (
        <Popover
          open={Boolean(anchorEl)}
          anchorEl={anchorEl}
          onClose={handleClose}
          anchorOrigin={{ vertical: 'bottom', horizontal: 'left' }}
          transformOrigin={{ vertical: 'top', horizontal: 'left' }}
          slotProps={{
            paper: {
              sx: {
                mt: 0.75,
                p: 2,
                borderRadius: 2,
                border: '1px solid',
                borderColor: 'divider',
                bgcolor: 'var(--hotel-surface-overlay)',
                backgroundImage: 'none',
              },
            },
          }}
        >
          {builderBody}
        </Popover>
      )}
    </Box>
  );
};
