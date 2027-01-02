import { api, toApiError } from './client';
import { t } from '../i18n';

export type VenueType =
  | 'ballroom'
  | 'conference_room'
  | 'meeting_room'
  | 'boardroom'
  | 'banquet_hall'
  | 'rooftop'
  | 'outdoor'
  | 'other';

export type VenueStatus = 'active' | 'maintenance' | 'inactive';

export type EventType =
  | 'conference'
  | 'wedding'
  | 'banquet'
  | 'meeting'
  | 'seminar'
  | 'private_party'
  | 'hotel_hosted'
  | 'other';

export type SetupStyle =
  | 'theater'
  | 'banquet'
  | 'classroom'
  | 'boardroom'
  | 'cocktail'
  | 'custom';

export type EventStatus =
  | 'inquiry'
  | 'tentative'
  | 'confirmed'
  | 'in_progress'
  | 'completed'
  | 'cancelled';

export type LineItemCategory =
  | 'venue'
  | 'catering'
  | 'av_equipment'
  | 'decor'
  | 'staffing'
  | 'other';

export type TaskDepartment =
  | 'banquet'
  | 'av'
  | 'housekeeping'
  | 'front_desk'
  | 'kitchen'
  | 'security';

export type TaskStatus = 'pending' | 'in_progress' | 'completed' | 'cancelled';
export type LedgerFolioType = 'city_ledger' | 'master_folio';

export interface EventVenue {
  id: number;
  code: string;
  name: string;
  venue_type: VenueType | string;
  floor: string | null;
  location: string | null;
  area_sqm: string | number | null;
  capacities_json: Record<string, number>;
  hourly_rate: string | number;
  half_day_rate: string | number;
  full_day_rate: string | number;
  amenities_json: string[];
  status: VenueStatus | string;
  notes: string | null;
  created_by: number | null;
  updated_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface VenueListQuery {
  status?: string;
  venue_type?: string;
  search?: string;
}

export interface CreateVenueRequest {
  code: string;
  name: string;
  venue_type: string;
  floor?: string | null;
  location?: string | null;
  area_sqm?: string | number | null;
  capacities_json?: Record<string, number>;
  hourly_rate?: string | number;
  half_day_rate?: string | number;
  full_day_rate?: string | number;
  amenities_json?: string[];
  status?: string;
  notes?: string | null;
}

export interface UpdateVenueRequest extends Partial<CreateVenueRequest> {}

export interface HotelEvent {
  id: number;
  event_code: string;
  title: string;
  event_type: EventType | string;
  venue_id: number;
  venue_code: string | null;
  venue_name: string | null;
  venue_location: string | null;
  start_at: string;
  end_at: string;
  setup_minutes: number;
  teardown_minutes: number;
  expected_attendees: number;
  guaranteed_attendees: number | null;
  setup_style: SetupStyle | string;
  status: EventStatus | string;
  organizer_name: string | null;
  organizer_email: string | null;
  organizer_phone: string | null;
  company_id: number | null;
  company_name: string | null;
  guest_id: number | null;
  guest_name: string | null;
  allotment_id: number | null;
  allotment_code: string | null;
  allotment_name: string | null;
  venue_fee: string | number;
  packages_total: string | number;
  tax_amount: string | number;
  total_amount: string | number;
  deposit_amount: string | number;
  paid_amount: string | number;
  currency: string;
  ledger_id: number | null;
  is_public_guest_event: boolean;
  public_description: string | null;
  av_notes: string | null;
  dietary_notes: string | null;
  internal_notes: string | null;
  created_by: number | null;
  updated_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface EventListQuery {
  status?: string;
  event_type?: string;
  venue_id?: number;
  company_id?: number;
  guest_id?: number;
  allotment_id?: number;
  from?: string;
  to?: string;
  is_public_guest_event?: boolean;
  search?: string;
}

export interface EventsSummary {
  total_events: number;
  inquiry_events: number;
  tentative_events: number;
  confirmed_events: number;
  in_progress_events: number;
  completed_events: number;
  cancelled_events: number;
  upcoming_events: number;
  total_revenue: string | number;
  total_paid: string | number;
  total_venues: number;
  active_venues: number;
}

export interface CreateEventRequest {
  event_code?: string | null;
  title: string;
  event_type: string;
  venue_id: number;
  start_at: string;
  end_at: string;
  setup_minutes?: number;
  teardown_minutes?: number;
  expected_attendees?: number;
  guaranteed_attendees?: number | null;
  setup_style?: string;
  status?: string;
  organizer_name?: string | null;
  organizer_email?: string | null;
  organizer_phone?: string | null;
  company_id?: number | null;
  guest_id?: number | null;
  allotment_id?: number | null;
  venue_fee?: string | number;
  deposit_amount?: string | number;
  paid_amount?: string | number;
  currency?: string | null;
  is_public_guest_event?: boolean;
  public_description?: string | null;
  av_notes?: string | null;
  dietary_notes?: string | null;
  internal_notes?: string | null;
}

export interface UpdateEventRequest {
  title?: string;
  event_type?: string;
  venue_id?: number;
  start_at?: string;
  end_at?: string;
  setup_minutes?: number;
  teardown_minutes?: number;
  expected_attendees?: number;
  guaranteed_attendees?: number | null;
  setup_style?: string;
  status?: string;
  organizer_name?: string | null;
  organizer_email?: string | null;
  organizer_phone?: string | null;
  company_id?: number | null;
  guest_id?: number | null;
  allotment_id?: number | null;
  venue_fee?: string | number;
  deposit_amount?: string | number;
  paid_amount?: string | number;
  currency?: string;
  is_public_guest_event?: boolean;
  public_description?: string | null;
  av_notes?: string | null;
  dietary_notes?: string | null;
  internal_notes?: string | null;
}

export interface EventLineItem {
  id: number;
  event_id: number;
  category: LineItemCategory | string;
  description: string;
  quantity: string | number;
  unit_price: string | number;
  tax_amount: string | number;
  total_price: string | number;
  notes: string | null;
  sort_order: number;
  created_at: string;
  updated_at: string;
}

export interface CreateLineItemRequest {
  category: string;
  description: string;
  quantity?: string | number;
  unit_price: string | number;
  tax_amount?: string | number;
  total_price?: string | number;
  notes?: string | null;
  sort_order?: number;
}

export interface UpdateLineItemRequest extends Partial<CreateLineItemRequest> {}

export interface EventTask {
  id: number;
  event_id: number;
  title: string;
  department: TaskDepartment | string;
  due_at: string | null;
  assigned_to: number | null;
  assigned_to_name: string | null;
  status: TaskStatus | string;
  notes: string | null;
  completed_at: string | null;
  created_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface CreateTaskRequest {
  title: string;
  department: string;
  due_at?: string | null;
  assigned_to?: number | null;
  status?: string;
  notes?: string | null;
}

export interface UpdateTaskRequest extends Partial<CreateTaskRequest> {}

export interface BanquetEventOrder {
  event: HotelEvent;
  venue: EventVenue;
  organizer: {
    name: string | null;
    email: string | null;
    phone: string | null;
  };
  company: {
    id: number;
    company_name: string;
    registration_number: string | null;
    contact_person: string | null;
    contact_email: string | null;
    contact_phone: string | null;
  } | null;
  guest: {
    id: number;
    nick_name: string;
    first_name: string | null;
    last_name: string | null;
    email: string | null;
    phone: string | null;
    vip_status: string | null;
  } | null;
  allotment: {
    id: number;
    allotment_code: string;
    name: string;
    start_date: string;
    end_date: string;
    rooms_blocked: number;
    rooms_picked_up: number;
    rooms_remaining: number;
    cutoff_date: string;
    status: string;
  } | null;
  notes: {
    av_notes: string | null;
    dietary_notes: string | null;
    internal_notes: string | null;
    public_description: string | null;
  };
  line_items_by_category: Array<{
    category: string;
    items: EventLineItem[];
    subtotal: string | number;
    tax_total: string | number;
    total: string | number;
  }>;
  totals: {
    currency: string;
    venue_fee: string | number;
    packages_total: string | number;
    tax_amount: string | number;
    total_amount: string | number;
    deposit_amount: string | number;
    paid_amount: string | number;
    balance_due: string | number;
  };
  tasks: EventTask[];
}

export interface PostEventToLedgerRequest {
  folio_type?: LedgerFolioType | string;
  due_date?: string | null;
  notes?: string | null;
}

export interface PostEventToLedgerResponse {
  event_id: number;
  event_code: string;
  ledger_id: number;
  invoice_number: string | null;
  amount: string | number;
  currency: string;
  folio_type: string;
  post_type: string;
  expense_type: string;
  department_code: string;
  reference_number: string | null;
  already_posted: boolean;
}

function cleanParams(query: Record<string, unknown>): Record<string, string> {
  const params: Record<string, string> = {};
  for (const [key, value] of Object.entries(query)) {
    if (value !== undefined && value !== null && value !== '') {
      params[key] = String(value);
    }
  }
  return params;
}

export class EventsService {
  static async listVenues(query: VenueListQuery = {}): Promise<EventVenue[]> {
    try {
      return await api
        .get('events/venues', { searchParams: cleanParams(query as Record<string, unknown>) })
        .json<EventVenue[]>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'events'));
    }
  }

  static async createVenue(input: CreateVenueRequest): Promise<EventVenue> {
    try {
      return await api.post('events/venues', { json: input }).json<EventVenue>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'events'));
    }
  }

  static async updateVenue(id: number, input: UpdateVenueRequest): Promise<EventVenue> {
    try {
      return await api.patch(`events/venues/${id}`, { json: input }).json<EventVenue>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'events'));
    }
  }

  static async deleteVenue(id: number): Promise<{ deleted: boolean }> {
    try {
      return await api.delete(`events/venues/${id}`).json<{ deleted: boolean }>();
    } catch (error) {
      throw toApiError(error, t('errors.deleteFailed', undefined, 'events'));
    }
  }

  static async getSummary(): Promise<EventsSummary> {
    try {
      return await api.get('events/summary').json<EventsSummary>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'events'));
    }
  }

  static async listEvents(query: EventListQuery = {}): Promise<HotelEvent[]> {
    try {
      return await api
        .get('events', { searchParams: cleanParams(query as Record<string, unknown>) })
        .json<HotelEvent[]>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'events'));
    }
  }

  static async getEvent(id: number): Promise<HotelEvent> {
    try {
      return await api.get(`events/${id}`).json<HotelEvent>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'events'));
    }
  }

  static async createEvent(input: CreateEventRequest): Promise<HotelEvent> {
    try {
      return await api.post('events', { json: input }).json<HotelEvent>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'events'));
    }
  }

  static async updateEvent(id: number, input: UpdateEventRequest): Promise<HotelEvent> {
    try {
      return await api.patch(`events/${id}`, { json: input }).json<HotelEvent>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'events'));
    }
  }

  static async deleteEvent(id: number): Promise<{ deleted: boolean }> {
    try {
      return await api.delete(`events/${id}`).json<{ deleted: boolean }>();
    } catch (error) {
      throw toApiError(error, t('errors.deleteFailed', undefined, 'events'));
    }
  }

  static async listLineItems(eventId: number): Promise<EventLineItem[]> {
    try {
      return await api.get(`events/${eventId}/line-items`).json<EventLineItem[]>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'events'));
    }
  }

  static async createLineItem(
    eventId: number,
    input: CreateLineItemRequest,
  ): Promise<EventLineItem> {
    try {
      return await api.post(`events/${eventId}/line-items`, { json: input }).json<EventLineItem>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'events'));
    }
  }

  static async updateLineItem(
    eventId: number,
    itemId: number,
    input: UpdateLineItemRequest,
  ): Promise<EventLineItem> {
    try {
      return await api
        .patch(`events/${eventId}/line-items/${itemId}`, { json: input })
        .json<EventLineItem>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'events'));
    }
  }

  static async deleteLineItem(eventId: number, itemId: number): Promise<{ deleted: boolean }> {
    try {
      return await api
        .delete(`events/${eventId}/line-items/${itemId}`)
        .json<{ deleted: boolean }>();
    } catch (error) {
      throw toApiError(error, t('errors.deleteFailed', undefined, 'events'));
    }
  }

  static async listTasks(eventId: number): Promise<EventTask[]> {
    try {
      return await api.get(`events/${eventId}/tasks`).json<EventTask[]>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'events'));
    }
  }

  static async createTask(eventId: number, input: CreateTaskRequest): Promise<EventTask> {
    try {
      return await api.post(`events/${eventId}/tasks`, { json: input }).json<EventTask>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'events'));
    }
  }

  static async updateTask(
    eventId: number,
    taskId: number,
    input: UpdateTaskRequest,
  ): Promise<EventTask> {
    try {
      return await api
        .patch(`events/${eventId}/tasks/${taskId}`, { json: input })
        .json<EventTask>();
    } catch (error) {
      throw toApiError(error, t('errors.saveFailed', undefined, 'events'));
    }
  }

  static async deleteTask(eventId: number, taskId: number): Promise<{ deleted: boolean }> {
    try {
      return await api
        .delete(`events/${eventId}/tasks/${taskId}`)
        .json<{ deleted: boolean }>();
    } catch (error) {
      throw toApiError(error, t('errors.deleteFailed', undefined, 'events'));
    }
  }

  static async getBeo(eventId: number): Promise<BanquetEventOrder> {
    try {
      return await api.get(`events/${eventId}/beo`).json<BanquetEventOrder>();
    } catch (error) {
      throw toApiError(error, t('errors.loadFailed', undefined, 'events'));
    }
  }

  static async postToLedger(
    eventId: number,
    input: PostEventToLedgerRequest = {},
  ): Promise<PostEventToLedgerResponse> {
    try {
      return await api
        .post(`events/${eventId}/post-to-ledger`, { json: input })
        .json<PostEventToLedgerResponse>();
    } catch (error) {
      throw toApiError(error, t('errors.actionFailed', undefined, 'events'));
    }
  }
}
