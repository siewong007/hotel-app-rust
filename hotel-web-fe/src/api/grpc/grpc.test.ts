import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ConnectError, Code } from '@connectrpc/connect';
import { create, fromJson } from '@bufbuild/protobuf';
import { ValueSchema } from '@bufbuild/protobuf/wkt';

import {
  bookingClient,
  guestClient,
  grpcInterceptor,
  housekeepingClient,
  maintenanceClient,
  resetGrpcTransportForTests,
  roomClient,
  roomTypeClient,
} from '../grpcClient';
import { grpcEnabled, setGrpcContexts } from './flags';
import { roomFromPb, updateRoom, updateRoomType } from './rooms';
import { listTasks, listTickets, taskFromPb, updateTask, updateTicket } from './housekeeping';
import { guestFromPb, updateGuest } from './guests';
import { ledgerFromPb, ledgerSummaryFromPb } from './ledgers';
import {
  paymentEntryFromPb,
  paymentWorkflowSummaryFromPb,
  pendingPaymentEntryFromPb,
} from './payments';
import {
  bookingBoardSummaryFromPb,
  bookingFromPb,
  bookingWithDetailsFromPb,
  checkInAdvisoryFromPb,
  updateBooking,
} from './bookings';
import {
  enumToRest,
  isoOrYmdToTimestamp,
  moneyToMajor,
  nameId,
  restToEnum,
  stringToGdate,
  toGrpcError,
} from './convert';
import { API_NOTIFICATION_EVENT, type ApiNotificationDetail } from '../../utils/apiNotifications';
import { setAccessToken, clearAccessToken } from '../../auth/tokenStore';
import { queryClient } from '../queryClient';
import { storage } from '../../utils/storage';
import { RoomSchema, RoomStatus } from '../../gen/hotel/rooms/v1/room_pb';
import {
  HousekeepingTaskSchema,
  HousekeepingPriority,
} from '../../gen/hotel/housekeeping/v1/housekeeping_pb';
import {
  GuestSchema,
  GuestType as PbGuestType,
  TourismType as PbTourismType,
} from '../../gen/hotel/guests/v1/guest_pb';
import {
  CustomerLedgerSchema,
  CustomerLedgerSummarySchema,
  FolioType as PbFolioType,
  LedgerStatus as PbLedgerStatus,
  TransactionType as PbTransactionType,
} from '../../gen/hotel/ledgers/v1/ledger_pb';
import {
  PaymentEntrySchema,
  PaymentWorkflowSummarySchema,
  PendingPaymentEntrySchema,
} from '../../gen/hotel/payments/v1/payment_pb';
import {
  BookingBoardSummarySchema,
  BookingSchema,
  BookingWithDetailsSchema,
  CheckInAdvisorySchema,
} from '../../gen/hotel/bookings/v1/booking_pb';

// refreshAccessToken is the single seam the interceptor shares with the REST
// client; the mock keeps the real HttpOnly-cookie request out of tests.
const refreshMock = vi.fn<() => Promise<{ access_token: string } | null>>();
vi.mock('../client', async importOriginal => {
  const actual = await importOriginal<typeof import('../client')>();
  return { ...actual, refreshAccessToken: (...args: unknown[]) => refreshMock(...(args as [])) };
});

function unaryRequest(overrides: Record<string, unknown> = {}) {
  return {
    stream: false as const,
    service: { typeName: 'hotel.rooms.v1.RoomService' },
    method: { name: 'ListRooms' },
    header: new Headers(),
    message: {},
    requestMethod: 'POST',
    url: `${window.location.origin}/hotel.rooms.v1.RoomService/ListRooms`,
    signal: new AbortController().signal,
    contextValues: undefined,
    ...overrides,
  } as any;
}

const unaryResponse = {
  stream: false as const,
  message: {},
  header: new Headers(),
  trailer: new Headers(),
} as any;

beforeEach(() => {
  clearAccessToken();
  storage.removeItem('grpcContexts');
  resetGrpcTransportForTests();
});

afterEach(() => {
  refreshMock.mockReset();
  clearAccessToken();
  storage.removeItem('grpcContexts');
  vi.restoreAllMocks();
});

describe('grpcEnabled', () => {
  it('defaults every context off (REST stays the default transport)', () => {
    expect(grpcEnabled('rooms')).toBe(false);
    expect(grpcEnabled('housekeeping')).toBe(false);
    expect(grpcEnabled('maintenance')).toBe(false);
    expect(grpcEnabled('guests')).toBe(false);
    expect(grpcEnabled('bookings')).toBe(false);
    expect(grpcEnabled('payments')).toBe(false);
    expect(grpcEnabled('ledgers')).toBe(false);
  });

  it('honors the storage override, including an empty list forcing all off', () => {
    setGrpcContexts(['rooms']);
    expect(grpcEnabled('rooms')).toBe(true);
    expect(grpcEnabled('housekeeping')).toBe(false);
    setGrpcContexts([]);
    expect(grpcEnabled('rooms')).toBe(false);
    setGrpcContexts(null);
    expect(grpcEnabled('rooms')).toBe(false);
  });
});

describe('grpcInterceptor', () => {
  it('injects the bearer token and locale headers', async () => {
    setAccessToken('tok-123');
    const next = vi.fn(async () => unaryResponse);
    const req = unaryRequest();

    await grpcInterceptor(next)(req);

    expect(req.header.get('authorization')).toBe('Bearer tok-123');
    expect(req.header.get('accept-language')).toBeTruthy();
    expect(next).toHaveBeenCalledOnce();
  });

  it('refreshes once on Unauthenticated and retries with the fresh token', async () => {
    setAccessToken('stale');
    refreshMock.mockImplementation(async () => {
      setAccessToken('fresh');
      return { access_token: 'fresh' };
    });
    const next = vi
      .fn()
      .mockRejectedValueOnce(new ConnectError('unauthenticated', Code.Unauthenticated))
      .mockResolvedValueOnce(unaryResponse);

    const res = await grpcInterceptor(next)(unaryRequest());

    expect(refreshMock).toHaveBeenCalledOnce();
    expect(next).toHaveBeenCalledTimes(2);
    expect(res).toBe(unaryResponse);
  });

  it('clears auth and fires auth:unauthorized when refresh fails', async () => {
    setAccessToken('stale');
    refreshMock.mockResolvedValue(null);
    const next = vi.fn().mockRejectedValue(new ConnectError('unauthenticated', Code.Unauthenticated));
    const listener = vi.fn();
    window.addEventListener('auth:unauthorized', listener);

    await expect(grpcInterceptor(next)(unaryRequest())).rejects.toThrow(ConnectError);

    expect(listener).toHaveBeenCalledOnce();
    expect(next).toHaveBeenCalledOnce();
    window.removeEventListener('auth:unauthorized', listener);
  });

  it('does not refresh on non-auth errors', async () => {
    setAccessToken('tok');
    const next = vi.fn().mockRejectedValue(new ConnectError('denied', Code.PermissionDenied));

    await expect(grpcInterceptor(next)(unaryRequest())).rejects.toThrow(ConnectError);

    expect(refreshMock).not.toHaveBeenCalled();
    expect(next).toHaveBeenCalledOnce();
  });

  it('strips auth headers and skips refresh for untrusted origins', async () => {
    setAccessToken('secret-grpc-token');
    const req = unaryRequest({
      url: 'https://evil.example/hotel.rooms.v1.RoomService/ListRooms',
      header: new Headers({
        authorization: 'Bearer stale-attacker',
        'x-desktop-client-token': 'desktop-secret',
      }),
    });
    const next = vi.fn().mockRejectedValue(new ConnectError('unauthenticated', Code.Unauthenticated));

    await expect(grpcInterceptor(next)(req)).rejects.toThrow(ConnectError);

    expect(req.header.get('authorization')).toBeNull();
    expect(req.header.get('x-desktop-client-token')).toBeNull();
    expect(refreshMock).not.toHaveBeenCalled();
    expect(next).toHaveBeenCalledOnce();
  });

  it('invalidates the rooms domain after a mutating RPC succeeds', async () => {
    const invalidate = vi.spyOn(queryClient, 'invalidateQueries');
    const next = vi.fn(async () => unaryResponse);
    const req = unaryRequest({ method: { name: 'UpdateRoom' } });

    await grpcInterceptor(next)(req);

    expect(invalidate).toHaveBeenCalled();
  });

  it('does not invalidate after read RPCs', async () => {
    const invalidate = vi.spyOn(queryClient, 'invalidateQueries');
    const next = vi.fn(async () => unaryResponse);

    await grpcInterceptor(next)(unaryRequest({ method: { name: 'ListRooms' } }));
    await grpcInterceptor(next)(
      unaryRequest({
        service: { typeName: 'hotel.ledgers.v1.LedgerService' },
        method: { name: 'GetLedgerPaymentsBatch' },
      }),
    );
    await grpcInterceptor(next)(
      unaryRequest({
        service: { typeName: 'hotel.payments.v1.PaymentService' },
        method: { name: 'GetPaymentCalculation' },
      }),
    );
    await grpcInterceptor(next)(
      unaryRequest({
        service: { typeName: 'hotel.bookings.v1.BookingService' },
        method: { name: 'GetBookingBoardSummary' },
      }),
    );

    expect(invalidate).not.toHaveBeenCalled();
  });

  it('invalidates ledgers and bookings domains on mutating RPCs', async () => {
    const invalidate = vi.spyOn(queryClient, 'invalidateQueries');
    const next = vi.fn(async () => unaryResponse);

    await grpcInterceptor(next)(
      unaryRequest({
        service: { typeName: 'hotel.ledgers.v1.LedgerService' },
        method: { name: 'CreateLedger' },
      }),
    );
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['ledgers'] });

    invalidate.mockClear();
    await grpcInterceptor(next)(
      unaryRequest({
        service: { typeName: 'hotel.payments.v1.PaymentService' },
        method: { name: 'ApprovePayment' },
      }),
    );
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['bookings'] });

    invalidate.mockClear();
    await grpcInterceptor(next)(
      unaryRequest({
        service: { typeName: 'hotel.bookings.v1.BookingService' },
        method: { name: 'CreateBooking' },
      }),
    );
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['bookings'] });
  });
});

describe('convert helpers', () => {
  it('extracts ids from resource names', () => {
    expect(nameId('rooms/42')).toBe(42);
    expect(nameId('housekeepingTasks/7')).toBe(7);
  });

  it('converts Money minor units to major-unit numbers', () => {
    expect(moneyToMajor({ $typeName: 'hotel.common.v1.Money', amountMinor: 15050n, currencyCode: 'MYR' })).toBe(150.5);
  });

  it('maps pb enums to REST strings and back', () => {
    expect(enumToRest(RoomStatus, RoomStatus.RESERVED_DIRTY)).toBe('reserved_dirty');
    expect(enumToRest(RoomStatus, RoomStatus.UNSPECIFIED)).toBeUndefined();
    expect(restToEnum(RoomStatus, 'out_of_order')).toBe(RoomStatus.OUT_OF_ORDER);
    expect(restToEnum(RoomStatus, undefined)).toBeUndefined();
    expect(restToEnum(RoomStatus, 'nonexistent')).toBeUndefined();
  });
});

describe('pb → REST converters', () => {
  it('maps a Room message to the REST Room shape', () => {
    const pb = create(RoomSchema, {
      name: 'rooms/12',
      roomNumber: '201',
      roomType: 'Deluxe',
      roomTypeCode: 'DLX',
      pricePerNight: { $typeName: 'hotel.common.v1.Money', amountMinor: 25000n, currencyCode: 'MYR' },
      available: true,
      status: RoomStatus.RESERVED_DIRTY,
      maxOccupancy: 3,
      isSmoking: true,
    });

    const room = roomFromPb(pb);

    expect(room.id).toBe('12');
    expect(room.room_number).toBe('201');
    expect(room.room_type).toBe('Deluxe');
    expect(room.room_type_code).toBe('DLX');
    expect(room.price_per_night).toBe(250);
    expect(room.status).toBe('reserved_dirty');
    expect(room.is_smoking).toBe(true);
  });

  it('keeps free-form items_used JSON identical across the wire', () => {
    const items = ['lightbulb', { sku: 'ABC', qty: 2 }];
    const pb = create(HousekeepingTaskSchema, {
      name: 'housekeepingTasks/5',
      room: 'rooms/9',
      priority: HousekeepingPriority.HIGH,
      itemsUsed: fromJson(ValueSchema, items),
    });

    const task = taskFromPb(pb);

    expect(task.id).toBe(5);
    expect(task.room_id).toBe(9);
    expect(task.priority).toBe('high');
    expect(task.items_used).toEqual(items);
  });

  it('maps a Guest message to the REST Guest shape', () => {
    const pb = create(GuestSchema, {
      name: 'guests/7',
      nickName: 'Riley Seven',
      firstName: 'Riley',
      lastName: 'Seven',
      email: 'riley@hotel.local',
      isActive: true,
      guestType: PbGuestType.MEMBER,
      tourismType: PbTourismType.FOREIGN,
      discountPercentage: 15,
      companyName: 'Acme',
      vipStatus: 'vip-gold',
      tags: ['repeat', 'corporate'],
      isBlacklisted: false,
      bookingsCount: 4n,
      hasOpenSupport: true,
      ekycSummary: {
        $typeName: 'hotel.guests.v1.GuestEkycStatusSummary',
        guest: 'guests/7',
        status: 'verified',
        selfCheckinEnabled: true,
        canAutoCheckin: true,
      },
    });

    const guest = guestFromPb(pb);

    expect(guest.id).toBe(7);
    expect(guest.nick_name).toBe('Riley Seven');
    expect(guest.first_name).toBe('Riley');
    expect(guest.guest_type).toBe('member');
    expect(guest.tourism_type).toBe('foreign');
    expect(guest.discount_percentage).toBe(15);
    expect(guest.company_name).toBe('Acme');
    expect(guest.vip_status).toBe('vip-gold');
    expect(guest.tags).toEqual(['repeat', 'corporate']);
    expect(guest.is_blacklisted).toBe(false);
    expect(guest.bookings_count).toBe(4);
    expect(guest.has_open_support).toBe(true);
    expect((guest as any).ekyc_summary.status).toBe('verified');
    expect((guest as any).ekyc_summary.guest_id).toBe(7);
  });

  it('omits absent optional fields exactly like REST skip_serializing_if', () => {
    const pb = create(GuestSchema, {
      name: 'guests/8',
      nickName: 'Slim Guest',
      isActive: true,
      guestType: PbGuestType.NON_MEMBER,
    });

    const guest = guestFromPb(pb) as unknown as Record<string, unknown>;

    expect(guest.vip_status).toBeUndefined();
    expect('vip_status' in guest).toBe(false);
    expect('tags' in guest).toBe(false);
    expect('is_blacklisted' in guest).toBe(false);
    expect('bookings_count' in guest).toBe(false);
    expect('ekyc_summary' in guest).toBe(false);
    expect(guest.first_name).toBeNull();
  });

  it('maps CustomerLedger and CustomerLedgerSummary to REST shapes', () => {
    const pbLedger = create(CustomerLedgerSchema, {
      name: 'ledgers/44',
      companyName: 'Acme Corp',
      description: 'Corporate stay',
      expenseType: 'corporate_billing',
      amount: { $typeName: 'hotel.common.v1.Money', amountMinor: 50000n, currencyCode: 'MYR' },
      paidAmount: { $typeName: 'hotel.common.v1.Money', amountMinor: 20000n, currencyCode: 'MYR' },
      balanceDue: { $typeName: 'hotel.common.v1.Money', amountMinor: 30000n, currencyCode: 'MYR' },
      status: PbLedgerStatus.PARTIAL,
      folioType: PbFolioType.CITY_LEDGER,
      transactionType: PbTransactionType.DEBIT,
      booking: 'bookings/101',
      guest: 'guests/7',
    });

    const ledger = ledgerFromPb(pbLedger);
    expect(ledger.id).toBe(44);
    expect(ledger.amount).toBe(500);
    expect(ledger.paid_amount).toBe(200);
    expect(ledger.balance_due).toBe(300);
    expect(ledger.status).toBe('partial');
    expect(ledger.folio_type).toBe('city_ledger');
    expect(ledger.transaction_type).toBe('debit');
    expect(ledger.booking_id).toBe(101);
    expect(ledger.guest_id).toBe(7);

    const pbSummary = create(CustomerLedgerSummarySchema, {
      totalEntries: 3n,
      totalAmount: { $typeName: 'hotel.common.v1.Money', amountMinor: 90000n, currencyCode: 'MYR' },
      totalPaid: { $typeName: 'hotel.common.v1.Money', amountMinor: 40000n, currencyCode: 'MYR' },
      totalOutstanding: { $typeName: 'hotel.common.v1.Money', amountMinor: 50000n, currencyCode: 'MYR' },
      pendingCount: 1n,
      partialCount: 1n,
      overdueCount: 0n,
    });
    const summary = ledgerSummaryFromPb(pbSummary);
    expect(summary.total_entries).toBe(3);
    expect(summary.total_amount).toBe(900);
    expect(summary.total_outstanding).toBe(500);
  });

  it('maps PaymentEntry, PaymentWorkflowSummary, and PendingPaymentEntry to REST shapes', () => {
    const pbEntry = create(PaymentEntrySchema, {
      name: 'payments/19',
      booking: 'bookings/101',
      totalAmount: { $typeName: 'hotel.common.v1.Money', amountMinor: 12550n, currencyCode: 'MYR' },
      paymentMethod: 'cash',
      paymentType: 'booking',
      paymentStatus: 'completed',
    });
    const entry = paymentEntryFromPb(pbEntry);
    expect(entry.id).toBe(19);
    expect(entry.booking_id).toBe(101);
    expect(entry.total_amount).toBe('125.50');

    const pbWorkflow = create(PaymentWorkflowSummarySchema, {
      booking: 'bookings/101',
      bookingStatus: 'confirmed',
      paymentStatus: 'partial',
      totalAmount: { $typeName: 'hotel.common.v1.Money', amountMinor: 30000n, currencyCode: 'MYR' },
      balanceDue: { $typeName: 'hotel.common.v1.Money', amountMinor: 17450n, currencyCode: 'MYR' },
      nextAction: 'collect_balance',
      warnings: ['Outstanding balance: 174.50'],
    });
    const wf = paymentWorkflowSummaryFromPb(pbWorkflow);
    expect(wf.booking_id).toBe(101);
    expect(wf.balance_due).toBe(174.5);
    expect(wf.warnings).toEqual(['Outstanding balance: 174.50']);

    const pbPending = create(PendingPaymentEntrySchema, {
      name: 'payments/88',
      booking: 'bookings/101',
      guest: 'guests/7',
      guestName: 'Riley',
      amount: { $typeName: 'hotel.common.v1.Money', amountMinor: 10000n, currencyCode: 'MYR' },
      paymentMethod: 'bank_transfer',
      status: 'pending',
      checkInDate: { $typeName: 'google.type.Date', year: 2026, month: 12, day: 10 },
      checkOutDate: { $typeName: 'google.type.Date', year: 2026, month: 12, day: 12 },
      bookingStatus: 'pending_confirmation',
    });
    const pending = pendingPaymentEntryFromPb(pbPending);
    expect(pending.id).toBe(88);
    expect(pending.amount).toBe('100.00');
    expect(pending.check_in_date).toBe('2026-12-10');
  });

  it('maps Booking, BookingWithDetails, BookingBoardSummary, and CheckInAdvisory to REST shapes', () => {
    const pbBooking = create(BookingSchema, {
      name: 'bookings/101',
      bookingNumber: 'BK-101',
      guest: 'guests/7',
      room: 'rooms/3',
      checkInDate: { $typeName: 'google.type.Date', year: 2026, month: 12, day: 10 },
      checkOutDate: { $typeName: 'google.type.Date', year: 2026, month: 12, day: 12 },
      roomRate: { $typeName: 'hotel.common.v1.Money', amountMinor: 15000n, currencyCode: 'MYR' },
      totalAmount: { $typeName: 'hotel.common.v1.Money', amountMinor: 30000n, currencyCode: 'MYR' },
      status: 'confirmed',
      dailyRates: fromJson(ValueSchema, { '2026-12-10': 150, '2026-12-11': 150 }),
    });
    const booking = bookingFromPb(pbBooking);
    expect(booking.id).toBe('101');
    expect(booking.guest_id).toBe('7');
    expect(booking.room_id).toBe('3');
    expect(booking.total_amount).toBe(300);
    expect(booking.daily_rates).toEqual({ '2026-12-10': 150, '2026-12-11': 150 });

    const pbDetails = create(BookingWithDetailsSchema, {
      name: 'bookings/101',
      bookingNumber: 'BK-101',
      guest: 'guests/7',
      guestName: 'Riley',
      room: 'rooms/3',
      roomNumber: '201',
      roomType: 'Deluxe',
      checkInDate: { $typeName: 'google.type.Date', year: 2026, month: 12, day: 10 },
      checkOutDate: { $typeName: 'google.type.Date', year: 2026, month: 12, day: 12 },
      pricePerNight: { $typeName: 'hotel.common.v1.Money', amountMinor: 15000n, currencyCode: 'MYR' },
      totalAmount: { $typeName: 'hotel.common.v1.Money', amountMinor: 30000n, currencyCode: 'MYR' },
      status: 'confirmed',
      hasBookingChannelSettlementMethods: true,
      bookingChannelSettlementMethods: ['ota_payout'],
    });
    const details = bookingWithDetailsFromPb(pbDetails);
    expect(details.booking_channel_settlement_methods).toEqual(['ota_payout']);

    const pbBoard = create(BookingBoardSummarySchema, {
      arriving: 4n,
      readyToCheckIn: 2n,
      inHouse: 10n,
      guestsInHouse: 18n,
      departing: 3n,
      upcoming: 12n,
      normalDue: 1n,
      normalDueAmount: { $typeName: 'hotel.common.v1.Money', amountMinor: 15000n, currencyCode: 'MYR' },
      companyDue: 2n,
      companyDueAmount: { $typeName: 'hotel.common.v1.Money', amountMinor: 80000n, currencyCode: 'MYR' },
      companyOutstandingMonths: 2,
    });
    const board = bookingBoardSummaryFromPb(pbBoard);
    expect(board.arriving).toBe(4);
    expect(board.company_due_amount).toBe(800);

    const pbAdv = create(CheckInAdvisorySchema, {
      needsAttention: true,
      reason: 'confirm_company_checkin',
      priorTotalBookings: 5n,
      priorCompanyBookings: 3n,
      suggestedCompany: 'companies/9',
      suggestedCompanyName: 'Acme Corp',
    });
    const adv = checkInAdvisoryFromPb(pbAdv);
    expect(adv.needs_attention).toBe(true);
    expect(adv.suggested_company_id).toBe(9);
  });

  it('maps ConnectError HTTP status, emits global notification once, and validates dates/timestamps', () => {
    const events: ApiNotificationDetail[] = [];
    const listener = (ev: Event) => {
      events.push((ev as CustomEvent<ApiNotificationDetail>).detail);
    };
    window.addEventListener(API_NOTIFICATION_EVENT, listener);
    try {
      const err = toGrpcError(new ConnectError('permission missing', Code.PermissionDenied));
      expect(err.statusCode).toBe(403);
      expect(err.message).toBe('permission missing');
      expect(events).toHaveLength(1);
      expect(events[0].statusCode).toBe(403);
      expect(events[0].severity).toBe('warning');

      // Re-wrapping APIError does not emit a duplicate toast.
      const passthrough = toGrpcError(err);
      expect(passthrough).toBe(err);
      expect(events).toHaveLength(1);
    } finally {
      window.removeEventListener(API_NOTIFICATION_EVENT, listener);
    }

    expect(stringToGdate('2026-02-28')).toEqual({
      $typeName: 'google.type.Date',
      year: 2026,
      month: 2,
      day: 28,
    });
    expect(stringToGdate('2026-02-30')).toBeUndefined();
    expect(stringToGdate('bad-date')).toBeUndefined();

    expect(isoOrYmdToTimestamp('2026-12-07')?.seconds).toBeGreaterThan(0n);
    expect(isoOrYmdToTimestamp('2026-12-07T08:30:00Z')?.seconds).toBeGreaterThan(0n);
    expect(isoOrYmdToTimestamp('not-a-timestamp')).toBeUndefined();
  });

  it('populates booking_remarks, tourism tax, and late checkout penalty in updateBooking', async () => {
    const pbBooking = create(BookingSchema, { name: 'bookings/101', status: 'confirmed' });
    const spy = vi
      .spyOn(bookingClient(), 'updateBooking')
      .mockResolvedValueOnce({ booking: pbBooking } as any);

    await updateBooking('101', {
      booking_remarks: 'VIP late arrival',
      is_tourist: true,
      tourism_tax_amount: 20,
      late_checkout_penalty: 50,
      adults: undefined,
    } as any);

    expect(spy).toHaveBeenCalledTimes(1);
    const callArg = spy.mock.calls[0][0] as any;
    expect(callArg.patch.remarks).toBe('VIP late arrival');
    expect(callArg.patch.isTourist).toBe(true);
    expect(callArg.patch.tourismTaxAmount.amountMinor).toBe(2000n);
    expect(callArg.patch.lateCheckoutPenalty.amountMinor).toBe(5000n);
    expect(callArg.updateMask.paths).toEqual(
      expect.arrayContaining([
        'remarks',
        'is_tourist',
        'tourism_tax_amount',
        'late_checkout_penalty',
      ]),
    );
    expect(callArg.updateMask.paths).not.toContain('adults');
  });

  it('filters undefined values from updateMask across room, guest, housekeeping, and maintenance updates', async () => {
    const roomSpy = vi
      .spyOn(roomClient(), 'updateRoom')
      .mockResolvedValueOnce({ room: create(RoomSchema, { name: 'rooms/5' }) } as any);
    await updateRoom(5, { notes: 'Updated', description: undefined });
    expect((roomSpy.mock.calls[0][0] as any).updateMask.paths).toEqual(['notes']);

    const rtSpy = vi
      .spyOn(roomTypeClient(), 'updateRoomType')
      .mockResolvedValueOnce({ roomType: { name: 'roomTypes/2', images: [] } } as any);
    await updateRoomType(2, { name: 'Suite', description: undefined } as any);
    expect((rtSpy.mock.calls[0][0] as any).updateMask.paths).toEqual(['display_name']);

    const guestSpy = vi
      .spyOn(guestClient(), 'updateGuest')
      .mockResolvedValueOnce({ guest: create(GuestSchema, { name: 'guests/7' }) } as any);
    await updateGuest(7, { phone: '+60123456789', email: undefined });
    expect((guestSpy.mock.calls[0][0] as any).updateMask.paths).toEqual(['phone']);

    const taskSpy = vi
      .spyOn(housekeepingClient(), 'updateHousekeepingTask')
      .mockResolvedValueOnce({ task: create(HousekeepingTaskSchema, { name: 'housekeepingTasks/9' }) } as any);
    await updateTask(9, { notes: 'Done', inspection_notes: undefined });
    expect((taskSpy.mock.calls[0][0] as any).updateMask.paths).toEqual(['notes']);

    const ticketSpy = vi
      .spyOn(maintenanceClient(), 'updateMaintenanceTicket')
      .mockResolvedValueOnce({ ticket: { name: 'maintenanceTickets/3' } } as any);
    await updateTicket(3, {
      title: 'Fix AC',
      scheduled_date: '2026-12-08T10:00:00Z',
      description: undefined,
    });
    const ticketArg = ticketSpy.mock.calls[0][0] as any;
    expect(ticketArg.updateMask.paths).toEqual(['title', 'scheduled_date']);
    expect(ticketArg.ticket.scheduledDate).toBeDefined();
  });

  it('defaults listTasks/listTickets page_size to 50 and stops pagination early on empty nextPageToken', async () => {
    const listTasksSpy = vi
      .spyOn(housekeepingClient(), 'listHousekeepingTasks')
      .mockResolvedValueOnce({
        tasks: [create(HousekeepingTaskSchema, { name: 'housekeepingTasks/1' })],
        totalSize: 1n,
        nextPageToken: '',
      } as any);
    const taskRes = await listTasks({ page: 3 });
    expect(listTasksSpy).toHaveBeenCalledTimes(1);
    expect((listTasksSpy.mock.calls[0][0] as any).pageSize).toBe(50);
    expect(taskRes.items).toEqual([]);
    expect(taskRes.page_size).toBe(50);

    const listTicketsSpy = vi
      .spyOn(maintenanceClient(), 'listMaintenanceTickets')
      .mockResolvedValueOnce({
        tickets: [],
        totalSize: 1n,
        nextPageToken: '',
      } as any);
    const ticketRes = await listTickets({ page: 2 });
    expect(listTicketsSpy).toHaveBeenCalledTimes(1);
    expect((listTicketsSpy.mock.calls[0][0] as any).pageSize).toBe(50);
    expect(ticketRes.items).toEqual([]);
    expect(ticketRes.page_size).toBe(50);
  });
});
