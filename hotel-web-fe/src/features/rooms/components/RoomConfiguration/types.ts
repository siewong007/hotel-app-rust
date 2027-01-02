import type { RoomExtended, RoomTypeExtended } from '../../../../api/rooms.service';
import { toMoneyNumber } from '../../../../utils/money';

export const C = {
  surface: 'var(--hotel-surface)',
  surface2: 'var(--hotel-surface-raised)',
  surface3: 'var(--hotel-surface-sunken)',
  border: 'var(--hotel-border)',
  borderHi: 'var(--hotel-border-strong)',
  ink: 'var(--hotel-text)',
  ink2: 'var(--hotel-text-secondary)',
  ink3: 'var(--hotel-text-muted)',
  emerald: 'var(--hotel-primary)',
  emeraldDeep: 'var(--hotel-primary-hover)',
  emeraldDarker: 'var(--hotel-primary-active)',
  emeraldSoft: 'var(--hotel-primary-subtle)',
  blue: 'var(--hotel-info)',
  blueSoft: 'var(--hotel-info-bg)',
  amber: 'var(--hotel-warning)',
  amberSoft: 'var(--hotel-warning-bg)',
  amberBorder: 'var(--hotel-warning-border)',
  rose: 'var(--hotel-danger)',
  roseSoft: 'var(--hotel-danger-bg)',
  slateSoft: 'var(--hotel-neutral-bg)',
};

export const BED_TYPES = ['Single', 'Twin', 'Double', 'Queen', 'King', 'Super King', 'Bunk'];

export type RoomStatus = 'available' | 'unavailable' | 'maintenance';

export const statusColor: Record<RoomStatus, string> = {
  available: C.emerald,
  unavailable: C.rose,
  maintenance: C.amber,
};

export function roomStatus(room: RoomExtended): RoomStatus {
  if ((room.status || '').toLowerCase() === 'maintenance') return 'maintenance';
  return room.available ? 'available' : 'unavailable';
}

export interface RoomTypeFormData {
  name: string;
  code: string;
  description: string;
  base_price: number | '';
  weekday_rate: number | '';
  weekend_rate: number | '';
  max_occupancy: number;
  bed_type: string;
  bed_count: number;
  allows_extra_bed: boolean;
  max_extra_beds: number;
  extra_bed_charge: number | '';
  keycard_deposit_amount: number | '';
  service_charge_percentage: number | '';
  size_sqm: number | '';
  size_sqft: number | '';
  floor_range: string;
  features: string[];
  sort_order: number;
  is_active: boolean;
}

export const emptyTypeForm: RoomTypeFormData = {
  name: '',
  code: '',
  description: '',
  base_price: '',
  weekday_rate: '',
  weekend_rate: '',
  max_occupancy: 2,
  bed_type: 'Queen',
  bed_count: 1,
  allows_extra_bed: false,
  max_extra_beds: 0,
  extra_bed_charge: '',
  keycard_deposit_amount: '',
  service_charge_percentage: '',
  size_sqm: '',
  size_sqft: '',
  floor_range: '',
  features: [],
  sort_order: 0,
  is_active: true,
};

export function typeFormFromRoomType(rt: RoomTypeExtended): RoomTypeFormData {
  const rawFeatures = Array.isArray(rt.features)
    ? rt.features.filter((f): f is string => typeof f === 'string')
    : [];
  return {
    name: rt.name,
    code: rt.code,
    description: rt.description || '',
    base_price: toMoneyNumber(rt.base_price),
    weekday_rate: rt.weekday_rate ? toMoneyNumber(rt.weekday_rate) : '',
    weekend_rate: rt.weekend_rate ? toMoneyNumber(rt.weekend_rate) : '',
    max_occupancy: rt.max_occupancy,
    bed_type: rt.bed_type || emptyTypeForm.bed_type,
    bed_count: rt.bed_count || 1,
    allows_extra_bed: rt.allows_extra_bed,
    max_extra_beds: rt.max_extra_beds,
    extra_bed_charge: rt.extra_bed_charge ? toMoneyNumber(rt.extra_bed_charge) : '',
    keycard_deposit_amount:
      rt.keycard_deposit_amount != null && rt.keycard_deposit_amount !== ''
        ? toMoneyNumber(rt.keycard_deposit_amount)
        : '',
    service_charge_percentage:
      rt.service_charge_percentage != null && rt.service_charge_percentage !== ''
        ? toMoneyNumber(rt.service_charge_percentage)
        : '',
    size_sqm: rt.size_sqm != null && rt.size_sqm !== '' ? toMoneyNumber(rt.size_sqm) : '',
    size_sqft: rt.size_sqft != null && rt.size_sqft !== '' ? toMoneyNumber(rt.size_sqft) : '',
    floor_range: rt.floor_range || '',
    features: rawFeatures,
    sort_order: rt.sort_order,
    is_active: rt.is_active,
  };
}

export interface RoomFormData {
  room_number: string;
  floor: number | '';
  building: string;
  wing: string;
  bed_override: string;
  custom_price: number | '';
  is_accessible: boolean;
  is_smoking: boolean;
  has_view: boolean;
  view_type: string;
  connecting_room_id: number | '';
  is_active: boolean;
  notes: string;
  status_notes: string;
}

export const emptyRoomForm: RoomFormData = {
  room_number: '',
  floor: '',
  building: '',
  wing: '',
  bed_override: '',
  custom_price: '',
  is_accessible: false,
  is_smoking: false,
  has_view: false,
  view_type: '',
  connecting_room_id: '',
  is_active: true,
  notes: '',
  status_notes: '',
};
