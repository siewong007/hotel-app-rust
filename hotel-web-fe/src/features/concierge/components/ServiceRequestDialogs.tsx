import React, { useState } from 'react';
import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Grid,
  MenuItem,
  TextField,
} from '@mui/material';
import type {
  CreateServiceRequestInput,
  GuestServiceRequest,
  UpdateServiceRequestInput,
} from '../../../api/concierge.service';
import type { AssignableStaffMember } from '../../../types/housekeeping.types';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';

export const REQUEST_TYPES = [
  'amenities',
  'housekeeping',
  'maintenance',
  'transport',
  'luggage',
  'extra_towels',
  'late_checkout',
  'room_service',
  'other',
] as const;

export const REQUEST_PRIORITIES = ['low', 'normal', 'high', 'urgent'] as const;
export const REQUEST_STATUSES = [
  'pending',
  'acknowledged',
  'in_progress',
  'completed',
  'cancelled',
] as const;

interface CreateServiceRequestDialogProps {
  open: boolean;
  staff: AssignableStaffMember[];
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateServiceRequestInput) => Promise<void>;
}

const CreateServiceRequestBody: React.FC<Omit<CreateServiceRequestDialogProps, 'open'>> = ({
  staff,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('operations');

  const [bookingId, setBookingId] = useState('');
  const [requestType, setRequestType] = useState('amenities');
  const [priority, setPriority] = useState('normal');
  const [subject, setSubject] = useState('');
  const [details, setDetails] = useState('');
  const [requestedFor, setRequestedFor] = useState('');
  const [assignedTo, setAssignedTo] = useState('');
  const [staffNotes, setStaffNotes] = useState('');
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    const parsedBooking = Number.parseInt(bookingId.trim(), 10);
    if (!Number.isFinite(parsedBooking) || parsedBooking <= 0 || !subject.trim()) {
      setValidationError(t('concierge.errors.bookingSubjectRequired'));
      return;
    }
    setValidationError(null);
    await onSubmit({
      booking_id: parsedBooking,
      request_type: requestType,
      priority,
      subject: subject.trim(),
      details: details.trim() || null,
      requested_for: requestedFor ? new Date(requestedFor).toISOString() : null,
      assigned_to: assignedTo ? Number.parseInt(assignedTo, 10) : null,
      staff_notes: staffNotes.trim() || null,
      source: 'front_desk',
    });
  };

  return (
    <form onSubmit={(e) => void handleSubmit(e)}>
      <DialogTitle>{t('concierge.requests.newRequest')}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="number"
              label={t('concierge.requests.fields.booking')}
              value={bookingId}
              onChange={(e) => setBookingId(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('concierge.requests.fields.requestType')}
              value={requestType}
              onChange={(e) => setRequestType(e.target.value)}
            >
              {REQUEST_TYPES.map((type) => (
                <MenuItem key={type} value={type}>
                  {t(`concierge.requests.types.${type}`)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('concierge.requests.fields.priority')}
              value={priority}
              onChange={(e) => setPriority(e.target.value)}
            >
              {REQUEST_PRIORITIES.map((prio) => (
                <MenuItem key={prio} value={prio}>
                  {t(`concierge.requests.priorities.${prio}`)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={12}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('concierge.requests.fields.subject')}
              value={subject}
              onChange={(e) => setSubject(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('concierge.requests.fields.details')}
              value={details}
              onChange={(e) => setDetails(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              type="datetime-local"
              label={t('concierge.requests.fields.requestedFor')}
              slotProps={{ inputLabel: { shrink: true } }}
              value={requestedFor}
              onChange={(e) => setRequestedFor(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('concierge.requests.fields.assignedTo')}
              value={assignedTo}
              onChange={(e) => setAssignedTo(e.target.value)}
            >
              <MenuItem value="">{t('common.unassigned')}</MenuItem>
              {staff.map((member) => (
                <MenuItem key={member.id} value={String(member.id)}>
                  {member.full_name}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('concierge.requests.fields.staffNotes')}
              value={staffNotes}
              onChange={(e) => setStaffNotes(e.target.value)}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common.cancel')}
        </Button>
        <Button type="submit" variant="contained" disabled={saving}>
          {saving ? t('common.saving') : t('common.create')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const CreateServiceRequestDialog: React.FC<CreateServiceRequestDialogProps> = ({
  open,
  ...rest
}) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="sm">
      {open && <CreateServiceRequestBody {...rest} />}
    </Dialog>
  );
};

interface UpdateServiceRequestDialogProps {
  request: GuestServiceRequest | null;
  staff: AssignableStaffMember[];
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (id: number, payload: UpdateServiceRequestInput) => Promise<void>;
}

const UpdateServiceRequestBody: React.FC<{
  request: GuestServiceRequest;
  staff: AssignableStaffMember[];
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (id: number, payload: UpdateServiceRequestInput) => Promise<void>;
}> = ({ request, staff, saving, error, onClose, onSubmit }) => {
  const { t } = useTranslation('operations');

  const [status, setStatus] = useState(request.status);
  const [priority, setPriority] = useState(request.priority);
  const [assignedTo, setAssignedTo] = useState(
    request.assigned_to ? String(request.assigned_to) : '',
  );
  const [staffNotes, setStaffNotes] = useState(request.staff_notes ?? '');

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    await onSubmit(request.id, {
      status,
      priority,
      assigned_to: assignedTo ? Number.parseInt(assignedTo, 10) : undefined,
      clear_assignee: !assignedTo && Boolean(request.assigned_to),
      staff_notes: staffNotes.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSubmit(e)}>
      <DialogTitle>{t('concierge.requests.updateRequest')}</DialogTitle>
      <DialogContent dividers>
        {error && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={12}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('concierge.requests.fields.status')}
              value={status}
              onChange={(e) => setStatus(e.target.value)}
            >
              {REQUEST_STATUSES.map((st) => (
                <MenuItem key={st} value={st}>
                  {t(`concierge.requests.statuses.${st}`)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={12}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('concierge.requests.fields.priority')}
              value={priority}
              onChange={(e) => setPriority(e.target.value)}
            >
              {REQUEST_PRIORITIES.map((prio) => (
                <MenuItem key={prio} value={prio}>
                  {t(`concierge.requests.priorities.${prio}`)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={12}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('concierge.requests.fields.assignedTo')}
              value={assignedTo}
              onChange={(e) => setAssignedTo(e.target.value)}
            >
              <MenuItem value="">{t('common.unassigned')}</MenuItem>
              {staff.map((member) => (
                <MenuItem key={member.id} value={String(member.id)}>
                  {member.full_name}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={3}
              size="small"
              label={t('concierge.requests.fields.staffNotes')}
              value={staffNotes}
              onChange={(e) => setStaffNotes(e.target.value)}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common.cancel')}
        </Button>
        <Button type="submit" variant="contained" disabled={saving}>
          {saving ? t('common.saving') : t('common.save')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const UpdateServiceRequestDialog: React.FC<UpdateServiceRequestDialogProps> = ({
  request,
  ...rest
}) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={Boolean(request)} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="xs">
      {request && <UpdateServiceRequestBody key={request.id} request={request} {...rest} />}
    </Dialog>
  );
};
