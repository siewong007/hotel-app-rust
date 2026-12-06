import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { NumberSequenceView } from '../../../../api/numberSequences.service';
import NumberSequencesCard from './NumberSequencesCard';

const mocks = vi.hoisted(() => ({
  sequences: [] as NumberSequenceView[],
  updateSequence: vi.fn(),
}));

vi.mock('../../hooks/useNumberSequencesQueries', () => ({
  useNumberSequencesQuery: () => ({ data: mocks.sequences, isLoading: false }),
  useUpdateNumberSequenceMutation: () => ({ mutateAsync: mocks.updateSequence, isPending: false }),
}));

const sampleSeq: NumberSequenceView = {
  seq_code: 'INVOICE',
  name: 'Invoices & City Ledger',
  prefix: 'INV',
  separator: '-',
  date_format: 'YYYYMM',
  reset_period: 'monthly',
  pad_length: 4,
  next_start_value: 1,
  is_active: true,
  updated_by: null,
  created_at: '2026-12-06T00:00:00Z',
  updated_at: '2026-12-06T00:00:00Z',
  current_period_key: '202612',
  current_counter: 5,
  sample_next: 'INV-202612-0006',
};

describe('NumberSequencesCard', () => {
  beforeEach(() => {
    mocks.sequences = [sampleSeq];
    mocks.updateSequence.mockResolvedValue({
      ...sampleSeq,
      prefix: 'BILL',
      sample_next: 'BILL-202612-0006',
    });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders sequence list and submits prefix update', async () => {
    render(<NumberSequencesCard canManage={true} />);
    expect(screen.getByText('INVOICE')).toBeTruthy();
    expect(screen.getByText('INV-202612-0006')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /edit invoice/i }));
    fireEvent.change(screen.getByLabelText(/prefix/i), { target: { value: 'BILL' } });
    fireEvent.click(screen.getByRole('button', { name: /save/i }));

    await waitFor(() => {
      expect(mocks.updateSequence).toHaveBeenCalledWith({
        seqCode: 'INVOICE',
        input: expect.objectContaining({ prefix: 'BILL' }),
      });
    });
  });

  it('disables edit action when user lacks settings:manage', () => {
    render(<NumberSequencesCard canManage={false} />);
    const editBtn = screen.getByRole('button', { name: /edit invoice/i });
    expect((editBtn as HTMLButtonElement).disabled).toBe(true);
  });
});
