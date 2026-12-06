import { Box } from '@mui/material';
import { MinimalistAtmosphere } from './shared';

export default function ChristmasDecor({ isLight }: { isLight: boolean }) {
  const arcColor = isLight ? 'rgba(27, 94, 134, 0.14)' : 'rgba(147, 211, 244, 0.14)';
  return (
    <>
      <MinimalistAtmosphere
        gradId="sdl-xmas-horizon"
        topGlow={isLight ? 'rgba(27, 94, 134, 0.08)' : 'rgba(147, 211, 244, 0.09)'}
        bottomGlow={isLight ? 'rgba(176, 212, 236, 0.12)' : 'rgba(147, 211, 244, 0.05)'}
        hairlineStops={['#93d3f4', '#ffffff', '#e06c75']}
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
        <circle cx="180" cy="0" r="140" fill="none" stroke={arcColor} strokeWidth="0.75" strokeDasharray="3 6" />
        <circle cx="180" cy="0" r="96" fill="none" stroke={arcColor} strokeWidth="0.6" />
      </Box>
    </>
  );
}
