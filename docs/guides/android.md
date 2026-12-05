# Android Staff Application Guide (`hotel-android`)

Canonical guide for the native Android staff application (`com.hotelapp.staff`), covering architecture, security/RBAC enforcement, offline sync, native Android integrations, build variants, testing, and CI.

## 1. Overview & Stack

| Layer | Technology |
|---|---|
| Language & Build | Kotlin `2.4.21`, AGP `9.5.3`, Gradle `9.6.0`, Java 17 toolchain |
| Android SDK | `minSdk 26`, `targetSdk 36`, `compileSdk 37.1`, version `0.4.0` (env-overridable via `ANDROID_VERSION_{CODE,NAME}`) |
| UI | Jetpack Compose (`composeBom 2025.10.00`), Material 3 + `material3-window-size-class` (adaptive `NavigationBar` / `NavigationRail`), Core SplashScreen, edge-to-edge display |
| Networking & Serialization | OkHttp `4.12.0`, Retrofit `2.11.0`, `kotlinx-serialization-json` `1.9.0`, OkHttp WebSocket client |
| Security & Auth | Android Keystore (`EncryptedCookieJar` / `AndroidKeystoreCipher`), AndroidX Biometric (`1.1.0`), Credential Manager + Play Services Auth (`1.5.0`) |
| Persistence & Background Work | DataStore Preferences (`1.1.7`), native Android SQLite (`HotelLocalDatabase`), WorkManager (`2.10.1`) |
| Native Surfaces | Jetpack Glance AppWidget (`1.1.1`), `PrintManager` folio printing, ProfileInstaller (`1.4.1`) |
| Tests | JUnit 4, `kotlinx-coroutines-test`, OkHttp `MockWebServer`, plus `LiveBackendE2eTest` |

---

## 2. Package Architecture

```text
hotel-android/app/src/main/java/com/hotelapp/staff/
  HotelStaffApp.kt      Application entrypoint + manual AppContainer dependency graph
  MainActivity.kt       Single-activity Compose host, splash screen, biometric cold-lock gate, deep links
  core/
    auth/               SessionManager, StaffSession RBAC helpers, StaffCredentialHelper (Credential Manager)
    config/             ServerConfigStore (DataStore), ServerUrlNormalizer
    design/             HotelStaffTheme (dark/light/dynamic colors), typography, spacing tokens, common M3 UI
    format/             DateFormatter, MoneyFormatter, StatusFormatter (aligned with backend status enums)
    network/            NetworkFactory, TokenAuthenticator, EncryptedCookieJar, BaseUrlInterceptor, RealtimeSocketClient, NetworkMonitor, FlexibleDecimalSerializer
    notifications/      StaffNotificationManager (permission-filtered OS notification channels & alerts)
    print/              FolioPrinter (Android PrintManager PDF/print adapter)
    storage/            HotelLocalDatabase (SQLite cache for offline reads + pending mutation queue)
    sync/               OfflineOpsCoordinator, SyncPendingMutationsWorker (WorkManager)
    ui/                 Shared Compose UI scaffolding & offline/error banners
  data/
    api/                14 Retrofit interfaces (Auth, Passkey, Settings, Bookings, Rooms, Housekeeping, Maintenance, Guests, Notifications, Search, Payments, Ekyc, Operations, Support)
    dto/                kotlinx.serialization DTOs matching backend JSON contracts
    repository/         13 Repository interfaces & Default implementations
  feature/              15 feature modules (auth, bookings, dashboard, ekyc, guests, housekeeping, maintenance, more, nightaudit, notifications, payments, rooms, search, server, support)
  navigation/           AppDestination, DeepLinkRouter, HotelNavHost
  widget/               HotelOpsWidget, HotelOpsWidgetReceiver, OpsWidgetSnapshot, WidgetRefreshWorker
```

---

## 3. Security, Authentication & RBAC Enforcement

- **Staff-only login guard**: `AuthRepository` inspects `user_type` and role permissions on password login, passkey login, and cold session restore (`isGuestOnlyAccount`). Guest-only accounts are immediately signed out, cookies wiped, and rejected with an explicit staff-only error.
- **Token & cookie storage**: JWT access tokens remain in memory (`SessionManager`); refresh cookies are AES-GCM encrypted via Android Keystore (`AndroidKeystoreCipher`) inside `FileCookieStorage` (`EncryptedCookieJar`). `TokenAuthenticator` coordinates single-flight `/api/auth/refresh` retries on `401`.
- **Biometrics, 2FA & Passkeys**:
  - Cold-launch `BiometricPrompt` lock only engages during `Checking -> Authenticated` session restoration (never re-locking immediately after fresh sign-in or toggling the setting) and defers deep links until unlocked.
  - Supports TOTP 2FA verification, backup-code submission, and Android Credential Manager password save/autofill + WebAuthn passkeys (`PasskeyApi`).
- **Transport security & release signing**: `debug` enables cleartext (`http://10.0.2.2:3030` emulator default + configurable server URL); `release` sets `ALLOW_CLEARTEXT=false`, points to `https://saliminn.my`, enables R8 minification & resource shrinking, and attaches `signingConfigs.release` when `ANDROID_KEYSTORE_PATH`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, and `ANDROID_KEY_PASSWORD` are set (`versionCode`/`versionName` via `ANDROID_VERSION_CODE`/`ANDROID_VERSION_NAME`).
- **RBAC parity across all surfaces**:
  - `StaffSession` mirrors backend `<resource>:<action>` (`:manage` implies all actions).
  - Top-level tabs, `More` destinations, TopAppBar Search button, OS notifications, deep links (`DeepLinkRouter.canAccess`), search scopes (`SearchViewModel`), cross-screen links (Rooms → Bookings, Guests → Bookings, Payments → Bookings), eKYC `reasonCodes()` (`ekyc:review`), and check-in payment collection (`payments:create`) are strictly gated.

---

## 4. Operational Features & Native Capabilities

- **Dashboard**: Arrival/departure/in-house operational overview, permission-gated urgent pending payment banner, and Night Audit preview (`GET /api/night-audit/preview?date=YYYY-MM-DD`).
- **Bookings & Group Bookings**: Paged booking list/filters, walk-in/staff single & multi-room (2–5 room) group booking creation (`POST /api/bookings/group`), Group Booking detail card with room-to-room navigation and permission-gated bulk Check In All / Check Out All / Cancel All, folio/extra-bed/payment recording (`duitnow`, `online_banking`, card, cash), check-in/out/void flows, and native folio printing via Android `PrintManager`.
- **Support Inbox**: Queue & status filters, KPI metrics strip, message/event thread modal sheet (`SupportConversationSheet`), agent assignment (`support:assign`), resolve/escalate/close/reopen workflows, `expected_version` optimistic concurrency with automatic HTTP `409` reload + conflict banner, and `hotelstaff://support` notification deep links.
- **Night Audit**: Daily audit preview card with date navigation, `night_audit:execute`-gated Run Night Audit dialog, audit run history, and detail modal showing journal debit/credit sections and posted bookings (`NightAuditRoute`, `hotelstaff://night-audit`).
- **Rooms, Housekeeping & Maintenance**: Live occupancy board, room status transitions with offline cache banners when disconnected, task creation with inline error surfacing, and maintenance ticket management.
- **eKYC & Payment Approvals**: Filterable eKYC review queue (`pending_manual_review`, `submitted`, `in_review`, `additional_information_required`, `escalated`, `approved`, `rejected`) with claim/approve/reject/resubmit/escalate reason validation, plus bank-transfer claim approval/rejection (`pending`, `pending_payment`, `pending_confirmation`).
- **Guests & Global Search**: Guest directory & profile lookup, plus multi-scope global search with local history (`SearchRepository`).
- **Realtime & Offline Resilience**:
  - `RealtimeSocketClient` subscribes to `/api/updates/socket` using `Sec-WebSocket-Protocol` (`hotel-updates`), reconnecting automatically when `NetworkMonitor` regains connectivity.
  - Read caches and offline mutations persist in SQLite (`HotelLocalDatabase`) and drain in the background via `SyncPendingMutationsWorker`.
- **Glance Widget**: `HotelOpsWidget` displays operational metrics on the Android home screen and refreshes periodically via `WidgetRefreshWorker`.

---

## 5. Build, Verification & CI

```bash
cd hotel-android

# Unit tests (MockWebServer & ViewModel/Auth/Formatter/Router unit suite; 118 offline tests across 35 suites, 2 live-backend E2E skip without env)
./gradlew testDebugUnitTest --console=plain

# Android Lint + Debug & R8-minified Release APK + Play Store AAB builds
./gradlew lintDebug assembleDebug assembleRelease bundleRelease --console=plain
```

### Live Backend E2E Suite

`LiveBackendE2eTest` (2 tests) exercises guest rejection, all 12 seeded staff roles, 2FA recovery, Night Audit, Search, Bookings, Rooms + WebSocket, Housekeeping, Maintenance, Guest CRM, Payments, and eKYC claim/approve against a running PostgreSQL 19 + `hotel-app-be` server when configured:

```bash
HOTEL_E2E_BASE_URL=http://127.0.0.1:13039 \
  ./gradlew testDebugUnitTest --tests "com.hotelapp.staff.e2e.LiveBackendE2eTest" --rerun-tasks --console=plain
```

### GitHub Actions CI

[`.github/workflows/android-ci.yml`](../../.github/workflows/android-ci.yml) triggers on `main`/`master` pushes & PRs touching `hotel-android/**` or the workflow itself and runs JDK 17 + Gradle `./gradlew testDebugUnitTest lintDebug assembleDebug assembleRelease bundleRelease --no-daemon --console=plain`.
