import React, { useEffect, useMemo, useState } from 'react';
import {
  Alert,
  Autocomplete,
  Box,
  Button,
  CircularProgress,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Divider,
  FormControlLabel,
  Grid,
  MenuItem,
  Switch,
  TextField,
  Typography,
} from '@mui/material';
import { CloudUpload as UploadIcon, CheckCircle as CheckIcon } from '@mui/icons-material';
import { GuestsService } from '../../../api/guests.service';
import type { Guest } from '../../../types/guest.types';
import { EkycService } from '../../../api/ekyc.service';
import { useCreateEkycApplication } from '../hooks/useEkycQueries';
import { useDebouncedValue } from '../../../hooks/useDebouncedValue';
import { validateEkycCreateFormKey } from '../utils/ekycCreateValidation';
import { errorMessage } from '../../../utils/errorMessage';
import { useTranslation } from '../../../i18n';
import { useResetOnChange } from '../../../hooks/useResetOnChange';
import { prepareEkycImageUpload } from '../utils/ekycImagePrep';
import { validateMrzFast, validateMykadFast } from '../../../wasm/erpToolsClient';

const ID_TYPES = [
  { value: 'passport', labelKey: 'idTypes.passport' },
  { value: 'drivers_license', labelKey: 'idTypes.drivers_license' },
  { value: 'national_id', labelKey: 'idTypes.national_id' },
];

interface EkycCreateDialogProps {
  open: boolean;
  onClose: () => void;
  onCreated: (message: string) => void;
  initialGuest?: Guest | null;
  lockGuest?: boolean;
}

const emptyForm = {
  fullName: '',
  dateOfBirth: '',
  nationality: '',
  phone: '',
  email: '',
  currentAddress: '',
  idType: 'passport',
  idNumber: '',
  idIssuingCountry: '',
  idIssueDate: '',
  idExpiryDate: '',
};

const guestAddress = (guest: Guest) =>
  [guest.address_line1, guest.city, guest.state_province, guest.postal_code, guest.country]
    .filter((part): part is string => Boolean(part?.trim()))
    .join(', ');

const withGuestDefaults = (form: typeof emptyForm, guest: Guest) => ({
  ...form,
  fullName: form.fullName || guest.nick_name || '',
  nationality: form.nationality || guest.nationality || '',
  phone: form.phone || guest.phone || '',
  email: form.email || guest.email || '',
  currentAddress: form.currentAddress || guestAddress(guest),
  idNumber: form.idNumber || guest.ic_number || '',
});

const formFromGuest = (guest: Guest) => withGuestDefaults({ ...emptyForm }, guest);

const FileField: React.FC<{
  label: string;
  required?: boolean;
  file: File | null;
  onChange: (file: File | null) => void;
}> = ({ label, required, file, onChange }) => (
  <Button
    component="label"
    variant={file ? 'contained' : 'outlined'}
    color={file ? 'success' : 'primary'}
    startIcon={file ? <CheckIcon /> : <UploadIcon />}
    fullWidth
    sx={{
      justifyContent: 'flex-start',
      textTransform: 'none',
      overflow: 'hidden',
      '& .MuiButton-startIcon': { flexShrink: 0 },
    }}
  >
    <Box component="span" sx={{ whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis', minWidth: 0, flex: 1, textAlign: 'left' }}>
      {file ? `${label}: ${file.name}` : `${label}${required ? ' *' : ''}`}
    </Box>
    <input
      type="file"
      accept="image/jpeg,image/png,image/webp"
      hidden
      onChange={(e) => onChange(e.target.files?.[0] ?? null)}
    />
  </Button>
);

const EkycCreateDialog: React.FC<EkycCreateDialogProps> = ({
  open,
  onClose,
  onCreated,
  initialGuest = null,
  lockGuest = false,
}) => {
  const { t } = useTranslation('ekyc');
  const createMutation = useCreateEkycApplication();

  const [guest, setGuest] = useState<Guest | null>(null);
  const [guestInput, setGuestInput] = useState('');
  const [guestOptions, setGuestOptions] = useState<Guest[]>([]);
  const [guestLoading, setGuestLoading] = useState(false);
  const debouncedGuestQuery = useDebouncedValue(guestInput, 400);

  const [form, setForm] = useState({ ...emptyForm });
  const [selfCheckin, setSelfCheckin] = useState(true);
  const [idFront, setIdFront] = useState<File | null>(null);
  const [idBack, setIdBack] = useState<File | null>(null);
  const [selfie, setSelfie] = useState<File | null>(null);
  const [proof, setProof] = useState<File | null>(null);
  const [error, setError] = useState<string | null>(null);

  const set = (key: keyof typeof emptyForm, value: string) =>
    setForm((prev) => ({ ...prev, [key]: value }));

  const reset = () => {
    setGuest(null);
    setGuestInput('');
    setGuestOptions([]);
    setGuestLoading(false);
    setForm({ ...emptyForm });
    setSelfCheckin(true);
    setIdFront(null);
    setIdBack(null);
    setSelfie(null);
    setProof(null);
    setError(null);
  };

  useResetOnChange([initialGuest, open], () => {
    if (!open || !initialGuest) return;
    setGuest(initialGuest);
    setGuestInput(initialGuest.nick_name || '');
    setGuestOptions([initialGuest]);
    setForm(formFromGuest(initialGuest));
    setError(null);
  });

  useEffect(() => {
    if (!open || lockGuest) return;
    let active = true;
    const query = debouncedGuestQuery.trim();
    if (query.length < 2) {
      setGuestOptions([]);
      return;
    }
    setGuestLoading(true);
    GuestsService.getAllGuests({ search: query })
      .then((guests) => {
        if (active) setGuestOptions(guests.slice(0, 25));
      })
      .catch(() => {
        if (active) setGuestOptions([]);
      })
      .finally(() => {
        if (active) setGuestLoading(false);
      });
    return () => {
      active = false;
    };
  }, [debouncedGuestQuery, lockGuest, open]);

  const guestSelectOptions = useMemo(() => {
    if (!guest) return guestOptions;
    return [guest, ...guestOptions.filter((option) => option.id !== guest.id)];
  }, [guest, guestOptions]);

  const validationError = useMemo(
    () =>
      validateEkycCreateFormKey({
        guestId: guest?.id ?? null,
        fullName: form.fullName,
        dateOfBirth: form.dateOfBirth,
        idType: form.idType,
        idNumber: form.idNumber,
        idExpiryDate: form.idExpiryDate,
        hasIdFront: !!idFront,
        hasSelfie: !!selfie,
      }),
    [guest, form, idFront, selfie]
  );

  const handleSelectGuest = (value: Guest | null) => {
    setGuest(value);
    setGuestInput(value?.nick_name || '');
    if (value) {
      setGuestOptions((prev) => [value, ...prev.filter((option) => option.id !== value.id)]);
      setForm((prev) => withGuestDefaults(prev, value));
    }
  };

  const close = () => {
    if (createMutation.isPending) return;
    reset();
    onClose();
  };

  const handleSubmit = async () => {
    setError(null);
    const message = validationError ? t(`create.validation.${validationError}`) : null;
    if (message || !guest) {
      setError(message ?? t('create.errors.required'));
      return;
    }
    try {
      const upload = async (file: File, type: string) => {
        const prepared = await prepareEkycImageUpload(file);
        if (prepared.previewUrl.startsWith('blob:')) {
          URL.revokeObjectURL(prepared.previewUrl);
        }
        return (await EkycService.uploadEkycDocument(prepared.file, type)).file_path;
      };

      const idFrontPath = await upload(idFront!, 'id_front');
      const selfiePath = await upload(selfie!, 'selfie');
      const idBackPath = idBack ? await upload(idBack, 'id_back') : undefined;
      const proofPath = proof ? await upload(proof, 'proof') : undefined;

      await createMutation.mutateAsync({
        guest_id: guest.id,
        full_name: form.fullName.trim(),
        date_of_birth: form.dateOfBirth,
        nationality: form.nationality || undefined,
        phone: form.phone || undefined,
        email: form.email || undefined,
        current_address: form.currentAddress || undefined,
        id_type: form.idType,
        id_number: form.idNumber.trim(),
        id_issuing_country: form.idIssuingCountry || undefined,
        id_issue_date: form.idIssueDate || undefined,
        id_expiry_date: form.idExpiryDate,
        id_front_image: idFrontPath,
        id_back_image: idBackPath,
        selfie_image: selfiePath,
        proof_of_address: proofPath,
        self_checkin_enabled: selfCheckin,
      });

      onCreated(
        selfCheckin
          ? t('create.verifiedWithSelfCheckin', { name: form.fullName.trim() })
          : t('create.verified', { name: form.fullName.trim() })
      );
      reset();
      onClose();
    } catch (err) {
      setError(errorMessage(err, t('errors.create')));
    }
  };

  return (
    <Dialog open={open} onClose={close} maxWidth="md" fullWidth>
      <DialogTitle sx={{ fontWeight: 700 }}>{t('create.title')}</DialogTitle>
      <DialogContent dividers>
        <Typography
          variant="body2"
          sx={{
            color: "text.secondary",
            mb: 2
          }}>
          {t('create.intro1')} <strong>{t('create.introApproved')}</strong>{t('create.intro2')}
        </Typography>

        {error && (
          <Alert severity="error" sx={{ mb: 2 }} onClose={() => setError(null)}>
            {error}
          </Alert>
        )}

        <Grid container spacing={2}>
          <Grid size={12}>
            <Autocomplete
              options={guestSelectOptions}
              value={guest}
              disabled={lockGuest}
              loading={!lockGuest && guestLoading}
              onChange={(_, value) => {
                if (!lockGuest) handleSelectGuest(value);
              }}
              onInputChange={(_, value) => {
                if (!lockGuest) setGuestInput(value);
              }}
              getOptionLabel={(g) => (g ? `${g.nick_name}${g.email ? ` · ${g.email}` : ''}` : '')}
              isOptionEqualToValue={(a, b) => a.id === b.id}
              noOptionsText={guestInput.trim().length < 2 ? t('create.typeToSearch') : t('create.noGuests')}
              renderInput={(params) => (
                <TextField
                  {...params}
                  label={t('create.guestLabel')}
                  placeholder={lockGuest ? undefined : t('create.guestPlaceholder')}
                  helperText={lockGuest ? t('create.selectedGuest') : t('create.guestHelp')}
                  slotProps={{
                    ...params.slotProps,

                    input: {
                      ...params.slotProps.input,
                      endAdornment: (
                        <>
                          {!lockGuest && guestLoading ? <CircularProgress size={18} /> : null}
                          {params.slotProps.input.endAdornment}
                        </>
                      ),
                    }
                  }}
                />
              )}
            />
          </Grid>

          <Grid size={12}>
            <Typography variant="subtitle2" sx={{ fontWeight: 700, mt: 1 }}>
              {t('create.identity')}
            </Typography>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField label={t('create.fullName')} fullWidth value={form.fullName} onChange={(e) => set('fullName', e.target.value)} />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              label={t('create.dob')}
              type="date"
              fullWidth
              value={form.dateOfBirth}
              onChange={(e) => set('dateOfBirth', e.target.value)}
              slotProps={{
                inputLabel: { shrink: true }
              }}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField label={t('create.nationality')} fullWidth value={form.nationality} onChange={(e) => set('nationality', e.target.value)} />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField label={t('create.phone')} type="tel" fullWidth value={form.phone} onChange={(e) => set('phone', e.target.value)} />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField label={t('create.email')} type="email" fullWidth value={form.email} onChange={(e) => set('email', e.target.value)} />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField label={t('create.currentAddress')} fullWidth value={form.currentAddress} onChange={(e) => set('currentAddress', e.target.value)} />
          </Grid>

          <Grid size={12}>
            <Typography variant="subtitle2" sx={{ fontWeight: 700, mt: 1 }}>
              {t('create.idDocument')}
            </Typography>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField select label={t('create.idType')} fullWidth value={form.idType} onChange={(e) => set('idType', e.target.value)}>
              {ID_TYPES.map((d) => (
                <MenuItem key={d.value} value={d.value}>
                  {t(d.labelKey)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            {(() => {
              const rawId = form.idNumber.trim();
              const mykadCheck =
                form.idType === 'national_id' &&
                (!form.idIssuingCountry || /malaysia|^my$/i.test(form.idIssuingCountry.trim())) &&
                rawId.replace(/[-\s]/g, '').length === 12
                  ? validateMykadFast(rawId)
                  : null;
              const mrzLines = rawId.includes('\n') ? rawId.split(/\r?\n/) : null;
              const mrzCheck = form.idType === 'passport' && mrzLines ? validateMrzFast(mrzLines) : null;
              const advisoryText = mykadCheck?.valid && mykadCheck.formatted
                ? `✓ ${mykadCheck.formatted}`
                : mrzCheck?.valid && mrzCheck.documentNumber
                  ? `✓ ${mrzCheck.format} ${mrzCheck.documentNumber}`
                  : undefined;
              return (
                <TextField
                  label={t('create.idNumber')}
                  fullWidth
                  value={form.idNumber}
                  onChange={(e) => set('idNumber', e.target.value)}
                  helperText={advisoryText}
                />
              );
            })()}
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField label={t('create.issuingCountry')} fullWidth value={form.idIssuingCountry} onChange={(e) => set('idIssuingCountry', e.target.value)} />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              label={t('create.issueDate')}
              type="date"
              fullWidth
              value={form.idIssueDate}
              onChange={(e) => set('idIssueDate', e.target.value)}
              slotProps={{
                inputLabel: { shrink: true }
              }}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              label={t('create.expiryDate')}
              type="date"
              fullWidth
              value={form.idExpiryDate}
              onChange={(e) => set('idExpiryDate', e.target.value)}
              slotProps={{
                inputLabel: { shrink: true }
              }}
            />
          </Grid>

          <Grid size={12}>
            <Typography variant="subtitle2" sx={{ fontWeight: 700, mt: 1 }}>
              {t('create.documents')}
            </Typography>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <FileField label={t('create.idFront')} required file={idFront} onChange={setIdFront} />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <FileField label={t('create.idBack')} file={idBack} onChange={setIdBack} />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <FileField label={t('create.selfie')} required file={selfie} onChange={setSelfie} />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <FileField label={t('create.proofOfAddress')} file={proof} onChange={setProof} />
          </Grid>

          <Grid size={12}>
            <Divider sx={{ my: 1 }} />
            <FormControlLabel
              control={<Switch checked={selfCheckin} onChange={(e) => setSelfCheckin(e.target.checked)} />}
              label={t('create.selfCheckin')}
            />
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions sx={{ px: { xs: 2, sm: 3 }, pt: 1.5, pb: { xs: 'calc(16px + var(--sab, 0px))', sm: 2 }, flexWrap: 'wrap', gap: 1 }}>
        {validationError && (
          <Alert severity="warning" sx={{ width: '100%', py: 0.25 }}>
            {t(`create.validation.${validationError}`)}
          </Alert>
        )}
        <Button onClick={close} color="inherit" disabled={createMutation.isPending}>
          {t('common:actions.cancel')}
        </Button>
        <Box sx={{ flex: 1 }} />
        <Button
          variant="contained"
          onClick={handleSubmit}
          disabled={createMutation.isPending}
          startIcon={createMutation.isPending ? <CircularProgress size={18} color="inherit" /> : <CheckIcon />}
        >
          {createMutation.isPending ? t('create.creating') : t('create.submit')}
        </Button>
      </DialogActions>
    </Dialog>
  );
};

export default EkycCreateDialog;
