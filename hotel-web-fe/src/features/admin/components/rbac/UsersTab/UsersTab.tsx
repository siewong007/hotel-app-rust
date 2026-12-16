import React, { useCallback, useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Checkbox,
  Chip,
  CircularProgress,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Drawer,
  FormControl,
  FormControlLabel,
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
  Switch,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  AdminPanelSettings as SuperAdminIcon,
  Block as SuspendIcon,
  CheckCircle as ReactivateIcon,
  Close as CloseIcon,
  ContentCopy as CopyIcon,
  Delete as DeleteIcon,
  Devices as SessionsIcon,
  Edit as EditIcon,
  Email as InviteIcon,
  Groups as TeamIcon,
  Key as PasskeyIcon,
  LockOpen as UnlockIcon,
  MarkEmailRead as ResendInviteIcon,
  PersonAdd as PersonAddIcon,
  Search as SearchIcon,
  Security as SecurityIcon,
  Shield as InspectAccessIcon,
  VerifiedUser as MfaIcon,
  Visibility as VisibilityIcon,
  VisibilityOff as VisibilityOffIcon,
} from '@mui/icons-material';
import type { SortingState } from '@tanstack/react-table';
import { BottomSheet, DataTable, LogoLoader, type ColumnDef, type SortPreset } from '../../../../../components';
import { useUrlSort } from '../../../../../hooks/useUrlSort';
import type { Permission, Role, User } from '../../../../../types';
import type {
  BulkUserOpResult,
  CreateRbacUserInput,
  InviteUserResponse,
  UpdateRbacUserInput,
  UserExtended,
} from '../../../../../api/users.service';
import { ROLE_COLORS } from '../constants';
import * as rbacQueries from '../hooks/useRBACQueries';
import { UserDetailDrawer } from './UserDetailDrawer';
import { emitApiNotification } from '../../../../../utils/apiNotifications';
import { errorMessage } from '../../../../../utils/errorMessage';
import { useIsPhone } from '../../../../../hooks/useIsPhone';
import { useTranslation } from '../../../../../i18n';
import { formatHotelDate, formatHotelDateTime } from '../../../../../utils/date';

interface UserWithRoles extends UserExtended {
  roles?: Role[];
}

type StatusFilterValue = 'all' | 'active' | 'suspended' | 'locked' | 'mfa_pending';

interface UsersTabProps {
  users: UserWithRoles[];
  roles: Role[];
  permissions?: Permission[];
  loading: boolean;
  onUserCreated: (user: User) => void;
  onUserUpdated: (user: User) => void;
  onUserDeleted: (userId: string) => void;
  onRolesAssigned: (userId: string, roleIds: number[]) => void;
  onRefresh?: () => void;
}

interface UserFormData {
  username: string;
  email: string;
  full_name: string;
  phone: string;
  password: string;
  confirmPassword: string;
  is_active: boolean;
  role_ids: number[];
}

const USERS_SORT_ALLOWED = [
  'username',
  'full_name',
  'email',
  'last_login_at',
  'created_at',
  'status',
] as const;

const DEFAULT_USERS_SORT: SortingState = [{ id: 'username', desc: false }];

const initialFormData: UserFormData = {
  username: '',
  email: '',
  full_name: '',
  phone: '',
  password: '',
  confirmPassword: '',
  is_active: true,
  role_ids: [],
};

export const UsersTab: React.FC<UsersTabProps> = ({
  users,
  roles,
  permissions = [],
  loading,
  onUserCreated,
  onUserUpdated,
  onUserDeleted,
  onRolesAssigned,
  onRefresh,
}) => {
  const { t, locale } = useTranslation('admin');
  const isPhone = useIsPhone();
  const { sorting, setSorting } = useUrlSort({
    allowed: USERS_SORT_ALLOWED,
    defaultSort: DEFAULT_USERS_SORT,
  });
  const [dialogOpen, setDialogOpen] = useState(false);
  const [deleteDialogOpen, setDeleteDialogOpen] = useState(false);
  const [inviteDialogOpen, setInviteDialogOpen] = useState(false);
  const [inviteResult, setInviteResult] = useState<InviteUserResponse | null>(null);
  const [inviteForm, setInviteForm] = useState<{
    username: string;
    email: string;
    full_name: string;
    phone: string;
    role_ids: number[];
  }>({ username: '', email: '', full_name: '', phone: '', role_ids: [] });
  const [inviteError, setInviteError] = useState<string | null>(null);
  const [sessionsUser, setSessionsUser] = useState<UserWithRoles | null>(null);
  const [detailUser, setDetailUser] = useState<UserWithRoles | null>(null);

  // Directory filters
  const [searchQuery, setSearchQuery] = useState('');
  const [statusFilter, setStatusFilter] = useState<StatusFilterValue>('all');
  const [roleFilter, setRoleFilter] = useState<string>('all');
  const [teamFilter, setTeamFilter] = useState<string>('all');

  // Bulk selection & dialogs
  const [selectedUserIds, setSelectedUserIds] = useState<Set<string>>(new Set());
  const [bulkRolesOpen, setBulkRolesOpen] = useState(false);
  const [bulkRolesMode, setBulkRolesMode] = useState<'replace' | 'add' | 'remove'>('add');
  const [bulkRoleIds, setBulkRoleIds] = useState<number[]>([]);
  const [bulkRolesExpiresAt, setBulkRolesExpiresAt] = useState('');
  const [bulkResult, setBulkResult] = useState<BulkUserOpResult | null>(null);

  const [editingUser, setEditingUser] = useState<UserWithRoles | null>(null);
  const [userToDelete, setUserToDelete] = useState<UserWithRoles | null>(null);
  const [formData, setFormData] = useState<UserFormData>(initialFormData);
  const [showPassword, setShowPassword] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const createUserMutation = rbacQueries.useCreateUser();
  const updateUserMutation = rbacQueries.useUpdateUser();
  const deleteUserMutation = rbacQueries.useDeleteUser();
  const replaceUserRolesMutation = rbacQueries.useReplaceUserRoles();
  const inviteUserMutation = rbacQueries.useInviteUser();
  const resendInviteMutation = rbacQueries.useResendInvite();
  const suspendUserMutation = rbacQueries.useSuspendUser();
  const reactivateUserMutation = rbacQueries.useReactivateUser();
  const unlockUserMutation = rbacQueries.useUnlockUser();
  const userSessionsQuery = rbacQueries.useUserSessions(sessionsUser?.id);
  const revokeSessionMutation = rbacQueries.useRevokeUserSession();
  const revokeAllSessionsMutation = rbacQueries.useRevokeAllUserSessions();

  const bulkRolesMutation = rbacQueries.useBulkUserRoles?.() ?? {
    mutateAsync: async () => ({ succeeded: [], failed: [] }),
    isPending: false,
  };
  const bulkStatusMutation = rbacQueries.useBulkUserStatus?.() ?? {
    mutateAsync: async () => ({ succeeded: [], failed: [] }),
    isPending: false,
  };

  const teamsQuery = rbacQueries.useTeams?.(false) ?? { data: [] };
  const teamsList = useMemo(() => teamsQuery.data ?? [], [teamsQuery.data]);
  const teamIds = useMemo(() => teamsList.map((tm) => tm.id), [teamsList]);
  const teamDetailsMapRaw = rbacQueries.useTeamDetailsMap?.(teamIds);
  const teamDetailsMap = useMemo(() => teamDetailsMapRaw ?? {}, [teamDetailsMapRaw]);
  const [mountNowMs] = useState(() => Date.now());

  const submitting =
    createUserMutation.isPending ||
    updateUserMutation.isPending ||
    deleteUserMutation.isPending ||
    replaceUserRolesMutation.isPending;

  // Build per-user team memberships & team-conferred roles map
  const userTeamAccessMap = useMemo(() => {
    const map = new Map<
      string,
      {
        teamIds: Set<number>;
        conferredRoles: Array<{ roleId: number; name: string; teamName: string }>;
      }
    >();
    Object.values(teamDetailsMap).forEach((detail) => {
      if (!detail || !detail.team?.is_active) return;
      for (const member of detail.members) {
        if (member.expires_at && new Date(member.expires_at).getTime() <= mountNowMs) {
          continue;
        }
        const key = String(member.user_id);
        let entry = map.get(key);
        if (!entry) {
          entry = { teamIds: new Set(), conferredRoles: [] };
          map.set(key, entry);
        }
        entry.teamIds.add(detail.team.id);
        for (const tr of detail.roles) {
          if (!entry.conferredRoles.some((x) => x.roleId === tr.role_id && x.teamName === detail.team.name)) {
            entry.conferredRoles.push({
              roleId: tr.role_id,
              name: tr.name,
              teamName: detail.team.name,
            });
          }
        }
      }
    });
    return map;
  }, [mountNowMs, teamDetailsMap]);

  // Filtered users list
  const filteredUsers = useMemo(() => {
    return users.filter((u) => {
      if (statusFilter === 'active' && (!u.is_active || u.is_locked)) return false;
      if (statusFilter === 'suspended' && u.is_active) return false;
      if (statusFilter === 'locked' && !u.is_locked) return false;
      if (statusFilter === 'mfa_pending' && (!u.is_active || Boolean(u.two_factor_enabled))) {
        return false;
      }

      const teamEntry = userTeamAccessMap.get(String(u.id));
      if (roleFilter !== 'all') {
        const hasDirect = (u.roles ?? []).some((r) => String(r.id) === roleFilter);
        const hasConferred =
          teamEntry?.conferredRoles.some((cr) => String(cr.roleId) === roleFilter) ?? false;
        if (!hasDirect && !hasConferred) return false;
      }
      if (teamFilter !== 'all') {
        if (!teamEntry?.teamIds.has(Number(teamFilter))) return false;
      }
      return true;
    });
  }, [users, statusFilter, roleFilter, teamFilter, userTeamAccessMap]);

  const allVisibleSelected =
    filteredUsers.length > 0 && filteredUsers.every((u) => selectedUserIds.has(String(u.id)));

  const toggleSelectAll = useCallback(() => {
    if (allVisibleSelected) {
      setSelectedUserIds(new Set());
    } else {
      setSelectedUserIds(new Set(filteredUsers.map((u) => String(u.id))));
    }
  }, [allVisibleSelected, filteredUsers]);

  const toggleSelectOne = useCallback((userId: string) => {
    setSelectedUserIds((prev) => {
      const next = new Set(prev);
      if (next.has(userId)) next.delete(userId);
      else next.add(userId);
      return next;
    });
  }, []);

  const handleOpenCreate = () => {
    setEditingUser(null);
    setFormData(initialFormData);
    setError(null);
    setDialogOpen(true);
  };

  const handleOpenEdit = (user: UserWithRoles) => {
    setEditingUser(user);
    setFormData({
      username: user.username,
      email: user.email,
      full_name: user.full_name || '',
      phone: user.phone || '',
      password: '',
      confirmPassword: '',
      is_active: user.is_active,
      role_ids: user.roles?.map((r) => r.id) || [],
    });
    setError(null);
    setDialogOpen(true);
  };

  const handleOpenDelete = (user: UserWithRoles) => {
    setUserToDelete(user);
    setDeleteDialogOpen(true);
  };

  const handleClose = () => {
    setDialogOpen(false);
    setEditingUser(null);
    setFormData(initialFormData);
    setError(null);
  };

  const handleChange = <K extends keyof UserFormData>(field: K, value: UserFormData[K]) => {
    setFormData((prev) => ({ ...prev, [field]: value }));
    setError(null);
  };

  const validateForm = (): string | null => {
    if (!formData.username.trim()) return t('validation:required', { field: t('rbac.users.username') });
    if (!formData.email.trim()) return t('validation:required', { field: t('common:field.email') });
    if (!editingUser && !formData.password) return t('validation:required', { field: t('rbac.users.password') });
    if (formData.password && formData.password.length < 8) {
      return t('validation:passwordTooShort', { min: 8 });
    }
    if (formData.password && formData.password !== formData.confirmPassword) {
      return t('validation:passwordMismatch');
    }
    if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(formData.email)) return t('validation:email');
    return null;
  };

  const handleSubmit = async () => {
    const validationError = validateForm();
    if (validationError) {
      setError(validationError);
      return;
    }

    setError(null);

    try {
      if (editingUser) {
        const updateData: UpdateRbacUserInput = {
          username: formData.username,
          email: formData.email,
          full_name: formData.full_name || undefined,
          phone: formData.phone.trim(),
          is_active: formData.is_active,
        };
        if (formData.password) {
          updateData.password = formData.password;
        }

        const currentRoleIds = editingUser.roles?.map((r) => r.id) || [];
        const newRoleIds = formData.role_ids;
        const rolesChanged =
          currentRoleIds.length !== newRoleIds.length ||
          currentRoleIds.some((roleId) => !newRoleIds.includes(roleId));

        const updatedUser = await updateUserMutation.mutateAsync({
          userId: editingUser.id,
          input: updateData,
        });

        if (rolesChanged) {
          await replaceUserRolesMutation.mutateAsync({
            userId: editingUser.id,
            input: { role_ids: newRoleIds },
          });
          onRolesAssigned(editingUser.id, newRoleIds);
        }

        onUserUpdated(updatedUser);
      } else {
        const createInput: CreateRbacUserInput = {
          username: formData.username,
          email: formData.email,
          password: formData.password,
          full_name: formData.full_name || undefined,
          phone: formData.phone.trim() || undefined,
          role_ids: formData.role_ids.length > 0 ? formData.role_ids : undefined,
        };
        const newUser = await createUserMutation.mutateAsync(createInput);
        onUserCreated(newUser);
        if (formData.role_ids.length > 0) {
          onRolesAssigned(newUser.id, formData.role_ids);
        }
      }

      handleClose();
    } catch (err) {
      setError(errorMessage(err, t('rbac.errors.saveUser')));
    }
  };

  const handleDelete = async () => {
    if (!userToDelete) return;

    try {
      await deleteUserMutation.mutateAsync(userToDelete.id);
      onUserDeleted(userToDelete.id);
      setDeleteDialogOpen(false);
      setUserToDelete(null);
    } catch (err) {
      setError(errorMessage(err, t('rbac.errors.deleteUser')));
    }
  };

  const handleOpenInvite = () => {
    setInviteForm({ username: '', email: '', full_name: '', phone: '', role_ids: [] });
    setInviteError(null);
    setInviteResult(null);
    setInviteDialogOpen(true);
  };

  const handleSubmitInvite = async () => {
    if (!inviteForm.username.trim()) {
      setInviteError(t('validation:required', { field: t('rbac.users.username') }));
      return;
    }
    if (!inviteForm.email.trim() || !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(inviteForm.email)) {
      setInviteError(t('validation:email'));
      return;
    }
    setInviteError(null);
    try {
      const res = await inviteUserMutation.mutateAsync({
        username: inviteForm.username.trim(),
        email: inviteForm.email.trim(),
        full_name: inviteForm.full_name.trim() || undefined,
        phone: inviteForm.phone.trim() || undefined,
        role_ids: inviteForm.role_ids.length > 0 ? inviteForm.role_ids : undefined,
      });
      setInviteResult(res);
      onUserCreated(res.user);
      if (inviteForm.role_ids.length > 0) {
        onRolesAssigned(res.user.id, inviteForm.role_ids);
      }
    } catch (err) {
      setInviteError(errorMessage(err, t('rbac.users.inviteFailed')));
    }
  };

  const handleResendInvite = useCallback(
    async (user: UserWithRoles) => {
      try {
        const res = await resendInviteMutation.mutateAsync(user.id);
        setInviteResult(res);
        setInviteError(null);
        setInviteDialogOpen(true);
      } catch (err) {
        emitApiNotification({
          message: errorMessage(err, t('rbac.users.resendInviteFailed')),
          severity: 'error',
        });
      }
    },
    [resendInviteMutation, t],
  );

  const handleSuspendUser = useCallback(
    async (user: UserWithRoles) => {
      try {
        const updated = await suspendUserMutation.mutateAsync(user.id);
        onUserUpdated(updated);
        emitApiNotification({
          message: t('rbac.users.suspendedToast', { name: user.username }),
          severity: 'success',
        });
      } catch (err) {
        emitApiNotification({
          message: errorMessage(err, t('rbac.users.suspendFailed')),
          severity: 'error',
        });
      }
    },
    [suspendUserMutation, onUserUpdated, t],
  );

  const handleReactivateUser = useCallback(
    async (user: UserWithRoles) => {
      try {
        const updated = await reactivateUserMutation.mutateAsync(user.id);
        onUserUpdated(updated);
        emitApiNotification({
          message: t('rbac.users.reactivatedToast', { name: user.username }),
          severity: 'success',
        });
      } catch (err) {
        emitApiNotification({
          message: errorMessage(err, t('rbac.users.reactivateFailed')),
          severity: 'error',
        });
      }
    },
    [reactivateUserMutation, onUserUpdated, t],
  );

  const handleUnlockUser = useCallback(
    async (user: UserWithRoles) => {
      try {
        const updated = await unlockUserMutation.mutateAsync(user.id);
        onUserUpdated(updated);
        emitApiNotification({
          message: t('rbac.users.unlockedToast', { name: user.username }),
          severity: 'success',
        });
      } catch (err) {
        emitApiNotification({
          message: errorMessage(err, t('rbac.users.unlockFailed')),
          severity: 'error',
        });
      }
    },
    [unlockUserMutation, onUserUpdated, t],
  );

  const handleBulkStatus = async (action: 'suspend' | 'reactivate' | 'unlock') => {
    const ids = Array.from(selectedUserIds).map(Number).filter(Number.isFinite);
    if (ids.length === 0) return;
    try {
      const res = await bulkStatusMutation.mutateAsync({ user_ids: ids, action });
      setBulkResult(res);
      setSelectedUserIds(new Set());
      onRefresh?.();
      emitApiNotification({
        message: t('rbac.users.bulk.statusSuccess', {
          succeeded: res.succeeded.length,
          failed: res.failed.length,
        }),
        severity: res.failed.length > 0 ? 'warning' : 'success',
      });
    } catch (err) {
      emitApiNotification({
        message: errorMessage(err, t('rbac.users.bulk.failed')),
        severity: 'error',
      });
    }
  };

  const handleBulkRolesSubmit = async () => {
    const ids = Array.from(selectedUserIds).map(Number).filter(Number.isFinite);
    if (ids.length === 0) return;
    try {
      const res = await bulkRolesMutation.mutateAsync({
        user_ids: ids,
        role_ids: bulkRoleIds,
        mode: bulkRolesMode,
        expires_at: bulkRolesExpiresAt ? new Date(bulkRolesExpiresAt).toISOString() : null,
      });
      setBulkResult(res);
      setBulkRolesOpen(false);
      setSelectedUserIds(new Set());
      onRefresh?.();
      emitApiNotification({
        message: t('rbac.users.bulk.rolesSuccess', {
          succeeded: res.succeeded.length,
          failed: res.failed.length,
        }),
        severity: res.failed.length > 0 ? 'warning' : 'success',
      });
    } catch (err) {
      emitApiNotification({
        message: errorMessage(err, t('rbac.users.bulk.failed')),
        severity: 'error',
      });
    }
  };

  const handleCopyInviteUrl = async () => {
    if (!inviteResult?.invite_url) return;
    try {
      await navigator.clipboard.writeText(inviteResult.invite_url);
      emitApiNotification({ message: t('rbac.users.inviteCopied'), severity: 'success' });
    } catch {
      emitApiNotification({ message: t('rbac.users.inviteCopyFailed'), severity: 'error' });
    }
  };

  const getRoleColor = (roleName: string): string => {
    const name = roleName.toLowerCase();
    return ROLE_COLORS[name as keyof typeof ROLE_COLORS] || ROLE_COLORS.default;
  };

  const renderUserRoles = useCallback(
    (user: UserWithRoles) => {
      const directRoles = user.roles ?? [];
      const directRoleIds = new Set(directRoles.map((r) => r.id));
      const conferred = (userTeamAccessMap.get(String(user.id))?.conferredRoles ?? []).filter(
        (cr) => !directRoleIds.has(cr.roleId),
      );
      if (directRoles.length === 0 && conferred.length === 0) {
        return (
          <Typography variant="body2" sx={{ color: 'text.secondary' }}>
            {t('rbac.users.noRoles')}
          </Typography>
        );
      }
      return (
        <Box sx={{ display: 'flex', gap: 0.5, flexWrap: 'wrap' }}>
          {directRoles.map((role) => (
            <Chip
              key={`direct-${role.id}`}
              label={role.name}
              size="small"
              icon={<SecurityIcon sx={{ fontSize: 14 }} />}
              sx={{
                bgcolor: `color-mix(in srgb, ${getRoleColor(role.name)} 10%, transparent)`,
                color: getRoleColor(role.name),
                fontWeight: 500,
                '& .MuiChip-icon': { color: 'inherit' },
              }}
            />
          ))}
          {conferred.map((cr) => (
            <Tooltip
              key={`team-${cr.roleId}-${cr.teamName}`}
              title={t('rbac.users.teamConferredHint', { team: cr.teamName })}
            >
              <Chip
                label={t('rbac.users.teamConferredRole', { role: cr.name, team: cr.teamName })}
                size="small"
                variant="outlined"
                color="info"
                icon={<TeamIcon sx={{ fontSize: 14 }} />}
              />
            </Tooltip>
          ))}
        </Box>
      );
    },
    [t, userTeamAccessMap],
  );

  const columns = useMemo<ColumnDef<UserWithRoles, any>[]>(
    () => [
      {
        id: 'select',
        header: () => (
          <Checkbox
            size="small"
            checked={allVisibleSelected}
            indeterminate={selectedUserIds.size > 0 && !allVisibleSelected}
            onChange={toggleSelectAll}
            slotProps={{ input: { 'aria-label': t('rbac.users.bulk.selectAll') } }}
          />
        ),
        enableSorting: false,
        enableColumnFilter: false,
        meta: { stopRowClick: true },
        cell: (info) => {
          const user = info.row.original;
          const uid = String(user.id);
          return (
            <Checkbox
              size="small"
              checked={selectedUserIds.has(uid)}
              onChange={() => toggleSelectOne(uid)}
              slotProps={{ input: { 'aria-label': t('rbac.users.bulk.selectUser', { name: user.username }) } }}
            />
          );
        },
      },
      {
        id: 'username',
        header: t('rbac.users.username'),
        accessorFn: (row) => row.username,
        meta: { sortKind: 'text' },
        cell: (info) => {
          const user = info.row.original;
          return (
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75, flexWrap: 'wrap' }}>
              <Typography sx={{ fontWeight: 500 }}>{user.username}</Typography>
              {user.is_super_admin && (
                <Chip
                  size="small"
                  color="secondary"
                  icon={<SuperAdminIcon sx={{ fontSize: 13 }} />}
                  label={t('rbac.users.badges.superAdmin')}
                />
              )}
            </Box>
          );
        },
      },
      {
        id: 'email',
        header: t('common:field.email'),
        accessorFn: (row) => row.email,
        meta: { sortKind: 'text' },
      },
      {
        id: 'full_name',
        header: t('common:field.fullName'),
        accessorFn: (row) => row.full_name || '',
        meta: { sortKind: 'text' },
        cell: (info) => (info.getValue() as string) || '-',
      },
      {
        id: 'roles',
        header: t('rbac.roles'),
        accessorFn: (row) => (row.roles || []).map((r) => r.name).join(', '),
        enableSorting: false,
        cell: (info) => renderUserRoles(info.row.original),
      },
      {
        id: 'status',
        header: t('common:field.status'),
        accessorFn: (row) => (row.is_active ? t('status:generic.active') : t('status:generic.inactive')),
        meta: { sortKind: 'status' },
        cell: (info) => {
          const user = info.row.original;
          return (
            <Box sx={{ display: 'flex', gap: 0.5, flexWrap: 'wrap' }}>
              <Chip
                label={user.is_active ? t('status:generic.active') : t('rbac.users.suspended')}
                size="small"
                color={user.is_active ? 'success' : 'default'}
                variant={user.is_active ? 'filled' : 'outlined'}
              />
              {user.is_locked && (
                <Tooltip
                  title={
                    user.locked_until
                      ? t('rbac.users.detail.lockedUntil', {
                          date: formatHotelDateTime(user.locked_until, '-', locale),
                        })
                      : t('rbac.users.locked')
                  }
                >
                  <Chip
                    label={t('rbac.users.locked')}
                    size="small"
                    color="warning"
                    variant="outlined"
                  />
                </Tooltip>
              )}
              {user.two_factor_enabled ? (
                <Chip
                  label={t('rbac.users.badges.mfaEnabled')}
                  size="small"
                  color="info"
                  variant="outlined"
                  icon={<MfaIcon sx={{ fontSize: 13 }} />}
                />
              ) : (
                <Chip
                  label={t('rbac.users.badges.mfaPending')}
                  size="small"
                  color="default"
                  variant="outlined"
                />
              )}
              {(user.passkey_count ?? 0) > 0 && (
                <Chip
                  label={t('rbac.users.badges.passkeyCount', { count: user.passkey_count ?? 0 })}
                  size="small"
                  variant="outlined"
                  icon={<PasskeyIcon sx={{ fontSize: 13 }} />}
                />
              )}
              {user.must_change_password && (
                <Chip
                  label={t('rbac.users.badges.mustChangePassword')}
                  size="small"
                  color="warning"
                />
              )}
            </Box>
          );
        },
      },
      {
        id: 'last_login_at',
        header: t('rbac.users.colLastLogin'),
        accessorFn: (row) => (row.last_login_at ? new Date(row.last_login_at).getTime() : 0),
        meta: { sortKind: 'date' },
        cell: (info) => {
          const raw = info.row.original.last_login_at;
          return raw ? formatHotelDateTime(raw, '-', locale) : t('rbac.users.neverLoggedIn');
        },
      },
      {
        id: 'created_at',
        header: t('common:field.createdAt'),
        accessorFn: (row) => (row.created_at ? new Date(row.created_at).getTime() : 0),
        meta: { sortKind: 'date' },
        cell: (info) => {
          const ts = info.getValue() as number;
          return ts ? formatHotelDate(new Date(ts)) : '-';
        },
      },
      {
        id: 'actions',
        header: t('common:field.actions'),
        enableSorting: false,
        enableColumnFilter: false,
        meta: { align: 'right', stopRowClick: true },
        cell: (info) => {
          const user = info.row.original;
          return (
            <Box sx={{ display: 'inline-flex', gap: 0.25 }}>
              <Tooltip title={t('rbac.users.inspectAccess')}>
                <IconButton
                  size="small"
                  color="primary"
                  aria-label={t('rbac.users.inspectAccessNamed', { name: user.username })}
                  onClick={() => setDetailUser(user)}
                >
                  <InspectAccessIcon fontSize="small" />
                </IconButton>
              </Tooltip>
              {user.is_locked && (
                <Tooltip title={t('rbac.users.unlock')}>
                  <IconButton
                    size="small"
                    color="warning"
                    aria-label={t('rbac.users.unlockNamed', { name: user.username })}
                    onClick={() => handleUnlockUser(user)}
                  >
                    <UnlockIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              )}
              {user.is_active ? (
                <Tooltip title={t('rbac.users.suspend')}>
                  <IconButton
                    size="small"
                    aria-label={t('rbac.users.suspendNamed', { name: user.username })}
                    onClick={() => handleSuspendUser(user)}
                  >
                    <SuspendIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              ) : (
                <Tooltip title={t('rbac.users.reactivate')}>
                  <IconButton
                    size="small"
                    color="success"
                    aria-label={t('rbac.users.reactivateNamed', { name: user.username })}
                    onClick={() => handleReactivateUser(user)}
                  >
                    <ReactivateIcon fontSize="small" />
                  </IconButton>
                </Tooltip>
              )}
              <Tooltip title={t('rbac.users.resendInvite')}>
                <IconButton
                  size="small"
                  aria-label={t('rbac.users.resendInviteNamed', { name: user.username })}
                  onClick={() => handleResendInvite(user)}
                >
                  <ResendInviteIcon fontSize="small" />
                </IconButton>
              </Tooltip>
              <Tooltip title={t('rbac.users.sessions')}>
                <IconButton
                  size="small"
                  aria-label={t('rbac.users.sessionsNamed', { name: user.username })}
                  onClick={() => setSessionsUser(user)}
                >
                  <SessionsIcon fontSize="small" />
                </IconButton>
              </Tooltip>
              <Tooltip title={t('rbac.users.deleteUser')}>
                <IconButton
                  size="small"
                  aria-label={t('rbac.users.deleteUserNamed', { name: user.username })}
                  onClick={() => handleOpenDelete(user)}
                  color="error"
                >
                  <DeleteIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            </Box>
          );
        },
      },
    ],
    [
      allVisibleSelected,
      handleReactivateUser,
      handleResendInvite,
      handleSuspendUser,
      handleUnlockUser,
      locale,
      renderUserRoles,
      selectedUserIds,
      t,
      toggleSelectAll,
      toggleSelectOne,
    ],
  );

  const userSortPresets = useMemo<SortPreset[]>(
    () => [
      { id: 'name-az', label: t('usersSort.presets.nameAz'), sorting: DEFAULT_USERS_SORT },
      {
        id: 'recent-login',
        label: t('usersSort.presets.recentLogin'),
        sorting: [
          { id: 'last_login_at', desc: true },
          { id: 'username', desc: false },
        ],
      },
      {
        id: 'status-name',
        label: t('usersSort.presets.statusName'),
        sorting: [
          { id: 'status', desc: false },
          { id: 'username', desc: false },
        ],
      },
    ],
    [t],
  );

  return (
    <Box>
      {/* Header */}
      <Box
        sx={{
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          flexWrap: 'wrap',
          mb: 2,
          gap: 2,
        }}
      >
        <Box>
          <Typography variant="h6" sx={{ fontWeight: 600 }}>
            {t('rbac.users.title')}
          </Typography>
          <Typography variant="body2" sx={{ color: 'text.secondary' }}>
            {t('rbac.users.subtitle')}
          </Typography>
        </Box>
        <Box
          sx={{
            display: 'flex',
            gap: 1.5,
            alignItems: 'center',
            flexWrap: 'wrap',
            width: { xs: '100%', sm: 'auto' },
          }}
        >
          <Button variant="outlined" startIcon={<InviteIcon />} onClick={handleOpenInvite}>
            {t('rbac.users.inviteUser')}
          </Button>
          <Button variant="contained" startIcon={<PersonAddIcon />} onClick={handleOpenCreate}>
            {t('rbac.users.addUser')}
          </Button>
        </Box>
      </Box>

      {/* Filters toolbar */}
      <Box sx={{ display: 'flex', gap: 1.25, flexWrap: 'wrap', alignItems: 'center', mb: 2 }}>
        <TextField
          size="small"
          placeholder={t('rbac.users.searchPlaceholder')}
          value={searchQuery}
          onChange={(e) => setSearchQuery(e.target.value)}
          sx={{ width: { xs: '100%', sm: 240 } }}
          slotProps={{
            input: {
              startAdornment: (
                <InputAdornment position="start">
                  <SearchIcon fontSize="small" color="action" />
                </InputAdornment>
              ),
            },
            htmlInput: {
              'aria-label': t('rbac.users.searchPlaceholder'),
            },
          }}
        />
        <FormControl size="small" sx={{ minWidth: 150 }}>
          <InputLabel id="users-status-filter-label">{t('common:field.status')}</InputLabel>
          <Select
            labelId="users-status-filter-label"
            value={statusFilter}
            label={t('common:field.status')}
            onChange={(e) => setStatusFilter(e.target.value as StatusFilterValue)}
          >
            <MenuItem value="all">{t('rbac.users.filters.allStatuses')}</MenuItem>
            <MenuItem value="active">{t('rbac.users.filters.active')}</MenuItem>
            <MenuItem value="suspended">{t('rbac.users.filters.suspended')}</MenuItem>
            <MenuItem value="locked">{t('rbac.users.filters.locked')}</MenuItem>
            <MenuItem value="mfa_pending">{t('rbac.users.filters.mfaPending')}</MenuItem>
          </Select>
        </FormControl>
        <FormControl size="small" sx={{ minWidth: 150 }}>
          <InputLabel id="users-role-filter-label">{t('rbac.roles')}</InputLabel>
          <Select
            labelId="users-role-filter-label"
            value={roleFilter}
            label={t('rbac.roles')}
            onChange={(e) => setRoleFilter(String(e.target.value))}
          >
            <MenuItem value="all">{t('rbac.users.filters.allRoles')}</MenuItem>
            {roles.map((r) => (
              <MenuItem key={r.id} value={String(r.id)}>
                {r.name}
              </MenuItem>
            ))}
          </Select>
        </FormControl>
        {teamsList.length > 0 && (
          <FormControl size="small" sx={{ minWidth: 150 }}>
            <InputLabel id="users-team-filter-label">{t('rbac.teams.tab')}</InputLabel>
            <Select
              labelId="users-team-filter-label"
              value={teamFilter}
              label={t('rbac.teams.tab')}
              onChange={(e) => setTeamFilter(String(e.target.value))}
            >
              <MenuItem value="all">{t('rbac.users.filters.allTeams')}</MenuItem>
              {teamsList.map((tm) => (
                <MenuItem key={tm.id} value={String(tm.id)}>
                  {tm.name}
                </MenuItem>
              ))}
            </Select>
          </FormControl>
        )}
      </Box>

      {/* Bulk actions bar */}
      {selectedUserIds.size > 0 && (
        <Paper
          variant="outlined"
          sx={{
            p: 1.5,
            mb: 2,
            borderRadius: 2,
            bgcolor: 'var(--hotel-surface-raised)',
            borderColor: 'var(--hotel-primary)',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 1.25,
          }}
        >
          <Typography variant="body2" sx={{ fontWeight: 700 }}>
            {t('rbac.users.bulk.selectedCount', { count: selectedUserIds.size })}
          </Typography>
          <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
            <Button
              size="small"
              variant="outlined"
              onClick={() => {
                setBulkRoleIds([]);
                setBulkRolesExpiresAt('');
                setBulkRolesOpen(true);
              }}
              disabled={bulkRolesMutation.isPending}
            >
              {t('rbac.users.bulk.assignRoles')}
            </Button>
            <Button
              size="small"
              variant="outlined"
              color="warning"
              onClick={() => handleBulkStatus('suspend')}
              disabled={bulkStatusMutation.isPending}
            >
              {t('rbac.users.bulk.suspend')}
            </Button>
            <Button
              size="small"
              variant="outlined"
              color="success"
              onClick={() => handleBulkStatus('reactivate')}
              disabled={bulkStatusMutation.isPending}
            >
              {t('rbac.users.bulk.reactivate')}
            </Button>
            <Button
              size="small"
              variant="outlined"
              onClick={() => handleBulkStatus('unlock')}
              disabled={bulkStatusMutation.isPending}
            >
              {t('rbac.users.bulk.unlock')}
            </Button>
            <Button size="small" onClick={() => setSelectedUserIds(new Set())}>
              {t('common:actions.clear')}
            </Button>
          </Box>
        </Paper>
      )}

      {bulkResult && bulkResult.failed.length > 0 && (
        <Alert severity="warning" sx={{ mb: 2 }} onClose={() => setBulkResult(null)}>
          {t('rbac.users.bulk.partialFailure', {
            succeeded: bulkResult.succeeded.length,
            failed: bulkResult.failed.length,
          })}
          {': '}
          {bulkResult.failed.map((f) => `#${f.user_id} (${f.error})`).join(', ')}
        </Alert>
      )}

      <DataTable<UserWithRoles>
        data={filteredUsers}
        columns={columns}
        sorting={sorting}
        onSortingChange={setSorting}
        defaultSorting={DEFAULT_USERS_SORT}
        sortPresets={userSortPresets}
        showSortBar="always"
        loading={loading}
        globalFilter={searchQuery}
        emptyMessage={t('rbac.users.empty')}
        onRowClick={handleOpenEdit}
        getRowId={(row) => row.id}
        renderMobileCard={(u) => (
          <Box>
            <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 1 }}>
              <Box sx={{ display: 'flex', alignItems: 'flex-start', gap: 0.75, minWidth: 0 }}>
                <Checkbox
                  size="small"
                  checked={selectedUserIds.has(String(u.id))}
                  onClick={(e) => e.stopPropagation()}
                  onChange={() => toggleSelectOne(String(u.id))}
                  slotProps={{ input: { 'aria-label': t('rbac.users.bulk.selectUser', { name: u.username }) } }}
                  sx={{ p: 0.25, mt: 0.25 }}
                />
                <Box sx={{ minWidth: 0 }}>
                  <Typography sx={{ fontWeight: 600 }}>{u.username}</Typography>
                  <Typography variant="caption" sx={{ color: 'text.secondary', display: 'block' }}>
                    {u.email}
                  </Typography>
                  {u.full_name && (
                    <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                      {u.full_name}
                    </Typography>
                  )}
                </Box>
              </Box>
              <Chip
                label={u.is_active ? t('status:generic.active') : t('status:generic.inactive')}
                size="small"
                color={u.is_active ? 'success' : 'default'}
                variant={u.is_active ? 'filled' : 'outlined'}
              />
            </Box>
            <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', mt: 1, gap: 1 }}>
              <Box sx={{ minWidth: 0 }}>{renderUserRoles(u)}</Box>
              <Box sx={{ display: 'inline-flex', gap: 0.25 }} onClick={(e) => e.stopPropagation()}>
                <IconButton
                  size="small"
                  color="primary"
                  aria-label={t('rbac.users.inspectAccessNamed', { name: u.username })}
                  onClick={() => setDetailUser(u)}
                >
                  <InspectAccessIcon fontSize="small" />
                </IconButton>
                {u.is_locked && (
                  <IconButton
                    size="small"
                    color="warning"
                    aria-label={t('rbac.users.unlockNamed', { name: u.username })}
                    onClick={() => handleUnlockUser(u)}
                  >
                    <UnlockIcon fontSize="small" />
                  </IconButton>
                )}
                {u.is_active ? (
                  <IconButton
                    size="small"
                    aria-label={t('rbac.users.suspendNamed', { name: u.username })}
                    onClick={() => handleSuspendUser(u)}
                  >
                    <SuspendIcon fontSize="small" />
                  </IconButton>
                ) : (
                  <IconButton
                    size="small"
                    color="success"
                    aria-label={t('rbac.users.reactivateNamed', { name: u.username })}
                    onClick={() => handleReactivateUser(u)}
                  >
                    <ReactivateIcon fontSize="small" />
                  </IconButton>
                )}
                <IconButton
                  size="small"
                  aria-label={t('rbac.users.sessionsNamed', { name: u.username })}
                  onClick={() => setSessionsUser(u)}
                >
                  <SessionsIcon fontSize="small" />
                </IconButton>
                <IconButton
                  size="small"
                  color="error"
                  aria-label={t('rbac.users.deleteUserNamed', { name: u.username })}
                  onClick={() => handleOpenDelete(u)}
                >
                  <DeleteIcon fontSize="small" />
                </IconButton>
              </Box>
            </Box>
          </Box>
        )}
      />

      {/* Create/Edit Dialog */}
      <Dialog open={dialogOpen} onClose={handleClose} maxWidth="sm" fullWidth fullScreen={isPhone}>
        <DialogTitle sx={{ pb: 1 }}>
          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 1 }}>
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
              {editingUser ? <EditIcon color="primary" /> : <PersonAddIcon color="primary" />}
              <Typography variant="h6">
                {editingUser ? t('rbac.users.editTitle') : t('rbac.users.createTitle')}
              </Typography>
            </Box>
            {editingUser && (
              <Button
                size="small"
                startIcon={<InspectAccessIcon />}
                onClick={() => {
                  const target = editingUser;
                  handleClose();
                  setDetailUser(target);
                }}
              >
                {t('rbac.users.inspectAccess')}
              </Button>
            )}
          </Box>
        </DialogTitle>
        <DialogContent>
          {error && (
            <Alert severity="error" sx={{ mb: 2, mt: 1 }}>
              {error}
            </Alert>
          )}
          <Box sx={{ display: 'flex', flexDirection: 'column', gap: 2, mt: 1 }}>
            <TextField
              label={t('rbac.users.username')}
              value={formData.username}
              onChange={(e) => handleChange('username', e.target.value)}
              required
              fullWidth
              disabled={!!editingUser}
            />
            <TextField
              label={t('common:field.email')}
              type="email"
              value={formData.email}
              onChange={(e) => handleChange('email', e.target.value)}
              required
              fullWidth
            />
            <TextField
              label={t('common:field.fullName')}
              value={formData.full_name}
              onChange={(e) => handleChange('full_name', e.target.value)}
              fullWidth
            />
            <TextField
              label={t('common:field.phone')}
              value={formData.phone}
              onChange={(e) => handleChange('phone', e.target.value)}
              fullWidth
            />
            <TextField
              label={editingUser ? t('rbac.users.newPassword') : t('rbac.users.password')}
              type={showPassword ? 'text' : 'password'}
              value={formData.password}
              onChange={(e) => handleChange('password', e.target.value)}
              required={!editingUser}
              fullWidth
              slotProps={{
                input: {
                  endAdornment: (
                    <InputAdornment position="end">
                      <IconButton
                        onClick={() => setShowPassword(!showPassword)}
                        edge="end"
                        aria-label={
                          showPassword
                            ? t('common:aria.hidePassword')
                            : t('common:aria.showPassword')
                        }
                      >
                        {showPassword ? <VisibilityOffIcon /> : <VisibilityIcon />}
                      </IconButton>
                    </InputAdornment>
                  ),
                },
              }}
            />
            {(formData.password || !editingUser) && (
              <TextField
                label={t('rbac.users.confirmPassword')}
                type={showPassword ? 'text' : 'password'}
                value={formData.confirmPassword}
                onChange={(e) => handleChange('confirmPassword', e.target.value)}
                required={!editingUser}
                fullWidth
              />
            )}
            <FormControl fullWidth>
              <InputLabel>{t('rbac.roles')}</InputLabel>
              <Select
                multiple
                value={formData.role_ids}
                onChange={(e) => {
                  const ids = Array.isArray(e.target.value) ? e.target.value : [];
                  handleChange('role_ids', ids);
                }}
                input={<OutlinedInput label={t('rbac.roles')} />}
                renderValue={(selected) =>
                  roles
                    .filter((r) => selected.includes(r.id))
                    .map((r) => r.name)
                    .join(', ')
                }
              >
                {roles.map((role) => (
                  <MenuItem key={role.id} value={role.id}>
                    <Checkbox checked={formData.role_ids.includes(role.id)} />
                    <ListItemText primary={role.name} secondary={role.description} />
                  </MenuItem>
                ))}
              </Select>
            </FormControl>
            {editingUser && (
              <FormControlLabel
                control={
                  <Switch
                    checked={formData.is_active}
                    onChange={(e) => handleChange('is_active', e.target.checked)}
                    color="success"
                  />
                }
                label={t('status:generic.active')}
              />
            )}
          </Box>
        </DialogContent>
        <DialogActions sx={{ px: 3, pb: 'calc(16px + var(--sab, 0px))' }}>
          <Button onClick={handleClose} disabled={submitting}>
            {t('common:actions.cancel')}
          </Button>
          <Button
            variant="contained"
            onClick={handleSubmit}
            disabled={submitting}
            startIcon={submitting ? <CircularProgress size={20} /> : null}
          >
            {submitting
              ? t('common:state.saving')
              : editingUser
                ? t('common:actions.update')
                : t('common:actions.create')}
          </Button>
        </DialogActions>
      </Dialog>

      {/* Bulk Roles Dialog */}
      <Dialog open={bulkRolesOpen} onClose={() => setBulkRolesOpen(false)} maxWidth="xs" fullWidth>
        <DialogTitle>
          {t('rbac.users.bulk.rolesDialogTitle', { count: selectedUserIds.size })}
        </DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <FormControl fullWidth size="small">
              <InputLabel id="bulk-roles-mode-label">{t('rbac.users.bulk.modeLabel')}</InputLabel>
              <Select
                labelId="bulk-roles-mode-label"
                value={bulkRolesMode}
                label={t('rbac.users.bulk.modeLabel')}
                onChange={(e) => setBulkRolesMode(e.target.value as 'replace' | 'add' | 'remove')}
              >
                <MenuItem value="add">{t('rbac.users.bulk.modeAdd')}</MenuItem>
                <MenuItem value="replace">{t('rbac.users.bulk.modeReplace')}</MenuItem>
                <MenuItem value="remove">{t('rbac.users.bulk.modeRemove')}</MenuItem>
              </Select>
            </FormControl>
            <FormControl fullWidth size="small">
              <InputLabel id="bulk-roles-select-label">{t('rbac.roles')}</InputLabel>
              <Select
                labelId="bulk-roles-select-label"
                multiple
                value={bulkRoleIds}
                onChange={(e) => {
                  const val = e.target.value;
                  setBulkRoleIds(Array.isArray(val) ? val.map(Number) : []);
                }}
                input={<OutlinedInput label={t('rbac.roles')} />}
                renderValue={(selected) =>
                  roles
                    .filter((r) => selected.includes(r.id))
                    .map((r) => r.name)
                    .join(', ')
                }
              >
                {roles.map((role) => (
                  <MenuItem key={role.id} value={role.id}>
                    <Checkbox checked={bulkRoleIds.includes(role.id)} />
                    <ListItemText primary={role.name} />
                  </MenuItem>
                ))}
              </Select>
            </FormControl>
            {bulkRolesMode !== 'remove' && (
              <TextField
                size="small"
                type="datetime-local"
                label={t('rbac.users.detail.expiresAtOptional')}
                value={bulkRolesExpiresAt}
                onChange={(e) => setBulkRolesExpiresAt(e.target.value)}
                slotProps={{ inputLabel: { shrink: true } }}
              />
            )}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setBulkRolesOpen(false)} disabled={bulkRolesMutation.isPending}>
            {t('common:actions.cancel')}
          </Button>
          <Button
            variant="contained"
            onClick={handleBulkRolesSubmit}
            disabled={bulkRolesMutation.isPending || bulkRoleIds.length === 0}
          >
            {t('common:actions.apply')}
          </Button>
        </DialogActions>
      </Dialog>

      {/* Delete Confirmation Dialog */}
      <Dialog open={deleteDialogOpen} onClose={() => setDeleteDialogOpen(false)}>
        <DialogTitle>{t('rbac.users.deleteTitle')}</DialogTitle>
        <DialogContent>
          <Typography>
            {t('rbac.users.deleteConfirmStart')}{' '}
            <strong>{userToDelete?.username}</strong>
            {t('rbac.users.deleteConfirmEnd')}
          </Typography>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDeleteDialogOpen(false)} disabled={submitting}>
            {t('common:actions.cancel')}
          </Button>
          <Button
            variant="contained"
            color="error"
            onClick={handleDelete}
            disabled={submitting}
            startIcon={submitting ? <CircularProgress size={20} /> : <DeleteIcon />}
          >
            {submitting ? t('common:state.deleting') : t('common:actions.delete')}
          </Button>
        </DialogActions>
      </Dialog>

      {/* Invite Staff Dialog */}
      <Dialog
        open={inviteDialogOpen}
        onClose={() => setInviteDialogOpen(false)}
        maxWidth="sm"
        fullWidth
        fullScreen={isPhone}
      >
        <DialogTitle>
          {inviteResult ? t('rbac.users.inviteReadyTitle') : t('rbac.users.inviteTitle')}
        </DialogTitle>
        <DialogContent>
          {inviteError && (
            <Alert severity="error" sx={{ mb: 2, mt: 1 }}>
              {inviteError}
            </Alert>
          )}
          {inviteResult ? (
            <Stack spacing={2} sx={{ mt: 1 }}>
              <Alert severity="success">
                {t('rbac.users.inviteReadyBody', {
                  username: inviteResult.user.username,
                  expires: formatHotelDateTime(inviteResult.expires_at, '-', locale),
                })}
              </Alert>
              <TextField
                label={t('rbac.users.inviteLinkLabel')}
                value={inviteResult.invite_url}
                fullWidth
                slotProps={{
                  input: {
                    readOnly: true,
                    endAdornment: (
                      <InputAdornment position="end">
                        <IconButton
                          aria-label={t('rbac.users.copyInviteLink')}
                          onClick={handleCopyInviteUrl}
                          edge="end"
                        >
                          <CopyIcon fontSize="small" />
                        </IconButton>
                      </InputAdornment>
                    ),
                  },
                }}
              />
            </Stack>
          ) : (
            <Stack spacing={2} sx={{ mt: 1 }}>
              <TextField
                label={t('rbac.users.username')}
                value={inviteForm.username}
                onChange={(e) => setInviteForm((prev) => ({ ...prev, username: e.target.value }))}
                required
                fullWidth
              />
              <TextField
                label={t('common:field.email')}
                type="email"
                value={inviteForm.email}
                onChange={(e) => setInviteForm((prev) => ({ ...prev, email: e.target.value }))}
                required
                fullWidth
              />
              <TextField
                label={t('common:field.fullName')}
                value={inviteForm.full_name}
                onChange={(e) => setInviteForm((prev) => ({ ...prev, full_name: e.target.value }))}
                fullWidth
              />
              <TextField
                label={t('common:field.phone')}
                value={inviteForm.phone}
                onChange={(e) => setInviteForm((prev) => ({ ...prev, phone: e.target.value }))}
                fullWidth
              />
              <FormControl fullWidth>
                <InputLabel id="invite-roles-label">{t('rbac.roles')}</InputLabel>
                <Select
                  labelId="invite-roles-label"
                  multiple
                  value={inviteForm.role_ids}
                  onChange={(e) => {
                    const ids = Array.isArray(e.target.value) ? e.target.value.map(Number) : [];
                    setInviteForm((prev) => ({ ...prev, role_ids: ids }));
                  }}
                  input={<OutlinedInput label={t('rbac.roles')} />}
                  renderValue={(selected) =>
                    roles
                      .filter((r) => selected.includes(r.id))
                      .map((r) => r.name)
                      .join(', ')
                  }
                >
                  {roles.map((role) => (
                    <MenuItem key={role.id} value={role.id}>
                      <Checkbox checked={inviteForm.role_ids.includes(role.id)} />
                      <ListItemText primary={role.name} secondary={role.description} />
                    </MenuItem>
                  ))}
                </Select>
              </FormControl>
            </Stack>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setInviteDialogOpen(false)}>
            {inviteResult ? t('common:actions.close') : t('common:actions.cancel')}
          </Button>
          {inviteResult ? (
            <Button variant="contained" startIcon={<CopyIcon />} onClick={handleCopyInviteUrl}>
              {t('rbac.users.copyInviteLink')}
            </Button>
          ) : (
            <Button
              variant="contained"
              onClick={handleSubmitInvite}
              disabled={inviteUserMutation.isPending}
              startIcon={inviteUserMutation.isPending ? <CircularProgress size={16} /> : <InviteIcon />}
            >
              {t('rbac.users.sendInvite')}
            </Button>
          )}
        </DialogActions>
      </Dialog>

      {/* Active Sessions Drawer / BottomSheet */}
      {(() => {
        const sessionsBody = (
          <Stack spacing={2}>
            {userSessionsQuery.isLoading ? (
              <LogoLoader variant="inline" />
            ) : userSessionsQuery.isError ? (
              <Alert severity="error">
                {errorMessage(userSessionsQuery.error, t('rbac.users.sessionsLoadFailed'))}
              </Alert>
            ) : (userSessionsQuery.data ?? []).length === 0 ? (
              <Typography variant="body2" sx={{ color: 'text.secondary', py: 2, textAlign: 'center' }}>
                {t('rbac.users.noActiveSessions')}
              </Typography>
            ) : (
              <>
                <Box sx={{ display: 'flex', justifyContent: 'flex-end' }}>
                  <Button
                    size="small"
                    color="error"
                    variant="outlined"
                    disabled={revokeAllSessionsMutation.isPending}
                    onClick={() => {
                      if (sessionsUser) {
                        void revokeAllSessionsMutation.mutateAsync(sessionsUser.id);
                      }
                    }}
                  >
                    {t('rbac.users.revokeAllSessions')}
                  </Button>
                </Box>
                <List disablePadding>
                  {(userSessionsQuery.data ?? []).map((session) => (
                    <ListItem
                      key={session.id}
                      divider
                      secondaryAction={
                        <Button
                          size="small"
                          color="error"
                          disabled={revokeSessionMutation.isPending}
                          onClick={() => {
                            if (sessionsUser) {
                              void revokeSessionMutation.mutateAsync({
                                userId: sessionsUser.id,
                                sessionId: session.id,
                              });
                            }
                          }}
                        >
                          {t('rbac.users.revokeSession')}
                        </Button>
                      }
                    >
                      <ListItemText
                        primary={session.user_agent || t('rbac.users.unknownDevice')}
                        secondary={[
                          session.location || session.ip_address || null,
                          formatHotelDateTime(session.last_used_at ?? session.created_at, '-', locale),
                        ]
                          .filter(Boolean)
                          .join(' · ')}
                      />
                    </ListItem>
                  ))}
                </List>
              </>
            )}
          </Stack>
        );
        const title = sessionsUser
          ? t('rbac.users.sessionsTitle', { name: sessionsUser.username })
          : t('rbac.users.sessions');
        return isPhone ? (
          <BottomSheet open={!!sessionsUser} onClose={() => setSessionsUser(null)} title={title}>
            {sessionsBody}
          </BottomSheet>
        ) : (
          <Drawer
            anchor="right"
            open={!!sessionsUser}
            onClose={() => setSessionsUser(null)}
            slotProps={{ paper: { sx: { width: { sm: 440 }, p: 3 } } }}
          >
            <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 2 }}>
              <Typography variant="h6" sx={{ fontWeight: 700 }}>
                {title}
              </Typography>
              <IconButton
                aria-label={t('common:actions.close')}
                onClick={() => setSessionsUser(null)}
                size="small"
              >
                <CloseIcon fontSize="small" />
              </IconButton>
            </Box>
            {sessionsBody}
          </Drawer>
        );
      })()}

      {/* User Detail Drawer (Effective Permission Inspector, Direct Overrides, Roles/Teams, Security) */}
      <UserDetailDrawer
        user={detailUser}
        roles={roles}
        permissions={permissions}
        onClose={() => setDetailUser(null)}
        onUserUpdated={(updated) => {
          onUserUpdated(updated);
          setDetailUser((prev) => (prev && String(prev.id) === String(updated.id) ? { ...prev, ...updated } : prev));
        }}
        onRolesChanged={() => {
          onRefresh?.();
        }}
      />
    </Box>
  );
};

export default UsersTab;
