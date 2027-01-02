// Authentication and User type definitions
import type { RouteAccessPolicy } from './rbac.types';

export interface User {
  id: string;
  username: string;
  email: string;
  full_name?: string;
  phone?: string | null;
  is_active: boolean;
  is_locked?: boolean;
  is_verified?: boolean;
  is_super_admin?: boolean;
  last_login_at?: string | null;
  created_at: string;
  updated_at: string;
}

export interface AuthResponse {
  access_token: string;
  // refresh_token is intentionally omitted: it is delivered via an HttpOnly
  // cookie, not the JSON body, and is never readable by JS.
  user: User;
  roles: string[];
  permissions: string[];
  route_policies: RouteAccessPolicy[];
  is_first_login: boolean;
  // Present only when the login consumed a 2FA recovery code: how many remain
  // afterwards, so the client can prompt the user to regenerate them.
  recovery_codes_remaining?: number;
  // Present on Google guest sign-in (and mirrored by password login): whether
  // the account still needs first_name/last_name/phone collected.
  profile_complete?: boolean;
  missing_profile_fields?: string[];
}

export interface AccessSnapshot {
  roles: string[];
  permissions: string[];
  route_policies: RouteAccessPolicy[];
}

export interface UserProfile {
  id: number;
  username: string;
  email: string;
  email_configured: boolean;
  is_verified: boolean;
  user_type?: 'staff' | 'guest';
  full_name?: string;
  phone?: string;
  avatar_url?: string;
  created_at: string;
  updated_at: string;
  last_login_at?: string;
  // Present for guest accounts completing their profile after Google sign-in.
  profile_complete?: boolean;
  missing_profile_fields?: string[];
}

export interface UserProfileUpdate {
  full_name?: string;
  email?: string;
  phone?: string;
  avatar_url?: string;
  current_password?: string;
  totp_code?: string;
}

export interface PasskeyDeleteInput {
  password?: string;
  totp_code?: string;
}

export interface PasswordUpdate {
  current_password: string;
  new_password: string;
  totp_code?: string;
}

export interface PasskeyInfo {
  id: string;
  credential_id: string;
  device_name?: string;
  created_at: string;
  last_used_at?: string;
}

export interface PasskeyUpdateInput {
  device_name: string;
}

export interface UserSessionInfo {
  id: string;
  user_agent?: string;
  ip_address?: string;
  created_at: string;
  last_used_at?: string;
  expires_at: string;
  is_current: boolean;
  /**
   * Approximate place, derived server-side from the timezone the browser
   * reported at sign-in ("Asia/Kuala_Lumpur" -> "Kuala Lumpur"). NOT an IP
   * geolocation. Absent for sessions minted before the field existed, and for
   * zones that name no place (UTC, Etc/GMT+8) — present it as approximate.
   */
  location?: string | null;
  /** The raw IANA zone behind `location`. */
  timezone?: string | null;
}

// 2FA Types
export interface TwoFactorSetupRequest {
  password: string;
}

export interface TwoFactorSetupResponse {
  secret: string;
  qr_code_url: string;
  challenge_code: string;
}

// Backup codes exist only in the enable response: setup does not persist any,
// so surfacing codes before enable would hand the user a dead set.
export interface TwoFactorEnableResponse {
  message: string;
  backup_codes: string[];
}

export interface TwoFactorEnableRequest {
  code: string;
  password: string;
  // Single-use challenge from TwoFactorSetupResponse; expires 10 minutes after setup.
  challenge_code: string;
}

export interface TwoFactorDisableRequest {
  code: string;
  password?: string;
}

export interface TwoFactorVerifyRequest {
  code: string;
}

export interface TwoFactorStatusResponse {
  enabled: boolean;
  backup_codes_remaining: number;
}

export interface LoginWithTwoFactorRequest {
  username: string;
  password: string;
  code: string;
}

export interface RegenerateBackupCodesRequest {
  code: string;
}
