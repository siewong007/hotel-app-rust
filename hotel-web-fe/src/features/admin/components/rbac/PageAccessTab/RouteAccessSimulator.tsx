import React, { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Chip,
  Collapse,
  FormControl,
  InputLabel,
  MenuItem,
  Paper,
  Select,
  Stack,
  Typography,
} from '@mui/material';
import {
  Cancel as DeniedIcon,
  CheckCircle as AllowedIcon,
  PlayArrow as SimulateIcon,
} from '@mui/icons-material';
import type { Permission, User } from '../../../../../types';
import { useTranslation } from '../../../../../i18n';
import { canAccessNavigationRoute } from '../../../../../navigation/routeRegistry';
import { accessFor, policyAdmits } from '../../../../../navigation/routeAccess';
import { useUserAccessBreakdown } from '../hooks/useRBACQueries';
import type { PageAccessRow } from './pageAccessModel';
import { LogoLoader } from '../../../../../components';
import { errorMessage } from '../../../../../utils/errorMessage';

interface RouteAccessSimulatorProps {
  users: User[];
  rows: PageAccessRow[];
  permissions: Permission[];
  getPageLabel: (row: PageAccessRow) => string;
}

export const RouteAccessSimulator: React.FC<RouteAccessSimulatorProps> = ({
  users,
  rows,
  permissions,
  getPageLabel,
}) => {
  const { t } = useTranslation('admin');
  const [selectedUserId, setSelectedUserId] = useState<string>('');
  const [selectedPermissionName, setSelectedPermissionName] = useState<string>('');
  const [expanded, setExpanded] = useState(false);

  const breakdownQuery = useUserAccessBreakdown(expanded && selectedUserId ? selectedUserId : null);
  const breakdown = breakdownQuery.data;

  const simulatedAccess = useMemo(() => {
    if (!breakdown) return null;
    if (breakdown.is_super_admin) {
      return {
        hasPermission: () => true,
        hasRole: () => true,
        effectivePermNames: new Set(permissions.map((p) => p.name)),
        deniedPermNames: new Set<string>(),
      };
    }
    const effectivePermNames = breakdown.effective_permissions.map((p) => p.name);
    const effectiveRoleNames = [
      ...breakdown.direct_roles.filter((r) => !r.is_expired).map((r) => r.name),
      ...breakdown.teams.flatMap((tm) => tm.roles.map((r) => r.name)),
    ];
    const check = accessFor(effectivePermNames, effectiveRoleNames);
    const deniedPermNames = new Set(breakdown.denied_permissions.map((d) => d.name));
    return {
      ...check,
      effectivePermNames: new Set(effectivePermNames),
      deniedPermNames,
    };
  }, [breakdown, permissions]);

  const permissionCheckResult = useMemo(() => {
    if (!simulatedAccess || !selectedPermissionName) return null;
    const isDenied = simulatedAccess.deniedPermNames.has(selectedPermissionName);
    const isAllowed = !isDenied && simulatedAccess.hasPermission(selectedPermissionName);
    return { isAllowed, isDenied };
  }, [selectedPermissionName, simulatedAccess]);

  const sortedUsers = useMemo(
    () => [...users].sort((a, b) => a.username.localeCompare(b.username)),
    [users],
  );

  const sortedPermissions = useMemo(
    () => [...permissions].sort((a, b) => a.name.localeCompare(b.name)),
    [permissions],
  );

  return (
    <Paper
      variant="outlined"
      sx={{
        p: 2,
        borderRadius: '12px',
        bgcolor: 'var(--hotel-surface-raised)',
        borderColor: 'var(--hotel-border)',
      }}
    >
      <Box
        sx={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 1.5,
          flexWrap: 'wrap',
        }}
      >
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          <SimulateIcon color="primary" />
          <Box>
            <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
              {t('rbac.pageAccess.simulator.title')}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {t('rbac.pageAccess.simulator.subtitle')}
            </Typography>
          </Box>
        </Box>
        <Chip
          clickable
          color={expanded ? 'primary' : 'default'}
          variant={expanded ? 'filled' : 'outlined'}
          label={
            expanded
              ? t('rbac.pageAccess.simulator.hide')
              : t('rbac.pageAccess.simulator.open')
          }
          onClick={() => setExpanded((v) => !v)}
        />
      </Box>

      <Collapse in={expanded} unmountOnExit>
        <Stack spacing={2} sx={{ mt: 2 }}>
          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            <FormControl size="small" sx={{ minWidth: 240, flex: 1 }}>
              <InputLabel id="sim-user-select-label">
                {t('rbac.pageAccess.simulator.selectUser')}
              </InputLabel>
              <Select
                labelId="sim-user-select-label"
                value={selectedUserId}
                label={t('rbac.pageAccess.simulator.selectUser')}
                onChange={(e) => setSelectedUserId(String(e.target.value))}
              >
                {sortedUsers.map((u) => (
                  <MenuItem key={u.id} value={String(u.id)}>
                    {u.full_name ? `${u.full_name} (@${u.username})` : u.username}
                  </MenuItem>
                ))}
              </Select>
            </FormControl>

            <FormControl size="small" sx={{ minWidth: 240, flex: 1 }}>
              <InputLabel id="sim-perm-select-label">
                {t('rbac.pageAccess.simulator.testPermission')}
              </InputLabel>
              <Select
                labelId="sim-perm-select-label"
                value={selectedPermissionName}
                label={t('rbac.pageAccess.simulator.testPermission')}
                onChange={(e) => setSelectedPermissionName(String(e.target.value))}
              >
                <MenuItem value="">{t('rbac.pageAccess.simulator.noneSelected')}</MenuItem>
                {sortedPermissions.map((p) => (
                  <MenuItem key={p.id} value={p.name}>
                    {p.name}
                  </MenuItem>
                ))}
              </Select>
            </FormControl>
          </Stack>

          {selectedUserId && breakdownQuery.isLoading && <LogoLoader variant="inline" />}
          {selectedUserId && breakdownQuery.isError && (
            <Alert severity="error">
              {errorMessage(breakdownQuery.error, t('rbac.users.detail.loadFailed'))}
            </Alert>
          )}

          {breakdown && simulatedAccess && (
            <Stack spacing={1.5}>
              <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap', alignItems: 'center' }}>
                <Chip
                  size="small"
                  color={breakdown.is_active ? 'success' : 'error'}
                  label={
                    breakdown.is_active
                      ? t('status:generic.active')
                      : t('rbac.users.suspended')
                  }
                />
                {breakdown.is_super_admin && (
                  <Chip
                    size="small"
                    color="secondary"
                    label={t('rbac.users.badges.superAdmin')}
                  />
                )}
                <Typography variant="caption" color="text.secondary">
                  {t('rbac.pageAccess.simulator.summaryCounts', {
                    perms: breakdown.effective_permissions.length,
                    denied: breakdown.denied_permissions.length,
                    roles: breakdown.direct_roles.filter((r) => !r.is_expired).length,
                    teams: breakdown.teams.length,
                  })}
                </Typography>
              </Box>

              {permissionCheckResult && (
                <Alert
                  severity={permissionCheckResult.isAllowed ? 'success' : 'error'}
                  icon={permissionCheckResult.isAllowed ? <AllowedIcon /> : <DeniedIcon />}
                >
                  {permissionCheckResult.isAllowed
                    ? t('rbac.pageAccess.simulator.permAllowed', {
                        user: breakdown.username,
                        perm: selectedPermissionName,
                      })
                    : permissionCheckResult.isDenied
                      ? t('rbac.pageAccess.simulator.permExplicitDenied', {
                          user: breakdown.username,
                          perm: selectedPermissionName,
                        })
                      : t('rbac.pageAccess.simulator.permDenied', {
                          user: breakdown.username,
                          perm: selectedPermissionName,
                        })}
                </Alert>
              )}

              <Box
                sx={{
                  display: 'grid',
                  gridTemplateColumns: { xs: '1fr', md: 'repeat(2, minmax(0, 1fr))' },
                  gap: 1,
                  maxHeight: 360,
                  overflowY: 'auto',
                }}
              >
                {rows.map((row) => {
                  const canOpen =
                    breakdown.is_active &&
                    (breakdown.is_super_admin || policyAdmits(row.policy, simulatedAccess));
                  const inMenu =
                    breakdown.is_active &&
                    row.menuRoutes.some(
                      (route) =>
                        breakdown.is_super_admin ||
                        canAccessNavigationRoute(route, {
                          ...simulatedAccess,
                          getRoutePolicy: () => row.policy,
                        }),
                    );
                  return (
                    <Box
                      key={row.policy.route_id}
                      sx={{
                        p: 1.25,
                        borderRadius: '8px',
                        border: '1px solid var(--hotel-border)',
                        bgcolor: 'var(--hotel-surface)',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: 1,
                      }}
                    >
                      <Box sx={{ minWidth: 0 }}>
                        <Typography variant="body2" sx={{ fontWeight: 700 }} noWrap>
                          {getPageLabel(row)}
                        </Typography>
                        <Typography
                          variant="caption"
                          color="text.secondary"
                          sx={{ fontFamily: 'JetBrains Mono, monospace' }}
                        >
                          {row.policy.path}
                        </Typography>
                      </Box>
                      <Box sx={{ display: 'flex', gap: 0.5, flexShrink: 0 }}>
                        <Chip
                          size="small"
                          color={canOpen ? 'success' : 'error'}
                          variant={canOpen ? 'filled' : 'outlined'}
                          label={
                            canOpen
                              ? t('rbac.pageAccess.simulator.allowed')
                              : t('rbac.pageAccess.simulator.denied')
                          }
                        />
                        {row.menuRoutes.length > 0 && (
                          <Chip
                            size="small"
                            color={inMenu ? 'info' : 'default'}
                            variant="outlined"
                            label={
                              inMenu
                                ? t('rbac.pageAccess.simulator.inMenu')
                                : t('rbac.pageAccess.simulator.hidden')
                            }
                          />
                        )}
                      </Box>
                    </Box>
                  );
                })}
              </Box>
            </Stack>
          )}
        </Stack>
      </Collapse>
    </Paper>
  );
};

export default RouteAccessSimulator;
