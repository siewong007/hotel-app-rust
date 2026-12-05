import { useMemo, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  Chip,
  Divider,
  MenuItem,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Typography,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTranslation } from '../../../i18n';
import { LOCALES as APP_LOCALES, LOCALE_CODES } from '../../../i18n/locales';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { TableScroll } from '../../../components/data-table/TableScroll';
import { CommunicationsApi } from '../api';
import type { EmailTemplate, TemplateLocale, TransactionalTemplateCatalogEntry } from '../types';
import { TemplateEditorDialog, type TemplateEditorState } from './TemplateEditorDialog';

const LOCALES: { value: TemplateLocale; label: string }[] = LOCALE_CODES.map((code) => ({
  value: code,
  label: `${APP_LOCALES[code].nativeName} (${code})`,
}));

const EMPTY_CAMPAIGN_EDITOR: TemplateEditorState = {
  id: null,
  category: 'campaign',
  locale: 'en',
  input: {
    code: '',
    name: '',
    subject: '',
    body_html: '',
    variables: [],
    locale: 'en',
    category: 'campaign',
    is_active: true,
  },
};

export function TemplatesTab() {
  const { t } = useTranslation('communications');
  const isPhone = useIsPhone();
  const queryClient = useQueryClient();
  const [selectedLocale, setSelectedLocale] = useState<TemplateLocale>('en');
  const [error, setError] = useState<string | null>(null);
  const [editor, setEditor] = useState<TemplateEditorState | null>(null);

  const templates = useQuery({
    queryKey: ['communications', 'templates'],
    queryFn: () => CommunicationsApi.listTemplates(),
  });

  const catalog = useQuery({
    queryKey: ['communications', 'template-catalog', selectedLocale],
    queryFn: () => CommunicationsApi.listTemplateCatalog(selectedLocale),
  });

  const invalidate = () => {
    queryClient.invalidateQueries({ queryKey: ['communications', 'templates'] });
    queryClient.invalidateQueries({ queryKey: ['communications', 'template-catalog'] });
  };

  const deactivate = useMutation({
    mutationFn: (id: number) => CommunicationsApi.deactivateTemplate(id),
    onSuccess: invalidate,
    onError: (e) => setError(e instanceof Error ? e.message : t('errors:api.server_error')),
  });

  const resetOverride = useMutation({
    mutationFn: ({ code, locale }: { code: string; locale: TemplateLocale | string }) =>
      CommunicationsApi.resetTemplateOverride(code, locale),
    onSuccess: invalidate,
    onError: (e) => setError(e instanceof Error ? e.message : t('errors:api.server_error')),
  });

  const allTemplates = useMemo(() => templates.data ?? [], [templates.data]);
  const campaignTemplates = useMemo(
    () => allTemplates.filter((tpl) => tpl.category !== 'transactional'),
    [allTemplates],
  );
  const transactionalOverridesByCode = useMemo(() => {
    const map = new Map<string, EmailTemplate>();
    for (const tpl of allTemplates) {
      if (tpl.category === 'transactional' && tpl.locale === selectedLocale) {
        map.set(tpl.code, tpl);
      }
    }
    return map;
  }, [allTemplates, selectedLocale]);

  const openTransactionalEditor = (entry: TransactionalTemplateCatalogEntry) => {
    const override = transactionalOverridesByCode.get(entry.code);
    setEditor({
      id: override?.id ?? null,
      category: 'transactional',
      locale: selectedLocale,
      description: entry.description,
      allowedVariables: entry.allowed_variables,
      hasCustomOverride: Boolean(override),
      input: {
        code: entry.code,
        name: override?.name ?? entry.name,
        subject: override?.subject ?? entry.default_subject,
        body_html: override?.body_html ?? entry.default_body_html,
        body_text: override?.body_text ?? entry.default_body_text,
        variables: entry.allowed_variables,
        locale: selectedLocale,
        category: 'transactional',
        is_active: override?.is_active ?? true,
      },
    });
  };

  return (
    <Box>
      {error && (
        <Alert severity="error" onClose={() => setError(null)} sx={{ mb: 2 }}>
          {error}
        </Alert>
      )}

      {/* Transactional Templates Studio */}
      <Stack
        direction={{ xs: 'column', sm: 'row' }}
        spacing={2}
        sx={{ justifyContent: 'space-between', alignItems: { sm: 'center' }, mb: 2 }}
      >
        <Box>
          <Typography variant="h6">{t('templates.transactionalTitle')}</Typography>
          <Typography variant="body2" color="text.secondary">
            {t('templates.transactionalSubtitle')}
          </Typography>
        </Box>
        <TextField
          select
          size="small"
          label={t('templates.locale')}
          value={selectedLocale}
          onChange={(e) => setSelectedLocale(e.target.value as TemplateLocale)}
          sx={{ minWidth: 200 }}
        >
          {LOCALES.map((loc) => (
            <MenuItem key={loc.value} value={loc.value}>
              {loc.label}
            </MenuItem>
          ))}
        </TextField>
      </Stack>

      {isPhone ? (
        <Box sx={{ mb: 4 }}>
          {(catalog.data ?? []).map((entry) => {
            const override = transactionalOverridesByCode.get(entry.code);
            return (
              <Box
                key={entry.code}
                sx={{ borderBottom: '1px solid', borderColor: 'divider' }}
              >
                <MobileCardRow
                  title={entry.name}
                  subtitle={`${entry.code} · ${override?.subject ?? entry.default_subject}`}
                  meta={entry.description}
                  status={
                    <Chip
                      size="small"
                      variant="outlined"
                      color={override?.is_active ? 'primary' : 'default'}
                      label={
                        override
                          ? override.is_active
                            ? t('templates.customOverride')
                            : t('templates.inactive')
                          : t('templates.builtInDefault')
                      }
                    />
                  }
                  footer={
                    <>
                      <Button size="small" onClick={() => openTransactionalEditor(entry)}>
                        {t('common:actions.edit')}
                      </Button>
                      {override && (
                        <Button
                          size="small"
                          color="warning"
                          onClick={() =>
                            resetOverride.mutate({ code: entry.code, locale: selectedLocale })
                          }
                        >
                          {t('templates.resetToDefault')}
                        </Button>
                      )}
                    </>
                  }
                />
              </Box>
            );
          })}
        </Box>
      ) : (
        <TableScroll sx={{ mb: 4 }}>
          <Table size="small">
            <TableHead>
              <TableRow>
                <TableCell>{t('templates.colName')}</TableCell>
                <TableCell>{t('templates.colCode')}</TableCell>
                <TableCell>{t('templates.subject')}</TableCell>
                <TableCell>{t('templates.colSource')}</TableCell>
                <TableCell align="right">{t('templates.colActions')}</TableCell>
              </TableRow>
            </TableHead>
            <TableBody>
              {(catalog.data ?? []).map((entry) => {
                const override = transactionalOverridesByCode.get(entry.code);
                return (
                  <TableRow key={entry.code} hover>
                    <TableCell>
                      <Typography variant="body2" sx={{ fontWeight: 500 }}>
                        {entry.name}
                      </Typography>
                      <Typography variant="caption" color="text.secondary">
                        {entry.description}
                      </Typography>
                    </TableCell>
                    <TableCell>{entry.code}</TableCell>
                    <TableCell>{override?.subject ?? entry.default_subject}</TableCell>
                    <TableCell>
                      <Chip
                        size="small"
                        variant="outlined"
                        color={override?.is_active ? 'primary' : 'default'}
                        label={
                          override
                            ? override.is_active
                              ? t('templates.customOverride')
                              : t('templates.inactive')
                            : t('templates.builtInDefault')
                        }
                      />
                    </TableCell>
                    <TableCell align="right">
                      <Button size="small" onClick={() => openTransactionalEditor(entry)}>
                        {t('common:actions.edit')}
                      </Button>
                      {override && (
                        <Button
                          size="small"
                          color="warning"
                          onClick={() =>
                            resetOverride.mutate({ code: entry.code, locale: selectedLocale })
                          }
                        >
                          {t('templates.resetToDefault')}
                        </Button>
                      )}
                    </TableCell>
                  </TableRow>
                );
              })}
            </TableBody>
          </Table>
        </TableScroll>
      )}

      <Divider sx={{ my: 3 }} />

      {/* Campaign Templates */}
      <Stack
        direction="row"
        sx={{
          justifyContent: 'space-between',
          mb: 2,
        }}
      >
        <Typography variant="h6">{t('templates.title')}</Typography>
        <Button variant="contained" onClick={() => setEditor(EMPTY_CAMPAIGN_EDITOR)}>
          {t('templates.new')}
        </Button>
      </Stack>

      {isPhone ? (
        <Box>
          {campaignTemplates.map((tpl: EmailTemplate) => (
            <Box
              key={tpl.id}
              sx={{ borderBottom: '1px solid', borderColor: 'divider' }}
            >
              <MobileCardRow
                title={tpl.name}
                subtitle={`${tpl.code} (${tpl.locale})`}
                meta={
                  tpl.variables.length
                    ? t('templates.variablesLine', { vars: tpl.variables.join(', ') })
                    : t('templates.noVariables')
                }
                status={
                  <Chip
                    size="small"
                    variant="outlined"
                    label={tpl.is_active ? t('templates.active') : t('templates.inactive')}
                    color={tpl.is_active ? 'success' : 'default'}
                  />
                }
                footer={
                  <>
                    <Button
                      size="small"
                      onClick={() =>
                        setEditor({
                          id: tpl.id,
                          category: 'campaign',
                          locale: tpl.locale,
                          input: {
                            code: tpl.code,
                            name: tpl.name,
                            subject: tpl.subject,
                            body_html: tpl.body_html,
                            body_text: tpl.body_text,
                            variables: tpl.variables,
                            locale: tpl.locale,
                            category: 'campaign',
                            is_active: tpl.is_active,
                          },
                        })
                      }
                    >
                      {t('common:actions.edit')}
                    </Button>
                    {tpl.is_active && (
                      <Button size="small" color="error" onClick={() => deactivate.mutate(tpl.id)}>
                        {t('templates.deactivate')}
                      </Button>
                    )}
                  </>
                }
              />
            </Box>
          ))}
        </Box>
      ) : (
        <TableScroll>
          <Table size="small">
            <TableHead>
              <TableRow>
                <TableCell>{t('templates.colCode')}</TableCell>
                <TableCell>{t('templates.colName')}</TableCell>
                <TableCell>{t('templates.colVariables')}</TableCell>
                <TableCell>{t('templates.colActive')}</TableCell>
                <TableCell align="right">{t('templates.colActions')}</TableCell>
              </TableRow>
            </TableHead>
            <TableBody>
              {campaignTemplates.map((tpl: EmailTemplate) => (
                <TableRow key={tpl.id} hover>
                  <TableCell>{tpl.code}</TableCell>
                  <TableCell>{tpl.name}</TableCell>
                  <TableCell>{tpl.variables.join(', ') || '—'}</TableCell>
                  <TableCell>{tpl.is_active ? t('common:actions.yes') : t('common:actions.no')}</TableCell>
                  <TableCell align="right">
                    <Button
                      size="small"
                      onClick={() =>
                        setEditor({
                          id: tpl.id,
                          category: 'campaign',
                          locale: tpl.locale,
                          input: {
                            code: tpl.code,
                            name: tpl.name,
                            subject: tpl.subject,
                            body_html: tpl.body_html,
                            body_text: tpl.body_text,
                            variables: tpl.variables,
                            locale: tpl.locale,
                            category: 'campaign',
                            is_active: tpl.is_active,
                          },
                        })
                      }
                    >
                      {t('common:actions.edit')}
                    </Button>
                    {tpl.is_active && (
                      <Button size="small" color="error" onClick={() => deactivate.mutate(tpl.id)}>
                        {t('templates.deactivate')}
                      </Button>
                    )}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </TableScroll>
      )}

      {editor && (
        <TemplateEditorDialog
          key={`${editor.category}-${editor.locale}-${editor.input.code}-${editor.id ?? 'new'}`}
          editor={editor}
          onClose={() => setEditor(null)}
          onSaved={invalidate}
          onResetOverride={(code, locale) => resetOverride.mutate({ code, locale })}
        />
      )}
    </Box>
  );
}
