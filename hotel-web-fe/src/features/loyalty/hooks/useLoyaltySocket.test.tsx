import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook } from '@testing-library/react';
import type { PropsWithChildren } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  getAccessToken: vi.fn<() => string | null>(),
}));

vi.mock('../../../auth/tokenStore', () => ({
  getAccessToken: () => mocks.getAccessToken(),
}));

import { queryKeys } from '../../../api/queryKeys';
import { useLoyaltySocket } from './useLoyaltySocket';

class MockWebSocket {
  static instances: MockWebSocket[] = [];
  url: string;
  protocols?: string | string[];
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  closed = false;

  constructor(url: string, protocols?: string | string[]) {
    this.url = url;
    this.protocols = protocols;
    MockWebSocket.instances.push(this);
  }

  close() {
    this.closed = true;
  }
}

function createWrapper(queryClient: QueryClient) {
  return function Wrapper({ children }: PropsWithChildren) {
    return <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>;
  };
}

describe('useLoyaltySocket', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    MockWebSocket.instances = [];
    mocks.getAccessToken.mockReturnValue('token-1');
    vi.stubGlobal('WebSocket', MockWebSocket as unknown as typeof WebSocket);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('reconnects with capped backoff and refreshes the access token after close', () => {
    const queryClient = new QueryClient();
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries');

    const { unmount } = renderHook(() => useLoyaltySocket(), {
      wrapper: createWrapper(queryClient),
    });

    expect(MockWebSocket.instances).toHaveLength(1);
    expect(MockWebSocket.instances[0].protocols).toEqual(['hotel-loyalty', 'token-1']);

    act(() => {
      MockWebSocket.instances[0].onmessage?.({
        data: JSON.stringify({ event_type: 'loyalty_member_updated' }),
      });
    });
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: queryKeys.loyalty.all });

    mocks.getAccessToken.mockReturnValue('token-2');
    act(() => {
      MockWebSocket.instances[0].onclose?.();
    });

    act(() => {
      vi.advanceTimersByTime(2_999);
    });
    expect(MockWebSocket.instances).toHaveLength(1);

    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(MockWebSocket.instances).toHaveLength(2);
    expect(MockWebSocket.instances[1].protocols).toEqual(['hotel-loyalty', 'token-2']);

    unmount();
    expect(MockWebSocket.instances[1].closed).toBe(true);
  });
});
