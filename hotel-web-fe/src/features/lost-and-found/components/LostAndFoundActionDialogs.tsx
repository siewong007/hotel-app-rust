import React, { useState } from 'react';
import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Grid,
  TextField,
} from '@mui/material';
import type {
  ClaimLostAndFoundRequest,
  DisposeLostAndFoundRequest,
  LostAndFoundItem,
  ShipLostAndFoundRequest,
} from '../../../api/lostAndFound.service';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useTranslation } from '../../../i18n';

export type LostAndFoundDispositionMode = 'claim' | 'ship' | 'dispose';

interface LostAndFoundActionDialogProps {
  item: LostAndFoundItem | null;
  mode: LostAndFoundDispositionMode | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onClaim: (id: number, payload: ClaimLostAndFoundRequest) => Promise<void>;
  onShip: (id: number, payload: ShipLostAndFoundRequest) => Promise<void>;
  onDispose: (id: number, payload: DisposeLostAndFoundRequest) => Promise<void>;
}

const LostAndFoundActionBody: React.FC<{
  item: LostAndFoundItem;
  mode: LostAndFoundDispositionMode;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onClaim: (id: number, payload: ClaimLostAndFoundRequest) => Promise<void>;
  onShip: (id: number, payload: ShipLostAndFoundRequest) => Promise<void>;
  onDispose: (id: number, payload: DisposeLostAndFoundRequest) => Promise<void>;
}> = ({ item, mode, saving, error, onClose, onClaim, onShip, onDispose }) => {
  const { t } = useTranslation('operations');

  const [claimedByName, setClaimedByName] = useState(
    item.guest_name ?? item.claimed_by_name ?? '',
  );
  const [claimedIdNumber, setClaimedIdNumber] = useState('');
  const [shippingTracking, setShippingTracking] = useState('');
  const [notes, setNotes] = useState('');
  const [validationError, setValidationError] = useState<string | null>(null);

  const titleKey =
    mode === 'claim'
      ? 'lostAndFound.actions.claimTitle'
      : mode === 'ship'
        ? 'lostAndFound.actions.shipTitle'
        : 'lostAndFound.actions.disposeTitle';

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (mode === 'claim') {
      if (!claimedByName.trim()) {
        setValidationError(t('lostAndFound.errors.claimerRequired'));
        return;
      }
      setValidationError(null);
      await onClaim(item.id, {
        claimed_by_name: claimedByName.trim(),
        claimed_id_number: claimedIdNumber.trim() || null,
        notes: notes.trim() || null,
      });
    } else if (mode === 'ship') {
      if (!shippingTracking.trim()) {
        setValidationError(t('lostAndFound.errors.trackingRequired'));
        return;
      }
      setValidationError(null);
      await onShip(item.id, {
        shipping_tracking: shippingTracking.trim(),
        claimed_by_name: claimedByName.trim() || null,
        notes: notes.trim() || null,
      });
    } else {
      setValidationError(null);
      await onDispose(item.id, {
        disposal_notes: notes.trim() || null,
      });
    }
  };

  return (
    <form onSubmit={(e) => void handleSubmit(e)}>
      <DialogTitle>{t(titleKey)}</DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          {mode === 'claim' && (
            <>
              <Grid size={12}>
                <TextField
                  required
                  fullWidth
                  size="small"
                  label={t('lostAndFound.fields.claimedByName')}
                  value={claimedByName}
                  onChange={(e) => setClaimedByName(e.target.value)}
                />
              </Grid>
              <Grid size={12}>
                <TextField
                  fullWidth
                  size="small"
                  label={t('lostAndFound.fields.claimedIdNumber')}
                  value={claimedIdNumber}
                  onChange={(e) => setClaimedIdNumber(e.target.value)}
                />
              </Grid>
            </>
          )}
          {mode === 'ship' && (
            <>
              <Grid size={12}>
                <TextField
                  required
                  fullWidth
                  size="small"
                  label={t('lostAndFound.fields.shippingTracking')}
                  value={shippingTracking}
                  onChange={(e) => setShippingTracking(e.target.value)}
                />
              </Grid>
              <Grid size={12}>
                <TextField
                  fullWidth
                  size="small"
                  label={t('lostAndFound.fields.claimedByName')}
                  value={claimedByName}
                  onChange={(e) => setClaimedByName(e.target.value)}
                />
              </Grid>
            </>
          )}
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={
                mode === 'dispose'
                  ? t('lostAndFound.fields.disposalNotes')
                  : t('lostAndFound.fields.notes')
              }
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose} disabled={saving}>
          {t('common.cancel')}
        </Button>
        <Button
          type="submit"
          variant="contained"
          color={mode === 'dispose' ? 'error' : 'primary'}
          disabled={saving}
        >
          {saving ? t('common.saving') : t('common.confirm')}
        </Button>
      </DialogActions>
    </form>
  );
};

export const LostAndFoundActionDialog: React.FC<LostAndFoundActionDialogProps> = ({
  item,
  mode,
  ...rest
}) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={Boolean(item && mode)} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="xs">
      {item && mode && (
        <LostAndFoundActionBody key={`${item.id}-${mode}`} item={item} mode={mode} {...rest} />
      )}
    </Dialog>
  );
};
