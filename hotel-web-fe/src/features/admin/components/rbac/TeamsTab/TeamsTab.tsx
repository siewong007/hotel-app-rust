import React, { useMemo, useState } from 'react';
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
  Divider,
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
  Select,
  Stack,
  Switch,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Add as AddIcon,
  Close as CloseIcon,
  Delete as DeleteIcon,
  Edit as EditIcon,
  Groups as GroupsIcon,
  PersonAdd as PersonAddIcon,
  PersonRemove as PersonRemoveIcon,
  Search as SearchIcon,
  Security as SecurityIcon,
} from '@mui/icons-material';
import { BottomSheet, DataTable, LogoLoader, type ColumnDef } from '../../../../../components';
import type { Role, TeamSummary, User } from '../../../../../types';
import { useIsPhone } from '../../../../../hooks/useIsPhone';
import { useTranslation } from '../../../../../i18n';
import { formatHotelDate, formatHotelDateTime } from '../../../../../utils/date';
import { errorMessage } from '../../../../../utils/errorMessage';
import { emitApiNotification } from '../../../../../utils/apiNotifications';
import {
  useAddTeamMember,
  useBulkTeamMembers,
  useCreateTeam,
  useDeleteTeam,
  useRemoveTeamMember,
  useReplaceTeamRoles,
  useTeamDetail,
  useTeams,
  useUpdateTeam,
} from '../hooks/useRBACQueries';

interface TeamsTabProps {
  users: User[];
  roles: Role[];
}

interface TeamFormState {
  code: string;
  name: string;
  description: string;
  is_active: boolean;
}

const EMPTY_TEAM_FORM: TeamFormState = {
  code: '',
  name: '',
  description: '',
  is_active: true,
};

export const TeamsTab: React.FC<TeamsTabProps> = ({ users, roles }) => {
  const { t, locale } = useTranslation('admin');
  const isPhone = useIsPhone();

  const [includeInactive, setIncludeInactive] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [formOpen, setFormOpen] = useState(false);
  const [editingTeam, setEditingTeam] = useState<TeamSummary | null>(null);
  const [formState, setFormState] = useState<TeamFormState>(EMPTY_TEAM_FORM);
  const [formError, setFormError] = useState<string | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<TeamSummary | null>(null);
  const [selectedTeamId, setSelectedTeamId] = useState<number | null>(null);

  // Member add form inside the drawer
  const [memberUserId, setMemberUserId] = useState<string>('');
  const [memberIsLead, setMemberIsLead] = useState(false);
  const [memberExpiresAt, setMemberExpiresAt] = useState('');
  const [bulkAddMode, setBulkAddMode] = useState(false);
  const [bulkAddUserIds, setBulkAddUserIds] = useState<number[]>([]);
  const [selectedMemberIds, setSelectedMemberIds] = useState<Set<number>>(new Set());
  const [draftRoleIds, setDraftRoleIds] = useState<number[] | null>(null);
  const [drawerError, setDrawerError] = useState<string | null>(null);

  const teamsQuery = useTeams(includeInactive);
  const detailQuery = useTeamDetail(selectedTeamId);
  const createTeamMutation = useCreateTeam();
  const updateTeamMutation = useUpdateTeam();
  const deleteTeamMutation = useDeleteTeam();
  const addMemberMutation = useAddTeamMember();
  const bulkMembersMutation = useBulkTeamMembers?.() ?? {
    mutateAsync: async () => ({ action: 'add', succeeded: [], failed: [] }),
    isPending: false,
  };
  const removeMemberMutation = useRemoveTeamMember();
  const replaceRolesMutation = useReplaceTeamRoles();

  const teams = teamsQuery.data ?? [];
  const detail = detailQuery.data;

  const selectedRoleIds = useMemo(
    () => draftRoleIds ?? detail?.roles.map((r) => r.role_id) ?? [],
    [draftRoleIds, detail?.roles],
  );

  const availableUsers = useMemo(() => {
    const memberIds = new Set((detail?.members ?? []).map((m) => m.user_id));
    return users.filter((u) => !memberIds.has(Number(u.id)));
  }, [users, detail?.members]);

  const handleOpenCreate = () => {
    setEditingTeam(null);
    setFormState(EMPTY_TEAM_FORM);
    setFormError(null);
    setFormOpen(true);
  };

  const handleOpenEdit = (team: TeamSummary) => {
    setEditingTeam(team);
    setFormState({
      code: team.code,
      name: team.name,
      description: team.description ?? '',
      is_active: team.is_active,
    });
    setFormError(null);
    setFormOpen(true);
  };

  const handleCloseForm = () => {
    setFormOpen(false);
    setEditingTeam(null);
    setFormState(EMPTY_TEAM_FORM);
    setFormError(null);
  };

  const handleSaveTeam = async () => {
    const name = formState.name.trim();
    const code = formState.code.trim();
    if (!editingTeam && !code) {
      setFormError(t('rbac.teams.codeRequired'));
      return;
    }
    if (!name) {
      setFormError(t('rbac.teams.nameRequired'));
      return;
    }
    setFormError(null);
    try {
      if (editingTeam) {
        await updateTeamMutation.mutateAsync({
          teamId: editingTeam.id,
          input: {
            name,
            description: formState.description.trim() || null,
            is_active: formState.is_active,
          },
        });
        emitApiNotification({
          message: t('rbac.teams.updated', { name }),
          severity: 'success',
        });
      } else {
        await createTeamMutation.mutateAsync({
          code,
          name,
          description: formState.description.trim() || null,
        });
        emitApiNotification({
          message: t('rbac.teams.created', { name }),
          severity: 'success',
        });
      }
      handleCloseForm();
    } catch (err) {
      setFormError(errorMessage(err, t('rbac.teams.saveFailed')));
    }
  };

  const handleConfirmDelete = async () => {
    if (!deleteTarget) return;
    try {
      await deleteTeamMutation.mutateAsync(deleteTarget.id);
      emitApiNotification({
        message: t('rbac.teams.deleted', { name: deleteTarget.name }),
        severity: 'success',
      });
      if (selectedTeamId === deleteTarget.id) {
        setSelectedTeamId(null);
      }
      setDeleteTarget(null);
    } catch (err) {
      emitApiNotification({
        message: errorMessage(err, t('rbac.teams.deleteFailed')),
        severity: 'error',
      });
    }
  };

  const handleAddMember = async () => {
    if (selectedTeamId == null || !memberUserId) return;
    setDrawerError(null);
    try {
      await addMemberMutation.mutateAsync({
        teamId: selectedTeamId,
        input: {
          user_id: Number(memberUserId),
          is_lead: memberIsLead,
          expires_at: memberExpiresAt ? new Date(memberExpiresAt).toISOString() : null,
        },
      });
      setMemberUserId('');
      setMemberIsLead(false);
      setMemberExpiresAt('');
      emitApiNotification({ message: t('rbac.teams.memberAdded'), severity: 'success' });
    } catch (err) {
      setDrawerError(errorMessage(err, t('rbac.teams.memberAddFailed')));
    }
  };

  const handleRemoveMember = async (memberUserIdToRemove: number) => {
    if (selectedTeamId == null) return;
    setDrawerError(null);
    try {
      await removeMemberMutation.mutateAsync({
        teamId: selectedTeamId,
        memberUserId: memberUserIdToRemove,
      });
      setSelectedMemberIds((prev) => {
        const next = new Set(prev);
        next.delete(memberUserIdToRemove);
        return next;
      });
      emitApiNotification({ message: t('rbac.teams.memberRemoved'), severity: 'success' });
    } catch (err) {
      setDrawerError(errorMessage(err, t('rbac.teams.memberRemoveFailed')));
    }
  };

  const handleBulkAddMembers = async () => {
    if (selectedTeamId == null || bulkAddUserIds.length === 0) return;
    setDrawerError(null);
    try {
      const res = await bulkMembersMutation.mutateAsync({
        teamId: selectedTeamId,
        input: {
          action: 'add',
          user_ids: bulkAddUserIds,
          is_lead: memberIsLead,
          expires_at: memberExpiresAt ? new Date(memberExpiresAt).toISOString() : null,
        },
      });
      setBulkAddUserIds([]);
      setBulkAddMode(false);
      setMemberIsLead(false);
      setMemberExpiresAt('');
      emitApiNotification({
        message: t('rbac.teams.bulkAdded', {
          succeeded: res.succeeded.length,
          failed: res.failed.length,
        }),
        severity: res.failed.length > 0 ? 'warning' : 'success',
      });
    } catch (err) {
      setDrawerError(errorMessage(err, t('rbac.teams.memberAddFailed')));
    }
  };

  const handleBulkRemoveMembers = async () => {
    if (selectedTeamId == null || selectedMemberIds.size === 0) return;
    setDrawerError(null);
    try {
      const res = await bulkMembersMutation.mutateAsync({
        teamId: selectedTeamId,
        input: {
          action: 'remove',
          user_ids: Array.from(selectedMemberIds),
        },
      });
      setSelectedMemberIds(new Set());
      emitApiNotification({
        message: t('rbac.teams.bulkRemoved', {
          succeeded: res.succeeded.length,
          failed: res.failed.length,
        }),
        severity: res.failed.length > 0 ? 'warning' : 'success',
      });
    } catch (err) {
      setDrawerError(errorMessage(err, t('rbac.teams.memberRemoveFailed')));
    }
  };

  const handleSaveTeamRoles = async () => {
    if (selectedTeamId == null) return;
    setDrawerError(null);
    try {
      await replaceRolesMutation.mutateAsync({
        teamId: selectedTeamId,
        input: { role_ids: selectedRoleIds },
      });
      setDraftRoleIds(null);
      emitApiNotification({ message: t('rbac.teams.rolesSaved'), severity: 'success' });
    } catch (err) {
      setDrawerError(errorMessage(err, t('rbac.teams.rolesSaveFailed')));
    }
  };

  const columns = useMemo<ColumnDef<TeamSummary, unknown>[]>(
    () => [
      {
        id: 'code',
        header: t('rbac.teams.colCode'),
        accessorFn: (row) => row.code,
        cell: (info) => (
          <Typography sx={{ fontFamily: 'JetBrains Mono, monospace', fontWeight: 600, fontSize: 13 }}>
            {String(info.getValue() ?? '')}
          </Typography>
        ),
      },
      {
        id: 'name',
        header: t('rbac.teams.colName'),
        accessorFn: (row) => row.name,
        cell: (info) => (
          <Box>
            <Typography sx={{ fontWeight: 600 }}>{info.row.original.name}</Typography>
            {info.row.original.description && (
              <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                {info.row.original.description}
              </Typography>
            )}
          </Box>
        ),
      },
      {
        id: 'member_count',
        header: t('rbac.teams.colMembers'),
        accessorFn: (row) => row.member_count,
        meta: { align: 'right' },
      },
      {
        id: 'role_count',
        header: t('rbac.teams.colRoles'),
        accessorFn: (row) => row.role_count,
        meta: { align: 'right' },
      },
      {
        id: 'status',
        header: t('common:field.status'),
        accessorFn: (row) =>
          row.is_active ? t('status:generic.active') : t('status:generic.inactive'),
        cell: (info) => (
          <Chip
            size="small"
            label={
              info.row.original.is_active
                ? t('status:generic.active')
                : t('status:generic.inactive')
            }
            color={info.row.original.is_active ? 'success' : 'default'}
            variant={info.row.original.is_active ? 'filled' : 'outlined'}
          />
        ),
      },
      {
        id: 'updated_at',
        header: t('common:field.updatedAt'),
        accessorFn: (row) => (row.updated_at ? new Date(row.updated_at).getTime() : 0),
        cell: (info) => {
          const ts = info.getValue() as number;
          return ts ? formatHotelDate(new Date(ts), '-') : '-';
        },
      },
      {
        id: 'actions',
        header: t('common:field.actions'),
        enableSorting: false,
        enableColumnFilter: false,
        meta: { align: 'right', stopRowClick: true },
        cell: (info) => (
          <Box sx={{ display: 'inline-flex', gap: 0.5 }}>
            <Tooltip title={t('rbac.teams.editTeam')}>
              <IconButton
                size="small"
                aria-label={t('rbac.teams.editTeamNamed', { name: info.row.original.name })}
                onClick={() => handleOpenEdit(info.row.original)}
              >
                <EditIcon fontSize="small" />
              </IconButton>
            </Tooltip>
            <Tooltip title={t('rbac.teams.deleteTeam')}>
              <IconButton
                size="small"
                color="error"
                aria-label={t('rbac.teams.deleteTeamNamed', { name: info.row.original.name })}
                onClick={() => setDeleteTarget(info.row.original)}
              >
                <DeleteIcon fontSize="small" />
              </IconButton>
            </Tooltip>
          </Box>
        ),
      },
    ],
    [t],
  );

  const detailContent = (
    <Box sx={{ display: 'flex', flexDirection: 'column', gap: 2.5 }}>
      {detailQuery.isLoading ? (
        <LogoLoader variant="inline" />
      ) : detailQuery.isError ? (
        <Alert severity="error">
          {errorMessage(detailQuery.error, t('rbac.teams.loadDetailFailed'))}
        </Alert>
      ) : detail ? (
        <>
          {drawerError && <Alert severity="error">{drawerError}</Alert>}

          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 1 }}>
            <Box>
              <Typography variant="subtitle2" sx={{ color: 'text.secondary', fontFamily: 'JetBrains Mono, monospace' }}>
                {detail.team.code}
              </Typography>
              {detail.team.description && (
                <Typography variant="body2" sx={{ color: 'text.secondary', mt: 0.5 }}>
                  {detail.team.description}
                </Typography>
              )}
            </Box>
            <Chip
              size="small"
              label={detail.team.is_active ? t('status:generic.active') : t('status:generic.inactive')}
              color={detail.team.is_active ? 'success' : 'default'}
              variant={detail.team.is_active ? 'filled' : 'outlined'}
            />
          </Box>

          <Divider />

          {/* Assigned Roles */}
          <Box>
            <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 1, display: 'flex', alignItems: 'center', gap: 1 }}>
              <SecurityIcon fontSize="small" color="primary" />
              {t('rbac.teams.rolesSection')}
            </Typography>
            <FormControl fullWidth size="small">
              <InputLabel id="team-roles-select-label">{t('rbac.roles')}</InputLabel>
              <Select
                labelId="team-roles-select-label"
                multiple
                value={selectedRoleIds}
                onChange={(e) => {
                  const val = e.target.value;
                  setDraftRoleIds(Array.isArray(val) ? val.map(Number) : []);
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
                    <Checkbox checked={selectedRoleIds.includes(role.id)} />
                    <ListItemText primary={role.name} secondary={role.description} />
                  </MenuItem>
                ))}
              </Select>
            </FormControl>
            <Box sx={{ mt: 1.5, display: 'flex', justifyContent: 'flex-end' }}>
              <Button
                variant="contained"
                size="small"
                onClick={handleSaveTeamRoles}
                disabled={replaceRolesMutation.isPending}
                startIcon={replaceRolesMutation.isPending ? <CircularProgress size={16} /> : null}
              >
                {t('rbac.teams.saveRoles')}
              </Button>
            </Box>
          </Box>

          <Divider />

          {/* Members */}
          <Box>
            <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 1.5, gap: 1, flexWrap: 'wrap' }}>
              <Typography variant="subtitle1" sx={{ fontWeight: 600, display: 'flex', alignItems: 'center', gap: 1 }}>
                <GroupsIcon fontSize="small" color="primary" />
                {t('rbac.teams.membersSection', { count: detail.members.length })}
              </Typography>
              <Button
                size="small"
                variant={bulkAddMode ? 'contained' : 'outlined'}
                onClick={() => {
                  setBulkAddMode((v) => !v);
                  setBulkAddUserIds([]);
                }}
              >
                {bulkAddMode ? t('rbac.teams.singleAddMode') : t('rbac.teams.bulkAddMode')}
              </Button>
            </Box>

            <Stack spacing={1.5} sx={{ mb: 2, p: 1.5, borderRadius: 2, border: '1px solid var(--hotel-border)', bgcolor: 'var(--hotel-surface-raised)' }}>
              {bulkAddMode ? (
                <FormControl fullWidth size="small">
                  <InputLabel id="team-bulk-add-member-label">{t('rbac.teams.selectMultipleStaff')}</InputLabel>
                  <Select
                    labelId="team-bulk-add-member-label"
                    multiple
                    value={bulkAddUserIds}
                    onChange={(e) => {
                      const val = e.target.value;
                      setBulkAddUserIds(Array.isArray(val) ? val.map(Number) : []);
                    }}
                    input={<OutlinedInput label={t('rbac.teams.selectMultipleStaff')} />}
                    renderValue={(selected) =>
                      availableUsers
                        .filter((u) => selected.includes(Number(u.id)))
                        .map((u) => u.full_name || u.username)
                        .join(', ')
                    }
                  >
                    {availableUsers.map((u) => (
                      <MenuItem key={u.id} value={Number(u.id)}>
                        <Checkbox checked={bulkAddUserIds.includes(Number(u.id))} />
                        <ListItemText
                          primary={u.full_name ? `${u.full_name} (@${u.username})` : u.username}
                        />
                      </MenuItem>
                    ))}
                  </Select>
                </FormControl>
              ) : (
                <FormControl fullWidth size="small">
                  <InputLabel id="team-add-member-label">{t('rbac.teams.selectStaff')}</InputLabel>
                  <Select
                    labelId="team-add-member-label"
                    value={memberUserId}
                    onChange={(e) => setMemberUserId(String(e.target.value))}
                    label={t('rbac.teams.selectStaff')}
                  >
                    {availableUsers.map((u) => (
                      <MenuItem key={u.id} value={String(u.id)}>
                        {u.full_name ? `${u.full_name} (@${u.username})` : u.username}
                      </MenuItem>
                    ))}
                  </Select>
                </FormControl>
              )}
              <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5} sx={{ alignItems: { sm: 'center' } }}>
                <FormControlLabel
                  control={
                    <Switch
                      size="small"
                      checked={memberIsLead}
                      onChange={(e) => setMemberIsLead(e.target.checked)}
                    />
                  }
                  label={t('rbac.teams.isLead')}
                />
                <TextField
                  size="small"
                  type="datetime-local"
                  label={t('rbac.teams.expiresAt')}
                  value={memberExpiresAt}
                  onChange={(e) => setMemberExpiresAt(e.target.value)}
                  slotProps={{ inputLabel: { shrink: true } }}
                  sx={{ flex: 1 }}
                />
              </Stack>
              {bulkAddMode ? (
                <Button
                  variant="contained"
                  size="small"
                  startIcon={bulkMembersMutation.isPending ? <CircularProgress size={16} /> : <PersonAddIcon />}
                  onClick={handleBulkAddMembers}
                  disabled={bulkAddUserIds.length === 0 || bulkMembersMutation.isPending}
                >
                  {t('rbac.teams.bulkAddSubmit', { count: bulkAddUserIds.length })}
                </Button>
              ) : (
                <Button
                  variant="outlined"
                  size="small"
                  startIcon={addMemberMutation.isPending ? <CircularProgress size={16} /> : <PersonAddIcon />}
                  onClick={handleAddMember}
                  disabled={!memberUserId || addMemberMutation.isPending}
                >
                  {t('rbac.teams.addMember')}
                </Button>
              )}
            </Stack>

            {detail.members.length > 0 && selectedMemberIds.size > 0 && (
              <Box
                sx={{
                  mb: 1.5,
                  p: 1,
                  borderRadius: 1.5,
                  border: '1px solid var(--hotel-danger)',
                  bgcolor: 'var(--hotel-danger-bg)',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 1,
                }}
              >
                <Typography variant="caption" sx={{ fontWeight: 700 }}>
                  {t('rbac.teams.bulkSelectedCount', { count: selectedMemberIds.size })}
                </Typography>
                <Button
                  size="small"
                  color="error"
                  variant="contained"
                  disabled={bulkMembersMutation.isPending}
                  onClick={handleBulkRemoveMembers}
                >
                  {t('rbac.teams.bulkRemoveSubmit', { count: selectedMemberIds.size })}
                </Button>
              </Box>
            )}

            {detail.members.length === 0 ? (
              <Typography variant="body2" sx={{ color: 'text.secondary', py: 2, textAlign: 'center' }}>
                {t('rbac.teams.noMembers')}
              </Typography>
            ) : (
              <List disablePadding>
                {detail.members.map((m) => (
                  <ListItem
                    key={m.user_id}
                    divider
                    secondaryAction={
                      <Tooltip title={t('rbac.teams.removeMember')}>
                        <IconButton
                          edge="end"
                          size="small"
                          color="error"
                          aria-label={t('rbac.teams.removeMemberNamed', { name: m.username })}
                          onClick={() => handleRemoveMember(m.user_id)}
                          disabled={removeMemberMutation.isPending}
                        >
                          <PersonRemoveIcon fontSize="small" />
                        </IconButton>
                      </Tooltip>
                    }
                  >
                    <Checkbox
                      size="small"
                      checked={selectedMemberIds.has(m.user_id)}
                      onChange={() => {
                        setSelectedMemberIds((prev) => {
                          const next = new Set(prev);
                          if (next.has(m.user_id)) next.delete(m.user_id);
                          else next.add(m.user_id);
                          return next;
                        });
                      }}
                      slotProps={{ input: { 'aria-label': t('rbac.teams.selectMemberNamed', { name: m.username }) } }}
                      sx={{ mr: 0.5 }}
                    />
                    <ListItemText
                      primary={
                        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
                          <Typography variant="body2" sx={{ fontWeight: 600 }}>
                            {m.full_name || m.username}
                          </Typography>
                          {m.is_lead && (
                            <Chip size="small" color="primary" label={t('rbac.teams.leadBadge')} />
                          )}
                        </Box>
                      }
                      secondary={
                        <>
                          {m.email}
                          {m.expires_at
                            ? ` · ${t('rbac.teams.expiresOn', { date: formatHotelDateTime(m.expires_at, '-', locale) })}`
                            : ''}
                        </>
                      }
                    />
                  </ListItem>
                ))}
              </List>
            )}
          </Box>
        </>
      ) : null}
    </Box>
  );

  return (
    <Box>
      {/* Header */}
      <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', mb: 3, gap: 2 }}>
        <Box>
          <Typography variant="h6" sx={{ fontWeight: 600 }}>
            {t('rbac.teams.title')}
          </Typography>
          <Typography variant="body2" sx={{ color: 'text.secondary' }}>
            {t('rbac.teams.subtitle')}
          </Typography>
        </Box>
        <Box sx={{ display: 'flex', gap: 1.5, alignItems: 'center', flexWrap: 'wrap', width: { xs: '100%', sm: 'auto' } }}>
          <FormControlLabel
            control={
              <Switch
                size="small"
                checked={includeInactive}
                onChange={(e) => setIncludeInactive(e.target.checked)}
              />
            }
            label={t('rbac.teams.includeInactive')}
          />
          <TextField
            size="small"
            placeholder={t('rbac.teams.searchPlaceholder')}
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            sx={{ width: { xs: '100%', sm: 220 } }}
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
          <Button variant="contained" startIcon={<AddIcon />} onClick={handleOpenCreate}>
            {t('rbac.teams.newTeam')}
          </Button>
        </Box>
      </Box>

      {teamsQuery.isError && (
        <Alert severity="error" sx={{ mb: 2 }}>
          {errorMessage(teamsQuery.error, t('rbac.teams.loadFailed'))}
        </Alert>
      )}

      <DataTable<TeamSummary>
        data={teams}
        columns={columns}
        loading={teamsQuery.isLoading}
        globalFilter={searchQuery}
        emptyMessage={t('rbac.teams.empty')}
        onRowClick={(team) => {
          setDrawerError(null);
          setDraftRoleIds(null);
          setSelectedTeamId(team.id);
        }}
        getRowId={(row) => String(row.id)}
        renderMobileCard={(team) => (
          <Box>
            <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 1 }}>
              <Box sx={{ minWidth: 0 }}>
                <Typography sx={{ fontWeight: 600 }}>{team.name}</Typography>
                <Typography variant="caption" sx={{ fontFamily: 'JetBrains Mono, monospace', color: 'text.secondary' }}>
                  {team.code}
                </Typography>
              </Box>
              <Chip
                size="small"
                label={team.is_active ? t('status:generic.active') : t('status:generic.inactive')}
                color={team.is_active ? 'success' : 'default'}
                variant={team.is_active ? 'filled' : 'outlined'}
              />
            </Box>
            <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', mt: 1 }}>
              <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                {t('rbac.teams.mobileMeta', { members: team.member_count, roles: team.role_count })}
              </Typography>
              <Box sx={{ display: 'inline-flex', gap: 0.5 }} onClick={(e) => e.stopPropagation()}>
                <IconButton
                  size="small"
                  aria-label={t('rbac.teams.editTeamNamed', { name: team.name })}
                  onClick={() => handleOpenEdit(team)}
                >
                  <EditIcon fontSize="small" />
                </IconButton>
                <IconButton
                  size="small"
                  color="error"
                  aria-label={t('rbac.teams.deleteTeamNamed', { name: team.name })}
                  onClick={() => setDeleteTarget(team)}
                >
                  <DeleteIcon fontSize="small" />
                </IconButton>
              </Box>
            </Box>
          </Box>
        )}
      />

      {/* Create / Edit Team Dialog */}
      <Dialog open={formOpen} onClose={handleCloseForm} maxWidth="sm" fullWidth fullScreen={isPhone}>
        <DialogTitle>
          {editingTeam ? t('rbac.teams.editTitle') : t('rbac.teams.createTitle')}
        </DialogTitle>
        <DialogContent>
          {formError && (
            <Alert severity="error" sx={{ mb: 2, mt: 1 }}>
              {formError}
            </Alert>
          )}
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label={t('rbac.teams.code')}
              value={formState.code}
              onChange={(e) => setFormState((prev) => ({ ...prev, code: e.target.value }))}
              required
              disabled={!!editingTeam}
              fullWidth
              helperText={t('rbac.teams.codeHelp')}
            />
            <TextField
              label={t('rbac.teams.name')}
              value={formState.name}
              onChange={(e) => setFormState((prev) => ({ ...prev, name: e.target.value }))}
              required
              fullWidth
            />
            <TextField
              label={t('common:field.description')}
              value={formState.description}
              onChange={(e) => setFormState((prev) => ({ ...prev, description: e.target.value }))}
              multiline
              rows={2}
              fullWidth
            />
            {editingTeam && (
              <FormControlLabel
                control={
                  <Switch
                    checked={formState.is_active}
                    onChange={(e) =>
                      setFormState((prev) => ({ ...prev, is_active: e.target.checked }))
                    }
                    color="success"
                  />
                }
                label={t('status:generic.active')}
              />
            )}
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button
            onClick={handleCloseForm}
            disabled={createTeamMutation.isPending || updateTeamMutation.isPending}
          >
            {t('common:actions.cancel')}
          </Button>
          <Button
            variant="contained"
            onClick={handleSaveTeam}
            disabled={createTeamMutation.isPending || updateTeamMutation.isPending}
            startIcon={
              createTeamMutation.isPending || updateTeamMutation.isPending ? (
                <CircularProgress size={16} />
              ) : null
            }
          >
            {editingTeam ? t('common:actions.save') : t('common:actions.create')}
          </Button>
        </DialogActions>
      </Dialog>

      {/* Delete Confirmation Dialog */}
      <Dialog open={!!deleteTarget} onClose={() => setDeleteTarget(null)} maxWidth="xs" fullWidth>
        <DialogTitle>{t('rbac.teams.deleteTitle')}</DialogTitle>
        <DialogContent>
          <Typography>
            {t('rbac.teams.deleteConfirm', { name: deleteTarget?.name ?? '' })}
          </Typography>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setDeleteTarget(null)} disabled={deleteTeamMutation.isPending}>
            {t('common:actions.cancel')}
          </Button>
          <Button
            variant="contained"
            color="error"
            onClick={handleConfirmDelete}
            disabled={deleteTeamMutation.isPending}
            startIcon={
              deleteTeamMutation.isPending ? <CircularProgress size={16} /> : <DeleteIcon />
            }
          >
            {t('common:actions.delete')}
          </Button>
        </DialogActions>
      </Dialog>

      {/* Team Members & Roles Drawer / BottomSheet */}
      {isPhone ? (
        <BottomSheet
          open={selectedTeamId != null}
          onClose={() => {
            setSelectedTeamId(null);
            setDraftRoleIds(null);
          }}
          title={detail?.team.name ?? t('rbac.teams.drawerTitle')}
        >
          {detailContent}
        </BottomSheet>
      ) : (
        <Drawer
          anchor="right"
          open={selectedTeamId != null}
          onClose={() => {
            setSelectedTeamId(null);
            setDraftRoleIds(null);
          }}
          slotProps={{ paper: { sx: { width: { sm: 460 }, p: 3 } } }}
        >
          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 2 }}>
            <Typography variant="h6" sx={{ fontWeight: 700 }}>
              {detail?.team.name ?? t('rbac.teams.drawerTitle')}
            </Typography>
            <IconButton
              aria-label={t('common:actions.close')}
              onClick={() => {
                setSelectedTeamId(null);
                setDraftRoleIds(null);
              }}
              size="small"
            >
              <CloseIcon fontSize="small" />
            </IconButton>
          </Box>
          {detailContent}
        </Drawer>
      )}
    </Box>
  );
};

export default TeamsTab;
