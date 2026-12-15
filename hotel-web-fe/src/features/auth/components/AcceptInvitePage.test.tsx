import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  acceptInvite: vi.fn(),
  searchParams: new URLSearchParams('token=invite_tok_1'),
  setSearchParams: vi.fn(),
  navigate: vi.fn(),
}));

vi.mock('../../../router', () => ({
  useNavigate: () => mocks.navigate,
  useSearchParams: () => [mocks.searchParams, mocks.setSearchParams],
}));

vi.mock('../../../api', () => ({
  AuthService: { acceptInvite: mocks.acceptInvite },
}));

import AcceptInvitePage from './AcceptInvitePage';
import { expectNoCriticalAxeViolations } from '../../../test/axe';
import { APIError } from '../../../api/client';

describe('AcceptInvitePage', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.searchParams = new URLSearchParams('token=invite_tok_1');
    mocks.acceptInvite.mockResolvedValue({ success: true });
  });

  afterEach(cleanup);

  it('shows an error immediately when no invite token is present', () => {
    mocks.searchParams = new URLSearchParams();
    render(<AcceptInvitePage />);
    expect(screen.getByText(/no invite token/i)).toBeTruthy();
    expect(mocks.acceptInvite).not.toHaveBeenCalled();
  });

  it('validates password length and confirmation match before calling API', async () => {
    render(<AcceptInvitePage />);

    const passwordInput = screen.getByLabelText(/^password/i);
    const confirmInput = screen.getByLabelText(/confirm password/i);
    const submitBtn = screen.getByRole('button', { name: /complete setup/i });

    fireEvent.change(passwordInput, { target: { value: 'short' } });
    fireEvent.change(confirmInput, { target: { value: 'short' } });
    fireEvent.click(submitBtn);

    expect(screen.getByText(/at least 8 characters/i)).toBeTruthy();
    expect(mocks.acceptInvite).not.toHaveBeenCalled();

    fireEvent.change(passwordInput, { target: { value: 'StrongPass123!' } });
    fireEvent.change(confirmInput, { target: { value: 'Different123!' } });
    fireEvent.click(submitBtn);

    expect(screen.getByText(/do not match/i)).toBeTruthy();
    expect(mocks.acceptInvite).not.toHaveBeenCalled();
  });

  it('submits token and password and navigates to login on success', async () => {
    render(<AcceptInvitePage />);

    fireEvent.change(screen.getByLabelText(/^password/i), { target: { value: 'StrongPass123!' } });
    fireEvent.change(screen.getByLabelText(/confirm password/i), { target: { value: 'StrongPass123!' } });
    fireEvent.click(screen.getByRole('button', { name: /complete setup/i }));

    await waitFor(() =>
      expect(mocks.acceptInvite).toHaveBeenCalledWith('invite_tok_1', 'StrongPass123!'),
    );
    expect(await screen.findByText(/account ready/i)).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /go to login/i }));
    expect(mocks.navigate).toHaveBeenCalledWith('/login', { replace: true });
  });

  it('surfaces backend error message when acceptInvite fails', async () => {
    mocks.acceptInvite.mockRejectedValue(
      new APIError('Invite token expired', 400),
    );
    render(<AcceptInvitePage />);

    fireEvent.change(screen.getByLabelText(/^password/i), { target: { value: 'StrongPass123!' } });
    fireEvent.change(screen.getByLabelText(/confirm password/i), { target: { value: 'StrongPass123!' } });
    fireEvent.click(screen.getByRole('button', { name: /complete setup/i }));

    expect(await screen.findByText('Invite token expired')).toBeTruthy();
  });

  it('reports no critical axe violations', async () => {
    const { container } = render(<AcceptInvitePage />);
    await expectNoCriticalAxeViolations(container);
  });
});
