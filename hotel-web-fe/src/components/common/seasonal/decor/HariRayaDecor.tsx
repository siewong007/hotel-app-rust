import { Box } from '@mui/material';
import { VolumetricFairyStrip } from './shared';

function MashrabiyaCorner({ side, isLight }: { side: 'left' | 'right'; isLight: boolean }) {
  const foil = isLight ? '#8a681f' : '#e6c572';
  const emerald = isLight ? '#186b49' : '#58c796';
  const maskId = `sdl-raya-mask-${side}`;
  const xShift = side === 'right' ? 170 : 0;

  return (
    <Box
      component="svg"
      viewBox="0 0 170 110"
      sx={{
        position: 'absolute',
        top: 0,
        [side]: 0,
        width: { xs: 120, sm: 168 },
        height: { xs: 78, sm: 108 },
        opacity: isLight ? 0.36 : 0.44,
      }}
    >
      <defs>
        <radialGradient id={maskId} cx={side === 'left' ? '12%' : '88%'} cy="10%" r="85%">
          <stop offset="0%" stopColor="#ffffff" stopOpacity="1" />
          <stop offset="65%" stopColor="#ffffff" stopOpacity="0.45" />
          <stop offset="100%" stopColor="#ffffff" stopOpacity="0" />
        </radialGradient>
        <mask id={`${maskId}-m`}>
          <rect width="170" height="110" fill={`url(#${maskId})`} />
        </mask>
      </defs>
      <g mask={`url(#${maskId}-m)`} transform={`translate(${xShift}, 0) scale(${side === 'right' ? -1 : 1}, 1)`}>
        <g transform="translate(38, 34)" fill="none" stroke={foil} strokeWidth="0.72">
          <circle r="38" strokeDasharray="3 3" />
          <circle r="24" stroke={emerald} />
          {[0, 45, 90, 135].map((deg) => (
            <rect
              key={deg}
              x="-24"
              y="-24"
              width="48"
              height="48"
              transform={`rotate(${deg})`}
              rx="2"
            />
          ))}
          {[0, 30, 60, 90, 120, 150].map((deg) => (
            <ellipse key={deg} cx="0" cy="0" rx="14" ry="4" transform={`rotate(${deg})`} stroke={emerald} />
          ))}
        </g>
      </g>
    </Box>
  );
}

function FanoosCorner({ side, isLight }: { side: 'left' | 'right'; isLight: boolean }) {
  const brass = isLight ? '#9c721f' : '#e6c270';
  const glassGlowId = `sdl-raya-glow-${side}`;

  return (
    <Box
      component="svg"
      viewBox="0 0 64 96"
      className={side === 'left' ? 'seasonal-sway' : 'seasonal-sway-reverse'}
      sx={{
        position: 'absolute',
        top: 2,
        [side]: { xs: 8, sm: 22 },
        width: { xs: 42, sm: 54 },
        height: { xs: 62, sm: 80 },
        opacity: isLight ? 0.86 : 0.94,
      }}
    >
      <defs>
        <radialGradient id={glassGlowId} cx="50%" cy="52%" r="55%">
          <stop offset="0%" stopColor="#fff8d6" />
          <stop offset="35%" stopColor="#f5c458" stopOpacity="0.92" />
          <stop offset="72%" stopColor="#3cb380" stopOpacity="0.58" />
          <stop offset="100%" stopColor="#144d35" stopOpacity="0.2" />
        </radialGradient>
      </defs>
      <line x1="32" y1="0" x2="32" y2="14" stroke={brass} strokeWidth="1.2" />
      <circle cx="32" cy="16" r="2.6" fill="none" stroke={brass} strokeWidth="1.3" />
      <path d="M22,29 Q32,16 42,29 Z" fill={brass} />
      <polygon points="21,29 43,29 40,58 24,58" fill={`url(#${glassGlowId})`} stroke={brass} strokeWidth="1.5" />
      <path d="M27,54 L27,39 Q32,33 37,39 L37,54" fill="none" stroke={brass} strokeWidth="1.2" opacity="0.88" />
      <line x1="20" y1="29" x2="44" y2="29" stroke={brass} strokeWidth="2" strokeLinecap="round" />
      <line x1="22" y1="58" x2="42" y2="58" stroke={brass} strokeWidth="2" strokeLinecap="round" />
      <g transform="translate(32, 72)">
        <line x1="0" y1="-14" x2="0" y2="-7" stroke={brass} strokeWidth="1.2" />
        <polygon points="0,-7 8,1 0,9 -8,1" fill="#2b9466" stroke={brass} strokeWidth="1.1" />
        <line x1="-4" y1="-3" x2="4" y2="5" stroke={brass} strokeWidth="0.9" />
        <line x1="4" y1="-3" x2="-4" y2="5" stroke={brass} strokeWidth="0.9" />
      </g>
    </Box>
  );
}

export default function HariRayaDecor({ isLight }: { isLight: boolean }) {
  const moonColor = isLight ? '#a67b22' : '#f4d587';

  return (
    <>
      <Box
        component="svg"
        viewBox="0 0 1440 46"
        preserveAspectRatio="none"
        sx={{ position: 'absolute', top: 0, left: 0, width: '100%', height: 42 }}
      >
        <path
          d="M0,4 Q180,28 360,7 Q540,28 720,7 Q900,28 1080,7 Q1260,28 1440,4"
          fill="none"
          stroke={isLight ? 'rgba(138, 102, 26, 0.42)' : 'rgba(222, 192, 120, 0.45)'}
          strokeWidth="1.2"
        />
        <VolumetricFairyStrip
          colors={['#f4cf75', '#68dbab', '#fff2c2']}
          yAt={(i) => (i % 2 === 0 ? 15 : 21)}
          gradIdPrefix="sdl-raya"
        />
      </Box>

      <MashrabiyaCorner side="left" isLight={isLight} />
      <MashrabiyaCorner side="right" isLight={isLight} />
      <FanoosCorner side="left" isLight={isLight} />
      <FanoosCorner side="right" isLight={isLight} />

      <Box
        component="svg"
        viewBox="0 0 72 72"
        className="seasonal-aura-pulse"
        sx={{
          position: 'absolute',
          top: { xs: 56, sm: 62 },
          right: { xs: 52, sm: 78 },
          width: { xs: 36, sm: 46 },
          height: { xs: 36, sm: 46 },
          opacity: isLight ? 0.65 : 0.82,
        }}
      >
        <defs>
          <radialGradient id="sdl-raya-halo" cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor={moonColor} stopOpacity="0.34" />
            <stop offset="100%" stopColor={moonColor} stopOpacity="0" />
          </radialGradient>
        </defs>
        <circle cx="36" cy="36" r="32" fill="url(#sdl-raya-halo)" />
        <path d="M40,14 A19,19 0 1,0 54,46 A15,15 0 1,1 40,14 Z" fill={moonColor} />
        <path d="M48,22 L49.6,26.4 L54,28 L49.6,29.6 L48,34 L46.4,29.6 L42,28 L46.4,26.4 Z" fill={moonColor} />
      </Box>
    </>
  );
}
