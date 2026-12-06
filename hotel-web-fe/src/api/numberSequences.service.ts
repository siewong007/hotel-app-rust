import { api, toApiError } from './client';
import { t } from '../i18n';

export interface NumberSequenceView {
  seq_code: string;
  name: string;
  prefix: string;
  separator: string;
  date_format: string;
  reset_period: string;
  pad_length: number;
  next_start_value: number;
  is_active: boolean;
  updated_by: number | null;
  created_at: string;
  updated_at: string;
  current_period_key: string;
  current_counter: number;
  sample_next: string;
}

export interface UpdateNumberSequenceInput {
  name?: string;
  prefix?: string;
  separator?: string;
  date_format?: string;
  reset_period?: string;
  pad_length?: number;
  next_start_value?: number;
  is_active?: boolean;
}

export const NumberSequencesService = {
  list: async (): Promise<NumberSequenceView[]> => {
    try {
      return await api.get('number-sequences').json<NumberSequenceView[]>();
    } catch (err) {
      throw await toApiError(
        err,
        t('admin:settings.sequences.loadFailed', { defaultValue: 'Failed to load number sequences' }),
      );
    }
  },

  update: async (
    seqCode: string,
    input: UpdateNumberSequenceInput,
  ): Promise<NumberSequenceView> => {
    try {
      return await api
        .patch(`number-sequences/${encodeURIComponent(seqCode)}`, { json: input })
        .json<NumberSequenceView>();
    } catch (err) {
      throw await toApiError(
        err,
        t('admin:settings.sequences.saveFailed', { defaultValue: 'Failed to update number sequence' }),
      );
    }
  },
};
