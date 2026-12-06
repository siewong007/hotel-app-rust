import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CodeGroupSummary, CodeItem } from '../../../../api/codes.service';
import CodeSetupCard from './CodeSetupCard';

const mocks = vi.hoisted(() => ({
  groups: [] as CodeGroupSummary[],
  items: [] as CodeItem[],
  createItem: vi.fn(),
  updateItem: vi.fn(),
  reorderItems: vi.fn(),
  deleteItem: vi.fn(),
  createGroup: vi.fn(),
  confirm: vi.fn(),
}));

vi.mock('../../hooks/useCodeSetupQueries', () => ({
  useCodeGroupsQuery: () => ({ data: mocks.groups, isPending: false }),
  useCodeItemsQuery: () => ({ data: mocks.items, isPending: false }),
  useCreateCodeGroupMutation: () => ({ mutateAsync: mocks.createGroup, isPending: false }),
  useCreateCodeItemMutation: () => ({ mutateAsync: mocks.createItem, isPending: false }),
  useUpdateCodeItemMutation: () => ({ mutateAsync: mocks.updateItem, isPending: false }),
  useReorderCodeItemsMutation: () => ({ mutateAsync: mocks.reorderItems, isPending: false }),
  useDeleteCodeItemMutation: () => ({ mutateAsync: mocks.deleteItem, isPending: false }),
}));

vi.mock('../../../../components/common/ConfirmProvider', () => ({
  useConfirm: () => mocks.confirm,
}));

const sampleGroup: CodeGroupSummary = {
  group_code: 'CANCELLATION_REASON',
  name: 'Cancellation Reasons',
  description: 'Booking cancel reasons',
  parent_group_code: null,
  is_public: false,
  is_system: false,
  allow_custom_items: true,
  metadata_schema: {},
  version: 1,
  created_at: '2026-12-06T00:00:00Z',
  updated_at: '2026-12-06T00:00:00Z',
  active_count: 2,
  total_count: 2,
};

const restrictedGroup: CodeGroupSummary = {
  ...sampleGroup,
  group_code: 'PAYMENT_METHOD',
  name: 'Payment Methods',
  is_public: true,
  is_system: true,
};

const sampleItems: CodeItem[] = [
  {
    id: 1,
    group_code: 'CANCELLATION_REASON',
    code: 'guest_request',
    label: 'Guest Request',
    labels: { en: 'Guest Request' },
    short_code: 'GR',
    parent_item_id: null,
    sort_order: 10,
    is_system: false,
    is_default: true,
    is_active: true,
    effective_from: null,
    effective_to: null,
    metadata: {},
    created_by: null,
    updated_by: null,
    created_at: '2026-12-06T00:00:00Z',
    updated_at: '2026-12-06T00:00:00Z',
  },
  {
    id: 2,
    group_code: 'CANCELLATION_REASON',
    code: 'no_show',
    label: 'No-Show',
    labels: { en: 'No-Show' },
    short_code: 'NS',
    parent_item_id: null,
    sort_order: 20,
    is_system: false,
    is_default: false,
    is_active: true,
    effective_from: null,
    effective_to: null,
    metadata: {},
    created_by: null,
    updated_by: null,
    created_at: '2026-12-06T00:00:00Z',
    updated_at: '2026-12-06T00:00:00Z',
  },
];

describe('CodeSetupCard', () => {
  beforeEach(() => {
    mocks.groups = [sampleGroup, restrictedGroup];
    mocks.items = [...sampleItems];
    mocks.createItem.mockResolvedValue(sampleItems[0]);
    mocks.updateItem.mockResolvedValue(sampleItems[0]);
    mocks.reorderItems.mockResolvedValue(sampleItems);
    mocks.deleteItem.mockResolvedValue(undefined);
    mocks.createGroup.mockResolvedValue(sampleGroup);
    mocks.confirm.mockResolvedValue(true);
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders groups and items and creates a new code item', async () => {
    render(<CodeSetupCard canEdit={true} canManage={true} />);
    expect(screen.getByText('Cancellation Reasons')).toBeTruthy();
    expect(screen.getByText('guest_request')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /add code/i }));
    fireEvent.change(screen.getAllByLabelText(/^Code/i)[0], { target: { value: 'airline_delay' } });
    fireEvent.change(screen.getAllByLabelText(/^Label/i)[0], { target: { value: 'Airline Delay' } });
    fireEvent.click(screen.getByRole('button', { name: /^Save$/i }));

    await waitFor(() => {
      expect(mocks.createItem).toHaveBeenCalledWith(
        expect.objectContaining({
          code: 'airline_delay',
          label: 'Airline Delay',
        }),
      );
    });
  });

  it('shows restricted permission notice on financial groups for non-managers and supports reorder/delete', async () => {
    render(<CodeSetupCard canEdit={true} canManage={false} />);
    fireEvent.click(screen.getByText('Payment Methods'));
    expect(
      screen.getByText(/Requires settings:manage permission/i),
    ).toBeTruthy();
    expect(screen.queryByRole('button', { name: /add code/i })).toBeNull();

    cleanup();
    render(<CodeSetupCard canEdit={true} canManage={true} />);
    const moveDownButtons = screen.getAllByRole('button', { name: /move down/i });
    fireEvent.click(moveDownButtons[0]);
    await waitFor(() => {
      expect(mocks.reorderItems).toHaveBeenCalledWith([2, 1]);
    });

    const deleteButtons = screen.getAllByRole('button', { name: /delete/i });
    fireEvent.click(deleteButtons[0]);
    await waitFor(() => {
      expect(mocks.deleteItem).toHaveBeenCalledWith(1);
    });
  });
});
