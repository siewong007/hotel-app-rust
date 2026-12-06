import { Box } from '@mui/material';
import { MinimalistAtmosphere } from './shared';

export default function MerdekaDecor({ isLight }: { isLight: boolean }) {
  const arcColor = isLight ? 'rgba(20, 59, 135, 0.13)' : 'rgba(240, 194, 75, 0.14)';
  return (
    <>
      <MinimalistAtmosphere
        gradId="sdl-merdeka-horizon"
        topGlow={isLight ? 'rgba(20, 59, 135, 0.07)' : 'rgba(240, 194, 75, 0.09)'}
        hairlineStops={['#f0c24b', '#80aeff', '#ef5a68']}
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
        <path d="M40,0 Q110,55 180,82" fill="none" stroke={arcColor} strokeWidth="0.9" />
        <path d="M72,0 Q132,42 180,62" fill="none" stroke={arcColor} strokeWidth="0.65" />
      </Box>
    </>
  );
}
