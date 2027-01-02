import { api, toApiError } from './client';
import { t } from '../i18n';
import { withRetry } from '../utils/retry';
import type {
  Team,
  TeamCreateInput,
  TeamDetail,
  TeamMemberInput,
  TeamRoleIdsInput,
  TeamSummary,
  TeamUpdateInput,
} from '../types';

export interface BulkTeamMembersInput {
  action: 'add' | 'remove';
  members?: TeamMemberInput[];
  user_ids?: number[];
  is_lead?: boolean;
  expires_at?: string | null;
}

export interface BulkTeamMemberFailure {
  user_id: number;
  error: string;
}

export interface BulkTeamMembersResult {
  action: string;
  succeeded: number[];
  failed: BulkTeamMemberFailure[];
}

export class TeamsService {
  static async listTeams(includeInactive = false): Promise<TeamSummary[]> {
    try {
      const searchParams = includeInactive ? { include_inactive: 'true' } : undefined;
      return await withRetry(
        () => api.get('teams', searchParams ? { searchParams } : undefined).json<TeamSummary[]>(),
        { maxAttempts: 3, initialDelay: 1000 },
      );
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getTeam(teamId: number): Promise<TeamDetail> {
    try {
      return await withRetry(
        () => api.get(`teams/${teamId}`).json<TeamDetail>(),
        { maxAttempts: 3, initialDelay: 1000 },
      );
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async createTeam(input: TeamCreateInput): Promise<Team> {
    try {
      return await api.post('teams', { json: input }).json<Team>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async updateTeam(teamId: number, input: TeamUpdateInput): Promise<Team> {
    try {
      return await api.patch(`teams/${teamId}`, { json: input }).json<Team>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async deleteTeam(teamId: number): Promise<{ success: boolean }> {
    try {
      return await api.delete(`teams/${teamId}`).json<{ success: boolean }>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async addMember(teamId: number, input: TeamMemberInput): Promise<{ success: boolean }> {
    try {
      return await api.post(`teams/${teamId}/members`, { json: input }).json<{ success: boolean }>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async bulkMembers(
    teamId: number,
    input: BulkTeamMembersInput,
  ): Promise<BulkTeamMembersResult> {
    try {
      return await api
        .post(`teams/${teamId}/members/bulk`, { json: input })
        .json<BulkTeamMembersResult>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async removeMember(teamId: number, memberUserId: number): Promise<{ success: boolean }> {
    try {
      return await api
        .delete(`teams/${teamId}/members/${memberUserId}`)
        .json<{ success: boolean }>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async replaceTeamRoles(
    teamId: number,
    input: TeamRoleIdsInput,
  ): Promise<{ success: boolean; role_count: number }> {
    try {
      return await api
        .put(`teams/${teamId}/roles`, { json: input })
        .json<{ success: boolean; role_count: number }>();
    } catch (error) {
      throw await toApiError(error, t('generic', undefined, 'errors'));
    }
  }
}
