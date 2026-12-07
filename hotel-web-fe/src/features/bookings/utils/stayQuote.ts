import { divideMoney, isPositiveMoney, multiplyMoney, subtractMoney, sumMoney } from '../../../utils/money';
import { calculateStayQuoteWasm, type WasmStayQuoteOutput } from '../../../wasm/pricingClient';

const roundCents = (value: number): number =>
  Math.round((value + Number.EPSILON) * 100) / 100;

export interface StayQuoteParams {
  checkInDate: string;
  checkOutDate: string;
  roomNightlyRates?: number[];
  customRatePerNight?: number | null;
  roomCount?: number | null;
  isHourly: boolean;
  serviceTaxRate: number;
  tourismTaxRate: number;
  isTourist: boolean;
  isComplimentary?: boolean;
  extraBedCharge?: number;
  discountAmount?: number;
  depositPaid?: boolean;
  depositAmount?: number;
  amountPaid?: number;
  nightlyServiceTaxRates?: number[];
  nightlyTourismTaxRates?: number[];
}

export type StayQuoteResult = WasmStayQuoteOutput;

const parseLocalMiddayDays = (ymd: string): number | null => {
  const datePart = ymd.split('T')[0];
  const parts = datePart.split('-');
  if (parts.length !== 3) return null;
  const y = Number(parts[0]);
  const m = Number(parts[1]);
  const d = Number(parts[2]);
  if (!Number.isInteger(y) || !Number.isInteger(m) || !Number.isInteger(d)) return null;
  return Math.floor(Date.UTC(y, m - 1, d) / 86_400_000);
};

const calculateStayQuoteJsFallback = (params: StayQuoteParams): StayQuoteResult => {
  const inDays = parseLocalMiddayDays(params.checkInDate);
  const outDays = parseLocalMiddayDays(params.checkOutDate);
  const rawNights = inDays !== null && outDays !== null ? outDays - inDays : 1;
  const nights = params.isHourly || rawNights <= 0 ? 1 : rawNights;
  const isComplimentary = Boolean(params.isComplimentary);
  const billableNights = isComplimentary ? 0 : nights;
  const rates = params.roomNightlyRates ?? [];
  const inferredRooms = Math.max(1, rates.length);
  const roomCount = Math.max(1, params.roomCount ?? inferredRooms);

  const nightlyRoomTotal =
    params.customRatePerNight !== undefined && params.customRatePerNight !== null
      ? multiplyMoney(Math.max(0, params.customRatePerNight), roomCount)
      : sumMoney(rates.map((r) => Math.max(0, r)));

  const roomSubtotal = isComplimentary ? 0 : multiplyMoney(nightlyRoomTotal, billableNights);
  const rawDiscount = Math.max(0, params.discountAmount ?? 0);
  const discountAmount = roundCents(Math.min(rawDiscount, roomSubtotal));
  const netRoom = Math.max(0, subtractMoney(roomSubtotal, discountAmount));

  const billableNightIndices = Math.max(0, billableNights);
  const tourismTax =
    params.isTourist && !isComplimentary
      ? params.nightlyTourismTaxRates?.length
        ? multiplyMoney(
            sumMoney(
              Array.from({ length: billableNightIndices }, (_, i) => {
                const ratesArr = params.nightlyTourismTaxRates!;
                return Math.max(0, ratesArr[i] ?? ratesArr[ratesArr.length - 1] ?? params.tourismTaxRate);
              }),
            ),
            roomCount,
          )
        : multiplyMoney(multiplyMoney(Math.max(0, params.tourismTaxRate), billableNights), roomCount)
      : 0;

  const extraBedCharge = Math.max(0, roundCents(params.extraBedCharge ?? 0));
  const totalAmount = sumMoney([netRoom, tourismTax, extraBedCharge]);

  const taxableSubtotal = sumMoney([netRoom, extraBedCharge]);
  let taxExclusive: number;
  if (params.nightlyServiceTaxRates?.length) {
    const count = Math.max(1, billableNights);
    let netSum = 0;
    let remaining = taxableSubtotal;
    for (let i = 0; i < count; i++) {
      const nightGross =
        i + 1 === count
          ? remaining
          : (() => {
              const share = divideMoney(taxableSubtotal, count);
              remaining = subtractMoney(remaining, share);
              return share;
            })();
      const ratePct = Math.max(
        0,
        params.nightlyServiceTaxRates[i] ??
          params.nightlyServiceTaxRates[params.nightlyServiceTaxRates.length - 1] ??
          params.serviceTaxRate,
      );
      const mult = 1 + ratePct / 100;
      netSum = sumMoney([netSum, mult === 0 ? nightGross : divideMoney(nightGross, mult)]);
    }
    taxExclusive = netSum;
  } else {
    const taxMult = 1 + params.serviceTaxRate / 100;
    taxExclusive = taxMult === 0 ? 0 : divideMoney(taxableSubtotal, taxMult);
  }
  const serviceTax = subtractMoney(taxableSubtotal, taxExclusive);
  const paid = Math.max(0, roundCents(params.amountPaid ?? 0));
  const balanceDue = Math.max(0, subtractMoney(totalAmount, paid));

  return {
    nights,
    billableNights,
    roomCount,
    nightlyRoomTotal,
    roomSubtotal,
    tourismTax,
    extraBedCharge,
    discountAmount,
    totalAmount,
    taxExclusive,
    serviceTax,
    balanceDue,
  };
};

/**
 * Calculates a complete stay quote with fixed-point `rust_decimal` math via
 * `hotel-erp-wasm` when ready, falling back to deterministic cent-rounded JS.
 */
export const calculateStayQuote = (params: StayQuoteParams): StayQuoteResult => {
  const customRatePerNight =
    params.customRatePerNight !== undefined &&
    params.customRatePerNight !== null &&
    isPositiveMoney(params.customRatePerNight)
      ? params.customRatePerNight
      : params.customRatePerNight ?? null;

  const wasmResult = calculateStayQuoteWasm({
    checkInDate: params.checkInDate,
    checkOutDate: params.checkOutDate,
    roomNightlyRates: params.roomNightlyRates ?? [],
    customRatePerNight,
    roomCount: params.roomCount ?? null,
    isHourly: params.isHourly,
    serviceTaxRate: params.serviceTaxRate,
    tourismTaxRate: params.tourismTaxRate,
    isTourist: params.isTourist,
    isComplimentary: Boolean(params.isComplimentary),
    extraBedCharge: params.extraBedCharge ?? 0,
    discountAmount: params.discountAmount ?? 0,
    depositPaid: Boolean(params.depositPaid),
    depositAmount: params.depositAmount ?? 0,
    amountPaid: params.amountPaid ?? 0,
    ...(params.nightlyServiceTaxRates?.length
      ? { nightlyServiceTaxRates: params.nightlyServiceTaxRates }
      : {}),
    ...(params.nightlyTourismTaxRates?.length
      ? { nightlyTourismTaxRates: params.nightlyTourismTaxRates }
      : {}),
  });

  if (wasmResult) {
    return wasmResult;
  }
  return calculateStayQuoteJsFallback({ ...params, customRatePerNight });
};
