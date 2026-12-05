import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  listTemplates: vi.fn(),
  listTemplateCatalog: vi.fn(),
  createTemplate: vi.fn(),
  updateTemplate: vi.fn(),
  previewTemplate: vi.fn(),
  testSendTemplate: vi.fn(),
  resetTemplateOverride: vi.fn(),
  deactivateTemplate: vi.fn(),
}));

vi.mock('../api', () => ({
  CommunicationsApi: {
    listTemplates: mocks.listTemplates,
    listTemplateCatalog: mocks.listTemplateCatalog,
    createTemplate: mocks.createTemplate,
    updateTemplate: mocks.updateTemplate,
    previewTemplate: mocks.previewTemplate,
    testSendTemplate: mocks.testSendTemplate,
    resetTemplateOverride: mocks.resetTemplateOverride,
    deactivateTemplate: mocks.deactivateTemplate,
  },
}));

vi.mock('../../../hooks/useIsPhone', () => ({
  useIsPhone: () => false,
}));

import { TemplatesTab } from './TemplatesTab';

const renderStudio = () =>
  render(
    <QueryClientProvider
      client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}
    >
      <TemplatesTab />
    </QueryClientProvider>,
  );

describe('TemplatesTab', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.listTemplates.mockResolvedValue([
      {
        id: 77,
        code: 'room_assigned',
        name: 'Room Ready Custom',
        subject: 'Custom room subject {{room_number}}',
        body_html: '<p>Room {{room_number}}</p>',
        body_text: null,
        variables: ['guest_name', 'room_number'],
        locale: 'en',
        category: 'transactional',
        is_active: true,
        created_at: '2026-12-05T00:00:00Z',
        updated_at: '2026-12-05T00:00:00Z',
      },
    ]);
    mocks.listTemplateCatalog.mockResolvedValue([
      {
        code: 'room_assigned',
        name: 'Room Assigned',
        description: 'Sent when room is assigned',
        locale: 'en',
        allowed_variables: ['guest_name', 'room_number'],
        default_subject: 'Default room subject',
        default_body_html: '<p>Default</p>',
        default_body_text: 'Default',
      },
    ]);
    mocks.previewTemplate.mockResolvedValue({
      subject: 'Rendered Subject',
      body_html: '<p>Sandboxed Email Body</p>',
      body_text: 'Sandboxed Email Body',
    });
    mocks.resetTemplateOverride.mockResolvedValue({ status: 'reset' });
    mocks.testSendTemplate.mockResolvedValue({ status: 'sent' });
  });

  afterEach(cleanup);

  it('renders transactional catalog with custom override badge, sandboxed preview iframe, and reset action', async () => {
    renderStudio();

    await waitFor(() => expect(screen.getByText('Room Assigned')).toBeTruthy());
    expect(screen.getByText('Custom override')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Render preview' })).toBeTruthy());

    // Variable chip insertion updates the field cleanly
    fireEvent.click(screen.getByRole('button', { name: '{{guest_name}}' }));

    fireEvent.click(screen.getByRole('button', { name: 'Render preview' }));
    await waitFor(() => {
      const iframe = screen.getByTitle('Live sandboxed preview') as HTMLIFrameElement;
      expect(iframe.getAttribute('sandbox')).toBe('');
      expect(iframe.getAttribute('srcdoc')).toContain('Sandboxed Email Body');
    });

    // Reset override invokes DELETE endpoint
    fireEvent.click(screen.getByRole('button', { name: 'Reset to default' }));
    await waitFor(() =>
      expect(mocks.resetTemplateOverride).toHaveBeenCalledWith('room_assigned', 'en'),
    );
  });
});
