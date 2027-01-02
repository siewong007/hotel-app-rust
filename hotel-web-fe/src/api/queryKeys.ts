import type { AuditLogQuery } from '../types/audit.types';

type KeyParams = Record<string, unknown>;

const bookings = ['bookings'] as const;
const guests = ['guests'] as const;
const rooms = ['rooms'] as const;
const roomTypes = ['room-types'] as const;
const audit = ['audit'] as const;
const nightAudit = ['night-audit'] as const;
const dataTransfer = ['data-transfer'] as const;
const settings = ['settings'] as const;
const companies = ['companies'] as const;
const rates = ['rates'] as const;
const ekyc = ['ekyc'] as const;
const rbac = ['rbac'] as const;
const teams = ['teams'] as const;
const complimentary = ['complimentary'] as const;
const personalizedReports = ['personalized-reports'] as const;
const twoFactor = ['two-factor'] as const;
const profile = ['profile'] as const;
const loyalty = ['loyalty'] as const;
const analytics = ['analytics'] as const;
const reports = ['reports'] as const;
const dashboard = ['dashboard'] as const;
const ledgers = ['ledgers'] as const;
const invoices = ['invoices'] as const;
const housekeeping = ['housekeeping'] as const;
const maintenance = ['maintenance'] as const;
const promotions = ['promotions'] as const;
const adminPromotionLists = [...promotions, 'admin', 'list'] as const;
const paymentApprovals = ['payment-approvals'] as const;
const system = ['system'] as const;
const support = ['support'] as const;
const codes = ['codes'] as const;
const numberSequences = ['number-sequences'] as const;
const taxSchedules = ['tax-schedules'] as const;
const services = ['services'] as const;
const shifts = ['shifts'] as const;
const lostAndFound = ['lost-and-found'] as const;
const concierge = ['concierge'] as const;
const waitlist = ['waitlist'] as const;
const allotments = ['allotments'] as const;
const utilities = ['utilities'] as const;
const events = ['events'] as const;

const paramsOrEmpty = <T extends KeyParams | AuditLogQuery | undefined>(params: T) => params ?? {};

export const queryKeys = {
  bookings: {
    all: bookings,
    list: (params?: KeyParams) => [...bookings, 'list', paramsOrEmpty(params)] as const,
    active: () => [...bookings, 'active'] as const,
    page: (params?: KeyParams) => [...bookings, 'page', paramsOrEmpty(params)] as const,
    withDetails: (filters?: KeyParams) => [...bookings, 'with-details', paramsOrEmpty(filters)] as const,
    stats: () => [...bookings, 'stats'] as const,
    boardSummary: () => [...bookings, 'board-summary'] as const,
    detail: (id: string | number) => [...bookings, 'detail', String(id)] as const,
    timeline: (id: string | number) => [...bookings, 'timeline', String(id)] as const,
    paymentWorkflow: (id: string | number) => [...bookings, 'payment-workflow', String(id)] as const,
  },
  guests: {
    all: guests,
    list: (params?: KeyParams) => [...guests, 'list', paramsOrEmpty(params)] as const,
    page: (params?: KeyParams) => [...guests, 'page', paramsOrEmpty(params)] as const,
    detail: (id: string | number) => [...guests, 'detail', String(id)] as const,
    profile: (id: string | number) => [...guests, 'profile', String(id)] as const,
    bookings: (id: string | number) => [...guests, 'bookings', String(id)] as const,
    credits: (id: string | number) => [...guests, 'credits', String(id)] as const,
    mine: () => [...guests, 'mine'] as const,
    mineWithCredits: () => [...guests, 'mine-with-credits'] as const,
    // Guest relations workspace (per-guest sub-resources)
    interactions: (id: string | number, params?: KeyParams) =>
      [...guests, 'interactions', String(id), paramsOrEmpty(params)] as const,
    preferences: (id: string | number) => [...guests, 'preferences', String(id)] as const,
    reviews: (id: string | number) => [...guests, 'reviews', String(id)] as const,
    loyalty: (id: string | number) => [...guests, 'loyalty', String(id)] as const,
    vouchers: (id: string | number) => [...guests, 'vouchers', String(id)] as const,
    communications: (id: string | number) => [...guests, 'communications', String(id)] as const,
    support: (id: string | number) => [...guests, 'support', String(id)] as const,
    // Guest relations phase 2 — cross-guest operational layer. `followUps()`
    // with no args yields the `['guests','follow-ups']` prefix so a mutation
    // can invalidate every due/page variant at once.
    overview: [...guests, 'overview'] as const,
    followUps: (due?: string, page?: number) =>
      due === undefined
        ? ([...guests, 'follow-ups'] as const)
        : ([...guests, 'follow-ups', due, page ?? 1] as const),
  },
  rooms: {
    all: rooms,
    list: (params?: KeyParams) => [...rooms, 'list', paramsOrEmpty(params)] as const,
    available: (checkInDate: string, checkOutDate: string, excludeBookingId?: number) =>
      [...rooms, 'available', checkInDate, checkOutDate, excludeBookingId ?? null] as const,
    detail: (id: string | number) => [...rooms, 'detail', String(id)] as const,
    detailedStatus: (id: string | number) => [...rooms, 'detailed-status', String(id)] as const,
    history: (id: string | number) => [...rooms, 'history', String(id)] as const,
    occupancy: () => [...rooms, 'occupancy'] as const,
    occupancySummary: () => [...rooms, 'occupancy-summary'] as const,
    occupancyByType: () => [...rooms, 'occupancy-by-type'] as const,
    withOccupancy: () => [...rooms, 'with-occupancy'] as const,
  },
  housekeeping: {
    all: housekeeping,
    board: () => [...housekeeping, 'board'] as const,
    tasks: (params?: KeyParams) => [...housekeeping, 'tasks', paramsOrEmpty(params)] as const,
    assignableStaff: (scope: string) =>
      [...housekeeping, 'assignable-staff', scope] as const,
  },
  maintenance: {
    all: maintenance,
    list: (params?: KeyParams) => [...maintenance, 'list', paramsOrEmpty(params)] as const,
    detail: (id: string | number) => [...maintenance, 'detail', String(id)] as const,
  },
  promotions: {
    all: promotions,
    publicCatalog: (params?: unknown) => [...promotions, 'public', params ?? {}] as const,
    portal: (sessionScope: string) => [...promotions, 'portal', sessionScope] as const,
    portalCatalog: (sessionScope: string, params?: unknown) =>
      [...promotions, 'portal', sessionScope, 'catalog', params ?? {}] as const,
    portalVouchers: (sessionScope: string, params?: unknown) =>
      [...promotions, 'portal', sessionScope, 'vouchers', params ?? {}] as const,
    adminLists: () => adminPromotionLists,
    adminList: (params?: unknown) => [...adminPromotionLists, params ?? {}] as const,
    adminVouchers: (params?: unknown) =>
      [...promotions, 'admin', 'vouchers', params ?? {}] as const,
    adminVoucher: (voucherId: number) =>
      [...promotions, 'admin', 'voucher', voucherId] as const,
    voucherSummary: () => [...promotions, 'admin', 'voucherSummary'] as const,
    adminPromotionDetail: (promotionId: number) =>
      [...promotions, 'admin', 'promotion', promotionId] as const,
    targetingOptions: () => [...promotions, 'admin', 'targetingOptions'] as const,
    campaignPerformance: (promotionId: number) =>
      [...promotions, 'admin', 'performance', promotionId] as const,
  },
  roomTypes: {
    all: roomTypes,
    active: () => [...roomTypes, 'active'] as const,
    list: () => [...roomTypes, 'list'] as const,
    detail: (id: string | number) => [...roomTypes, 'detail', String(id)] as const,
  },
  audit: {
    all: audit,
    logs: (params?: AuditLogQuery) => [...audit, 'logs', paramsOrEmpty(params)] as const,
    counts: (params?: AuditLogQuery) => [...audit, 'counts', paramsOrEmpty(params)] as const,
    actions: () => [...audit, 'actions'] as const,
    resourceTypes: () => [...audit, 'resource-types'] as const,
    users: () => [...audit, 'users'] as const,
    dbStatements: (limit = 20) => [...audit, 'db-statements', limit] as const,
  },
  nightAudit: {
    all: nightAudit,
    preview: (date: string) => [...nightAudit, 'preview', date] as const,
    runs: (page: number, pageSize: number, year?: number, month?: number) =>
      [...nightAudit, 'runs', page, pageSize, year ?? null, month ?? null] as const,
    detail: (id: string | number) => [...nightAudit, 'detail', String(id)] as const,
    details: (id: string | number) => [...nightAudit, 'details', String(id)] as const,
    bookingPosted: (bookingId: string | number) => [...nightAudit, 'booking-posted', String(bookingId)] as const,
  },
  dataTransfer: {
    all: dataTransfer,
    export: () => [...dataTransfer, 'export'] as const,
    exportPreview: () => [...dataTransfer, 'export-preview'] as const,
    importJob: (jobId: string) => [...dataTransfer, 'import-job', jobId] as const,
    history: () => [...dataTransfer, 'history'] as const,
  },
  settings: {
    all: settings,
    hotel: () => [...settings, 'hotel'] as const,
  },
  companies: {
    all: companies,
    list: (params?: KeyParams) => [...companies, 'list', paramsOrEmpty(params)] as const,
  },
  rates: {
    all: rates,
    rateCodes: () => [...rates, 'rate-codes'] as const,
    marketCodes: () => [...rates, 'market-codes'] as const,
  },
  ekyc: {
    all: ekyc,
    myStatus: () => [...ekyc, 'my-status'] as const,
    dashboard: () => [...ekyc, 'dashboard'] as const,
    allVerifications: (params?: KeyParams) => [...ekyc, 'all-verifications', paramsOrEmpty(params)] as const,
    application: (id: string | number) => [...ekyc, 'application', String(id)] as const,
    reasonCodes: () => [...ekyc, 'reason-codes'] as const,
  },
  rbac: {
    all: rbac,
    snapshot: () => [...rbac, 'snapshot'] as const,
    routePolicies: () => [...rbac, 'route-policies'] as const,
    roles: () => [...rbac, 'roles'] as const,
    permissions: () => [...rbac, 'permissions'] as const,
    users: () => [...rbac, 'users'] as const,
    user: (userId: string | number) => [...rbac, 'users', String(userId)] as const,
    userSessions: (userId: string | number) => [...rbac, 'users', String(userId), 'sessions'] as const,
    rolePermissions: (roleId: string | number) => [...rbac, 'role-permissions', String(roleId)] as const,
  },
  teams: {
    all: teams,
    list: (includeInactive = false) => [...teams, 'list', includeInactive] as const,
    detail: (teamId: number) => [...teams, 'detail', teamId] as const,
  },
  complimentary: {
    all: complimentary,
    list: (params?: KeyParams) => [...complimentary, 'list', paramsOrEmpty(params)] as const,
  },
  personalizedReports: {
    all: personalizedReports,
    summary: () => [...personalizedReports, 'summary'] as const,
  },
  twoFactor: {
    all: twoFactor,
    status: () => [...twoFactor, 'status'] as const,
  },
  profile: {
    all: profile,
    me: () => [...profile, 'me'] as const,
    passkeys: () => [...profile, 'passkeys'] as const,
    sessions: () => [...profile, 'sessions'] as const,
  },
  loyalty: {
    all: loyalty,
    statistics: () => [...loyalty, 'statistics'] as const,
    rewards: () => [...loyalty, 'rewards'] as const,
    myRewards: () => [...loyalty, 'my-rewards'] as const,
    myMembership: () => [...loyalty, 'my-membership'] as const,
    // Admin portal (live modules::loyalty API)
    adminMembers: (params?: unknown) => [...loyalty, 'admin', 'members', params ?? {}] as const,
    adminMemberDetail: (id: number) => [...loyalty, 'admin', 'members', id] as const,
    adminRewards: (params?: unknown) => [...loyalty, 'admin', 'rewards', params ?? {}] as const,
    adminRedemptions: (params?: unknown) =>
      [...loyalty, 'admin', 'redemptions', params ?? {}] as const,
    adminRules: () => [...loyalty, 'admin', 'rules'] as const,
  },
  analytics: {
    all: analytics,
    occupancy: () => [...analytics, 'occupancy'] as const,
    bookings: () => [...analytics, 'bookings'] as const,
    benchmark: () => [...analytics, 'benchmark'] as const,
    personalized: (period?: string) => [...analytics, 'personalized', period ?? 'default'] as const,
  },
  reports: {
    all: reports,
    generated: (params?: KeyParams) => [...reports, 'generated', paramsOrEmpty(params)] as const,
    companyList: (startDate: string, endDate: string) => [...reports, 'company-list', startDate, endDate] as const,
  },
  dashboard: {
    all: dashboard,
    analytics: () => [...dashboard, 'analytics'] as const,
  },
  ledgers: {
    all: ledgers,
    list: (params?: KeyParams) => [...ledgers, 'list', paramsOrEmpty(params)] as const,
    detail: (id: string | number) => [...ledgers, 'detail', String(id)] as const,
    payments: (id: string | number) => [...ledgers, 'payments', String(id)] as const,
  },
  invoices: {
    all: invoices,
    preview: (bookingId: string | number) => [...invoices, 'preview', String(bookingId)] as const,
    payments: (bookingId: string | number) => [...invoices, 'payments', String(bookingId)] as const,
  },
  paymentApprovals: {
    all: paymentApprovals,
    pending: (page: number, perPage: number) =>
      [...paymentApprovals, 'pending', page, perPage] as const,
    paypalConflicts: [...paymentApprovals, 'paypal-conflicts'] as const,
  },
  system: {
    all: system,
    health: () => [...system, 'health'] as const,
    jobFailures: () => [...system, 'job-failures'] as const,
    staffNotifications: () => [...system, 'staff-notifications'] as const,
  },
  support: {
    all: support,
  },
  codes: {
    all: codes,
    public: (locale?: string) => [...codes, 'public', locale ?? 'default'] as const,
    groups: () => [...codes, 'groups'] as const,
    items: (groupCode: string, includeInactive = false, asOf?: string) =>
      [...codes, 'items', groupCode, includeInactive, asOf ?? null] as const,
  },
  numberSequences: {
    all: numberSequences,
    list: () => [...numberSequences, 'list'] as const,
  },
  taxSchedules: {
    all: taxSchedules,
    list: (taxCode?: string, activeOnly = false) =>
      [...taxSchedules, 'list', taxCode ?? 'all', activeOnly] as const,
    preview: (checkIn: string, checkOut: string) =>
      [...taxSchedules, 'preview', checkIn, checkOut] as const,
  },
  services: {
    all: services,
    list: (params?: KeyParams) => [...services, 'list', paramsOrEmpty(params)] as const,
    detail: (id: string | number) => [...services, 'detail', String(id)] as const,
    booking: (bookingId: string | number) => [...services, 'booking', String(bookingId)] as const,
  },
  shifts: {
    all: shifts,
    handovers: (params?: KeyParams) => [...shifts, 'handovers', paramsOrEmpty(params)] as const,
    pinnedHandovers: () => [...shifts, 'handovers', 'pinned'] as const,
    cashierList: (params?: KeyParams) => [...shifts, 'cashier', paramsOrEmpty(params)] as const,
    cashierCurrent: (drawerCode?: string) => [...shifts, 'cashier', 'current', drawerCode ?? 'default'] as const,
  },
  lostAndFound: {
    all: lostAndFound,
    list: (params?: KeyParams) => [...lostAndFound, 'list', paramsOrEmpty(params)] as const,
    summary: () => [...lostAndFound, 'summary'] as const,
    detail: (id: string | number) => [...lostAndFound, 'detail', String(id)] as const,
  },
  concierge: {
    all: concierge,
    summary: () => [...concierge, 'summary'] as const,
    requests: (params?: KeyParams) => [...concierge, 'requests', paramsOrEmpty(params)] as const,
    wakeupCalls: (params?: KeyParams) => [...concierge, 'wakeup-calls', paramsOrEmpty(params)] as const,
  },
  waitlist: {
    all: waitlist,
    list: (params?: KeyParams) => [...waitlist, 'list', paramsOrEmpty(params)] as const,
    matches: () => [...waitlist, 'matches'] as const,
    detail: (id: string | number) => [...waitlist, 'detail', String(id)] as const,
  },
  allotments: {
    all: allotments,
    list: (params?: KeyParams) => [...allotments, 'list', paramsOrEmpty(params)] as const,
    summary: () => [...allotments, 'summary'] as const,
    detail: (id: string | number) => [...allotments, 'detail', String(id)] as const,
  },
  utilities: {
    all: utilities,
    analytics: (months = 6) => [...utilities, 'analytics', months] as const,
    tariffs: (params?: KeyParams) => [...utilities, 'tariffs', paramsOrEmpty(params)] as const,
    meters: (params?: KeyParams) => [...utilities, 'meters', paramsOrEmpty(params)] as const,
    meterDetail: (id: string | number) => [...utilities, 'meters', 'detail', String(id)] as const,
    readings: (params?: KeyParams) => [...utilities, 'readings', paramsOrEmpty(params)] as const,
    meterReadings: (meterId: string | number, params?: KeyParams) =>
      [...utilities, 'meters', String(meterId), 'readings', paramsOrEmpty(params)] as const,
    bills: (params?: KeyParams) => [...utilities, 'bills', paramsOrEmpty(params)] as const,
    billDetail: (id: string | number) => [...utilities, 'bills', 'detail', String(id)] as const,
  },
  events: {
    all: events,
    summary: () => [...events, 'summary'] as const,
    list: (params?: KeyParams) => [...events, 'list', paramsOrEmpty(params)] as const,
    detail: (id: string | number) => [...events, 'detail', String(id)] as const,
    lineItems: (id: string | number) => [...events, 'line-items', String(id)] as const,
    tasks: (id: string | number) => [...events, 'tasks', String(id)] as const,
    beo: (id: string | number) => [...events, 'beo', String(id)] as const,
    venues: (params?: KeyParams) => [...events, 'venues', paramsOrEmpty(params)] as const,
  },
} as const;
