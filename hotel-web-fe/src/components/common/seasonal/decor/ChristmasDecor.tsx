import { Box } from '@mui/material';
import { VolumetricFairyStrip } from './shared';

function PineCornerSprays({ side, isLight }: { side: 'left' | 'right'; isLight: boolean }) {
  const deepPine = isLight ? '#184b3c' : '#133d31';
  const midPine = isLight ? '#2a6b56' : '#26614d';
  const frostTip = isLight ? '#c2dff0' : '#d6ecf9';

  return (
    <Box
      component="svg"
      viewBox="0 0 220 90"
      sx={{
        position: 'absolute',
        top: 0,
        [side]: 0,
        width: { xs: 145, sm: 210 },
        height: { xs: 60, sm: 86 },
        opacity: isLight ? 0.72 : 0.86,
        transform: side === 'right' ? 'scaleX(-1)' : undefined,
      }}
    >
      <g>
        <path
          d="M-6,4 Q62,22 142,10 M18,12 Q58,36 106,38 M44,16 Q82,30 124,24"
          fill="none"
          stroke={deepPine}
          strokeWidth="3.2"
          strokeLinecap="round"
        />
        {[
          { x: 18, y: 12, a: 18, s: 1 },
          { x: 42, y: 18, a: 28, s: 0.92 },
          { x: 68, y: 17, a: 14, s: 0.9 },
          { x: 96, y: 14, a: 8, s: 0.82 },
          { x: 126, y: 11, a: 4, s: 0.72 },
          { x: 56, y: 28, a: 42, s: 0.8 },
          { x: 86, y: 31, a: 32, s: 0.74 },
        ].map((n) => (
          <g key={`${n.x}-${n.y}`} transform={`translate(${n.x}, ${n.y}) rotate(${n.a}) scale(${n.s})`}>
            <path d="M0,0 L16,-9 M0,0 L20,-3 M0,0 L18,6 M0,0 L12,12" stroke={midPine} strokeWidth="1.5" strokeLinecap="round" />
            <path d="M9,-5 L16,-9 M11,-2 L20,-3 M10,3 L18,6" stroke={frostTip} strokeWidth="0.9" strokeLinecap="round" opacity={0.78} />
          </g>
        ))}
      </g>
    </Box>
  );
}

export default function ChristmasDecor({ isLight }: { isLight: boolean }) {
  const mistTop = isLight ? 'rgba(124, 174, 210, 0.12)' : 'rgba(147, 211, 244, 0.08)';
  const mistBottom = isLight ? 'rgba(176, 212, 236, 0.24)' : 'rgba(206, 235, 252, 0.09)';

  return (
    <>
      <Box
        sx={{
          position: 'absolute',
          top: 0,
          left: 0,
          right: 0,
          height: 76,
          background: `linear-gradient(180deg, ${mistTop} 0%, rgba(0, 0, 0, 0) 100%)`,
        }}
      />

      <Box
        component="svg"
        viewBox="0 0 1440 48"
        preserveAspectRatio="none"
        sx={{ position: 'absolute', top: 0, left: 0, width: '100%', height: 46 }}
      >
        <defs>
          <linearGradient id="sdl-xmas-wire" x1="0%" y1="0%" x2="100%" y2="0%">
            <stop offset="0%" stopColor="#d9b572" stopOpacity="0.65" />
            <stop offset="50%" stopColor="#b8dce8" stopOpacity="0.35" />
            <stop offset="100%" stopColor="#d9b572" stopOpacity="0.65" />
          </linearGradient>
        </defs>
        <path
          d="M0,3 Q180,32 360,8 Q540,30 720,9 Q900,30 1080,8 Q1260,32 1440,3"
          fill="none"
          stroke="url(#sdl-xmas-wire)"
          strokeWidth="1.2"
        />
        <VolumetricFairyStrip
          colors={['#fff4cf', '#d4effc', '#e6b865']}
          yAt={(i) => (i % 2 === 0 ? 15 : 22)}
          gradIdPrefix="sdl-xmas"
        />
      </Box>

      <PineCornerSprays side="left" isLight={isLight} />
      <PineCornerSprays side="right" isLight={isLight} />

      <Box
        component="svg"
        viewBox="0 0 56 80"
        className="seasonal-sway"
        sx={{
          position: 'absolute',
          top: 2,
          left: { xs: 8, sm: 22 },
          width: { xs: 36, sm: 46 },
          height: { xs: 52, sm: 66 },
          opacity: isLight ? 0.84 : 0.92,
        }}
      >
        <defs>
          <radialGradient id="sdl-xmas-ruby" cx="35%" cy="32%" r="65%">
            <stop offset="0%" stopColor="#ffd7dc" />
            <stop offset="28%" stopColor="#d94a58" />
            <stop offset="78%" stopColor="#7a1b26" />
            <stop offset="100%" stopColor="#4c0d15" />
          </radialGradient>
          <linearGradient id="sdl-xmas-cap" x1="0%" y1="0%" x2="100%" y2="0%">
            <stop offset="0%" stopColor="#9d7432" />
            <stop offset="50%" stopColor="#f4dc9e" />
            <stop offset="100%" stopColor="#9d7432" />
          </linearGradient>
        </defs>
        <line x1="28" y1="0" x2="28" y2="21" stroke="#e4c583" strokeWidth="1" opacity="0.85" />
        <rect x="23" y="20" width="10" height="5" rx="1.4" fill="url(#sdl-xmas-cap)" />
        <circle cx="28" cy="42" r="16" fill="url(#sdl-xmas-ruby)" />
        <ellipse cx="22" cy="35" rx="4.5" ry="2.6" transform="rotate(-28 22 35)" fill="#ffffff" opacity="0.38" />
        <path
          d="M28,34 L28,50 M21,38 L35,46 M35,38 L21,46"
          stroke="#f8e3ae"
          strokeWidth="1"
          strokeLinecap="round"
          opacity="0.72"
        />
      </Box>

      <Box
        component="svg"
        viewBox="0 0 56 84"
        className="seasonal-sway-reverse"
        sx={{
          position: 'absolute',
          top: 2,
          right: { xs: 8, sm: 22 },
          width: { xs: 36, sm: 46 },
          height: { xs: 54, sm: 68 },
          opacity: isLight ? 0.84 : 0.92,
        }}
      >
        <defs>
          <radialGradient id="sdl-xmas-champ" cx="35%" cy="32%" r="68%">
            <stop offset="0%" stopColor="#ffffff" />
            <stop offset="32%" stopColor="#ebd197" />
            <stop offset="82%" stopColor="#9e7430" />
            <stop offset="100%" stopColor="#694816" />
          </radialGradient>
        </defs>
        <line x1="28" y1="0" x2="28" y2="19" stroke="#e4c583" strokeWidth="1" opacity="0.85" />
        <rect x="23" y="18" width="10" height="5" rx="1.4" fill="url(#sdl-xmas-cap)" />
        <path
          d="M28,23 C39,34 43,45 40,56 C37,64 32,70 28,74 C24,70 19,64 16,56 C13,45 17,34 28,23 Z"
          fill="url(#sdl-xmas-champ)"
        />
        <ellipse cx="23" cy="39" rx="3.4" ry="5.5" transform="rotate(-12 23 39)" fill="#ffffff" opacity="0.4" />
        <path d="M18,46 Q28,52 38,46" fill="none" stroke="#fff7dc" strokeWidth="1" opacity="0.7" />
      </Box>

      <Box
        sx={{
          position: 'absolute',
          bottom: 0,
          left: 0,
          right: 0,
          height: 28,
          background: `linear-gradient(0deg, ${mistBottom} 0%, rgba(0, 0, 0, 0) 100%)`,
        }}
      />
    </>
  );
}
