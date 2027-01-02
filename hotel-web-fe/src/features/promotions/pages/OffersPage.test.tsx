import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  token: null as string | null,
}));

vi.mock('../../../router', () => ({
  useNavigate: () => vi.fn(),
}));

vi.mock('../../guest-portal/hooks/usePortalSessionBootstrap', () => ({
  usePortalSessionBootstrap: () => ({ token: mocks.token }),
}));

vi.mock('../components/PromotionCatalog', () => ({
  PromotionCatalog: ({ token }: { token?: string }) => (
    <div data-testid="promotion-catalog" data-token={token ?? ''} />
  ),
}));

vi.mock('../../guest-portal/theme/GuestPortalThemeProvider', () => ({
  GuestPortalThemeProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

import OffersPage from './OffersPage';
import { expectNoCriticalAxeViolations } from '../../../test/axe';

describe('OffersPage', () => {
  afterEach(() => {
    mocks.token = null;
    cleanup();
  });

  it('renders the offers hero and passes active portal token when signed in', () => {
    mocks.token = 'portal-tok-123';
    render(<OffersPage />);
    expect(screen.getByRole('heading', { level: 1 })).toBeTruthy();
    expect(screen.getByTestId('promotion-catalog').getAttribute('data-token')).toBe(
      'portal-tok-123',
    );
  });

  it('reports no critical axe violations', async () => {
    const { container } = render(<OffersPage />);
    await expectNoCriticalAxeViolations(container);
  });
});
