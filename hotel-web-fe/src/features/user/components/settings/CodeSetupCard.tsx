import React, { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Card,
  CardContent,
  Checkbox,
  Chip,
  CircularProgress,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControl,
  FormControlLabel,
  Grid,
  IconButton,
  InputLabel,
  List,
  ListItemButton,
  ListItemText,
  MenuItem,
  Select,
  Stack,
  Switch,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  Add as AddIcon,
  ArrowDownward as ArrowDownIcon,
  ArrowUpward as ArrowUpIcon,
  DeleteOutlined as DeleteIcon,
  Edit as EditIcon,
} from '@mui/icons-material';
import type { CodeGroupSummary, CodeItem } from '../../../../api/codes.service';
import { useConfirm } from '../../../../components/common/ConfirmProvider';
import { useTranslation } from '../../../../i18n';
import { errorMessage } from '../../../../utils/errorMessage';
import {
  useCodeGroupsQuery,
  useCodeItemsQuery,
  useCreateCodeGroupMutation,
  useCreateCodeItemMutation,
  useDeleteCodeItemMutation,
  useReorderCodeItemsMutation,
  useUpdateCodeItemMutation,
} from '../../hooks/useCodeSetupQueries';

const RESTRICTED_FINANCIAL_GROUPS = new Set([
  'PAYMENT_METHOD',
  'DEPARTMENT_CODE',
  'TRANSACTION_CODE',
]);

interface CodeSetupCardProps {
  canEdit: boolean;
  canManage: boolean;
}

interface ItemDraft {
  code: string;
  label: string;
  labelEn: string;
  labelMs: string;
  labelZh: string;
  labelZhTw: string;
  shortCode: string;
  parentItemId: number | '';
  isDefault: boolean;
  isActive: boolean;
  effectiveFrom: string;
  effectiveTo: string;
}

const emptyItemDraft = (): ItemDraft => ({
  code: '',
  label: '',
  labelEn: '',
  labelMs: '',
  labelZh: '',
  labelZhTw: '',
  shortCode: '',
  parentItemId: '',
  isDefault: false,
  isActive: true,
  effectiveFrom: '',
  effectiveTo: '',
});

const itemToDraft = (item: CodeItem): ItemDraft => ({
  code: item.code,
  label: item.label,
  labelEn: item.labels.en ?? item.label,
  labelMs: item.labels.ms ?? '',
  labelZh: item.labels.zh ?? '',
  labelZhTw: item.labels['zh-TW'] ?? '',
  shortCode: item.short_code ?? '',
  parentItemId: item.parent_item_id ?? '',
  isDefault: item.is_default,
  isActive: item.is_active,
  effectiveFrom: item.effective_from ?? '',
  effectiveTo: item.effective_to ?? '',
});

const CodeSetupCard: React.FC<CodeSetupCardProps> = ({ canEdit, canManage }) => {
  const { t } = useTranslation('admin');
  const confirm = useConfirm();

  const [selectedGroupCode, setSelectedGroupCode] = useState<string>('');
  const [searchTerm, setSearchTerm] = useState('');
  const [showInactive, setShowInactive] = useState(true);
  const [feedback, setFeedback] = useState<{ type: 'success' | 'error'; text: string } | null>(null);

  const [groupDialogOpen, setGroupDialogOpen] = useState(false);
  const [newGroupCode, setNewGroupCode] = useState('');
  const [newGroupName, setNewGroupName] = useState('');
  const [newGroupDescription, setNewGroupDescription] = useState('');
  const [newGroupPublic, setNewGroupPublic] = useState(false);

  const [itemDialogOpen, setItemDialogOpen] = useState(false);
  const [editingItem, setEditingItem] = useState<CodeItem | null>(null);
  const [draft, setDraft] = useState<ItemDraft>(emptyItemDraft);

  const groupsQuery = useCodeGroupsQuery();
  const groups = useMemo(() => groupsQuery.data ?? [], [groupsQuery.data]);

  const activeGroup: CodeGroupSummary | null = useMemo(() => {
    if (groups.length === 0) return null;
    if (selectedGroupCode) {
      const found = groups.find((g) => g.group_code === selectedGroupCode);
      if (found) return found;
    }
    return groups[0];
  }, [groups, selectedGroupCode]);

  const groupCode = activeGroup?.group_code ?? '';
  const itemsQuery = useCodeItemsQuery(groupCode || null, showInactive);
  const parentItemsQuery = useCodeItemsQuery(activeGroup?.parent_group_code ?? null, false);

  const createGroupMutation = useCreateCodeGroupMutation();
  const createItemMutation = useCreateCodeItemMutation(groupCode);
  const updateItemMutation = useUpdateCodeItemMutation(groupCode);
  const reorderItemsMutation = useReorderCodeItemsMutation(groupCode);
  const deleteItemMutation = useDeleteCodeItemMutation(groupCode);

  const isGroupRestricted = Boolean(
    activeGroup &&
      ((activeGroup.is_system && !activeGroup.allow_custom_items) ||
        RESTRICTED_FINANCIAL_GROUPS.has(activeGroup.group_code)),
  );
  const canWriteSelectedGroup = isGroupRestricted ? canManage : canEdit;

  const filteredItems = useMemo(() => {
    const items = itemsQuery.data ?? [];
    const q = searchTerm.trim().toLowerCase();
    if (!q) return items;
    return items.filter(
      (item) =>
        item.code.toLowerCase().includes(q) ||
        item.label.toLowerCase().includes(q) ||
        (item.short_code?.toLowerCase().includes(q) ?? false),
    );
  }, [itemsQuery.data, searchTerm]);

  const openAddItem = () => {
    setEditingItem(null);
    setDraft(emptyItemDraft());
    setItemDialogOpen(true);
  };

  const openEditItem = (item: CodeItem) => {
    setEditingItem(item);
    setDraft(itemToDraft(item));
    setItemDialogOpen(true);
  };

  const handleSaveItem = async () => {
    if (!groupCode) return;
    setFeedback(null);
    const labels: Record<string, string> = {};
    if (draft.labelEn.trim()) labels.en = draft.labelEn.trim();
    if (draft.labelMs.trim()) labels.ms = draft.labelMs.trim();
    if (draft.labelZh.trim()) labels.zh = draft.labelZh.trim();
    if (draft.labelZhTw.trim()) labels['zh-TW'] = draft.labelZhTw.trim();

    try {
      if (editingItem) {
        await updateItemMutation.mutateAsync({
          id: editingItem.id,
          input: {
            ...(editingItem.is_system ? {} : { code: draft.code.trim() }),
            label: draft.label.trim(),
            labels,
            short_code: draft.shortCode.trim() ? draft.shortCode.trim() : null,
            parent_item_id: draft.parentItemId === '' ? null : Number(draft.parentItemId),
            is_default: draft.isDefault,
            is_active: draft.isActive,
            effective_from: draft.effectiveFrom.trim() ? draft.effectiveFrom.trim() : null,
            effective_to: draft.effectiveTo.trim() ? draft.effectiveTo.trim() : null,
          },
        });
      } else {
        await createItemMutation.mutateAsync({
          code: draft.code.trim(),
          label: draft.label.trim(),
          labels,
          short_code: draft.shortCode.trim() ? draft.shortCode.trim() : null,
          parent_item_id: draft.parentItemId === '' ? null : Number(draft.parentItemId),
          is_default: draft.isDefault,
          is_active: draft.isActive,
          effective_from: draft.effectiveFrom.trim() ? draft.effectiveFrom.trim() : null,
          effective_to: draft.effectiveTo.trim() ? draft.effectiveTo.trim() : null,
        });
      }
      setItemDialogOpen(false);
      setFeedback({ type: 'success', text: t('settings.codes.savedSuccess') });
    } catch (err) {
      setFeedback({ type: 'error', text: errorMessage(err, t('errors:generic')) });
    }
  };

  const handleCreateGroup = async () => {
    setFeedback(null);
    try {
      const created = await createGroupMutation.mutateAsync({
        group_code: newGroupCode.trim().toUpperCase(),
        name: newGroupName.trim(),
        description: newGroupDescription.trim() || null,
        is_public: newGroupPublic,
      });
      setSelectedGroupCode(created.group_code);
      setGroupDialogOpen(false);
      setNewGroupCode('');
      setNewGroupName('');
      setNewGroupDescription('');
      setNewGroupPublic(false);
      setFeedback({ type: 'success', text: t('settings.codes.groupCreated') });
    } catch (err) {
      setFeedback({ type: 'error', text: errorMessage(err, t('errors:generic')) });
    }
  };

  const handleMove = async (index: number, direction: -1 | 1) => {
    const items = itemsQuery.data ?? [];
    const target = index + direction;
    if (target < 0 || target >= items.length) return;
    const ids = items.map((i) => i.id);
    const [moved] = ids.splice(index, 1);
    ids.splice(target, 0, moved);
    setFeedback(null);
    try {
      await reorderItemsMutation.mutateAsync(ids);
      setFeedback({ type: 'success', text: t('settings.codes.savedSuccess') });
    } catch (err) {
      setFeedback({ type: 'error', text: errorMessage(err, t('errors:generic')) });
    }
  };

  const handleToggleActive = async (item: CodeItem) => {
    setFeedback(null);
    try {
      await updateItemMutation.mutateAsync({
        id: item.id,
        input: { is_active: !item.is_active },
      });
      setFeedback({ type: 'success', text: t('settings.codes.savedSuccess') });
    } catch (err) {
      setFeedback({ type: 'error', text: errorMessage(err, t('errors:generic')) });
    }
  };

  const handleDelete = async (item: CodeItem) => {
    const ok = await confirm({
      message: t('settings.codes.deleteConfirm', { code: item.code }),
      severity: 'error',
    });
    if (!ok) return;
    setFeedback(null);
    try {
      await deleteItemMutation.mutateAsync(item.id);
      setFeedback({ type: 'success', text: t('settings.codes.deletedSuccess') });
    } catch (err) {
      setFeedback({ type: 'error', text: errorMessage(err, t('errors:generic')) });
    }
  };

  const savingItem = createItemMutation.isPending || updateItemMutation.isPending;

  return (
    <Box>
      <Stack direction={{ xs: 'column', sm: 'row' }} spacing={2} sx={{ justifyContent: 'space-between', mb: 2 }}>
        <Box>
          <Typography variant="h6" sx={{ fontWeight: 700 }}>
            {t('settings.codes.title')}
          </Typography>
          <Typography variant="body2" color="text.secondary">
            {t('settings.codes.subtitle')}
          </Typography>
        </Box>
        {canManage && (
          <Button
            variant="outlined"
            startIcon={<AddIcon />}
            onClick={() => setGroupDialogOpen(true)}
            sx={{ alignSelf: 'flex-start' }}
          >
            {t('settings.codes.newGroup')}
          </Button>
        )}
      </Stack>

      {feedback && (
        <Alert severity={feedback.type} sx={{ mb: 2 }} onClose={() => setFeedback(null)}>
          {feedback.text}
        </Alert>
      )}

      {isGroupRestricted && !canManage && (
        <Alert severity="info" sx={{ mb: 2 }}>
          {t('settings.codes.restrictedHint')}
        </Alert>
      )}

      <Grid container spacing={2}>
        <Grid size={{ xs: 12, md: 4 }}>
          <Card variant="outlined">
            <CardContent sx={{ p: 1.5 }}>
              <Typography variant="subtitle2" sx={{ fontWeight: 700, px: 1, py: 0.5 }}>
                {t('settings.codes.groupsHeading')}
              </Typography>
              {groupsQuery.isPending ? (
                <Box sx={{ display: 'flex', justifyContent: 'center', p: 3 }}>
                  <CircularProgress size={24} />
                </Box>
              ) : (
                <List dense sx={{ maxHeight: 520, overflowY: 'auto' }}>
                  {groups.map((group) => (
                    <ListItemButton
                      key={group.group_code}
                      selected={group.group_code === activeGroup?.group_code}
                      onClick={() => setSelectedGroupCode(group.group_code)}
                      sx={{ borderRadius: 1, mb: 0.5 }}
                    >
                      <ListItemText
                        primary={
                          <Stack direction="row" spacing={0.75} sx={{ alignItems: 'center', flexWrap: 'wrap' }}>
                            <Typography variant="body2" sx={{ fontWeight: 600 }}>
                              {group.name}
                            </Typography>
                            {group.is_system && (
                              <Chip size="small" label={t('settings.codes.systemBadge')} />
                            )}
                            {group.is_public && (
                              <Chip size="small" color="info" variant="outlined" label={t('settings.codes.publicBadge')} />
                            )}
                          </Stack>
                        }
                        secondary={
                          <Typography variant="caption" color="text.secondary">
                            {group.group_code} ·{' '}
                            {t('settings.codes.activeCount', {
                              active: group.active_count,
                              total: group.total_count,
                            })}
                          </Typography>
                        }
                      />
                    </ListItemButton>
                  ))}
                </List>
              )}
            </CardContent>
          </Card>
        </Grid>

        <Grid size={{ xs: 12, md: 8 }}>
          <Card variant="outlined">
            <CardContent>
              {activeGroup && (
                <Stack spacing={2}>
                  <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5} sx={{ justifyContent: 'space-between' }}>
                    <Box>
                      <Typography variant="subtitle1" sx={{ fontWeight: 700 }}>
                        {activeGroup.name} ({activeGroup.group_code})
                      </Typography>
                      {activeGroup.description && (
                        <Typography variant="caption" color="text.secondary">
                          {activeGroup.description}
                        </Typography>
                      )}
                    </Box>
                    {canWriteSelectedGroup && (
                      <Button variant="contained" size="small" startIcon={<AddIcon />} onClick={openAddItem}>
                        {t('settings.codes.addItem')}
                      </Button>
                    )}
                  </Stack>

                  <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5} sx={{ alignItems: 'center' }}>
                    <TextField
                      size="small"
                      fullWidth
                      placeholder={t('settings.codes.searchPlaceholder')}
                      value={searchTerm}
                      onChange={(e) => setSearchTerm(e.target.value)}
                    />
                    <FormControlLabel
                      control={
                        <Checkbox
                          size="small"
                          checked={showInactive}
                          onChange={(e) => setShowInactive(e.target.checked)}
                        />
                      }
                      label={t('settings.codes.showInactive')}
                      sx={{ whiteSpace: 'nowrap' }}
                    />
                  </Stack>

                  {itemsQuery.isPending ? (
                    <Box sx={{ display: 'flex', justifyContent: 'center', p: 3 }}>
                      <CircularProgress size={24} />
                    </Box>
                  ) : filteredItems.length === 0 ? (
                    <Typography variant="body2" color="text.secondary" sx={{ py: 3, textAlign: 'center' }}>
                      {t('settings.codes.emptyItems')}
                    </Typography>
                  ) : (
                    <Box sx={{ overflowX: 'auto' }}>
                      <Table size="small">
                        <TableHead>
                          <TableRow>
                            <TableCell>{t('settings.codes.colCode')}</TableCell>
                            <TableCell>{t('settings.codes.colLabel')}</TableCell>
                            <TableCell>{t('settings.codes.colShortCode')}</TableCell>
                            <TableCell>{t('settings.codes.colEffective')}</TableCell>
                            <TableCell>{t('settings.codes.colStatus')}</TableCell>
                            <TableCell>{t('settings.codes.colOrder')}</TableCell>
                            <TableCell align="right">{t('settings.codes.colActions')}</TableCell>
                          </TableRow>
                        </TableHead>
                        <TableBody>
                          {filteredItems.map((item, idx) => (
                            <TableRow key={item.id} hover>
                              <TableCell>
                                <Typography variant="body2" sx={{ fontWeight: 600, fontFamily: 'monospace' }}>
                                  {item.code}
                                </Typography>
                              </TableCell>
                              <TableCell>
                                <Stack direction="row" spacing={0.75} sx={{ alignItems: 'center' }}>
                                  <Typography variant="body2">{item.label}</Typography>
                                  {item.is_default && (
                                    <Chip size="small" color="primary" label={t('settings.codes.defaultBadge')} />
                                  )}
                                </Stack>
                              </TableCell>
                              <TableCell>{item.short_code ?? '—'}</TableCell>
                              <TableCell>
                                <Typography variant="caption" color="text.secondary">
                                  {item.effective_from || item.effective_to
                                    ? `${item.effective_from ?? '…'} → ${item.effective_to ?? '…'}`
                                    : t('settings.codes.effectiveAlways')}
                                </Typography>
                              </TableCell>
                              <TableCell>
                                <Chip
                                  size="small"
                                  color={item.is_active ? 'success' : 'default'}
                                  label={
                                    item.is_active
                                      ? t('settings.codes.activeStatus')
                                      : t('settings.codes.inactiveStatus')
                                  }
                                />
                              </TableCell>
                              <TableCell>{item.sort_order}</TableCell>
                              <TableCell align="right">
                                <Stack direction="row" spacing={0.25} sx={{ justifyContent: 'flex-end' }}>
                                  {canWriteSelectedGroup && !searchTerm.trim() && (
                                    <>
                                      <Tooltip title={t('settings.codes.moveUp')}>
                                        <span>
                                          <IconButton
                                            size="small"
                                            aria-label={t('settings.codes.moveUp')}
                                            disabled={idx === 0 || reorderItemsMutation.isPending}
                                            onClick={() => handleMove(idx, -1)}
                                          >
                                            <ArrowUpIcon fontSize="small" />
                                          </IconButton>
                                        </span>
                                      </Tooltip>
                                      <Tooltip title={t('settings.codes.moveDown')}>
                                        <span>
                                          <IconButton
                                            size="small"
                                            aria-label={t('settings.codes.moveDown')}
                                            disabled={
                                              idx === filteredItems.length - 1 ||
                                              reorderItemsMutation.isPending
                                            }
                                            onClick={() => handleMove(idx, 1)}
                                          >
                                            <ArrowDownIcon fontSize="small" />
                                          </IconButton>
                                        </span>
                                      </Tooltip>
                                    </>
                                  )}
                                  {canWriteSelectedGroup && (
                                    <>
                                      <Tooltip title={t('settings.codes.editAction')}>
                                        <IconButton
                                          size="small"
                                          aria-label={t('settings.codes.editAction')}
                                          onClick={() => openEditItem(item)}
                                        >
                                          <EditIcon fontSize="small" />
                                        </IconButton>
                                      </Tooltip>
                                      <Tooltip
                                        title={
                                          item.is_active
                                            ? t('settings.codes.deactivateAction')
                                            : t('settings.codes.reactivateAction')
                                        }
                                      >
                                        <Switch
                                          size="small"
                                          checked={item.is_active}
                                          onChange={() => handleToggleActive(item)}
                                          slotProps={{
                                            input: {
                                              'aria-label': item.is_active
                                                ? t('settings.codes.deactivateAction')
                                                : t('settings.codes.reactivateAction'),
                                            },
                                          }}
                                        />
                                      </Tooltip>
                                    </>
                                  )}
                                  {canManage && !item.is_system && (
                                    <Tooltip title={t('settings.codes.deleteAction')}>
                                      <IconButton
                                        size="small"
                                        color="error"
                                        aria-label={t('settings.codes.deleteAction')}
                                        onClick={() => handleDelete(item)}
                                      >
                                        <DeleteIcon fontSize="small" />
                                      </IconButton>
                                    </Tooltip>
                                  )}
                                </Stack>
                              </TableCell>
                            </TableRow>
                          ))}
                        </TableBody>
                      </Table>
                    </Box>
                  )}
                </Stack>
              )}
            </CardContent>
          </Card>
        </Grid>
      </Grid>

      <Dialog open={itemDialogOpen} onClose={() => setItemDialogOpen(false)} fullWidth maxWidth="sm">
        <DialogTitle>
          {editingItem ? t('settings.codes.editItemTitle') : t('settings.codes.addItemTitle')}
        </DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label={t('settings.codes.colCode')}
              value={draft.code}
              disabled={Boolean(editingItem?.is_system)}
              onChange={(e) => setDraft((d) => ({ ...d, code: e.target.value }))}
              required
              fullWidth
            />
            <TextField
              label={t('settings.codes.colLabel')}
              value={draft.label}
              onChange={(e) => setDraft((d) => ({ ...d, label: e.target.value }))}
              required
              fullWidth
            />
            <TextField
              label={t('settings.codes.colShortCode')}
              value={draft.shortCode}
              onChange={(e) => setDraft((d) => ({ ...d, shortCode: e.target.value }))}
              fullWidth
            />
            {activeGroup?.parent_group_code && (
              <FormControl fullWidth size="small">
                <InputLabel id="code-parent-item-label">{t('settings.codes.parentItem')}</InputLabel>
                <Select
                  labelId="code-parent-item-label"
                  label={t('settings.codes.parentItem')}
                  value={draft.parentItemId}
                  onChange={(e) =>
                    setDraft((d) => ({
                      ...d,
                      parentItemId: String(e.target.value) === '' ? '' : Number(e.target.value),
                    }))
                  }
                >
                  <MenuItem value="">{t('settings.codes.parentNone')}</MenuItem>
                  {(parentItemsQuery.data ?? []).map((p) => (
                    <MenuItem key={p.id} value={p.id}>
                      {p.code} — {p.label}
                    </MenuItem>
                  ))}
                </Select>
              </FormControl>
            )}
            <Grid container spacing={1.5}>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  size="small"
                  label={t('settings.codes.labelEn')}
                  value={draft.labelEn}
                  onChange={(e) => setDraft((d) => ({ ...d, labelEn: e.target.value }))}
                  fullWidth
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  size="small"
                  label={t('settings.codes.labelMs')}
                  value={draft.labelMs}
                  onChange={(e) => setDraft((d) => ({ ...d, labelMs: e.target.value }))}
                  fullWidth
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  size="small"
                  label={t('settings.codes.labelZh')}
                  value={draft.labelZh}
                  onChange={(e) => setDraft((d) => ({ ...d, labelZh: e.target.value }))}
                  fullWidth
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  size="small"
                  label={t('settings.codes.labelZhTw')}
                  value={draft.labelZhTw}
                  onChange={(e) => setDraft((d) => ({ ...d, labelZhTw: e.target.value }))}
                  fullWidth
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  size="small"
                  type="date"
                  label={t('settings.codes.effectiveFrom')}
                  value={draft.effectiveFrom}
                  onChange={(e) => setDraft((d) => ({ ...d, effectiveFrom: e.target.value }))}
                  slotProps={{ inputLabel: { shrink: true } }}
                  fullWidth
                />
              </Grid>
              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  size="small"
                  type="date"
                  label={t('settings.codes.effectiveTo')}
                  value={draft.effectiveTo}
                  onChange={(e) => setDraft((d) => ({ ...d, effectiveTo: e.target.value }))}
                  slotProps={{ inputLabel: { shrink: true } }}
                  fullWidth
                />
              </Grid>
            </Grid>
            <Stack direction="row" spacing={2}>
              <FormControlLabel
                control={
                  <Switch
                    checked={draft.isDefault}
                    onChange={(e) => setDraft((d) => ({ ...d, isDefault: e.target.checked }))}
                  />
                }
                label={t('settings.codes.defaultToggle')}
              />
              <FormControlLabel
                control={
                  <Switch
                    checked={draft.isActive}
                    onChange={(e) => setDraft((d) => ({ ...d, isActive: e.target.checked }))}
                  />
                }
                label={t('settings.codes.activeToggle')}
              />
            </Stack>
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setItemDialogOpen(false)}>{t('common:actions.cancel')}</Button>
          <Button
            variant="contained"
            disabled={savingItem || !draft.code.trim() || !draft.label.trim()}
            onClick={handleSaveItem}
          >
            {t('common:actions.save')}
          </Button>
        </DialogActions>
      </Dialog>

      <Dialog open={groupDialogOpen} onClose={() => setGroupDialogOpen(false)} fullWidth maxWidth="xs">
        <DialogTitle>{t('settings.codes.newGroupTitle')}</DialogTitle>
        <DialogContent>
          <Stack spacing={2} sx={{ mt: 1 }}>
            <TextField
              label={t('settings.codes.groupCode')}
              value={newGroupCode}
              onChange={(e) => setNewGroupCode(e.target.value.toUpperCase())}
              required
              fullWidth
            />
            <TextField
              label={t('settings.codes.groupName')}
              value={newGroupName}
              onChange={(e) => setNewGroupName(e.target.value)}
              required
              fullWidth
            />
            <TextField
              label={t('settings.codes.groupDescription')}
              value={newGroupDescription}
              onChange={(e) => setNewGroupDescription(e.target.value)}
              multiline
              rows={2}
              fullWidth
            />
            <FormControlLabel
              control={
                <Checkbox
                  checked={newGroupPublic}
                  onChange={(e) => setNewGroupPublic(e.target.checked)}
                />
              }
              label={t('settings.codes.publicFlag')}
            />
          </Stack>
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setGroupDialogOpen(false)}>{t('common:actions.cancel')}</Button>
          <Button
            variant="contained"
            disabled={
              createGroupMutation.isPending || !newGroupCode.trim() || !newGroupName.trim()
            }
            onClick={handleCreateGroup}
          >
            {t('common:actions.create')}
          </Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
};

export default CodeSetupCard;
