import { api, toApiError } from './client';
import { t } from '../i18n';

export interface ServiceCatalogItem {
  id: number;
  code: string | null;
  name: string;
  category: string;
  department_code: string;
  description: string | null;
  unit_price: string | number;
  unit_type: string | null;
  tax_rate: string | number;
  is_taxable: boolean;
  is_active: boolean;
  is_guest_selectable: boolean;
  sort_order: number;
  image_url: string | null;
  created_at: string;
  updated_at: string;
}

export interface ServiceListQuery {
  active_only?: boolean;
  category?: string;
  department_code?: string;
  guest_selectable?: boolean;
  search?: string;
}

export interface CreateServiceInput {
  code?: string | null;
  name: string;
  category: string;
  department_code?: string | null;
  description?: string | null;
  unit_price: string | number;
  unit_type?: string | null;
  tax_rate?: string | number | null;
  is_taxable?: boolean;
  is_active?: boolean;
  is_guest_selectable?: boolean;
  sort_order?: number;
  image_url?: string | null;
}

export interface UpdateServiceInput {
  code?: string | null;
  name?: string;
  category?: string;
  department_code?: string | null;
  description?: string | null;
  unit_price?: string | number;
  unit_type?: string | null;
  tax_rate?: string | number | null;
  is_taxable?: boolean;
  is_active?: boolean;
  is_guest_selectable?: boolean;
  sort_order?: number;
  image_url?: string | null;
}

export interface DeleteServiceResponse {
  id: number;
  deleted: boolean;
  deactivated: boolean;
  service: ServiceCatalogItem | null;
}

function buildSearchParams(query: ServiceListQuery): Record<string, string> {
  const params: Record<string, string> = {};
  if (query.active_only !== undefined) params.active_only = String(query.active_only);
  if (query.category) params.category = query.category;
  if (query.department_code) params.department_code = query.department_code;
  if (query.guest_selectable !== undefined) {
    params.guest_selectable = String(query.guest_selectable);
  }
  if (query.search?.trim()) params.search = query.search.trim();
  return params;
}

export class ServicesService {
  static async listServices(query: ServiceListQuery = {}): Promise<ServiceCatalogItem[]> {
    try {
      const searchParams = buildSearchParams(query);
      return await api.get('services', { searchParams }).json<ServiceCatalogItem[]>();
    } catch (error) {
      throw toApiError(error, t('services.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async getService(id: number): Promise<ServiceCatalogItem> {
    try {
      return await api.get(`services/${id}`).json<ServiceCatalogItem>();
    } catch (error) {
      throw toApiError(error, t('services.errors.loadFailed', undefined, 'operations'));
    }
  }

  static async createService(input: CreateServiceInput): Promise<ServiceCatalogItem> {
    try {
      return await api.post('services', { json: input }).json<ServiceCatalogItem>();
    } catch (error) {
      throw toApiError(error, t('services.errors.saveFailed', undefined, 'operations'));
    }
  }

  static async updateService(id: number, input: UpdateServiceInput): Promise<ServiceCatalogItem> {
    try {
      return await api.patch(`services/${id}`, { json: input }).json<ServiceCatalogItem>();
    } catch (error) {
      throw toApiError(error, t('services.errors.saveFailed', undefined, 'operations'));
    }
  }

  static async deleteService(id: number): Promise<DeleteServiceResponse> {
    try {
      return await api.delete(`services/${id}`).json<DeleteServiceResponse>();
    } catch (error) {
      throw toApiError(error, t('services.errors.deleteFailed', undefined, 'operations'));
    }
  }
}
