import React, { useCallback, useEffect, useState, useMemo, useRef } from 'react';
import type { SortingState } from '@tanstack/react-table';
import {
  Box,
  Typography,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TablePagination,
  TableRow,
  Paper,
  Card,
  CardContent,
  Chip,
  Button,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  TextField,
  MenuItem,
  Alert,
  IconButton,
  Grid,
  FormControl,
  InputLabel,
  Select,
  InputAdornment,
  Tabs,
  Tab,
  Divider,
  List,
  ListItem,
  ListItemText,
  Autocomplete,
  Checkbox,
  FormControlLabel,
  Menu,
  LinearProgress,
  Tooltip,
} from '@mui/material';
import {
  Refresh as RefreshIcon,
  Add as AddIcon,
  Edit as EditIcon,
  Delete as DeleteIcon,
  Payment as PaymentIcon,
  Receipt as ReceiptIcon,
  Business as BusinessIcon,
  AttachMoney as MoneyIcon,
  Warning as WarningIcon,
  CheckCircle as CheckCircleIcon,
  Print as PrintIcon,
  PersonAdd as PersonAddIcon,
  Login as CheckInIcon,
  Logout as CheckOutIcon,
  Hotel as HotelIcon,
  Person as PersonIcon,
  Download as DownloadIcon,
  Description as InvoiceIcon,
  NavigateBefore as PrevIcon,
  NavigateNext as NextIcon,
  Visibility as ViewIcon,
  Save as SaveIcon,
  Close as CloseIcon,
  Block as VoidIcon,
  Search as SearchIcon,
  OpenInNew as OpenInNewIcon,
  ArrowDropDown as ArrowDropDownIcon,
  ArrowBackOutlined as BackIcon,
  CreditScore as CreditNoteIcon,
  Replay as RegenerateIcon,
  PictureAsPdf as PictureAsPdfIcon,
} from '@mui/icons-material';
import { alpha } from '@mui/material/styles';
import { useQueryClient } from '@tanstack/react-query';
import { BookingsService, CompaniesService, LedgerService } from '../../../../api';
import { queryKeys } from '../../../../api/queryKeys';
import { useActiveCompanies, useBookingsWithDetails } from '../../../bookings/hooks/useBookingQueries';
import { useRooms } from '../../../rooms/hooks/useRoomQueries';
import {
  CustomerLedger,
  CustomerLedgerCreateRequest,
  CustomerLedgerUpdateRequest,
  CustomerLedgerPayment,
  CustomerLedgerPaymentRequest,
  Guest,
  BookingWithDetails,
  Booking,
} from '../../../../types';
import type { Company } from '../../../../types';
import { useCurrency } from '../../../../hooks/useCurrency';
import { useIsPhone } from '../../../../hooks/useIsPhone';
import { useUrlSort } from '../../../../hooks/useUrlSort';
import { useTranslation } from '../../../../i18n';
import { useSearchParams } from '../../../../router';
import { getHotelSettings, HotelSettings } from '../../../../utils/hotelSettings';
import { formatLocalDate, addLocalDays } from '../../../../utils/date';
import { compareMoney, isGreaterMoney, isPositiveMoney, subtractMoney, sumMoney, toMoneyNumber } from '../../../../utils/money';
import { getIdempotencyAttempt, type IdempotencyAttempt } from '../../../../utils/idempotency';
import CheckoutInvoiceModals from '../../../invoices/components/CheckoutInvoiceModals';
import { useCheckoutFlow } from '../../../invoices/hooks/useCheckoutFlow';
import { useLedgers } from '../../hooks/useLedgers';
import { ApiNotificationSeverity, emitApiNotification } from '../../../../utils/apiNotifications';

// Extracted modules
import type { CompanyOption, LedgerUiStatus, EntryStatusFilter } from './types';
import {
  formatDateForInput,
  formatDateForDisplay,
  asMoney,
  isLedgerVoided,
  getLedgerUiStatus,
} from './helpers';
import { LedgerStatusBadge, InfoField } from './StatusPill';
import {
  printCompanyInvoice,
  downloadCompanyInvoice,
  printCompanyStatement,
  downloadCompanyStatementPdf,
  printSingleReceipt,
  downloadSingleReceiptPdf,
} from './customerLedgerPrint';
import DuplicateLedgerDialog from './components/DuplicateLedgerDialog';
import VoidLedgerDialog from './components/VoidLedgerDialog';
import EditLedgerDialog from './components/EditLedgerDialog';
import DeleteCompanyDialog from './components/DeleteCompanyDialog';
import CreditNoteDialog from './components/CreditNoteDialog';
import CompanyFormDialog from './components/CompanyFormDialog';
import CreateLedgerDialog from './components/CreateLedgerDialog';
import CompanyCheckInDialog from './components/CompanyCheckInDialog';
import RecordPaymentDialog from './components/RecordPaymentDialog';
import CompanyInvoiceDialog from './components/CompanyInvoiceDialog';
import LedgerSummaryStrip from './components/LedgerSummaryStrip';
import CompanyListPane from './components/CompanyListPane';
import CompanyDetailHeader from './components/CompanyDetailHeader';
import CompanyBalanceMeter from './components/CompanyBalanceMeter';
import ActiveGuestsRow from './components/ActiveGuestsRow';
import LedgerEntriesTab from './components/LedgerEntriesTab';
import CompanyInfoTab from './components/CompanyInfoTab';
import { useCustomerLedgerWorkspace } from './hooks/useCustomerLedgerWorkspace';
import { useCompanyCheckIn, sortRoomsByNumber } from './hooks/useCompanyCheckIn';
import { LogoLoader } from '../../../../components';
import { ActionsMenu } from '../../../../components/common/ActionsMenu';
import { useConfirm } from '../../../../components/common/ConfirmProvider';

const normalizeOptionalPaymentText = (value?: string): string | undefined => {
  const normalized = value?.trim();
  return normalized || undefined;
};

const normalizeReceiptNumber = (value?: string): string | undefined =>
  normalizeOptionalPaymentText(value)?.toLowerCase();

// Ledger status helpers. Pure, so they live outside the component and need
// no memoization.
const isVoidedLedger = (ledger: CustomerLedger) =>
  Boolean(ledger.void_at) || ledger.status === 'void';

const LEDGER_SORT_ALLOWED = [
  'created_at',
  'posting_date',
  'due_date',
  'description',
  'invoice_number',
  'room_number',
  'status',
  'amount',
  'paid_amount',
  'balance_due',
  'company_name',
] as const;
const DEFAULT_LEDGER_SORT: SortingState = [{ id: 'created_at', desc: true }];

const getLedgerBalanceDue = (ledger: CustomerLedger) =>
  isVoidedLedger(ledger) ? 0 : toMoneyNumber(ledger.balance_due);

const isInvoiceEligible = (ledger: CustomerLedger) =>
  !ledger.invoice_number && !isVoidedLedger(ledger) && isPositiveMoney(getLedgerBalanceDue(ledger));

const CustomerLedgerPage: React.FC = () => {
  const [pageSearchParams] = useSearchParams();
  const confirm = useConfirm();
  const { symbol: currencySymbol, format: formatCurrency } = useCurrency();
  const isPhone = useIsPhone();
  const { t: tNav } = useTranslation('nav');
  const { t } = useTranslation('finance');
  const [hotelSettings, setHotelSettings] = useState<HotelSettings>(getHotelSettings());
  const {
    ledgers,
    loading,
    error,
    setError,
    reload: loadData,
  } = useLedgers();

  // Create dialog state
  const [createDialogOpen, setCreateDialogOpen] = useState(false);
  const [creating, setCreating] = useState(false);
  const [createFormData, setCreateFormData] = useState<CustomerLedgerCreateRequest>({
    company_name: '',
    description: '',
    expense_type: 'accommodation',
    amount: 0,
  });

  // Edit dialog state
  const [editDialogOpen, setEditDialogOpen] = useState(false);
  const [editingLedger, setEditingLedger] = useState<CustomerLedger | null>(null);
  const [editFormData, setEditFormData] = useState<CustomerLedgerUpdateRequest>({});
  const [editBookingRoomRate, setEditBookingRoomRate] = useState('');
  const [loadingEditBookingRoomRate, setLoadingEditBookingRoomRate] = useState(false);
  const [updating, setUpdating] = useState(false);

  // Void dialog state (mirrors normal booking void flow)
  const [voidDialogOpen, setVoidDialogOpen] = useState(false);
  const [voidingLedger, setVoidingLedger] = useState<CustomerLedger | null>(null);
  const [voidReason, setVoidReason] = useState('');
  const [voiding, setVoiding] = useState(false);

  // Read-only invoice (receipt) is shown via the shared checkoutFlow below.
  const [loadingLedgerInvoice, setLoadingLedgerInvoice] = useState(false);

  // Payment dialog state
  const [paymentDialogOpen, setPaymentDialogOpen] = useState(false);
  const [paymentLedger, setPaymentLedger] = useState<CustomerLedger | null>(null);
  const [paymentHistory, setPaymentHistory] = useState<CustomerLedgerPayment[]>([]);
  const [paymentTab, setPaymentTab] = useState(0);
  const [paymentFormData, setPaymentFormData] = useState<CustomerLedgerPaymentRequest>({
    payment_amount: 0,
    payment_method: 'cash',
    payment_date: formatLocalDate(),
    idempotency_key: '',
  });
  const [processingPayment, setProcessingPayment] = useState(false);
  const ledgerPaymentAttemptRef = useRef<IdempotencyAttempt | null>(null);

  // Company autocomplete state
  const [selectedCompany, setSelectedCompany] = useState<CompanyOption | null>(null);

  // Tracks whether the company registration dialog was opened from the
  // Create Ledger Entry autocomplete; if true, the newly-registered company
  // is auto-applied to the create form on success.
  const [companyRegPrefillCreate, setCompanyRegPrefillCreate] = useState(false);

  const showSnackbar = (
    message: string,
    severity: ApiNotificationSeverity = 'success'
  ) => {
    emitApiNotification({ message, severity });
  };

  // Shared checkout + read-only receipt flow. Company room charges are
  // auto-posted to customer_ledgers by the backend on the checked_out
  // transition, so this just updates status + marks the room dirty.
  const checkoutFlow = useCheckoutFlow({
    onAfterCheckout: async () => {
      await loadData();
      await loadAllCompanyBookings();
    },
    successMessage: (b) => `${b.guest_name} checked out from Room ${b.room_number}`,
    notify: (message, severity) => showSnackbar(message, severity as ApiNotificationSeverity),
  });

  // Payment date edit state
  const [editingPaymentId, setEditingPaymentId] = useState<number | null>(null);
  const [editingPaymentDate, setEditingPaymentDate] = useState<string>('');
  const [savingPaymentDate, setSavingPaymentDate] = useState(false);

  // Company Check-In state lives in useCompanyCheckIn; `companies`,
  // `allCompanyBookings`, and `ledgerRooms` are query-backed so cache
  // invalidation (this client or the realtime socket) refreshes them.
  const queryClient = useQueryClient();
  const companiesQuery = useActiveCompanies();
  const companies = useMemo(() => companiesQuery.data ?? [], [companiesQuery.data]);
  const companyOptions = useMemo<CompanyOption[]>(() =>
    companies.map((company) => ({
      company_name: company.company_name,
      company_registration_number: company.registration_number,
      contact_person: company.contact_person,
      contact_email: company.contact_email,
      contact_phone: company.contact_phone,
      billing_address_line1: company.billing_address,
    })),
    [companies],
  );
  const companyBookingsQuery = useBookingsWithDetails({ company_billed: true });
  const allCompanyBookings = useMemo(
    () => (companyBookingsQuery.data ?? []).filter(
      b => b.status === 'checked_in' || b.status === 'auto_checked_in',
    ),
    [companyBookingsQuery.data],
  );
  const roomsQuery = useRooms();
  const ledgerRooms = useMemo(
    () => sortRoomsByNumber(roomsQuery.data ?? []),
    [roomsQuery.data],
  );
  const loadingLedgerRooms = roomsQuery.isFetching;

  // Company Registration state
  const [companyRegDialogOpen, setCompanyRegDialogOpen] = useState(false);
  const [creatingCompany, setCreatingCompany] = useState(false);
  const [companyRegForm, setCompanyRegForm] = useState({
    company_name: '',
    registration_number: '',
    contact_person: '',
    contact_email: '',
    contact_phone: '',
    billing_address: '',
    billing_city: '',
    billing_state: '',
    billing_postal_code: '',
    credit_limit: '',
    payment_terms_days: '30',
    notes: '',
  });

  // Company Edit state
  const [companyEditDialogOpen, setCompanyEditDialogOpen] = useState(false);
  const [editingCompany, setEditingCompany] = useState<Company | null>(null);
  const [updatingCompany, setUpdatingCompany] = useState(false);
  const [companyEditForm, setCompanyEditForm] = useState({
    company_name: '',
    registration_number: '',
    contact_person: '',
    contact_email: '',
    contact_phone: '',
    billing_address: '',
    billing_city: '',
    billing_state: '',
    billing_postal_code: '',
    credit_limit: '',
    payment_terms_days: '30',
    notes: '',
  });

  // Company Delete state
  const [companyDeleteDialogOpen, setCompanyDeleteDialogOpen] = useState(false);
  const [deletingCompanyData, setDeletingCompanyData] = useState<Company | null>(null);
  const [deletingCompany, setDeletingCompany] = useState(false);

  // Company Payment state
  const [companyPaymentDialogOpen, setCompanyPaymentDialogOpen] = useState(false);
  const [paymentCompany, setPaymentCompany] = useState<Company | null>(null);
  const [paymentCompanyLedgers, setPaymentCompanyLedgers] = useState<CustomerLedger[]>([]);
  const [selectedLedgersForPayment, setSelectedLedgersForPayment] = useState<CustomerLedger[]>([]);
  const [processingCompanyPayment, setProcessingCompanyPayment] = useState(false);
  const companyPaymentAttemptRef = useRef<IdempotencyAttempt | null>(null);
  const [companyPaymentForm, setCompanyPaymentForm] = useState({
    payment_amount: '',
    payment_method: 'bank_transfer',
    payment_reference: '',
    receipt_number: '',
    notes: '',
    payment_date: formatLocalDate(),
  });

  // Company Invoice state
  const [companyInvoiceDialogOpen, setCompanyInvoiceDialogOpen] = useState(false);
  const [invoiceCompany, setInvoiceCompany] = useState<Company | null>(null);
  const [invoiceLedgerEntries, setInvoiceLedgerEntries] = useState<CustomerLedger[]>([]);
  const [selectedInvoiceLedgers, setSelectedInvoiceLedgers] = useState<number[]>([]);
  const [invoiceNumber, setInvoiceNumber] = useState<string>('');
  const [invoiceDate, setInvoiceDate] = useState<string>(formatLocalDate());
  const [invoiceDueDate, setInvoiceDueDate] = useState<string>(() => formatLocalDate(addLocalDays(new Date(), 30)));
  const [invoiceNotes, setInvoiceNotes] = useState<string>('');
  const [showInvoicePreview, setShowInvoicePreview] = useState(false);
  // v2: tri-state filter — billable (default) / all / invoiced
  const [invoiceListFilter, setInvoiceListFilter] = useState<'billable' | 'all' | 'invoiced'>('billable');

  // Credit Note dialog — wires to backend POST /ledgers/:id/reverse
  const [creditNoteDialogOpen, setCreditNoteDialogOpen] = useState(false);
  const [creditNoteLedgerId, setCreditNoteLedgerId] = useState<number | ''>('');
  const [creditNoteReason, setCreditNoteReason] = useState<string>('');
  const [creditNoteNotes, setCreditNoteNotes] = useState('');
  const [processingCreditNote, setProcessingCreditNote] = useState(false);

  // Two-pane workspace state
  const [selectedCompanyId, setSelectedCompanyId] = useState<number | null>(null);
  const [companyListSearch, setCompanyListSearch] = useState('');
  const [companyListFilter, setCompanyListFilter] = useState<'all' | 'due' | 'clear'>('all');
  const [detailTab, setDetailTab] = useState<'entries' | 'info'>('entries');
  const [entriesSearch, setEntriesSearch] = useState('');
  const [entriesStatusFilter, setEntriesStatusFilter] = useState<EntryStatusFilter>('all');
  const [entriesPage, setEntriesPage] = useState(0);
  const [entriesPageSize, setEntriesPageSize] = useState(25);
  const resetEntriesPageOnSort = useCallback(() => {
    setEntriesPage(0);
  }, [setEntriesPage]);
  const { sorting: entriesSorting, setSorting: setEntriesSorting } = useUrlSort({
    allowed: LEDGER_SORT_ALLOWED,
    defaultSort: DEFAULT_LEDGER_SORT,
    onSortChange: resetEntriesPageOnSort,
  });
  const routedLedgerTab = pageSearchParams.get('tab') || '';
  const routedLedgerSearch = pageSearchParams.get('search') || '';
  const routedLedgerId = pageSearchParams.get('ledger_id') || '';
  const routedLedgerCompanyId = pageSearchParams.get('company_id') || '';
  const routedLedgerCompanyName = pageSearchParams.get('company') || '';
  const [createMenuAnchor, setCreateMenuAnchor] = useState<null | HTMLElement>(null);
  const [duplicateDialogOpen, setDuplicateDialogOpen] = useState(false);
  const [possibleDuplicateLedger, setPossibleDuplicateLedger] = useState<CustomerLedger | null>(null);
  const [activeCompanyPayments, setActiveCompanyPayments] = useState<Record<number, CustomerLedgerPayment[]>>({});
  const [loadingActiveCompanyPayments, setLoadingActiveCompanyPayments] = useState(false);
  const [expandedReceiptId, setExpandedReceiptId] = useState<number | null>(null);

  const handleEntriesStatusFilterChange = (value: EntryStatusFilter) => {
    setEntriesStatusFilter(value);
    setEntriesPage(0);
  };

  useEffect(() => {
    const hasLedgerTarget = Boolean(
      routedLedgerTab ||
      routedLedgerSearch ||
      routedLedgerId ||
      routedLedgerCompanyId ||
      routedLedgerCompanyName,
    );
    if (!hasLedgerTarget) return;

    if (routedLedgerTab === 'entries' || routedLedgerSearch || routedLedgerId) {
      setDetailTab('entries');
    }

    const nextSearch = routedLedgerSearch || routedLedgerId;
    if (nextSearch) {
      setEntriesSearch(nextSearch);
      setEntriesStatusFilter('all');
      setEntriesPage(0);
    }

    const companyId = Number(routedLedgerCompanyId);
    if (Number.isFinite(companyId) && companyId > 0) {
      setSelectedCompanyId(companyId);
      return;
    }

    if (routedLedgerCompanyName && companies.length > 0) {
      const normalizedCompanyName = routedLedgerCompanyName.trim().toLowerCase();
      const company = companies.find(
        (item) => item.company_name.trim().toLowerCase() === normalizedCompanyName
      );
      if (company) setSelectedCompanyId(company.id);
    }
  }, [
    routedLedgerTab,
    routedLedgerSearch,
    routedLedgerId,
    routedLedgerCompanyId,
    routedLedgerCompanyName,
    companies,
  ]);

  // The companies/bookings/rooms sources are shared queries now; these shims
  // keep the existing call sites working by invalidating the same keys.
  const loadAllCompanyBookings = useCallback(async () => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.bookings.all });
  }, [queryClient]);

  const loadCompanies = useCallback(async () => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.companies.all });
  }, [queryClient]);

  const loadLedgerRooms = useCallback(async () => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.rooms.all });
  }, [queryClient]);

  const {
    checkInDialogOpen,
    guests,
    availableRooms,
    companyBookings,
    checkInCompany,
    checkInGuest,
    checkInRoom,
    checkInRoomRate,
    checkInDate,
    checkOutDate,
    processingCheckIn,
    isCreatingNewCheckInGuest,
    newCheckInGuestForm,
    setCheckInGuest,
    setCheckInRoom,
    setCheckInRoomRate,
    setIsCreatingNewCheckInGuest,
    setNewCheckInGuestForm,
    loadGuests,
    handleOpenCheckInDialog,
    handleCheckInCompanyChange,
    handleCompanyCheckIn,
    handleCheckInDateChange,
    handleCheckOutDateChange,
    closeCheckInDialog,
  } = useCompanyCheckIn({
    showSnackbar,
    reloadWorkspace: async () => {
      await loadData();
      await loadCompanies();
      await loadAllCompanyBookings();
    },
  });

  useEffect(() => {
    // useLedgers() handles initial ledger fetch via TanStack Query; guests load lazily when Check-In opens.
    const handleSettingsChange = () => setHotelSettings(getHotelSettings());
    window.addEventListener('hotelSettingsChange', handleSettingsChange);
    return () => window.removeEventListener('hotelSettingsChange', handleSettingsChange);
  }, []);

  // Handle opening checkout dialog for a company booking
  const handleOpenCheckoutDialog = (booking: BookingWithDetails) => {
    checkoutFlow.openCheckout(booking);
  };

  // Backend's auto_post_company_ledger inserts the room_charge ledger row on the
  // checked_out transition, so no client-side ledger post is needed here — the
  // shared checkoutFlow just updates status, marks the room dirty, and reloads.

  // Reset company registration form
  const resetCompanyRegForm = () => {
    setCompanyRegForm({
      company_name: '',
      registration_number: '',
      contact_person: '',
      contact_email: '',
      contact_phone: '',
      billing_address: '',
      billing_city: '',
      billing_state: '',
      billing_postal_code: '',
      credit_limit: '',
      payment_terms_days: '30',
      notes: '',
    });
  };

  // Handle company registration
  const handleRegisterCompany = async () => {
    if (!companyRegForm.company_name.trim()) {
      showSnackbar(t('ledger.toast.companyNameRequired'), 'warning');
      return;
    }

    try {
      setCreatingCompany(true);

      const created = await CompaniesService.createCompany({
        company_name: companyRegForm.company_name.trim(),
        registration_number: companyRegForm.registration_number.trim() || undefined,
        contact_person: companyRegForm.contact_person.trim() || undefined,
        contact_email: companyRegForm.contact_email.trim() || undefined,
        contact_phone: companyRegForm.contact_phone.trim() || undefined,
        billing_address: companyRegForm.billing_address.trim() || undefined,
        billing_city: companyRegForm.billing_city.trim() || undefined,
        billing_state: companyRegForm.billing_state.trim() || undefined,
        billing_postal_code: companyRegForm.billing_postal_code.trim() || undefined,
        credit_limit: companyRegForm.credit_limit ? toMoneyNumber(companyRegForm.credit_limit) : undefined,
        payment_terms_days: companyRegForm.payment_terms_days ? parseInt(companyRegForm.payment_terms_days) : 30,
        notes: companyRegForm.notes.trim() || undefined,
      });

      // When opened from the Create Ledger autocomplete, auto-select the
      // freshly-registered company in the create form so the user doesn't
      // have to re-pick it.
      if (companyRegPrefillCreate) {
        const opt: CompanyOption = {
          company_name: created.company_name,
          company_registration_number: created.registration_number,
          contact_person: created.contact_person,
          contact_email: created.contact_email,
          contact_phone: created.contact_phone,
          billing_address_line1: created.billing_address,
        };
        setSelectedCompany(opt);
        setCreateFormData(prev => ({
          ...prev,
          company_name: opt.company_name,
          company_registration_number: opt.company_registration_number,
          contact_person: opt.contact_person,
          contact_email: opt.contact_email,
          contact_phone: opt.contact_phone,
          billing_address_line1: opt.billing_address_line1,
        }));
        setCompanyRegPrefillCreate(false);
      }

      showSnackbar(t('ledger.toast.companyRegistered', { name: companyRegForm.company_name }));
      setCompanyRegDialogOpen(false);
      resetCompanyRegForm();

      // Reload companies
      await loadCompanies();
    } catch (error) {
      console.error('Failed to register company:', error);
      showSnackbar(error instanceof Error && error.message ? error.message : t('ledger.errors.registerCompany'), 'error');
    } finally {
      setCreatingCompany(false);
    }
  };

  // Open edit company dialog
  const handleOpenEditCompany = (company: Company) => {
    setEditingCompany(company);
    setCompanyEditForm({
      company_name: company.company_name || '',
      registration_number: company.registration_number || '',
      contact_person: company.contact_person || '',
      contact_email: company.contact_email || '',
      contact_phone: company.contact_phone || '',
      billing_address: company.billing_address || '',
      billing_city: company.billing_city || '',
      billing_state: company.billing_state || '',
      billing_postal_code: company.billing_postal_code || '',
      credit_limit: company.credit_limit?.toString() || '',
      payment_terms_days: company.payment_terms_days?.toString() || '30',
      notes: company.notes || '',
    });
    setCompanyEditDialogOpen(true);
  };

  // Reset edit form
  const resetCompanyEditForm = () => {
    setCompanyEditForm({
      company_name: '',
      registration_number: '',
      contact_person: '',
      contact_email: '',
      contact_phone: '',
      billing_address: '',
      billing_city: '',
      billing_state: '',
      billing_postal_code: '',
      credit_limit: '',
      payment_terms_days: '30',
      notes: '',
    });
    setEditingCompany(null);
  };

  // Handle update company
  const handleUpdateCompany = async () => {
    if (!editingCompany || !companyEditForm.company_name.trim()) {
      showSnackbar(t('ledger.validation.companyNameRequired'), 'warning');
      return;
    }

    try {
      setUpdatingCompany(true);

      await CompaniesService.updateCompany(editingCompany.id, {
        company_name: companyEditForm.company_name.trim(),
        registration_number: companyEditForm.registration_number.trim() || undefined,
        contact_person: companyEditForm.contact_person.trim() || undefined,
        contact_email: companyEditForm.contact_email.trim() || undefined,
        contact_phone: companyEditForm.contact_phone.trim() || undefined,
        billing_address: companyEditForm.billing_address.trim() || undefined,
        billing_city: companyEditForm.billing_city.trim() || undefined,
        billing_state: companyEditForm.billing_state.trim() || undefined,
        billing_postal_code: companyEditForm.billing_postal_code.trim() || undefined,
        credit_limit: companyEditForm.credit_limit ? toMoneyNumber(companyEditForm.credit_limit) : undefined,
        payment_terms_days: companyEditForm.payment_terms_days ? parseInt(companyEditForm.payment_terms_days) : 30,
        notes: companyEditForm.notes.trim() || undefined,
      });

      showSnackbar(t('ledger.toast.companyUpdated', { name: companyEditForm.company_name }));
      setCompanyEditDialogOpen(false);
      resetCompanyEditForm();

      // Reload companies
      await loadCompanies();
    } catch (error) {
      console.error('Failed to update company:', error);
      showSnackbar(error instanceof Error && error.message ? error.message : t('ledger.errors.updateCompany'), 'error');
    } finally {
      setUpdatingCompany(false);
    }
  };

  // Open delete company confirmation
  const handleOpenDeleteCompany = (company: Company) => {
    setDeletingCompanyData(company);
    setCompanyDeleteDialogOpen(true);
  };

  // Handle delete company
  const handleDeleteCompany = async () => {
    if (!deletingCompanyData) return;

    try {
      setDeletingCompany(true);

      await CompaniesService.deleteCompany(deletingCompanyData.id);

      showSnackbar(t('ledger.toast.companyDeleted', { name: deletingCompanyData.company_name }));
      setCompanyDeleteDialogOpen(false);
      setDeletingCompanyData(null);

      // Reload companies
      await loadCompanies();
    } catch (error) {
      console.error('Failed to delete company:', error);
      showSnackbar(error instanceof Error && error.message ? error.message : t('ledger.errors.deleteCompany'), 'error');
    } finally {
      setDeletingCompany(false);
    }
  };

  // Open payment dialog for a company
  const handleOpenCompanyPaymentDialog = async (company: Company) => {
    setPaymentCompany(company);
    // Load unpaid/partial ledger entries for this company
    const companyLedgersFiltered = ledgers.filter(
      l => l.company_name === company.company_name &&
           isPositiveMoney(getLedgerBalanceDue(l)) &&
           !isVoidedLedger(l)
    );
    setPaymentCompanyLedgers(companyLedgersFiltered);
    setSelectedLedgersForPayment(companyLedgersFiltered);
    setCompanyPaymentDialogOpen(true);
  };

  // Reset company payment form
  const resetCompanyPaymentForm = () => {
    setCompanyPaymentForm({
      payment_amount: '',
      payment_method: 'bank_transfer',
      payment_reference: '',
      receipt_number: '',
      payment_date: formatLocalDate(),
      notes: '',
    });
    setPaymentCompany(null);
    setPaymentCompanyLedgers([]);
    setSelectedLedgersForPayment([]);
  };


  const getSelectedInvoiceLedgers = () =>
    invoiceLedgerEntries.filter(l => selectedInvoiceLedgers.includes(l.id) && (showInvoicePreview || isInvoiceEligible(l)));

  // Handle recording company payment (distributes across selected ledgers)
  const handleRecordCompanyPayment = async () => {
    if (selectedLedgersForPayment.length === 0 || !companyPaymentForm.payment_amount) {
      showSnackbar(t('ledger.toast.selectEntriesAndAmount'), 'warning');
      return;
    }

    const paymentAmount = toMoneyNumber(companyPaymentForm.payment_amount);
    if (!isPositiveMoney(paymentAmount)) {
      showSnackbar(t('ledger.toast.invalidPaymentAmount'), 'warning');
      return;
    }

    const selectedBalance = sumMoney(selectedLedgersForPayment.map(getLedgerBalanceDue));
    if (isGreaterMoney(paymentAmount, selectedBalance)) {
      showSnackbar(t('ledger.toast.exceedsSelectedBalance'), 'warning');
      return;
    }

    const request = {
      ledger_ids: selectedLedgersForPayment.map((ledger) => ledger.id),
      payment_amount: paymentAmount,
      payment_method: companyPaymentForm.payment_method.trim(),
      payment_reference: normalizeOptionalPaymentText(companyPaymentForm.payment_reference),
      receipt_number: normalizeOptionalPaymentText(companyPaymentForm.receipt_number),
      notes: normalizeOptionalPaymentText(companyPaymentForm.notes),
      payment_date: normalizeOptionalPaymentText(companyPaymentForm.payment_date),
    };
    const fingerprint = JSON.stringify({
      ...request,
      payment_amount: paymentAmount.toFixed(2),
    });
    const receiptNumber = normalizeReceiptNumber(request.receipt_number);
    const retainedAttempt = companyPaymentAttemptRef.current?.fingerprint === fingerprint
      ? companyPaymentAttemptRef.current
      : null;

    try {
      setProcessingCompanyPayment(true);
      if (receiptNumber && !retainedAttempt) {
        let paymentHistories: CustomerLedgerPayment[][];
        try {
          paymentHistories = await Promise.all(
            selectedLedgersForPayment.map(ledger => LedgerService.getLedgerPayments(ledger.id)),
          );
        } catch (error) {
          console.error('Failed to verify receipt number:', error);
          showSnackbar(t('ledger.errors.verifyReceipt'), 'error');
          return;
        }

        const receiptExists = paymentHistories.some(payments =>
          payments.some(payment => normalizeReceiptNumber(payment.receipt_number) === receiptNumber),
        );
        if (receiptExists) {
          showSnackbar(t('ledger.toast.receiptExists'), 'warning');
          return;
        }
      }

      const attempt = retainedAttempt
        ?? getIdempotencyAttempt(companyPaymentAttemptRef.current, fingerprint);
      companyPaymentAttemptRef.current = attempt;
      await LedgerService.createCompanyLedgerPayment({ ...request, idempotency_key: attempt.key });

      // Re-fetch the entries we just paid against to see what's still owed.
      const refreshed = await Promise.all(
        paymentCompanyLedgers.map(l =>
          LedgerService.getCustomerLedger(l.id).catch(() => l)
        )
      );
      const stillOutstanding = refreshed.filter(
        l => isPositiveMoney(getLedgerBalanceDue(l)) && !isVoidedLedger(l)
      );

      // Reload the page table.
      await loadData();

      if (stillOutstanding.length === 0) {
        // Everything is settled — close the window.
        showSnackbar(t('ledger.toast.paymentSettledAll', { amount: formatCurrency(paymentAmount) }));
        setCompanyPaymentDialogOpen(false);
        resetCompanyPaymentForm();
      } else {
        // Outstanding entries remain — keep the window open and re-arm the form
        // for the next payment against the still-unpaid entries.
        showSnackbar(t('ledger.toast.paymentRecordedPartial', { amount: formatCurrency(paymentAmount) }));
        setPaymentCompanyLedgers(stillOutstanding);
        setSelectedLedgersForPayment(stillOutstanding);
        setCompanyPaymentForm(prev => ({
          ...prev,
          payment_amount: '',
          payment_reference: '',
          receipt_number: '',
          notes: '',
          payment_date: formatLocalDate(),
        }));
      }
      // Review finding I2: the attempt is released only after every step that
      // can throw. Clearing it right after the POST meant a failing refetch
      // fell into the catch below, showed "Failed to record payment" for a
      // payment that had in fact committed, and left the retry to mint a NEW
      // key -- charging the guest twice. While it is retained, an identical
      // retry replays server-side instead.
      companyPaymentAttemptRef.current = null;
    } catch (error) {
      console.error('Failed to record payment:', error);
      showSnackbar(error instanceof Error && error.message ? error.message : t('ledger.errors.recordPayment'), 'error');
    } finally {
      setProcessingCompanyPayment(false);
    }
  };

  // Company Invoice handlers
  const handleOpenCompanyInvoiceDialog = (company: Company) => {
    setInvoiceCompany(company);
    const companyLedgersFiltered = ledgers.filter(
      l => l.company_name === company.company_name
    );
    setInvoiceLedgerEntries(companyLedgersFiltered);
    const uninvoicedIds = companyLedgersFiltered
      .filter(l => isInvoiceEligible(l))
      .map(l => l.id);
    setSelectedInvoiceLedgers(uninvoicedIds);
    const timestamp = Date.now();
    setInvoiceNumber(`INV-${company.company_name.substring(0, 3).toUpperCase()}-${timestamp.toString().slice(-6)}`);
    setInvoiceDueDate(formatLocalDate(addLocalDays(new Date(), company.payment_terms_days || 30)));
    setInvoiceDate(formatLocalDate());
    setInvoiceNotes('');
    setShowInvoicePreview(false);
    setInvoiceListFilter('billable');
    setCompanyInvoiceDialogOpen(true);
  };

  const resetCompanyInvoiceForm = () => {
    setInvoiceCompany(null);
    setInvoiceLedgerEntries([]);
    setSelectedInvoiceLedgers([]);
    setInvoiceNumber('');
    setInvoiceDate(formatLocalDate());
    setInvoiceDueDate(formatLocalDate(addLocalDays(new Date(), 30)));
    setInvoiceNotes('');
    setShowInvoicePreview(false);
    setInvoiceListFilter('billable');
  };

  const handleToggleLedgerSelection = (ledgerId: number) => {
    const ledger = invoiceLedgerEntries.find(l => l.id === ledgerId);
    if (!ledger || !isInvoiceEligible(ledger)) return;
    setSelectedInvoiceLedgers(prev =>
      prev.includes(ledgerId)
        ? prev.filter(id => id !== ledgerId)
        : [...prev, ledgerId]
    );
  };

  const handleSelectAllEligibleLedgers = () => {
    const eligibleIds = invoiceLedgerEntries.filter(isInvoiceEligible).map(l => l.id);
    const allEligibleSelected = eligibleIds.length > 0 && eligibleIds.every(id => selectedInvoiceLedgers.includes(id));
    if (allEligibleSelected) {
      setSelectedInvoiceLedgers([]);
    } else {
      setSelectedInvoiceLedgers(eligibleIds);
    }
  };

  const getSelectedLedgerTotal = () =>
    getSelectedInvoiceLedgers().reduce((sum, l) => sumMoney([sum, l.amount]), 0);

  const getSelectedLedgerPaidTotal = () => {
    return getSelectedInvoiceLedgers()
      .reduce((sum, l) => sumMoney([sum, l.paid_amount]), 0);
  };

  const getSelectedLedgerBalanceDue = () => {
    return getSelectedInvoiceLedgers()
      .reduce((sum, l) => sumMoney([sum, l.balance_due]), 0);
  };

  // Validate the invoice number + selection, then switch to the preview pane.
  // Lifted out of the dialog's Preview button so state ownership stays page-side.
  const handlePreviewInvoice = () => {
    const invoiceNumberExists = ledgers.some(
      ledger => ledger.invoice_number?.trim().toLowerCase() === invoiceNumber.trim().toLowerCase()
        && !selectedInvoiceLedgers.includes(ledger.id),
    );
    if (invoiceNumberExists) {
      showSnackbar(t('ledger.toast.invoiceExists'), 'warning');
      return;
    }
    if (getSelectedInvoiceLedgers().length === 0) {
      showSnackbar(t('ledger.toast.selectEligible'), 'warning');
      return;
    }
    setSelectedInvoiceLedgers(getSelectedInvoiceLedgers().map(entry => entry.id));
    setShowInvoicePreview(true);
  };

  const handlePrintCompanyInvoice = () => {
    printCompanyInvoice(invoiceNumber);
  };

  const handleDownloadCompanyInvoice = () => {
    downloadCompanyInvoice({
      invoiceNumber,
      hotelSettings,
      invoiceCompany,
      invoiceDate,
      invoiceDueDate,
      invoiceNotes,
      invoiceLedgerEntries,
      selectedInvoiceLedgers,
      selectedLedgerTotal: getSelectedLedgerTotal(),
      selectedLedgerBalanceDue: getSelectedLedgerBalanceDue(),
      formatCurrency,
    });
  };

  const findPossibleDuplicateLedger = () => {
    const company = createFormData.company_name.trim().toLowerCase();
    const room = (createFormData.room_number || '').trim().toLowerCase();
    const stayDate = createFormData.posting_date || createFormData.transaction_date || createFormData.invoice_date || '';
    const amount = toMoneyNumber(createFormData.amount);

    if (!company || !room || !stayDate || !isPositiveMoney(amount)) return null;

    return ledgers.find((ledger) => {
      const ledgerDate = formatDateForInput(ledger.posting_date || ledger.transaction_date || ledger.invoice_date || ledger.created_at);
      return (
        ledger.company_name.trim().toLowerCase() === company &&
        (ledger.room_number || '').trim().toLowerCase() === room &&
        ledgerDate === stayDate &&
        compareMoney(ledger.amount, amount) === 0 &&
        !isLedgerVoided(ledger)
      );
    }) || null;
  };

  const selectedCreateRoom = useMemo(() => {
    const roomNumber = (createFormData.room_number || '').trim();
    if (!roomNumber) return null;
    return ledgerRooms.find((room) => room.room_number === roomNumber) || null;
  }, [createFormData.room_number, ledgerRooms]);

  // Company selection from the create-entry Autocomplete. Owns the decision to
  // either prefill the create form from an existing company or open the full
  // registration dialog for a brand-new one — kept in the page so the create
  // dialog stays presentational.
  const handleCreateCompanyChange = (newValue: CompanyOption | null) => {
    if (newValue) {
      if (newValue.isNew) {
        // User selected "Add new company" option; open the full
        // registration dialog with the typed name prefilled.
        setCompanyRegForm({
          company_name: newValue.inputValue || '',
          registration_number: '',
          contact_person: '',
          contact_email: '',
          contact_phone: '',
          billing_address: '',
          billing_city: '',
          billing_state: '',
          billing_postal_code: '',
          credit_limit: '',
          payment_terms_days: '30',
          notes: '',
        });
        setCompanyRegPrefillCreate(true);
        setCompanyRegDialogOpen(true);
      } else {
        // User selected an existing company
        setSelectedCompany(newValue);
        setCreateFormData({
          ...createFormData,
          company_name: newValue.company_name,
          company_registration_number: newValue.company_registration_number,
          contact_person: newValue.contact_person,
          contact_email: newValue.contact_email,
          contact_phone: newValue.contact_phone,
          billing_address_line1: newValue.billing_address_line1,
        });
      }
    } else {
      setSelectedCompany(null);
      setCreateFormData({
        ...createFormData,
        company_name: '',
      });
    }
  };

  // Create ledger handlers
  const handleCreateLedger = async (skipDuplicateCheck = false) => {
    if (!skipDuplicateCheck) {
      const duplicate = findPossibleDuplicateLedger();
      if (duplicate) {
        setPossibleDuplicateLedger(duplicate);
        setDuplicateDialogOpen(true);
        return;
      }
    }

    try {
      setCreating(true);
      await LedgerService.createCustomerLedger({
        ...createFormData,
        amount: toMoneyNumber(createFormData.amount),
      });
      showSnackbar(t('ledger.toast.entryCreated'));
      setCreateDialogOpen(false);
      setDuplicateDialogOpen(false);
      setPossibleDuplicateLedger(null);
      resetCreateForm();
      await loadData();
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t('ledger.errors.createFailed'));
    } finally {
      setCreating(false);
    }
  };

  const resetCreateForm = () => {
    setCreateFormData({
      company_name: '',
      description: '',
      expense_type: 'accommodation',
      amount: 0,
    });
    setSelectedCompany(null);
  };

  // Edit ledger handlers
  const handleEditLedger = async (ledger: CustomerLedger) => {
    setEditingLedger(ledger);
    setEditFormData({
      company_name: ledger.company_name,
      company_registration_number: ledger.company_registration_number,
      contact_person: ledger.contact_person,
      contact_email: ledger.contact_email,
      contact_phone: ledger.contact_phone,
      billing_address_line1: ledger.billing_address_line1,
      billing_city: ledger.billing_city,
      billing_state: ledger.billing_state,
      billing_postal_code: ledger.billing_postal_code,
      billing_country: ledger.billing_country,
      description: ledger.description,
      expense_type: ledger.expense_type,
      status: ledger.status,
      due_date: formatDateForInput(ledger.due_date),
      notes: ledger.notes,
      internal_notes: ledger.internal_notes,
    });
    setEditBookingRoomRate('');
    setLoadingEditBookingRoomRate(Boolean(ledger.booking_id && ledger.post_type === 'room_charge'));
    setEditDialogOpen(true);

    if (ledger.booking_id && ledger.post_type === 'room_charge') {
      try {
        const booking = await BookingsService.getBookingById(String(ledger.booking_id));
        const roomRate = toMoneyNumber(booking.room_rate);
        setEditBookingRoomRate(isPositiveMoney(roomRate) ? roomRate.toFixed(2) : '');
      } catch (err) {
        console.error('Failed to load booking rate for ledger entry:', err);
        showSnackbar(t('ledger.errors.loadRoomRate'), 'warning');
      } finally {
        setLoadingEditBookingRoomRate(false);
      }
    }
  };

  const handleUpdateLedger = async () => {
    if (!editingLedger) return;

    const bookingRoomRateInput = editBookingRoomRate.trim();
    const bookingRoomRateOverride = editingLedger.booking_id && editingLedger.post_type === 'room_charge' && bookingRoomRateInput
      ? toMoneyNumber(bookingRoomRateInput)
      : undefined;
    if (
      bookingRoomRateOverride !== undefined &&
      !isPositiveMoney(bookingRoomRateOverride)
    ) {
      showSnackbar(t('ledger.toast.invalidRoomRate'), 'warning');
      return;
    }

    try {
      setUpdating(true);
      if (bookingRoomRateOverride !== undefined && editingLedger.booking_id) {
        await BookingsService.updateBooking(String(editingLedger.booking_id), {
          room_rate_override: bookingRoomRateOverride,
        });
      }
      await LedgerService.updateCustomerLedger(editingLedger.id, editFormData);
      showSnackbar(bookingRoomRateOverride !== undefined
        ? t('ledger.entryAndRateUpdated')
        : t('ledger.entryUpdated'));
      setEditDialogOpen(false);
      setEditingLedger(null);
      setEditBookingRoomRate('');
      await loadData();
      await loadAllCompanyBookings();
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t('ledger.errors.updateFailed'));
    } finally {
      setUpdating(false);
    }
  };

  // Payment handlers
  const handleOpenPaymentDialog = async (ledger: CustomerLedger) => {
    setPaymentLedger(ledger);
    setPaymentFormData({
      payment_amount: getLedgerBalanceDue(ledger),
      payment_method: 'cash',
      payment_date: formatLocalDate(),
      idempotency_key: '',
    });
    setPaymentTab(0);
    setPaymentDialogOpen(true);

    // Load payment history
    try {
      const payments = await LedgerService.getLedgerPayments(ledger.id);
      setPaymentHistory(payments);
    } catch (err) {
      console.error('Failed to load payment history:', err);
      setPaymentHistory([]);
    }
  };

  const handleRecordPayment = async () => {
    if (!paymentLedger) return;

    const balanceDue = getLedgerBalanceDue(paymentLedger);
    if (isGreaterMoney(paymentFormData.payment_amount, balanceDue)) {
      showSnackbar(t('ledger.toast.exceedsOutstanding'), 'warning');
      return;
    }

    const paymentAmount = toMoneyNumber(paymentFormData.payment_amount);
    const paymentRequest = {
      payment_amount: paymentAmount,
      payment_method: paymentFormData.payment_method.trim(),
      payment_reference: normalizeOptionalPaymentText(paymentFormData.payment_reference),
      receipt_number: normalizeOptionalPaymentText(paymentFormData.receipt_number),
      receipt_file_url: normalizeOptionalPaymentText(paymentFormData.receipt_file_url),
      notes: normalizeOptionalPaymentText(paymentFormData.notes),
      payment_date: normalizeOptionalPaymentText(paymentFormData.payment_date),
    };
    const fingerprint = JSON.stringify({
      ledger_id: paymentLedger.id,
      ...paymentRequest,
      payment_amount: paymentAmount.toFixed(2),
    });
    const receiptNumber = normalizeReceiptNumber(paymentRequest.receipt_number);
    const retainedAttempt = ledgerPaymentAttemptRef.current?.fingerprint === fingerprint
      ? ledgerPaymentAttemptRef.current
      : null;

    try {
      setProcessingPayment(true);
      if (receiptNumber && !retainedAttempt) {
        let payments: CustomerLedgerPayment[];
        try {
          payments = await LedgerService.getLedgerPayments(paymentLedger.id);
        } catch (error) {
          console.error('Failed to verify receipt number:', error);
          showSnackbar(t('ledger.errors.receiptVerifyFailed'), 'error');
          return;
        }

        const receiptExists = payments.some(
          payment => normalizeReceiptNumber(payment.receipt_number) === receiptNumber,
        );
        if (receiptExists) {
          showSnackbar(t('ledger.validation.receiptExists'), 'warning');
          return;
        }
      }

      const attempt = retainedAttempt
        ?? getIdempotencyAttempt(ledgerPaymentAttemptRef.current, fingerprint);
      ledgerPaymentAttemptRef.current = attempt;
      await LedgerService.createLedgerPayment(paymentLedger.id, {
        ...paymentRequest,
        idempotency_key: attempt.key,
      });

      // Re-fetch the ledger + history so the dialog reflects the new balance.
      const [updatedLedger, payments] = await Promise.all([
        LedgerService.getCustomerLedger(paymentLedger.id),
        LedgerService.getLedgerPayments(paymentLedger.id),
      ]);
      setPaymentHistory(payments);
      await loadData();

      const remainingBalance = getLedgerBalanceDue(updatedLedger);
      if (!isPositiveMoney(remainingBalance)) {
        // Fully settled — close the window.
        showSnackbar(t('ledger.toast.paymentSettled'));
        setPaymentDialogOpen(false);
        setPaymentLedger(null);
      } else {
        // Still outstanding — keep the window open and re-arm the form for the
        // next payment (defaulting the amount to the remaining balance).
        showSnackbar(t('ledger.toast.paymentRecordedOutstanding'));
        setPaymentLedger(updatedLedger);
        setPaymentFormData({
          payment_amount: remainingBalance,
          payment_method: paymentFormData.payment_method,
          payment_date: formatLocalDate(),
          idempotency_key: '',
        });
      }

      // Review finding I2: released only after every step that can throw. The
      // clear used to sit immediately after the POST, so a failing re-fetch
      // landed in the catch below, showed "Failed to record payment" for a
      // payment that had in fact committed, and left the retry to mint a NEW
      // key -- charging the company twice. Retained, an identical retry
      // replays server-side instead.
      ledgerPaymentAttemptRef.current = null;
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t('ledger.errors.paymentFailed'));
    } finally {
      setProcessingPayment(false);
    }
  };

  const handleSavePaymentDate = async (payment: CustomerLedgerPayment) => {
    if (!editingPaymentDate || !paymentLedger) return;
    try {
      setSavingPaymentDate(true);
      const updatedPayment = await LedgerService.updateLedgerPaymentDate(paymentLedger.id, payment.id, editingPaymentDate);
      setPaymentHistory(prev => prev.map(p => p.id === updatedPayment.id ? updatedPayment : p));
      setActiveCompanyPayments(prev => {
        const ledgerPayments = prev[updatedPayment.ledger_id];
        if (!ledgerPayments) return prev;
        return {
          ...prev,
          [updatedPayment.ledger_id]: ledgerPayments.map(p =>
            p.id === updatedPayment.id ? updatedPayment : p
          ),
        };
      });
      // Refresh payment history
      const payments = await LedgerService.getLedgerPayments(paymentLedger.id);
      setPaymentHistory(payments);
      setEditingPaymentId(null);
      showSnackbar(t('ledger.toast.paymentDateUpdated'));
      await loadData();
    } catch (err) {
      showSnackbar(err instanceof Error && err.message ? err.message : t('ledger.errors.updatePaymentDate'), 'error');
    } finally {
      setSavingPaymentDate(false);
    }
  };

  // Delete a payment from the history tab (lifted out of the dialog JSX so the
  // API call stays page-side). Refreshes history + ledger totals on success.
  const handleDeletePayment = async (payment: CustomerLedgerPayment) => {
    if (!paymentLedger) return;
    const accepted = await confirm({
      title: t('ledger.confirm.deletePayment.title'),
      message: t('ledger.confirm.deletePayment.message'),
      confirmText: t('ledger.confirm.deletePayment.confirmText'),
      severity: 'error',
    });
    if (!accepted) return;
    try {
      await LedgerService.deleteLedgerPayment(paymentLedger.id, payment.id);
      showSnackbar(t('ledger.toast.paymentDeleted'));
      // Refresh payment history
      const payments = await LedgerService.getLedgerPayments(paymentLedger.id);
      setPaymentHistory(payments);
      await loadData();
    } catch (error) {
      showSnackbar(error instanceof Error && error.message ? error.message : t('ledger.errors.deletePayment'), 'error');
    }
  };


  const handleVoidLedger = (ledger: CustomerLedger) => {
    setVoidingLedger(ledger);
    setVoidReason('');
    setVoidDialogOpen(true);
  };

  const handleConfirmVoidLedger = async () => {
    if (!voidingLedger) return;
    try {
      setVoiding(true);
      await LedgerService.voidLedger(voidingLedger.id, {
        reason: voidReason || 'Voided by admin',
      });
      showSnackbar(t('ledger.toast.entryVoided'));
      setVoidDialogOpen(false);
      setVoidingLedger(null);
      setVoidReason('');
      await loadData();
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t('ledger.errors.voidFailed'));
    } finally {
      setVoiding(false);
    }
  };

  const handleViewLedgerInvoice = async (ledger: CustomerLedger) => {
    if (!ledger.booking_id) return;
    try {
      setLoadingLedgerInvoice(true);
      const booking = await BookingsService.getBookingById(String(ledger.booking_id));
      checkoutFlow.openReceipt(booking, ledger);
    } catch (err) {
      showSnackbar(err instanceof Error && err.message ? err.message : t('ledger.errors.loadInvoice'), 'error');
    } finally {
      setLoadingLedgerInvoice(false);
    }
  };

  // Print company ledger statement
  const handlePrintCompanyStatement = (companyName: string) => {
    printCompanyStatement({
      companyName,
      ledgers,
      hotelSettings,
      formatCurrency,
      onEmpty: () => showSnackbar(t('ledger.toast.nothingToPrint'), 'info'),
    });
  };

  const handleDownloadCompanyStatementPdf = (companyName: string) => {
    void downloadCompanyStatementPdf({
      companyName,
      ledgers,
      hotelSettings,
      formatCurrency,
      onEmpty: () => showSnackbar(t('ledger.toast.nothingToPrint'), 'info'),
    });
  };

  // Print a single receipt
  const handlePrintSingleReceipt = (entry: CustomerLedger) => {
    printSingleReceipt({ entry, hotelSettings, formatCurrency });
  };

  const handleDownloadSingleReceiptPdf = (entry: CustomerLedger) => {
    void downloadSingleReceiptPdf({ entry, hotelSettings, formatCurrency });
  };

  const {
    summary,
    companyAggregates,
    companyListRows,
    dueCount,
    clearCount,
    activeCompany,
    activeAgg,
    activeBookingsForCompany,
    activeCompanyAllEntries,
    activeCompanyEntries,
    activeCompanyEntriesTotal,
    activeCompanyEntriesLoading,
    paidEntriesCount,
  } = useCustomerLedgerWorkspace({
    ledgers,
    companies,
    allCompanyBookings,
    selectedCompanyId,
    setSelectedCompanyId,
    companyListSearch,
    companyListFilter,
    entriesSearch,
    entriesStatusFilter,
    entriesPage,
    entriesPageSize,
    entriesSorting,
    setEntriesPage,
    // Phone runs master→detail: an empty selection shows the company list,
    // so the workspace must not auto-pick a company and undo "back to list".
    autoSelect: !isPhone,
  });

  useEffect(() => {
    let cancelled = false;
    const loadPaymentsForCompany = async () => {
      if (!activeCompany) {
        setActiveCompanyPayments({});
        return;
      }

      const visibleLedgerIds = activeCompanyEntries.map((ledger) => ledger.id);
      if (visibleLedgerIds.length === 0) {
        setActiveCompanyPayments({});
        return;
      }

      setLoadingActiveCompanyPayments(true);
      try {
        const batch = await LedgerService.getLedgerPaymentsBatch(visibleLedgerIds);
        if (!cancelled) {
          setActiveCompanyPayments(batch);
        }
      } catch {
        if (!cancelled) {
          setActiveCompanyPayments({});
        }
      } finally {
        if (!cancelled) setLoadingActiveCompanyPayments(false);
      }
    };

    loadPaymentsForCompany();
    return () => {
      cancelled = true;
    };
  }, [activeCompany, activeCompanyEntries]);

  const visibleInvoiceLedgerEntries = useMemo(() => {
    return invoiceLedgerEntries.filter((ledger) => {
      if (isVoidedLedger(ledger)) return false; // voided always hidden
      if (invoiceListFilter === 'billable') return isInvoiceEligible(ledger);
      if (invoiceListFilter === 'invoiced') return Boolean(ledger.invoice_number);
      return true; // 'all' shows everything non-voided
    });
  }, [invoiceLedgerEntries, invoiceListFilter]);

  const invoiceFilterCounts = useMemo(() => {
    const nonVoid = invoiceLedgerEntries.filter(l => !isVoidedLedger(l));
    return {
      billable: nonVoid.filter(isInvoiceEligible).length,
      all: nonVoid.length,
      invoiced: nonVoid.filter(l => Boolean(l.invoice_number)).length,
    };
  }, [invoiceLedgerEntries]);

  const eligibleInvoiceCount = useMemo(
    () => invoiceLedgerEntries.filter(isInvoiceEligible).length,
    [invoiceLedgerEntries],
  );


  const prefillCreateForCompany = (company: Company, overrides: Partial<CustomerLedgerCreateRequest> = {}) => {
    setCreateFormData(prev => ({
      ...prev,
      company_name: company.company_name,
      company_registration_number: company.registration_number,
      contact_person: company.contact_person,
      contact_email: company.contact_email,
      contact_phone: company.contact_phone,
      billing_address_line1: company.billing_address,
      ...overrides,
    }));
    setSelectedCompany({
      company_name: company.company_name,
      company_registration_number: company.registration_number,
      contact_person: company.contact_person,
      contact_email: company.contact_email,
      contact_phone: company.contact_phone,
      billing_address_line1: company.billing_address,
    });
  };

  const openCreateLedgerDialog = () => {
    setCreateDialogOpen(true);
    void loadLedgerRooms();
  };

  const openContextualCreate = (action: 'entry' | 'invoice' | 'payment' | 'checkin' | 'credit') => {
    setCreateMenuAnchor(null);
    if (action === 'checkin') {
      handleOpenCheckInDialog(activeCompany || undefined);
      return;
    }
    if (!activeCompany) {
      showSnackbar(t('ledger.toast.selectCompany'), 'warning');
      return;
    }
    if (action === 'entry') {
      prefillCreateForCompany(activeCompany);
      openCreateLedgerDialog();
    } else if (action === 'invoice') {
      handleOpenCompanyInvoiceDialog(activeCompany);
    } else if (action === 'payment') {
      handleOpenCompanyPaymentDialog(activeCompany);
    } else if (action === 'credit') {
      // v2: open dedicated Credit Note dialog that posts to the backend
      // reversal endpoint (audit-safe), rather than creating an offsetting entry.
      setCreditNoteLedgerId('');
      setCreditNoteReason('');
      setCreditNoteNotes('');
      setCreditNoteDialogOpen(true);
    }
  };

  const handleSubmitCreditNote = async () => {
    if (!creditNoteLedgerId) {
      showSnackbar(t('ledger.toast.pickEntry'), 'warning');
      return;
    }
    if (!creditNoteReason) {
      showSnackbar(t('ledger.toast.pickReason'), 'warning');
      return;
    }
    try {
      setProcessingCreditNote(true);
      const reasonText = creditNoteNotes.trim()
        ? `${creditNoteReason} — ${creditNoteNotes.trim()}`
        : creditNoteReason;
      await LedgerService.reverseLedger(Number(creditNoteLedgerId), {
        reason: reasonText,
        notes: creditNoteNotes.trim() || undefined,
      });
      showSnackbar(t('ledger.toast.creditNoteIssued'));
      setCreditNoteDialogOpen(false);
      setCreditNoteLedgerId('');
      setCreditNoteReason('');
      setCreditNoteNotes('');
      await loadData();
    } catch (err) {
      showSnackbar(err instanceof Error && err.message ? err.message : t('ledger.errors.issueCreditNote'), 'error');
    } finally {
      setProcessingCreditNote(false);
    }
  };

  if (loading) {
    return (
      <LogoLoader variant="page" minHeight={400} />
    );
  }

  const showGlobalHeader = !isPhone || !activeCompany;

  return (
    <Box sx={{ maxWidth: 1480, mx: 'auto' }}>
      {/* Page header */}
      {showGlobalHeader && (
      <Box
        sx={{
          display: 'flex',
          alignItems: 'flex-end',
          justifyContent: 'space-between',
          flexWrap: 'wrap',
          gap: 2,
          mb: 2,
        }}
      >
        <Box>
          <Typography
            variant="caption"
            sx={{
              color: 'text.secondary',
              letterSpacing: 0.4,
              fontWeight: 600,
              display: 'block',
              mb: 0.5,
            }}
          >
            {t('ledger.eyebrow')} <Box component="span" sx={{ color: 'text.disabled', mx: 0.5 }}>/</Box> {t('ledger.companies')}
          </Typography>
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.5, flexWrap: 'wrap' }}>
            <Typography
              variant="h4"
              component="h1"
              sx={{ fontWeight: 700, letterSpacing: '-0.4px', m: 0 }}
            >
              {t('ledger.title')}
            </Typography>
            <Chip
              size="small"
              color="success"
              variant="outlined"
              label={t('ledger.companiesCount', { count: companies.length })}
              sx={{ fontWeight: 700, height: 24 }}
            />
          </Box>
          <Typography
            variant="body2"
            sx={{
              color: "text.secondary",
              mt: 0.5
            }}>
            {t('ledger.subtitle')}
          </Typography>
        </Box>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
          <Button variant="outlined" startIcon={<RefreshIcon />} onClick={loadData}>
            {t('common:actions.refresh')}
          </Button>
          <Button
            variant="contained"
            color="success"
            startIcon={<AddIcon />}
            endIcon={<ArrowDropDownIcon />}
            onClick={(event) => setCreateMenuAnchor(event.currentTarget)}
          >
            {t('common:actions.create')}
          </Button>
          <Menu
            anchorEl={createMenuAnchor}
            open={Boolean(createMenuAnchor)}
            onClose={() => setCreateMenuAnchor(null)}
          >
            <MenuItem onClick={() => openContextualCreate('entry')}>
              <AddIcon fontSize="small" sx={{ mr: 1 }} /> {t('ledger.menu.newEntry')}
            </MenuItem>
            <MenuItem onClick={() => openContextualCreate('invoice')}>
              <InvoiceIcon fontSize="small" sx={{ mr: 1 }} /> {t('ledger.menu.generateInvoice')}
            </MenuItem>
            <MenuItem onClick={() => openContextualCreate('payment')} disabled={!activeCompany || !isPositiveMoney(activeAgg.due)}>
              <PaymentIcon fontSize="small" sx={{ mr: 1 }} /> {t('ledger.payment.record')}
            </MenuItem>
            <MenuItem onClick={() => openContextualCreate('checkin')}>
              <CheckInIcon fontSize="small" sx={{ mr: 1 }} /> {t('ledger.checkin.title')}
            </MenuItem>
            <MenuItem onClick={() => openContextualCreate('credit')} disabled={!activeCompany}>
              <CreditNoteIcon fontSize="small" sx={{ mr: 1 }} /> {t('ledger.menu.creditNote')}
            </MenuItem>
            <Divider sx={{ my: 0.5 }} />
            <MenuItem
              onClick={() => {
                setCreateMenuAnchor(null);
                setCompanyRegDialogOpen(true);
              }}
            >
              <BusinessIcon fontSize="small" sx={{ mr: 1 }} /> {t('ledger.registerCompany')}
            </MenuItem>
          </Menu>
        </Box>
      </Box>
      )}
      {error && (
        <Alert
          severity="error"
          sx={{ mb: 2 }}
          action={
            <Button color="inherit" size="small" onClick={loadData}>
              {t('common:state.retry')}
            </Button>
          }
        >
          {error}
        </Alert>
      )}
      {/* Slim stats strip: Billed / Collected / Outstanding / Overdue */}
      {showGlobalHeader && (
        <LedgerSummaryStrip
          summary={summary}
          ledgers={ledgers}
          companiesCount={companies.length}
          formatCurrency={formatCurrency}
          currencySymbol={currencySymbol}
        />
      )}
      {/* Two-pane workspace: company list (left) + detail pane (right) */}
      <Box
        sx={{
          display: 'grid',
          gridTemplateColumns: { xs: '1fr', md: '320px minmax(0, 1fr)', lg: '330px minmax(0, 1fr)' },
          gap: 2,
          alignItems: 'start',
        }}
      >
        {/* LEFT - COMPANY LIST PANE — on phone this is the master view: it is
            the only pane while no company is selected. */}
        {(!isPhone || !activeCompany) && (
          <CompanyListPane
            companies={companies}
            companyListRows={companyListRows}
            search={companyListSearch}
            onSearchChange={setCompanyListSearch}
            filter={companyListFilter}
            onFilterChange={setCompanyListFilter}
            dueCount={dueCount}
            clearCount={clearCount}
            selectedCompanyId={selectedCompanyId}
            onSelect={setSelectedCompanyId}
            onRegister={() => setCompanyRegDialogOpen(true)}
            formatCurrency={formatCurrency}
          />
        )}

        {/* RIGHT - DETAIL PANE — on phone it replaces the list once a company
            is selected (the in-pane button below returns to the list). */}
        {(!isPhone || activeCompany) && (
        <Card
          variant="outlined"
          sx={{
            overflow: 'hidden',
            display: 'flex',
            flexDirection: 'column',
            // Cap the pane height so the header/meter/tabs stay pinned and only
            // the per-tab body scrolls. Disabled below md where the layout stacks.
            maxHeight: { md: 'calc(100vh - 200px)' },
            minHeight: { md: 480 },
          }}
        >
          {!activeCompany ? (
            <Box sx={{ py: 10, px: 4, textAlign: 'center' }}>
              <Box
                sx={{
                  width: 60,
                  height: 60,
                  borderRadius: 2,
                  bgcolor: 'action.hover',
                  color: 'text.secondary',
                  display: 'grid',
                  placeItems: 'center',
                  mx: 'auto',
                  mb: 1.5,
                }}
              >
                <BusinessIcon sx={{ fontSize: 26 }} />
              </Box>
              <Typography sx={{ fontWeight: 600, fontSize: 16, color: 'text.primary', mb: 0.5 }}>
                {t('ledger.empty.pickCompany')}
              </Typography>
              <Typography
                variant="body2"
                sx={{
                  color: "text.secondary",
                  maxWidth: 320,
                  mx: 'auto'
                }}>
                {t('ledger.empty.pickCompanyHelp')}
              </Typography>
            </Box>
          ) : (
            <>
              {/* Phone master→detail: the list pane is unmounted while a
                  company is selected, so the detail pane carries its own
                  way back + quick company switcher + company actions. */}
              {isPhone && (
                <Box
                  sx={{
                    px: 1.5,
                    py: 0.75,
                    display: 'flex',
                    alignItems: 'center',
                    gap: 1,
                    borderBottom: '1px solid',
                    borderColor: 'divider',
                    position: 'sticky',
                    top: 0,
                    zIndex: 2,
                    bgcolor: 'background.paper',
                  }}
                >
                  <Button
                    size="small"
                    startIcon={<BackIcon fontSize="small" />}
                    onClick={() => setSelectedCompanyId(null)}
                    sx={{ minWidth: 0, minHeight: 40, px: 1, fontSize: 12, textTransform: 'none', flexShrink: 0 }}
                  >
                    {tNav('mobile.backToList')}
                  </Button>
                  {companies.length > 1 && (
                    <Select
                      size="small"
                      value={activeCompany.id}
                      onChange={(e) => setSelectedCompanyId(Number(e.target.value))}
                      aria-label={t('ledger.companies')}
                      sx={{ flex: 1, minWidth: 0, fontSize: 13 }}
                    >
                      {companies.map((c) => (
                        <MenuItem key={c.id} value={c.id}>
                          {c.company_name}
                        </MenuItem>
                      ))}
                    </Select>
                  )}
                  <ActionsMenu
                    actions={[
                      { id: 'entry', label: t('ledger.menu.newEntry'), icon: <AddIcon fontSize="small" />, onClick: () => openContextualCreate('entry') },
                      { id: 'payment', label: t('ledger.payment.record'), icon: <PaymentIcon fontSize="small" />, disabled: !isPositiveMoney(activeAgg.due), onClick: () => openContextualCreate('payment') },
                      { id: 'invoice', label: t('ledger.menu.generateInvoice'), icon: <InvoiceIcon fontSize="small" />, onClick: () => openContextualCreate('invoice') },
                      { id: 'checkin', label: t('ledger.checkin.title'), icon: <CheckInIcon fontSize="small" />, onClick: () => openContextualCreate('checkin') },
                      { id: 'credit', label: t('ledger.menu.creditNote'), icon: <CreditNoteIcon fontSize="small" />, onClick: () => openContextualCreate('credit') },
                      { id: 'edit', label: t('ledger.editCompany'), icon: <EditIcon fontSize="small" />, onClick: () => handleOpenEditCompany(activeCompany) },
                      { id: 'downloadPdf', label: t('common:actions.downloadPdf'), icon: <PictureAsPdfIcon fontSize="small" />, onClick: () => handleDownloadCompanyStatementPdf(activeCompany.company_name) },
                      { id: 'print', label: t('common:actions.print'), icon: <PrintIcon fontSize="small" />, onClick: () => handlePrintCompanyStatement(activeCompany.company_name) },
                      { id: 'delete', label: t('common:actions.delete'), icon: <DeleteIcon fontSize="small" />, destructive: true, onClick: () => handleOpenDeleteCompany(activeCompany) },
                    ]}
                  />
                </Box>
              )}

              {/* Company header */}
              <CompanyDetailHeader
                company={activeCompany}
                entryCount={activeAgg.count}
                hasActiveBookings={activeBookingsForCompany.length > 0}
                formatCurrency={formatCurrency}
                onPrintStatement={() => handlePrintCompanyStatement(activeCompany.company_name)}
                onDelete={() => handleOpenDeleteCompany(activeCompany)}
              />

              {/* Billed / Collected / Outstanding meter */}
              <CompanyBalanceMeter
                agg={activeAgg}
                currencySymbol={currencySymbol}
                formatCurrency={formatCurrency}
              />

              {/* Active guests row (if any) */}
              <ActiveGuestsRow
                bookings={activeBookingsForCompany}
                onCheckout={handleOpenCheckoutDialog}
              />

              {/* Tabs + per-tab primary action (v2) */}
              <Box
                sx={{
                  display: 'grid',
                  gridTemplateColumns: { xs: '1fr', sm: 'minmax(0, 1fr) auto' },
                  alignItems: 'center',
                  gap: { xs: 0.75, sm: 1.5 },
                  px: 2.5,
                  py: 0.75,
                  borderBottom: '1px solid',
                  borderColor: 'divider',
                }}
              >
                <Tabs
                  value={detailTab}
                  onChange={(_, v) => setDetailTab(v)}
                  sx={{
                    minWidth: 0,
                    minHeight: 40,
                    '& .MuiTab-root': {
                      minHeight: 40,
                      textTransform: 'none',
                      fontWeight: 600,
                      fontSize: 13,
                    },
                  }}
                >
                  <Tab
                    value="entries"
                    label={
                      <Box sx={{ display: 'inline-flex', alignItems: 'center', gap: 1 }}>
                        <span>{t('ledger.tabs.entries')}</span>
                        <Box
                          component="span"
                          sx={{
                            fontSize: 10.5,
                            fontWeight: 700,
                            px: 0.75,
                            py: 0.1,
                            borderRadius: '999px',
                            bgcolor: detailTab === 'entries'
                              ? (theme) => alpha(theme.palette.success.main, 0.18)
                              : 'action.selected',
                            color: detailTab === 'entries' ? 'success.main' : 'text.secondary',
                          }}
                        >
                          {activeAgg.count}
                        </Box>
                      </Box>
                    }
                  />
                  <Tab value="info" label={t('ledger.tabs.companyInfo')} />
                </Tabs>
                <Box
                  sx={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: { xs: 'flex-start', sm: 'flex-end' },
                    minHeight: 40,
                  }}
                >
                  {detailTab === 'entries' && (
                    <Button
                      size="small"
                      variant="contained"
                      color="success"
                      startIcon={<AddIcon fontSize="small" />}
                      onClick={() => {
                        if (!activeCompany) return;
                        prefillCreateForCompany(activeCompany);
                        openCreateLedgerDialog();
                      }}
                      disabled={!activeCompany}
                      sx={{
                        height: 34,
                        minHeight: 34,
                        px: 1.5,
                        py: 0,
                        whiteSpace: 'nowrap',
                        flexShrink: 0,
                      }}
                    >
                      {t('ledger.newEntry')}
                    </Button>
                  )}
                  {detailTab === 'info' && (
                    <Button
                      size="small"
                      variant="contained"
                      color="success"
                      startIcon={<EditIcon fontSize="small" />}
                      onClick={() => activeCompany && handleOpenEditCompany(activeCompany)}
                      disabled={!activeCompany}
                      sx={{
                        height: 34,
                        minHeight: 34,
                        px: 1.5,
                        py: 0,
                        whiteSpace: 'nowrap',
                        flexShrink: 0,
                      }}
                    >
                      {t('ledger.editCompany')}
                    </Button>
                  )}
                </Box>
              </Box>

              {/* Scrollable tab body keeps header/meter/tabs pinned above */}
              <Box sx={{ flex: 1, minHeight: 0, overflow: 'auto' }}>
              {detailTab === 'entries' && (
                <LedgerEntriesTab
                  search={entriesSearch}
                  onSearchChange={setEntriesSearch}
                  statusFilter={entriesStatusFilter}
                  onStatusFilterChange={handleEntriesStatusFilterChange}
                  loading={activeCompanyEntriesLoading}
                  entries={activeCompanyEntries}
                  entryCount={activeAgg.count}
                  payments={activeCompanyPayments}
                  total={activeCompanyEntriesTotal}
                  page={entriesPage}
                  onPageChange={setEntriesPage}
                  pageSize={entriesPageSize}
                  onPageSizeChange={(size) => { setEntriesPageSize(size); setEntriesPage(0); }}
                  sorting={entriesSorting}
                  onSortingChange={setEntriesSorting}
                  defaultSorting={DEFAULT_LEDGER_SORT}
                  loadingInvoice={loadingLedgerInvoice}
                  onRecordPayment={handleOpenPaymentDialog}
                  onViewInvoice={handleViewLedgerInvoice}
                  onEdit={handleEditLedger}
                  onPrintReceipt={handlePrintSingleReceipt}
                  onDownloadReceiptPdf={handleDownloadSingleReceiptPdf}
                  onVoid={handleVoidLedger}
                  formatCurrency={formatCurrency}
                />
              )}

              {detailTab === 'info' && (
                <CompanyInfoTab
                  company={activeCompany}
                  dueAmount={activeAgg.due}
                  formatCurrency={formatCurrency}
                  onEdit={() => handleOpenEditCompany(activeCompany)}
                />
              )}
              </Box>
            </>
          )}
        </Card>
        )}
      </Box>
      {/* Create Ledger Dialog */}
      <CreateLedgerDialog
        open={createDialogOpen}
        onClose={() => setCreateDialogOpen(false)}
        createFormData={createFormData}
        setCreateFormData={setCreateFormData}
        selectedCompany={selectedCompany}
        onCompanyChange={handleCreateCompanyChange}
        selectedCreateRoom={selectedCreateRoom}
        companyOptions={companyOptions}
        ledgerRooms={ledgerRooms}
        loadingLedgerRooms={loadingLedgerRooms}
        loadLedgerRooms={loadLedgerRooms}
        creating={creating}
        onSubmit={() => handleCreateLedger()}
        onCancel={() => { setCreateDialogOpen(false); resetCreateForm(); }}
        currencySymbol={currencySymbol}
      />
      {/* Possible Duplicate Ledger Dialog */}
      <DuplicateLedgerDialog
        open={duplicateDialogOpen}
        onClose={() => setDuplicateDialogOpen(false)}
        duplicate={possibleDuplicateLedger}
        creating={creating}
        onViewExisting={() => {
          if (possibleDuplicateLedger) {
            setSelectedCompanyId(activeCompany?.id || selectedCompanyId);
            setEntriesSearch(possibleDuplicateLedger.invoice_number || possibleDuplicateLedger.description);
          }
          setDuplicateDialogOpen(false);
        }}
        onCreateAnyway={() => handleCreateLedger(true)}
        formatCurrency={formatCurrency}
      />
      {/* Edit Ledger Dialog */}
      <EditLedgerDialog
        open={editDialogOpen}
        onClose={() => { setEditDialogOpen(false); setEditBookingRoomRate(''); }}
        editingLedger={editingLedger}
        editFormData={editFormData}
        setEditFormData={setEditFormData}
        bookingRoomRate={editBookingRoomRate}
        setBookingRoomRate={setEditBookingRoomRate}
        loadingBookingRoomRate={loadingEditBookingRoomRate}
        updating={updating}
        onUpdate={handleUpdateLedger}
        currencySymbol={currencySymbol}
      />
      {/* Void Ledger Dialog */}
      <VoidLedgerDialog
        open={voidDialogOpen}
        onClose={() => setVoidDialogOpen(false)}
        voidingLedger={voidingLedger}
        voidReason={voidReason}
        onVoidReasonChange={setVoidReason}
        voiding={voiding}
        onConfirm={handleConfirmVoidLedger}
        formatCurrency={formatCurrency}
      />
      {/* Payment Dialog — per-entry scope */}
      <RecordPaymentDialog
        mode="entry"
        open={paymentDialogOpen}
        onClose={() => setPaymentDialogOpen(false)}
        paymentTab={paymentTab}
        setPaymentTab={setPaymentTab}
        paymentFormData={paymentFormData}
        setPaymentFormData={setPaymentFormData}
        paymentLedger={paymentLedger}
        paymentHistory={paymentHistory}
        editingPaymentId={editingPaymentId}
        setEditingPaymentId={setEditingPaymentId}
        editingPaymentDate={editingPaymentDate}
        setEditingPaymentDate={setEditingPaymentDate}
        savingPaymentDate={savingPaymentDate}
        processingPayment={processingPayment}
        onRecordPayment={handleRecordPayment}
        onSavePaymentDate={handleSavePaymentDate}
        onDeletePayment={handleDeletePayment}
        currencySymbol={currencySymbol}
        formatCurrency={formatCurrency}
        getLedgerBalanceDue={getLedgerBalanceDue}
      />
      {/* Company Check-In Dialog */}
      <CompanyCheckInDialog
        open={checkInDialogOpen}
        onClose={closeCheckInDialog}
        checkInCompany={checkInCompany}
        onCompanyChange={handleCheckInCompanyChange}
        isCreatingNewCheckInGuest={isCreatingNewCheckInGuest}
        setIsCreatingNewCheckInGuest={setIsCreatingNewCheckInGuest}
        checkInGuest={checkInGuest}
        setCheckInGuest={setCheckInGuest}
        newCheckInGuestForm={newCheckInGuestForm}
        setNewCheckInGuestForm={setNewCheckInGuestForm}
        checkInDate={checkInDate}
        onCheckInDateChange={handleCheckInDateChange}
        checkOutDate={checkOutDate}
        onCheckOutDateChange={handleCheckOutDateChange}
        checkInRoom={checkInRoom}
        setCheckInRoom={setCheckInRoom}
        customRoomRate={checkInRoomRate}
        setCustomRoomRate={setCheckInRoomRate}
        companies={companies}
        guests={guests}
        availableRooms={availableRooms}
        companyBookings={companyBookings}
        processingCheckIn={processingCheckIn}
        onSubmit={handleCompanyCheckIn}
        currencySymbol={currencySymbol}
        formatCurrency={formatCurrency}
      />
      {/* Checkout Invoice Modal */}
      {/* Shared checkout + read-only receipt modals */}
      <CheckoutInvoiceModals
        flow={checkoutFlow}
        onReceiptPaymentsChanged={() => { void loadData(); }}
      />
      {/* Company Registration Dialog */}
      <CompanyFormDialog
        open={companyRegDialogOpen}
        onClose={() => { setCompanyRegDialogOpen(false); resetCompanyRegForm(); setCompanyRegPrefillCreate(false); }}
        onCancel={() => { setCompanyRegDialogOpen(false); resetCompanyRegForm(); }}
        mode="create"
        form={companyRegForm}
        setForm={setCompanyRegForm}
        submitting={creatingCompany}
        currencySymbol={currencySymbol}
        onSubmit={handleRegisterCompany}
      />
      {/* Edit Company Dialog */}
      <CompanyFormDialog
        open={companyEditDialogOpen}
        onClose={() => { setCompanyEditDialogOpen(false); resetCompanyEditForm(); }}
        onCancel={() => { setCompanyEditDialogOpen(false); resetCompanyEditForm(); }}
        mode="edit"
        form={companyEditForm}
        setForm={setCompanyEditForm}
        submitting={updatingCompany}
        currencySymbol={currencySymbol}
        onSubmit={handleUpdateCompany}
      />
      {/* Delete Company Confirmation Dialog */}
      <DeleteCompanyDialog
        open={companyDeleteDialogOpen}
        onClose={() => { setCompanyDeleteDialogOpen(false); setDeletingCompanyData(null); }}
        company={deletingCompanyData}
        deleting={deletingCompany}
        onConfirm={handleDeleteCompany}
      />
      {/* Record Payment Dialog — company scope */}
      <RecordPaymentDialog
        mode="company"
        open={companyPaymentDialogOpen}
        onClose={() => { setCompanyPaymentDialogOpen(false); resetCompanyPaymentForm(); }}
        companyPaymentForm={companyPaymentForm}
        setCompanyPaymentForm={setCompanyPaymentForm}
        selectedLedgersForPayment={selectedLedgersForPayment}
        setSelectedLedgersForPayment={setSelectedLedgersForPayment}
        paymentCompany={paymentCompany}
        paymentCompanyLedgers={paymentCompanyLedgers}
        ledgers={ledgers}
        processingCompanyPayment={processingCompanyPayment}
        onSubmit={handleRecordCompanyPayment}
        currencySymbol={currencySymbol}
        formatCurrency={formatCurrency}
      />
      {/* Company Invoice Dialog */}
      <CompanyInvoiceDialog
        open={companyInvoiceDialogOpen}
        onClose={() => { setCompanyInvoiceDialogOpen(false); resetCompanyInvoiceForm(); }}
        showInvoicePreview={showInvoicePreview}
        onPreview={handlePreviewInvoice}
        onBackToEdit={() => setShowInvoicePreview(false)}
        invoiceNumber={invoiceNumber}
        setInvoiceNumber={setInvoiceNumber}
        invoiceDate={invoiceDate}
        setInvoiceDate={setInvoiceDate}
        invoiceDueDate={invoiceDueDate}
        setInvoiceDueDate={setInvoiceDueDate}
        invoiceNotes={invoiceNotes}
        setInvoiceNotes={setInvoiceNotes}
        invoiceListFilter={invoiceListFilter}
        setInvoiceListFilter={setInvoiceListFilter}
        selectedInvoiceLedgers={selectedInvoiceLedgers}
        onToggleLedgerSelection={handleToggleLedgerSelection}
        onSelectAllEligible={handleSelectAllEligibleLedgers}
        invoiceCompany={invoiceCompany}
        invoiceLedgerEntries={invoiceLedgerEntries}
        visibleInvoiceLedgerEntries={visibleInvoiceLedgerEntries}
        invoiceFilterCounts={invoiceFilterCounts}
        eligibleInvoiceCount={eligibleInvoiceCount}
        hotelSettings={hotelSettings}
        isInvoiceEligible={isInvoiceEligible}
        getSelectedInvoiceLedgers={getSelectedInvoiceLedgers}
        getSelectedLedgerTotal={getSelectedLedgerTotal}
        getSelectedLedgerPaidTotal={getSelectedLedgerPaidTotal}
        getSelectedLedgerBalanceDue={getSelectedLedgerBalanceDue}
        onPrint={handlePrintCompanyInvoice}
        onDownload={handleDownloadCompanyInvoice}
        formatCurrency={formatCurrency}
      />
      {/* Credit Note Dialog — posts to the backend reversal endpoint */}
      <CreditNoteDialog
        open={creditNoteDialogOpen}
        onClose={() => setCreditNoteDialogOpen(false)}
        activeCompany={activeCompany}
        reversibleEntries={activeCompanyAllEntries.filter(l => !isVoidedLedger(l) && !l.is_reversal)}
        creditNoteLedgerId={creditNoteLedgerId}
        setCreditNoteLedgerId={setCreditNoteLedgerId}
        creditNoteReason={creditNoteReason}
        setCreditNoteReason={setCreditNoteReason}
        creditNoteNotes={creditNoteNotes}
        setCreditNoteNotes={setCreditNoteNotes}
        processingCreditNote={processingCreditNote}
        onSubmit={handleSubmitCreditNote}
        formatCurrency={formatCurrency}
      />
    </Box>
  );
};

export default CustomerLedgerPage;
