/**
 * Seasonal theme registry — extensible palette overrides and signature ambient
 * effects for festive seasons while keeping the default `normal` theme
 * byte-for-byte identical.
 */

import {
  guestDarkTokens,
  guestLightTokens,
} from '../features/guest-portal/theme/guestTokens';
import {
  darkTokens,
  lightTokens,
  type DesignTokens,
  type ThemeMode,
} from './tokens';

export const SEASONAL_THEMES = [
  'normal',
  'christmas',
  'hari_raya',
  'chinese_new_year',
  'deepavali',
  'new_year',
  'merdeka',
] as const;

export type SeasonalTheme = (typeof SEASONAL_THEMES)[number];

export type SeasonalEffectKind =
  | 'none'
  | 'snow'
  | 'raya'
  | 'cny'
  | 'deepavali'
  | 'new_year'
  | 'merdeka';

export const DEFAULT_SEASONAL_THEME: SeasonalTheme = 'normal';
export const SEASONAL_EFFECTS_STORAGE_KEY = 'seasonalEffectsEnabled';
export const SEASONAL_INTENSITY_STORAGE_KEY = 'seasonalEffectsIntensity';
export const SEASONAL_PREVIEW_STORAGE_KEY = 'seasonalThemePreview';

export const SEASONAL_SURFACES = [
  'guest_landing',
  'guest_portal',
  'staff_pms',
  'android_staff',
  'guest_emails',
] as const;

export type SeasonalSurface = (typeof SEASONAL_SURFACES)[number];

export type SeasonalSurfaceConfig = Record<SeasonalSurface, boolean>;

export const DEFAULT_SEASONAL_SURFACES: SeasonalSurfaceConfig = {
  guest_landing: true,
  guest_portal: true,
  staff_pms: true,
  android_staff: true,
  guest_emails: true,
};

export const SEASONAL_INTENSITIES = ['subtle', 'standard', 'festive'] as const;
export type SeasonalIntensity = (typeof SEASONAL_INTENSITIES)[number];
export const DEFAULT_SEASONAL_INTENSITY: SeasonalIntensity = 'standard';

export interface SeasonalPromoBannerConfig {
  enabled: boolean;
  custom_message: string;
  promo_code: string;
  cta_label: string;
}

export const DEFAULT_SEASONAL_PROMO_BANNER: SeasonalPromoBannerConfig = {
  enabled: false,
  custom_message: '',
  promo_code: '',
  cta_label: '',
};

export interface GuestBrandAccent {
  bg: string;
  hover: string;
  active: string;
  text: string;
  muted: string;
  accent: string;
  accentHover: string;
  accentActive: string;
  accentText: string;
  border: string;
}

export const DEFAULT_GUEST_BRAND: GuestBrandAccent = {
  bg: '#06110E',
  hover: 'rgba(255, 253, 247, 0.08)',
  active: 'rgba(255, 253, 247, 0.16)',
  text: '#FFFDF7',
  muted: '#C9D8D0',
  accent: '#D9B572',
  accentHover: '#E5C68A',
  accentActive: '#C7A45B',
  accentText: '#231B0C',
  border: 'rgba(217, 181, 114, 0.35)',
};

export interface TokenOverride {
  surfaces?: Partial<DesignTokens['surfaces']>;
  text?: Partial<DesignTokens['text']>;
  border?: Partial<DesignTokens['border']>;
  primary?: Partial<DesignTokens['primary']>;
  secondary?: Partial<DesignTokens['secondary']>;
  chartSeries?: DesignTokens['chart']['series'];
  tooltipBg?: string;
  focusRing?: string;
  scrim?: string;
  scrollbar?: Partial<DesignTokens['scrollbar']>;
}

export interface SeasonalThemeDefinition {
  id: SeasonalTheme;
  effect: SeasonalEffectKind;
  swatch: {
    primary: string;
    secondary: string;
    surface: string;
  };
  /** i18n keys under the `admin` namespace (`settings.seasons.<id>.*`). */
  labelKey: string;
  descriptionKey: string;
  shortLabelKey: string;
  staff?: {
    dark?: TokenOverride;
    light?: TokenOverride;
  };
  guest?: {
    dark?: TokenOverride;
    light?: TokenOverride;
    brand?: Partial<GuestBrandAccent>;
  };
}

export const SEASONAL_THEME_REGISTRY: Record<SeasonalTheme, SeasonalThemeDefinition> = {
  normal: {
    id: 'normal',
    effect: 'none',
    swatch: { primary: '#C9A96A', secondary: '#7FA8DC', surface: '#12161D' },
    labelKey: 'settings.seasons.normal.label',
    shortLabelKey: 'settings.seasons.normal.short',
    descriptionKey: 'settings.seasons.normal.description',
  },
  christmas: {
    id: 'christmas',
    effect: 'snow',
    swatch: { primary: '#7CC4EA', secondary: '#E06C75', surface: '#121922' },
    labelKey: 'settings.seasons.christmas.label',
    shortLabelKey: 'settings.seasons.christmas.short',
    descriptionKey: 'settings.seasons.christmas.description',
    staff: {
      dark: {
        surfaces: {
          app: '#0B1016',
          base: '#111820',
          raised: '#141D27',
          overlay: '#18222E',
          sunken: '#090D12',
          hover: '#1E2A38',
          active: '#253344',
          selected: 'rgba(124, 196, 234, 0.14)',
        },
        text: {
          primary: '#EDF3F8',
          secondary: '#B2C0CE',
          muted: '#8A95A5',
          disabled: '#5A6574',
        },
        border: {
          subtle: '#1F2B39',
          base: '#2B3A4D',
          strong: '#3F526A',
        },
        primary: {
          main: '#7CC4EA',
          hover: '#93D3F4',
          active: '#61B2DF',
          subtle: 'rgba(124, 196, 234, 0.14)',
          subtleBorder: 'rgba(124, 196, 234, 0.38)',
          contrastText: '#0B1924',
          onSurface: '#93D3F4',
        },
        secondary: {
          main: '#E06C75',
          contrastText: '#1C0D10',
        },
        chartSeries: ['#7CC4EA', '#E06C75', '#5FBF8F', '#C9A96A', '#9E8FC0'],
        tooltipBg: '#18222E',
        focusRing: 'rgba(124, 196, 234, 0.55)',
        scrollbar: { track: '#121922', thumb: '#3B4D63', thumbHover: '#4C627D' },
      },
      light: {
        surfaces: {
          app: '#F1F5F8',
          base: '#FAFBFD',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#E7EEF4',
          hover: '#E9F0F6',
          active: '#DCE6EF',
          selected: 'rgba(27, 94, 134, 0.10)',
        },
        text: {
          primary: '#16202A',
          secondary: '#485462',
          muted: '#5D6675',
          disabled: '#9CA6B2',
        },
        border: {
          subtle: '#DDE6EE',
          base: '#C6D4E0',
          strong: '#9BB0C2',
        },
        primary: {
          main: '#1B5E86',
          hover: '#154D6F',
          active: '#103D58',
          subtle: 'rgba(27, 94, 134, 0.11)',
          subtleBorder: 'rgba(27, 94, 134, 0.34)',
          contrastText: '#FFFFFF',
          onSurface: '#154D6F',
        },
        secondary: {
          main: '#A6323C',
          contrastText: '#FFFFFF',
        },
        chartSeries: ['#1B5E86', '#A6323C', '#1C7249', '#8A6A33', '#6C5B9C'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(27, 94, 134, 0.50)',
        scrollbar: { track: '#E7EEF4', thumb: '#B8C8D6', thumbHover: '#96ACC0' },
      },
    },
    guest: {
      dark: {
        surfaces: {
          app: '#0B1319',
          base: '#111C25',
          raised: '#15222D',
          overlay: '#192835',
          sunken: '#080E13',
          hover: '#1F3342',
          active: '#274052',
          selected: 'rgba(124, 196, 234, 0.14)',
        },
        text: {
          primary: '#EDF3F8',
          secondary: '#B2C0CE',
          muted: '#8D9AA8',
          disabled: '#5A6574',
        },
        border: {
          subtle: '#1E2E3B',
          base: '#2C4152',
          strong: '#405B70',
        },
        primary: {
          main: '#7CC4EA',
          hover: '#93D3F4',
          active: '#61B2DF',
          subtle: 'rgba(124, 196, 234, 0.14)',
          subtleBorder: 'rgba(124, 196, 234, 0.38)',
          contrastText: '#0B1924',
          onSurface: '#93D3F4',
        },
        secondary: {
          main: '#E06C75',
          contrastText: '#1C0D10',
        },
        chartSeries: ['#7CC4EA', '#E06C75', '#5FBF8F', '#C9A96A', '#9E8FC0'],
        tooltipBg: '#192835',
        focusRing: 'rgba(124, 196, 234, 0.55)',
        scrollbar: { track: '#111C25', thumb: '#3B4D63', thumbHover: '#4C627D' },
      },
      light: {
        surfaces: {
          app: '#F1F5F8',
          base: '#FAFBFD',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#E7EEF4',
          hover: '#E9F0F6',
          active: '#DCE6EF',
          selected: 'rgba(27, 94, 134, 0.10)',
        },
        text: {
          primary: '#16202A',
          secondary: '#485462',
          muted: '#5D6675',
          disabled: '#9CA6B2',
        },
        border: {
          subtle: '#DDE6EE',
          base: '#C6D4E0',
          strong: '#9BB0C2',
        },
        primary: {
          main: '#1B5E86',
          hover: '#154D6F',
          active: '#103D58',
          subtle: 'rgba(27, 94, 134, 0.11)',
          subtleBorder: 'rgba(27, 94, 134, 0.34)',
          contrastText: '#FFFFFF',
          onSurface: '#154D6F',
        },
        secondary: {
          main: '#A6323C',
          contrastText: '#FFFFFF',
        },
        chartSeries: ['#1B5E86', '#A6323C', '#1C7249', '#8A6A33', '#6C5B9C'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(27, 94, 134, 0.50)',
        scrollbar: { track: '#E7EEF4', thumb: '#B8C8D6', thumbHover: '#96ACC0' },
      },
      brand: {
        bg: '#0B1722',
        muted: '#C3D5E5',
        accent: '#93D3F4',
        accentHover: '#ADE0FA',
        accentActive: '#7CC4EA',
        accentText: '#0B1924',
        border: 'rgba(147, 211, 244, 0.36)',
      },
    },
  },
  hari_raya: {
    id: 'hari_raya',
    effect: 'raya',
    swatch: { primary: '#58C796', secondary: '#DEC078', surface: '#102019' },
    labelKey: 'settings.seasons.hari_raya.label',
    shortLabelKey: 'settings.seasons.hari_raya.short',
    descriptionKey: 'settings.seasons.hari_raya.description',
    staff: {
      dark: {
        surfaces: {
          app: '#091310',
          base: '#0E1C16',
          raised: '#12221B',
          overlay: '#162821',
          sunken: '#070E0C',
          hover: '#1B3128',
          active: '#223D32',
          selected: 'rgba(88, 199, 150, 0.14)',
        },
        text: {
          primary: '#EDF4F0',
          secondary: '#B3C6BC',
          muted: '#8F9E95',
          disabled: '#5A6B62',
        },
        border: {
          subtle: '#1C3228',
          base: '#284538',
          strong: '#3C6251',
        },
        primary: {
          main: '#58C796',
          hover: '#6ED9AA',
          active: '#43B382',
          subtle: 'rgba(88, 199, 150, 0.14)',
          subtleBorder: 'rgba(88, 199, 150, 0.38)',
          contrastText: '#071A12',
          onSurface: '#6ED9AA',
        },
        secondary: {
          main: '#DEC078',
          contrastText: '#191307',
        },
        chartSeries: ['#58C796', '#DEC078', '#7FA8DC', '#9E8FC0', '#8A9E94'],
        tooltipBg: '#162821',
        focusRing: 'rgba(88, 199, 150, 0.55)',
        scrollbar: { track: '#102019', thumb: '#385B4B', thumbHover: '#487460' },
      },
      light: {
        surfaces: {
          app: '#F1F5F0',
          base: '#FAFDF9',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#E6EDE5',
          hover: '#E8EFE7',
          active: '#DCE6DB',
          selected: 'rgba(20, 107, 72, 0.10)',
        },
        text: {
          primary: '#16241C',
          secondary: '#46574D',
          muted: '#5A675E',
          disabled: '#9AA89F',
        },
        border: {
          subtle: '#DBE5DA',
          base: '#C4D4C3',
          strong: '#98B097',
        },
        primary: {
          main: '#146B48',
          hover: '#10583B',
          active: '#0C462F',
          subtle: 'rgba(20, 107, 72, 0.11)',
          subtleBorder: 'rgba(20, 107, 72, 0.34)',
          contrastText: '#FFFFFF',
          onSurface: '#10583B',
        },
        secondary: {
          main: '#7B5D1E',
          contrastText: '#FFFFFF',
        },
        chartSeries: ['#146B48', '#7B5D1E', '#2F639E', '#6C5B9C', '#5D6470'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(20, 107, 72, 0.50)',
        scrollbar: { track: '#E6EDE5', thumb: '#B5C8B4', thumbHover: '#92AA91' },
      },
    },
    guest: {
      dark: {
        surfaces: {
          app: '#091611',
          base: '#0F2019',
          raised: '#13271F',
          overlay: '#172E25',
          sunken: '#07100C',
          hover: '#1E3C30',
          active: '#254A3B',
          selected: 'rgba(88, 199, 150, 0.14)',
        },
        text: {
          primary: '#EDF4F0',
          secondary: '#B3C6BC',
          muted: '#93A39A',
          disabled: '#5A6B62',
        },
        border: {
          subtle: '#1C3228',
          base: '#284538',
          strong: '#3C6251',
        },
        primary: {
          main: '#58C796',
          hover: '#6ED9AA',
          active: '#43B382',
          subtle: 'rgba(88, 199, 150, 0.14)',
          subtleBorder: 'rgba(88, 199, 150, 0.38)',
          contrastText: '#071A12',
          onSurface: '#6ED9AA',
        },
        secondary: {
          main: '#DEC078',
          contrastText: '#191307',
        },
        chartSeries: ['#58C796', '#DEC078', '#7FA8DC', '#9E8FC0', '#8A9E94'],
        tooltipBg: '#172E25',
        focusRing: 'rgba(88, 199, 150, 0.55)',
        scrollbar: { track: '#0F2019', thumb: '#385B4B', thumbHover: '#487460' },
      },
      light: {
        surfaces: {
          app: '#F1F5F0',
          base: '#FAFDF9',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#E6EDE5',
          hover: '#E8EFE7',
          active: '#DCE6DB',
          selected: 'rgba(20, 107, 72, 0.10)',
        },
        text: {
          primary: '#16241C',
          secondary: '#46574D',
          muted: '#5A675E',
          disabled: '#9AA89F',
        },
        border: {
          subtle: '#DBE5DA',
          base: '#C4D4C3',
          strong: '#98B097',
        },
        primary: {
          main: '#146B48',
          hover: '#10583B',
          active: '#0C462F',
          subtle: 'rgba(20, 107, 72, 0.11)',
          subtleBorder: 'rgba(20, 107, 72, 0.34)',
          contrastText: '#FFFFFF',
          onSurface: '#10583B',
        },
        secondary: {
          main: '#7B5D1E',
          contrastText: '#FFFFFF',
        },
        chartSeries: ['#146B48', '#7B5D1E', '#2F639E', '#6C5B9C', '#5D6470'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(20, 107, 72, 0.50)',
        scrollbar: { track: '#E6EDE5', thumb: '#B5C8B4', thumbHover: '#92AA91' },
      },
      brand: {
        bg: '#081711',
        muted: '#C2DBD0',
        accent: '#6ED9AA',
        accentHover: '#88E3BB',
        accentActive: '#58C796',
        accentText: '#071A12',
        border: 'rgba(110, 217, 170, 0.36)',
      },
    },
  },
  chinese_new_year: {
    id: 'chinese_new_year',
    effect: 'cny',
    swatch: { primary: '#E3B45A', secondary: '#E56B6F', surface: '#1E1113' },
    labelKey: 'settings.seasons.chinese_new_year.label',
    shortLabelKey: 'settings.seasons.chinese_new_year.short',
    descriptionKey: 'settings.seasons.chinese_new_year.description',
    staff: {
      dark: {
        surfaces: {
          app: '#140B0C',
          base: '#1E1113',
          raised: '#261618',
          overlay: '#2E1B1E',
          sunken: '#100809',
          hover: '#372124',
          active: '#42282C',
          selected: 'rgba(227, 180, 90, 0.15)',
        },
        text: {
          primary: '#F6ECE9',
          secondary: '#CFBDBE',
          muted: '#A49597',
          disabled: '#726264',
        },
        border: {
          subtle: '#342023',
          base: '#462C30',
          strong: '#613E43',
        },
        primary: {
          main: '#E3B45A',
          hover: '#ECC77D',
          active: '#CFA046',
          subtle: 'rgba(227, 180, 90, 0.15)',
          subtleBorder: 'rgba(227, 180, 90, 0.40)',
          contrastText: '#1F1406',
          onSurface: '#ECC77D',
        },
        secondary: {
          main: '#E56B6F',
          contrastText: '#1F090A',
        },
        chartSeries: ['#E3B45A', '#E56B6F', '#5FBF8F', '#7FA8DC', '#B39DDB'],
        tooltipBg: '#2E1B1E',
        focusRing: 'rgba(227, 180, 90, 0.55)',
        scrollbar: { track: '#1E1113', thumb: '#593A3F', thumbHover: '#704B51' },
      },
      light: {
        surfaces: {
          app: '#F9F2EC',
          base: '#FFFCF9',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#F2E7DD',
          hover: '#F4EAE1',
          active: '#EBDCCF',
          selected: 'rgba(166, 38, 44, 0.10)',
        },
        text: {
          primary: '#261817',
          secondary: '#5D4B48',
          muted: '#685E5A',
          disabled: '#ABA09C',
        },
        border: {
          subtle: '#EADCD2',
          base: '#D9C5B8',
          strong: '#BC9F8E',
        },
        primary: {
          main: '#A6262C',
          hover: '#941E24',
          active: '#7D171C',
          subtle: 'rgba(166, 38, 44, 0.10)',
          subtleBorder: 'rgba(166, 38, 44, 0.34)',
          contrastText: '#FFFDF9',
          onSurface: '#941E24',
        },
        secondary: {
          main: '#7D5614',
          contrastText: '#FFFDF7',
        },
        chartSeries: ['#A6262C', '#7D5614', '#1C7249', '#2F639E', '#6C5B9C'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(166, 38, 44, 0.50)',
        scrollbar: { track: '#F2E7DD', thumb: '#D1BCAC', thumbHover: '#B59B87' },
      },
    },
    guest: {
      dark: {
        surfaces: {
          app: '#140B0C',
          base: '#1E1113',
          raised: '#261618',
          overlay: '#2E1B1E',
          sunken: '#100809',
          hover: '#372124',
          active: '#42282C',
          selected: 'rgba(227, 180, 90, 0.15)',
        },
        text: {
          primary: '#F6ECE9',
          secondary: '#CFBDBE',
          muted: '#A49597',
          disabled: '#726264',
        },
        border: {
          subtle: '#342023',
          base: '#462C30',
          strong: '#613E43',
        },
        primary: {
          main: '#E3B45A',
          hover: '#ECC77D',
          active: '#CFA046',
          subtle: 'rgba(227, 180, 90, 0.15)',
          subtleBorder: 'rgba(227, 180, 90, 0.40)',
          contrastText: '#1F1406',
          onSurface: '#ECC77D',
        },
        secondary: {
          main: '#E56B6F',
          contrastText: '#1F090A',
        },
        chartSeries: ['#E3B45A', '#E56B6F', '#61C99B', '#8FB8DC', '#B399D4'],
        tooltipBg: '#2E1B1E',
        focusRing: 'rgba(227, 180, 90, 0.55)',
        scrollbar: { track: '#1E1113', thumb: '#5C3B40', thumbHover: '#744B52' },
      },
      light: {
        surfaces: {
          app: '#F9F2EC',
          base: '#FFFCF9',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#F2E7DD',
          hover: '#F4EAE1',
          active: '#EBDCCF',
          selected: 'rgba(166, 38, 44, 0.10)',
        },
        text: {
          primary: '#261817',
          secondary: '#5D4B48',
          muted: '#685E5A',
          disabled: '#ABA09C',
        },
        border: {
          subtle: '#EADCD2',
          base: '#D9C5B8',
          strong: '#BC9F8E',
        },
        primary: {
          main: '#A6262C',
          hover: '#941E24',
          active: '#7D171C',
          subtle: 'rgba(166, 38, 44, 0.10)',
          subtleBorder: 'rgba(166, 38, 44, 0.34)',
          contrastText: '#FFFDF9',
          onSurface: '#941E24',
        },
        secondary: {
          main: '#7D5614',
          contrastText: '#FFFDF7',
        },
        chartSeries: ['#A6262C', '#7D5614', '#1E7A4E', '#2F639E', '#7A6AA8'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(166, 38, 44, 0.50)',
        scrollbar: { track: '#F2E7DD', thumb: '#D1BCAC', thumbHover: '#B59B87' },
      },
      brand: {
        bg: '#1B0C0E',
        muted: '#E0C7C5',
        accent: '#E3B45A',
        accentHover: '#ECC77D',
        accentActive: '#CFA046',
        accentText: '#1F1406',
        border: 'rgba(227, 180, 90, 0.38)',
      },
    },
  },
  deepavali: {
    id: 'deepavali',
    effect: 'deepavali',
    swatch: { primary: '#F0AE52', secondary: '#C48CE8', surface: '#1A1424' },
    labelKey: 'settings.seasons.deepavali.label',
    shortLabelKey: 'settings.seasons.deepavali.short',
    descriptionKey: 'settings.seasons.deepavali.description',
    staff: {
      dark: {
        surfaces: {
          app: '#110D17',
          base: '#181222',
          raised: '#1D1629',
          overlay: '#221A30',
          sunken: '#0D0A12',
          hover: '#2B223C',
          active: '#352A4A',
          selected: 'rgba(240, 174, 82, 0.14)',
        },
        text: {
          primary: '#F3EEF9',
          secondary: '#C6BCD6',
          muted: '#9D95AB',
          disabled: '#696177',
        },
        border: {
          subtle: '#2B223B',
          base: '#3A2F4F',
          strong: '#52436E',
        },
        primary: {
          main: '#F0AE52',
          hover: '#F4C076',
          active: '#DC993B',
          subtle: 'rgba(240, 174, 82, 0.14)',
          subtleBorder: 'rgba(240, 174, 82, 0.38)',
          contrastText: '#211405',
          onSurface: '#F4C076',
        },
        secondary: {
          main: '#C48CE8',
          contrastText: '#180C22',
        },
        chartSeries: ['#F0AE52', '#C48CE8', '#5FBF8F', '#7FA8DC', '#E08A48'],
        tooltipBg: '#221A30',
        focusRing: 'rgba(240, 174, 82, 0.55)',
        scrollbar: { track: '#1A1424', thumb: '#483B61', thumbHover: '#5B4B7A' },
      },
      light: {
        surfaces: {
          app: '#F6F2F8',
          base: '#FDFBFF',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#ECE5F1',
          hover: '#EFE9F4',
          active: '#E4DAEC',
          selected: 'rgba(109, 46, 143, 0.10)',
        },
        text: {
          primary: '#211829',
          secondary: '#544960',
          muted: '#635D6E',
          disabled: '#A39CAD',
        },
        border: {
          subtle: '#E5DCEB',
          base: '#D2C4DC',
          strong: '#AF9BBE',
        },
        primary: {
          main: '#6D2E8F',
          hover: '#5B247A',
          active: '#491B63',
          subtle: 'rgba(109, 46, 143, 0.11)',
          subtleBorder: 'rgba(109, 46, 143, 0.34)',
          contrastText: '#FFFFFF',
          onSurface: '#5B247A',
        },
        secondary: {
          main: '#914F08',
          contrastText: '#FFFFFF',
        },
        chartSeries: ['#6D2E8F', '#914F08', '#1C7249', '#2F639E', '#B23A30'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(109, 46, 143, 0.50)',
        scrollbar: { track: '#ECE5F1', thumb: '#C5B6D1', thumbHover: '#A996B9' },
      },
    },
    guest: {
      dark: {
        surfaces: {
          app: '#110D17',
          base: '#181222',
          raised: '#1D1629',
          overlay: '#221A30',
          sunken: '#0D0A12',
          hover: '#2B223C',
          active: '#352A4A',
          selected: 'rgba(240, 174, 82, 0.14)',
        },
        text: {
          primary: '#F3EEF9',
          secondary: '#C6BCD6',
          muted: '#9D95AB',
          disabled: '#696177',
        },
        border: {
          subtle: '#2B223B',
          base: '#3A2F4F',
          strong: '#52436E',
        },
        primary: {
          main: '#F0AE52',
          hover: '#F4C076',
          active: '#DC993B',
          subtle: 'rgba(240, 174, 82, 0.14)',
          subtleBorder: 'rgba(240, 174, 82, 0.38)',
          contrastText: '#211405',
          onSurface: '#F4C076',
        },
        secondary: {
          main: '#C48CE8',
          contrastText: '#180C22',
        },
        chartSeries: ['#F0AE52', '#C48CE8', '#5FBF8F', '#7FA8DC', '#E08A48'],
        tooltipBg: '#221A30',
        focusRing: 'rgba(240, 174, 82, 0.55)',
        scrollbar: { track: '#181222', thumb: '#483B61', thumbHover: '#5B4B7A' },
      },
      light: {
        surfaces: {
          app: '#F6F2F8',
          base: '#FDFBFF',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#ECE5F1',
          hover: '#EFE9F4',
          active: '#E4DAEC',
          selected: 'rgba(109, 46, 143, 0.10)',
        },
        text: {
          primary: '#211829',
          secondary: '#544960',
          muted: '#635D6E',
          disabled: '#A39CAD',
        },
        border: {
          subtle: '#E5DCEB',
          base: '#D2C4DC',
          strong: '#AF9BBE',
        },
        primary: {
          main: '#6D2E8F',
          hover: '#5B247A',
          active: '#491B63',
          subtle: 'rgba(109, 46, 143, 0.11)',
          subtleBorder: 'rgba(109, 46, 143, 0.34)',
          contrastText: '#FFFFFF',
          onSurface: '#5B247A',
        },
        secondary: {
          main: '#914F08',
          contrastText: '#FFFFFF',
        },
        chartSeries: ['#6D2E8F', '#914F08', '#1C7249', '#2F639E', '#B23A30'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(109, 46, 143, 0.50)',
        scrollbar: { track: '#ECE5F1', thumb: '#C5B6D1', thumbHover: '#A996B9' },
      },
      brand: {
        bg: '#160F22',
        muted: '#D5C7E8',
        accent: '#F0AE52',
        accentHover: '#F4C076',
        accentActive: '#DC993B',
        accentText: '#211405',
        border: 'rgba(240, 174, 82, 0.38)',
      },
    },
  },
  new_year: {
    id: 'new_year',
    effect: 'new_year',
    swatch: { primary: '#E2BE68', secondary: '#9BB2E0', surface: '#13161E' },
    labelKey: 'settings.seasons.new_year.label',
    shortLabelKey: 'settings.seasons.new_year.short',
    descriptionKey: 'settings.seasons.new_year.description',
    staff: {
      dark: {
        surfaces: {
          app: '#0B0D13',
          base: '#13161E',
          raised: '#171B25',
          overlay: '#1B202C',
          sunken: '#080A0E',
          hover: '#222838',
          active: '#2A3245',
          selected: 'rgba(226, 190, 104, 0.14)',
        },
        text: {
          primary: '#F3EFE6',
          secondary: '#C2BCB0',
          muted: '#8E95A4',
          disabled: '#5D6370',
        },
        border: {
          subtle: '#232836',
          base: '#31384B',
          strong: '#48526B',
        },
        primary: {
          main: '#E2BE68',
          hover: '#ECCD80',
          active: '#CFA84D',
          subtle: 'rgba(226, 190, 104, 0.14)',
          subtleBorder: 'rgba(226, 190, 104, 0.38)',
          contrastText: '#1A1408',
          onSurface: '#E8C97E',
        },
        secondary: {
          main: '#9BB2E0',
          contrastText: '#0E1522',
        },
        chartSeries: ['#E2BE68', '#9BB2E0', '#63C29B', '#DF9D67', '#BC9FE0'],
        tooltipBg: '#1B202C',
        focusRing: 'rgba(226, 190, 104, 0.55)',
        scrollbar: { track: '#13161E', thumb: '#384056', thumbHover: '#4B5572' },
      },
      light: {
        surfaces: {
          app: '#F5F3EE',
          base: '#FCFBF8',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#EAE6DD',
          hover: '#EEEBE3',
          active: '#E4DFD4',
          selected: 'rgba(127, 91, 18, 0.10)',
        },
        text: {
          primary: '#191815',
          secondary: '#4E4B44',
          muted: '#5E5B53',
          disabled: '#9F9B92',
        },
        border: {
          subtle: '#E5E0D5',
          base: '#D2CBB9',
          strong: '#B0A68E',
        },
        primary: {
          main: '#7F5B12',
          hover: '#6C4C0E',
          active: '#593E0A',
          subtle: 'rgba(127, 91, 18, 0.10)',
          subtleBorder: 'rgba(127, 91, 18, 0.32)',
          contrastText: '#FFFFFF',
          onSurface: '#6E4E0E',
        },
        secondary: {
          main: '#2F4C7A',
          contrastText: '#FFFFFF',
        },
        chartSeries: ['#7F5B12', '#2F4C7A', '#1C7249', '#A85D1F', '#6B5B95'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(127, 91, 18, 0.45)',
        scrollbar: { track: '#EAE6DD', thumb: '#C5BEAF', thumbHover: '#A8A08E' },
      },
    },
    guest: {
      dark: {
        surfaces: {
          app: '#0B0D13',
          base: '#13161E',
          raised: '#171B25',
          overlay: '#1B202C',
          sunken: '#080A0E',
          hover: '#222838',
          active: '#2A3245',
          selected: 'rgba(226, 190, 104, 0.14)',
        },
        text: {
          primary: '#F3EFE6',
          secondary: '#C2BCB0',
          muted: '#8E95A4',
          disabled: '#5D6370',
        },
        border: {
          subtle: '#232836',
          base: '#31384B',
          strong: '#48526B',
        },
        primary: {
          main: '#E2BE68',
          hover: '#ECCD80',
          active: '#CFA84D',
          subtle: 'rgba(226, 190, 104, 0.14)',
          subtleBorder: 'rgba(226, 190, 104, 0.38)',
          contrastText: '#1A1408',
          onSurface: '#E8C97E',
        },
        secondary: {
          main: '#9BB2E0',
          contrastText: '#0E1522',
        },
        chartSeries: ['#E2BE68', '#9BB2E0', '#63C29B', '#DF9D67', '#BC9FE0'],
        tooltipBg: '#1B202C',
        focusRing: 'rgba(226, 190, 104, 0.55)',
        scrollbar: { track: '#13161E', thumb: '#384056', thumbHover: '#4B5572' },
      },
      light: {
        surfaces: {
          app: '#F5F3EE',
          base: '#FCFBF8',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#EAE6DD',
          hover: '#EEEBE3',
          active: '#E4DFD4',
          selected: 'rgba(127, 91, 18, 0.10)',
        },
        text: {
          primary: '#191815',
          secondary: '#4E4B44',
          muted: '#5E5B53',
          disabled: '#9F9B92',
        },
        border: {
          subtle: '#E5E0D5',
          base: '#D2CBB9',
          strong: '#B0A68E',
        },
        primary: {
          main: '#7F5B12',
          hover: '#6C4C0E',
          active: '#593E0A',
          subtle: 'rgba(127, 91, 18, 0.10)',
          subtleBorder: 'rgba(127, 91, 18, 0.32)',
          contrastText: '#FFFFFF',
          onSurface: '#6E4E0E',
        },
        secondary: {
          main: '#2F4C7A',
          contrastText: '#FFFFFF',
        },
        chartSeries: ['#7F5B12', '#2F4C7A', '#1C7249', '#A85D1F', '#6B5B95'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(127, 91, 18, 0.45)',
        scrollbar: { track: '#EAE6DD', thumb: '#C5BEAF', thumbHover: '#A8A08E' },
      },
      brand: {
        bg: '#0E1118',
        muted: '#C8C1B2',
        accent: '#E2BE68',
        accentHover: '#ECCD80',
        accentActive: '#CFA84D',
        accentText: '#1A1408',
        border: 'rgba(226, 190, 104, 0.38)',
      },
    },
  },
  merdeka: {
    id: 'merdeka',
    effect: 'merdeka',
    swatch: { primary: '#1E50B5', secondary: '#F0C24B', surface: '#11182C' },
    labelKey: 'settings.seasons.merdeka.label',
    shortLabelKey: 'settings.seasons.merdeka.short',
    descriptionKey: 'settings.seasons.merdeka.description',
    staff: {
      dark: {
        surfaces: {
          app: '#0A0F1D',
          base: '#101628',
          raised: '#141C32',
          overlay: '#18223C',
          sunken: '#070B15',
          hover: '#1F2C4C',
          active: '#26365C',
          selected: 'rgba(240, 194, 75, 0.14)',
        },
        text: {
          primary: '#F1F4FB',
          secondary: '#B4C0D9',
          muted: '#8F9BB8',
          disabled: '#5E6A85',
        },
        border: {
          subtle: '#1E2A48',
          base: '#2B3A60',
          strong: '#3E5180',
        },
        primary: {
          main: '#F0C24B',
          hover: '#F5CF6B',
          active: '#DEB039',
          subtle: 'rgba(240, 194, 75, 0.14)',
          subtleBorder: 'rgba(240, 194, 75, 0.38)',
          contrastText: '#1D1504',
          onSurface: '#F5CF6B',
        },
        secondary: {
          main: '#80AEFF',
          contrastText: '#091933',
        },
        chartSeries: ['#F0C24B', '#80AEFF', '#EF7D88', '#68CFA4', '#C4A6FF'],
        tooltipBg: '#18223C',
        focusRing: 'rgba(240, 194, 75, 0.55)',
        scrollbar: { track: '#101628', thumb: '#34456E', thumbHover: '#455B8F' },
      },
      light: {
        surfaces: {
          app: '#F2F4F9',
          base: '#FAFBFD',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#E4E8F2',
          hover: '#E9EDF6',
          active: '#DCE2EF',
          selected: 'rgba(20, 59, 135, 0.10)',
        },
        text: {
          primary: '#111827',
          secondary: '#45516B',
          muted: '#59647D',
          disabled: '#9CA6BA',
        },
        border: {
          subtle: '#DFE4F0',
          base: '#C8D1E4',
          strong: '#9EACC9',
        },
        primary: {
          main: '#143B87',
          hover: '#103172',
          active: '#0D275C',
          subtle: 'rgba(20, 59, 135, 0.10)',
          subtleBorder: 'rgba(20, 59, 135, 0.32)',
          contrastText: '#FFFFFF',
          onSurface: '#143B87',
        },
        secondary: {
          main: '#A61F31',
          contrastText: '#FFFFFF',
        },
        chartSeries: ['#143B87', '#A61F31', '#B5840E', '#1C7249', '#5A6B8C'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(20, 59, 135, 0.45)',
        scrollbar: { track: '#E4E8F2', thumb: '#BAC4DC', thumbHover: '#9AA8C8' },
      },
    },
    guest: {
      dark: {
        surfaces: {
          app: '#0A0F1D',
          base: '#101628',
          raised: '#141C32',
          overlay: '#18223C',
          sunken: '#070B15',
          hover: '#1F2C4C',
          active: '#26365C',
          selected: 'rgba(240, 194, 75, 0.14)',
        },
        text: {
          primary: '#F1F4FB',
          secondary: '#B4C0D9',
          muted: '#8F9BB8',
          disabled: '#5E6A85',
        },
        border: {
          subtle: '#1E2A48',
          base: '#2B3A60',
          strong: '#3E5180',
        },
        primary: {
          main: '#F0C24B',
          hover: '#F5CF6B',
          active: '#DEB039',
          subtle: 'rgba(240, 194, 75, 0.14)',
          subtleBorder: 'rgba(240, 194, 75, 0.38)',
          contrastText: '#1D1504',
          onSurface: '#F5CF6B',
        },
        secondary: {
          main: '#80AEFF',
          contrastText: '#091933',
        },
        chartSeries: ['#F0C24B', '#80AEFF', '#EF7D88', '#68CFA4', '#C4A6FF'],
        tooltipBg: '#18223C',
        focusRing: 'rgba(240, 194, 75, 0.55)',
        scrollbar: { track: '#101628', thumb: '#34456E', thumbHover: '#455B8F' },
      },
      light: {
        surfaces: {
          app: '#F2F4F9',
          base: '#FAFBFD',
          raised: '#FFFFFF',
          overlay: '#FFFFFF',
          sunken: '#E4E8F2',
          hover: '#E9EDF6',
          active: '#DCE2EF',
          selected: 'rgba(20, 59, 135, 0.10)',
        },
        text: {
          primary: '#111827',
          secondary: '#45516B',
          muted: '#59647D',
          disabled: '#9CA6BA',
        },
        border: {
          subtle: '#DFE4F0',
          base: '#C8D1E4',
          strong: '#9EACC9',
        },
        primary: {
          main: '#143B87',
          hover: '#103172',
          active: '#0D275C',
          subtle: 'rgba(20, 59, 135, 0.10)',
          subtleBorder: 'rgba(20, 59, 135, 0.32)',
          contrastText: '#FFFFFF',
          onSurface: '#143B87',
        },
        secondary: {
          main: '#A61F31',
          contrastText: '#FFFFFF',
        },
        chartSeries: ['#143B87', '#A61F31', '#B5840E', '#1C7249', '#5A6B8C'],
        tooltipBg: '#FFFFFF',
        focusRing: 'rgba(20, 59, 135, 0.45)',
        scrollbar: { track: '#E4E8F2', thumb: '#BAC4DC', thumbHover: '#9AA8C8' },
      },
      brand: {
        bg: '#0B1B42',
        muted: '#C3D1EE',
        accent: '#F0C24B',
        accentHover: '#F5CF6B',
        accentActive: '#DEB039',
        accentText: '#1D1504',
        border: 'rgba(240, 194, 75, 0.4)',
      },
    },
  },
};

const SEASONAL_THEME_SET = new Set<string>(SEASONAL_THEMES);

export function normalizeSeasonalTheme(value: unknown): SeasonalTheme {
  if (typeof value !== 'string') return DEFAULT_SEASONAL_THEME;
  const normalized = value.trim().toLowerCase();
  return SEASONAL_THEME_SET.has(normalized)
    ? (normalized as SeasonalTheme)
    : DEFAULT_SEASONAL_THEME;
}

export function normalizeSeasonalEffectsEnabled(value: unknown): boolean {
  if (typeof value === 'boolean') return value;
  if (typeof value === 'string') {
    const normalized = value.trim().toLowerCase();
    if (normalized === 'false' || normalized === '0' || normalized === 'off' || normalized === 'no') {
      return false;
    }
    if (normalized === 'true' || normalized === '1' || normalized === 'on' || normalized === 'yes') {
      return true;
    }
  }
  return true;
}

const SEASONAL_INTENSITY_SET = new Set<string>(SEASONAL_INTENSITIES);

export function normalizeSeasonalIntensity(value: unknown): SeasonalIntensity {
  if (typeof value !== 'string') return DEFAULT_SEASONAL_INTENSITY;
  const normalized = value.trim().toLowerCase();
  return SEASONAL_INTENSITY_SET.has(normalized)
    ? (normalized as SeasonalIntensity)
    : DEFAULT_SEASONAL_INTENSITY;
}

export function normalizeSeasonalSurfaces(value: unknown): SeasonalSurfaceConfig {
  let obj: unknown = value;
  if (typeof value === 'string') {
    try {
      obj = JSON.parse(value);
    } catch {
      return { ...DEFAULT_SEASONAL_SURFACES };
    }
  }
  if (!obj || typeof obj !== 'object' || Array.isArray(obj)) {
    return { ...DEFAULT_SEASONAL_SURFACES };
  }
  const record = obj as Record<string, unknown>;
  return {
    guest_landing: typeof record.guest_landing === 'boolean' ? record.guest_landing : true,
    guest_portal: typeof record.guest_portal === 'boolean' ? record.guest_portal : true,
    staff_pms: typeof record.staff_pms === 'boolean' ? record.staff_pms : true,
    android_staff: typeof record.android_staff === 'boolean' ? record.android_staff : true,
    guest_emails: typeof record.guest_emails === 'boolean' ? record.guest_emails : true,
  };
}

export function normalizeSeasonalPromoBanner(value: unknown): SeasonalPromoBannerConfig {
  let obj: unknown = value;
  if (typeof value === 'string') {
    try {
      obj = JSON.parse(value);
    } catch {
      return { ...DEFAULT_SEASONAL_PROMO_BANNER };
    }
  }
  if (!obj || typeof obj !== 'object' || Array.isArray(obj)) {
    return { ...DEFAULT_SEASONAL_PROMO_BANNER };
  }
  const record = obj as Record<string, unknown>;
  return {
    enabled: Boolean(record.enabled),
    custom_message: typeof record.custom_message === 'string' ? record.custom_message.trim().slice(0, 240) : '',
    promo_code: typeof record.promo_code === 'string' ? record.promo_code.trim().toUpperCase().slice(0, 40) : '',
    cta_label: typeof record.cta_label === 'string' ? record.cta_label.trim().slice(0, 60) : '',
  };
}

function applyTokenOverride(base: DesignTokens, override?: TokenOverride): DesignTokens {
  if (!override) return base;
  return {
    ...base,
    surfaces: override.surfaces ? { ...base.surfaces, ...override.surfaces } : base.surfaces,
    text: override.text ? { ...base.text, ...override.text } : base.text,
    border: override.border ? { ...base.border, ...override.border } : base.border,
    primary: override.primary ? { ...base.primary, ...override.primary } : base.primary,
    secondary: override.secondary ? { ...base.secondary, ...override.secondary } : base.secondary,
    chart: {
      ...base.chart,
      series: override.chartSeries ?? base.chart.series,
      tooltipBg: override.tooltipBg ?? base.chart.tooltipBg,
    },
    focusRing: override.focusRing ?? base.focusRing,
    scrim: override.scrim ?? base.scrim,
    scrollbar: override.scrollbar ? { ...base.scrollbar, ...override.scrollbar } : base.scrollbar,
  };
}

export function resolveStaffTokens(
  mode: ThemeMode,
  season: SeasonalTheme = DEFAULT_SEASONAL_THEME,
): DesignTokens {
  const base = mode === 'light' ? lightTokens : darkTokens;
  if (season === 'normal') return base;
  const override = SEASONAL_THEME_REGISTRY[season].staff?.[mode];
  return applyTokenOverride(base, override);
}

export function resolveGuestTokens(
  mode: ThemeMode,
  season: SeasonalTheme = DEFAULT_SEASONAL_THEME,
): DesignTokens {
  const base = mode === 'light' ? guestLightTokens : guestDarkTokens;
  if (season === 'normal') return base;
  const override = SEASONAL_THEME_REGISTRY[season].guest?.[mode];
  return applyTokenOverride(base, override);
}

export function resolveGuestBrandAccent(
  season: SeasonalTheme = DEFAULT_SEASONAL_THEME,
): GuestBrandAccent {
  if (season === 'normal') return DEFAULT_GUEST_BRAND;
  const override = SEASONAL_THEME_REGISTRY[season].guest?.brand;
  return override ? { ...DEFAULT_GUEST_BRAND, ...override } : DEFAULT_GUEST_BRAND;
}
