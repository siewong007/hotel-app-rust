import { Box } from '@mui/material';
import { FAIRY_SPANS } from './shared';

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
      <g className="seasonal-flame-flicker" style={{ transformOrigin: '40px 38px' }}>
        <path d="M40,9 C46,20 48,30 40,38 C32,30 34,20 40,9 Z" fill="#ff8f1f" opacity="0.92" />
        <path d="M40,16 C44,23 45,31 40,37 C35,31 36,23 40,16 Z" fill="#ffe175" />
        <ellipse cx="40" cy="31" rx="2.1" ry="4.2" fill="#e6f6ff" opacity="0.9" />
      </g>
      <path d="M16,40 Q40,46 64,40 Q56,56 40,56 Q24,56 16,40 Z" fill={`url(#${brassId})`} stroke="#f4c772" strokeWidth="1" />
      <ellipse cx="40" cy="40" rx="24" ry="3.8" fill="#4f2209" stroke="#f0bb60" strokeWidth="1" />
      <ellipse cx="40" cy="40" rx="16" ry="2.2" fill="#ffca68" opacity="0.45" />
    </Box>
  );
}

export default function DeepavaliDecor({ isLight }: { isLight: boolean }) {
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
