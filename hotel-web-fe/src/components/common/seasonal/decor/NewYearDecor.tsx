import { Box } from '@mui/material';
import { MinimalistAtmosphere } from './shared';

export default function NewYearDecor({ isLight }: { isLight: boolean }) {
  const rayColor = isLight ? 'rgba(127, 91, 18, 0.14)' : 'rgba(226, 190, 104, 0.16)';
  return (
    <>
      <MinimalistAtmosphere
        gradId="sdl-nye-horizon"
        topGlow={isLight ? 'rgba(127, 91, 18, 0.07)' : 'rgba(226, 190, 104, 0.09)'}
        hairlineStops={['#e2be68', '#fff4d1', '#9bb2e0']}
      />
      <Box
        component="svg"
        viewBox="0 0 180 180"
        sx={{
          position: 'absolute',
          top: 0,
          right: 0,
          width: { xs: 110, sm: 160 },
          height: { xs: 110, sm: 160 },
        }}
      >
        <circle cx="180" cy="0" r="132" fill="none" stroke={rayColor} strokeWidth="0.75" />
        <line x1="180" y1="0" x2="62" y2="118" stroke={rayColor} strokeWidth="0.6" />
        <line x1="180" y1="0" x2="96" y2="144" stroke={rayColor} strokeWidth="0.5" />
      </Box>
    </>
  );
}
