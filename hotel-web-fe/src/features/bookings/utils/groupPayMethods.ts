import { getHotelSettings } from '../../../utils/hotelSettings';
import { paymentMethodsMatch } from './settlementLock';

/** Card tenders group pay must always offer, even if hotel settings omit them. */
export const REQUIRED_GROUP_PAY_CARD_METHODS = ['Debit Card', 'Credit Card'] as const;

/**
 * Desk methods for the group Take payment dialog: the same list as single-room
 * Record Payment (`hotel settings payment_methods`), with Debit Card and
 * Credit Card always present and stored under those exact labels.
 */
export function getGroupPayMethods(
  configured: readonly string[] = getHotelSettings().payment_methods,
): string[] {
  const methods = configured.map((method) => method.trim()).filter(Boolean);
  insertUnique(methods, 'Debit Card', ['Master Card', 'Visa Card', 'Cash']);
  insertUnique(methods, 'Credit Card', ['Debit Card', 'Master Card', 'Visa Card']);
  return methods;
}

/** Default selection: Cash when the hotel offers it, otherwise the first method. */
export function defaultGroupPayMethod(
  methods: readonly string[] = getGroupPayMethods(),
): string {
  return methods.find((method) => paymentMethodsMatch(method, 'Cash')) ?? methods[0] ?? 'Cash';
}

function insertUnique(methods: string[], required: string, after: readonly string[]): void {
  if (methods.some((method) => paymentMethodsMatch(method, required))) return;
  for (const anchor of after) {
    const index = methods.findIndex((method) => paymentMethodsMatch(method, anchor));
    if (index >= 0) {
      methods.splice(index + 1, 0, required);
      return;
    }
  }
  methods.push(required);
}
