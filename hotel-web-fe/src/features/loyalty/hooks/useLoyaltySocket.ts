import { useEffect } from 'react';
import { useQueryClient } from '@tanstack/react-query';

import { getAccessToken } from '../../../auth/tokenStore';
import { apiUrl } from '../../../desktop/runtimeApi';
import { queryKeys } from '../../../api/queryKeys';

const RECONNECT_BASE_MS = 3_000;
const RECONNECT_MAX_MS = 30_000;

export function useLoyaltySocket(): void {
  const queryClient = useQueryClient();

  useEffect(() => {
    let socket: WebSocket | null = null;
    let reconnectTimer: number | undefined;
    let attempts = 0;
    let disposed = false;

    const connect = () => {
      const token = getAccessToken();
      if (!token || disposed) return;

      const url = new URL(apiUrl('admin/loyalty/socket'), window.location.origin);
      url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
      socket = new WebSocket(url.toString(), ['hotel-loyalty', token]);

      socket.onopen = () => {
        attempts = 0;
      };
      socket.onmessage = (message) => {
        try {
          const event = JSON.parse(String(message.data)) as { event_type?: string };
          if (event.event_type === 'loyalty_member_updated') {
            void queryClient.invalidateQueries({ queryKey: queryKeys.loyalty.all });
          }
        } catch {
          // Ignore malformed or newer server events.
        }
      };
      socket.onclose = () => {
        if (disposed) return;
        attempts += 1;
        const delay = Math.min(RECONNECT_BASE_MS * attempts, RECONNECT_MAX_MS);
        reconnectTimer = window.setTimeout(connect, delay);
      };
    };

    connect();

    return () => {
      disposed = true;
      if (reconnectTimer) window.clearTimeout(reconnectTimer);
      socket?.close();
    };
  }, [queryClient]);
}
