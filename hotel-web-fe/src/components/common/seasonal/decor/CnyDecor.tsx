import { Box } from '@mui/material';
import { MinimalistAtmosphere } from './shared';

export default function CnyDecor({ isLight }: { isLight: boolean }) {
  const ringColor = isLight ? 'rgba(166, 38, 44, 0.12)' : 'rgba(227, 180, 90, 0.14)';
  return (
    <>
      <MinimalistAtmosphere
        gradId="sdl-cny-horizon"
        topGlow={isLight ? 'rgba(166, 38, 44, 0.07)' : 'rgba(227, 180, 90, 0.09)'}
        hairlineStops={['#e86b70', '#f2c35b', '#e86b70']}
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
        <circle cx="152" cy="28" r="78" fill="none" stroke={ringColor} strokeWidth="0.8" />
        <circle cx="152" cy="28" r="54" fill="none" stroke={ringColor} strokeWidth="0.6" strokeDasharray="4 4" />
      </Box>
    </>
  );
}
