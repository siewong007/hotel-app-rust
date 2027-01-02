import React, { useMemo, useState } from 'react';
import {
  Box,
  Chip,
  FormControlLabel,
  InputAdornment,
  Paper,
  Switch,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableRow,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  CheckCircle as CheckIcon,
  RadioButtonUnchecked as UncheckedIcon,
  Search as SearchIcon,
} from '@mui/icons-material';
import type { Permission } from '../../../../types';
import type { RoleExtended } from '../../../../api/admin.service';
import type { RolePermissionMap } from './types';
import { useTranslation } from '../../../../i18n';

export interface RolePresetDefinition {
  id: 'front_desk' | 'housekeeping' | 'night_audit' | 'read_only';
  labelKey: string;
  matchPermission: (perm: Permission) => boolean;
}

export const ROLE_PRESETS: RolePresetDefinition[] = [
  {
    id: 'front_desk',
    labelKey: 'rbac.presets.frontDesk',
    matchPermission: (p) =>
      ['bookings', 'guests', 'rooms', 'payments', 'invoices', 'ekyc', 'navigation'].includes(
        p.resource.split(':')[0],
      ) && p.action !== 'delete',
  },
  {
    id: 'housekeeping',
    labelKey: 'rbac.presets.housekeeping',
    matchPermission: (p) =>
      ['housekeeping', 'lost_and_found', 'maintenance'].includes(p.resource.split(':')[0]) ||
      (p.resource === 'rooms' && ['read', 'update'].includes(p.action)) ||
      p.name === 'navigation_room_management:read' ||
      p.name === 'navigation_housekeeping:read',
  },
  {
    id: 'night_audit',
    labelKey: 'rbac.presets.nightAudit',
    matchPermission: (p) =>
      ['night_audit', 'ledgers', 'invoices', 'payments', 'reports', 'analytics'].includes(
        p.resource.split(':')[0],
      ) || p.action === 'read',
  },
  {
    id: 'read_only',
    labelKey: 'rbac.presets.readOnly',
    matchPermission: (p) => p.action === 'read',
  },
];

interface RolesMatrixViewProps {
  roles: RoleExtended[];
  permissions: Permission[];
  rolePermissionMap: RolePermissionMap;
  onSelectRole: (roleId: number) => void;
}

export const RolesMatrixView: React.FC<RolesMatrixViewProps> = ({
  roles,
  permissions,
  rolePermissionMap,
  onSelectRole,
}) => {
  const { t } = useTranslation('admin');
  const [search, setSearch] = useState('');
  const [differencesOnly, setDifferencesOnly] = useState(false);

  const sortedRoles = useMemo(
    () => [...roles].sort((a, b) => (b.priority ?? 0) - (a.priority ?? 0) || a.name.localeCompare(b.name)),
    [roles],
  );

  const visiblePermissions = useMemo(() => {
    const q = search.trim().toLowerCase();
    return permissions
      .filter((p) => {
        if (
          q &&
          !`${p.name} ${p.resource} ${p.action} ${p.description ?? ''}`.toLowerCase().includes(q)
        ) {
          return false;
        }
        if (differencesOnly && sortedRoles.length > 1) {
          const first = rolePermissionMap[sortedRoles[0].id]?.has(p.id) ?? false;
          const allSame = sortedRoles.every(
            (r) => (rolePermissionMap[r.id]?.has(p.id) ?? false) === first,
          );
          if (allSame) return false;
        }
        return true;
      })
      .sort((a, b) => a.name.localeCompare(b.name));
  }, [differencesOnly, permissions, rolePermissionMap, search, sortedRoles]);

  return (
    <Paper
      variant="outlined"
      sx={{
        borderRadius: '14px',
        bgcolor: 'var(--hotel-surface)',
        borderColor: 'var(--hotel-border)',
        overflow: 'hidden',
      }}
    >
      <Box
        sx={{
          p: 2,
          borderBottom: '1px solid var(--hotel-border)',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          flexWrap: 'wrap',
          gap: 1.5,
        }}
      >
        <Box>
          <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
            {t('rbac.matrix.title')}
          </Typography>
          <Typography variant="caption" color="text.secondary">
            {t('rbac.matrix.subtitle', {
              perms: visiblePermissions.length,
              roles: sortedRoles.length,
            })}
          </Typography>
        </Box>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.5, flexWrap: 'wrap' }}>
          <FormControlLabel
            control={
              <Switch
                size="small"
                checked={differencesOnly}
                onChange={(e) => setDifferencesOnly(e.target.checked)}
              />
            }
            label={t('rbac.matrix.differencesOnly')}
          />
          <TextField
            size="small"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={t('rbac.searchPermissionsDetail')}
            sx={{ minWidth: 240 }}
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
        </Box>
      </Box>

      <TableContainer sx={{ maxHeight: 620 }}>
        <Table size="small" stickyHeader>
          <TableHead>
            <TableRow>
              <TableCell
                sx={{
                  fontWeight: 700,
                  minWidth: 240,
                  position: 'sticky',
                  left: 0,
                  zIndex: 3,
                  bgcolor: 'var(--hotel-surface-raised)',
                }}
              >
                {t('rbac.matrix.colPermission')}
              </TableCell>
              {sortedRoles.map((role) => (
                <TableCell
                  key={role.id}
                  align="center"
                  sx={{ minWidth: 110, bgcolor: 'var(--hotel-surface-raised)', cursor: 'pointer' }}
                  onClick={() => onSelectRole(role.id)}
                >
                  <Tooltip title={role.description || role.name}>
                    <Box>
                      <Typography variant="caption" sx={{ fontWeight: 700, display: 'block' }}>
                        {role.display_name || role.name}
                      </Typography>
                      <Chip
                        size="small"
                        label={`P${role.priority ?? 0}`}
                        variant="outlined"
                        sx={{ height: 18, fontSize: 10, mt: 0.25 }}
                      />
                    </Box>
                  </Tooltip>
                </TableCell>
              ))}
            </TableRow>
          </TableHead>
          <TableBody>
            {visiblePermissions.length === 0 ? (
              <TableRow>
                <TableCell colSpan={sortedRoles.length + 1} align="center" sx={{ py: 4 }}>
                  <Typography variant="body2" color="text.secondary">
                    {t('rbac.noPermsMatch')}
                  </Typography>
                </TableCell>
              </TableRow>
            ) : (
              visiblePermissions.map((perm) => (
                <TableRow key={perm.id} hover>
                  <TableCell
                    sx={{
                      position: 'sticky',
                      left: 0,
                      bgcolor: 'var(--hotel-surface)',
                      zIndex: 1,
                    }}
                  >
                    <Typography
                      variant="body2"
                      sx={{ fontFamily: 'JetBrains Mono, monospace', fontWeight: 600, fontSize: 12 }}
                    >
                      {perm.name}
                    </Typography>
                    {perm.description && (
                      <Typography variant="caption" color="text.secondary" sx={{ display: 'block' }}>
                        {perm.description}
                      </Typography>
                    )}
                  </TableCell>
                  {sortedRoles.map((role) => {
                    const granted = rolePermissionMap[role.id]?.has(perm.id) ?? false;
                    return (
                      <TableCell key={`${perm.id}-${role.id}`} align="center">
                        {granted ? (
                          <CheckIcon
                            fontSize="small"
                            sx={{ color: 'var(--hotel-success)' }}
                            aria-label={t('rbac.matrix.grantedAria', {
                              role: role.name,
                              perm: perm.name,
                            })}
                          />
                        ) : (
                          <UncheckedIcon
                            fontSize="small"
                            sx={{ color: 'var(--hotel-text-disabled)' }}
                            aria-label={t('rbac.matrix.deniedAria', {
                              role: role.name,
                              perm: perm.name,
                            })}
                          />
                        )}
                      </TableCell>
                    );
                  })}
                </TableRow>
              ))
            )}
          </TableBody>
        </Table>
      </TableContainer>
    </Paper>
  );
};

export default RolesMatrixView;
