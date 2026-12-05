import { Suspense, lazy } from 'react';
import { Box } from '@mui/material';
import type { SeasonalTheme } from '../../theme/seasons';

export type FestiveSeason = Exclude<SeasonalTheme, 'normal'>;

interface SeasonalDecorLayerProps {
  season: FestiveSeason;
  isLight: boolean;
}

const ChristmasDecor = lazy(() => import('./seasonal/decor/ChristmasDecor'));
const HariRayaDecor = lazy(() => import('./seasonal/decor/HariRayaDecor'));
const CnyDecor = lazy(() => import('./seasonal/decor/CnyDecor'));
const DeepavaliDecor = lazy(() => import('./seasonal/decor/DeepavaliDecor'));
const NewYearDecor = lazy(() => import('./seasonal/decor/NewYearDecor'));
const MerdekaDecor = lazy(() => import('./seasonal/decor/MerdekaDecor'));

/**
 * Fine-art shaded SVG edge and corner ornaments for active festive seasons.
 * Lazy-loads only the active season's artwork and keeps normal theme overhead zero.
 */
export function SeasonalDecorLayer({ season, isLight }: SeasonalDecorLayerProps) {
  return (
    <Box
      className="seasonal-decor-layer"
      data-testid="seasonal-decor-layer"
      data-season={season}
      aria-hidden="true"
      sx={{
        position: 'fixed',
        inset: 0,
        pointerEvents: 'none',
        zIndex: 1249,
        overflow: 'hidden',
      }}
    >
      <Suspense fallback={null}>
        {season === 'christmas' && <ChristmasDecor isLight={isLight} />}
        {season === 'hari_raya' && <HariRayaDecor isLight={isLight} />}
        {season === 'chinese_new_year' && <CnyDecor isLight={isLight} />}
        {season === 'deepavali' && <DeepavaliDecor isLight={isLight} />}
        {season === 'new_year' && <NewYearDecor isLight={isLight} />}
        {season === 'merdeka' && <MerdekaDecor isLight={isLight} />}
      </Suspense>
    </Box>
  );
}
