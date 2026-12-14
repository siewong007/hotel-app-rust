import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { HTTPError } from 'ky';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetLocaleStoreForTests, setActiveLocale } from '../../../i18n/localeStore';
// Non-English bundles are lazy chunks (see src/i18n/resources/index.ts). The app
// awaits them at boot; a test that asserts translated copy must do the same, or
// it reads the English fallback and fails on a difference that is not a bug.
import { ensureLocaleLoaded } from '../../../i18n/resources';

const mocks = vi.hoisted(() => ({
  navigate: vi.fn(),
  paymentConfig: vi.fn(),
  publicCreate: vi.fn(),
  publicQuote: vi.fn(),
  publicSearch: vi.fn(),
  memberCreate: vi.fn(),
  memberQuote: vi.fn(),
  memberSearch: vi.fn(),
  voucherOptions: vi.fn(),
  listVouchers: vi.fn(),
  createSession: vi.fn(),
  me: vi.fn(),
}));

// Signed out: no account at all. This is what `needsLogin` means, and it used
// to bounce straight to the sign-in page.
vi.mock('../../../auth/AuthContext', () => ({
  useAuth: () => ({ user: undefined, isAuthenticated: false, isLoading: false }),
}));

vi.mock('../../../router', () => ({
  useNavigate: () => mocks.navigate,
  Navigate: ({ to }: { to: string }) => <div data-testid="redirected" data-to={to} />,
}));

vi.mock('../../promotions/api/portalPromotionsApi', () => ({
  PortalPromotionsApi: { listVouchers: (...a: unknown[]) => mocks.listVouchers(...a) },
}));

vi.mock('../api/guestPortalDashboard.service', () => ({
  GuestPortalDashboardService: {
    createSession: (...a: unknown[]) => mocks.createSession(...a),
    me: (...a: unknown[]) => mocks.me(...a),
  },
}));

vi.mock('../../../api/guestPortal.service', () => ({
  GuestPortalService: { paymentConfig: (...a: unknown[]) => mocks.paymentConfig(...a) },
}));

vi.mock('../api/portalTokenStore', () => ({ setPortalToken: vi.fn() }));
vi.mock('../api/usePortalSession', () => ({ usePortalSession: () => ({ token: null }) }));

vi.mock('./api', () => ({
  GuestBookingApi: {
    create: (...a: unknown[]) => mocks.memberCreate(...a),
    quote: (...a: unknown[]) => mocks.memberQuote(...a),
    search: (...a: unknown[]) => mocks.memberSearch(...a),
    voucherOptions: (...a: unknown[]) => mocks.voucherOptions(...a),
  },
  PublicBookingApi: {
    create: (...a: unknown[]) => mocks.publicCreate(...a),
    quote: (...a: unknown[]) => mocks.publicQuote(...a),
    search: (...a: unknown[]) => mocks.publicSearch(...a),
  },
}));

vi.mock('./useAvailabilitySocket', () => ({ useAvailabilitySocket: vi.fn() }));

import PortalBookingPage from './PortalBookingPage';
import { expectNoAxeViolations } from '../../../test/axe';

const offer = {
  room_type_id: 7,
  room_type_code: 'DLX',
  room_type_name: 'Deluxe Room',
  description: null,
  max_occupancy: 2,
  bed_type: 'King',
  bed_count: 1,
  images: [],
  features: [],
  available_rooms: 3,
  currency: 'MYR',
  nightly_rates: [{ date: '2026-07-17', rate_plan_code: 'BASE', amount: '250.00' }],
  subtotal: '250.00',
  discount_amount: '0.00',
  tax_amount: '0.00',
  total_amount: '250.00',
};

const quote = {
  room_type_id: 7,
  room_type_code: 'DLX',
  room_type_name: 'Deluxe Room',
  check_in_date: '2026-07-17',
  check_out_date: '2026-07-18',
  adults: 1,
  children: 0,
  currency: 'MYR',
  nightly_rates: [{ date: '2026-07-17', rate_plan_code: 'BASE', amount: '250.00' }],
  subtotal: '250.00',
  discount_amount: '0.00',
  tax_amount: '0.00',
  total_amount: '250.00',
  voucher_id: null,
  voucher_name: null,
  complimentary_dates: [],
  complimentary_nights: 0,
  complimentary_discount: '0.00',
  credits_available: 0,
};

/** Walk to the review step and fill in everything except tourism type. */
async function reachReviewStep() {
  render(<PortalBookingPage />);
  fireEvent.click(screen.getByRole('button', { name: 'Search' }));
  await addRoomAndCheckout();
  await screen.findByText('Review your stay');
}

function fillContactDetails() {
  fireEvent.change(screen.getByRole('textbox', { name: /Nickname/ }), {
    target: { value: 'Ahmad' },
  });
  fireEvent.change(screen.getByRole('textbox', { name: /Email/ }), {
    target: { value: 'ahmad@example.com' },
  });
}

/** Ticks the two consents the booking form requires (PDPA: never pre-ticked). */
function acceptRequiredConsents() {
  fireEvent.click(
    screen.getByRole('checkbox', { name: /Booking Terms and Conditions/ }),
  );
  fireEvent.click(screen.getByRole('checkbox', { name: /Privacy Notice/ }));
}

beforeAll(async () => {
  await ensureLocaleLoaded('ms');
});

/** Rooms are added via the per-card stepper; the floating bar checks out. */
async function addRoomAndCheckout() {
  const [add] = await screen.findAllByRole('button', { name: /^Add a .* room$/ });
  fireEvent.click(add);
  fireEvent.click(screen.getByRole('button', { name: 'Checkout' }));
}
afterEach(() => window.sessionStorage.clear());

describe('PortalBookingPage anonymous checkout', () => {
  beforeEach(() => {
    mocks.navigate.mockReset();
    mocks.publicCreate.mockReset();
    mocks.publicQuote.mockReset().mockResolvedValue(quote);
    mocks.publicSearch.mockReset().mockResolvedValue([offer]);
    mocks.memberCreate.mockReset();
    mocks.memberQuote.mockReset();
    mocks.memberSearch.mockReset();
    mocks.voucherOptions.mockReset();
    mocks.listVouchers.mockReset();
    mocks.me.mockReset();
    mocks.paymentConfig.mockReset().mockResolvedValue({
      paypal_enabled: false,
      paypal_client_id: null,
      bank_details: { bank_name: 'Maybank', account_name: 'Salim Inn', account_number: '5112' },
    });
  });

  afterEach(() => {
    cleanup();
    resetLocaleStoreForTests();
  });

  it('opens on Choose with the landing page’s room highlighted when the URL carries a valid prefill', async () => {
    const day = (n: number) => {
      const d = new Date();
      d.setDate(d.getDate() + n);
      return [d.getFullYear(), String(d.getMonth() + 1).padStart(2, '0'), String(d.getDate()).padStart(2, '0')].join('-');
    };
    const other = { ...offer, room_type_id: 3, room_type_code: 'STDQ', room_type_name: 'Standard Queen' };
    mocks.publicSearch.mockResolvedValue([other, offer]);
    window.history.replaceState(null, '', `/guest-portal?view=booking&check_in_date=${day(14)}&check_out_date=${day(16)}&adults=2&children=0&room_type=DLX`);
    try {
      const { container } = render(<PortalBookingPage />);
      // The search runs on arrival — no click — with the handed-over stay.
      await waitFor(() => expect(mocks.publicSearch).toHaveBeenCalledTimes(1));
      expect(mocks.publicSearch).toHaveBeenCalledWith({ check_in_date: day(14), check_out_date: day(16), adults: 2, children: 0 });
      expect(await screen.findByText('Your selection')).toBeTruthy();
      const cards = container.querySelectorAll('article');
      expect(cards[0].getAttribute('data-prefilled-room')).toBe('true');
      expect(cards[0].textContent).toContain('Deluxe Room');
      expect(cards[1].hasAttribute('data-prefilled-room')).toBe(false);
      expect((screen.getByRole('spinbutton', { name: 'Adults' }) as HTMLInputElement).value).toBe('2');
      // Splash hold is released once the search settles.
      await waitFor(() => expect(container.querySelector('[data-boot-hold]')).toBeNull());
    } finally {
      window.history.replaceState(null, '', '/');
    }
  });

  it('falls back to the normal Search step when the prefill is invalid', async () => {
    window.history.replaceState(null, '', '/guest-portal?view=booking&check_in_date=2020-01-01&check_out_date=2020-01-02&adults=2&room_type=DLX');
    try {
      render(<PortalBookingPage />);
      expect(await screen.findByRole('button', { name: 'Search' })).toBeTruthy();
      await new Promise((resolve) => setTimeout(resolve, 50));
      expect(mocks.publicSearch).not.toHaveBeenCalled();
      expect((screen.getByRole('spinbutton', { name: 'Adults' }) as HTMLInputElement).value).toBe('1');
    } finally {
      window.history.replaceState(null, '', '/');
    }
  });

  it('renders search and review labels in Bahasa Melayu when that is the active language', async () => {
    setActiveLocale('ms');
    render(<PortalBookingPage />);

    expect(screen.getByRole('heading', { name: 'Cari' })).toBeTruthy();
    expect(screen.getByLabelText('Daftar Masuk')).toBeTruthy();
    expect(screen.getByLabelText('Daftar Keluar')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Cari' })).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Cari' }));
    const [tambah] = await screen.findAllByRole('button', { name: /^Tambah satu bilik / });
    fireEvent.click(tambah);
    fireEvent.click(screen.getByRole('button', { name: 'Teruskan' }));
    expect(await screen.findByRole('heading', { name: 'Semak penginapan anda' })).toBeTruthy();
    expect(screen.getByRole('heading', { name: 'Butiran anda' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Teruskan ke pembayaran' })).toBeTruthy();
  });

  it('keeps Checkout usable for a signed-out guest while Turnstile is enabled', async () => {
    vi.stubEnv('VITE_APP_TARGET', 'web');
    vi.stubEnv('VITE_TURNSTILE_SITE_KEY', 'site-key');
    try {
      render(<PortalBookingPage />);
      fireEvent.click(screen.getByRole('button', { name: 'Search' }));
      const [add] = await screen.findAllByRole('button', { name: /^Add a .* room$/ });
      fireEvent.click(add);
      const checkout = screen.getByRole('button', { name: 'Checkout' });
      expect((checkout as HTMLButtonElement).disabled).toBe(false);
      expect(checkout.textContent).toContain('Checkout');
      expect(checkout.querySelector('[role="progressbar"]')).toBeNull();
      fireEvent.click(checkout);
      expect(await screen.findByText('Review your stay')).toBeTruthy();
    } finally {
      document.getElementById('cloudflare-turnstile-script')?.remove();
      delete (window as { turnstile?: unknown }).turnstile;
      vi.unstubAllEnvs();
    }
  });

  it('shows a quote failure and leaves Checkout ready to try that room again', async () => {
    mocks.publicQuote.mockRejectedValueOnce(new Error('down'));
    render(<PortalBookingPage />);
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
    const [add] = await screen.findAllByRole('button', { name: /^Add a .* room$/ });
    fireEvent.click(add);
    fireEvent.click(screen.getByRole('button', { name: 'Checkout' }));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('Unable to quote this room type.');
    const checkout = screen.getByRole('button', { name: 'Checkout' });
    expect((checkout as HTMLButtonElement).disabled).toBe(false);
    expect(checkout.querySelector('[role="progressbar"]')).toBeNull();
    mocks.publicQuote.mockResolvedValue(quote);
    fireEvent.click(checkout);
    expect(await screen.findByText('Review your stay')).toBeTruthy();
  });

  it('explains a failed human check and lets the guest retry it', async () => {
    vi.stubEnv('VITE_APP_TARGET', 'web');
    vi.stubEnv('VITE_TURNSTILE_SITE_KEY', 'site-key');
    try {
      render(<PortalBookingPage />);
      fireEvent.click(screen.getByRole('button', { name: 'Search' }));
      const [add] = await screen.findAllByRole('button', { name: /^Add a .* room$/ });
      fireEvent.click(add);
      fireEvent.click(screen.getByRole('button', { name: 'Checkout' }));
      await screen.findByText('Review your stay');
      const script = document.getElementById('cloudflare-turnstile-script') as HTMLScriptElement;
      expect(script).toBeTruthy();
      act(() => script.dispatchEvent(new Event('error')));
      expect(await screen.findByText(/Verification is unavailable/)).toBeTruthy();
      const retry = screen.getByRole('button', { name: 'Retry' });
      expect((retry as HTMLButtonElement).disabled).toBe(false);
      expect(retry.querySelector('[role="progressbar"]')).toBeNull();
      fireEvent.click(retry);
      await waitFor(() => expect(screen.queryByText(/Verification is unavailable/)).toBeNull());
      expect(screen.getByRole('button', { name: 'Continue to payment' }).hasAttribute('disabled')).toBe(false);
    } finally {
      document.getElementById('cloudflare-turnstile-script')?.remove();
      delete (window as { turnstile?: unknown }).turnstile;
      vi.unstubAllEnvs();
    }
  });

  it('lets a visitor with no account search instead of bouncing to sign-in', async () => {
    render(<PortalBookingPage />);

    expect(screen.queryByTestId('redirected')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Search' }));

    await screen.findAllByRole('button', { name: /^Add a .* room$/ });
    expect(mocks.publicSearch).toHaveBeenCalledTimes(1);
    // The account-authenticated endpoints are never reached without a session.
    expect(mocks.memberSearch).not.toHaveBeenCalled();
  });

  it('prices a room without asking the voucher-eligibility endpoint', async () => {
    await reachReviewStep();

    expect(mocks.publicQuote).toHaveBeenCalledWith(
      expect.objectContaining({ room_type_id: 7 }),
    );
    expect(mocks.voucherOptions).not.toHaveBeenCalled();
    // Discounts and rewards belong to an account, so neither control is offered.
    expect(screen.queryByRole('combobox', { name: 'Voucher' })).toBeNull();
    expect(screen.queryByText(/complimentary/i)).toBeNull();
  });

  it('collects contact details in place of the account profile', async () => {
    await reachReviewStep();

    expect(screen.getByRole('textbox', { name: /Nickname/ })).toBeTruthy();
    expect(screen.getByRole('textbox', { name: /Email/ })).toBeTruthy();
    expect(screen.getByRole('combobox', { name: /Guest type/ })).toBeTruthy();
  });

  it('refuses to book until tourism type is chosen explicitly', async () => {
    await reachReviewStep();
    fillContactDetails();
    // Consent given, so the only thing left to reject is the missing tourism
    // type — otherwise this test would pass for the wrong reason.
    acceptRequiredConsents();

    fireEvent.click(screen.getByRole('button', { name: 'Continue to payment' }));

    // Tourism type drives tourism tax, so it is never defaulted for the guest.
    await screen.findByText(/local or foreign tourist/i);
    expect(mocks.publicCreate).not.toHaveBeenCalled();
  });

  it('refuses to book without a usable email address', async () => {
    await reachReviewStep();
    fireEvent.change(screen.getByRole('textbox', { name: /Nickname/ }), {
      target: { value: 'Ahmad' },
    });
    fireEvent.change(screen.getByRole('textbox', { name: /Email/ }), {
      target: { value: 'not-an-email' },
    });
    acceptRequiredConsents();

    fireEvent.click(screen.getByRole('button', { name: 'Continue to payment' }));

    await screen.findByText(/valid email address/i);
    expect(mocks.publicCreate).not.toHaveBeenCalled();
  });

  it('refuses to book until the terms and privacy notice are accepted', async () => {
    await reachReviewStep();
    fillContactDetails();
    fireEvent.mouseDown(screen.getByRole('combobox', { name: /Guest type/ }));
    fireEvent.click(screen.getByRole('option', { name: /Foreign tourist/ }));

    // Changing tourism type re-quotes; the button is absent while that runs.
    const confirm = await screen.findByRole('button', { name: 'Continue to payment' });

    // Everything else is valid, so a refusal here can only be the consent gate.
    fireEvent.click(confirm);

    await screen.findByText(/accept the Booking Terms and the Privacy Notice/i);
    expect(mocks.publicCreate).not.toHaveBeenCalled();
  });

  it('never pre-ticks a consent box', async () => {
    await reachReviewStep();

    // Consent must be a positive act under the PDPA, so a pre-ticked box is not
    // consent at all.
    for (const box of screen.getAllByRole('checkbox')) {
      expect((box as HTMLInputElement).checked).toBe(false);
    }
  });

  it('books at list price, carrying no voucher or credits', async () => {
    mocks.publicCreate.mockResolvedValue({
      booking_id: 91,
      booking_number: 'SI-20260717-0004',
      room_type_name: 'Deluxe Room',
      check_in_date: '2026-07-17',
      check_out_date: '2026-07-18',
      status: 'pending_payment',
      payment_status: 'unpaid',
      currency: 'MYR',
      subtotal: '250.00',
      discount_amount: '0.00',
      tax_amount: '0.00',
      total_amount: '250.00',
      created_at: '2026-07-10T00:00:00Z',
      access_token: 'booking-scoped-token',
    });

    await reachReviewStep();
    fillContactDetails();
    acceptRequiredConsents();
    fireEvent.mouseDown(screen.getByRole('combobox', { name: /Guest type/ }));
    fireEvent.click(screen.getByRole('option', { name: /Foreign tourist/ }));

    await waitFor(() =>
      expect(mocks.publicQuote.mock.calls.some((call) => {
        const body = call[0] as { tourism_type?: string };
        return body.tourism_type === 'foreign';
      })).toBe(true),
    );

    fireEvent.click(screen.getByRole('button', { name: 'Continue to payment' }));

    await waitFor(() => expect(mocks.publicCreate).toHaveBeenCalledTimes(1));
    const payload = mocks.publicCreate.mock.calls[0][0] as Record<string, unknown>;
    expect(payload.guest).toMatchObject({
      first_name: 'Ahmad',
      email: 'ahmad@example.com',
      tourism_type: 'foreign',
    });
    expect(payload.expected_total).toBe('250.00');
    expect(mocks.publicQuote.mock.calls.some((call) => {
      const body = call[0] as { tourism_type?: string };
      return body.tourism_type === 'foreign';
    })).toBe(true);
    expect(payload).not.toHaveProperty('voucher_id');
    expect(payload).not.toHaveProperty('complimentary_dates');
    // The consent the guest gave travels with the booking, pinned to the
    // version of the text they were shown.
    expect(payload.consents).toEqual([
      { document: 'terms_of_service', version: '2026-11-18', granted: true, locale: 'en' },
      { document: 'privacy_notice', version: '2026-11-18', granted: true, locale: 'en' },
    ]);
    // Untouched optional box is sent as an explicit refusal, not omitted.
    expect(payload.marketing_opt_in).toBe(false);
    expect(mocks.memberCreate).not.toHaveBeenCalled();

    // The booking number is the guest's way back once the link lapses, so it is
    // shown as the confirmation heading AND spelled out in the retrieval note.
    expect(await screen.findAllByText('SI-20260717-0004')).toHaveLength(2);
    expect(screen.getByText(/how you reopen this booking later/i)).toBeTruthy();
    expect(
      screen.getByText(/if it is not in Primary, check Spam and Promotions/i),
    ).toBeTruthy();
  });

  /** Reaches review with everything valid and the tourism re-quote settled, so
   *  the only thing left to fail is the nickname. Returns the quote-call count
   *  at that point. */
  async function reachSubmittableReview() {
    await reachReviewStep();
    fillContactDetails();
    acceptRequiredConsents();
    fireEvent.mouseDown(screen.getByRole('combobox', { name: /Guest type/ }));
    fireEvent.click(screen.getByRole('option', { name: /Foreign tourist/ }));
    await waitFor(() =>
      expect(mocks.publicQuote.mock.calls.some((call) => {
        const body = call[0] as { tourism_type?: string };
        return body.tourism_type === 'foreign';
      })).toBe(true),
    );
    return mocks.publicQuote.mock.calls.length;
  }

  it('keeps the guest on review when the nickname is taken, without re-quoting', async () => {
    const quotesBeforeSubmit = await reachSubmittableReview();

    // ky 2 pre-parses the error body onto `error.data` (see ky's Ky.js, which
    // assigns `httpError.data` before throwing), so mirror that here rather
    // than leaving the body only on the response stream.
    const body = {
      error: 'This nickname is already used. Please choose another.',
      code: 'guest_name_taken',
    };
    const taken = new HTTPError(
      new Response(JSON.stringify(body), { status: 409, statusText: 'Conflict' }),
      new Request('http://localhost/api/booking/reservations', { method: 'POST' }),
      {} as never,
    );
    (taken as unknown as { data: unknown }).data = body;
    mocks.publicCreate.mockRejectedValueOnce(taken);

    fireEvent.click(screen.getByRole('button', { name: 'Continue to payment' }));

    // Shown twice on purpose: the banner says what happened, and the field
    // says which box to fix.
    expect((await screen.findAllByText(/already used/i)).length).toBeGreaterThan(1);
    // The stay and room have not changed, so a name collision must not churn
    // the price the guest is looking at.
    expect(mocks.publicQuote.mock.calls.length).toBe(quotesBeforeSubmit);
    // Still on review, with the nickname box flagged and ready to correct.
    const nickname = screen.getByRole('textbox', { name: /Nickname/ });
    expect(nickname.getAttribute('aria-invalid')).toBe('true');
  });

  it('sends the nickname as first_name and never a last name', async () => {
    await reachSubmittableReview();

    fireEvent.click(screen.getByRole('button', { name: 'Continue to payment' }));

    await waitFor(() => expect(mocks.publicCreate).toHaveBeenCalledTimes(1));
    const payload = mocks.publicCreate.mock.calls[0][0] as { guest: Record<string, unknown> };
    expect(payload.guest.first_name).toBe('Ahmad');
    // The legal name belongs to check-in; the booking form must not send one.
    expect('last_name' in payload.guest).toBe(false);
  });

  it('sends the chosen smoking preference with an anonymous booking', async () => {
    await reachSubmittableReview();

    fireEvent.click(screen.getByRole('radio', { name: 'Smoking' }));
    fireEvent.click(screen.getByRole('button', { name: 'Continue to payment' }));

    await waitFor(() => expect(mocks.publicCreate).toHaveBeenCalledTimes(1));
    const payload = mocks.publicCreate.mock.calls[0][0] as Record<string, unknown>;
    expect(payload.smoking_preference).toBe('smoking');
  });

  it('omits smoking_preference from an anonymous booking when "No preference" is kept', async () => {
    await reachSubmittableReview();

    expect((screen.getByRole('radio', { name: 'No preference' }) as HTMLInputElement).checked).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: 'Continue to payment' }));

    await waitFor(() => expect(mocks.publicCreate).toHaveBeenCalledTimes(1));
    expect(mocks.publicCreate.mock.calls[0][0]).not.toHaveProperty('smoking_preference');
  });

  it('has no axe violations on the populated rate selection', async () => {
    const { container } = render(<PortalBookingPage />);

    fireEvent.click(screen.getByRole('button', { name: 'Search' }));
    expect(await screen.findAllByRole('button', { name: /^Add a .* room$/ })).toBeTruthy();
    await expectNoAxeViolations(container);
  });
});
