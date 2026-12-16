import React, { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  CircularProgress,
  Drawer,
  FormControlLabel,
  IconButton,
  InputAdornment,
  MenuItem,
  Switch,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Add as AddIcon,
  AddPhotoAlternate as AddPhotoIcon,
  ArrowBack as MoveLeftIcon,
  ArrowForward as MoveRightIcon,
  Check as CheckIcon,
  Close as CloseIcon,
  Delete as DeleteIcon,
  KingBed as BedIcon,
  RemoveCircleOutlined as MinusIcon,
  AddCircleOutlined as PlusIcon,
  Save as SaveIcon,
} from '@mui/icons-material';
import type { RoomTypeExtended } from '../../../../api/rooms.service';
import { apiUrl } from '../../../../desktop/runtimeApi';
import { useTranslation } from '../../../../i18n/useTranslation';
import { useCurrency } from '../../../../hooks/useCurrency';
import { toMoneyNumber } from '../../../../utils/money';
import { RECOMMENDED_ROOM_PHOTOS } from '../../../guest-portal/booking/roomMediaSources';
import { BED_TYPES, C, type RoomTypeFormData } from './types';

interface RoomTypeDrawerProps {
  open: boolean;
  editingType: RoomTypeExtended | null;
  typeForm: RoomTypeFormData;
  formLoading: boolean;
  photoBusy: boolean;
  onChange: (patch: Partial<RoomTypeFormData>) => void;
  onClose: () => void;
  onSave: () => void;
  onDelete: (rt: RoomTypeExtended) => void;
  onUploadPhoto: (event: React.ChangeEvent<HTMLInputElement>) => void;
  onRemovePhoto: (url: string) => void;
  onSavePhotosAndCaptions: (images: string[], imageCaptions: Record<string, string>) => Promise<void>;
}

const SectionHeader: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, m: '18px 0 10px' }}>
    <Typography sx={{ fontSize: 11, fontWeight: 700, color: C.ink3, letterSpacing: '0.8px', textTransform: 'uppercase' }}>
      {children}
    </Typography>
    <Box sx={{ flex: 1, height: '1px', bgcolor: C.border }} />
  </Box>
);

export const RoomTypeDrawer: React.FC<RoomTypeDrawerProps> = ({
  open,
  editingType,
  typeForm,
  formLoading,
  photoBusy,
  onChange,
  onClose,
  onSave,
  onDelete,
  onUploadPhoto,
  onRemovePhoto,
  onSavePhotosAndCaptions,
}) => {
  const { t } = useTranslation('rooms');
  const { format: formatCurrency, symbol: currencySymbol } = useCurrency();
  const editingKey = editingType?.id ?? -1;
  const [featureInputState, setFeatureInputState] = useState<{ key: number; value: string }>({
    key: -1,
    value: '',
  });
  const featureInput = featureInputState.key === editingKey ? featureInputState.value : '';
  const setFeatureInput = (value: string) => setFeatureInputState({ key: editingKey, value });

  const [photoDraft, setPhotoDraft] = useState<{
    key: number;
    images: string[];
    captions: Record<string, string>;
    dirty: boolean;
  } | null>(null);

  const baseImages = useMemo(() => editingType?.images ?? [], [editingType]);
  const baseCaptions = useMemo(() => {
    const nextCaptions: Record<string, string> = {};
    Object.entries(editingType?.image_captions ?? {}).forEach(([k, v]) => {
      if (typeof v === 'string') nextCaptions[k] = v;
    });
    return nextCaptions;
  }, [editingType]);

  const activePhotoDraft = photoDraft && photoDraft.key === editingKey ? photoDraft : null;
  const orderedImages = activePhotoDraft ? activePhotoDraft.images : baseImages;
  const captionsDraft = activePhotoDraft ? activePhotoDraft.captions : baseCaptions;
  const photosDirty = activePhotoDraft?.dirty ?? false;

  const occupancySuggested = useMemo(() => {
    const cap =
      typeForm.bed_type === 'King' ||
      typeForm.bed_type === 'Super King' ||
      typeForm.bed_type === 'Queen' ||
      typeForm.bed_type === 'Double'
        ? 2
        : 1;
    return cap * (Number(typeForm.bed_count) || 0);
  }, [typeForm.bed_type, typeForm.bed_count]);

  const canSaveType =
    typeForm.name.trim() !== '' &&
    typeForm.code.trim() !== '' &&
    typeForm.base_price !== '';

  const handleAddFeature = () => {
    const val = featureInput.trim();
    if (!val) return;
    if (!typeForm.features.includes(val)) {
      onChange({ features: [...typeForm.features, val] });
    }
    setFeatureInput('');
  };

  const handleMovePhoto = (index: number, delta: -1 | 1) => {
    const targetIndex = index + delta;
    if (targetIndex < 0 || targetIndex >= orderedImages.length) return;
    const next = [...orderedImages];
    const [item] = next.splice(index, 1);
    next.splice(targetIndex, 0, item);
    setPhotoDraft({ key: editingKey, images: next, captions: captionsDraft, dirty: true });
  };

  const handleCaptionChange = (url: string, caption: string) => {
    setPhotoDraft({
      key: editingKey,
      images: orderedImages,
      captions: { ...captionsDraft, [url]: caption },
      dirty: true,
    });
  };

  const handleSavePhotoMeta = async () => {
    const cleanedCaptions: Record<string, string> = {};
    orderedImages.forEach((url) => {
      const cap = (captionsDraft[url] ?? '').trim();
      if (cap) cleanedCaptions[url] = cap;
    });
    await onSavePhotosAndCaptions(orderedImages, cleanedCaptions);
    setPhotoDraft(null);
  };

  return (
    <Drawer
      anchor="right"
      open={open}
      onClose={onClose}
      slotProps={{
        paper: { sx: { width: 'min(600px, 100vw)' } },
      }}
    >
      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.5, p: '16px 22px', borderBottom: `1px solid ${C.border}` }}>
        <Box sx={{ width: 36, height: 36, borderRadius: '9px', bgcolor: C.emeraldSoft, color: C.emerald, display: 'grid', placeItems: 'center' }}>
          <BedIcon sx={{ fontSize: 18 }} />
        </Box>
        <Box>
          <Typography sx={{ fontSize: 16, fontWeight: 700 }}>
            {editingType ? t('config.drawerEditTitle') : t('config.newRoomType')}
          </Typography>
          <Typography sx={{ fontSize: 11.5, color: C.ink3 }}>
            {editingType ? t('config.drawerEditing', { name: typeForm.name }) : t('config.drawerNewSubtitle')}
          </Typography>
        </Box>
        <IconButton sx={{ ml: 'auto', minWidth: { xs: 44 }, minHeight: { xs: 44 } }} onClick={onClose} aria-label={t('common:actions.close')}>
          <CloseIcon sx={{ fontSize: 18 }} />
        </IconButton>
      </Box>

      <Box sx={{ p: '18px 22px', overflowY: 'auto', flex: 1 }}>
        {/* Preview */}
        <Box sx={{ bgcolor: C.surface2, border: `1px solid ${C.border}`, borderRadius: '10px', p: '12px 14px', mb: 2 }}>
          <Typography sx={{ fontSize: 10.5, color: C.ink3, fontWeight: 700, letterSpacing: '0.5px', textTransform: 'uppercase', mb: 1 }}>
            {t('config.preview')}
          </Typography>
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.25 }}>
            <Box sx={{ width: 38, height: 38, borderRadius: '9px', bgcolor: C.emeraldSoft, color: C.emeraldDeep, display: 'grid', placeItems: 'center', border: `1px solid color-mix(in srgb, ${C.emerald} 18%, transparent)` }}>
              <BedIcon sx={{ fontSize: 18 }} />
            </Box>
            <Box sx={{ minWidth: 0, flex: 1 }}>
              <Typography sx={{ fontSize: 14, fontWeight: 700 }}>
                {typeForm.name || t('config.previewNamePlaceholder')}
                {typeForm.code && (
                  <Box component="span" sx={{ fontFamily: 'JetBrains Mono, monospace', fontSize: 10, fontWeight: 700, bgcolor: C.surface3, color: C.ink2, px: 0.75, py: 0.125, borderRadius: '5px', ml: 0.75 }}>
                    {typeForm.code.toUpperCase()}
                  </Box>
                )}
              </Typography>
              <Typography sx={{ fontSize: 11.5, color: C.ink3, mt: 0.25 }}>
                {t('config.previewSummary', { beds: typeForm.bed_count, bedType: typeForm.bed_type, occupancy: typeForm.max_occupancy })}
                {typeForm.allows_extra_bed ? t('config.previewExtraBed') : ''}
              </Typography>
            </Box>
            <Typography sx={{ fontSize: 16, fontWeight: 700 }}>
              {formatCurrency(toMoneyNumber(typeForm.base_price))}
            </Typography>
          </Box>
        </Box>

        <SectionHeader>{t('config.secBasics')}</SectionHeader>
        <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' }, gap: 1.25 }}>
          <TextField
            size="small"
            label={t('common:field.name')}
            required
            value={typeForm.name}
            onChange={(e) => onChange({ name: e.target.value })}
            placeholder={t('config.namePlaceholder')}
          />
          <TextField
            size="small"
            label={t('config.shortCode')}
            required
            value={typeForm.code}
            onChange={(e) => onChange({ code: e.target.value.toUpperCase() })}
            placeholder="DLX"
            helperText={t('config.shortCodeHelper')}
            slotProps={{
              htmlInput: { maxLength: 10, style: { textTransform: 'uppercase' } },
            }}
          />
        </Box>
        <TextField
          size="small"
          fullWidth
          label={t('common:field.description')}
          multiline
          rows={2}
          value={typeForm.description}
          onChange={(e) => onChange({ description: e.target.value })}
          placeholder={t('config.descPlaceholder')}
          sx={{ mt: 1.5 }}
        />

        <SectionHeader>{t('config.secBedSetup')}</SectionHeader>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.25 }}>
          <Box sx={{ display: 'flex', alignItems: 'center', flexShrink: 0, border: `1px solid ${C.borderHi}`, borderRadius: '8px', overflow: 'hidden' }}>
            <IconButton size="small" sx={{ minWidth: { xs: 44 }, minHeight: { xs: 44 } }} onClick={() => onChange({ bed_count: Math.max(1, typeForm.bed_count - 1) })} aria-label={t('config.decreaseBeds')}>
              <MinusIcon sx={{ fontSize: 18 }} />
            </IconButton>
            <Box sx={{ minWidth: 36, textAlign: 'center', fontWeight: 700, fontSize: 13 }}>{typeForm.bed_count}</Box>
            <IconButton size="small" sx={{ minWidth: { xs: 44 }, minHeight: { xs: 44 } }} onClick={() => onChange({ bed_count: typeForm.bed_count + 1 })} aria-label={t('config.increaseBeds')}>
              <PlusIcon sx={{ fontSize: 18 }} />
            </IconButton>
          </Box>
          <TextField
            size="small"
            select
            fullWidth
            label={t('fields.bedType')}
            value={typeForm.bed_type}
            onChange={(e) => onChange({ bed_type: e.target.value })}
          >
            {BED_TYPES.map((b) => (
              <MenuItem key={b} value={b}>
                {b}
              </MenuItem>
            ))}
          </TextField>
        </Box>

        <SectionHeader>{t('config.secCapacity')}</SectionHeader>
        <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' }, gap: 1.25, alignItems: 'start' }}>
          <Box>
            <TextField
              size="small"
              fullWidth
              label={t('fields.maxOccupancy')}
              type="number"
              value={typeForm.max_occupancy}
              onChange={(e) => onChange({ max_occupancy: Number(e.target.value) || 1 })}
              slotProps={{
                htmlInput: { min: 1, max: 10 },
              }}
            />
            <Typography sx={{ fontSize: 11, color: C.ink3, mt: 0.5 }}>
              {t('config.suggestedFromBeds')} <b>{occupancySuggested}</b>{' '}
              {Number(typeForm.max_occupancy) !== occupancySuggested && occupancySuggested > 0 && (
                <Button size="small" sx={{ minWidth: 0, py: 0, fontSize: 11 }} onClick={() => onChange({ max_occupancy: occupancySuggested })}>
                  {t('config.use')}
                </Button>
              )}
            </Typography>
          </Box>
          <FormControlLabel
            control={
              <Switch
                checked={typeForm.allows_extra_bed}
                onChange={(e) =>
                  onChange({
                    allows_extra_bed: e.target.checked,
                    max_extra_beds: e.target.checked ? typeForm.max_extra_beds || 1 : 0,
                  })
                }
              />
            }
            label={t('config.extraBedAllowed')}
          />
        </Box>
        {typeForm.allows_extra_bed && (
          <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' }, gap: 1.25, mt: 1.5 }}>
            <TextField
              size="small"
              label={t('config.maxExtraBeds')}
              type="number"
              value={typeForm.max_extra_beds}
              onChange={(e) => onChange({ max_extra_beds: Number(e.target.value) || 0 })}
              slotProps={{
                htmlInput: { min: 1, max: 5 },
              }}
            />
            <TextField
              size="small"
              label={t('config.extraBedFee')}
              type="number"
              value={typeForm.extra_bed_charge}
              onChange={(e) => onChange({ extra_bed_charge: e.target.value ? toMoneyNumber(e.target.value) : '' })}
              slotProps={{
                input: { startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment> },
              }}
            />
          </Box>
        )}

        <SectionHeader>{t('config.secSpecs')}</SectionHeader>
        <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr 1fr' }, gap: 1.25 }}>
          <TextField
            size="small"
            label={t('config.sizeSqm')}
            type="number"
            value={typeForm.size_sqm}
            onChange={(e) => onChange({ size_sqm: e.target.value ? Number(e.target.value) : '' })}
          />
          <TextField
            size="small"
            label={t('config.sizeSqft')}
            type="number"
            value={typeForm.size_sqft}
            onChange={(e) => onChange({ size_sqft: e.target.value ? Number(e.target.value) : '' })}
          />
          <TextField
            size="small"
            label={t('config.floorRange')}
            value={typeForm.floor_range}
            onChange={(e) => onChange({ floor_range: e.target.value })}
            placeholder={t('config.floorRangePlaceholder')}
          />
        </Box>
        <Box sx={{ mt: 1.5 }}>
          <Box sx={{ display: 'flex', gap: 1 }}>
            <TextField
              size="small"
              fullWidth
              label={t('config.featuresLabel')}
              value={featureInput}
              onChange={(e) => setFeatureInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  handleAddFeature();
                }
              }}
              placeholder={t('config.featuresPlaceholder')}
            />
            <Button variant="outlined" size="small" startIcon={<AddIcon />} onClick={handleAddFeature}>
              {t('common:actions.add')}
            </Button>
          </Box>
          {typeForm.features.length > 0 && (
            <Box sx={{ display: 'flex', gap: 0.75, flexWrap: 'wrap', mt: 1 }}>
              {typeForm.features.map((feat) => (
                <Chip
                  key={feat}
                  size="small"
                  label={feat}
                  onDelete={() =>
                    onChange({ features: typeForm.features.filter((f) => f !== feat) })
                  }
                />
              ))}
            </Box>
          )}
        </Box>

        <SectionHeader>{t('config.secPricing')}</SectionHeader>
        <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr 1fr' }, gap: 1.25 }}>
          <TextField
            size="small"
            label={t('config.rateBase')}
            required
            type="number"
            value={typeForm.base_price}
            onChange={(e) => onChange({ base_price: e.target.value ? toMoneyNumber(e.target.value) : '' })}
            slotProps={{
              input: { startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment> },
            }}
          />
          <TextField
            size="small"
            label={t('config.rateWeekday')}
            type="number"
            value={typeForm.weekday_rate}
            onChange={(e) => onChange({ weekday_rate: e.target.value ? toMoneyNumber(e.target.value) : '' })}
            placeholder={t('config.rateBase')}
            slotProps={{
              input: { startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment> },
            }}
          />
          <TextField
            size="small"
            label={t('config.rateWeekend')}
            type="number"
            value={typeForm.weekend_rate}
            onChange={(e) => onChange({ weekend_rate: e.target.value ? toMoneyNumber(e.target.value) : '' })}
            placeholder={t('config.rateBase')}
            slotProps={{
              input: { startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment> },
            }}
          />
        </Box>
        <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' }, gap: 1.25, mt: 1.5 }}>
          <TextField
            size="small"
            label={t('config.keycardDeposit')}
            type="number"
            value={typeForm.keycard_deposit_amount}
            onChange={(e) =>
              onChange({ keycard_deposit_amount: e.target.value !== '' ? toMoneyNumber(e.target.value) : '' })
            }
            slotProps={{
              input: { startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment> },
            }}
          />
          <TextField
            size="small"
            label={t('config.serviceChargePct')}
            type="number"
            value={typeForm.service_charge_percentage}
            onChange={(e) =>
              onChange({ service_charge_percentage: e.target.value !== '' ? Number(e.target.value) : '' })
            }
            slotProps={{
              input: { endAdornment: <InputAdornment position="end">%</InputAdornment> },
            }}
          />
        </Box>

        <SectionHeader>{t('common:field.status')}</SectionHeader>
        <FormControlLabel
          control={<Switch checked={typeForm.is_active} onChange={(e) => onChange({ is_active: e.target.checked })} />}
          label={typeForm.is_active ? t('config.bookableLabel') : t('config.hiddenLabel')}
        />
        <TextField
          size="small"
          fullWidth
          label={t('config.sortOrder')}
          type="number"
          value={typeForm.sort_order}
          onChange={(e) => onChange({ sort_order: Number(e.target.value) || 0 })}
          helperText={t('config.sortOrderHelper')}
          sx={{ mt: 1.5 }}
        />

        <SectionHeader>{t('config.secPhotos')}</SectionHeader>
        {editingType ? (
          <>
            {orderedImages.length > 0 && (
              <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', sm: 'repeat(2, 1fr)' }, gap: 1.5 }}>
                {orderedImages.map((url, index) => (
                  <Box
                    key={url}
                    sx={{
                      borderRadius: '8px',
                      overflow: 'hidden',
                      border: `1px solid ${C.border}`,
                      bgcolor: C.surface2,
                      p: 1,
                    }}
                  >
                    <Box sx={{ position: 'relative', aspectRatio: '4/3', bgcolor: C.surface3, borderRadius: '6px', overflow: 'hidden' }}>
                      <Box
                        component="img"
                        src={url.startsWith('/') ? apiUrl(url) : url}
                        alt={t('config.photoAlt', { name: typeForm.name || t('config.previewNamePlaceholder'), index: index + 1 })}
                        sx={{ width: '100%', height: '100%', objectFit: 'cover', display: 'block' }}
                      />
                      {index === 0 && (
                        <Box
                          component="span"
                          sx={{
                            position: 'absolute',
                            top: 6,
                            left: 6,
                            fontSize: 9.5,
                            fontWeight: 700,
                            letterSpacing: '0.4px',
                            bgcolor: 'var(--hotel-surface-overlay)',
                            color: 'var(--hotel-text)',
                            border: '1px solid var(--hotel-border)',
                            px: 0.75,
                            py: 0.25,
                            borderRadius: '5px',
                          }}
                        >
                          {t('config.coverBadge')}
                        </Box>
                      )}
                      <IconButton
                        size="small"
                        aria-label={t('config.removePhotoAria', { index: index + 1 })}
                        disabled={photoBusy}
                        onClick={() => onRemovePhoto(url)}
                        sx={{
                          position: 'absolute',
                          top: 4,
                          right: 4,
                          width: 24,
                          height: 24,
                          bgcolor: 'rgba(0,0,0,0.6)',
                          color: '#fff',
                          '&:hover': { bgcolor: 'rgba(0,0,0,0.85)' },
                        }}
                      >
                        <CloseIcon sx={{ fontSize: 13 }} />
                      </IconButton>
                    </Box>
                    <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5, mt: 0.75 }}>
                      <Tooltip title={t('config.movePhotoLeft')}>
                        <span>
                          <IconButton
                            size="small"
                            disabled={photoBusy || index === 0}
                            onClick={() => handleMovePhoto(index, -1)}
                            aria-label={t('config.movePhotoLeftAria', { index: index + 1 })}
                          >
                            <MoveLeftIcon sx={{ fontSize: 15 }} />
                          </IconButton>
                        </span>
                      </Tooltip>
                      <Tooltip title={t('config.movePhotoRight')}>
                        <span>
                          <IconButton
                            size="small"
                            disabled={photoBusy || index === orderedImages.length - 1}
                            onClick={() => handleMovePhoto(index, 1)}
                            aria-label={t('config.movePhotoRightAria', { index: index + 1 })}
                          >
                            <MoveRightIcon sx={{ fontSize: 15 }} />
                          </IconButton>
                        </span>
                      </Tooltip>
                      <TextField
                        size="small"
                        fullWidth
                        placeholder={t('config.photoCaptionPlaceholder')}
                        value={captionsDraft[url] ?? ''}
                        onChange={(e) => handleCaptionChange(url, e.target.value)}
                        slotProps={{
                          htmlInput: { 'aria-label': t('config.photoCaptionAria', { index: index + 1 }) },
                        }}
                      />
                    </Box>
                  </Box>
                ))}
              </Box>
            )}
            <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap', mt: 1.25 }}>
              <Button
                component="label"
                variant="outlined"
                size="small"
                disabled={photoBusy}
                startIcon={photoBusy ? <CircularProgress size={14} /> : <AddPhotoIcon />}
                sx={{ textTransform: 'none', borderColor: C.borderHi, color: C.ink2 }}
              >
                {photoBusy ? t('config.uploading') : t('config.uploadPhoto')}
                <input
                  type="file"
                  hidden
                  accept="image/jpeg,image/png,image/webp"
                  onChange={onUploadPhoto}
                />
              </Button>
              {photosDirty && (
                <Button
                  size="small"
                  variant="contained"
                  disabled={photoBusy}
                  startIcon={<SaveIcon />}
                  onClick={handleSavePhotoMeta}
                  sx={{ textTransform: 'none', bgcolor: C.emerald, '&:hover': { bgcolor: C.emeraldDeep } }}
                >
                  {t('config.savePhotoOrderCaptions')}
                </Button>
              )}
            </Box>
            <Typography sx={{ fontSize: 11, color: C.ink3, mt: 0.75 }}>
              {t('config.photoHint')}
            </Typography>
            {orderedImages.length < RECOMMENDED_ROOM_PHOTOS && (
              <Alert severity="warning" sx={{ fontSize: 12, mt: 1 }}>
                {t('config.photosLowHint', { target: RECOMMENDED_ROOM_PHOTOS })}
              </Alert>
            )}
          </>
        ) : (
          <Alert severity="info" sx={{ fontSize: 12 }}>
            {t('config.photoSaveFirst')}
          </Alert>
        )}
      </Box>

      <Box sx={{ px: { xs: 2, sm: '22px' }, pt: '14px', pb: { xs: 'calc(14px + var(--sab, 0px))', sm: '14px' }, borderTop: `1px solid ${C.border}`, bgcolor: C.surface2, display: 'flex', alignItems: 'center', gap: 1.25 }}>
        {editingType && (
          <Button
            color="error"
            startIcon={<DeleteIcon />}
            onClick={() => onDelete(editingType)}
            sx={{ textTransform: 'none' }}
          >
            {t('common:actions.delete')}
          </Button>
        )}
        <Box sx={{ flex: 1 }} />
        <Button onClick={onClose} sx={{ textTransform: 'none' }}>
          {t('common:actions.cancel')}
        </Button>
        <Button
          variant="contained"
          disabled={!canSaveType || formLoading}
          onClick={onSave}
          startIcon={formLoading ? <CircularProgress size={16} /> : <CheckIcon />}
          sx={{ bgcolor: C.emerald, textTransform: 'none', '&:hover': { bgcolor: C.emeraldDeep } }}
        >
          {editingType ? t('config.saveChanges') : t('config.createRoomType')}
        </Button>
      </Box>
    </Drawer>
  );
};

export default RoomTypeDrawer;
