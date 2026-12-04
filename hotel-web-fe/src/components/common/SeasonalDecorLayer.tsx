import { Box } from '@mui/material';
import type { SeasonalTheme } from '../../theme/seasons';

export type FestiveSeason = Exclude<SeasonalTheme, 'normal'>;

interface SeasonalDecorLayerProps {
  season: FestiveSeason;
  isLight: boolean;
}

const FAIRY_SPANS = [42, 118, 206, 304, 412, 526, 646, 720, 794, 914, 1028, 1136, 1234, 1322, 1398];

function VolumetricFairyStrip({
  colors,
  yAt,
  gradIdPrefix,
}: {
  colors: readonly string[];
  yAt: (index: number) => number;
  gradIdPrefix: string;
}) {
  return (
    <>
      <defs>
        {colors.map((color, idx) => (
          <radialGradient key={color} id={`${gradIdPrefix}-bulb-${idx}`} cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor="#ffffff" stopOpacity="0.95" />
            <stop offset="22%" stopColor={color} stopOpacity="0.88" />
            <stop offset="55%" stopColor={color} stopOpacity="0.28" />
            <stop offset="100%" stopColor={color} stopOpacity="0" />
          </radialGradient>
        ))}
      </defs>
      {FAIRY_SPANS.map((x, idx) => {
        const y = yAt(idx);
        const gradIdx = idx % colors.length;
        return (
          <g
            key={x}
            className="seasonal-bulb"
            style={{ animationDelay: `${((idx * 0.31) % 2.6).toFixed(2)}s` }}
          >
            <circle cx={x} cy={y} r={14} fill={`url(#${gradIdPrefix}-bulb-${gradIdx})`} />
            <circle cx={x} cy={y} r={2.2} fill="#fffdf7" opacity={0.95} />
          </g>
        );
      })}
    </>
  );
}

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

function ChristmasDecor({ isLight }: { isLight: boolean }) {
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

      {/* Left frosted ruby-glass bauble */}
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

      {/* Right frosted champagne crystal teardrop ornament */}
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

      {/* Feathered winter frost breath along bottom edge */}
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
      {/* Pierced-brass cupola */}
      <path d="M22,29 Q32,16 42,29 Z" fill={brass} />
      {/* Glowing lantern body */}
      <polygon points="21,29 43,29 40,58 24,58" fill={`url(#${glassGlowId})`} stroke={brass} strokeWidth="1.5" />
      <path d="M27,54 L27,39 Q32,33 37,39 L37,54" fill="none" stroke={brass} strokeWidth="1.2" opacity="0.88" />
      <line x1="20" y1="29" x2="44" y2="29" stroke={brass} strokeWidth="2" strokeLinecap="round" />
      <line x1="22" y1="58" x2="42" y2="58" stroke={brass} strokeWidth="2" strokeLinecap="round" />
      {/* Woven Songket Ketupat charm tucked below */}
      <g transform="translate(32, 72)">
        <line x1="0" y1="-14" x2="0" y2="-7" stroke={brass} strokeWidth="1.2" />
        <polygon points="0,-7 8,1 0,9 -8,1" fill="#2b9466" stroke={brass} strokeWidth="1.1" />
        <line x1="-4" y1="-3" x2="4" y2="5" stroke={brass} strokeWidth="0.9" />
        <line x1="4" y1="-3" x2="-4" y2="5" stroke={brass} strokeWidth="0.9" />
      </g>
    </Box>
  );
}

function HariRayaDecor({ isLight }: { isLight: boolean }) {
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

      {/* Luminous Hilal crescent & star emblem */}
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
      {/* Jade knot */}
      <circle cx="38" cy="14" r="3" fill={jade} stroke={gold} strokeWidth="0.9" />
      {/* Gold crown & base collars */}
      <rect x="26" y="18" width="24" height="5" rx="2" fill={gold} />
      <ellipse cx="38" cy="42" rx="22" ry="21" fill={`url(#${silkGradId})`} stroke={gold} strokeWidth="1.2" />
      {/* Silk ribs */}
      <ellipse cx="38" cy="42" rx="14" ry="21" fill="none" stroke="#850e17" strokeWidth="1" opacity="0.55" />
      <ellipse cx="38" cy="42" rx="6" ry="21" fill="none" stroke="#ffd27d" strokeWidth="0.8" opacity="0.4" />
      <polygon points="38,34 45,42 38,50 31,42" fill="none" stroke={gold} strokeWidth="1.4" opacity="0.9" />
      <rect x="27" y="61" width="22" height="5" rx="2" fill={gold} />
      {/* Multi-strand golden tassel */}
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

function ChineseNewYearDecor({ isLight }: { isLight: boolean }) {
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

function SculptedBrassDiya({
  side,
  isLight,
}: {
  side: 'left' | 'right';
  isLight: boolean;
}) {
  const bloomId = `sdl-deep-bloom-${side}`;
  const brassId = `sdl-deep-brass-${side}`;

  return (
    <Box
      component="svg"
      viewBox="0 0 80 68"
      sx={{
        position: 'absolute',
        bottom: 2,
        [side]: { xs: 6, sm: 20 },
        width: { xs: 54, sm: 70 },
        height: { xs: 46, sm: 60 },
        opacity: isLight ? 0.88 : 0.96,
      }}
    >
      <defs>
        <radialGradient id={bloomId} cx="50%" cy="40%" r="52%">
          <stop offset="0%" stopColor="#fff3b0" stopOpacity={isLight ? '0.45' : '0.62'} />
          <stop offset="45%" stopColor="#ff9e2c" stopOpacity={isLight ? '0.2' : '0.32'} />
          <stop offset="100%" stopColor="#ff9e2c" stopOpacity="0" />
        </radialGradient>
        <linearGradient id={brassId} x1="0%" y1="0%" x2="100%" y2="0%">
          <stop offset="0%" stopColor="#7a3e12" />
          <stop offset="42%" stopColor="#e5a94c" />
          <stop offset="70%" stopColor="#c77a26" />
          <stop offset="100%" stopColor="#69320c" />
        </linearGradient>
      </defs>
      <circle cx="40" cy="27" r="30" fill={`url(#${bloomId})`} />
      {/* 3-layer realistic flame */}
      <g className="seasonal-flame-flicker" style={{ transformOrigin: '40px 38px' }}>
        <path d="M40,9 C46,20 48,30 40,38 C32,30 34,20 40,9 Z" fill="#ff8f1f" opacity="0.92" />
        <path d="M40,16 C44,23 45,31 40,37 C35,31 36,23 40,16 Z" fill="#ffe175" />
        <ellipse cx="40" cy="31" rx="2.1" ry="4.2" fill="#e6f6ff" opacity="0.9" />
      </g>
      {/* Sculpted metallic diya bowl */}
      <path d="M16,40 Q40,46 64,40 Q56,56 40,56 Q24,56 16,40 Z" fill={`url(#${brassId})`} stroke="#f4c772" strokeWidth="1" />
      <ellipse cx="40" cy="40" rx="24" ry="3.8" fill="#4f2209" stroke="#f0bb60" strokeWidth="1" />
      <ellipse cx="40" cy="40" rx="16" ry="2.2" fill="#ffca68" opacity="0.45" />
    </Box>
  );
}

function DeepavaliDecor({ isLight }: { isLight: boolean }) {
  const mangoLeaf = isLight ? '#1c6b42' : '#35a66b';
  const marigoldGlow = isLight ? 'rgba(232, 132, 18, 0.85)' : 'rgba(255, 180, 56, 0.92)';
  const kolamStroke = isLight ? 'rgba(109, 46, 143, 0.34)' : 'rgba(218, 164, 245, 0.42)';

  return (
    <>
      <Box
        component="svg"
        viewBox="0 0 1440 48"
        preserveAspectRatio="none"
        sx={{ position: 'absolute', top: 0, left: 0, width: '100%', height: 44 }}
      >
        <defs>
          <radialGradient id="sdl-deep-marigold" cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor="#ffe184" />
            <stop offset="55%" stopColor={marigoldGlow} />
            <stop offset="100%" stopColor="#d9580a" stopOpacity="0" />
          </radialGradient>
        </defs>
        <path
          d="M0,4 Q180,26 360,6 Q540,26 720,6 Q900,26 1080,6 Q1260,26 1440,4"
          fill="none"
          stroke={isLight ? 'rgba(145, 88, 18, 0.45)' : 'rgba(240, 174, 82, 0.52)'}
          strokeWidth="1.2"
        />
        {FAIRY_SPANS.map((x, idx) => (
          <g key={x}>
            <path
              d={`M${x - 10},12 Q${x - 15},22 ${x - 10},31 Q${x - 5},22 ${x - 10},12 Z`}
              fill={mangoLeaf}
              opacity={0.68}
            />
            <circle
              cx={x}
              cy={idx % 2 === 0 ? 15 : 21}
              r={10}
              fill="url(#sdl-deep-marigold)"
              className="seasonal-bulb"
              style={{ animationDelay: `${((idx * 0.25) % 2.3).toFixed(2)}s` }}
            />
            <circle cx={x} cy={idx % 2 === 0 ? 15 : 21} r={3} fill="#ffdf7d" />
          </g>
        ))}
      </Box>

      {/* Fine-line Lotus Kolam / Mandala filigree in upper-right margin */}
      <Box
        component="svg"
        viewBox="0 0 110 110"
        className="seasonal-mandala-spin"
        sx={{
          position: 'absolute',
          top: { xs: 44, sm: 50 },
          right: { xs: 8, sm: 22 },
          width: { xs: 56, sm: 78 },
          height: { xs: 56, sm: 78 },
        }}
      >
        <defs>
          <radialGradient id="sdl-deep-kolam-mask" cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor="#ffffff" stopOpacity="1" />
            <stop offset="72%" stopColor="#ffffff" stopOpacity="0.58" />
            <stop offset="100%" stopColor="#ffffff" stopOpacity="0" />
          </radialGradient>
          <mask id="sdl-deep-km">
            <rect width="110" height="110" fill="url(#sdl-deep-kolam-mask)" />
          </mask>
        </defs>
        <g mask="url(#sdl-deep-km)" transform="translate(55, 55)" fill="none" stroke={kolamStroke} strokeWidth="0.8">
          <circle r="44" strokeDasharray="3 4" />
          <circle r="33" stroke="#f0ae52" strokeOpacity="0.45" />
          <circle r="18" />
          {[0, 30, 60, 90, 120, 150, 180, 210, 240, 270, 300, 330].map((deg) => (
            <path
              key={deg}
              d="M0,-18 C6,-26 6,-34 0,-42 C-6,-34 -6,-26 0,-18 Z"
              transform={`rotate(${deg})`}
            />
          ))}
          {[0, 45, 90, 135, 180, 225, 270, 315].map((deg) => (
            <ellipse key={deg} cx="0" cy="-10" rx="3" ry="7.5" transform={`rotate(${deg})`} stroke="#f0ae52" strokeOpacity="0.6" />
          ))}
          <circle r="4" fill="#f0ae52" stroke="none" opacity="0.65" />
        </g>
      </Box>

      <SculptedBrassDiya side="left" isLight={isLight} />
      <SculptedBrassDiya side="right" isLight={isLight} />
    </>
  );
}

/**
 * Fine-art shaded SVG edge and corner ornaments for active festive seasons.
 * Leaves the entire central workspace unobstructed and pointer-transparent.
 */
export function SeasonalDecorLayer({ season, isLight }: SeasonalDecorLayerProps) {
  return (
    <Box
      className="seasonal-decor-layer"
      data-testid="seasonal-decor-layer"
      data-season={season}
      aria-hidden="true"
      sx={{
        position: 'fixed',
        inset: 0,
        pointerEvents: 'none',
        zIndex: 1249,
        overflow: 'hidden',
      }}
    >
      {season === 'christmas' && <ChristmasDecor isLight={isLight} />}
      {season === 'hari_raya' && <HariRayaDecor isLight={isLight} />}
      {season === 'chinese_new_year' && <ChineseNewYearDecor isLight={isLight} />}
      {season === 'deepavali' && <DeepavaliDecor isLight={isLight} />}
    </Box>
  );
}
