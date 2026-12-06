import { Box } from '@mui/material';
import { MinimalistAtmosphere } from './shared';

export default function HariRayaDecor({ isLight }: { isLight: boolean }) {
  const latticeColor = isLight ? 'rgba(20, 107, 72, 0.13)' : 'rgba(110, 217, 170, 0.14)';
  const goldColor = isLight ? 'rgba(123, 93, 30, 0.13)' : 'rgba(241, 210, 138, 0.14)';

  return (
    <>
      <MinimalistAtmosphere
        gradId="sdl-raya-horizon"
        topGlow={isLight ? 'rgba(20, 107, 72, 0.08)' : 'rgba(88, 199, 150, 0.09)'}
        hairlineStops={['#6ed9aa', '#f1d28a', '#6ed9aa']}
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
        <g transform="translate(160, 20)" fill="none">
          <circle r="110" stroke={latticeColor} strokeWidth="0.7" strokeDasharray="3 5" />
          <rect x="-54" y="-54" width="108" height="108" stroke={goldColor} strokeWidth="0.65" />
          <rect x="-54" y="-54" width="108" height="108" transform="rotate(45)" stroke={latticeColor} strokeWidth="0.65" />
        </g>
      </Box>
    </>
  );
}
