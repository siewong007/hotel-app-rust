import { Box } from '@mui/material';
import { VolumetricFairyStrip } from './shared';

function PalaceLanternCorner({
  side,
  isLight,
}: {
  side: 'left' | 'right';
  isLight: boolean;
}) {
  const gold = isLight ? '#c2861c' : '#f2c35b';
  const jade = isLight ? '#18754f' : '#52c492';
  const silkGradId = `sdl-cny-silk-${side}`;
  const haloGradId = `sdl-cny-halo-${side}`;

  return (
    <Box
      component="svg"
      viewBox="0 0 76 112"
      className={side === 'left' ? 'seasonal-sway' : 'seasonal-sway-reverse'}
      sx={{
        position: 'absolute',
        top: 2,
        [side]: { xs: 4, sm: 18 },
        width: { xs: 46, sm: 60 },
        height: { xs: 68, sm: 88 },
        opacity: isLight ? 0.88 : 0.95,
      }}
    >
      <defs>
        <radialGradient id={haloGradId} cx="50%" cy="42%" r="50%">
          <stop offset="0%" stopColor="#ff684a" stopOpacity={isLight ? '0.24' : '0.4'} />
          <stop offset="100%" stopColor="#ff684a" stopOpacity="0" />
        </radialGradient>
        <radialGradient id={silkGradId} cx="50%" cy="45%" r="56%">
          <stop offset="0%" stopColor="#ffd180" />
          <stop offset="32%" stopColor="#e83b42" />
          <stop offset="78%" stopColor="#b01822" />
          <stop offset="100%" stopColor="#690b12" />
        </radialGradient>
      </defs>
      <circle cx="38" cy="44" r="36" fill={`url(#${haloGradId})`} />
      <line x1="38" y1="0" x2="38" y2="12" stroke={gold} strokeWidth="1.6" />
      <circle cx="38" cy="14" r="3" fill={jade} stroke={gold} strokeWidth="0.9" />
      <rect x="26" y="18" width="24" height="5" rx="2" fill={gold} />
      <ellipse cx="38" cy="42" rx="22" ry="21" fill={`url(#${silkGradId})`} stroke={gold} strokeWidth="1.2" />
      <ellipse cx="38" cy="42" rx="14" ry="21" fill="none" stroke="#850e17" strokeWidth="1" opacity="0.55" />
      <ellipse cx="38" cy="42" rx="6" ry="21" fill="none" stroke="#ffd27d" strokeWidth="0.8" opacity="0.4" />
      <polygon points="38,34 45,42 38,50 31,42" fill="none" stroke={gold} strokeWidth="1.4" opacity="0.9" />
      <rect x="27" y="61" width="22" height="5" rx="2" fill={gold} />
      {[-5, -2.5, 0, 2.5, 5].map((dx) => (
        <line
          key={dx}
          x1={38 + dx * 0.7}
          y1="66"
          x2={38 + dx}
          y2={dx === 0 ? 98 : 92}
          stroke={dx === 0 ? '#e03e44' : gold}
          strokeWidth={dx === 0 ? 1.8 : 1.1}
          strokeLinecap="round"
        />
      ))}
    </Box>
  );
}

function InkWashPlumBranch({ isLight }: { isLight: boolean }) {
  const bark = isLight ? 'rgba(68, 30, 26, 0.56)' : 'rgba(182, 134, 114, 0.52)';
  const petalOuter = isLight ? '#d13b4a' : '#f27983';
  const petalInner = isLight ? '#ffdce0' : '#ffe6ea';

  return (
    <Box
      component="svg"
      viewBox="0 0 210 96"
      sx={{
        position: 'absolute',
        top: 4,
        right: { xs: 42, sm: 68 },
        width: { xs: 132, sm: 190 },
        height: { xs: 58, sm: 84 },
        opacity: isLight ? 0.72 : 0.8,
      }}
    >
      <defs>
        <radialGradient id="sdl-cny-petal" cx="50%" cy="65%" r="65%">
          <stop offset="0%" stopColor={petalInner} />
          <stop offset="100%" stopColor={petalOuter} />
        </radialGradient>
      </defs>
      <path
        d="M208,6 C168,18 134,20 96,34 C66,45 42,46 14,62 M138,23 C118,40 100,52 76,68 M90,36 C74,28 58,24 38,24"
        fill="none"
        stroke={bark}
        strokeWidth="2.6"
        strokeLinecap="round"
      />
      {[
        { x: 158, y: 17, r: 6 },
        { x: 120, y: 27, r: 7.5 },
        { x: 88, y: 37, r: 6.5 },
        { x: 56, y: 26, r: 5 },
        { x: 94, y: 56, r: 5.5 },
        { x: 32, y: 54, r: 6.2 },
      ].map((b) => (
        <g key={`${b.x}-${b.y}`} transform={`translate(${b.x}, ${b.y})`}>
          {[0, 72, 144, 216, 288].map((deg) => (
            <ellipse
              key={deg}
              cx="0"
              cy={-b.r * 0.65}
              rx={b.r * 0.48}
              ry={b.r * 0.72}
              fill="url(#sdl-cny-petal)"
              transform={`rotate(${deg})`}
              opacity={0.9}
            />
          ))}
          <circle cx="0" cy="0" r={b.r * 0.28} fill="#f7d572" />
        </g>
      ))}
    </Box>
  );
}

export default function CnyDecor({ isLight }: { isLight: boolean }) {
  return (
    <>
      <Box
        component="svg"
        viewBox="0 0 1440 44"
        preserveAspectRatio="none"
        sx={{ position: 'absolute', top: 0, left: 0, width: '100%', height: 40 }}
      >
        <path
          d="M0,4 Q180,26 360,6 Q540,26 720,6 Q900,26 1080,6 Q1260,26 1440,4"
          fill="none"
          stroke={isLight ? 'rgba(182, 118, 22, 0.45)' : 'rgba(235, 185, 86, 0.5)'}
          strokeWidth="1.2"
        />
        <VolumetricFairyStrip
          colors={['#f4c762', '#ff696e', '#ffe9a3']}
          yAt={(i) => (i % 2 === 0 ? 14 : 20)}
          gradIdPrefix="sdl-cny"
        />
      </Box>

      <InkWashPlumBranch isLight={isLight} />
      <PalaceLanternCorner side="left" isLight={isLight} />
      <PalaceLanternCorner side="right" isLight={isLight} />
    </>
  );
}
