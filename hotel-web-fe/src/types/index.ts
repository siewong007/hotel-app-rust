// Types Barrel Export
// Re-exports all types for clean imports

// Common types
export type { SearchQuery, BookingValidation } from './common.types';

// Room types
export type {
  Room,
  RoomType,
  RoomTypeCreateInput,
  RoomTypeUpdateInput,
  RoomWithDisplay,
  RoomEvent,
  RoomEventInput,
  RoomStatusSyncChange,
  RoomStatusSyncResult,
  RoomStatusUpdateInput,
  RoomDetailedStatus,
  RoomHistory,
  RoomCurrentOccupancy,
  HotelOccupancySummary,
  OccupancyByRoomType,
  RoomWithOccupancy,
} from './room.types';

// Guest types
export type {
  Guest,
  GuestCreateRequest,
  GuestDuplicateCandidate,
  GuestListSegment,
  GuestProfile,
  GuestProfileBooking,
  GuestSensitiveProfile,
  GuestSummary,
  GuestTourismConversionResponse,
  GuestTourismConversionSource,
  GuestUpdateRequest,
  GuestType,
  LinkGuestInput,
  TourismType,
} from './guest.types';
export { GUEST_TYPE_CONFIG, TOURISM_TYPE_CONFIG } from '../constants/guest.constants';

// Guest relations workspace types
export type {
  CreateStaffSupportConversationRequest,
  FollowUpDue,
  FollowUpQueueItem,
  FollowUpQueueParams,
  FollowUpQueueResponse,
  GuestCommunicationsSummary,
  GuestDelivery,
  GuestInteraction,
  GuestInteractionInput,
  GuestInteractionListParams,
  GuestInteractionListResponse,
  GuestInteractionType,
  GuestInteractionUpdate,
  GuestLoyaltyRedemption,
  GuestLoyaltySummary,
  GuestPreference,
  GuestPreferenceCategory,
  GuestPreferenceEntry,
  GuestPreferencesPutRequest,
  GuestRelationsOverview,
  GuestReview,
  GuestReviewResponseInput,
  GuestSubscription,
  GuestSupportConversationCategory,
  GuestSupportConversationDetail,
  GuestSupportConversationSummary,
  GuestVoucher,
  OverviewBookingItem,
  OverviewReviewItem,
  OverviewSection,
  OverviewSupportItem,
  OverviewSupportSection,
} from './guestRelations.types';

// Booking runtime constants and types
export { BookingStatus } from '../constants/booking.constants';
export type { BookingStatus as BookingStatusType } from '../constants/booking.constants';
export type {
  Booking,
  BookingWithDetails,
  BookingCreateRequest,
  BookingUpdateRequest,
  BookingEditFormData,
  BookingCancellationRequest,
  BookingVoidResponse,
  BookingReleaseResponse,
  BookingTimelineEntry,
  BookingBoardSummary,
  BookingBoardView,
  CheckInRequest,
  CheckInAdvisory,
  PreCheckInUpdateRequest,
  RateCodesResponse,
  MarketCodesResponse,
} from './booking.types';

// Company types
export type { Company, CompanyCreateRequest, CompanyUpdateRequest } from './company.types';

// Data transfer types
export type {
  BackupDetectedFormat,
  BackupEntityDescriptor,
  BackupExclusion,
  BackupImportMode,
  ConflictPolicy,
  ExportPreview,
  ExportScope,
  ImportEntityOutcome,
  ImportExecuteRequest,
  ImportExecuteResponse,
  ImportJobReport,
  ImportJobResult,
  ImportJobState,
  ImportJobStatus,
  ImportPreview,
  ImportPreviewEntity,
  ImportRelationshipProblem,
  JobProgress,
  StepUpRequest,
  StepUpResponse,
  TransferHistory,
  TransferHistoryEntry,
  TransferTablePreview,
  UploadResponse,
} from './dataTransfer.types';

// Housekeeping types
export type {
  CreateHousekeepingTaskRequest,
  HousekeepingBoardResponse,
  HousekeepingBoardRoom,
  HousekeepingPriority,
  HousekeepingTask,
  HousekeepingTaskListResponse,
  HousekeepingTaskStatus,
  ListHousekeepingTasksQuery,
  UpdateHousekeepingTaskRequest,
} from './housekeeping.types';

// Night audit types
export type {
  RoomSnapshot,
  RevenueBreakdownItem,
  UnpostedBooking,
  JournalEntry,
  JournalSection,
  NightAuditPreview,
  NightAuditRun,
  NightAuditListResponse,
  NightAuditResponse,
  RunNightAuditRequest,
  BookingPostedStatus,
  PostedBookingDetail,
  AuditDetailsResponse,
} from './nightAudit.types';

// Auth types
export type {
  User,
  AccessSnapshot,
  AuthResponse,
  UserProfile,
  UserProfileUpdate,
  PasswordUpdate,
  PasskeyDeleteInput,
  PasskeyInfo,
  PasskeyUpdateInput,
  UserSessionInfo,
  TwoFactorSetupRequest,
  TwoFactorSetupResponse,
  TwoFactorEnableRequest,
  TwoFactorDisableRequest,
  TwoFactorVerifyRequest,
  TwoFactorStatusResponse,
  LoginWithTwoFactorRequest,
  RegenerateBackupCodesRequest,
} from './auth.types';

// RBAC types
export type {
  Role,
  Permission,
  RoleInput,
  PermissionInput,
  AssignRoleInput,
  AssignPermissionInput,
  RolePermissionIdsInput,
  UserRoleIdsInput,
  RolePermissionAssignment,
  UserRoleAssignment,
  RbacSnapshot,
  RoleWithPermissions,
  UserWithRolesAndPermissions,
  RouteAccessPolicy,
  RouteAccessPolicyInput,
  Team,
  TeamSummary,
  TeamMember,
  TeamRole,
  TeamDetail,
  TeamCreateInput,
  TeamUpdateInput,
  TeamMemberInput,
  TeamRoleIdsInput,
} from './rbac.types';

// Loyalty types
export type {
  LoyaltyProgram,
  LoyaltyMembership,
  PointsTransaction,
  LoyaltyMembershipWithDetails,
  LoyaltyStatistics,
  TierInfo,
  UserLoyaltyMembership,
  LoyaltyReward,
  RedeemRewardInput,
  RewardInput,
  RewardUpdateInput,
  RewardRedemption,
} from './loyalty.types';

// Loyalty admin types (live `modules::loyalty` backend contract)
export type {
  LoyaltyMemberStatus,
  LoyaltyRedemptionStatus,
  TierQualificationMetric,
  LoyaltyTier,
  LoyaltyProgramRules,
  LoyaltyRulesInput,
  LoyaltyMemberSummary,
  TierProgress,
  LoyaltyTransaction,
  AdminLoyaltyReward,
  LoyaltyRedemption,
  LoyaltyMemberDetail,
  ManualAdjustmentInput,
  GiftPointsInput,
  AdminRewardInput,
  AdminRewardUpdateInput,
  RejectRedemptionInput,
  LoyaltyMemberQueryParams,
  LoyaltyRewardQueryParams,
  LoyaltyRedemptionQueryParams,
} from './loyaltyAdmin.types';

// Payment types
export * from './payment.types';

// Guest portal (customer self-service) types
export type {
  ConsentAcceptancePayload,
  GuestEkycStatusSummary,
  GuestPortalAutoCheckinResponse,
  GuestPortalClaimAccountRequest,
  GuestPortalClaimAccountResponse,
  GuestPortalGuest,
  GuestPortalLoginResponse,
  GuestPortalMeResponse,
  GuestPortalProfileUpdate,
  GuestPortalBookingSummary,
  GuestPortalPagedResponse,
  GuestPortalTransactionKind,
  GuestPortalTransaction,
  GuestPortalMembership,
  GuestPortalMembershipActivity,
  GuestPortalMembershipResponse,
  GuestPortalTierBenefit,
  GuestPortalReward,
  GuestPortalBenefitsResponse,
  GuestPortalRoomTypeCredit,
  GuestPortalCreditsResponse,
  GuestPortalEkycStatus,
  GuestPortalEkycSubmission,
  GuestPortalEkycUploadResult,
} from './guestPortal.types';

// Reports types
export type {
  GeneralJournalEntry,
  GeneralJournalSection,
  CompanyLedgerTransaction,
  BalanceSheetAccount,
  ShiftReportPaymentMethodSummary,
  ShiftReportPayment,
  RoomsSoldBooking,
  DailyOperationsGuestEntry,
  DailyOperationsInHouseEntry,
  RoomTypeRevenueStat,
  RevenueBySourceStat,
  RevenueByPaymentStatusStat,
  ChannelNetRevenueRow,
  ChannelRevenueSummary,
  OtaStatementRow,
  OtaStatementTotals,
  OtaStatement,
  PaymentStatusBreakdown,
  OverduePayment,
  ComplimentaryBooking,
  TopGuestStat,
  NationalityStat,
  RoomTypePerformanceStat,
  UnderperformingRoomStat,
  RoomPerformanceStat,
} from './report.types';

// Ledger types
export type {
  FolioType,
  TransactionType,
  PostType,
  CustomerLedger,
  CustomerLedgerCreateRequest,
  CustomerLedgerUpdateRequest,
  CustomerLedgerPayment,
  CustomerLedgerPaymentRequest,
  CompanyLedgerPaymentRequest,
  CompanyLedgerPaymentResponse,
  CustomerLedgerWithPayments,
  CustomerLedgerSummary,
  LedgerVoidRequest,
  LedgerReversalRequest,
} from './ledger.types';
