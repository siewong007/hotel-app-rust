import React, { useMemo, useState } from 'react';
import {
  Alert,
  Autocomplete,
  Box,
  Button,
  Chip,
  CircularProgress,
  Divider,
  Drawer,
  FormControl,
  IconButton,
  InputAdornment,
  InputLabel,
  List,
  ListItem,
  ListItemText,
  MenuItem,
  OutlinedInput,
  Paper,
  Select,
  Stack,
  Tab,
  Tabs,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Add as AddIcon,
  AdminPanelSettings as SuperAdminIcon,
  Block as DenyIcon,
  CheckCircle as AllowIcon,
  Close as CloseIcon,
  Delete as DeleteIcon,
  Groups as TeamIcon,
  Key as PasskeyIcon,
  LockReset as ForcePasswordIcon,
  PhonelinkErase as ResetMfaIcon,
  Search as SearchIcon,
  Security as SecurityIcon,
  Shield as ShieldIcon,
} from '@mui/icons-material';
import { BottomSheet, LogoLoader } from '../../../../../components';
import type { Permission, Role } from '../../../../../types';
import type {
  UserExtended,
  UserPermissionEffect,
  UserPermissionItemInput,
} from '../../../../../api/users.service';
import {
  useAssignRoleToUser,
  useForcePasswordReset,
  useRemoveRoleFromUser,
  useReplaceUserPermissions,
  useReplaceUserRoles,
  useResetUserMfa,
  useUserAccessBreakdown,
} from '../hooks/useRBACQueries';
import { useIsPhone } from '../../../../../hooks/useIsPhone';
import { useTranslation } from '../../../../../i18n';
import { formatHotelDateTime } from '../../../../../utils/date';
import { emitApiNotification } from '../../../../../utils/apiNotifications';
import { errorMessage } from '../../../../../utils/errorMessage';

interface UserDetailDrawerProps {
  user: UserExtended | null;
  roles: Role[];
  permissions: Permission[];
  onClose: () => void;
  onUserUpdated: (user: UserExtended) => void;
  onRolesChanged: () => void;
}

interface DraftPermissionOverride {
  permission_id: number;
  effect: UserPermissionEffect;
  expires_at: string; // local datetime-local string or ''
}

function toLocalDatetimeValue(iso: string | null | undefined): string {
  if (!iso) return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export const UserDetailDrawer: React.FC<UserDetailDrawerProps> = ({
  user,
  roles,
  permissions,
  onClose,
  onUserUpdated,
  onRolesChanged,
}) => {
  const { t, locale } = useTranslation('admin');
  const isPhone = useIsPhone();

  const userKey = String(user?.id ?? '');
  const [tabState, setTabState] = useState<{ userKey: string; value: number }>({
    userKey: '',
    value: 0,
  });
  const activeTab = tabState.userKey === userKey ? tabState.value : 0;
  const setActiveTab = (value: number) => setTabState({ userKey, value });
  const [permSearch, setPermSearch] = useState('');

  // Role assignment state
  const [addRoleId, setAddRoleId] = useState<string>('');
  const [addRoleExpiresAt, setAddRoleExpiresAt] = useState('');
  const [replaceRolesState, setReplaceRolesState] = useState<{ userKey: string; ids: number[] } | null>(
    null,
  );
  const [replaceRolesExpiresAt, setReplaceRolesExpiresAt] = useState('');

  // Direct permission editor state
  const [overridesState, setOverridesState] = useState<{
    userKey: string;
    items: DraftPermissionOverride[];
  } | null>(null);
  const [newPermId, setNewPermId] = useState<number | null>(null);
  const [newPermEffect, setNewPermEffect] = useState<UserPermissionEffect>('allow');
  const [newPermExpiresAt, setNewPermExpiresAt] = useState('');

  // Inline security confirmations
  const [confirmResetMfa, setConfirmResetMfa] = useState(false);
  const [confirmForcePwd, setConfirmForcePwd] = useState(false);

  const breakdownQuery = useUserAccessBreakdown(user?.id);
  const assignRoleMutation = useAssignRoleToUser();
  const removeRoleMutation = useRemoveRoleFromUser();
  const replaceRolesMutation = useReplaceUserRoles();
  const replacePermissionsMutation = useReplaceUserPermissions();
  const resetMfaMutation = useResetUserMfa();
  const forcePwdMutation = useForcePasswordReset();

  const breakdown = breakdownQuery.data;

  const baseOverrides = useMemo<DraftPermissionOverride[]>(() => {
    if (!breakdown) return [];
    return breakdown.user_permissions.map((up) => ({
      permission_id: up.permission_id,
      effect: up.effect,
      expires_at: toLocalDatetimeValue(up.expires_at),
    }));
  }, [breakdown]);

  const overridesDirty = overridesState !== null && overridesState.userKey === userKey;
  const draftOverrides = useMemo(
    () => (overridesDirty ? overridesState.items : baseOverrides),
    [baseOverrides, overridesDirty, overridesState],
  );

  const updateDraftOverrides = (
    updater: (prev: DraftPermissionOverride[]) => DraftPermissionOverride[],
  ) => {
    setOverridesState((prev) => {
      const base = prev && prev.userKey === userKey ? prev.items : baseOverrides;
      return { userKey, items: updater(base) };
    });
  };

  const replaceRoleIds = useMemo(() => {
    if (replaceRolesState && replaceRolesState.userKey === userKey) {
      return replaceRolesState.ids;
    }
    return breakdown?.direct_roles.map((r) => r.role_id) ?? [];
  }, [breakdown?.direct_roles, replaceRolesState, userKey]);

  const setReplaceRoleIds = (ids: number[]) => {
    setReplaceRolesState({ userKey, ids });
  };

  const permissionById = useMemo(
    () => new Map(permissions.map((p) => [p.id, p])),
    [permissions],
  );

  const availablePermissionsForOverride = useMemo(() => {
    const used = new Set(draftOverrides.map((d) => d.permission_id));
    return permissions.filter((p) => !used.has(p.id));
  }, [permissions, draftOverrides]);

  const filteredEffectivePermissions = useMemo(() => {
    const list = breakdown?.effective_permissions ?? [];
    const q = permSearch.trim().toLowerCase();
    if (!q) return list;
    return list.filter(
      (p) =>
        p.name.toLowerCase().includes(q) ||
        p.resource.toLowerCase().includes(q) ||
        (p.description ?? '').toLowerCase().includes(q),
    );
  }, [breakdown?.effective_permissions, permSearch]);

  const handleAssignSingleRole = async () => {
    if (!user || !addRoleId) return;
    try {
      await assignRoleMutation.mutateAsync({
        user_id: String(user.id),
        role_id: Number(addRoleId),
        expires_at: addRoleExpiresAt ? new Date(addRoleExpiresAt).toISOString() : null,
      });
      setAddRoleId('');
      setAddRoleExpiresAt('');
      onRolesChanged();
      emitApiNotification({ message: t('rbac.users.detail.roleAssigned'), severity: 'success' });
    } catch (err) {
      emitApiNotification({
        message: errorMessage(err, t('rbac.users.detail.roleAssignFailed')),
        severity: 'error',
      });
    }
  };

  const handleRemoveDirectRole = async (roleId: number) => {
    if (!user) return;
    try {
      await removeRoleMutation.mutateAsync({ userId: user.id, roleId });
      onRolesChanged();
      emitApiNotification({ message: t('rbac.users.detail.roleRemoved'), severity: 'success' });
    } catch (err) {
      emitApiNotification({
        message: errorMessage(err, t('rbac.users.detail.roleRemoveFailed')),
        severity: 'error',
      });
    }
  };

  const handleReplaceRolesWithExpiry = async () => {
    if (!user) return;
    try {
      await replaceRolesMutation.mutateAsync({
        userId: String(user.id),
        input: {
          role_ids: replaceRoleIds,
          expires_at: replaceRolesExpiresAt ? new Date(replaceRolesExpiresAt).toISOString() : null,
        },
      });
      onRolesChanged();
      emitApiNotification({ message: t('rbac.toast.userRolesUpdated'), severity: 'success' });
    } catch (err) {
      emitApiNotification({
        message: errorMessage(err, t('rbac.errors.saveUser')),
        severity: 'error',
      });
    }
  };

  const handleAddDraftOverride = () => {
    if (newPermId == null) return;
    updateDraftOverrides((prev) => [
      ...prev,
      {
        permission_id: newPermId,
        effect: newPermEffect,
        expires_at: newPermExpiresAt,
      },
    ]);
    setNewPermId(null);
    setNewPermEffect('allow');
    setNewPermExpiresAt('');
  };

  const handleSaveDirectPermissions = async () => {
    if (!user) return;
    const payload: UserPermissionItemInput[] = draftOverrides.map((d) => ({
      permission_id: d.permission_id,
      effect: d.effect,
      expires_at: d.expires_at ? new Date(d.expires_at).toISOString() : null,
    }));
    try {
      await replacePermissionsMutation.mutateAsync({
        userId: user.id,
        permissions: payload,
      });
      setOverridesState(null);
      emitApiNotification({
        message: t('rbac.users.detail.permissionsSaved'),
        severity: 'success',
      });
    } catch (err) {
      emitApiNotification({
        message: errorMessage(err, t('rbac.users.detail.permissionsSaveFailed')),
        severity: 'error',
      });
    }
  };

  const handleResetMfa = async () => {
    if (!user) return;
    try {
      const updated = await resetMfaMutation.mutateAsync(user.id);
      onUserUpdated(updated);
      setConfirmResetMfa(false);
      emitApiNotification({
        message: t('rbac.users.detail.mfaResetSuccess', { name: user.username }),
        severity: 'success',
      });
    } catch (err) {
      emitApiNotification({
        message: errorMessage(err, t('rbac.users.detail.mfaResetFailed')),
        severity: 'error',
      });
    }
  };

  const handleForcePasswordReset = async () => {
    if (!user) return;
    try {
      const updated = await forcePwdMutation.mutateAsync(user.id);
      onUserUpdated(updated);
      setConfirmForcePwd(false);
      emitApiNotification({
        message: t('rbac.users.detail.forcePasswordSuccess', { name: user.username }),
        severity: 'success',
      });
    } catch (err) {
      emitApiNotification({
        message: errorMessage(err, t('rbac.users.detail.forcePasswordFailed')),
        severity: 'error',
      });
    }
  };

  const sourceBadgeLabel = (sourceType: string, sourceName: string | null, roleName: string | null) => {
    if (sourceType === 'team') {
      return t('rbac.users.detail.sourceTeam', {
        team: sourceName ?? '-',
        role: roleName ?? '-',
      });
    }
    if (sourceType === 'direct_allow') {
      return t('rbac.users.detail.sourceDirectAllow');
    }
    if (sourceType === 'manage_wildcard') {
      return t('rbac.users.detail.sourceWildcard', { name: sourceName ?? '*' });
    }
    return t('rbac.users.detail.sourceRole', { role: sourceName ?? '-' });
  };

  const body = (
    <Box sx={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
      {user && (
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
          <Typography variant="body2" sx={{ color: 'text.secondary' }}>
            {user.full_name ? `${user.full_name} · ` : ''}
            {user.email}
          </Typography>
          {(breakdown?.is_super_admin ?? user.is_super_admin) && (
            <Chip
              size="small"
              color="secondary"
              icon={<SuperAdminIcon sx={{ fontSize: 14 }} />}
              label={t('rbac.users.badges.superAdmin')}
            />
          )}
          <Chip
            size="small"
            color={(breakdown?.is_active ?? user.is_active) ? 'success' : 'default'}
            label={
              (breakdown?.is_active ?? user.is_active)
                ? t('status:generic.active')
                : t('rbac.users.suspended')
            }
          />
          {(breakdown?.security_posture.is_locked ?? user.is_locked) && (
            <Chip size="small" color="warning" label={t('rbac.users.locked')} />
          )}
        </Box>
      )}

      {breakdownQuery.isLoading ? (
        <LogoLoader variant="inline" />
      ) : breakdownQuery.isError ? (
        <Alert severity="error">
          {errorMessage(breakdownQuery.error, t('rbac.users.detail.loadFailed'))}
        </Alert>
      ) : breakdown ? (
        <>
          <Tabs
            value={activeTab}
            onChange={(_e, next) => setActiveTab(next)}
            variant="scrollable"
            scrollButtons="auto"
            sx={{ borderBottom: '1px solid var(--hotel-border)' }}
          >
            <Tab label={t('rbac.users.detail.tabSecurity')} />
            <Tab label={t('rbac.users.detail.tabRolesTeams')} />
            <Tab
              label={t('rbac.users.detail.tabDirectPerms', {
                count: breakdown.user_permissions.length,
              })}
            />
            <Tab
              label={t('rbac.users.detail.tabEffective', {
                count: breakdown.effective_permissions.length,
              })}
            />
          </Tabs>

          {/* Tab 0: Security Posture & Actions */}
          {activeTab === 0 && (
            <Stack spacing={2}>
              <Paper variant="outlined" sx={{ p: 2, borderRadius: 2 }}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1.5 }}>
                  {t('rbac.users.detail.securityPosture')}
                </Typography>
                <Box
                  sx={{
                    display: 'grid',
                    gridTemplateColumns: { xs: '1fr', sm: '1fr 1fr' },
                    gap: 1.5,
                  }}
                >
                  <Box>
                    <Typography variant="caption" color="text.secondary">
                      {t('rbac.users.detail.twoFactor')}
                    </Typography>
                    <Box sx={{ mt: 0.25 }}>
                      <Chip
                        size="small"
                        color={breakdown.security_posture.two_factor_enabled ? 'success' : 'warning'}
                        label={
                          breakdown.security_posture.two_factor_enabled
                            ? t('rbac.users.badges.mfaEnabled')
                            : t('rbac.users.badges.mfaPending')
                        }
                      />
                    </Box>
                  </Box>
                  <Box>
                    <Typography variant="caption" color="text.secondary">
                      {t('rbac.users.detail.passkeys')}
                    </Typography>
                    <Box sx={{ mt: 0.25, display: 'flex', alignItems: 'center', gap: 0.5 }}>
                      <PasskeyIcon fontSize="small" color="action" />
                      <Typography variant="body2" sx={{ fontWeight: 600 }}>
                        {t('rbac.users.badges.passkeyCount', {
                          count: breakdown.security_posture.passkey_count,
                        })}
                      </Typography>
                    </Box>
                  </Box>
                  <Box>
                    <Typography variant="caption" color="text.secondary">
                      {t('rbac.users.detail.lastLogin')}
                    </Typography>
                    <Typography variant="body2">
                      {breakdown.security_posture.last_login_at
                        ? formatHotelDateTime(breakdown.security_posture.last_login_at, '-', locale)
                        : t('rbac.users.neverLoggedIn')}
                    </Typography>
                  </Box>
                  <Box>
                    <Typography variant="caption" color="text.secondary">
                      {t('rbac.users.detail.activeSessions')}
                    </Typography>
                    <Typography variant="body2" sx={{ fontWeight: 600 }}>
                      {breakdown.security_posture.active_session_count}
                    </Typography>
                  </Box>
                  <Box>
                    <Typography variant="caption" color="text.secondary">
                      {t('rbac.users.detail.failedLogins')}
                    </Typography>
                    <Typography variant="body2">
                      {breakdown.security_posture.failed_login_attempts}
                      {breakdown.security_posture.locked_until
                        ? ` · ${t('rbac.users.detail.lockedUntil', {
                            date: formatHotelDateTime(
                              breakdown.security_posture.locked_until,
                              '-',
                              locale,
                            ),
                          })}`
                        : ''}
                    </Typography>
                  </Box>
                  <Box>
                    <Typography variant="caption" color="text.secondary">
                      {t('rbac.users.detail.passwordStatus')}
                    </Typography>
                    <Typography variant="body2">
                      {breakdown.security_posture.must_change_password
                        ? t('rbac.users.badges.mustChangePassword')
                        : breakdown.security_posture.password_changed_at
                          ? formatHotelDateTime(
                              breakdown.security_posture.password_changed_at,
                              '-',
                              locale,
                            )
                          : '-'}
                    </Typography>
                  </Box>
                </Box>
              </Paper>

              <Paper variant="outlined" sx={{ p: 2, borderRadius: 2 }}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1.5 }}>
                  {t('rbac.users.detail.securityActions')}
                </Typography>
                <Stack spacing={1.5}>
                  <Box
                    sx={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 1.5,
                      flexWrap: 'wrap',
                    }}
                  >
                    <Box sx={{ minWidth: 0, flex: 1 }}>
                      <Typography variant="body2" sx={{ fontWeight: 600 }}>
                        {t('rbac.users.detail.resetMfaTitle')}
                      </Typography>
                      <Typography variant="caption" color="text.secondary">
                        {t('rbac.users.detail.resetMfaHelp')}
                      </Typography>
                    </Box>
                    {confirmResetMfa ? (
                      <Stack direction="row" spacing={1}>
                        <Button
                          size="small"
                          onClick={() => setConfirmResetMfa(false)}
                          disabled={resetMfaMutation.isPending}
                        >
                          {t('common:actions.cancel')}
                        </Button>
                        <Button
                          size="small"
                          color="error"
                          variant="contained"
                          onClick={handleResetMfa}
                          disabled={resetMfaMutation.isPending}
                          startIcon={
                            resetMfaMutation.isPending ? <CircularProgress size={14} /> : <ResetMfaIcon />
                          }
                        >
                          {t('rbac.users.detail.confirmResetMfa')}
                        </Button>
                      </Stack>
                    ) : (
                      <Button
                        size="small"
                        color="warning"
                        variant="outlined"
                        startIcon={<ResetMfaIcon />}
                        onClick={() => setConfirmResetMfa(true)}
                      >
                        {t('rbac.users.detail.resetMfaBtn')}
                      </Button>
                    )}
                  </Box>

                  <Divider />

                  <Box
                    sx={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 1.5,
                      flexWrap: 'wrap',
                    }}
                  >
                    <Box sx={{ minWidth: 0, flex: 1 }}>
                      <Typography variant="body2" sx={{ fontWeight: 600 }}>
                        {t('rbac.users.detail.forcePasswordTitle')}
                      </Typography>
                      <Typography variant="caption" color="text.secondary">
                        {t('rbac.users.detail.forcePasswordHelp')}
                      </Typography>
                    </Box>
                    {confirmForcePwd ? (
                      <Stack direction="row" spacing={1}>
                        <Button
                          size="small"
                          onClick={() => setConfirmForcePwd(false)}
                          disabled={forcePwdMutation.isPending}
                        >
                          {t('common:actions.cancel')}
                        </Button>
                        <Button
                          size="small"
                          color="error"
                          variant="contained"
                          onClick={handleForcePasswordReset}
                          disabled={forcePwdMutation.isPending}
                          startIcon={
                            forcePwdMutation.isPending ? (
                              <CircularProgress size={14} />
                            ) : (
                              <ForcePasswordIcon />
                            )
                          }
                        >
                          {t('rbac.users.detail.confirmForcePassword')}
                        </Button>
                      </Stack>
                    ) : (
                      <Button
                        size="small"
                        color="warning"
                        variant="outlined"
                        startIcon={<ForcePasswordIcon />}
                        onClick={() => setConfirmForcePwd(true)}
                      >
                        {t('rbac.users.detail.forcePasswordBtn')}
                      </Button>
                    )}
                  </Box>
                </Stack>
              </Paper>
            </Stack>
          )}

          {/* Tab 1: Roles & Teams */}
          {activeTab === 1 && (
            <Stack spacing={2}>
              {/* Assign single role with optional expiry */}
              <Paper variant="outlined" sx={{ p: 2, borderRadius: 2 }}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1.5 }}>
                  {t('rbac.users.detail.assignRoleWithExpiry')}
                </Typography>
                <Stack spacing={1.25}>
                  <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.25}>
                    <FormControl size="small" sx={{ flex: 1 }}>
                      <InputLabel id="user-detail-add-role-label">{t('rbac.roles')}</InputLabel>
                      <Select
                        labelId="user-detail-add-role-label"
                        value={addRoleId}
                        label={t('rbac.roles')}
                        onChange={(e) => setAddRoleId(String(e.target.value))}
                      >
                        {roles.map((r) => (
                          <MenuItem key={r.id} value={String(r.id)}>
                            {r.name}
                          </MenuItem>
                        ))}
                      </Select>
                    </FormControl>
                    <TextField
                      size="small"
                      type="datetime-local"
                      label={t('rbac.users.detail.expiresAtOptional')}
                      value={addRoleExpiresAt}
                      onChange={(e) => setAddRoleExpiresAt(e.target.value)}
                      slotProps={{ inputLabel: { shrink: true } }}
                      sx={{ flex: 1 }}
                    />
                  </Stack>
                  <Box sx={{ display: 'flex', justifyContent: 'flex-end' }}>
                    <Button
                      size="small"
                      variant="contained"
                      startIcon={
                        assignRoleMutation.isPending ? <CircularProgress size={14} /> : <AddIcon />
                      }
                      disabled={!addRoleId || assignRoleMutation.isPending}
                      onClick={handleAssignSingleRole}
                    >
                      {t('rbac.users.detail.assignRoleBtn')}
                    </Button>
                  </Box>
                </Stack>
              </Paper>

              {/* Current direct roles */}
              <Paper variant="outlined" sx={{ p: 2, borderRadius: 2 }}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1 }}>
                  {t('rbac.users.detail.directRolesHeading', {
                    count: breakdown.direct_roles.length,
                  })}
                </Typography>
                {breakdown.direct_roles.length === 0 ? (
                  <Typography variant="body2" color="text.secondary">
                    {t('rbac.users.noRoles')}
                  </Typography>
                ) : (
                  <List disablePadding>
                    {breakdown.direct_roles.map((r) => (
                      <ListItem
                        key={r.role_id}
                        divider
                        secondaryAction={
                          <Tooltip title={t('rbac.users.detail.removeRole')}>
                            <IconButton
                              edge="end"
                              size="small"
                              color="error"
                              aria-label={t('rbac.users.detail.removeRoleNamed', { name: r.name })}
                              onClick={() => handleRemoveDirectRole(r.role_id)}
                              disabled={removeRoleMutation.isPending}
                            >
                              <DeleteIcon fontSize="small" />
                            </IconButton>
                          </Tooltip>
                        }
                      >
                        <ListItemText
                          primary={
                            <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
                              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                                {r.display_name || r.name}
                              </Typography>
                              <Chip size="small" label={r.name} variant="outlined" />
                              {r.is_expired && (
                                <Chip
                                  size="small"
                                  color="error"
                                  label={t('rbac.users.detail.expired')}
                                />
                              )}
                            </Box>
                          }
                          secondary={
                            r.expires_at
                              ? t('rbac.teams.expiresOn', {
                                  date: formatHotelDateTime(r.expires_at, '-', locale),
                                })
                              : t('rbac.users.detail.permanent')
                          }
                        />
                      </ListItem>
                    ))}
                  </List>
                )}

                <Divider sx={{ my: 1.5 }} />
                <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 1 }}>
                  {t('rbac.users.detail.replaceRolesLabel')}
                </Typography>
                <Stack spacing={1.25}>
                  <FormControl fullWidth size="small">
                    <InputLabel id="user-detail-replace-roles-label">{t('rbac.roles')}</InputLabel>
                    <Select
                      labelId="user-detail-replace-roles-label"
                      multiple
                      value={replaceRoleIds}
                      onChange={(e) => {
                        const val = e.target.value;
                        setReplaceRoleIds(Array.isArray(val) ? val.map(Number) : []);
                      }}
                      input={<OutlinedInput label={t('rbac.roles')} />}
                      renderValue={(selected) =>
                        roles
                          .filter((r) => selected.includes(r.id))
                          .map((r) => r.name)
                          .join(', ')
                      }
                    >
                      {roles.map((r) => (
                        <MenuItem key={r.id} value={r.id}>
                          {r.name}
                        </MenuItem>
                      ))}
                    </Select>
                  </FormControl>
                  <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.25} sx={{ alignItems: { sm: 'center' } }}>
                    <TextField
                      size="small"
                      type="datetime-local"
                      label={t('rbac.users.detail.expiresAtOptional')}
                      value={replaceRolesExpiresAt}
                      onChange={(e) => setReplaceRolesExpiresAt(e.target.value)}
                      slotProps={{ inputLabel: { shrink: true } }}
                      sx={{ flex: 1 }}
                    />
                    <Button
                      size="small"
                      variant="outlined"
                      onClick={handleReplaceRolesWithExpiry}
                      disabled={replaceRolesMutation.isPending}
                    >
                      {t('rbac.users.detail.replaceRolesBtn')}
                    </Button>
                  </Stack>
                </Stack>
              </Paper>

              {/* Team memberships & conferred roles */}
              <Paper variant="outlined" sx={{ p: 2, borderRadius: 2 }}>
                <Typography
                  variant="subtitle2"
                  sx={{ fontWeight: 700, mb: 1, display: 'flex', alignItems: 'center', gap: 0.75 }}
                >
                  <TeamIcon fontSize="small" color="primary" />
                  {t('rbac.users.detail.teamsHeading', { count: breakdown.teams.length })}
                </Typography>
                {breakdown.teams.length === 0 ? (
                  <Typography variant="body2" color="text.secondary">
                    {t('rbac.users.detail.noTeams')}
                  </Typography>
                ) : (
                  <Stack spacing={1}>
                    {breakdown.teams.map((tm) => (
                      <Box
                        key={tm.team_id}
                        sx={{
                          p: 1.25,
                          borderRadius: 1.5,
                          border: '1px solid var(--hotel-border)',
                          bgcolor: 'var(--hotel-surface-raised)',
                        }}
                      >
                        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
                          <Typography variant="body2" sx={{ fontWeight: 700 }}>
                            {tm.name}
                          </Typography>
                          <Chip size="small" label={tm.code} variant="outlined" />
                          {tm.is_lead && (
                            <Chip size="small" color="primary" label={t('rbac.teams.leadBadge')} />
                          )}
                          {tm.expires_at && (
                            <Typography variant="caption" color="text.secondary">
                              {t('rbac.teams.expiresOn', {
                                date: formatHotelDateTime(tm.expires_at, '-', locale),
                              })}
                            </Typography>
                          )}
                        </Box>
                        <Box sx={{ display: 'flex', gap: 0.5, flexWrap: 'wrap', mt: 0.75 }}>
                          {tm.roles.map((tr) => (
                            <Chip
                              key={tr.role_id}
                              size="small"
                              icon={<SecurityIcon sx={{ fontSize: 13 }} />}
                              label={tr.display_name || tr.name}
                              color="info"
                              variant="outlined"
                            />
                          ))}
                        </Box>
                      </Box>
                    ))}
                  </Stack>
                )}
              </Paper>
            </Stack>
          )}

          {/* Tab 2: Direct Per-User Permissions Editor */}
          {activeTab === 2 && (
            <Stack spacing={2}>
              <Alert severity="info">{t('rbac.users.detail.directPermsNote')}</Alert>

              {/* Add override row */}
              <Paper variant="outlined" sx={{ p: 2, borderRadius: 2 }}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 1.5 }}>
                  {t('rbac.users.detail.addDirectPerm')}
                </Typography>
                <Stack spacing={1.25}>
                  <Autocomplete
                    size="small"
                    options={availablePermissionsForOverride}
                    value={newPermId != null ? (permissionById.get(newPermId) ?? null) : null}
                    onChange={(_e, val) => setNewPermId(val ? val.id : null)}
                    getOptionLabel={(option) => option.name}
                    renderOption={(props, option) => {
                      const { key, ...rest } = props;
                      return (
                        <li key={key} {...rest}>
                          <Box>
                            <Typography variant="body2" sx={{ fontFamily: 'JetBrains Mono, monospace', fontWeight: 600 }}>
                              {option.name}
                            </Typography>
                            {option.description && (
                              <Typography variant="caption" color="text.secondary">
                                {option.description}
                              </Typography>
                            )}
                          </Box>
                        </li>
                      );
                    }}
                    renderInput={(params) => (
                      <TextField {...params} label={t('rbac.users.detail.selectPermission')} />
                    )}
                  />
                  <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.25}>
                    <FormControl size="small" sx={{ minWidth: 140 }}>
                      <InputLabel id="new-perm-effect-label">{t('rbac.users.detail.effect')}</InputLabel>
                      <Select
                        labelId="new-perm-effect-label"
                        value={newPermEffect}
                        label={t('rbac.users.detail.effect')}
                        onChange={(e) => setNewPermEffect(e.target.value as UserPermissionEffect)}
                      >
                        <MenuItem value="allow">{t('rbac.users.detail.effectAllow')}</MenuItem>
                        <MenuItem value="deny">{t('rbac.users.detail.effectDeny')}</MenuItem>
                      </Select>
                    </FormControl>
                    <TextField
                      size="small"
                      type="datetime-local"
                      label={t('rbac.users.detail.expiresAtOptional')}
                      value={newPermExpiresAt}
                      onChange={(e) => setNewPermExpiresAt(e.target.value)}
                      slotProps={{ inputLabel: { shrink: true } }}
                      sx={{ flex: 1 }}
                    />
                    <Button
                      variant="outlined"
                      startIcon={<AddIcon />}
                      disabled={newPermId == null}
                      onClick={handleAddDraftOverride}
                    >
                      {t('common:actions.add')}
                    </Button>
                  </Stack>
                </Stack>
              </Paper>

              {/* Current overrides list */}
              <Paper variant="outlined" sx={{ p: 2, borderRadius: 2 }}>
                <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 1.5 }}>
                  <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                    {t('rbac.users.detail.currentOverrides', { count: draftOverrides.length })}
                  </Typography>
                  <Button
                    size="small"
                    variant="contained"
                    disabled={!overridesDirty || replacePermissionsMutation.isPending}
                    onClick={handleSaveDirectPermissions}
                    startIcon={
                      replacePermissionsMutation.isPending ? <CircularProgress size={14} /> : null
                    }
                  >
                    {t('rbac.users.detail.saveDirectPerms')}
                  </Button>
                </Box>
                {draftOverrides.length === 0 ? (
                  <Typography variant="body2" color="text.secondary" sx={{ py: 1 }}>
                    {t('rbac.users.detail.noDirectPerms')}
                  </Typography>
                ) : (
                  <Stack spacing={1}>
                    {draftOverrides.map((ov) => {
                      const perm = permissionById.get(ov.permission_id);
                      const detail = breakdown.user_permissions.find(
                        (up) => up.permission_id === ov.permission_id,
                      );
                      const permName = perm?.name ?? detail?.permission_name ?? `#${ov.permission_id}`;
                      return (
                        <Box
                          key={ov.permission_id}
                          sx={{
                            p: 1.25,
                            borderRadius: 1.5,
                            border: '1px solid var(--hotel-border)',
                            display: 'flex',
                            flexDirection: { xs: 'column', sm: 'row' },
                            alignItems: { sm: 'center' },
                            gap: 1,
                          }}
                        >
                          <Box sx={{ flex: 1, minWidth: 0 }}>
                            <Typography
                              variant="body2"
                              sx={{ fontFamily: 'JetBrains Mono, monospace', fontWeight: 700 }}
                            >
                              {permName}
                            </Typography>
                            {(perm?.description || detail?.description) && (
                              <Typography variant="caption" color="text.secondary">
                                {perm?.description || detail?.description}
                              </Typography>
                            )}
                          </Box>
                          <FormControl size="small" sx={{ minWidth: 110 }}>
                            <Select
                              value={ov.effect}
                              aria-label={t('rbac.users.detail.effectFor', { name: permName })}
                              onChange={(e) => {
                                const effect = e.target.value as UserPermissionEffect;
                                updateDraftOverrides((prev) =>
                                  prev.map((item) =>
                                    item.permission_id === ov.permission_id
                                      ? { ...item, effect }
                                      : item,
                                  ),
                                );
                              }}
                            >
                              <MenuItem value="allow">{t('rbac.users.detail.effectAllow')}</MenuItem>
                              <MenuItem value="deny">{t('rbac.users.detail.effectDeny')}</MenuItem>
                            </Select>
                          </FormControl>
                          <TextField
                            size="small"
                            type="datetime-local"
                            aria-label={t('rbac.users.detail.expiryFor', { name: permName })}
                            value={ov.expires_at}
                            onChange={(e) => {
                              const expires_at = e.target.value;
                              updateDraftOverrides((prev) =>
                                prev.map((item) =>
                                  item.permission_id === ov.permission_id
                                    ? { ...item, expires_at }
                                    : item,
                                ),
                              );
                            }}
                            sx={{ width: { xs: '100%', sm: 200 } }}
                          />
                          <IconButton
                            size="small"
                            color="error"
                            aria-label={t('rbac.users.detail.removeOverride', { name: permName })}
                            onClick={() => {
                              updateDraftOverrides((prev) =>
                                prev.filter((item) => item.permission_id !== ov.permission_id),
                              );
                            }}
                          >
                            <DeleteIcon fontSize="small" />
                          </IconButton>
                        </Box>
                      );
                    })}
                  </Stack>
                )}
              </Paper>
            </Stack>
          )}

          {/* Tab 3: Effective Permission Inspector */}
          {activeTab === 3 && (
            <Stack spacing={2}>
              {breakdown.denied_permissions.length > 0 && (
                <Alert severity="warning" icon={<DenyIcon />}>
                  <Typography variant="subtitle2" sx={{ fontWeight: 700, mb: 0.5 }}>
                    {t('rbac.users.detail.deniedHeading', {
                      count: breakdown.denied_permissions.length,
                    })}
                  </Typography>
                  <Box sx={{ display: 'flex', gap: 0.75, flexWrap: 'wrap' }}>
                    {breakdown.denied_permissions.map((dp) => (
                      <Chip
                        key={dp.permission_id}
                        size="small"
                        color="error"
                        variant="outlined"
                        label={
                          dp.expires_at
                            ? `${dp.name} (${formatHotelDateTime(dp.expires_at, '-', locale)})`
                            : dp.name
                        }
                      />
                    ))}
                  </Box>
                </Alert>
              )}

              <TextField
                size="small"
                value={permSearch}
                onChange={(e) => setPermSearch(e.target.value)}
                placeholder={t('rbac.users.detail.searchEffectivePlaceholder')}
                slotProps={{
                  input: {
                    startAdornment: (
                      <InputAdornment position="start">
                        <SearchIcon fontSize="small" color="action" />
                      </InputAdornment>
                    ),
                  },
                }}
              />

              {filteredEffectivePermissions.length === 0 ? (
                <Typography variant="body2" color="text.secondary" sx={{ textAlign: 'center', py: 2 }}>
                  {t('rbac.noPermsMatch')}
                </Typography>
              ) : (
                <List disablePadding>
                  {filteredEffectivePermissions.map((ep) => (
                    <ListItem key={ep.permission_id} divider alignItems="flex-start">
                      <ListItemText
                        primary={
                          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
                            <AllowIcon sx={{ fontSize: 16, color: 'var(--hotel-success)' }} />
                            <Typography
                              variant="body2"
                              sx={{ fontFamily: 'JetBrains Mono, monospace', fontWeight: 700 }}
                            >
                              {ep.name}
                            </Typography>
                          </Box>
                        }
                        secondary={
                          <Box sx={{ mt: 0.5 }}>
                            {ep.description && (
                              <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 0.5 }}>
                                {ep.description}
                              </Typography>
                            )}
                            <Box sx={{ display: 'flex', gap: 0.5, flexWrap: 'wrap' }}>
                              {ep.sources.map((src, idx) => (
                                <Chip
                                  key={`${ep.permission_id}-${src.source_type}-${idx}`}
                                  size="small"
                                  variant="outlined"
                                  color={
                                    src.source_type === 'direct_allow'
                                      ? 'success'
                                      : src.source_type === 'team'
                                        ? 'info'
                                        : src.source_type === 'manage_wildcard'
                                          ? 'secondary'
                                          : 'default'
                                  }
                                  label={sourceBadgeLabel(
                                    src.source_type,
                                    src.source_name,
                                    src.role_name,
                                  )}
                                />
                              ))}
                            </Box>
                          </Box>
                        }
                      />
                    </ListItem>
                  ))}
                </List>
              )}
            </Stack>
          )}
        </>
      ) : null}
    </Box>
  );

  const title = user
    ? t('rbac.users.detail.title', { name: user.username })
    : t('rbac.users.detail.titleFallback');

  if (isPhone) {
    return (
      <BottomSheet open={!!user} onClose={onClose} title={title}>
        {body}
      </BottomSheet>
    );
  }

  return (
    <Drawer
      anchor="right"
      open={!!user}
      onClose={onClose}
      slotProps={{ paper: { sx: { width: { sm: 680 }, maxWidth: '100vw', p: 3 } } }}
    >
      <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 2 }}>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          <ShieldIcon color="primary" />
          <Typography variant="h6" sx={{ fontWeight: 700 }}>
            {title}
          </Typography>
        </Box>
        <IconButton aria-label={t('common:actions.close')} onClick={onClose} size="small">
          <CloseIcon fontSize="small" />
        </IconButton>
      </Box>
      {body}
    </Drawer>
  );
};

export default UserDetailDrawer;
