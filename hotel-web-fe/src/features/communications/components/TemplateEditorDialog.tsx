import { useMemo, useRef, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Divider,
  FormControlLabel,
  Grid,
  Stack,
  Switch,
  TextField,
  Typography,
} from '@mui/material';
import { useMutation } from '@tanstack/react-query';
import { useTranslation } from '../../../i18n';
import { extractTemplateVariablesFast } from '../../../wasm/erpToolsClient';
import { useErpWasmReady } from '../../../hooks/useErpWasmReady';
import { CommunicationsApi } from '../api';
import type {
  TemplateCategory,
  TemplateInput,
  TemplateLocale,
  TemplatePreviewResponse,
} from '../types';

const CAMPAIGN_DEFAULT_VARIABLES = [
  'first_name',
  'full_name',
  'email',
  'guest_name',
  'hotel_name',
  'booking_number',
  'check_in_date',
  'check_out_date',
  'room_number',
  'unsubscribe_url',
];

export interface TemplateEditorState {
  id: number | null;
  category: TemplateCategory;
  locale: TemplateLocale | string;
  description?: string;
  allowedVariables?: string[];
  hasCustomOverride?: boolean;
  input: TemplateInput;
}

interface TemplateEditorDialogProps {
  editor: TemplateEditorState;
  onClose: () => void;
  onSaved: () => void;
  onResetOverride?: (code: string, locale: TemplateLocale | string) => void;
}

export function TemplateEditorDialog({
  editor,
  onClose,
  onSaved,
  onResetOverride,
}: TemplateEditorDialogProps) {
  const { t } = useTranslation('communications');
  const [form, setForm] = useState<TemplateInput>(editor.input);
  const [error, setError] = useState<string | null>(null);
  const [preview, setPreview] = useState<TemplatePreviewResponse | null>(null);
  const [testEmail, setTestEmail] = useState('');
  const [testSentMessage, setTestSentMessage] = useState<string | null>(null);
  const activeFieldRef = useRef<'subject' | 'body_html'>('body_html');
  const subjectInputRef = useRef<HTMLInputElement | null>(null);
  const bodyInputRef = useRef<HTMLTextAreaElement | null>(null);

  const wasmReady = useErpWasmReady();
  const isTransactional = editor.category === 'transactional';
  const availableVariables = useMemo(
    () =>
      isTransactional
        ? (editor.allowedVariables ?? editor.input.variables ?? [])
        : CAMPAIGN_DEFAULT_VARIABLES,
    [editor.allowedVariables, editor.input.variables, isTransactional],
  );
  const detectedVars = useMemo(() => {
    void wasmReady;
    return extractTemplateVariablesFast(
      form.subject,
      form.body_html,
      form.body_text ?? null,
      availableVariables,
    );
  }, [availableVariables, form.body_html, form.body_text, form.subject, wasmReady]);

  const previewMutation = useMutation({
    mutationFn: () =>
      CommunicationsApi.previewTemplate({
        code: form.code,
        locale: editor.locale,
        category: editor.category,
        subject: form.subject,
        body_html: form.body_html,
        body_text: form.body_text ?? null,
        variables: form.variables,
      }),
    onSuccess: (res) => {
      setError(null);
      setPreview(res);
    },
    onError: (e) => {
      setError(e instanceof Error ? e.message : t('errors:api.server_error'));
    },
  });

  const saveMutation = useMutation({
    mutationFn: () => {
      const payload: TemplateInput = {
        ...form,
        locale: editor.locale,
        category: editor.category,
      };
      return editor.id === null
        ? CommunicationsApi.createTemplate(payload)
        : CommunicationsApi.updateTemplate(editor.id, payload);
    },
    onSuccess: () => {
      onSaved();
      onClose();
    },
    onError: (e) => {
      setError(e instanceof Error ? e.message : t('errors:api.server_error'));
    },
  });

  const testSendMutation = useMutation({
    mutationFn: (recipient: string) =>
      CommunicationsApi.testSendTemplate(form.code, editor.locale, recipient),
    onSuccess: () => {
      setError(null);
      setTestSentMessage(t('templates.testSent'));
    },
    onError: (e) => {
      setError(e instanceof Error ? e.message : t('errors:api.server_error'));
    },
  });

  const insertVariable = (variable: string) => {
    const token = `{{${variable}}}`;
    const field = activeFieldRef.current;
    const el = field === 'subject' ? subjectInputRef.current : bodyInputRef.current;
    const current = field === 'subject' ? form.subject : form.body_html;
    const start = el?.selectionStart ?? current.length;
    const end = el?.selectionEnd ?? current.length;
    const updated = `${current.slice(0, start)}${token}${current.slice(end)}`;
    setForm((prev) => ({
      ...prev,
      [field]: updated,
      variables: prev.variables?.includes(variable)
        ? prev.variables
        : [...(prev.variables ?? []), variable],
    }));
  };

  return (
    <Dialog open onClose={onClose} fullWidth maxWidth="lg">
      <DialogTitle>
        {editor.id === null ? t('templates.new') : t('templates.edit')} — {form.name || form.code} (
        {editor.locale})
      </DialogTitle>
      <DialogContent>
        {error && (
          <Alert severity="error" onClose={() => setError(null)} sx={{ mb: 2, mt: 1 }}>
            {error}
          </Alert>
        )}
        {testSentMessage && (
          <Alert severity="success" onClose={() => setTestSentMessage(null)} sx={{ mb: 2, mt: 1 }}>
            {testSentMessage}
          </Alert>
        )}
        {editor.description && (
          <Typography variant="body2" color="text.secondary" sx={{ mb: 2, mt: 0.5 }}>
            {editor.description}
          </Typography>
        )}
        <Grid container spacing={2.5} sx={{ mt: 0.5 }}>
          <Grid size={{ xs: 12, md: 7 }}>
            <Stack spacing={2}>
              {!isTransactional && (
                <TextField
                  label={t('templates.colCode')}
                  value={form.code}
                  onChange={(e) => setForm({ ...form, code: e.target.value })}
                  helperText={t('templates.codeHelp')}
                />
              )}
              <TextField
                label={t('templates.colName')}
                value={form.name}
                onChange={(e) => setForm({ ...form, name: e.target.value })}
              />
              <TextField
                inputRef={subjectInputRef}
                label={t('templates.subject')}
                value={form.subject}
                onFocus={() => {
                  activeFieldRef.current = 'subject';
                }}
                onChange={(e) => setForm({ ...form, subject: e.target.value })}
              />
              <Box>
                <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 0.75 }}>
                  {t('templates.insertVariable')}
                </Typography>
                <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 0.75 }}>
                  {availableVariables.map((v) => (
                    <Chip
                      key={v}
                      size="small"
                      variant={detectedVars.used.includes(v) ? 'filled' : 'outlined'}
                      color={detectedVars.used.includes(v) ? 'primary' : 'default'}
                      label={`{{${v}}}`}
                      onClick={() => insertVariable(v)}
                    />
                  ))}
                  {detectedVars.unknown.map((v) => (
                    <Chip
                      key={`unknown-${v}`}
                      size="small"
                      variant="outlined"
                      color="warning"
                      label={`{{${v}}}`}
                    />
                  ))}
                </Box>
              </Box>
              {!isTransactional && (
                <TextField
                  label={t('templates.variables')}
                  value={(form.variables ?? []).join(', ')}
                  onChange={(e) =>
                    setForm({
                      ...form,
                      variables: e.target.value
                        .split(',')
                        .map((v) => v.trim())
                        .filter(Boolean),
                    })
                  }
                  helperText={t('templates.variablesHelp')}
                />
              )}
              <TextField
                inputRef={bodyInputRef}
                label={t('campaigns.bodyHtml')}
                value={form.body_html}
                onFocus={() => {
                  activeFieldRef.current = 'body_html';
                }}
                onChange={(e) => setForm({ ...form, body_html: e.target.value })}
                multiline
                minRows={8}
              />
              <TextField
                label={t('templates.bodyText')}
                value={form.body_text ?? ''}
                onChange={(e) => setForm({ ...form, body_text: e.target.value || null })}
                multiline
                minRows={3}
              />
              <FormControlLabel
                control={
                  <Switch
                    checked={form.is_active ?? true}
                    onChange={(e) => setForm({ ...form, is_active: e.target.checked })}
                  />
                }
                label={t('templates.active')}
              />
            </Stack>
          </Grid>

          <Grid size={{ xs: 12, md: 5 }}>
            <Stack spacing={2}>
              <Stack direction="row" spacing={1} sx={{ alignItems: 'center', justifyContent: 'space-between' }}>
                <Typography variant="subtitle2">{t('templates.previewTitle')}</Typography>
                <Button
                  size="small"
                  variant="outlined"
                  onClick={() => previewMutation.mutate()}
                  disabled={previewMutation.isPending}
                >
                  {t('templates.renderPreview')}
                </Button>
              </Stack>

              {preview ? (
                <Box>
                  <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 1 }}>
                    <strong>{t('templates.subject')}:</strong> {preview.subject}
                  </Typography>
                  <Box
                    component="iframe"
                    sandbox=""
                    srcDoc={preview.body_html}
                    title={t('templates.previewTitle')}
                    sx={{
                      width: '100%',
                      height: 320,
                      border: '1px solid',
                      borderColor: 'divider',
                      borderRadius: 1,
                      bgcolor: '#fff',
                    }}
                  />
                </Box>
              ) : (
                <Alert severity="info">{t('templates.previewHint')}</Alert>
              )}

              {isTransactional && (
                <>
                  <Divider />
                  <Typography variant="subtitle2">{t('templates.testSendTitle')}</Typography>
                  <Stack direction="row" spacing={1}>
                    <TextField
                      size="small"
                      fullWidth
                      label={t('campaigns.recipientEmail')}
                      value={testEmail}
                      onChange={(e) => setTestEmail(e.target.value)}
                      placeholder={t('templates.testEmailPlaceholder')}
                    />
                    <Button
                      variant="outlined"
                      disabled={!testEmail.trim() || testSendMutation.isPending}
                      onClick={() => testSendMutation.mutate(testEmail.trim())}
                    >
                      {t('templates.sendTest')}
                    </Button>
                  </Stack>
                </>
              )}
            </Stack>
          </Grid>
        </Grid>
      </DialogContent>
      <DialogActions>
        {isTransactional && editor.hasCustomOverride && onResetOverride && (
          <Button
            color="warning"
            onClick={() => {
              onResetOverride(form.code, editor.locale);
              onClose();
            }}
            sx={{ mr: 'auto' }}
          >
            {t('templates.resetToDefault')}
          </Button>
        )}
        <Button onClick={onClose}>{t('common:actions.close')}</Button>
        <Button
          variant="contained"
          disabled={saveMutation.isPending}
          onClick={() => {
            setError(null);
            saveMutation.mutate();
          }}
        >
          {t('common:actions.save')}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
