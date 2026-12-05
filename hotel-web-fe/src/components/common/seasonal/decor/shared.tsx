export const FAIRY_SPANS = [
  42, 118, 206, 304, 412, 526, 646, 720, 794, 914, 1028, 1136, 1234, 1322, 1398,
];

export function VolumetricFairyStrip({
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
