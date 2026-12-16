import React, { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Checkbox,
  Chip,
  CircularProgress,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Divider,
  FormControl,
  FormControlLabel,
  IconButton,
  InputAdornment,
  InputLabel,
  MenuItem,
  Paper,
  Select,
  Stack,
  Switch,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Add as AddIcon,
  Delete as DeleteIcon,
  Edit as EditIcon,
  Save as SaveIcon,
  Spa as AmenityIcon,
} from '@mui/icons-material';
import type {
  Amenity,
  RoomAmenityItemInput,
  RoomExtended,
  RoomTypeAmenityItemInput,
  RoomTypeExtended,
} from '../../../../api/rooms.service';
import {
  useAmenities,
  useCreateAmenity,
  useDeleteAmenity,
  useReplaceRoomAmenities,
  useReplaceRoomTypeAmenities,
  useRoomAmenities,
  useRoomTypeAmenities,
  useUpdateAmenity,
} from '../../hooks/useRoomQueries';
import { useTranslation } from '../../../../i18n/useTranslation';
import { useCurrency } from '../../../../hooks/useCurrency';
import { emitApiNotification } from '../../../../utils/apiNotifications';
import { errorMessage } from '../../../../utils/errorMessage';
import { toMoneyNumber } from '../../../../utils/money';
import { LogoLoader } from '../../../../components';
import { C } from './types';

interface AmenitiesTabProps {
  roomTypes: RoomTypeExtended[];
  rooms: RoomExtended[];
  canManage: boolean;
}

const AMENITY_CATEGORIES = [
  'general',
  'bathroom',
  'entertainment',
  'dining',
  'workspace',
  'wellness',
  'accessibility',
];

export const AmenitiesTab: React.FC<AmenitiesTabProps> = ({ roomTypes, rooms, canManage }) => {
  const { t } = useTranslation('rooms');
  const { format: formatCurrency, symbol: currencySymbol } = useCurrency();

  const [categoryFilter, setCategoryFilter] = useState<string>('all');
  const [includeInactive, setIncludeInactive] = useState(true);

  const amenitiesQuery = useAmenities(
    includeInactive,
    categoryFilter !== 'all' ? categoryFilter : undefined,
  );
  const createAmenityMutation = useCreateAmenity();
  const updateAmenityMutation = useUpdateAmenity();
  const deleteAmenityMutation = useDeleteAmenity();

  // Amenity CRUD dialog
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editingAmenity, setEditingAmenity] = useState<Amenity | null>(null);
  const [amenityForm, setAmenityForm] = useState({
    name: '',
    category: 'general',
    icon: '',
    description: '',
    is_paid: false,
    price: '',
    is_active: true,
  });

  // Room Type mapping state
  const [selectedRoomTypeIdState, setSelectedRoomTypeIdState] = useState<number | ''>('');
  const selectedRoomTypeId =
    selectedRoomTypeIdState !== '' ? selectedRoomTypeIdState : (roomTypes[0]?.id ?? '');
  const setSelectedRoomTypeId = (id: number | '') => {
    setSelectedRoomTypeIdState(id);
    setTypeMappingDraftState(null);
  };
  const roomTypeAmenitiesQuery = useRoomTypeAmenities(
    typeof selectedRoomTypeId === 'number' ? selectedRoomTypeId : null,
  );
  const replaceRoomTypeAmenitiesMutation = useReplaceRoomTypeAmenities();
  const [typeMappingDraftState, setTypeMappingDraftState] = useState<{
    roomTypeId: number | '';
    map: Map<number, boolean>;
  } | null>(null);

  // Room-level override state
  const [selectedRoomIdState, setSelectedRoomIdState] = useState<string>('');
  const selectedRoomId = selectedRoomIdState || (rooms[0] ? String(rooms[0].id) : '');
  const setSelectedRoomId = (id: string) => {
    setSelectedRoomIdState(id);
    setRoomOverrideDraftState(null);
  };
  const roomAmenitiesQuery = useRoomAmenities(selectedRoomId || null);
  const replaceRoomAmenitiesMutation = useReplaceRoomAmenities();
  const [roomOverrideDraftState, setRoomOverrideDraftState] = useState<{
    roomId: string;
    map: Map<number, { is_complimentary: boolean; notes: string }>;
  } | null>(null);

  const baseTypeMappingMap = useMemo(() => {
    const next = new Map<number, boolean>();
    (roomTypeAmenitiesQuery.data ?? []).forEach((item) =>
      next.set(item.amenity_id, item.is_complimentary),
    );
    return next;
  }, [roomTypeAmenitiesQuery.data]);

  const typeMappingDraft = useMemo(
    () =>
      typeMappingDraftState && typeMappingDraftState.roomTypeId === selectedRoomTypeId
        ? typeMappingDraftState.map
        : baseTypeMappingMap,
    [baseTypeMappingMap, selectedRoomTypeId, typeMappingDraftState],
  );

  const setTypeMappingDraft = (updater: (prev: Map<number, boolean>) => Map<number, boolean>) => {
    setTypeMappingDraftState((prev) => {
      const base =
        prev && prev.roomTypeId === selectedRoomTypeId ? prev.map : baseTypeMappingMap;
      return { roomTypeId: selectedRoomTypeId, map: updater(base) };
    });
  };

  const baseRoomOverrideMap = useMemo(() => {
    const next = new Map<number, { is_complimentary: boolean; notes: string }>();
    (roomAmenitiesQuery.data?.room_overrides ?? []).forEach((item) =>
      next.set(item.amenity_id, {
        is_complimentary: item.is_complimentary,
        notes: item.notes ?? '',
      }),
    );
    return next;
  }, [roomAmenitiesQuery.data]);

  const roomOverrideDraft = useMemo(
    () =>
      roomOverrideDraftState && roomOverrideDraftState.roomId === selectedRoomId
        ? roomOverrideDraftState.map
        : baseRoomOverrideMap,
    [baseRoomOverrideMap, roomOverrideDraftState, selectedRoomId],
  );

  const setRoomOverrideDraft = (
    updater: (
      prev: Map<number, { is_complimentary: boolean; notes: string }>,
    ) => Map<number, { is_complimentary: boolean; notes: string }>,
  ) => {
    setRoomOverrideDraftState((prev) => {
      const base = prev && prev.roomId === selectedRoomId ? prev.map : baseRoomOverrideMap;
      return { roomId: selectedRoomId, map: updater(base) };
    });
  };

  const allAmenities = useMemo(() => amenitiesQuery.data ?? [], [amenitiesQuery.data]);

  const openCreateAmenity = () => {
    setEditingAmenity(null);
    setAmenityForm({
      name: '',
      category: 'general',
      icon: '',
      description: '',
      is_paid: false,
      price: '',
      is_active: true,
    });
    setDialogOpen(true);
  };

  const openEditAmenity = (a: Amenity) => {
    setEditingAmenity(a);
    setAmenityForm({
      name: a.name,
      category: a.category,
      icon: a.icon ?? '',
      description: a.description ?? '',
      is_paid: a.is_paid,
      price: a.price != null ? String(toMoneyNumber(a.price)) : '',
      is_active: a.is_active,
    });
    setDialogOpen(true);
  };

  const handleSaveAmenity = async () => {
    if (!amenityForm.name.trim()) return;
    try {
      const payload = {
        name: amenityForm.name.trim(),
        category: amenityForm.category.trim() || 'general',
        icon: amenityForm.icon.trim() || undefined,
        description: amenityForm.description.trim() || undefined,
        is_paid: amenityForm.is_paid,
        price: amenityForm.is_paid && amenityForm.price !== '' ? Number(amenityForm.price) : undefined,
        is_active: amenityForm.is_active,
      };
      if (editingAmenity) {
        await updateAmenityMutation.mutateAsync({ id: editingAmenity.id, input: payload });
        emitApiNotification({ message: t('amenities.updated'), severity: 'success' });
      } else {
        await createAmenityMutation.mutateAsync(payload);
        emitApiNotification({ message: t('amenities.created'), severity: 'success' });
      }
      setDialogOpen(false);
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('amenities.saveFailed')), severity: 'error' });
    }
  };

  const handleDeleteAmenity = async (a: Amenity) => {
    try {
      await deleteAmenityMutation.mutateAsync(a.id);
      emitApiNotification({ message: t('amenities.deleted'), severity: 'success' });
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('amenities.deleteFailed')), severity: 'error' });
    }
  };

  const handleSaveTypeAmenities = async () => {
    if (typeof selectedRoomTypeId !== 'number') return;
    const payload: RoomTypeAmenityItemInput[] = Array.from(typeMappingDraft.entries()).map(
      ([amenity_id, is_complimentary]) => ({ amenity_id, is_complimentary }),
    );
    try {
      await replaceRoomTypeAmenitiesMutation.mutateAsync({
        roomTypeId: selectedRoomTypeId,
        amenities: payload,
      });
      setTypeMappingDraftState(null);
      emitApiNotification({ message: t('amenities.typeMappingSaved'), severity: 'success' });
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('amenities.mappingSaveFailed')), severity: 'error' });
    }
  };

  const handleSaveRoomAmenities = async () => {
    if (!selectedRoomId) return;
    const payload: RoomAmenityItemInput[] = Array.from(roomOverrideDraft.entries()).map(
      ([amenity_id, val]) => ({
        amenity_id,
        is_complimentary: val.is_complimentary,
        notes: val.notes.trim() || undefined,
      }),
    );
    try {
      await replaceRoomAmenitiesMutation.mutateAsync({
        roomId: selectedRoomId,
        amenities: payload,
      });
      setRoomOverrideDraftState(null);
      emitApiNotification({ message: t('amenities.roomOverridesSaved'), severity: 'success' });
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('amenities.mappingSaveFailed')), severity: 'error' });
    }
  };

  return (
    <Stack spacing={3}>
      {/* Catalog */}
      <Paper variant="outlined" sx={{ p: 2.5, borderRadius: '14px', bgcolor: C.surface, borderColor: C.border }}>
        <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 1.5, mb: 2 }}>
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
            <AmenityIcon color="primary" />
            <Box>
              <Typography variant="h6" sx={{ fontWeight: 700, fontSize: 16 }}>
                {t('amenities.catalogTitle')}
              </Typography>
              <Typography variant="caption" color="text.secondary">
                {t('amenities.catalogSubtitle')}
              </Typography>
            </Box>
          </Box>
          <Box sx={{ display: 'flex', gap: 1.25, alignItems: 'center', flexWrap: 'wrap' }}>
            <FormControl size="small" sx={{ minWidth: 150 }}>
              <InputLabel id="amenity-cat-filter-label">{t('amenities.category')}</InputLabel>
              <Select
                labelId="amenity-cat-filter-label"
                value={categoryFilter}
                label={t('amenities.category')}
                onChange={(e) => setCategoryFilter(String(e.target.value))}
              >
                <MenuItem value="all">{t('amenities.allCategories')}</MenuItem>
                {AMENITY_CATEGORIES.map((cat) => (
                  <MenuItem key={cat} value={cat}>
                    {cat}
                  </MenuItem>
                ))}
              </Select>
            </FormControl>
            <FormControlLabel
              control={
                <Switch
                  size="small"
                  checked={includeInactive}
                  onChange={(e) => setIncludeInactive(e.target.checked)}
                />
              }
              label={t('amenities.includeInactive')}
            />
            {canManage && (
              <Button variant="contained" size="small" startIcon={<AddIcon />} onClick={openCreateAmenity}>
                {t('amenities.newAmenity')}
              </Button>
            )}
          </Box>
        </Box>

        {amenitiesQuery.isLoading ? (
          <LogoLoader variant="inline" />
        ) : amenitiesQuery.isError ? (
          <Alert severity="error">{errorMessage(amenitiesQuery.error, t('amenities.loadFailed'))}</Alert>
        ) : allAmenities.length === 0 ? (
          <Alert severity="info">{t('amenities.empty')}</Alert>
        ) : (
          <Box
            sx={{
              display: 'grid',
              gridTemplateColumns: { xs: '1fr', sm: 'repeat(2, 1fr)', md: 'repeat(3, 1fr)' },
              gap: 1.25,
            }}
          >
            {allAmenities.map((a) => (
              <Box
                key={a.id}
                sx={{
                  p: 1.5,
                  borderRadius: '10px',
                  border: `1px solid ${C.border}`,
                  bgcolor: C.surface2,
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'flex-start',
                  gap: 1,
                  opacity: a.is_active ? 1 : 0.65,
                }}
              >
                <Box sx={{ minWidth: 0 }}>
                  <Typography variant="body2" sx={{ fontWeight: 700 }}>
                    {a.name}
                  </Typography>
                  <Box sx={{ display: 'flex', gap: 0.5, flexWrap: 'wrap', mt: 0.5 }}>
                    <Chip size="small" label={a.category} variant="outlined" />
                    {a.is_paid ? (
                      <Chip
                        size="small"
                        color="warning"
                        label={
                          a.price != null
                            ? formatCurrency(toMoneyNumber(a.price))
                            : t('amenities.paid')
                        }
                      />
                    ) : (
                      <Chip size="small" color="success" variant="outlined" label={t('amenities.complimentary')} />
                    )}
                    {!a.is_active && <Chip size="small" label={t('status:generic.inactive')} />}
                  </Box>
                  {a.description && (
                    <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mt: 0.5 }}>
                      {a.description}
                    </Typography>
                  )}
                </Box>
                {canManage && (
                  <Box sx={{ display: 'flex', gap: 0.25, flexShrink: 0 }}>
                    <Tooltip title={t('common:actions.edit')}>
                      <IconButton
                        size="small"
                        aria-label={t('amenities.editNamed', { name: a.name })}
                        onClick={() => openEditAmenity(a)}
                      >
                        <EditIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                    <Tooltip title={t('common:actions.delete')}>
                      <IconButton
                        size="small"
                        color="error"
                        aria-label={t('amenities.deleteNamed', { name: a.name })}
                        onClick={() => handleDeleteAmenity(a)}
                      >
                        <DeleteIcon fontSize="small" />
                      </IconButton>
                    </Tooltip>
                  </Box>
                )}
              </Box>
            ))}
          </Box>
        )}
      </Paper>

      {/* Room Type & Room Amenity Mapping */}
      <Box sx={{ display: 'grid', gridTemplateColumns: { xs: '1fr', lg: '1fr 1fr' }, gap: 2 }}>
        {/* Room Type Mapping */}
        <Paper variant="outlined" sx={{ p: 2.5, borderRadius: '14px', bgcolor: C.surface, borderColor: C.border }}>
          <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 0.5 }}>
            {t('amenities.typeMappingTitle')}
          </Typography>
          <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 2 }}>
            {t('amenities.typeMappingSubtitle')}
          </Typography>

          <FormControl fullWidth size="small" sx={{ mb: 2 }}>
            <InputLabel id="amenity-rt-select-label">{t('fields.roomType')}</InputLabel>
            <Select
              labelId="amenity-rt-select-label"
              value={selectedRoomTypeId}
              label={t('fields.roomType')}
              onChange={(e) => setSelectedRoomTypeId(Number(e.target.value))}
            >
              {roomTypes.map((rt) => (
                <MenuItem key={rt.id} value={rt.id}>
                  {rt.name} ({rt.code})
                </MenuItem>
              ))}
            </Select>
          </FormControl>

          {roomTypeAmenitiesQuery.isLoading ? (
            <LogoLoader variant="inline" />
          ) : (
            <Stack spacing={1} sx={{ maxHeight: 320, overflowY: 'auto' }}>
              {allAmenities.map((a) => {
                const checked = typeMappingDraft.has(a.id);
                const isComp = typeMappingDraft.get(a.id) ?? true;
                return (
                  <Box
                    key={a.id}
                    sx={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      p: 1,
                      borderRadius: 1.5,
                      border: `1px solid ${C.border}`,
                    }}
                  >
                    <FormControlLabel
                      control={
                        <Checkbox
                          size="small"
                          checked={checked}
                          disabled={!canManage}
                          onChange={(e) => {
                            setTypeMappingDraft((prev) => {
                              const next = new Map(prev);
                              if (e.target.checked) next.set(a.id, !a.is_paid);
                              else next.delete(a.id);
                              return next;
                            });
                          }}
                        />
                      }
                      label={`${a.name} (${a.category})`}
                    />
                    {checked && (
                      <FormControlLabel
                        control={
                          <Switch
                            size="small"
                            checked={isComp}
                            disabled={!canManage}
                            onChange={(e) => {
                              setTypeMappingDraft((prev) => {
                                const next = new Map(prev);
                                next.set(a.id, e.target.checked);
                                return next;
                              });
                            }}
                          />
                        }
                        label={t('amenities.complimentary')}
                      />
                    )}
                  </Box>
                );
              })}
            </Stack>
          )}

          {canManage && typeof selectedRoomTypeId === 'number' && (
            <Box sx={{ display: 'flex', justifyContent: 'flex-end', mt: 2 }}>
              <Button
                variant="contained"
                size="small"
                startIcon={
                  replaceRoomTypeAmenitiesMutation.isPending ? (
                    <CircularProgress size={14} />
                  ) : (
                    <SaveIcon />
                  )
                }
                disabled={replaceRoomTypeAmenitiesMutation.isPending}
                onClick={handleSaveTypeAmenities}
              >
                {t('amenities.saveTypeMapping')}
              </Button>
            </Box>
          )}
        </Paper>

        {/* Room Overrides */}
        <Paper variant="outlined" sx={{ p: 2.5, borderRadius: '14px', bgcolor: C.surface, borderColor: C.border }}>
          <Typography variant="subtitle1" sx={{ fontWeight: 700, mb: 0.5 }}>
            {t('amenities.roomOverridesTitle')}
          </Typography>
          <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 2 }}>
            {t('amenities.roomOverridesSubtitle')}
          </Typography>

          <FormControl fullWidth size="small" sx={{ mb: 2 }}>
            <InputLabel id="amenity-room-select-label">{t('fields.room')}</InputLabel>
            <Select
              labelId="amenity-room-select-label"
              value={selectedRoomId}
              label={t('fields.room')}
              onChange={(e) => setSelectedRoomId(String(e.target.value))}
            >
              {rooms.map((r) => (
                <MenuItem key={r.id} value={String(r.id)}>
                  {r.room_number} · {r.room_type}
                </MenuItem>
              ))}
            </Select>
          </FormControl>

          {roomAmenitiesQuery.isLoading ? (
            <LogoLoader variant="inline" />
          ) : (
            <Stack spacing={1.5}>
              {roomAmenitiesQuery.data && (
                <Box>
                  <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 0.5 }}>
                    {t('amenities.effectiveCount', {
                      count: roomAmenitiesQuery.data.effective_amenities.length,
                    })}
                  </Typography>
                  <Box sx={{ display: 'flex', gap: 0.5, flexWrap: 'wrap' }}>
                    {roomAmenitiesQuery.data.effective_amenities.map((ef) => (
                      <Chip
                        key={ef.amenity_id}
                        size="small"
                        color={ef.has_room_override ? 'primary' : 'default'}
                        variant={ef.has_room_override ? 'filled' : 'outlined'}
                        label={ef.name}
                      />
                    ))}
                  </Box>
                </Box>
              )}

              <Divider />

              <Stack spacing={1} sx={{ maxHeight: 260, overflowY: 'auto' }}>
                {allAmenities.map((a) => {
                  const override = roomOverrideDraft.get(a.id);
                  return (
                    <Box
                      key={a.id}
                      sx={{
                        p: 1,
                        borderRadius: 1.5,
                        border: `1px solid ${C.border}`,
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 0.75,
                      }}
                    >
                      <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                        <FormControlLabel
                          control={
                            <Checkbox
                              size="small"
                              checked={Boolean(override)}
                              disabled={!canManage}
                              onChange={(e) => {
                                setRoomOverrideDraft((prev) => {
                                  const next = new Map(prev);
                                  if (e.target.checked) {
                                    next.set(a.id, { is_complimentary: !a.is_paid, notes: '' });
                                  } else {
                                    next.delete(a.id);
                                  }
                                  return next;
                                });
                              }}
                            />
                          }
                          label={a.name}
                        />
                        {override && (
                          <FormControlLabel
                            control={
                              <Switch
                                size="small"
                                checked={override.is_complimentary}
                                disabled={!canManage}
                                onChange={(e) => {
                                  setRoomOverrideDraft((prev) => {
                                    const next = new Map(prev);
                                    next.set(a.id, { ...override, is_complimentary: e.target.checked });
                                    return next;
                                  });
                                }}
                              />
                            }
                            label={t('amenities.complimentary')}
                          />
                        )}
                      </Box>
                      {override && (
                        <TextField
                          size="small"
                          placeholder={t('amenities.overrideNotesPlaceholder')}
                          value={override.notes}
                          disabled={!canManage}
                          onChange={(e) => {
                            const notes = e.target.value;
                            setRoomOverrideDraft((prev) => {
                              const next = new Map(prev);
                              next.set(a.id, { ...override, notes });
                              return next;
                            });
                          }}
                        />
                      )}
                    </Box>
                  );
                })}
              </Stack>
            </Stack>
          )}

          {canManage && selectedRoomId && (
            <Box sx={{ display: 'flex', justifyContent: 'flex-end', mt: 2 }}>
              <Button
                variant="contained"
                size="small"
                startIcon={
                  replaceRoomAmenitiesMutation.isPending ? (
                    <CircularProgress size={14} />
                  ) : (
                    <SaveIcon />
                  )
                }
                disabled={replaceRoomAmenitiesMutation.isPending}
                onClick={handleSaveRoomAmenities}
              >
                {t('amenities.saveRoomOverrides')}
              </Button>
            </Box>
          )}
        </Paper>
      </Box>

      {/* Create / Edit Amenity Dialog */}
      <Dialog open={dialogOpen} onClose={() => setDialogOpen(false)} maxWidth="xs" fullWidth>
        <DialogTitle>
          {editingAmenity ? t('amenities.editTitle') : t('amenities.createTitle')}
        </DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              autoFocus
              required
              label={t('common:field.name')}
              value={amenityForm.name}
              onChange={(e) => setAmenityForm((f) => ({ ...f, name: e.target.value }))}
            />
            <FormControl fullWidth size="small">
              <InputLabel id="amenity-form-cat-label">{t('amenities.category')}</InputLabel>
              <Select
                labelId="amenity-form-cat-label"
                value={amenityForm.category}
                label={t('amenities.category')}
                onChange={(e) => setAmenityForm((f) => ({ ...f, category: String(e.target.value) }))}
              >
                {AMENITY_CATEGORIES.map((cat) => (
                  <MenuItem key={cat} value={cat}>
                    {cat}
                  </MenuItem>
                ))}
              </Select>
            </FormControl>
            <TextField
              label={t('amenities.iconLabel')}
              value={amenityForm.icon}
              onChange={(e) => setAmenityForm((f) => ({ ...f, icon: e.target.value }))}
            />
            <TextField
              label={t('common:field.description')}
              multiline
              rows={2}
              value={amenityForm.description}
              onChange={(e) => setAmenityForm((f) => ({ ...f, description: e.target.value }))}
            />
            <FormControlLabel
              control={
                <Switch
                  checked={amenityForm.is_paid}
                  onChange={(e) => setAmenityForm((f) => ({ ...f, is_paid: e.target.checked }))}
                />
              }
              label={t('amenities.isPaid')}
            />
            {amenityForm.is_paid && (
              <TextField
                label={t('amenities.price')}
                type="number"
                value={amenityForm.price}
                onChange={(e) => setAmenityForm((f) => ({ ...f, price: e.target.value }))}
                slotProps={{
                  input: { startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment> },
                }}
              />
            )}
            {editingAmenity && (
              <FormControlLabel
                control={
                  <Switch
                    checked={amenityForm.is_active}
                    onChange={(e) => setAmenityForm((f) => ({ ...f, is_active: e.target.checked }))}
                    color="success"
                  />
                }
                label={t('status:generic.active')}
              />
            )}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDialogOpen(false)}>{t('common:actions.cancel')}</Button>
          <Button
            variant="contained"
            onClick={handleSaveAmenity}
            disabled={
              !amenityForm.name.trim() ||
              createAmenityMutation.isPending ||
              updateAmenityMutation.isPending
            }
          >
            {editingAmenity ? t('common:actions.save') : t('common:actions.create')}
          </Button>
        </DialogActions>
      </Dialog>
    </Stack>
  );
};

export default AmenitiesTab;
