import { Box } from '@mui/material';

interface MinimalistAtmosphereProps {
  topGlow: string;
  bottomGlow?: string;
  hairlineStops: readonly [string, string, string];
  gradId: string;
}

/**
 * Shared ultra-lightweight vector atmospheric backdrop rendered behind all UI
 * (`zIndex: -1` inside `SeasonalDecorLayer`). Uses resolution-independent CSS
 * gradients and a 1px vector hairline with zero opaque shapes.
 */
export function MinimalistAtmosphere({
  topGlow,
  bottomGlow,
  hairlineStops,
  gradId,
}: MinimalistAtmosphereProps) {
  return (
    <>
      <Box
        sx={{
          position: 'absolute',
          top: 0,
          left: 0,
          right: 0,
          height: 120,
          background: `radial-gradient(ellipse 75% 100% at 50% 0%, ${topGlow} 0%, rgba(0, 0, 0, 0) 100%)`,
        }}
      />
      <Box
        component="svg"
        viewBox="0 0 1440 4"
        preserveAspectRatio="none"
        sx={{ position: 'absolute', top: 0, left: 0, width: '100%', height: 2 }}
      >
        <defs>
          <linearGradient id={gradId} x1="0%" y1="0%" x2="100%" y2="0%">
            <stop offset="0%" stopColor={hairlineStops[0]} stopOpacity="0" />
            <stop offset="30%" stopColor={hairlineStops[0]} stopOpacity="0.45" />
            <stop offset="50%" stopColor={hairlineStops[1]} stopOpacity="0.65" />
            <stop offset="70%" stopColor={hairlineStops[2]} stopOpacity="0.45" />
            <stop offset="100%" stopColor={hairlineStops[2]} stopOpacity="0" />
          </linearGradient>
        </defs>
        <rect x="0" y="0" width="1440" height="2" fill={`url(#${gradId})`} />
      </Box>
      {bottomGlow && (
        <Box
          sx={{
            position: 'absolute',
            bottom: 0,
            left: 0,
            right: 0,
            height: 72,
            background: `linear-gradient(0deg, ${bottomGlow} 0%, rgba(0, 0, 0, 0) 100%)`,
          }}
        />
      )}
    </>
  );
}
