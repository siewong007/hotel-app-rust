import React from 'react';
import { Navigate, useLocation } from '../../../router';
import { useAuth } from '../../../auth/AuthContext';
import { LogoLoader } from '../../../components';
import { policyAdmits, type PageRule } from '../../../navigation/routeAccess';

interface ProtectedRouteProps {
  children: React.ReactNode;
  routeId?: string;
  requiresPolicy?: boolean;
  fallbackRule?: PageRule;
}

export const ProtectedRoute: React.FC<ProtectedRouteProps> = ({
  children,
  routeId,
  requiresPolicy = false,
  fallbackRule,
}) => {
  const { user, isAuthenticated, isLoading, hasPermission, hasRole, getRoutePolicy } = useAuth();
  const location = useLocation();

  if (isLoading) {
    return <LogoLoader variant="page" minHeight="100vh" />;
  }

  if (!isAuthenticated) {
    // Carry the attempted URL so sign-in can restore it — a bounced session
    // should return the user to the screen they asked for, not the dashboard.
    const attempted = `${location.pathname}${location.search || ''}`;
    const target =
      attempted && attempted !== '/'
        ? `/login?redirect=${encodeURIComponent(attempted)}`
        : '/login';
    return <Navigate to={target} replace />;
  }

  const policy = routeId ? getRoutePolicy(routeId) : undefined;
  if (requiresPolicy && !policy) {
    if (routeId === 'online-inventory' && (hasPermission('rooms:update') || hasPermission('rooms:manage'))) {
      return <>{children}</>;
    }
    if (routeId === 'guest-relations-follow-ups') {
      const parentPolicy = getRoutePolicy('guest-relations');
      if (parentPolicy) {
        return policyAdmits(parentPolicy, { hasPermission, hasRole }) ? <>{children}</> : <Navigate to="/403" replace />;
      }
      if (hasPermission('guests:read') || hasPermission('guests:manage')) {
        return <>{children}</>;
      }
    }
    if (fallbackRule) {
      return policyAdmits(fallbackRule, { hasPermission, hasRole }) ? (
        <>{children}</>
      ) : (
        <Navigate to="/403" replace />
      );
    }
    return <Navigate to="/403" replace />;
  }

  const isSuperAdminOnRbac =
    routeId === 'rbac' && Boolean(user?.is_super_admin || hasRole('super_admin'));
  if (policy && !isSuperAdminOnRbac && !policyAdmits(policy, { hasPermission, hasRole })) {
    return <Navigate to="/403" replace />;
  }

  return <>{children}</>;
};
