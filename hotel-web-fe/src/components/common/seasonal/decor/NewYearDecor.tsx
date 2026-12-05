import { Box } from '@mui/material';
import { VolumetricFairyStrip } from './shared';

function StarburstMedallion({ side, isLight }: { side: 'left' | 'right'; isLight: boolean }) {
  const gold = isLight ? '#7f5b12' : '#e2be68';
  const glowId = `sdl-nye-glow-${side}`;

  return (
    <Box
      component="svg"
      viewBox="0 0 72 72"
      className={side === 'left' ? 'seasonal-sway' : 'seasonal-sway-reverse'}
      sx={{
        position: 'absolute',
        top: 6,
        [side]: { xs: 8, sm: 22 },
        width: { xs: 42, sm: 54 },
        height: { xs: 42, sm: 54 },
        opacity: isLight ? 0.78 : 0.9,
      }}
    >
      <defs>
        <radialGradient id={glowId} cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor="#fff7d6" stopOpacity="0.7" />
          <stop offset="55%" stopColor={gold} stopOpacity="0.28" />
          <stop offset="100%" stopColor={gold} stopOpacity="0" />
        </radialGradient>
      </defs>
      <circle cx="36" cy="36" r="32" fill={`url(#${glowId})`} />
      <g transform="translate(36,36)" stroke={gold} strokeLinecap="round" fill="none">
        <line x1="0" y1="-22" x2="0" y2="22" strokeWidth="1.4" />
        <line x1="-22" y1="0" x2="22" y2="0" strokeWidth="1.4" />
        <line x1="-14" y1="-14" x2="14" y2="14" strokeWidth="1" opacity="0.85" />
        <line x1="14" y1="-14" x2="-14" y2="14" strokeWidth="1" opacity="0.85" />
        <circle r="4.2" fill="#fff4d1" stroke={gold} strokeWidth="1" />
      </g>
    </Box>
  );
}

export default function NewYearDecor({ isLight }: { isLight: boolean }) {
  return (
    <>
      <Box
        component="svg"
        viewBox="0 0 1440 44"
        preserveAspectRatio="none"
        sx={{ position: 'absolute', top: 0, left: 0, width: '100%', height: 42 }}
      >
        <path
          d="M0,4 Q180,26 360,6 Q540,26 720,6 Q900,26 1080,6 Q1260,26 1440,4"
          fill="none"
          stroke={isLight ? 'rgba(127, 91, 18, 0.42)' : 'rgba(226, 190, 104, 0.52)'}
          strokeWidth="1.2"
        />
        <VolumetricFairyStrip
          colors={['#fff6d6', '#e2be68', '#9bb2e0']}
          yAt={(i) => (i % 2 === 0 ? 14 : 20)}
          gradIdPrefix="sdl-nye"
        />
      </Box>
      <StarburstMedallion side="left" isLight={isLight} />
      <StarburstMedallion side="right" isLight={isLight} />
    </>
  );
}
