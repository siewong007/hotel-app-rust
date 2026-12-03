import { describe, expect, it } from 'vitest';
import { defaultGroupPayMethod, getGroupPayMethods } from './groupPayMethods';

describe('getGroupPayMethods', () => {
  it('keeps the hotel Record Payment list and always includes Debit Card and Credit Card', () => {
    expect(getGroupPayMethods([
      'Cash',
      'Visa Card',
      'Master Card',
      'Debit Card',
      'Sarawak Pay',
      'Bank Transfer',
    ])).toEqual([
      'Cash',
      'Visa Card',
      'Master Card',
      'Debit Card',
      'Credit Card',
      'Sarawak Pay',
      'Bank Transfer',
    ]);
  });

  it('does not duplicate card methods that are already configured under another casing', () => {
    expect(getGroupPayMethods(['cash', 'debit card', 'credit card'])).toEqual([
      'cash',
      'debit card',
      'credit card',
    ]);
  });

  it('adds both card tenders when the hotel list has neither', () => {
    expect(getGroupPayMethods(['Cash', 'Bank Transfer'])).toEqual([
      'Cash',
      'Debit Card',
      'Credit Card',
      'Bank Transfer',
    ]);
  });

  it('defaults to the Cash label from the resolved list', () => {
    expect(defaultGroupPayMethod(['Visa Card', 'Cash', 'Debit Card'])).toBe('Cash');
    expect(defaultGroupPayMethod(['Debit Card', 'Credit Card'])).toBe('Debit Card');
  });
});
