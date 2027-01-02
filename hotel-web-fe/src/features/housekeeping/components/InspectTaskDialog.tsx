import { useState } from 'react';
import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Stack,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
} from '@mui/material';
import CheckCircleOutlineIcon from '@mui/icons-material/CheckCircleOutlined';
import HighlightOffIcon from '@mui/icons-material/HighlightOff';

import StatusChip from '../../../components/common/StatusChip';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useResetOnChange } from '../../../hooks/useResetOnChange';
import { useTranslation } from '../../../i18n/useTranslation';
import type {
  HousekeepingChecklistItem,
  HousekeepingTask,
  InspectHousekeepingTaskRequest,
} from '../../../types/housekeeping.types';
import { errorMessage } from '../../../utils/errorMessage';
import { normalizeChecklist, taskTypeLabel } from '../housekeepingConfig';
import { ChecklistEditor } from './TaskDetailsEditors';

interface InspectTaskDialogProps {
  open: boolean;
  task: HousekeepingTask | null;
  onClose: () => void;
  onSubmit: (taskId: number, input: InspectHousekeepingTaskRequest) => Promise<void>;
}

export default function InspectTaskDialog({
  open,
  task,
  onClose,
  onSubmit,
}: InspectTaskDialogProps) {
  const { t } = useTranslation('housekeeping');
  const isPhone = useIsPhone();
  const [passed, setPassed] = useState<boolean>(true);
  const [notes, setNotes] = useState('');
  const [checklist, setChecklist] = useState<HousekeepingChecklistItem[]>([]);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useResetOnChange([open, task], () => {
    if (open && task) {
      setPassed(task.inspection_passed ?? true);
      setNotes(task.inspection_notes ?? '');
      setChecklist(normalizeChecklist(task.checklist_json));
      setError(null);
    }
  });

  if (!task) return null;

  const handleSubmit = async () => {
    setSaving(true);
    setError(null);
    try {
      await onSubmit(task.id, {
        passed,
        inspection_notes: notes.trim() || undefined,
        ...(checklist.length > 0 ? { checklist_json: checklist } : {}),
      });
      onClose();
    } catch (err) {
      setError(errorMessage(err, t('errors.inspectTask')));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={saving ? undefined : onClose}
      maxWidth="sm"
      fullWidth
      fullScreen={isPhone}
    >
      <DialogTitle>{t('inspect.title', { room: task.room_number })}</DialogTitle>
      <DialogContent dividers>
        <Stack spacing={2} sx={{ mt: 0.5 }}>
          {error ? <Alert severity="error">{error}</Alert> : null}
          <Stack direction="row" spacing={1} sx={{ alignItems: 'center' }}>
            <Typography variant="body2" color="text.secondary">
              {taskTypeLabel(t, task.task_type)}
            </Typography>
            <StatusChip status={task.status} domain="housekeeping" />
          </Stack>

          <Alert severity={passed ? 'success' : 'warning'}>
            {passed ? t('inspect.passHint') : t('inspect.failHint')}
          </Alert>

          <ToggleButtonGroup
            exclusive
            fullWidth
            value={passed ? 'pass' : 'fail'}
            onChange={(_event, val) => {
              if (val === 'pass') setPassed(true);
              if (val === 'fail') setPassed(false);
            }}
            disabled={saving}
            aria-label={t('inspect.outcomeAria')}
          >
            <ToggleButton value="pass" color="success">
              <CheckCircleOutlineIcon fontSize="small" sx={{ mr: 0.75 }} />
              {t('inspect.passOption')}
            </ToggleButton>
            <ToggleButton value="fail" color="error">
              <HighlightOffIcon fontSize="small" sx={{ mr: 0.75 }} />
              {t('inspect.failOption')}
            </ToggleButton>
          </ToggleButtonGroup>

          <ChecklistEditor
            items={checklist}
            onChange={setChecklist}
            disabled={saving}
          />

          <TextField
            label={t('editTask.inspectionNotes')}
            value={notes}
            onChange={(event) => setNotes(event.target.value)}
            placeholder={t('inspect.notesPlaceholder')}
            multiline
            minRows={3}
            fullWidth
            disabled={saving}
          />
        </Stack>
      </DialogContent>
      <DialogActions
        sx={{ px: { xs: 2, sm: 3 }, pb: { xs: 'calc(16px + var(--sab, 0px))', sm: 2 } }}
      >
        <Button onClick={onClose} disabled={saving}>
          {t('common:actions.cancel')}
        </Button>
        <Button
          variant="contained"
          color={passed ? 'success' : 'warning'}
          onClick={() => void handleSubmit()}
          disabled={saving}
        >
          {saving ? t('inspect.submitting') : t('inspect.submit')}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
