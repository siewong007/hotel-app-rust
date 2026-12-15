import React, { useCallback, useState, useMemo } from 'react';
import {
  Box,
  Typography,
  Button,
  TextField,
  IconButton,
  Chip,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  Drawer,
  FormControl,
  InputLabel,
  Select,
  MenuItem,
  OutlinedInput,
  Checkbox,
  List,
  ListItem,
  ListItemText,
  Switch,
  FormControlLabel,
  InputAdornment,
  CircularProgress,
  Alert,
  Tooltip,
  Stack,
} from '@mui/material';
import {
  Block as SuspendIcon,
  CheckCircle as ReactivateIcon,
  Close as CloseIcon,
  ContentCopy as CopyIcon,
  Delete as DeleteIcon,
  Devices as SessionsIcon,
  Edit as EditIcon,
  Email as InviteIcon,
  LockOpen as UnlockIcon,
  MarkEmailRead as ResendInviteIcon,
  PersonAdd as PersonAddIcon,
  Search as SearchIcon,
  Security as SecurityIcon,
  Visibility as VisibilityIcon,
  VisibilityOff as VisibilityOffIcon,
} from '@mui/icons-material';
import { BottomSheet, DataTable, LogoLoader, type ColumnDef } from '../../../../../components';
import type { User, Role } from '../../../../../types';
import type {
  CreateRbacUserInput,
  InviteUserResponse,
  UpdateRbacUserInput,
} from '../../../../../api/users.service';
import { ROLE_COLORS } from '../constants';
import {
  useCreateUser,
  useDeleteUser,
  useInviteUser,
  useReactivateUser,
  useReplaceUserRoles,
  useResendInvite,
  useRevokeAllUserSessions,
  useRevokeUserSession,
  useSuspendUser,
  useUnlockUser,
  useUpdateUser,
  useUserSessions,
} from '../hooks/useRBACQueries';
import { emitApiNotification } from '../../../../../utils/apiNotifications';
import { errorMessage } from '../../../../../utils/errorMessage';
import { useIsPhone } from '../../../../../hooks/useIsPhone';
import { useTranslation } from '../../../../../i18n';
import { formatHotelDate, formatHotelDateTime } from '../../../../../utils/date';

interface UserWithRoles extends User {
  roles?: Role[];
}

interface UsersTabProps {
  users: UserWithRoles[];
  roles: Role[];
  loading: boolean;
  onUserCreated: (user: User) => void;
  onUserUpdated: (user: User) => void;
  onUserDeleted: (userId: string) => void;
  onRolesAssigned: (userId: string, roleIds: number[]) => void;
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
  loading,
  onUserCreated,
  onUserUpdated,
  onUserDeleted,
  onRolesAssigned,
}) => {
  const { t, locale } = useTranslation('admin');
  const isPhone = useIsPhone();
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
  const [searchQuery, setSearchQuery] = useState('');
  const [editingUser, setEditingUser] = useState<UserWithRoles | null>(null);
  const [userToDelete, setUserToDelete] = useState<UserWithRoles | null>(null);
  const [formData, setFormData] = useState<UserFormData>(initialFormData);
  const [showPassword, setShowPassword] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const createUserMutation = useCreateUser();
  const updateUserMutation = useUpdateUser();
  const deleteUserMutation = useDeleteUser();
  const replaceUserRolesMutation = useReplaceUserRoles();
  const inviteUserMutation = useInviteUser();
  const resendInviteMutation = useResendInvite();
  const suspendUserMutation = useSuspendUser();
  const reactivateUserMutation = useReactivateUser();
  const unlockUserMutation = useUnlockUser();
  const userSessionsQuery = useUserSessions(sessionsUser?.id);
  const revokeSessionMutation = useRevokeUserSession();
  const revokeAllSessionsMutation = useRevokeAllUserSessions();
  const submitting =
    createUserMutation.isPending ||
    updateUserMutation.isPending ||
    deleteUserMutation.isPending ||
    replaceUserRolesMutation.isPending;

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
      phone: '',
      password: '',
      confirmPassword: '',
      is_active: user.is_active,
      role_ids: user.roles?.map(r => r.id) || [],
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
    setFormData(prev => ({ ...prev, [field]: value }));
    setError(null);
  };

  const validateForm = (): string | null => {
    if (!formData.username.trim()) return t('validation:required', { field: t('rbac.users.username') });
    if (!formData.email.trim()) return t('validation:required', { field: t('common:field.email') });
    if (!editingUser && !formData.password) return t('validation:required', { field: t('rbac.users.password') });
    if (formData.password && formData.password.length < 6) return t('validation:passwordTooShort', { min: 6 });
    if (formData.password && formData.password !== formData.confirmPassword) return t('validation:passwordMismatch');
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
        // Update existing user
        const updateData: UpdateRbacUserInput = {
          username: formData.username,
          email: formData.email,
          full_name: formData.full_name || undefined,
          is_active: formData.is_active,
        };
        if (formData.password) {
          updateData.password = formData.password;
        }

        const updatedUser = await updateUserMutation.mutateAsync({
          userId: editingUser.id,
          input: updateData,
        });
        onUserUpdated(updatedUser);

        // Update role assignments if changed
        const currentRoleIds = editingUser.roles?.map(r => r.id) || [];
        const newRoleIds = formData.role_ids;

        const rolesChanged =
          currentRoleIds.length !== newRoleIds.length ||
          currentRoleIds.some((roleId) => !newRoleIds.includes(roleId));

        if (rolesChanged) {
          await replaceUserRolesMutation.mutateAsync({
            userId: editingUser.id,
            input: { role_ids: newRoleIds },
          });
        }

        onRolesAssigned(editingUser.id, newRoleIds);
      } else {
        // Create new user
        const createInput: CreateRbacUserInput = {
          username: formData.username,
          email: formData.email,
          password: formData.password,
          full_name: formData.full_name || undefined,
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

  const handleResendInvite = useCallback(async (user: UserWithRoles) => {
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
  }, [resendInviteMutation, t]);

  const handleSuspendUser = useCallback(async (user: UserWithRoles) => {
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
  }, [suspendUserMutation, onUserUpdated, t]);

  const handleReactivateUser = useCallback(async (user: UserWithRoles) => {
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
  }, [reactivateUserMutation, onUserUpdated, t]);

  const handleUnlockUser = useCallback(async (user: UserWithRoles) => {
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
  }, [unlockUserMutation, onUserUpdated, t]);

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

  const columns = useMemo<ColumnDef<UserWithRoles, any>[]>(() => [
    {
      id: 'username',
      header: t('rbac.users.username'),
      accessorFn: (row) => row.username,
      cell: (info) => <Typography sx={{
        fontWeight: 500
      }}>{String(info.getValue() ?? '')}</Typography>,
    },
    {
      id: 'email',
      header: t('common:field.email'),
      accessorFn: (row) => row.email,
    },
    {
      id: 'full_name',
      header: t('common:field.fullName'),
      accessorFn: (row) => row.full_name || '',
      cell: (info) => (info.getValue() as string) || '-',
    },
    {
      id: 'roles',
      header: t('rbac.roles'),
      accessorFn: (row) => (row.roles || []).map((r) => r.name).join(', '),
      enableSorting: false,
      cell: (info) => {
        const user = info.row.original;
        if (!user.roles || user.roles.length === 0) {
          return (
            <Typography variant="body2" sx={{
              color: "text.secondary"
            }}>{t('rbac.users.noRoles')}</Typography>
          );
        }
        return (
          <Box sx={{ display: 'flex', gap: 0.5, flexWrap: 'wrap' }}>
            {user.roles.map((role) => (
              <Chip
                key={role.id}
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
          </Box>
        );
      },
    },
    {
      id: 'status',
      header: t('common:field.status'),
      accessorFn: (row) => (row.is_active ? t('status:generic.active') : t('status:generic.inactive')),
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
              <Chip
                label={t('rbac.users.locked')}
                size="small"
                color="warning"
                variant="outlined"
              />
            )}
          </Box>
        );
      },
    },
    {
      id: 'created',
      header: t('common:field.createdAt'),
      accessorFn: (row) => (row.created_at ? new Date(row.created_at).getTime() : 0),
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
  ], [t, handleReactivateUser, handleResendInvite, handleSuspendUser, handleUnlockUser]);

  return (
    <Box>
      {/* Header */}
      <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', mb: 3, gap: 2 }}>
        <Box>
          <Typography variant="h6" sx={{
            fontWeight: 600
          }}>
            {t('rbac.users.title')}
          </Typography>
          <Typography variant="body2" sx={{
            color: "text.secondary"
          }}>
            {t('rbac.users.subtitle')}
          </Typography>
        </Box>
        <Box sx={{ display: 'flex', gap: 1.5, alignItems: 'center', flexWrap: 'wrap', width: { xs: '100%', sm: 'auto' } }}>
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
              }
            }}
          />
          <Button
            variant="outlined"
            startIcon={<InviteIcon />}
            onClick={handleOpenInvite}
          >
            {t('rbac.users.inviteUser')}
          </Button>
          <Button
            variant="contained"
            startIcon={<PersonAddIcon />}
            onClick={handleOpenCreate}
          >
            {t('rbac.users.addUser')}
          </Button>
        </Box>
      </Box>
      <DataTable<UserWithRoles>
        data={users}
        columns={columns}
        loading={loading}
        globalFilter={searchQuery}
        emptyMessage={t('rbac.users.empty')}
        onRowClick={handleOpenEdit}
        getRowId={(row) => row.id}
        renderMobileCard={(u) => (
          <Box>
            <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 1 }}>
              <Box sx={{ minWidth: 0 }}>
                <Typography sx={{ fontWeight: 600 }}>{u.username}</Typography>
                <Typography variant="caption" sx={{ color: 'text.secondary', display: 'block' }}>{u.email}</Typography>
                {u.full_name && (
                  <Typography variant="caption" sx={{ color: 'text.secondary' }}>{u.full_name}</Typography>
                )}
              </Box>
              <Chip
                label={u.is_active ? t('status:generic.active') : t('status:generic.inactive')}
                size="small"
                color={u.is_active ? 'success' : 'default'}
                variant={u.is_active ? 'filled' : 'outlined'}
              />
            </Box>
            <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', mt: 1, gap: 1 }}>
              <Box sx={{ display: 'flex', gap: 0.5, flexWrap: 'wrap', minWidth: 0 }}>
                {u.roles && u.roles.length > 0 ? (
                  u.roles.map((role) => (
                    <Chip
                      key={role.id}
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
                  ))
                ) : (
                  <Typography variant="body2" sx={{ color: "text.secondary" }}>{t('rbac.users.noRoles')}</Typography>
                )}
              </Box>
              <Box sx={{ display: 'inline-flex', gap: 0.25 }} onClick={(e) => e.stopPropagation()}>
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
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
            {editingUser ? <EditIcon color="primary" /> : <PersonAddIcon color="primary" />}
            <Typography variant="h6">
              {editingUser ? t('rbac.users.editTitle') : t('rbac.users.createTitle')}
            </Typography>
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
                        aria-label={showPassword ? t('common:aria.hidePassword') : t('common:aria.showPassword')}
                      >
                        {showPassword ? <VisibilityOffIcon /> : <VisibilityIcon />}
                      </IconButton>
                    </InputAdornment>
                  ),
                }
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
                  // MUI types multi-Select values as string | number[] even
                  // when every MenuItem value is numeric.
                  const ids = Array.isArray(e.target.value)
                    ? e.target.value
                    : [];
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
                    <ListItemText
                      primary={role.name}
                      secondary={role.description}
                    />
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
            {submitting ? t('common:state.saving') : editingUser ? t('common:actions.update') : t('common:actions.create')}
          </Button>
        </DialogActions>
      </Dialog>
      {/* Delete Confirmation Dialog */}
      <Dialog open={deleteDialogOpen} onClose={() => setDeleteDialogOpen(false)}>
        <DialogTitle>{t('rbac.users.deleteTitle')}</DialogTitle>
        <DialogContent>
          <Typography>
            {t('rbac.users.deleteConfirmStart')}{' '}
            <strong>{userToDelete?.username}</strong>{t('rbac.users.deleteConfirmEnd')}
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
    </Box>
  );
};

export default UsersTab;
