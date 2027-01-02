import {
  assess_document_sobel_framing,
  diff_lines_json,
  extract_template_variables_json,
  inspect_backup_header_json,
  validate_mrz_json,
  validate_mykad_json,
} from './core-pkg/hotel_erp_core_wasm';
import { isErpWasmReady } from './erpWasmRuntime';
import { inspectBackupHeaderInWorker } from './pdfClient';

export interface MrzValidationResult {
  valid: boolean;
  format: string;
  documentNumber: string | null;
  issuingCountry: string | null;
  nationality: string | null;
  dateOfBirth: string | null;
  expiryDate: string | null;
  sex: string | null;
  errors: string[];
}

export interface MykadValidationResult {
  valid: boolean;
  formatted: string | null;
  birthDate: string | null;
  stateCode: string | null;
  gender: 'male' | 'female' | null;
  errors: string[];
}

export interface TemplateVariablesResult {
  used: string[];
  unknown: string[];
  unusedAllowed: string[];
  malformedCount: number;
}

export interface DiffLineItem {
  kind: 'equal' | 'add' | 'remove';
  text: string;
  oldLine: number | null;
  newLine: number | null;
}

export interface LineDiffResult {
  added: number;
  removed: number;
  unchanged: number;
  lines: DiffLineItem[];
}

export interface BackupHeaderInspectionResult {
  format: string;
  encrypted: boolean;
  compressed: boolean;
  version: string | null;
  createdAt: string | null;
  tableCount: number | null;
  tables: string[];
  totalRows: number | null;
  valid: boolean;
  warnings: string[];
}

function mrzCheckDigitFallback(field: string): number | null {
  const weights = [7, 3, 1];
  let sum = 0;
  for (let i = 0; i < field.length; i++) {
    const ch = field.charCodeAt(i);
    let val = 0;
    if (ch >= 48 && ch <= 57) val = ch - 48;
    else if (ch >= 65 && ch <= 90) val = ch - 55;
    else if (ch === 60) val = 0;
    else return null;
    sum += val * weights[i % 3];
  }
  return sum % 10;
}

export function validateMrzFast(lines: string[]): MrzValidationResult {
  if (isErpWasmReady()) {
    try {
      return JSON.parse(validate_mrz_json(JSON.stringify(lines))) as MrzValidationResult;
    } catch {
      // Fall back to JS below
    }
  }
  const cleaned = lines.map((l) => l.trim().toUpperCase().replace(/\s+/g, '')).filter(Boolean);
  const errors: string[] = [];
  if (cleaned.length === 2 && cleaned[0].length === 44 && cleaned[1].length === 44) {
    const l2 = cleaned[1];
    const check = (seg: string, ch: string, label: string) => {
      const calc = mrzCheckDigitFallback(seg);
      const exp = Number(ch);
      if (calc === null || !/^\d$/.test(ch) || calc !== exp) errors.push(`${label}: invalid check digit`);
    };
    check(l2.slice(0, 9), l2[9], 'document_number');
    check(l2.slice(13, 19), l2[19], 'date_of_birth');
    check(l2.slice(21, 27), l2[27], 'expiry_date');
    check(`${l2.slice(0, 10)}${l2.slice(13, 20)}${l2.slice(21, 28)}${l2.slice(28, 43)}`, l2[43], 'composite');
    return {
      valid: errors.length === 0,
      format: 'TD3',
      documentNumber: l2.slice(0, 9).replace(/<+$/g, ''),
      issuingCountry: cleaned[0].slice(2, 5).replace(/<+$/g, ''),
      nationality: l2.slice(10, 13).replace(/<+$/g, ''),
      dateOfBirth: `${l2.slice(13, 15)}-${l2.slice(15, 17)}-${l2.slice(17, 19)}`,
      expiryDate: `${l2.slice(21, 23)}-${l2.slice(23, 25)}-${l2.slice(25, 27)}`,
      sex: l2[20] ?? null,
      errors,
    };
  }
  if (cleaned.length === 3 && cleaned.every((l) => l.length === 30)) {
    const l1 = cleaned[0];
    const l2 = cleaned[1];
    const calcDoc = mrzCheckDigitFallback(l1.slice(5, 14));
    if (calcDoc !== Number(l1[14])) errors.push('document_number: invalid check digit');
    return {
      valid: errors.length === 0,
      format: 'TD1',
      documentNumber: l1.slice(5, 14).replace(/<+$/g, ''),
      issuingCountry: l1.slice(2, 5).replace(/<+$/g, ''),
      nationality: l2.slice(15, 18).replace(/<+$/g, ''),
      dateOfBirth: `${l2.slice(0, 2)}-${l2.slice(2, 4)}-${l2.slice(4, 6)}`,
      expiryDate: `${l2.slice(8, 10)}-${l2.slice(10, 12)}-${l2.slice(12, 14)}`,
      sex: l2[7] ?? null,
      errors,
    };
  }
  return {
    valid: false,
    format: 'UNKNOWN',
    documentNumber: null,
    issuingCountry: null,
    nationality: null,
    dateOfBirth: null,
    expiryDate: null,
    sex: null,
    errors: ['MRZ must match ICAO 9303 TD3 (2x44) or TD1 (3x30)'],
  };
}

function resolveMykadBirthYearFallback(yy: number, referenceYear: number): number {
  const refYear = Number.isFinite(referenceYear)
    ? Math.min(9999, Math.max(1900, Math.trunc(referenceYear)))
    : new Date().getFullYear();
  const centuryBase = Math.floor(refYear / 100) * 100;
  const pivot = refYear % 100;
  return yy <= pivot ? centuryBase + yy : centuryBase - 100 + yy;
}

export function validateMykadFast(
  nric: string,
  referenceYear: number = new Date().getFullYear(),
): MykadValidationResult {
  const normalizedRefYear = Number.isFinite(referenceYear)
    ? Math.min(9999, Math.max(1900, Math.trunc(referenceYear)))
    : new Date().getFullYear();
  if (isErpWasmReady()) {
    try {
      return JSON.parse(validate_mykad_json(nric, normalizedRefYear)) as MykadValidationResult;
    } catch {
      // Fall back to JS below
    }
  }
  const digits = nric.replace(/[-\s]/g, '');
  if (!/^\d{12}$/.test(digits)) {
    return {
      valid: false,
      formatted: null,
      birthDate: null,
      stateCode: null,
      gender: null,
      errors: ['MyKad number must contain 12 digits'],
    };
  }
  const yy = Number(digits.slice(0, 2));
  const mm = Number(digits.slice(2, 4));
  const dd = Number(digits.slice(4, 6));
  const year = resolveMykadBirthYearFallback(yy, normalizedRefYear);
  const maxDays = new Date(year, mm, 0).getDate();
  const validDate = mm >= 1 && mm <= 12 && dd >= 1 && dd <= maxDays;
  const stateCode = digits.slice(6, 8);
  const bp = Number(stateCode);
  const validBp =
    (bp >= 1 && bp <= 16) ||
    (bp >= 21 && bp <= 68) ||
    (bp >= 71 && bp <= 79) ||
    (bp >= 82 && bp <= 93) ||
    bp === 98 ||
    bp === 99;
  const errors: string[] = [];
  if (!validDate) errors.push('Invalid birth date');
  if (!validBp) errors.push('Invalid birthplace code');
  const valid = errors.length === 0;
  return {
    valid,
    formatted: valid ? `${digits.slice(0, 6)}-${stateCode}-${digits.slice(8, 12)}` : null,
    birthDate: valid ? `${year}-${digits.slice(2, 4)}-${digits.slice(4, 6)}` : null,
    stateCode,
    gender: Number(digits[11]) % 2 === 0 ? 'female' : 'male',
    errors,
  };
}

export function assessDocumentSobelFramingFast(
  rgba: Uint8ClampedArray | Uint8Array,
  width: number,
  height: number,
): number | null {
  if (!isErpWasmReady()) return null;
  try {
    const view =
      rgba instanceof Uint8Array
        ? rgba
        : new Uint8Array(rgba.buffer, rgba.byteOffset, rgba.byteLength);
    return assess_document_sobel_framing(view, width, height);
  } catch {
    return null;
  }
}

export function extractTemplateVariablesFast(
  subject: string,
  bodyHtml: string,
  bodyText: string | null,
  allowed: string[],
): TemplateVariablesResult {
  if (isErpWasmReady()) {
    try {
      return JSON.parse(
        extract_template_variables_json(JSON.stringify({ subject, bodyHtml, bodyText, allowed })),
      ) as TemplateVariablesResult;
    } catch {
      // Fall back to JS below
    }
  }
  const used: string[] = [];
  const seen = new Set<string>();
  let malformedCount = 0;
  for (const src of [subject, bodyHtml, bodyText]) {
    if (!src) continue;
    const regex = /\{\{([^}]*)\}\}/g;
    let match: RegExpExecArray | null;
    while ((match = regex.exec(src)) !== null) {
      const inner = match[1].trim();
      if (!inner || !/^[a-zA-Z0-9_.]+$/.test(inner)) {
        malformedCount += 1;
      } else if (!seen.has(inner)) {
        seen.add(inner);
        used.push(inner);
      }
    }
  }
  const allowedSet = new Set(allowed);
  return {
    used,
    unknown: allowed.length ? used.filter((v) => !allowedSet.has(v)) : [],
    unusedAllowed: allowed.filter((v) => !seen.has(v)),
    malformedCount,
  };
}

function splitRustLines(input: string): string[] {
  if (input.length === 0) return [];
  const trimmed = input.endsWith('\r\n')
    ? input.slice(0, -2)
    : input.endsWith('\n')
      ? input.slice(0, -1)
      : input;
  return trimmed.split(/\r?\n/);
}

export function diffLinesFast(before: string, after: string): LineDiffResult {
  if (isErpWasmReady()) {
    try {
      return JSON.parse(diff_lines_json(before, after)) as LineDiffResult;
    } catch {
      // Fall back to JS below
    }
  }
  const a = splitRustLines(before);
  const b = splitRustLines(after);

  let prefix = 0;
  while (prefix < a.length && prefix < b.length && a[prefix] === b[prefix]) {
    prefix += 1;
  }

  let suffix = 0;
  while (
    suffix < a.length - prefix &&
    suffix < b.length - prefix &&
    a[a.length - 1 - suffix] === b[b.length - 1 - suffix]
  ) {
    suffix += 1;
  }

  const lines: DiffLineItem[] = [];
  let added = 0;
  let removed = 0;
  let unchanged = 0;

  for (let idx = 0; idx < prefix; idx += 1) {
    unchanged += 1;
    lines.push({
      kind: 'equal',
      text: a[idx],
      oldLine: idx + 1,
      newLine: idx + 1,
    });
  }

  const aMid = a.slice(prefix, a.length - suffix);
  const bMid = b.slice(prefix, b.length - suffix);
  const m = aMid.length;
  const n = bMid.length;

  if (m * n <= 400_000) {
    const cols = n + 1;
    const dp = new Int32Array((m + 1) * cols);
    for (let i = m - 1; i >= 0; i -= 1) {
      for (let j = n - 1; j >= 0; j -= 1) {
        dp[i * cols + j] =
          aMid[i] === bMid[j]
            ? dp[(i + 1) * cols + (j + 1)] + 1
            : Math.max(dp[(i + 1) * cols + j], dp[i * cols + (j + 1)]);
      }
    }

    let i = 0;
    let j = 0;
    while (i < m && j < n) {
      if (aMid[i] === bMid[j]) {
        unchanged += 1;
        lines.push({
          kind: 'equal',
          text: aMid[i],
          oldLine: prefix + i + 1,
          newLine: prefix + j + 1,
        });
        i += 1;
        j += 1;
      } else if (dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)]) {
        removed += 1;
        lines.push({
          kind: 'remove',
          text: aMid[i],
          oldLine: prefix + i + 1,
          newLine: null,
        });
        i += 1;
      } else {
        added += 1;
        lines.push({
          kind: 'add',
          text: bMid[j],
          oldLine: null,
          newLine: prefix + j + 1,
        });
        j += 1;
      }
    }
    while (i < m) {
      removed += 1;
      lines.push({
        kind: 'remove',
        text: aMid[i],
        oldLine: prefix + i + 1,
        newLine: null,
      });
      i += 1;
    }
    while (j < n) {
      added += 1;
      lines.push({
        kind: 'add',
        text: bMid[j],
        oldLine: null,
        newLine: prefix + j + 1,
      });
      j += 1;
    }
  } else {
    for (let i = 0; i < m; i += 1) {
      removed += 1;
      lines.push({
        kind: 'remove',
        text: aMid[i],
        oldLine: prefix + i + 1,
        newLine: null,
      });
    }
    for (let j = 0; j < n; j += 1) {
      added += 1;
      lines.push({
        kind: 'add',
        text: bMid[j],
        oldLine: null,
        newLine: prefix + j + 1,
      });
    }
  }

  for (let k = 0; k < suffix; k += 1) {
    const oldIdx = a.length - suffix + k;
    const newIdx = b.length - suffix + k;
    unchanged += 1;
    lines.push({
      kind: 'equal',
      text: a[oldIdx],
      oldLine: oldIdx + 1,
      newLine: newIdx + 1,
    });
  }

  return { added, removed, unchanged, lines };
}

export function inspectBackupHeaderFast(bytes: Uint8Array): BackupHeaderInspectionResult {
  if (isErpWasmReady()) {
    try {
      return JSON.parse(inspect_backup_header_json(bytes)) as BackupHeaderInspectionResult;
    } catch {
      // Fall back to JS below
    }
  }
  if (bytes.length >= 2 && bytes[0] === 0x1f && bytes[1] === 0x8b) {
    return {
      format: 'gzip',
      encrypted: false,
      compressed: true,
      version: null,
      createdAt: null,
      tableCount: null,
      tables: [],
      totalRows: null,
      valid: true,
      warnings: [],
    };
  }
  const head = new TextDecoder().decode(bytes.subarray(0, Math.min(bytes.length, 65536))).trimStart();
  const isJson = head.startsWith('{');
  const encrypted = isJson && head.includes('"ciphertext"') && head.includes('"nonce"');
  return {
    format: encrypted ? 'encrypted-json' : isJson ? 'json' : 'unknown',
    encrypted,
    compressed: false,
    version: null,
    createdAt: null,
    tableCount: null,
    tables: [],
    totalRows: null,
    valid: isJson,
    warnings: isJson ? [] : ['Expected JSON or gzip backup file'],
  };
}

export async function inspectBackupHeaderAsync(bytes: Uint8Array): Promise<BackupHeaderInspectionResult> {
  if (typeof Worker !== 'undefined') {
    try {
      return (await inspectBackupHeaderInWorker(bytes)) as BackupHeaderInspectionResult;
    } catch {
      // Fall back to local inspection below
    }
  }
  return inspectBackupHeaderFast(bytes);
}
