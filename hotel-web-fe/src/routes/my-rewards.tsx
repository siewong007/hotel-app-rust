import { createFileRoute, Navigate } from '@tanstack/react-router';
import { useAuth } from '../auth/AuthContext';
import { LogoLoader } from '../components';
import { hrefFromAppPath, shouldUseDocumentNavigation } from '../guest/guestDocumentPaths';

export function MyRewardsRedirect() {
  const { isAuthenticated, isLoading, user } = useAuth();

  if (isLoading) {
    return <LogoLoader variant="page" />;
  }

  if (!isAuthenticated) {
    return <Navigate to="/login" replace />;
  }

  const target = user?.user_type === 'guest' ? '/guest-portal' : '/loyalty';
  if (typeof window !== 'undefined' && shouldUseDocumentNavigation(target, window.location.pathname)) {
    window.location.replace(hrefFromAppPath(target));
    return null;
  }

  return <Navigate to={target as any} replace />;
}

export const Route = createFileRoute('/my-rewards')({
  component: MyRewardsRedirect,
});
