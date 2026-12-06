import { api, toApiError } from './client';
import { t } from '../i18n';

export interface CodeGroupSummary {
  group_code: string;
  name: string;
  description: string | null;
  parent_group_code: string | null;
  is_public: boolean;
  is_system: boolean;
  allow_custom_items: boolean;
  metadata_schema: Record<string, unknown>;
  version: number;
  created_at: string;
  updated_at: string;
  active_count: number;
  total_count: number;
}

export interface CodeItem {
  id: number;
  group_code: string;
  code: string;
  label: string;
  labels: Record<string, string>;
  short_code: string | null;
  parent_item_id: number | null;
  sort_order: number;
  is_system: boolean;
  is_default: boolean;
  is_active: boolean;
  effective_from: string | null;
  effective_to: string | null;
  metadata: Record<string, unknown>;
  created_by: number | null;
  updated_by: number | null;
  created_at: string;
  updated_at: string;
}

export interface PublicCodeItemDto {
  id: number;
  code: string;
  label: string;
  resolved_label: string;
  short_code: string | null;
  parent_item_id: number | null;
  sort_order: number;
  is_default: boolean;
  metadata: Record<string, unknown>;
}

export type PublicCodesMap = Record<string, PublicCodeItemDto[]>;

export interface CreateCodeGroupInput {
  group_code: string;
  name: string;
  description?: string | null;
  parent_group_code?: string | null;
  is_public?: boolean;
  allow_custom_items?: boolean;
}

export interface UpdateCodeGroupInput {
  name?: string;
  description?: string | null;
  is_public?: boolean;
  allow_custom_items?: boolean;
}

export interface CreateCodeItemInput {
  code: string;
  label: string;
  labels?: Record<string, string>;
  short_code?: string | null;
  parent_item_id?: number | null;
  sort_order?: number;
  is_default?: boolean;
  is_active?: boolean;
  effective_from?: string | null;
  effective_to?: string | null;
  metadata?: Record<string, unknown>;
}

export interface UpdateCodeItemInput {
  code?: string;
  label?: string;
  labels?: Record<string, string>;
  short_code?: string | null;
  parent_item_id?: number | null;
  sort_order?: number;
  is_default?: boolean;
  is_active?: boolean;
  effective_from?: string | null;
  effective_to?: string | null;
  metadata?: Record<string, unknown>;
}

const genericError = () => t('generic', undefined, 'errors');

export class CodesService {
  static async getPublicCodes(locale?: string): Promise<PublicCodesMap> {
    try {
      return await api
        .get('codes/public', { searchParams: locale ? { locale } : undefined })
        .json<PublicCodesMap>();
    } catch (error) {
      throw toApiError(error, genericError());
    }
  }

  static async listGroups(): Promise<CodeGroupSummary[]> {
    try {
      return await api.get('codes/groups').json<CodeGroupSummary[]>();
    } catch (error) {
      throw toApiError(error, genericError());
    }
  }

  static async createGroup(input: CreateCodeGroupInput): Promise<CodeGroupSummary> {
    try {
      const group = await api.post('codes/groups', { json: input }).json<CodeGroupSummary>();
      return {
        ...group,
        active_count: group.active_count ?? 0,
        total_count: group.total_count ?? 0,
      };
    } catch (error) {
      throw toApiError(error, genericError());
    }
  }

  static async updateGroup(groupCode: string, input: UpdateCodeGroupInput): Promise<CodeGroupSummary> {
    try {
      return await api
        .patch(`codes/groups/${encodeURIComponent(groupCode)}`, { json: input })
        .json<CodeGroupSummary>();
    } catch (error) {
      throw toApiError(error, genericError());
    }
  }

  static async listItems(
    groupCode: string,
    includeInactive = true,
    asOf?: string,
  ): Promise<CodeItem[]> {
    try {
      return await api
        .get(`codes/groups/${encodeURIComponent(groupCode)}/items`, {
          searchParams: {
            include_inactive: includeInactive ? 'true' : 'false',
            ...(asOf ? { as_of: asOf } : {}),
          },
        })
        .json<CodeItem[]>();
    } catch (error) {
      throw toApiError(error, genericError());
    }
  }

  static async createItem(groupCode: string, input: CreateCodeItemInput): Promise<CodeItem> {
    try {
      return await api
        .post(`codes/groups/${encodeURIComponent(groupCode)}/items`, { json: input })
        .json<CodeItem>();
    } catch (error) {
      throw toApiError(error, genericError());
    }
  }

  static async updateItem(
    groupCode: string,
    id: number,
    input: UpdateCodeItemInput,
  ): Promise<CodeItem> {
    try {
      return await api
        .patch(`codes/groups/${encodeURIComponent(groupCode)}/items/${id}`, { json: input })
        .json<CodeItem>();
    } catch (error) {
      throw toApiError(error, genericError());
    }
  }

  static async reorderItems(groupCode: string, itemIds: number[]): Promise<CodeItem[]> {
    try {
      return await api
        .post(`codes/groups/${encodeURIComponent(groupCode)}/items/reorder`, {
          json: { item_ids: itemIds },
        })
        .json<CodeItem[]>();
    } catch (error) {
      throw toApiError(error, genericError());
    }
  }

  static async deleteItem(groupCode: string, id: number): Promise<void> {
    try {
      await api.delete(`codes/groups/${encodeURIComponent(groupCode)}/items/${id}`);
    } catch (error) {
      throw toApiError(error, genericError());
    }
  }
}
