import React, { useMemo } from 'react';
import { render_qr_svg_path } from '../../wasm/core-pkg/hotel_erp_core_wasm';
import { preloadErpWasm } from '../../wasm/erpWasmRuntime';
import { useErpWasmReady } from '../../hooks/useErpWasmReady';

export interface WasmQrCodeProps {
  value: string;
  size?: number;
  marginSize?: number;
  level?: 'L' | 'M' | 'Q' | 'H';
  title?: string;
  fgColor?: string;
  bgColor?: string;
}

interface QrPathResult {
  size: number;
  path: string;
}

/**
 * Local offline QR SVG renderer powered by `qrcodegen` inside `hotel-erp-core-wasm`,
 * replacing the third-party `qrcode.react` JS dependency.
 */
export const WasmQrCode: React.FC<WasmQrCodeProps> = ({
  value,
  size = 160,
  marginSize = 4,
  level = 'M',
  title,
  fgColor = '#000000',
  bgColor = '#ffffff',
}) => {
  const wasmReady = useErpWasmReady();

  React.useEffect(() => {
    if (!wasmReady) {
      void preloadErpWasm();
    }
  }, [wasmReady]);

  const qr = useMemo<QrPathResult | null>(() => {
    if (!wasmReady || !value) return null;
    try {
      return JSON.parse(render_qr_svg_path(value, level)) as QrPathResult;
    } catch {
      return null;
    }
  }, [wasmReady, value, level]);

  const margin = Math.max(0, marginSize);
  const grid = qr?.size ?? 21;
  const total = grid + margin * 2;

  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox={`0 0 ${total} ${total}`}
      shapeRendering="crispEdges"
      role="img"
      aria-label={title}
    >
      {title ? <title>{title}</title> : null}
      <rect width={total} height={total} fill={bgColor} />
      {qr ? <path d={qr.path} transform={`translate(${margin},${margin})`} fill={fgColor} /> : null}
    </svg>
  );
};

export default WasmQrCode;
