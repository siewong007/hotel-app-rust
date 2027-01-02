import React, { useState } from 'react';
import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControlLabel,
  Grid,
  MenuItem,
  Switch,
  TextField,
} from '@mui/material';
import type { CreateServiceInput, ServiceCatalogItem } from '../../../api/services.service';
import { useTranslation } from '../../../i18n';
import { useIsPhone } from '../../../hooks/useIsPhone';

export const SERVICE_CATEGORIES = [
  'dining',
  'spa',
  'transport',
  'laundry',
  'extra_bed',
  'late_checkout',
  'parking',
  'amenities',
  'other',
] as const;

interface ServiceFormDialogProps {
  open: boolean;
  service: ServiceCatalogItem | null;
  saving: boolean;
  error: string | null;
  onClose: () => void;
  onSubmit: (payload: CreateServiceInput) => Promise<void>;
}

const ServiceFormBody: React.FC<Omit<ServiceFormDialogProps, 'open'>> = ({
  service,
  saving,
  error,
  onClose,
  onSubmit,
}) => {
  const { t } = useTranslation('operations');

  const [code, setCode] = useState(service?.code ?? '');
  const [name, setName] = useState(service?.name ?? '');
  const [category, setCategory] = useState<string>(service?.category || 'dining');
  const [departmentCode, setDepartmentCode] = useState(service?.department_code || 'extras');
  const [description, setDescription] = useState(service?.description ?? '');
  const [unitPrice, setUnitPrice] = useState(service ? String(service.unit_price) : '0.00');
  const [unitType, setUnitType] = useState(service?.unit_type ?? '');
  const [taxRate, setTaxRate] = useState(service ? String(service.tax_rate ?? '0') : '0');
  const [isTaxable, setIsTaxable] = useState(service ? service.is_taxable : true);
  const [isGuestSelectable, setIsGuestSelectable] = useState(
    service ? service.is_guest_selectable : false,
  );
  const [isActive, setIsActive] = useState(service ? service.is_active : true);
  const [sortOrder, setSortOrder] = useState(service ? String(service.sort_order ?? 0) : '0');
  const [imageUrl, setImageUrl] = useState(service?.image_url ?? '');
  const [validationError, setValidationError] = useState<string | null>(null);

  const handleSave = async (event: React.FormEvent) => {
    event.preventDefault();
    const trimmedName = name.trim();
    if (!trimmedName) {
      setValidationError(t('services.errors.nameRequired'));
      return;
    }
    const parsedPrice = Number(unitPrice);
    if (!Number.isFinite(parsedPrice) || parsedPrice < 0) {
      setValidationError(t('services.errors.invalidPrice'));
      return;
    }
    const parsedTax = Number(taxRate || '0');
    const parsedOrder = Number.parseInt(sortOrder || '0', 10);
    setValidationError(null);

    await onSubmit({
      code: code.trim() || null,
      name: trimmedName,
      category,
      department_code: departmentCode.trim() || null,
      description: description.trim() || null,
      unit_price: parsedPrice.toFixed(2),
      unit_type: unitType.trim() || null,
      tax_rate: Number.isFinite(parsedTax) && parsedTax >= 0 ? parsedTax.toFixed(2) : '0.00',
      is_taxable: isTaxable,
      is_guest_selectable: isGuestSelectable,
      is_active: isActive,
      sort_order: Number.isFinite(parsedOrder) ? parsedOrder : 0,
      image_url: imageUrl.trim() || null,
    });
  };

  return (
    <form onSubmit={(e) => void handleSave(e)}>
      <DialogTitle>
        {service ? t('services.editService') : t('services.newService')}
      </DialogTitle>
      <DialogContent dividers>
        {(validationError || error) && (
          <Alert severity="error" sx={{ mb: 2 }}>
            {validationError || error}
          </Alert>
        )}
        <Grid container spacing={2} sx={{ pt: 0.5 }}>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              label={t('services.fields.code')}
              helperText={t('services.fields.codeHelper')}
              value={code}
              onChange={(e) => setCode(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 8 }}>
            <TextField
              required
              fullWidth
              size="small"
              label={t('services.fields.name')}
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              select
              fullWidth
              size="small"
              label={t('services.fields.category')}
              value={category}
              onChange={(e) => setCategory(e.target.value)}
            >
              {SERVICE_CATEGORIES.map((cat) => (
                <MenuItem key={cat} value={cat}>
                  {t(`services.categories.${cat}`)}
                </MenuItem>
              ))}
            </TextField>
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              label={t('services.fields.departmentCode')}
              value={departmentCode}
              onChange={(e) => setDepartmentCode(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              required
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, step: '0.01' } }}
              label={t('services.fields.unitPrice')}
              value={unitPrice}
              onChange={(e) => setUnitPrice(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              slotProps={{ htmlInput: { min: 0, max: 100, step: '0.01' } }}
              label={t('services.fields.taxRate')}
              value={taxRate}
              onChange={(e) => setTaxRate(e.target.value)}
              disabled={!isTaxable}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <TextField
              fullWidth
              size="small"
              type="number"
              label={t('services.fields.sortOrder')}
              value={sortOrder}
              onChange={(e) => setSortOrder(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              label={t('services.fields.unitType')}
              value={unitType}
              onChange={(e) => setUnitType(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 6 }}>
            <TextField
              fullWidth
              size="small"
              label={t('services.fields.imageUrl')}
              value={imageUrl}
              onChange={(e) => setImageUrl(e.target.value)}
            />
          </Grid>
          <Grid size={12}>
            <TextField
              fullWidth
              multiline
              minRows={2}
              size="small"
              label={t('services.fields.description')}
              value={description}
              onChange={(e) => setDescription(e.target.value)}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <FormControlLabel
              control={
                <Switch checked={isTaxable} onChange={(e) => setIsTaxable(e.target.checked)} />
              }
              label={t('services.fields.isTaxable')}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <FormControlLabel
              control={
                <Switch
                  checked={isGuestSelectable}
                  onChange={(e) => setIsGuestSelectable(e.target.checked)}
                />
              }
              label={t('services.fields.isGuestSelectable')}
            />
          </Grid>
          <Grid size={{ xs: 12, sm: 4 }}>
            <FormControlLabel
              control={
                <Switch checked={isActive} onChange={(e) => setIsActive(e.target.checked)} />
              }
              label={t('services.fields.isActive')}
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

export const ServiceFormDialog: React.FC<ServiceFormDialogProps> = ({ open, service, ...rest }) => {
  const isPhone = useIsPhone();
  return (
    <Dialog open={open} onClose={rest.onClose} fullScreen={isPhone} fullWidth maxWidth="sm">
      {open && <ServiceFormBody key={service?.id ?? 'new'} service={service} {...rest} />}
    </Dialog>
  );
};
