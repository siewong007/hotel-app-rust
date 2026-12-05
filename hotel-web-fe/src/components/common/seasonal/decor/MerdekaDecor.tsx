import { Box } from '@mui/material';
import { VolumetricFairyStrip } from './shared';

function MerdekaRibbonCorner({ side, isLight }: { side: 'left' | 'right'; isLight: boolean }) {
  const blue = isLight ? '#143b87' : '#4a7be0';
  const crimson = isLight ? '#a61f31' : '#dc4252';
  const gold = isLight ? '#b88212' : '#f0c24b';

  return (
    <Box
      component="svg"
      viewBox="0 0 150 96"
      sx={{
        position: 'absolute',
        top: 0,
        [side]: 0,
        width: { xs: 108, sm: 148 },
        height: { xs: 68, sm: 94 },
        opacity: isLight ? 0.72 : 0.85,
        transform: side === 'right' ? 'scaleX(-1)' : undefined,
      }}
    >
      <path d="M0,0 C48,14 96,8 144,20" fill="none" stroke={blue} strokeWidth="4" strokeLinecap="round" opacity="0.85" />
      <path d="M0,10 C42,24 88,16 132,30" fill="none" stroke={crimson} strokeWidth="3.2" strokeLinecap="round" opacity="0.82" />
      <path d="M0,19 C36,33 78,24 118,38" fill="none" stroke={gold} strokeWidth="2.4" strokeLinecap="round" opacity="0.9" />
      <g transform="translate(26, 44)" fill={gold}>
        <path d="M0,-12 L2.8,-3.8 L11.4,-3.8 L4.4,1.2 L7.1,9.5 L0,4.5 L-7.1,9.5 L-4.4,1.2 L-11.4,-3.8 L-2.8,-3.8 Z" />
      </g>
    </Box>
  );
}

export default function MerdekaDecor({ isLight }: { isLight: boolean }) {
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
          stroke={isLight ? 'rgba(20, 59, 135, 0.42)' : 'rgba(240, 194, 75, 0.5)'}
          strokeWidth="1.2"
        />
        <VolumetricFairyStrip
          colors={['#f0c24b', '#80aeff', '#ef5a68', '#ffffff']}
          yAt={(i) => (i % 2 === 0 ? 14 : 20)}
          gradIdPrefix="sdl-merdeka"
        />
      </Box>
      <MerdekaRibbonCorner side="left" isLight={isLight} />
      <MerdekaRibbonCorner side="right" isLight={isLight} />
    </>
  );
}
