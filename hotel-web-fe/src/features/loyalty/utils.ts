/**
 * Pure loyalty math and formatting helpers extracted from LoyaltyDashboard
 * so they can be unit-tested without rendering the component.
 */

import { formatStatusLabel } from '../../utils/formatters';
import { formatNumber as formatLocaleNumber } from '../../i18n/format';
import { formatHotelDate } from '../../utils/date';
import { t } from '../../i18n';

export interface UserLoyaltyMembership {
  id: number;
  membership_number: string;
  points_balance: number;
  lifetime_points: number;
  tier_level: number;
  tier_name: string;
  status: string;
  enrolled_date: string;
  next_tier?: {
    tier_level: number;
    tier_name: string;
    minimum_points: number;
    points_multiplier: number;
  };
  current_tier_benefits: string[];
  points_to_next_tier?: number;
  recent_transactions: Array<{
    id: string;
    transaction_type: string;
    points_amount: number;
    balance_after: number;
    description?: string;
    created_at: string;
  }>;
}

export const TIER_CONFIG: Record<number, {
  name: string;
  /** `loyalty:tiers.<level>` — localized display name; `name` is the English fallback. */
  nameKey: string;
  color: string;
  lightColor: string;
  gradient: string;
  icon: string;
  bgColor: string;
}> = {
  1: {
    name: 'Bronze',
    nameKey: 'tiers.1',
    color: '#CD8B4A',
    lightColor: '#8A531E',
    gradient: 'color-mix(in srgb, #CD8B4A 16%, var(--hotel-surface-raised))',
    icon: '🥉',
    bgColor: 'color-mix(in srgb, #CD8B4A 12%, transparent)',
  },
  2: {
    name: 'Silver',
    nameKey: 'tiers.2',
    color: '#B9BEC7',
    lightColor: '#4B525E',
    gradient: 'color-mix(in srgb, #B9BEC7 16%, var(--hotel-surface-raised))',
    icon: '🥈',
    bgColor: 'color-mix(in srgb, #B9BEC7 12%, transparent)',
  },
  3: {
    name: 'Gold',
    nameKey: 'tiers.3',
    color: '#E3BC55',
    lightColor: '#7D5C0D',
    gradient: 'color-mix(in srgb, #E3BC55 16%, var(--hotel-surface-raised))',
    icon: '🥇',
    bgColor: 'color-mix(in srgb, #E3BC55 12%, transparent)',
  },
  4: {
    name: 'Platinum',
    nameKey: 'tiers.4',
    color: '#D8DCE4',
    lightColor: '#475061',
    gradient: 'color-mix(in srgb, #D8DCE4 14%, var(--hotel-surface-raised))',
    icon: '💎',
    bgColor: 'color-mix(in srgb, #D8DCE4 12%, transparent)',
  },
};

export const getTierConfig = (tierLevel: number, mode: 'light' | 'dark' = 'dark') => {
  const entry = TIER_CONFIG[tierLevel] || TIER_CONFIG[1];
  const color = mode === 'light' ? entry.lightColor : entry.color;
  return {
    ...entry,
    color,
    gradient: `color-mix(in srgb, ${color} 14%, var(--hotel-surface-raised))`,
    bgColor: `color-mix(in srgb, ${color} 12%, transparent)`,
  };
};

/** Minimum lifetime points historically required for each tier level. */
const TIER_MINIMUM_POINTS: Record<number, number> = {
  1: 0,
  2: 1000,
  3: 5000,
};

/**
 * Percentage (0–100) of the journey from the member's current tier floor to
 * their next tier's threshold. Top-tier members (no next_tier) are done: 100.
 */
export function getTierProgress(membership: Pick<UserLoyaltyMembership, 'lifetime_points' | 'tier_level' | 'next_tier'> | null): number {
  if (!membership || !membership.next_tier) return 100;

  const currentPoints = membership.lifetime_points;
  const nextTierPoints = membership.next_tier.minimum_points;
  const currentTierMin = membership.tier_level === 1 ? 0 :
    (membership.tier_level === 2 ? 1000 :
     membership.tier_level === 3 ? 5000 : 10000);

  if (nextTierPoints <= currentTierMin) return 100;

  const progress = ((currentPoints - currentTierMin) / (nextTierPoints - currentTierMin)) * 100;
  return Math.min(Math.max(progress, 0), 100);
}

export function canRedeem(
  reward: { points_cost: number; minimum_tier_level?: number },
  membership: Pick<UserLoyaltyMembership, 'points_balance' | 'tier_level'>,
): boolean {
  return membership.points_balance >= reward.points_cost &&
    membership.tier_level >= (reward.minimum_tier_level ?? 1);
}

export function isTierLocked(
  reward: { minimum_tier_level?: number },
  membership: Pick<UserLoyaltyMembership, 'tier_level'>,
): boolean {
  return membership.tier_level < (reward.minimum_tier_level ?? 1);
}

/** Localized reward-category label (`loyalty:categories.*`); an unmapped or
 *  custom category falls back to the humanized raw value. */
export function formatCategoryLabel(category: string): string {
  const translated = t(`loyalty:categories.${category}`);
  // The engine renders the last key segment — the raw value — on a miss.
  return translated === category ? formatStatusLabel(category) : translated;
}

/** Locale-aware number formatting (delegates to `src/i18n/format`). */
export const formatNumber = (num: number) => formatLocaleNumber(num);

/** Locale-aware short date ('Jul 26, 2026') in the interface language. */
export const formatDate = (dateString: string) => formatHotelDate(dateString, '');
