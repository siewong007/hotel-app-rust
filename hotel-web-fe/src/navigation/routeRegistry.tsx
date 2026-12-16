import React from 'react';
import AccountBalanceIcon from '@mui/icons-material/AccountBalance';
import AssessmentIcon from '@mui/icons-material/Assessment';
import CalendarMonthIcon from '@mui/icons-material/CalendarMonth';
import CampaignIcon from '@mui/icons-material/Campaign';
import CardGiftcardIcon from '@mui/icons-material/CardGiftcard';
import CelebrationIcon from '@mui/icons-material/Celebration';
import CableIcon from '@mui/icons-material/Cable';
import CleaningServicesIcon from '@mui/icons-material/CleaningServices';
import DashboardIcon from '@mui/icons-material/Dashboard';
import DomainOutlinedIcon from '@mui/icons-material/DomainOutlined';
import ElectricBoltIcon from '@mui/icons-material/ElectricBolt';
import EventNoteIcon from '@mui/icons-material/EventNote';
import GroupsIcon from '@mui/icons-material/Groups';
import HelpOutlineIcon from '@mui/icons-material/HelpOutlined';
import HistoryIcon from '@mui/icons-material/History';
import HomeWorkIcon from '@mui/icons-material/HomeWork';
import HourglassEmptyIcon from '@mui/icons-material/HourglassEmpty';
import Inventory2Icon from '@mui/icons-material/Inventory2';
import KingBedIcon from '@mui/icons-material/KingBed';
import LocalOfferIcon from '@mui/icons-material/LocalOffer';
import LoyaltyIcon from '@mui/icons-material/Loyalty';
import LuggageOutlinedIcon from '@mui/icons-material/LuggageOutlined';
import MonitorHeartIcon from '@mui/icons-material/MonitorHeart';
import NightsStayIcon from '@mui/icons-material/NightsStay';
import NotificationsIcon from '@mui/icons-material/Notifications';
import PaymentsIcon from '@mui/icons-material/Payments';
import PeopleIcon from '@mui/icons-material/People';
import PointOfSaleIcon from '@mui/icons-material/PointOfSale';
import PriceChangeIcon from '@mui/icons-material/PriceChange';
import PersonIcon from '@mui/icons-material/Person';
import GroupWorkIcon from '@mui/icons-material/GroupWork';
import RoomServiceOutlinedIcon from '@mui/icons-material/RoomServiceOutlined';
import SecurityIcon from '@mui/icons-material/Security';
import SettingsIcon from '@mui/icons-material/Settings';
import SupportAgentIcon from '@mui/icons-material/SupportAgent';
import SyncAltIcon from '@mui/icons-material/SyncAlt';
import TrendingUpIcon from '@mui/icons-material/TrendingUp';
import VerifiedUserIcon from '@mui/icons-material/VerifiedUser';
import WorkHistoryIcon from '@mui/icons-material/WorkHistory';
import { lazyRoute, type PreloadableRouteComponent } from './lazyRoute';
import { policyAdmits, type PageRule } from './routeAccess';
import type { RouteAccessPolicy } from '../types';

export type RouteAnimation = 'fade' | 'slide' | 'grow';
export type NavGroup =
  | 'overview' | 'front_office' | 'guests' | 'revenue' | 'finance'
  | 'insights' | 'administration' | 'utility';

interface AccessChecker {
  hasPermission: (permission: string) => boolean;
  hasRole: (role: string) => boolean;
  getRoutePolicy: (routeId: string) => RouteAccessPolicy | undefined;
}

export interface AppRouteDefinition {
  id: string;
  path: string;
  component: PreloadableRouteComponent;
  animationType: RouteAnimation;
  /**
   * `public` routes do not participate in the staff authentication flow.
   * The guest portal owns a separate short-lived guest session, so it must
   * remain reachable even when a staff session is active in the same browser.
   */
  visibility: 'auth' | 'unauth' | 'public';
  icon?: React.ElementType;
  breadcrumbLabel?: string;
  navLabel?: string;
  navGroup?: NavGroup;
  accessControlled?: boolean;
  /**
   * Route-access policy id when it differs from `id` — for nav entries that
   * share a parent's seeded policy (e.g. the guest directory lives under the
   * `guest-relations` policy, like its file route's ProtectedRoute does).
   */
  policyId?: string;
  /**
   * Canonical permission rule from `seed.sql` matching backend routes.
   * Used when `route_access_policies` has no seeded row yet for this route.
   */
  fallbackRule?: PageRule;
}

const LandingPage = lazyRoute(() => import('../components/layout/LandingPage'));
const DashboardRouter = lazyRoute(() => import('../features/dashboard/components/DashboardRouter'));
const BookingsPage = lazyRoute(() => import('../features/bookings/components/Bookings'));
const ReportLibraryPage = lazyRoute(() => import('../features/insights/pages/ReportLibraryPage'));
const LoyaltyPortal = lazyRoute(() => import('../features/loyalty/components/LoyaltyPortal'));
const UserProfilePage = lazyRoute(() => import('../features/user/components/UserProfilePage'));
const SettingsPage = lazyRoute(() => import('../features/user/components/SettingsPage'));
const HelpCenterPage = lazyRoute(() => import('../features/help/pages/HelpCenterPage'));
const RBACManagementPage = lazyRoute(() => import('../features/admin/components/rbac/RBACManagementPage'));
const EkycRegistrationPage = lazyRoute(() => import('../features/ekyc/components/EkycRegistrationPage'));
const EkycManagementPage = lazyRoute(() => import('../features/ekyc/components/EkycManagementPage'));
const LoginPage = lazyRoute(() => import('../features/auth/components/LoginPage'));
const RegisterPage = lazyRoute(() => import('../features/auth/components/RegisterPage'));
const EmailVerificationPage = lazyRoute(() => import('../features/auth/components/EmailVerificationPage'));
const AcceptInvitePage = lazyRoute(() => import('../features/auth/components/AcceptInvitePage'));
const CompleteProfilePage = lazyRoute(() => import('../features/auth/components/CompleteProfilePage'));
const EnrollTwoFactorPage = lazyRoute(() => import('../features/auth/components/EnrollTwoFactorPage'));
const FirstLoginPasskeyPrompt = lazyRoute(() => import('../features/auth/components/FirstLoginPasskeyPrompt'));
const RoomReservationTimeline = lazyRoute(() => import('../features/rooms/components/RoomReservationTimeline'));
const RoomConfigurationPage = lazyRoute(() => import('../features/rooms/components/RoomConfigurationPage'));
const RoomManagementPage = lazyRoute(() => import('../features/rooms/components/RoomManagement'));
const GuestRelationsOverviewPage = lazyRoute(() => import('../features/guest-relations/pages/GuestRelationsOverviewPage'));
const GuestRelationsPage = lazyRoute(() => import('../features/guest-relations/pages/GuestRelationsPage'));
const GuestCheckInLanding = lazyRoute(() => import('../features/bookings/components/GuestCheckInLanding'));
const GuestCheckInVerify = lazyRoute(() => import('../features/bookings/components/GuestCheckInVerify'));
const GuestCheckInForm = lazyRoute(() => import('../features/bookings/components/GuestCheckInForm'));
const GuestCheckInConfirmation = lazyRoute(() => import('../features/bookings/components/GuestCheckInConfirmation'));
const PortalDashboardPage = lazyRoute(() => import('../features/guest-portal/components/PortalDashboardPage'));
const PortalBookingPage = lazyRoute(() => import('../features/guest-portal/booking/PortalBookingPage'));
const CustomerLedgerPage = lazyRoute(() => import('../features/admin/components/CustomerLedger'));
const ComplimentaryManagementPage = lazyRoute(() => import('../features/admin/components/ComplimentaryManagementPage'));
const AuditLogPage = lazyRoute(() => import('../features/admin/components/AuditLogPage'));
const NightAuditPage = lazyRoute(() => import('../features/admin/components/NightAuditPage'));
const PaymentApprovalsPage = lazyRoute(() => import('../features/admin/components/PaymentApprovalsPage'));
const DataTransferPage = lazyRoute(() => import('../features/admin/components/DataTransferPage'));
const HousekeepingPage = lazyRoute(() => import('../features/housekeeping'));
const SupportManagementPage = lazyRoute(() => import('../features/support'));
const OffersPage = lazyRoute(() => import('../features/promotions/pages/OffersPage'));
const PromotionManagementPage = lazyRoute(() => import('../features/promotions/pages/PromotionManagementPage'));
const CommunicationsPage = lazyRoute(() => import('../features/communications/pages/CommunicationsPage'));
const NotificationsPage = lazyRoute(() => import('../features/notifications/pages/NotificationsPage'));
const SystemHealthPage = lazyRoute(() => import('../features/admin/system/SystemHealthPage'));
const JobsPage = lazyRoute(() => import('../features/admin/system/JobsPage'));
const OnlineInventoryPage = lazyRoute(() => import('../features/online-inventory/pages/OnlineInventoryPage'));
const RevenueOverviewPage = lazyRoute(() => import('../features/revenue/pages/RevenueOverviewPage'));
const RatesPage = lazyRoute(() => import('../features/rates/pages/RatesPage'));
const SegmentsPage = lazyRoute(() => import('../features/segments/pages/SegmentsPage'));
const ChannelsPage = lazyRoute(() => import('../features/channels/pages/ChannelsPage'));
const ServicesPage = lazyRoute(() => import('../features/services/pages/ServicesPage'));
const ShiftsPage = lazyRoute(() => import('../features/shifts/pages/ShiftsPage'));
const LostAndFoundPage = lazyRoute(() => import('../features/lost-and-found/pages/LostAndFoundPage'));
const ConciergePage = lazyRoute(() => import('../features/concierge/pages/ConciergePage'));
const WaitlistPage = lazyRoute(() => import('../features/waitlist/pages/WaitlistPage'));
const AllotmentsPage = lazyRoute(() => import('../features/allotments/pages/AllotmentsPage'));
const UtilitiesPage = lazyRoute(() => import('../features/utilities/pages/UtilitiesPage'));
const EventsPage = lazyRoute(() => import('../features/events/pages/EventsPage'));
const LegalTermsPage = lazyRoute(() => import('../features/legal/pages/TermsPage'));
const LegalPrivacyPage = lazyRoute(() => import('../features/legal/pages/PrivacyPage'));
const LegalCookieUsagePage = lazyRoute(() => import('../features/legal/pages/CookieUsagePage'));
const LegalPaymentTermsPage = lazyRoute(() => import('../features/legal/pages/PaymentTermsPage'));
const LegalIdentityVerificationPage = lazyRoute(() => import('../features/legal/pages/IdentityVerificationPage'));

const routeDefinitions: AppRouteDefinition[] = [
  { id: 'landing', path: '/', component: LandingPage, animationType: 'fade', visibility: 'public' },
  { id: 'login', path: '/login', component: LoginPage, animationType: 'fade', visibility: 'unauth' },
  { id: 'register', path: '/register', component: RegisterPage, animationType: 'fade', visibility: 'unauth' },
  { id: 'verify-email', path: '/verify-email', component: EmailVerificationPage, animationType: 'fade', visibility: 'unauth' },
  { id: 'accept-invite', path: '/accept-invite', component: AcceptInvitePage, animationType: 'fade', visibility: 'unauth' },
  { id: 'complete-profile', path: '/complete-profile', component: CompleteProfilePage, animationType: 'fade', visibility: 'public' },
  { id: 'enroll-two-factor', path: '/enroll-two-factor', component: EnrollTwoFactorPage, animationType: 'fade', visibility: 'auth' },
  { id: 'guest-checkin', path: '/guest-checkin', component: GuestCheckInLanding, animationType: 'fade', visibility: 'public' },
  { id: 'guest-checkin-verify', path: '/guest-checkin/verify', component: GuestCheckInVerify, animationType: 'fade', visibility: 'public' },
  { id: 'guest-checkin-form', path: '/guest-checkin/form', component: GuestCheckInForm, animationType: 'fade', visibility: 'public' },
  { id: 'guest-checkin-confirm', path: '/guest-checkin/confirm', component: GuestCheckInConfirmation, animationType: 'fade', visibility: 'public' },
  { id: 'portal-dashboard', path: '/portal', component: PortalDashboardPage, animationType: 'fade', visibility: 'public' },
  { id: 'portal-book', path: '/portal/book', component: PortalBookingPage, animationType: 'fade', visibility: 'public' },
  { id: 'offers', path: '/offers', component: OffersPage, animationType: 'fade', visibility: 'public' },
  { id: 'legal-terms', path: '/legal/terms', component: LegalTermsPage, animationType: 'fade', visibility: 'public' },
  { id: 'legal-privacy', path: '/legal/privacy', component: LegalPrivacyPage, animationType: 'fade', visibility: 'public' },
  { id: 'legal-cookies', path: '/legal/cookies', component: LegalCookieUsagePage, animationType: 'fade', visibility: 'public' },
  { id: 'legal-payment-terms', path: '/legal/payment-terms', component: LegalPaymentTermsPage, animationType: 'fade', visibility: 'public' },
  { id: 'legal-identity-verification', path: '/legal/identity-verification', component: LegalIdentityVerificationPage, animationType: 'fade', visibility: 'public' },
  // ── overview ────────────────────────────────────────────────────────────
  {
    id: 'dashboard',
    path: '/',
    component: DashboardRouter,
    animationType: 'fade',
    visibility: 'auth',
    icon: DashboardIcon,
    navLabel: 'Overview',
    breadcrumbLabel: 'Overview',
    navGroup: 'overview',
    accessControlled: false,
  },
  // ── front office ────────────────────────────────────────────────────────
  {
    id: 'bookings',
    path: '/bookings',
    component: BookingsPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: EventNoteIcon,
    breadcrumbLabel: 'Bookings',
    navLabel: 'Bookings',
    navGroup: 'front_office',
    accessControlled: true,
  },
  {
    id: 'timeline',
    path: '/timeline',
    component: RoomReservationTimeline,
    animationType: 'slide',
    visibility: 'auth',
    icon: CalendarMonthIcon,
    breadcrumbLabel: 'Reservation Timeline',
    navLabel: 'Timeline',
    navGroup: 'front_office',
    accessControlled: true,
  },
  {
    id: 'room-management',
    path: '/room-management',
    component: RoomManagementPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: HomeWorkIcon,
    breadcrumbLabel: 'Room Management',
    navLabel: 'Rooms',
    navGroup: 'front_office',
    accessControlled: true,
  },
  {
    id: 'housekeeping',
    path: '/housekeeping',
    component: HousekeepingPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: CleaningServicesIcon,
    breadcrumbLabel: 'Housekeeping',
    navLabel: 'Housekeeping',
    navGroup: 'front_office',
    accessControlled: true,
  },
  {
    id: 'shifts',
    path: '/shifts',
    component: ShiftsPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: PointOfSaleIcon,
    breadcrumbLabel: 'Shifts & Cashier',
    navLabel: 'Shifts',
    navGroup: 'front_office',
    accessControlled: true,
    fallbackRule: {
      required_permissions: ['bookings:read', 'payments:read'],
      required_roles: [],
      excluded_roles: ['guest'],
    },
  },
  {
    id: 'concierge',
    path: '/concierge',
    component: ConciergePage,
    animationType: 'slide',
    visibility: 'auth',
    icon: RoomServiceOutlinedIcon,
    breadcrumbLabel: 'Concierge & Wake-Up',
    navLabel: 'Concierge',
    navGroup: 'front_office',
    accessControlled: true,
    fallbackRule: {
      required_permissions: ['bookings:read', 'housekeeping:read'],
      required_roles: [],
      excluded_roles: ['guest'],
    },
  },
  {
    id: 'lost-and-found',
    path: '/lost-and-found',
    component: LostAndFoundPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: LuggageOutlinedIcon,
    breadcrumbLabel: 'Lost & Found',
    navLabel: 'Lost & Found',
    navGroup: 'front_office',
    accessControlled: true,
    fallbackRule: {
      required_permissions: ['bookings:read', 'housekeeping:read'],
      required_roles: [],
      excluded_roles: ['guest'],
    },
  },
  {
    id: 'waitlist',
    path: '/waitlist',
    component: WaitlistPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: HourglassEmptyIcon,
    breadcrumbLabel: 'Booking Waitlist',
    navLabel: 'Waitlist',
    navGroup: 'front_office',
    accessControlled: true,
    fallbackRule: {
      required_permissions: ['bookings:read', 'bookings:create', 'bookings:update'],
      required_roles: [],
      excluded_roles: ['guest'],
    },
  },
  {
    id: 'events',
    path: '/events',
    component: EventsPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: CelebrationIcon,
    breadcrumbLabel: 'Events & Banquets',
    navLabel: 'Events',
    navGroup: 'front_office',
    accessControlled: true,
    fallbackRule: {
      required_permissions: ['bookings:read'],
      required_roles: [],
      excluded_roles: ['guest'],
    },
  },
  // ── guests ──────────────────────────────────────────────────────────────
  {
    id: 'guest-relations',
    path: '/guest-relations',
    component: GuestRelationsOverviewPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: PeopleIcon,
    breadcrumbLabel: 'Guest Relations',
    navLabel: 'Guest Relations',
    navGroup: 'guests',
    accessControlled: true,
  },
  {
    id: 'guest-directory',
    path: '/guest-relations/guests',
    component: GuestRelationsPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: GroupsIcon,
    breadcrumbLabel: 'Guest Directory',
    navLabel: 'Guests',
    navGroup: 'guests',
    accessControlled: true,
    // No `guest-directory` row exists in route_access_policies — the list page
    // is gated by the parent's `guest-relations` policy (guests:read/manage),
    // matching the ProtectedRoute its file route mounts with.
    policyId: 'guest-relations',
  },
  {
    id: 'support',
    path: '/support',
    component: SupportManagementPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: SupportAgentIcon,
    breadcrumbLabel: 'Guest Support',
    navLabel: 'Support',
    navGroup: 'guests',
    accessControlled: true,
  },
  {
    id: 'loyalty',
    path: '/loyalty',
    component: LoyaltyPortal,
    animationType: 'grow',
    visibility: 'auth',
    icon: LoyaltyIcon,
    breadcrumbLabel: 'Loyalty',
    navLabel: 'Loyalty',
    navGroup: 'guests',
    accessControlled: true,
  },
  // ── revenue & marketing ─────────────────────────────────────────────────
  {
    id: 'revenue',
    path: '/revenue',
    component: RevenueOverviewPage,
    animationType: 'grow',
    visibility: 'auth',
    icon: TrendingUpIcon,
    breadcrumbLabel: 'Revenue',
    navLabel: 'Revenue',
    navGroup: 'revenue',
    accessControlled: true,
  },
  {
    id: 'rates',
    path: '/rates',
    component: RatesPage,
    animationType: 'grow',
    visibility: 'auth',
    icon: PriceChangeIcon,
    breadcrumbLabel: 'Rates',
    navLabel: 'Rates',
    navGroup: 'revenue',
    accessControlled: true,
  },
  {
    id: 'campaigns',
    path: '/campaigns',
    component: PromotionManagementPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: LocalOfferIcon,
    breadcrumbLabel: 'Campaigns',
    navLabel: 'Campaigns',
    navGroup: 'revenue',
    accessControlled: true,
  },
  {
    id: 'segments',
    path: '/segments',
    component: SegmentsPage,
    animationType: 'grow',
    visibility: 'auth',
    icon: GroupWorkIcon,
    breadcrumbLabel: 'Segments',
    navLabel: 'Segments',
    navGroup: 'revenue',
    accessControlled: true,
  },
  {
    id: 'channels',
    path: '/channels',
    component: ChannelsPage,
    animationType: 'grow',
    visibility: 'auth',
    icon: CableIcon,
    breadcrumbLabel: 'Channels',
    navLabel: 'Channels',
    navGroup: 'revenue',
    accessControlled: true,
  },
  {
    id: 'communications',
    path: '/communications',
    component: CommunicationsPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: CampaignIcon,
    breadcrumbLabel: 'Communications',
    navLabel: 'Communications',
    navGroup: 'revenue',
    accessControlled: true,
  },
  {
    id: 'online-inventory',
    path: '/online-inventory',
    component: OnlineInventoryPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: Inventory2Icon,
    breadcrumbLabel: 'Online Inventory Control',
    navLabel: 'Online Inventory',
    navGroup: 'revenue',
    accessControlled: true,
  },
  {
    id: 'services',
    path: '/services',
    component: ServicesPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: RoomServiceOutlinedIcon,
    breadcrumbLabel: 'Services & Add-Ons',
    navLabel: 'Services',
    navGroup: 'revenue',
    accessControlled: true,
    fallbackRule: {
      required_permissions: ['bookings:read', 'bookings:manage'],
      required_roles: [],
      excluded_roles: ['guest'],
    },
  },
  {
    id: 'allotments',
    path: '/allotments',
    component: AllotmentsPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: DomainOutlinedIcon,
    breadcrumbLabel: 'Room Allotments',
    navLabel: 'Allotments',
    navGroup: 'revenue',
    accessControlled: true,
    fallbackRule: {
      required_permissions: ['bookings:read', 'bookings:manage'],
      required_roles: [],
      excluded_roles: ['guest'],
    },
  },
  // ── finance ─────────────────────────────────────────────────────────────
  {
    id: 'company-ledger',
    path: '/company-ledger',
    component: CustomerLedgerPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: AccountBalanceIcon,
    breadcrumbLabel: 'Company Ledger',
    navLabel: 'Company Ledger',
    navGroup: 'finance',
    accessControlled: true,
  },
  {
    id: 'payment-approvals',
    path: '/payment-approvals',
    component: PaymentApprovalsPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: PaymentsIcon,
    breadcrumbLabel: 'Payment Approvals',
    navLabel: 'Payment Approvals',
    navGroup: 'finance',
    accessControlled: true,
  },
  {
    id: 'night-audit',
    path: '/night-audit',
    component: NightAuditPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: NightsStayIcon,
    breadcrumbLabel: 'Night Audit',
    navLabel: 'Night Audit',
    navGroup: 'finance',
    accessControlled: true,
  },
  {
    id: 'complimentary',
    path: '/complimentary',
    component: ComplimentaryManagementPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: CardGiftcardIcon,
    breadcrumbLabel: 'Complimentary Nights',
    navLabel: 'Complimentary Nights',
    navGroup: 'finance',
    accessControlled: true,
  },
  // ── insights ────────────────────────────────────────────────────────────
  {
    id: 'insights',
    path: '/insights',
    component: ReportLibraryPage,
    animationType: 'grow',
    visibility: 'auth',
    icon: AssessmentIcon,
    breadcrumbLabel: 'Insights',
    navLabel: 'Insights',
    navGroup: 'insights',
    accessControlled: true,
  },
  // ── administration ──────────────────────────────────────────────────────
  {
    id: 'rbac',
    path: '/rbac',
    component: RBACManagementPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: SecurityIcon,
    breadcrumbLabel: 'Access Control',
    navLabel: 'Access Control',
    navGroup: 'administration',
    accessControlled: true,
  },
  {
    id: 'ekyc-admin',
    path: '/ekyc-admin',
    component: EkycManagementPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: VerifiedUserIcon,
    breadcrumbLabel: 'eKYC Admin',
    navLabel: 'eKYC Admin',
    navGroup: 'administration',
    accessControlled: true,
  },
  {
    id: 'settings',
    path: '/settings',
    component: SettingsPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: SettingsIcon,
    breadcrumbLabel: 'Hotel Settings',
    navLabel: 'Hotel Settings',
    navGroup: 'administration',
    accessControlled: true,
  },
  {
    id: 'room-config',
    path: '/room-config',
    component: RoomConfigurationPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: KingBedIcon,
    breadcrumbLabel: 'Room Configuration',
    navLabel: 'Room Configuration',
    navGroup: 'administration',
    accessControlled: true,
  },
  {
    id: 'audit-log',
    path: '/audit-log',
    component: AuditLogPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: HistoryIcon,
    breadcrumbLabel: 'Audit Log',
    navLabel: 'Audit Log',
    navGroup: 'administration',
    accessControlled: true,
  },
  {
    id: 'data-transfer',
    path: '/data-transfer',
    component: DataTransferPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: SyncAltIcon,
    breadcrumbLabel: 'Data Transfer',
    navLabel: 'Data Transfer',
    navGroup: 'administration',
    accessControlled: true,
  },
  {
    id: 'system-health',
    path: '/system-health',
    component: SystemHealthPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: MonitorHeartIcon,
    breadcrumbLabel: 'System Health',
    navLabel: 'System Health',
    navGroup: 'administration',
    accessControlled: true,
  },
  {
    id: 'jobs',
    path: '/jobs',
    component: JobsPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: WorkHistoryIcon,
    breadcrumbLabel: 'Jobs',
    navLabel: 'Jobs',
    navGroup: 'administration',
    accessControlled: true,
  },
  {
    id: 'utilities',
    path: '/utilities',
    component: UtilitiesPage,
    animationType: 'slide',
    visibility: 'auth',
    icon: ElectricBoltIcon,
    breadcrumbLabel: 'Utility Management',
    navLabel: 'Utilities',
    navGroup: 'administration',
    accessControlled: true,
    fallbackRule: {
      required_permissions: ['maintenance:read'],
      required_roles: [],
      excluded_roles: ['guest'],
    },
  },
  // ── utility ─────────────────────────────────────────────────────────────
  {
    id: 'notifications',
    path: '/notifications',
    component: NotificationsPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: NotificationsIcon,
    breadcrumbLabel: 'Deliveries',
    navLabel: 'Deliveries',
    navGroup: 'utility',
    // Page-level RBAC is enforced by the feed endpoint (communications:read);
    // staff without it see a friendly empty state instead of nav silence.
    accessControlled: false,
  },
  {
    id: 'help',
    path: '/help',
    component: HelpCenterPage,
    animationType: 'fade',
    visibility: 'auth',
    icon: HelpOutlineIcon,
    breadcrumbLabel: 'Help & Support',
    navLabel: 'Help',
    navGroup: 'utility',
    accessControlled: true,
  },
  // ── non-nav auth routes (reachable by URL, not listed in navigation) ────
  {
    id: 'profile',
    path: '/profile',
    component: UserProfilePage,
    animationType: 'fade',
    visibility: 'auth',
    icon: PersonIcon,
    breadcrumbLabel: 'My Profile',
  },
  {
    id: 'ekyc',
    path: '/ekyc',
    component: EkycRegistrationPage,
    animationType: 'slide',
    visibility: 'auth',
  },
];

export const unauthRouteDefinitions = routeDefinitions.filter((route) => route.visibility === 'unauth');
export const authRouteDefinitions = routeDefinitions.filter((route) => route.visibility === 'auth');
export const publicRouteDefinitions = routeDefinitions.filter((route) => route.visibility === 'public');
export const navigationRouteDefinitions = authRouteDefinitions.filter((route) => route.navGroup);
export { FirstLoginPasskeyPrompt };

/**
 * Route-access policy ids that file routes outside this registry guard on
 * with `<ProtectedRoute routeId="…">`. Detail pages that reuse a registry id
 * (bookings, channels, help) need no entry. Together with the registry's own
 * ids this is every policy a page actually checks, which is what the Access
 * Control page offers for editing; `routeGuardCoverage.test.ts` keeps the
 * list in step with `src/routes/`.
 */
export const FILE_ROUTE_POLICY_IDS: readonly string[] = [
  'guest-relations-detail',
  'guest-relations-follow-ups',
];

export function findRouteDefinition(pathname: string) {
  return routeDefinitions.find((route) => route.path === pathname);
}

export function preloadRoute(pathname: string) {
  findRouteDefinition(pathname)?.component.preload();
}

export function canAccessNavigationRoute(route: AppRouteDefinition, access: AccessChecker) {
  const policy = access.getRoutePolicy(route.policyId ?? route.id);
  // New system pages can be deployed before an existing session has refreshed
  // its database-backed route policies. Keep the page available to the same
  // permission that protects its API during that short transition.
  if (!policy && route.id === 'online-inventory') {
    return access.hasPermission('rooms:update') || access.hasPermission('rooms:manage');
  }
  if (!policy && route.fallbackRule) {
    return policyAdmits(route.fallbackRule, access);
  }
  if (route.accessControlled && !policy) {
    return false;
  }

  const isExcluded = policy?.nav_excluded_roles.some((role) => access.hasRole(role)) ?? false;
  if (isExcluded) {
    return false;
  }

  const permissions = policy?.nav_permissions ?? [];
  const roles = policy?.nav_roles ?? [];

  if (permissions.length === 0 && roles.length === 0) {
    return !route.accessControlled;
  }

  return permissions.some((permission) => access.hasPermission(permission)) || roles.some((role) => access.hasRole(role));
}
