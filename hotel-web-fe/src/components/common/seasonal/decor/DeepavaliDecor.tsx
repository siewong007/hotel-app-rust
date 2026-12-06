import { Box } from '@mui/material';
import { MinimalistAtmosphere } from './shared';

export default function DeepavaliDecor({ isLight }: { isLight: boolean }) {
  const mandalaColor = isLight ? 'rgba(109, 46, 143, 0.12)' : 'rgba(240, 174, 82, 0.14)';
  return (
    <>
      <MinimalistAtmosphere
        gradId="sdl-deep-horizon"
        topGlow={isLight ? 'rgba(109, 46, 143, 0.07)' : 'rgba(240, 174, 82, 0.09)'}
        bottomGlow={isLight ? 'rgba(240, 174, 82, 0.07)' : 'rgba(196, 140, 232, 0.05)'}
        hairlineStops={['#f4be68', '#cfa0ec', '#f4be68']}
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
        <g transform="translate(154, 26)" fill="none" stroke={mandalaColor} strokeWidth="0.7">
          <circle r="96" strokeDasharray="3 5" />
          <circle r="64" />
          {[0, 45, 90, 135].map((deg) => (
            <ellipse key={deg} cx="0" cy="0" rx="52" ry="14" transform={`rotate(${deg})`} />
          ))}
        </g>
      </Box>
    </>
  );
}
