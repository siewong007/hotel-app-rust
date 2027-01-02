import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { HousekeepingTask } from '../../../types/housekeeping.types';
import { expectNoCriticalAxeViolations } from '../../../test/axe';

vi.mock('../../../hooks/useIsPhone', () => ({
  useIsPhone: () => false,
}));

import InspectTaskDialog from './InspectTaskDialog';

const sampleTask: HousekeepingTask = {
  id: 99,
  room_id: 10,
  room_number: '302',
  room_type: 'Suite',
  task_type: 'deep_clean',
  priority: 'high',
  status: 'in_progress',
  task_date: '2026-12-15',
  checklist_json: [{ item: 'Sanitize bath', done: false }],
  created_at: '2026-12-15T00:00:00Z',
  updated_at: '2026-12-15T00:00:00Z',
};

describe('InspectTaskDialog', () => {
  afterEach(cleanup);

  it('toggles checklist item, switches outcome, and submits inspection payload', async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    const onClose = vi.fn();

    const { container } = render(
      <InspectTaskDialog
        open
        task={sampleTask}
        onClose={onClose}
        onSubmit={onSubmit}
      />,
    );

    expect(screen.getByText('Inspect & sign off — Room 302')).toBeTruthy();
    expect(screen.getByText('Deep clean')).toBeTruthy();

    fireEvent.click(screen.getByRole('checkbox', { name: 'Sanitize bath' }));
    fireEvent.click(screen.getByRole('button', { name: /Fail \/ needs rework/i }));
    fireEvent.change(screen.getByLabelText(/Inspection notes/i), {
      target: { value: 'Mirror needs polish' },
    });

    await expectNoCriticalAxeViolations(container);

    fireEvent.click(screen.getByRole('button', { name: 'Save inspection' }));

    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(99, {
        passed: false,
        inspection_notes: 'Mirror needs polish',
        checklist_json: [{ item: 'Sanitize bath', done: true }],
      }),
    );
    expect(onClose).toHaveBeenCalled();
  });
});
