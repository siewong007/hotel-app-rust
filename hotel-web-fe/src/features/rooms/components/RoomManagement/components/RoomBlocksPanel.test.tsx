import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Room } from '../../../../../types';

const mocks = vi.hoisted(() => ({
  listRoomBlocks: vi.fn(),
  createRoomBlock: vi.fn(),
  releaseRoomBlock: vi.fn(),
  deleteRoomBlock: vi.fn(),
}));

vi.mock('../../../../../api', () => ({
  RoomsService: {
    listRoomBlocks: (...args: unknown[]) => mocks.listRoomBlocks(...args),
    createRoomBlock: (...args: unknown[]) => mocks.createRoomBlock(...args),
    releaseRoomBlock: (...args: unknown[]) => mocks.releaseRoomBlock(...args),
    deleteRoomBlock: (...args: unknown[]) => mocks.deleteRoomBlock(...args),
  },
}));

import RoomBlocksPanel from './RoomBlocksPanel';
import RoomBlockModal from './RoomBlockModal';

const sampleRoom: Room = {
  id: '11',
  room_number: '201',
  room_type: 'Deluxe',
  price_per_night: 180,
  available: true,
  max_occupancy: 2,
  status: 'available',
};

const renderWithQuery = (ui: React.ReactNode) =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      {ui}
    </QueryClientProvider>,
  );

describe('RoomBlocksPanel & RoomBlockModal', () => {
  beforeEach(() => {
    mocks.listRoomBlocks.mockReset();
    mocks.createRoomBlock.mockReset();
    mocks.releaseRoomBlock.mockReset();
    mocks.deleteRoomBlock.mockReset();
  });

  afterEach(cleanup);

  it('lists active blocks and supports releasing and deleting a block', async () => {
    mocks.listRoomBlocks.mockResolvedValue([
      {
        id: 5,
        room_id: 11,
        room_number: '201',
        room_type: 'Deluxe',
        block_type: 'out_of_order',
        start_date: '2026-12-15',
        end_date: '2026-12-18',
        reason: 'AC compressor repair',
        status: 'active',
        created_by_name: 'Manager',
        created_at: '2026-12-15T00:00:00Z',
        updated_at: '2026-12-15T00:00:00Z',
      },
    ]);
    mocks.releaseRoomBlock.mockResolvedValue({ id: 5, status: 'released' });
    mocks.deleteRoomBlock.mockResolvedValue({ success: true, id: 5, message: 'Room block deleted' });

    const onOpenCreateBlock = vi.fn();
    renderWithQuery(
      <RoomBlocksPanel canManage onOpenCreateBlock={onOpenCreateBlock} />,
    );

    await screen.findByText('AC compressor repair');
    expect(screen.getByText('201')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Release' }));
    await waitFor(() => expect(mocks.releaseRoomBlock).toHaveBeenCalledWith(5));

    fireEvent.click(screen.getByRole('button', { name: 'Delete room block' }));
    await waitFor(() => expect(mocks.deleteRoomBlock).toHaveBeenCalledWith(5));
  });

  it('submits a new OOO/OOS room block from RoomBlockModal', async () => {
    mocks.createRoomBlock.mockResolvedValue({ id: 8 });
    const onClose = vi.fn();
    const onSuccess = vi.fn();

    renderWithQuery(
      <RoomBlockModal
        open
        onClose={onClose}
        rooms={[sampleRoom]}
        initialRoomId={11}
        onSuccess={onSuccess}
      />,
    );

    fireEvent.change(screen.getByLabelText(/Reason/i), {
      target: { value: 'Bathroom tile replacement' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Create Block' }));

    await waitFor(() =>
      expect(mocks.createRoomBlock).toHaveBeenCalledWith(
        expect.objectContaining({
          room_id: 11,
          block_type: 'out_of_order',
          reason: 'Bathroom tile replacement',
        }),
      ),
    );
    expect(onClose).toHaveBeenCalled();
  });
});
