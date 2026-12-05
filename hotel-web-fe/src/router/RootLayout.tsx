import React, { Suspense, useEffect, useState } from 'react';
import { Box, Container } from '@mui/material';
import { Navigate, Outlet, useLocation, useNavigate } from '@tanstack/react-router';
import { useAuth } from '../auth/AuthContext';
import { isPublicGuestPath } from '../guest/guestDocumentPaths';
import { CrossAppRedirect } from '../guest/CrossAppRedirect';
import { AppSidebar } from '../components/layout/sidebar/AppSidebar';
import { AppTopbar } from '../components/layout/AppTopbar';
import { MobileNavBar } from '../components/layout/MobileNavBar';
import { MobileQuickActions } from '../components/layout/MobileQuickActions';
import { UrgentTransferAlert } from '../features/admin/components/UrgentTransferAlert';
import { UrgentStaffAlertsBanner } from '../components/layout/UrgentStaffAlertsBanner';
import { StaffAlertToaster } from '../components/layout/StaffAlertToaster';
import { useStaffNotifications } from '../features/admin/system/hooks';
import { CommandPaletteProvider } from '../components/layout/CommandPalette';
import { UpdateNotifier } from '../desktop/UpdateNotifier';
import { SeasonalPreviewBanner } from '../components/common/SeasonalPreviewBanner';
import { BootSplash, LoadingFallback, MinimalLoadingFallback } from './RouteFallbacks';
import { FirstLoginPasskeyPrompt } from '../navigation/routeRegistry';
import { ErrorBoundary, OfflineBanner, PageErrorBoundary } from '../components';
import { GuestPortalShell } from '../features/guest-portal/components/GuestPortalShell';
import { useTranslation } from '../i18n';
import { getHotelSettings } from '../utils/hotelSettings';
import { MAIN_CONTAINMENT } from './mainContainment';

const ADMIN_FAVICON = '/favicon.ico';
const GUEST_FAVICON = '/salim-inn/salim-inn-icon.svg';

export const RootLayout: React.FC = () => {
  const { t } = useTranslation('guestPortal');
  const { isAuthenticated, isLoading, shouldPromptPasskey, user, dismissPasskeyPrompt } = useAuth();
  const { t: tErr } = useTranslation('errors');
  const { t: tCommon } = useTranslation('common');
  const navigate = useNavigate();
  const location = useLocation();
  const pathname = location.pathname;
  const searchStr = location.searchStr ? `?${location.searchStr.replace(/^\?+/, '')}` : '';
  const publicGuestPath = isPublicGuestPath(pathname, searchStr);
  const isGuestPortal = pathname === '/guest-portal';
  // Booking is the one portal view open to visitors with no account: they book
  // anonymously and pay through a booking-scoped link. Every other section
  // reads account-owned data and stays gated below.
  const isPublicBooking =
    isGuestPortal && (location.search as { view?: string }).view === 'booking';
  const isAdminPortal = pathname === '/admin-portal';
  const isOffersPage = pathname === '/offers' || pathname.startsWith('/offers/');
  const isGuestCheckIn = pathname === '/guest-checkin' || pathname.startsWith('/guest-checkin/');
  const isGuestExperience = isGuestPortal || isOffersPage || pathname === '/register' || pathname === '/login' || pathname === '/complete-profile';
  const isGuestModelHome = isGuestPortal;
  const isStaffShell =
    isAuthenticated &&
    user?.user_type !== 'guest' &&
    !isGuestExperience &&
    !publicGuestPath &&
    !isOffersPage &&
    !isGuestModelHome &&
    !isAdminPortal;
  const staffNotifications = useStaffNotifications(isStaffShell, false);
  const staffUnread = isStaffShell ? (staffNotifications.data?.unread ?? 0) : 0;
  const isTimelinePage = pathname.startsWith('/timeline');
  const boardSkinActive =
    isAuthenticated && !isTimelinePage && !isGuestPortal && !isOffersPage && !isGuestModelHome;
  // The tab title is the configured hotel name for both the guest and staff
  // experiences; only the favicon distinguishes them. `hotelSettingsChange`
  // fires on the boot refresh and whenever Settings is saved.
  const [hotelName, setHotelName] = useState(() => getHotelSettings().hotel_name);

  useEffect(() => {
    const syncHotelName = () => setHotelName(getHotelSettings().hotel_name);
    window.addEventListener('hotelSettingsChange', syncHotelName);
    return () => window.removeEventListener('hotelSettingsChange', syncHotelName);
  }, []);

  useEffect(() => {
    // `app.title` is the last-resort tab title — the settings themselves carry
    // a default, so an empty `hotel_name` reaching here is already abnormal.
    const displayName = hotelName.trim() || tCommon('app.title');
    document.title = staffUnread > 0 ? `(${staffUnread}) ${displayName}` : displayName;
    // The sign-in/register card's eyebrow is a CSS ::before, so its text has to
    // reach the stylesheet as a quoted custom property (see .auth-card in index.css).
    document.documentElement.style.setProperty(
      '--auth-brand-eyebrow',
      JSON.stringify(displayName)
    );

    const favicon = document.querySelector<HTMLLinkElement>('#app-favicon');
    if (favicon) favicon.href = isGuestExperience ? GUEST_FAVICON : ADMIN_FAVICON;
  }, [isGuestExperience, hotelName, tCommon, staffUnread]);

  useEffect(() => {
    const showResourceLocked = () => {
      void navigate({ to: '/423' });
    };

    window.addEventListener('api:resource-locked', showResourceLocked);
    return () => window.removeEventListener('api:resource-locked', showResourceLocked);
  }, [navigate]);

  // Portal pages share the Salim Inn guest experience instead of inheriting
  // the operational staff navigation.
  if (isGuestPortal) {
    if (isLoading && !isPublicBooking) return <BootSplash />;

    // A portal bearer token is only a short-lived companion to a signed-in
    // guest account. Do not render portal routes while the account state is
    // unknown, signed out, or belongs to an operational user — except the
    // booking view, which is reachable with no account at all.
    if (!isAuthenticated && !isPublicBooking && !isLoading) {
      // Typed-route shim contract — see router/compat.tsx.
      return <CrossAppRedirect to="/login" />;
    }

    // Only meaningful once signed in; an anonymous booker has no `user`.
    if (isAuthenticated && user?.user_type !== 'guest') {
      return <Navigate to="/" replace />;
    }

    return (
      <GuestPortalShell showAccountNav={isAuthenticated}>
        <ErrorBoundary title={tErr('boundary.guest')} detailMessage={t('errorBoundary.detail')}>
          <Suspense fallback={<LoadingFallback />}>
            <Outlet />
          </Suspense>
        </ErrorBoundary>
      </GuestPortalShell>
    );
  }

  if (isAdminPortal) {
    if (isLoading) return <BootSplash />;
    // Typed-route shim contract — see router/compat.tsx.
    if (!isAuthenticated) return <CrossAppRedirect to="/login" />;
    if (user?.user_type === 'guest') return <CrossAppRedirect to="/guest-portal" />;
  }

  if (isOffersPage || isGuestCheckIn) {
    return (
      <GuestPortalShell showAccountNav={isAuthenticated && user?.user_type === 'guest'}>
        <ErrorBoundary title={tErr('boundary.guest')} detailMessage={t('errorBoundary.detail')}>
          <Suspense fallback={<LoadingFallback />}>
            <Outlet />
          </Suspense>
        </ErrorBoundary>
      </GuestPortalShell>
    );
  }

  if (publicGuestPath) {
    return (
      <ErrorBoundary title={tErr('boundary.guest')} detailMessage={t('errorBoundary.detail')}>
        <Suspense fallback={null}>
          <Outlet />
        </Suspense>
      </ErrorBoundary>
    );
  }

  if (isGuestModelHome) {
    return (
      <ErrorBoundary title={tErr('boundary.guest')} detailMessage={t('errorBoundary.detail')}>
        <Suspense fallback={<LoadingFallback />}>
          <Outlet />
        </Suspense>
      </ErrorBoundary>
    );
  }

  if (isLoading) return <BootSplash />;

  if (!isAuthenticated) {
    return (
      <ErrorBoundary title={tErr('boundary.auth')} detailMessage={t('errorBoundary.detail')}>
        <OfflineBanner />
        <Suspense fallback={<LoadingFallback />}>
          <Outlet />
        </Suspense>
      </ErrorBoundary>
    );
  }

  if (user?.user_type === 'guest' && pathname !== '/profile') {
    return <CrossAppRedirect to="/guest-portal" />;
  }

  return (
    <Box
      sx={{ display: 'flex', minHeight: ['100vh', '100dvh'], backgroundColor: 'background.default' }}
    >
      <CommandPaletteProvider>
        <AppSidebar />
        <Box sx={{ flex: 1, minWidth: 0, display: 'flex', flexDirection: 'column' }}>
          {/* Urgent guest bank-transfer bar rides on top of the topbar and
              sticks with it: it has no close control by design. */}
          <Box sx={{ position: 'sticky', top: 0, zIndex: (theme) => theme.zIndex.appBar + 1 }}>
            <SeasonalPreviewBanner />
            <OfflineBanner />
            <UrgentTransferAlert />
            <UrgentStaffAlertsBanner />
            <AppTopbar />
          </Box>
          <Container
            component="main"
            maxWidth="xl"
            sx={{
              mt: boardSkinActive ? 3 : 4,
              mb: 4,
              px: { xs: 2, sm: 3 },
              // Keep the page end clear of the fixed bottom nav, which only
              // exists below `sm`; from `sm` up the sidebar rail takes over.
              // Pages mounting a StickyActionBar need extra bottom clearance.
              pb: { xs: 'calc(84px + var(--sab))', sm: 0 },
              '&:has([data-mobile-action-bar])': {
                pb: { xs: 'calc(148px + var(--sab))', sm: 0 },
              },
              flex: 1,
              // Must not trap `position: fixed` descendants — see mainContainment.
              ...MAIN_CONTAINMENT,
            }}
          >
            <PageErrorBoundary>
              <Suspense fallback={<LoadingFallback />}>
                <Outlet />
              </Suspense>
            </PageErrorBoundary>
          </Container>
        </Box>

        <MobileNavBar />
        <MobileQuickActions />
        {/* Desktop-only background update check; renders nothing on the web. */}
        <UpdateNotifier />
        <StaffAlertToaster />

        <Suspense fallback={<MinimalLoadingFallback />}>
          <FirstLoginPasskeyPrompt
            open={shouldPromptPasskey}
            username={user?.username || ''}
            onClose={dismissPasskeyPrompt}
          />
        </Suspense>
      </CommandPaletteProvider>
    </Box>
  );
};
