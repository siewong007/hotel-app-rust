import { useState } from 'react';
import {
  Box,
  Button,
  Checkbox,
  Chip,
  FormControlLabel,
  IconButton,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import AddIcon from '@mui/icons-material/Add';
import DeleteOutlineIcon from '@mui/icons-material/DeleteOutlined';

import { useTranslation } from '../../../i18n/useTranslation';
import type {
  HousekeepingChecklistItem,
  HousekeepingItemUsed,
} from '../../../types/housekeeping.types';

interface ChecklistEditorProps {
  items: HousekeepingChecklistItem[];
  onChange: (items: HousekeepingChecklistItem[]) => void;
  disabled?: boolean;
  allowAddRemove?: boolean;
}

export function ChecklistEditor({
  items,
  onChange,
  disabled = false,
  allowAddRemove = true,
}: ChecklistEditorProps) {
  const { t } = useTranslation('housekeeping');
  const [draftItem, setDraftItem] = useState('');

  const handleAdd = () => {
    const trimmed = draftItem.trim();
    if (!trimmed) return;
    onChange([...items, { item: trimmed, done: false }]);
    setDraftItem('');
  };

  return (
    <Box>
      <Typography variant="subtitle2" sx={{ mb: 0.75, fontWeight: 600 }}>
        {t('details.checklistTitle')}
      </Typography>
      {items.length > 0 ? (
        <Stack spacing={0.5} sx={{ mb: allowAddRemove ? 1 : 0 }}>
          {items.map((entry, idx) => (
            <Stack
              key={`${entry.item}-${idx}`}
              direction="row"
              sx={{ alignItems: 'center', justifyContent: 'space-between', gap: 1 }}
            >
              <FormControlLabel
                control={
                  <Checkbox
                    size="small"
                    checked={entry.done}
                    disabled={disabled}
                    onChange={(event) => {
                      const next = items.map((row, rowIdx) =>
                        rowIdx === idx ? { ...row, done: event.target.checked } : row,
                      );
                      onChange(next);
                    }}
                  />
                }
                label={
                  <Typography
                    variant="body2"
                    sx={{
                      textDecoration: entry.done ? 'line-through' : 'none',
                      color: entry.done ? 'text.secondary' : 'text.primary',
                    }}
                  >
                    {entry.item}
                  </Typography>
                }
              />
              {allowAddRemove ? (
                <IconButton
                  size="small"
                  disabled={disabled}
                  aria-label={t('details.removeChecklistAria', { item: entry.item })}
                  onClick={() => onChange(items.filter((_, rowIdx) => rowIdx !== idx))}
                >
                  <DeleteOutlineIcon fontSize="small" />
                </IconButton>
              ) : null}
            </Stack>
          ))}
        </Stack>
      ) : (
        <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 1 }}>
          {t('details.checklistEmpty')}
        </Typography>
      )}
      {allowAddRemove ? (
        <Stack direction="row" spacing={1}>
          <TextField
            size="small"
            fullWidth
            value={draftItem}
            onChange={(event) => setDraftItem(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                event.preventDefault();
                handleAdd();
              }
            }}
            placeholder={t('details.checklistPlaceholder')}
            disabled={disabled}
          />
          <Button
            size="small"
            variant="outlined"
            startIcon={<AddIcon />}
            disabled={disabled || !draftItem.trim()}
            onClick={handleAdd}
          >
            {t('details.add')}
          </Button>
        </Stack>
      ) : null}
    </Box>
  );
}

interface ItemsUsedEditorProps {
  items: HousekeepingItemUsed[];
  onChange: (items: HousekeepingItemUsed[]) => void;
  disabled?: boolean;
}

export function ItemsUsedEditor({
  items,
  onChange,
  disabled = false,
}: ItemsUsedEditorProps) {
  const { t } = useTranslation('housekeeping');
  const [sku, setSku] = useState('');
  const [qty, setQty] = useState('1');

  const handleAdd = () => {
    const trimmed = sku.trim();
    const parsedQty = Number.parseInt(qty, 10);
    if (!trimmed) return;
    const safeQty = Number.isFinite(parsedQty) && parsedQty > 0 ? parsedQty : 1;
    onChange([...items, { sku: trimmed, qty: safeQty }]);
    setSku('');
    setQty('1');
  };

  return (
    <Box>
      <Typography variant="subtitle2" sx={{ mb: 0.75, fontWeight: 600 }}>
        {t('details.itemsUsedTitle')}
      </Typography>
      {items.length > 0 ? (
        <Stack direction="row" spacing={0.75} useFlexGap sx={{ flexWrap: 'wrap', mb: 1 }}>
          {items.map((entry, idx) => (
            <Chip
              key={`${entry.sku}-${idx}`}
              size="small"
              variant="outlined"
              label={t('details.itemChip', { item: entry.name || entry.sku, qty: entry.qty })}
              onDelete={
                disabled
                  ? undefined
                  : () => onChange(items.filter((_, rowIdx) => rowIdx !== idx))
              }
            />
          ))}
        </Stack>
      ) : (
        <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 1 }}>
          {t('details.itemsUsedEmpty')}
        </Typography>
      )}
      <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1}>
        <TextField
          size="small"
          fullWidth
          value={sku}
          onChange={(event) => setSku(event.target.value)}
          placeholder={t('details.itemPlaceholder')}
          disabled={disabled}
        />
        <TextField
          size="small"
          type="number"
          label={t('details.qty')}
          value={qty}
          onChange={(event) => setQty(event.target.value)}
          slotProps={{ htmlInput: { min: 1 } }}
          disabled={disabled}
          sx={{ width: { xs: '100%', sm: 100 } }}
        />
        <Button
          size="small"
          variant="outlined"
          startIcon={<AddIcon />}
          disabled={disabled || !sku.trim()}
          onClick={handleAdd}
        >
          {t('details.add')}
        </Button>
      </Stack>
    </Box>
  );
}
