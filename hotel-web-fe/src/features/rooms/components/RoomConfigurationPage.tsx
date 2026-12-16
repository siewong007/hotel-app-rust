import React, { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  CircularProgress,
  Collapse,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  IconButton,
  InputAdornment,
  LinearProgress,
  Tab,
  Tabs,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Accessible as AccessibleIcon,
  Add as AddIcon,
  Apartment as BuildingIcon,
  Cancel as InactiveIcon,
  Category as LayersIcon,
  CheckCircle as ActiveIcon,
  ChevronRight as ChevronRightIcon,
  ContentCopy as CopyIcon,
  Delete as DeleteIcon,
  Edit as EditIcon,
  ExpandMore as ExpandMoreIcon,
  KingBed as BedIcon,
  Landscape as ViewIcon,
  Link as ConnectingIcon,
  MeetingRoom as DoorIcon,
  MoreVert as MoreVertIcon,
  People as PeopleIcon,
  PriceChange as PriceIcon,
  Search as SearchIcon,
  SmokingRooms as SmokingIcon,
  Spa as AmenityIcon,
} from '@mui/icons-material';
import type {
  RoomCreateInput,
  RoomExtended,
  RoomTypeCreateExtendedInput,
  RoomTypeExtended,
  RoomTypeUpdateExtendedInput,
  RoomUpdateInput,
} from '../../../api/rooms.service';
import { errorMessage } from '../../../utils';
import { useTranslation } from '../../../i18n/useTranslation';
import { useAuth } from '../../../auth/AuthContext';
import { useCurrency } from '../../../hooks/useCurrency';
import { emitApiNotification } from '../../../utils/apiNotifications';
import { compareMoney, toMoneyNumber } from '../../../utils/money';
import { RECOMMENDED_ROOM_PHOTOS } from '../../guest-portal/booking/roomMediaSources';
import {
  useAllRoomTypes,
  useCreateRoom,
  useCreateRoomType,
  useDeleteRoom,
  useDeleteRoomType,
  useRooms,
  useUpdateRoom,
  useUpdateRoomType,
  useUploadRoomTypeImage,
} from '../hooks/useRoomQueries';
import { LogoLoader } from '../../../components';
import { ActionsMenu } from '../../../components/common/ActionsMenu';
import type { ActionMenuItem } from '../../../components/common/ActionsMenu';
import { SearchAndFilters } from '../../../components/common/SearchAndFilters';
import StatStrip from '../../../components/common/StatStrip';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { COARSE_HIT_AREA_SX } from '../../../components/common/touchTarget';
import { BulkPriceDialog } from '../bulkPrices/BulkPriceDialog';
import {
  C,
  emptyRoomForm,
  emptyTypeForm,
  roomStatus,
  statusColor,
  typeFormFromRoomType,
  type RoomFormData,
  type RoomStatus,
  type RoomTypeFormData,
} from './RoomConfiguration/types';
import { RoomTypeDrawer } from './RoomConfiguration/RoomTypeDrawer';
import { RoomFormDialog } from './RoomConfiguration/RoomFormDialog';
import { AmenitiesTab } from './RoomConfiguration/AmenitiesTab';

function bedSummary(rt?: RoomTypeExtended | null): string {
  if (!rt) return '—';
  const count = rt.bed_count || 1;
  const type = rt.bed_type || 'Queen';
  return `${count}× ${type}`;
}

const StatCard = ({
  label,
  value,
  color,
  delta,
}: {
  label: string;
  value: React.ReactNode;
  color?: string;
  delta?: string;
}) => (
  <Box sx={{ bgcolor: C.surface, p: '14px 18px', flex: 1, minWidth: 150 }}>
    <Typography
      sx={{ fontSize: 11, fontWeight: 600, color: C.ink3, letterSpacing: '0.6px', textTransform: 'uppercase' }}
    >
      {label}
    </Typography>
    <Typography sx={{ fontSize: 22, fontWeight: 700, color: color || C.ink, lineHeight: 1.15, mt: 0.5 }}>
      {value}
    </Typography>
    {delta && <Typography sx={{ fontSize: 11, color: C.ink3, mt: 0.25 }}>{delta}</Typography>}
  </Box>
);

const StatusChip = ({
  active,
  label,
  count,
  onClick,
}: {
  active: boolean;
  label: string;
  count?: number;
  onClick: () => void;
}) => (
  <Box
    onClick={onClick}
    sx={{
      display: 'inline-flex',
      alignItems: 'center',
      gap: 0.75,
      bgcolor: active ? C.ink : C.surface,
      color: active ? 'var(--hotel-bg)' : C.ink2,
      border: `1px solid ${active ? C.ink : C.border}`,
      borderRadius: 999,
      px: 1.5,
      py: 0.75,
      fontSize: 12,
      fontWeight: 600,
      cursor: 'pointer',
      userSelect: 'none',
    }}
  >
    {label}
    {count !== undefined && (
      <Box
        component="span"
        sx={{
          bgcolor: active ? 'color-mix(in srgb, var(--hotel-bg) 20%, transparent)' : C.surface3,
          color: active ? 'var(--hotel-bg)' : C.ink3,
          px: 0.75,
          borderRadius: 999,
          fontSize: 10.5,
          fontWeight: 700,
        }}
      >
        {count}
      </Box>
    )}
  </Box>
);

const RoomConfigurationPage: React.FC = () => {
  const { t } = useTranslation('rooms');
  const { hasPermission } = useAuth();
  const { format: formatCurrency } = useCurrency();
  const isPhone = useIsPhone();
  const hasAccess = hasPermission('rooms:read') || hasPermission('rooms:manage');
  const canEdit =
    hasPermission('rooms:write') ||
    hasPermission('rooms:update') ||
    hasPermission('rooms:manage');
  const canManageRoomConfig = hasPermission('rooms:manage') || hasPermission('rooms:write');

  const [activeTab, setActiveTab] = useState<'types' | 'rooms' | 'amenities'>('types');
  const [error, setError] = useState<string | null>(null);
  const [bulkPriceOpen, setBulkPriceOpen] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const roomsQuery = useRooms(hasAccess);
  const roomTypesQuery = useAllRoomTypes(hasAccess);
  const createRoomMutation = useCreateRoom();
  const updateRoomMutation = useUpdateRoom();
  const deleteRoomMutation = useDeleteRoom();
  const createRoomTypeMutation = useCreateRoomType();
  const updateRoomTypeMutation = useUpdateRoomType();
  const deleteRoomTypeMutation = useDeleteRoomType();
  const uploadRoomTypeImageMutation = useUploadRoomTypeImage();

  const [query, setQuery] = useState('');
  const [statusFilter, setStatusFilter] = useState<'all' | RoomStatus>('all');
  const [floorFilter, setFloorFilter] = useState<'all' | number | 'unassigned'>('all');
  const [wingFilter, setWingFilter] = useState<string>('all');
  const [groupBy, setGroupBy] = useState<'type' | 'floor'>('type');
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});

  // Room type drawer
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [editingType, setEditingType] = useState<RoomTypeExtended | null>(null);
  const [typeForm, setTypeForm] = useState<RoomTypeFormData>(emptyTypeForm);
  const [typeDeleteTarget, setTypeDeleteTarget] = useState<RoomTypeExtended | null>(null);

  // Room dialogs
  const [addingRoomFor, setAddingRoomFor] = useState<RoomTypeExtended | null>(null);
  const [editingRoom, setEditingRoom] = useState<RoomExtended | null>(null);
  const [roomForm, setRoomForm] = useState<RoomFormData>(emptyRoomForm);
  const [deletingRoom, setDeletingRoom] = useState<RoomExtended | null>(null);

  const [formLoading, setFormLoading] = useState(false);
  const [photoBusy, setPhotoBusy] = useState(false);

  const loadData = async () => {
    try {
      await Promise.all([roomsQuery.refetch(), roomTypesQuery.refetch()]);
      setError(null);
    } catch (err) {
      setError(errorMessage(err, t('errors.loadData')));
    }
  };

  const rooms = useMemo(() => (roomsQuery.data ?? []) as RoomExtended[], [roomsQuery.data]);
  const roomTypes = useMemo(
    () =>
      [...((roomTypesQuery.data ?? []) as RoomTypeExtended[])].sort(
        (a, b) => a.sort_order - b.sort_order,
      ),
    [roomTypesQuery.data],
  );
  const queryError = roomsQuery.error || roomTypesQuery.error;
  const loading = roomsQuery.isPending || roomTypesQuery.isPending;
  const pageError = error || (queryError instanceof Error ? queryError.message : null);

  const typeByName = useMemo(() => {
    const m: Record<string, RoomTypeExtended> = {};
    roomTypes.forEach((rt) => {
      m[rt.name] = rt;
    });
    return m;
  }, [roomTypes]);

  const roomById = useMemo(
    () => new Map(rooms.map((r) => [String(r.id), r])),
    [rooms],
  );

  const availableFloors = useMemo(
    () =>
      Array.from(new Set(rooms.map((r) => r.floor).filter((f): f is number => f != null))).sort(
        (a, b) => a - b,
      ),
    [rooms],
  );
  const hasUnassignedFloor = useMemo(() => rooms.some((r) => r.floor == null), [rooms]);

  const availableWings = useMemo(
    () =>
      Array.from(
        new Set(
          rooms
            .map((r) => (r.wing ?? '').trim())
            .filter((w) => w.length > 0),
        ),
      ).sort((a, b) => a.localeCompare(b)),
    [rooms],
  );

  const filteredRooms = useMemo(() => {
    const q = query.trim().toLowerCase();
    return rooms.filter((r) => {
      if (statusFilter !== 'all' && roomStatus(r) !== statusFilter) return false;
      if (floorFilter === 'unassigned' && r.floor != null) return false;
      if (typeof floorFilter === 'number' && r.floor !== floorFilter) return false;
      if (wingFilter !== 'all' && (r.wing ?? '').trim() !== wingFilter) return false;
      if (!q) return true;
      const rt = typeByName[r.room_type];
      return (
        String(r.room_number).toLowerCase().includes(q) ||
        (r.room_type || '').toLowerCase().includes(q) ||
        (rt?.code || '').toLowerCase().includes(q) ||
        (r.wing || '').toLowerCase().includes(q) ||
        (r.building || '').toLowerCase().includes(q) ||
        String(r.floor ?? '').includes(q)
      );
    });
  }, [rooms, query, statusFilter, floorFilter, wingFilter, typeByName]);

  const counts = useMemo(() => {
    const total = rooms.length;
    const avail = rooms.filter((r) => roomStatus(r) === 'available').length;
    const unav = rooms.filter((r) => roomStatus(r) === 'unavailable').length;
    const maint = rooms.filter((r) => roomStatus(r) === 'maintenance').length;
    return { total, avail, unav, maint, types: roomTypes.length };
  }, [rooms, roomTypes]);

  type GroupT =
    | { kind: 'type'; key: string; type: RoomTypeExtended; items: RoomExtended[] }
    | { kind: 'floor'; key: string; floor: number; items: RoomExtended[] }
    | { kind: 'unassignedFloor'; key: string; items: RoomExtended[] }
    | { kind: 'unassigned'; key: string; items: RoomExtended[] };

  const groups: GroupT[] = useMemo(() => {
    const effectiveGroupBy = activeTab === 'types' ? 'type' : groupBy;
    if (effectiveGroupBy === 'type') {
      const g: GroupT[] = roomTypes.map((rt) => ({
        kind: 'type' as const,
        key: `t-${rt.id}`,
        type: rt,
        items: filteredRooms
          .filter((r) => r.room_type === rt.name)
          .sort((a, b) =>
            String(a.room_number).localeCompare(String(b.room_number), undefined, { numeric: true }),
          ),
      }));
      const orphan = filteredRooms.filter((r) => !typeByName[r.room_type]);
      if (orphan.length) g.push({ kind: 'unassigned', key: 'unassigned', items: orphan });
      return g;
    }

    const numericFloors = [
      ...new Set(filteredRooms.map((r) => r.floor).filter((f): f is number => f != null)),
    ].sort((a, b) => a - b);

    const floorGroups: GroupT[] = numericFloors.map((f) => ({
      kind: 'floor' as const,
      key: `f-${f}`,
      floor: f,
      items: filteredRooms
        .filter((r) => r.floor === f)
        .sort((a, b) =>
          String(a.room_number).localeCompare(String(b.room_number), undefined, { numeric: true }),
        ),
    }));

    const unassignedFloorRooms = filteredRooms
      .filter((r) => r.floor == null)
      .sort((a, b) =>
        String(a.room_number).localeCompare(String(b.room_number), undefined, { numeric: true }),
      );
    if (unassignedFloorRooms.length > 0) {
      floorGroups.push({
        kind: 'unassignedFloor',
        key: 'f-unassigned',
        items: unassignedFloorRooms,
      });
    }
    return floorGroups;
  }, [activeTab, filteredRooms, groupBy, roomTypes, typeByName]);

  const toggleCollapsed = (key: string) => setCollapsed((c) => ({ ...c, [key]: !c[key] }));

  /* ---------- Room type actions ---------- */
  const openNewType = () => {
    setEditingType(null);
    setTypeForm(emptyTypeForm);
    setDrawerOpen(true);
  };

  const openEditType = (rt: RoomTypeExtended) => {
    setEditingType(rt);
    setTypeForm(typeFormFromRoomType(rt));
    setDrawerOpen(true);
  };

  const handleSaveType = async () => {
    if (!typeForm.name.trim() || !typeForm.code.trim() || typeForm.base_price === '') return;
    try {
      setFormLoading(true);
      const base: RoomTypeCreateExtendedInput = {
        name: typeForm.name.trim(),
        code: typeForm.code.toUpperCase().trim(),
        description: typeForm.description || undefined,
        base_price: toMoneyNumber(typeForm.base_price),
        weekday_rate: typeForm.weekday_rate ? toMoneyNumber(typeForm.weekday_rate) : undefined,
        weekend_rate: typeForm.weekend_rate ? toMoneyNumber(typeForm.weekend_rate) : undefined,
        max_occupancy: Number(typeForm.max_occupancy) || 1,
        bed_type: typeForm.bed_type,
        bed_count: Number(typeForm.bed_count) || 1,
        allows_extra_bed: typeForm.allows_extra_bed,
        max_extra_beds: typeForm.allows_extra_bed ? typeForm.max_extra_beds : 0,
        extra_bed_charge:
          typeForm.allows_extra_bed && typeForm.extra_bed_charge
            ? toMoneyNumber(typeForm.extra_bed_charge)
            : 0,
        keycard_deposit_amount:
          typeForm.keycard_deposit_amount !== ''
            ? toMoneyNumber(typeForm.keycard_deposit_amount)
            : undefined,
        service_charge_percentage:
          typeForm.service_charge_percentage !== ''
            ? Number(typeForm.service_charge_percentage)
            : undefined,
        size_sqm: typeForm.size_sqm !== '' ? Number(typeForm.size_sqm) : undefined,
        size_sqft: typeForm.size_sqft !== '' ? Number(typeForm.size_sqft) : undefined,
        floor_range: typeForm.floor_range.trim() || undefined,
        features: typeForm.features.length > 0 ? typeForm.features : undefined,
        sort_order: Number(typeForm.sort_order) || 0,
      };
      if (editingType) {
        const input: RoomTypeUpdateExtendedInput = { ...base, is_active: typeForm.is_active };
        await updateRoomTypeMutation.mutateAsync({ roomTypeId: editingType.id, data: input });
        emitApiNotification({ message: t('notifications.roomTypeUpdated'), severity: 'success' });
      } else {
        await createRoomTypeMutation.mutateAsync(base);
        emitApiNotification({ message: t('notifications.roomTypeCreated'), severity: 'success' });
      }
      setDrawerOpen(false);
      setEditingType(null);
      await loadData();
    } catch (err) {
      const msg = errorMessage(err, '');
      if (msg.includes('duplicate key') || msg.includes('unique constraint')) {
        if (msg.includes('room_types_name_key')) {
          emitApiNotification({ message: t('notifications.duplicateName', { name: typeForm.name }), severity: 'error' });
        } else if (msg.includes('room_types_code_key')) {
          emitApiNotification({ message: t('notifications.duplicateCode', { code: typeForm.code.toUpperCase() }), severity: 'error' });
        } else {
          emitApiNotification({ message: t('notifications.duplicateNameOrCode'), severity: 'error' });
        }
      } else {
        emitApiNotification({ message: msg || t('errors.saveRoomType'), severity: 'error' });
      }
    } finally {
      setFormLoading(false);
    }
  };

  const handleToggleTypeActive = async (roomType: RoomTypeExtended) => {
    try {
      await updateRoomTypeMutation.mutateAsync({
        roomTypeId: roomType.id,
        data: { is_active: !roomType.is_active },
      });
      emitApiNotification({
        message: roomType.is_active
          ? t('notifications.roomTypeHidden')
          : t('notifications.roomTypeBookable'),
        severity: 'success',
      });
      await loadData();
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('errors.updateRoomType')), severity: 'error' });
    }
  };

  const handleDuplicateType = async (roomType: RoomTypeExtended) => {
    try {
      const input: RoomTypeCreateExtendedInput = {
        name: `${roomType.name} (Copy)`,
        code: `${roomType.code}2`.slice(0, 10),
        description: roomType.description || undefined,
        base_price: toMoneyNumber(roomType.base_price),
        weekday_rate: roomType.weekday_rate ? toMoneyNumber(roomType.weekday_rate) : undefined,
        weekend_rate: roomType.weekend_rate ? toMoneyNumber(roomType.weekend_rate) : undefined,
        max_occupancy: roomType.max_occupancy,
        bed_type: roomType.bed_type,
        bed_count: roomType.bed_count,
        allows_extra_bed: roomType.allows_extra_bed,
        max_extra_beds: roomType.max_extra_beds,
        extra_bed_charge: toMoneyNumber(roomType.extra_bed_charge),
        sort_order: roomType.sort_order + 1,
      };
      await createRoomTypeMutation.mutateAsync(input);
      emitApiNotification({ message: t('notifications.roomTypeDuplicated'), severity: 'success' });
      await loadData();
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('errors.duplicateRoomType')), severity: 'error' });
    }
  };

  const handleUploadTypePhoto = async (event: React.ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = '';
    if (!file || !editingType) return;
    try {
      setPhotoBusy(true);
      let uploadFile = file;
      try {
        const { prepareEkycImageUpload } = await import('../../ekyc/utils/ekycImagePrep');
        const prepared = await prepareEkycImageUpload(file);
        if (prepared.previewUrl.startsWith('blob:')) {
          URL.revokeObjectURL(prepared.previewUrl);
        }
        uploadFile = prepared.file;
      } catch {
        // Fall back to original file when canvas/worker prep is unavailable.
      }
      const updated = await uploadRoomTypeImageMutation.mutateAsync({
        roomTypeId: editingType.id,
        file: uploadFile,
      });
      setEditingType(updated);
      emitApiNotification({ message: t('notifications.photoAdded'), severity: 'success' });
      await loadData();
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('errors.uploadPhoto')), severity: 'error' });
    } finally {
      setPhotoBusy(false);
    }
  };

  const handleRemoveTypePhoto = async (url: string) => {
    if (!editingType) return;
    const remaining = (editingType.images ?? []).filter((image) => image !== url);
    try {
      setPhotoBusy(true);
      const updated = await updateRoomTypeMutation.mutateAsync({
        roomTypeId: editingType.id,
        data: { images: remaining },
      });
      setEditingType(updated);
      emitApiNotification({ message: t('notifications.photoRemoved'), severity: 'success' });
      await loadData();
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('errors.removePhoto')), severity: 'error' });
    } finally {
      setPhotoBusy(false);
    }
  };

  const handleSavePhotosAndCaptions = async (
    images: string[],
    imageCaptions: Record<string, string>,
  ) => {
    if (!editingType) return;
    try {
      setPhotoBusy(true);
      const updated = await updateRoomTypeMutation.mutateAsync({
        roomTypeId: editingType.id,
        data: { images, image_captions: imageCaptions },
      });
      setEditingType(updated);
      emitApiNotification({ message: t('config.photosUpdated'), severity: 'success' });
      await loadData();
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('errors.updateRoomType')), severity: 'error' });
    } finally {
      setPhotoBusy(false);
    }
  };

  const handleDeleteType = async () => {
    if (!typeDeleteTarget) return;
    try {
      setFormLoading(true);
      await deleteRoomTypeMutation.mutateAsync(typeDeleteTarget.id);
      emitApiNotification({ message: t('notifications.roomTypeDeleted'), severity: 'success' });
      setTypeDeleteTarget(null);
      await loadData();
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('errors.deleteRoomType')), severity: 'error' });
    } finally {
      setFormLoading(false);
    }
  };

  /* ---------- Room actions ---------- */
  const openAddRoom = (rt: RoomTypeExtended) => {
    setAddingRoomFor(rt);
    setEditingRoom(null);
    setRoomForm(emptyRoomForm);
  };

  const openEditRoom = (r: RoomExtended) => {
    setEditingRoom(r);
    setAddingRoomFor(null);
    const rt = typeByName[r.room_type];
    const price = toMoneyNumber(r.price_per_night);
    const customPrice =
      r.custom_price != null && r.custom_price !== ''
        ? toMoneyNumber(r.custom_price)
        : rt && compareMoney(price, rt.base_price) === 0
          ? ''
          : price;
    setRoomForm({
      room_number: r.room_number,
      floor: r.floor ?? '',
      building: r.building || '',
      wing: r.wing || '',
      bed_override: r.bed_override || '',
      custom_price: customPrice,
      is_accessible: Boolean(r.is_accessible),
      is_smoking: Boolean(r.is_smoking),
      has_view: Boolean(r.has_view),
      view_type: r.view_type || '',
      connecting_room_id: r.connecting_room_id ?? '',
      is_active: r.is_active !== false,
      notes: r.notes || '',
      status_notes: r.status_notes || '',
    });
  };

  const handleCreateRoom = async () => {
    if (!addingRoomFor || !roomForm.room_number.trim()) return;
    try {
      setFormLoading(true);
      const roomType = addingRoomFor;
      const price =
        roomForm.custom_price !== ''
          ? toMoneyNumber(roomForm.custom_price)
          : toMoneyNumber(roomType.base_price);
      const payload: RoomCreateInput = {
        room_number: roomForm.room_number.trim(),
        room_type: roomType.name,
        room_type_id: roomType.id,
        price_per_night: price,
        max_occupancy: roomType.max_occupancy,
        floor: roomForm.floor === '' ? undefined : Number(roomForm.floor),
        building: roomForm.building.trim() || undefined,
        wing: roomForm.wing.trim() || undefined,
        bed_override: roomForm.bed_override.trim() || undefined,
        custom_price: roomForm.custom_price !== '' ? toMoneyNumber(roomForm.custom_price) : undefined,
        is_accessible: roomForm.is_accessible,
        is_smoking: roomForm.is_smoking,
        has_view: roomForm.has_view,
        view_type: roomForm.has_view && roomForm.view_type.trim() ? roomForm.view_type.trim() : undefined,
        connecting_room_id:
          roomForm.connecting_room_id !== '' ? Number(roomForm.connecting_room_id) : undefined,
        notes: roomForm.notes.trim() || undefined,
      };
      await createRoomMutation.mutateAsync(payload);
      emitApiNotification({ message: t('notifications.roomCreated'), severity: 'success' });
      setAddingRoomFor(null);
      await loadData();
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('errors.createRoom')), severity: 'error' });
    } finally {
      setFormLoading(false);
    }
  };

  const handleUpdateRoom = async () => {
    if (!editingRoom) return;
    try {
      setFormLoading(true);
      const hadConnecting = editingRoom.connecting_room_id != null;
      const clearedConnecting = hadConnecting && roomForm.connecting_room_id === '';
      const payload: RoomUpdateInput = {
        room_number: roomForm.room_number.trim(),
        price_per_night:
          roomForm.custom_price !== '' ? toMoneyNumber(roomForm.custom_price) : undefined,
        custom_price:
          roomForm.custom_price !== '' ? toMoneyNumber(roomForm.custom_price) : undefined,
        available: editingRoom.available,
        floor: roomForm.floor !== '' ? Number(roomForm.floor) : undefined,
        building: roomForm.building.trim() || undefined,
        wing: roomForm.wing.trim() || undefined,
        bed_override: roomForm.bed_override.trim() || undefined,
        is_accessible: roomForm.is_accessible,
        is_smoking: roomForm.is_smoking,
        has_view: roomForm.has_view,
        view_type: roomForm.has_view ? roomForm.view_type.trim() || undefined : undefined,
        connecting_room_id:
          roomForm.connecting_room_id !== ''
            ? Number(roomForm.connecting_room_id)
            : clearedConnecting
              ? null
              : undefined,
        clear_connecting_room: clearedConnecting || undefined,
        is_active: roomForm.is_active,
        notes: roomForm.notes.trim() || undefined,
        status_notes: roomForm.status_notes.trim() || undefined,
      };
      await updateRoomMutation.mutateAsync({ roomId: editingRoom.id, data: payload });
      emitApiNotification({ message: t('notifications.roomUpdated'), severity: 'success' });
      setEditingRoom(null);
      await loadData();
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('errors.updateRoom')), severity: 'error' });
    } finally {
      setFormLoading(false);
    }
  };

  const handleToggleRoomStatus = async (r: RoomExtended) => {
    try {
      await updateRoomMutation.mutateAsync({ roomId: r.id, data: { available: !r.available } });
      await loadData();
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('errors.updateRoom')), severity: 'error' });
    }
  };

  const handleDeleteRoom = async () => {
    if (!deletingRoom) return;
    try {
      setFormLoading(true);
      await deleteRoomMutation.mutateAsync(deletingRoom.id);
      emitApiNotification({ message: t('notifications.roomDeleted'), severity: 'success' });
      setDeletingRoom(null);
      await loadData();
    } catch (err) {
      emitApiNotification({ message: errorMessage(err, t('errors.deleteRoom')), severity: 'error' });
    } finally {
      setFormLoading(false);
    }
  };

  if (!hasAccess) {
    return (
      <Box sx={{ p: { xs: 0, sm: 2, md: 3 } }}>
        <Alert severity="warning">{t('config.forbidden')}</Alert>
      </Box>
    );
  }

  if (loading) {
    return <LogoLoader variant="page" minHeight={400} />;
  }

  const RoomCard = ({ room }: { room: RoomExtended }) => {
    const rt = typeByName[room.room_type];
    const st = roomStatus(room);
    const price = toMoneyNumber(room.price_per_night);
    const isCustom = !!rt && compareMoney(price, rt.base_price) !== 0;
    const connectedRoom =
      room.connecting_room_id != null ? roomById.get(String(room.connecting_room_id)) : undefined;

    const roomActions: ActionMenuItem[] = [
      {
        id: 'toggle-availability',
        label: t('config.toggleAvailability'),
        icon: <ActiveIcon sx={{ fontSize: 16, color: statusColor[st] }} />,
        onClick: () => handleToggleRoomStatus(room),
      },
      {
        id: 'edit',
        label: t('config.editRoom'),
        icon: <EditIcon sx={{ fontSize: 16 }} />,
        onClick: () => openEditRoom(room),
      },
      {
        id: 'delete',
        label: t('config.deleteRoom'),
        icon: <DeleteIcon sx={{ fontSize: 16 }} />,
        destructive: true,
        onClick: () => setDeletingRoom(room),
      },
    ];

    return (
      <Box
        sx={{
          position: 'relative',
          bgcolor: C.surface,
          border: `1px solid ${C.border}`,
          borderRadius: '11px',
          p: '12px 14px',
          pl: '18px',
          display: 'flex',
          flexDirection: 'column',
          gap: 0.75,
          opacity: room.is_active === false ? 0.65 : 1,
          transition: 'border-color 120ms, box-shadow 120ms, transform 120ms',
          '&:hover': {
            borderColor: C.borderHi,
            boxShadow: 'var(--hotel-shadow-sm)',
            transform: 'translateY(-1px)',
          },
          '&::before': {
            content: '""',
            position: 'absolute',
            left: 0,
            top: 14,
            bottom: 14,
            width: 3,
            borderRadius: 999,
            bgcolor: statusColor[st],
          },
        }}
      >
        <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 0.75 }}>
          <Typography sx={{ fontSize: 17, fontWeight: 700, lineHeight: 1 }}>
            {room.room_number}
            {room.floor != null && (
              <Box component="span" sx={{ fontSize: 10, fontWeight: 600, color: C.ink3, ml: 0.5 }}>
                · F{room.floor}
              </Box>
            )}
            {room.wing && (
              <Box component="span" sx={{ fontSize: 10, fontWeight: 600, color: C.ink3, ml: 0.5 }}>
                · {room.wing}
              </Box>
            )}
          </Typography>
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.5, flexShrink: 0 }}>
            <Box
              sx={{
                width: 10,
                height: 10,
                borderRadius: '50%',
                bgcolor: statusColor[st],
                border: '2px solid var(--hotel-surface)',
                boxShadow: `0 0 0 1px color-mix(in srgb, ${statusColor[st]} 60%, transparent)`,
              }}
              title={t(`config.roomStatus.${st}`)}
            />
            {canEdit && (
              <ActionsMenu
                trigger={
                  <IconButton
                    size="small"
                    aria-label={t('card.openActionsAria', {
                      room: room.room_number,
                      status: t(`config.roomStatus.${st}`),
                    })}
                    sx={{
                      ...COARSE_HIT_AREA_SX,
                      width: { xs: 44, sm: 26 },
                      height: { xs: 44, sm: 26 },
                      border: `1px solid ${C.border}`,
                      bgcolor: C.surface,
                    }}
                  >
                    <MoreVertIcon sx={{ fontSize: 15, color: C.ink3 }} />
                  </IconButton>
                }
                actions={roomActions}
              />
            )}
          </Box>
        </Box>

        <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75, fontSize: 11, color: C.ink3, flexWrap: 'wrap' }}>
          <span>{rt?.code || room.room_type || '—'}</span>
          <Box sx={{ width: 3, height: 3, borderRadius: '50%', bgcolor: C.ink3 }} />
          <span>{room.bed_override || bedSummary(rt)}</span>
          {room.is_smoking && (
            <Tooltip title={t('card.smokingTooltip')}>
              <Box
                component="span"
                sx={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  width: 24,
                  height: 20,
                  color: C.amber,
                  bgcolor: C.amberSoft,
                  border: `1px solid ${C.amberBorder}`,
                  borderRadius: '6px',
                }}
              >
                <SmokingIcon sx={{ fontSize: 12 }} />
              </Box>
            </Tooltip>
          )}
          {room.is_accessible && (
            <Tooltip title={t('config.wheelchair')}>
              <Box
                component="span"
                sx={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  width: 22,
                  height: 20,
                  color: C.blue,
                  bgcolor: C.blueSoft,
                  borderRadius: '6px',
                }}
              >
                <AccessibleIcon sx={{ fontSize: 12 }} />
              </Box>
            </Tooltip>
          )}
          {room.has_view && (
            <Tooltip title={room.view_type || t('config.hasView')}>
              <Box
                component="span"
                sx={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  width: 22,
                  height: 20,
                  color: C.emerald,
                  bgcolor: C.emeraldSoft,
                  borderRadius: '6px',
                }}
              >
                <ViewIcon sx={{ fontSize: 12 }} />
              </Box>
            </Tooltip>
          )}
          {connectedRoom && (
            <Tooltip title={t('config.connectedTo', { room: connectedRoom.room_number })}>
              <Box
                component="span"
                sx={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 0.25,
                  px: 0.5,
                  height: 20,
                  color: C.ink2,
                  bgcolor: C.surface3,
                  borderRadius: '6px',
                  fontSize: 10,
                  fontWeight: 700,
                }}
              >
                <ConnectingIcon sx={{ fontSize: 12 }} />
                {connectedRoom.room_number}
              </Box>
            </Tooltip>
          )}
        </Box>

        <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 0.75, mt: 0.25 }}>
          <Typography sx={{ fontSize: 12.5, fontWeight: 700, color: isCustom ? C.blue : C.ink }}>
            {formatCurrency(price)}
          </Typography>
          {isCustom && (
            <Chip
              label={t('config.customChip')}
              size="small"
              sx={{ height: 18, fontSize: 9.5, fontWeight: 700, bgcolor: C.amberSoft, color: C.amber }}
            />
          )}
        </Box>
      </Box>
    );
  };

  const searchField = (
    <TextField
      size="small"
      value={query}
      onChange={(e) => setQuery(e.target.value)}
      placeholder={t('config.searchPlaceholder')}
      sx={{
        minWidth: { xs: 0, sm: 260 },
        width: { xs: '100%', sm: 'auto' },
        bgcolor: C.surface,
        '& .MuiOutlinedInput-root': { borderRadius: '9px' },
      }}
      slotProps={{
        input: {
          startAdornment: (
            <InputAdornment position="start">
              <SearchIcon sx={{ fontSize: 18, color: C.ink3 }} />
            </InputAdornment>
          ),
        },
      }}
    />
  );

  const statusChips = (
    <Box sx={{ display: 'flex', gap: 0.75, flexWrap: 'wrap' }}>
      <StatusChip active={statusFilter === 'all'} label={t('filters.all')} count={counts.total} onClick={() => setStatusFilter('all')} />
      <StatusChip active={statusFilter === 'available'} label={t('config.roomStatus.available')} count={counts.avail} onClick={() => setStatusFilter('available')} />
      <StatusChip active={statusFilter === 'unavailable'} label={t('config.statUnavailable')} count={counts.unav} onClick={() => setStatusFilter('unavailable')} />
      <StatusChip active={statusFilter === 'maintenance'} label={t('config.roomStatus.maintenance')} count={counts.maint} onClick={() => setStatusFilter('maintenance')} />
    </Box>
  );

  const floorFilterChips = (availableFloors.length > 0 || hasUnassignedFloor) && (
    <Box sx={{ display: 'flex', gap: 0.75, flexWrap: 'wrap', alignItems: 'center' }}>
      <StatusChip
        active={floorFilter === 'all'}
        label={t('header.allFloors')}
        onClick={() => setFloorFilter('all')}
      />
      {availableFloors.map((fl) => (
        <StatusChip
          key={fl}
          active={floorFilter === fl}
          label={t('header.floorN', { floor: fl })}
          onClick={() => setFloorFilter(fl)}
        />
      ))}
      {hasUnassignedFloor && (
        <StatusChip
          active={floorFilter === 'unassigned'}
          label={t('config.unassignedFloor')}
          onClick={() => setFloorFilter('unassigned')}
        />
      )}
    </Box>
  );

  const wingFilterChips = availableWings.length > 0 && (
    <Box sx={{ display: 'flex', gap: 0.75, flexWrap: 'wrap', alignItems: 'center' }}>
      <StatusChip
        active={wingFilter === 'all'}
        label={t('config.allWings')}
        onClick={() => setWingFilter('all')}
      />
      {availableWings.map((w) => (
        <StatusChip
          key={w}
          active={wingFilter === w}
          label={w}
          onClick={() => setWingFilter(w)}
        />
      ))}
    </Box>
  );

  const groupByToggle = (
    <ToggleButtonGroup
      size="small"
      exclusive
      value={groupBy}
      onChange={(_, v) => v && setGroupBy(v)}
      sx={{
        bgcolor: C.surface,
        '& .MuiToggleButton-root': { textTransform: 'none', fontWeight: 600, fontSize: 12, px: 1.5, gap: 0.75 },
        '& .Mui-selected': { bgcolor: `${C.ink} !important`, color: 'var(--hotel-bg) !important' },
      }}
    >
      <ToggleButton value="type">
        <LayersIcon sx={{ fontSize: 15 }} /> {t('config.groupByType')}
      </ToggleButton>
      <ToggleButton value="floor">
        <BuildingIcon sx={{ fontSize: 15 }} /> {t('config.groupByFloor')}
      </ToggleButton>
    </ToggleButtonGroup>
  );

  const activeFilterCount =
    (statusFilter !== 'all' ? 1 : 0) +
    (floorFilter !== 'all' ? 1 : 0) +
    (wingFilter !== 'all' ? 1 : 0) +
    (groupBy !== 'type' ? 1 : 0);

  const handleResetFilters = () => {
    setQuery('');
    setStatusFilter('all');
    setFloorFilter('all');
    setWingFilter('all');
    setGroupBy('type');
  };

  const sheetSectionLabel = (text: string) => (
    <Typography variant="caption" sx={{ display: 'block', fontWeight: 600, color: 'text.secondary', mb: 0.75 }}>
      {text}
    </Typography>
  );

  return (
    <Box sx={{ p: { xs: 0, sm: 2, md: 3 }, maxWidth: 1480, mx: 'auto' }}>
      {/* Page header */}
      <Box sx={{ display: 'flex', alignItems: 'flex-end', justifyContent: 'space-between', gap: 3, flexWrap: 'wrap', mb: 2 }}>
        <Box>
          <Box sx={{ fontSize: 11.5, color: C.ink3, fontWeight: 500, letterSpacing: '0.3px', display: 'flex', gap: 0.75, mb: 0.75 }}>
            <span>{t('config.breadcrumbSection')}</span>
            <span style={{ color: C.borderHi }}>›</span>
            <span style={{ color: C.ink2, fontWeight: 600 }}>{t('title')}</span>
          </Box>
          <Typography sx={{ fontSize: 26, fontWeight: 700, letterSpacing: '-0.6px', display: 'flex', alignItems: 'center', gap: 1.5 }}>
            <DoorIcon sx={{ fontSize: 24 }} />
            {t('title')}
          </Typography>
          <Typography sx={{ fontSize: 13, color: C.ink3, mt: 0.5 }}>{t('config.subtitle')}</Typography>
        </Box>
        {canManageRoomConfig && (
          <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
            <Button
              variant="outlined"
              startIcon={<PriceIcon />}
              onClick={() => setBulkPriceOpen(true)}
              sx={{ borderRadius: '9px', textTransform: 'none', fontWeight: 600 }}
            >
              {t('bulkPrice.button')}
            </Button>
            <Button
              variant="contained"
              startIcon={<AddIcon />}
              onClick={openNewType}
              sx={{
                bgcolor: C.emerald,
                borderRadius: '9px',
                textTransform: 'none',
                fontWeight: 600,
                '&:hover': { bgcolor: C.emeraldDeep },
              }}
            >
              {t('config.newRoomType')}
            </Button>
          </Box>
        )}
      </Box>

      {/* Top Navigation Tabs */}
      <Tabs
        value={activeTab}
        onChange={(_e, next) => setActiveTab(next)}
        sx={{ mb: 2, borderBottom: `1px solid ${C.border}` }}
      >
        <Tab
          value="types"
          icon={<LayersIcon fontSize="small" />}
          iconPosition="start"
          label={t('config.tabs.roomTypes')}
        />
        <Tab
          value="rooms"
          icon={<DoorIcon fontSize="small" />}
          iconPosition="start"
          label={t('config.tabs.roomsGrid')}
        />
        <Tab
          value="amenities"
          icon={<AmenityIcon fontSize="small" />}
          iconPosition="start"
          label={t('config.tabs.amenities')}
        />
      </Tabs>

      {notice && (
        <Alert severity="success" sx={{ mb: 2 }} onClose={() => setNotice(null)}>
          {notice}
        </Alert>
      )}
      {pageError && (
        <Alert severity="error" sx={{ mb: 2 }} onClose={() => setError(null)}>
          {pageError}
        </Alert>
      )}

      {activeTab === 'amenities' ? (
        <AmenitiesTab roomTypes={roomTypes} rooms={rooms} canManage={canManageRoomConfig} />
      ) : (
        <>
          {/* Stats strip */}
          {isPhone ? (
            <StatStrip
              sx={{ mb: 2 }}
              items={[
                { key: 'total', label: t('config.statTotal'), value: counts.total },
                {
                  key: 'avail',
                  label: t('config.roomStatus.available'),
                  value: counts.avail,
                  color: C.emerald,
                  hint: t('config.ofStock', {
                    percent: counts.total ? Math.round((counts.avail / counts.total) * 100) : 0,
                  }),
                },
                { key: 'unav', label: t('config.statUnavailable'), value: counts.unav, color: C.rose },
                { key: 'maint', label: t('config.roomStatus.maintenance'), value: counts.maint, color: C.amber },
                { key: 'types', label: t('config.statTypes'), value: counts.types, color: C.blue },
              ]}
            />
          ) : (
            <Box
              sx={{
                display: 'flex',
                flexWrap: 'wrap',
                gap: '1px',
                bgcolor: C.border,
                border: `1px solid ${C.border}`,
                borderRadius: '12px',
                overflow: 'hidden',
                mb: 2.5,
              }}
            >
              <StatCard label={t('config.statTotal')} value={counts.total} />
              <StatCard
                label={t('config.roomStatus.available')}
                value={counts.avail}
                color={C.emerald}
                delta={t('config.ofStock', {
                  percent: counts.total ? Math.round((counts.avail / counts.total) * 100) : 0,
                })}
              />
              <StatCard label={t('config.statUnavailable')} value={counts.unav} color={C.rose} />
              <StatCard label={t('config.roomStatus.maintenance')} value={counts.maint} color={C.amber} />
              <StatCard label={t('config.statTypes')} value={counts.types} color={C.blue} />
            </Box>
          )}

          {/* Toolbar */}
          {isPhone ? (
            <Box
              sx={{
                bgcolor: C.surface,
                border: `1px solid ${C.border}`,
                borderRadius: '12px',
                overflow: 'hidden',
                mb: 2,
              }}
            >
              <SearchAndFilters
                search={searchField}
                activeFilterCount={activeFilterCount}
                onReset={handleResetFilters}
                sheetTitle={t('header.filtersTitle')}
              >
                <Box>
                  {sheetSectionLabel(t('header.sectionStatus'))}
                  {statusChips}
                </Box>
                {floorFilterChips && (
                  <Box>
                    {sheetSectionLabel(t('header.sectionFloor'))}
                    {floorFilterChips}
                  </Box>
                )}
                {wingFilterChips && (
                  <Box>
                    {sheetSectionLabel(t('fields.wing'))}
                    {wingFilterChips}
                  </Box>
                )}
                {activeTab === 'rooms' && (
                  <Box>
                    {sheetSectionLabel(t('header.sectionGroupBy'))}
                    {groupByToggle}
                  </Box>
                )}
              </SearchAndFilters>
            </Box>
          ) : (
            <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1, mb: 2 }}>
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.25, flexWrap: 'wrap' }}>
                {searchField}
                {statusChips}
                <Box sx={{ flex: 1 }} />
                {activeTab === 'rooms' && groupByToggle}
              </Box>
              {(floorFilterChips || wingFilterChips) && (
                <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.5, flexWrap: 'wrap' }}>
                  {floorFilterChips}
                  {wingFilterChips}
                </Box>
              )}
            </Box>
          )}

          {/* Groups */}
          {groups.length === 0 && (
            <Box
              sx={{
                p: 4,
                textAlign: 'center',
                color: C.ink3,
                bgcolor: C.surface,
                border: `1.5px dashed ${C.borderHi}`,
                borderRadius: '11px',
              }}
            >
              <SearchIcon sx={{ fontSize: 22 }} />
              <Typography sx={{ mt: 1 }}>{t('config.noMatch')}</Typography>
            </Box>
          )}
          {groups.map((g) => {
            const isType = g.kind === 'type';
            const rt = isType ? g.type : null;
            const total = g.items.length;
            const avail = g.items.filter((r) => roomStatus(r) === 'available').length;
            const ratio = total ? (avail / total) * 100 : 0;
            const open = !collapsed[g.key];
            const title =
              g.kind === 'type'
                ? g.type.name
                : g.kind === 'floor'
                  ? t('header.floorN', { floor: g.floor })
                  : g.kind === 'unassignedFloor'
                    ? t('config.unassignedFloor')
                    : t('config.unassignedType');

            const typeActions: ActionMenuItem[] = rt
              ? [
                  {
                    id: 'toggle-active',
                    label: rt.is_active ? t('config.hideFromBooking') : t('config.showInBooking'),
                    icon: rt.is_active ? (
                      <ActiveIcon sx={{ fontSize: 16, color: C.emerald }} />
                    ) : (
                      <InactiveIcon sx={{ fontSize: 16, color: C.amber }} />
                    ),
                    onClick: () => handleToggleTypeActive(rt),
                  },
                  {
                    id: 'duplicate',
                    label: t('common:actions.duplicate'),
                    icon: <CopyIcon sx={{ fontSize: 16 }} />,
                    onClick: () => handleDuplicateType(rt),
                  },
                  {
                    id: 'edit',
                    label: t('common:actions.edit'),
                    icon: <EditIcon sx={{ fontSize: 16 }} />,
                    onClick: () => openEditType(rt),
                  },
                  {
                    id: 'delete',
                    label: t('common:actions.delete'),
                    icon: <DeleteIcon sx={{ fontSize: 16 }} />,
                    destructive: true,
                    onClick: () => setTypeDeleteTarget(rt),
                  },
                ]
              : [];

            return (
              <Box
                key={g.key}
                sx={{
                  bgcolor: C.surface,
                  border: `1px solid ${C.border}`,
                  borderRadius: '14px',
                  overflow: 'hidden',
                  mb: 1.75,
                }}
              >
                <Box
                  onClick={() => toggleCollapsed(g.key)}
                  sx={{
                    display: 'grid',
                    gridTemplateColumns: '28px 1fr auto',
                    alignItems: 'center',
                    gap: 1.75,
                    p: '14px 18px',
                    cursor: 'pointer',
                    borderBottom: open ? `1px solid ${C.border}` : '1px solid transparent',
                    '&:hover': { bgcolor: C.surface2 },
                  }}
                >
                  <Box sx={{ color: C.ink3, display: 'grid', placeItems: 'center' }}>
                    {open ? <ExpandMoreIcon /> : <ChevronRightIcon />}
                  </Box>
                  <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.75, minWidth: 0 }}>
                    <Box
                      sx={{
                        width: 44,
                        height: 44,
                        borderRadius: '11px',
                        bgcolor: C.emeraldSoft,
                        color: C.emeraldDeep,
                        display: 'grid',
                        placeItems: 'center',
                        flexShrink: 0,
                        border: `1px solid color-mix(in srgb, ${C.emerald} 16%, transparent)`,
                      }}
                    >
                      {isType ? <BedIcon /> : <BuildingIcon />}
                    </Box>
                    <Box sx={{ minWidth: 0 }}>
                      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.25, flexWrap: 'wrap', rowGap: 0.75 }}>
                        <Typography sx={{ fontSize: 16, fontWeight: 700, letterSpacing: '-0.2px', whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                          {title}
                        </Typography>
                        {rt && (
                          <Box component="span" sx={{ fontFamily: 'JetBrains Mono, monospace', fontSize: 10.5, fontWeight: 700, bgcolor: C.surface3, color: C.ink2, px: 0.875, py: 0.25, borderRadius: '5px' }}>
                            {rt.code}
                          </Box>
                        )}
                        {rt && !rt.is_active && (
                          <Box component="span" sx={{ fontSize: 10.5, fontWeight: 700, bgcolor: C.amberSoft, color: C.amber, px: 0.875, py: 0.25, borderRadius: '5px' }}>
                            {t('config.hiddenBadge')}
                          </Box>
                        )}
                        {rt && rt.is_active && (rt.images ?? []).length < RECOMMENDED_ROOM_PHOTOS && (
                          <Box
                            component="span"
                            data-testid={`photos-low-${rt.id}`}
                            title={t('config.photosLowHint', { target: RECOMMENDED_ROOM_PHOTOS })}
                            sx={{ fontSize: 10.5, fontWeight: 700, bgcolor: C.amberSoft, color: C.amber, px: 0.875, py: 0.25, borderRadius: '5px' }}
                          >
                            {t('config.photosLowBadge', { count: (rt.images ?? []).length, target: RECOMMENDED_ROOM_PHOTOS })}
                          </Box>
                        )}
                        {rt && (
                          <Box
                            component="span"
                            sx={{
                              display: 'inline-flex',
                              alignItems: 'baseline',
                              gap: 0.5,
                              bgcolor: C.emeraldSoft,
                              border: `1px solid color-mix(in srgb, ${C.emerald} 20%, transparent)`,
                              color: C.emeraldDarker,
                              px: 1.125,
                              py: 0.5,
                              borderRadius: '7px',
                              fontSize: 12,
                              fontWeight: 700,
                            }}
                          >
                            {formatCurrency(toMoneyNumber(rt.base_price))}
                            <Box component="span" sx={{ color: C.ink3, fontWeight: 500, ml: 0.25 }}>
                              {t('config.perNight')}
                            </Box>
                          </Box>
                        )}
                      </Box>
                      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.75, fontSize: 12, color: C.ink3, mt: 0.5, flexWrap: 'wrap' }}>
                        {rt ? (
                          <>
                            <Box sx={{ display: 'inline-flex', alignItems: 'center', gap: 0.625 }}>
                              <BedIcon sx={{ fontSize: 13 }} />
                              <Box component="span" sx={{ color: C.ink2, fontWeight: 600 }}>{bedSummary(rt)}</Box>
                            </Box>
                            <span style={{ color: C.borderHi }}>·</span>
                            <Box sx={{ display: 'inline-flex', alignItems: 'center', gap: 0.625 }}>
                              <PeopleIcon sx={{ fontSize: 13 }} /> {t('config.sleepsCount', { count: rt.max_occupancy })}
                            </Box>
                            {rt.size_sqm != null && rt.size_sqm !== '' && (
                              <>
                                <span style={{ color: C.borderHi }}>·</span>
                                <span>{t('config.sizeSqmShort', { size: rt.size_sqm })}</span>
                              </>
                            )}
                            {rt.floor_range && (
                              <>
                                <span style={{ color: C.borderHi }}>·</span>
                                <span>{t('config.floorsMeta', { range: rt.floor_range })}</span>
                              </>
                            )}
                            {rt.allows_extra_bed && (
                              <>
                                <span style={{ color: C.borderHi }}>·</span>
                                <Box sx={{ display: 'inline-flex', alignItems: 'center', gap: 0.625 }}>
                                  <AddIcon sx={{ fontSize: 12 }} /> {t('config.extraBed')}{' '}
                                  <Box component="span" sx={{ color: C.ink2, fontWeight: 600 }}>
                                    {formatCurrency(toMoneyNumber(rt.extra_bed_charge))}
                                  </Box>
                                </Box>
                              </>
                            )}
                          </>
                        ) : (
                          <Box sx={{ display: 'inline-flex', alignItems: 'center', gap: 0.625 }}>
                            <Box component="span" sx={{ color: C.ink2, fontWeight: 600 }}>{total}</Box> {t('config.roomsLabel')}
                          </Box>
                        )}
                      </Box>
                    </Box>
                  </Box>
                  <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.25, flexShrink: 0 }} onClick={(e) => e.stopPropagation()}>
                    {isPhone ? (
                      <>
                        <Box sx={{ fontSize: 15, fontWeight: 700, lineHeight: 1, whiteSpace: 'nowrap' }}>
                          <Box component="span" sx={{ color: C.emerald }}>{avail}</Box>
                          <Box component="span" sx={{ color: C.ink3, fontWeight: 500 }}>/{total}</Box>
                        </Box>
                        {isType && rt && canManageRoomConfig && (
                          <ActionsMenu triggerLabel={t('card.moreActions')} actions={typeActions} />
                        )}
                      </>
                    ) : (
                      <>
                        <Box sx={{ textAlign: 'right' }}>
                          <Box sx={{ fontSize: 22, fontWeight: 700, lineHeight: 1 }}>
                            <Box component="span" sx={{ color: C.emerald }}>{avail}</Box>
                            <Box component="span" sx={{ color: C.ink3, fontWeight: 500 }}>/{total}</Box>
                          </Box>
                          <Typography sx={{ fontSize: 10.5, color: C.ink3, fontWeight: 600, letterSpacing: '0.4px', textTransform: 'uppercase', mt: 0.5 }}>
                            {t('config.roomStatus.available')}
                          </Typography>
                          <LinearProgress
                            variant="determinate"
                            value={ratio}
                            sx={{
                              width: 90,
                              height: 6,
                              borderRadius: 999,
                              mt: 0.75,
                              bgcolor: C.surface3,
                              '& .MuiLinearProgress-bar': { bgcolor: C.emerald },
                            }}
                          />
                        </Box>
                        {isType && rt && canManageRoomConfig && (
                          <Box sx={{ display: 'flex', gap: 0.5, ml: 1 }}>
                            <Tooltip title={rt.is_active ? t('config.hideFromBooking') : t('config.showInBooking')}>
                              <IconButton size="small" sx={COARSE_HIT_AREA_SX} onClick={() => handleToggleTypeActive(rt)}>
                                {rt.is_active ? <ActiveIcon sx={{ fontSize: 16, color: C.emerald }} /> : <InactiveIcon sx={{ fontSize: 16, color: C.amber }} />}
                              </IconButton>
                            </Tooltip>
                            <Tooltip title={t('common:actions.duplicate')}>
                              <IconButton size="small" sx={COARSE_HIT_AREA_SX} onClick={() => handleDuplicateType(rt)}>
                                <CopyIcon sx={{ fontSize: 15, color: C.ink3 }} />
                              </IconButton>
                            </Tooltip>
                            <Tooltip title={t('common:actions.edit')}>
                              <IconButton size="small" sx={COARSE_HIT_AREA_SX} onClick={() => openEditType(rt)}>
                                <EditIcon sx={{ fontSize: 15, color: C.ink3 }} />
                              </IconButton>
                            </Tooltip>
                            <Tooltip title={t('common:actions.delete')}>
                              <IconButton size="small" sx={COARSE_HIT_AREA_SX} onClick={() => setTypeDeleteTarget(rt)}>
                                <DeleteIcon sx={{ fontSize: 15, color: C.rose }} />
                              </IconButton>
                            </Tooltip>
                          </Box>
                        )}
                      </>
                    )}
                  </Box>
                </Box>

                <Collapse in={open} unmountOnExit>
                  <Box sx={{ p: '16px 18px 18px', bgcolor: C.surface2 }}>
                    {total === 0 && !isType && (
                      <Box sx={{ p: 3, textAlign: 'center', color: C.ink3, bgcolor: C.surface, border: `1.5px dashed ${C.borderHi}`, borderRadius: '11px' }}>
                        {g.kind === 'floor' || g.kind === 'unassignedFloor'
                          ? t('config.noRoomsInFloor')
                          : t('config.noRoomsInGroup')}
                      </Box>
                    )}
                    {(total > 0 || isType) && (
                      <Box
                        sx={{
                          display: 'grid',
                          gridTemplateColumns: {
                            xs: 'repeat(2, minmax(0, 1fr))',
                            sm: 'repeat(auto-fill, minmax(176px, 1fr))',
                          },
                          gap: 1.25,
                        }}
                      >
                        {g.items.map((r) => (
                          <RoomCard key={r.id} room={r} />
                        ))}
                        {isType && rt && canManageRoomConfig && (
                          <Box
                            onClick={() => openAddRoom(rt)}
                            sx={{
                              border: `1.5px dashed ${C.borderHi}`,
                              borderRadius: '11px',
                              minHeight: 84,
                              display: 'flex',
                              alignItems: 'center',
                              justifyContent: 'center',
                              gap: 1,
                              fontSize: 12.5,
                              fontWeight: 600,
                              color: C.ink3,
                              cursor: 'pointer',
                              transition: 'all 120ms',
                              '&:hover': { borderColor: C.emerald, color: C.emerald, bgcolor: C.emeraldSoft },
                            }}
                          >
                            <AddIcon sx={{ fontSize: 16 }} /> {t('config.addRoom')}
                          </Box>
                        )}
                      </Box>
                    )}
                  </Box>
                </Collapse>
              </Box>
            );
          })}
        </>
      )}

      {/* Room Type Drawer */}
      <RoomTypeDrawer
        open={drawerOpen}
        editingType={editingType}
        typeForm={typeForm}
        formLoading={formLoading}
        photoBusy={photoBusy}
        onChange={(patch) => setTypeForm((f) => ({ ...f, ...patch }))}
        onClose={() => setDrawerOpen(false)}
        onSave={handleSaveType}
        onDelete={(rt) => {
          setTypeDeleteTarget(rt);
          setDrawerOpen(false);
        }}
        onUploadPhoto={handleUploadTypePhoto}
        onRemovePhoto={handleRemoveTypePhoto}
        onSavePhotosAndCaptions={handleSavePhotosAndCaptions}
      />

      {/* Add / Edit Room Dialog */}
      <RoomFormDialog
        open={Boolean(addingRoomFor || editingRoom)}
        mode={editingRoom ? 'edit' : 'create'}
        roomType={addingRoomFor}
        editingRoom={editingRoom}
        allRooms={rooms}
        form={roomForm}
        loading={formLoading}
        onChange={(patch) => setRoomForm((f) => ({ ...f, ...patch }))}
        onClose={() => {
          setAddingRoomFor(null);
          setEditingRoom(null);
        }}
        onSubmit={editingRoom ? handleUpdateRoom : handleCreateRoom}
      />

      {/* Delete Room */}
      <Dialog open={!!deletingRoom} onClose={() => setDeletingRoom(null)} maxWidth="xs" fullWidth>
        <DialogTitle>{t('config.deleteRoomTitle')}</DialogTitle>
        <DialogContent>
          <Alert severity="warning" sx={{ mb: 2 }}>
            {t('config.deleteRoomConfirmPre')}
            <strong>{deletingRoom?.room_number}</strong>
            {t('config.deleteRoomConfirmPost')}
          </Alert>
          <Typography variant="body2" sx={{ color: 'text.secondary' }}>
            {t('config.deleteRoomBody')}
          </Typography>
        </DialogContent>
        <DialogActions sx={{ px: { xs: 2, sm: 3 }, pb: { xs: 'calc(14px + var(--sab, 0px))', sm: 2 } }}>
          <Button onClick={() => setDeletingRoom(null)}>{t('common:actions.cancel')}</Button>
          <Button variant="contained" color="error" onClick={handleDeleteRoom} disabled={formLoading}>
            {formLoading ? <CircularProgress size={20} /> : t('config.deleteRoomTitle')}
          </Button>
        </DialogActions>
      </Dialog>

      {/* Delete Room Type */}
      <Dialog open={!!typeDeleteTarget} onClose={() => setTypeDeleteTarget(null)} maxWidth="xs" fullWidth>
        <DialogTitle>{t('config.deleteTypeTitle')}</DialogTitle>
        <DialogContent>
          <Typography>
            {t('config.deleteTypeConfirmPre')}
            <strong>{typeDeleteTarget?.name}</strong>
            {t('config.deleteTypeConfirmPost')}
          </Typography>
          <Typography variant="body2" sx={{ color: 'text.secondary', mt: 1 }}>
            {t('config.deleteTypeBody')}
          </Typography>
        </DialogContent>
        <DialogActions sx={{ px: { xs: 2, sm: 3 }, pb: { xs: 'calc(14px + var(--sab, 0px))', sm: 2 } }}>
          <Button onClick={() => setTypeDeleteTarget(null)}>{t('common:actions.cancel')}</Button>
          <Button variant="contained" color="error" onClick={handleDeleteType} disabled={formLoading}>
            {formLoading ? <CircularProgress size={20} /> : t('common:actions.delete')}
          </Button>
        </DialogActions>
      </Dialog>

      {bulkPriceOpen && (
        <BulkPriceDialog
          open
          roomTypes={roomTypes}
          onClose={() => setBulkPriceOpen(false)}
          onDone={setNotice}
        />
      )}
    </Box>
  );
};

export default RoomConfigurationPage;
