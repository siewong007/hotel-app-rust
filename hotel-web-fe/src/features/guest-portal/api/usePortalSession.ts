import { useQueryClient } from '@tanstack/react-query';
import { useCallback, useEffect, useState } from 'react';
import { queryKeys } from '../../../api/queryKeys';
import { storage } from '../../../utils/storage';
import { portalSessionScope } from '../../promotions/utils';
import {
  clearPortalToken,
  getPortalToken,
  getValidPortalToken,
  PORTAL_TOKEN_CHANGE_EVENT,
} from './portalTokenStore';
import { GuestPortalDashboardService } from './guestPortalDashboard.service';

/**
 * Minimal guest-portal session state. Deliberately not a React Context: the
 * portal is a small, self-contained public flow (login page + one dashboard
 * page), so a single hook used at the top of `PortalDashboardPage` is enough —
 * no need for the ceremony of a provider mirroring `AuthContext`.
 */
export function usePortalSession(expectedOwnerUserId?: string | number | null) {
  const queryClient = useQueryClient();
  const resolvedOwnerId =
    expectedOwnerUserId !== undefined
      ? expectedOwnerUserId
      : storage.getItem<{ id?: string | number }>('user')?.id ?? null;
  const [token, setToken] = useState<string | null>(() => getValidPortalToken(resolvedOwnerId));

  useEffect(() => {
    const syncToken = () => setToken(getValidPortalToken(resolvedOwnerId));
    syncToken();
    window.addEventListener(PORTAL_TOKEN_CHANGE_EVENT, syncToken);
    return () => window.removeEventListener(PORTAL_TOKEN_CHANGE_EVENT, syncToken);
  }, [resolvedOwnerId]);

  // Ends the portal token only. Where the page goes next belongs to the account
  // sign-out that always follows (see useGuestSignOut): navigating here first
  // would leave before that sign-out reached the server.
  const logout = useCallback(() => {
    const activeToken = getPortalToken() ?? token;
    if (activeToken) {
      void GuestPortalDashboardService.logout(activeToken).catch(() => {
        // Local cleanup still protects the current device if the network is unavailable.
      });
      queryClient.removeQueries({
        queryKey: queryKeys.promotions.portal(portalSessionScope(activeToken)),
      });
    }
    clearPortalToken();
  }, [queryClient, token]);

  return { token, isAuthenticated: Boolean(token), logout };
}
