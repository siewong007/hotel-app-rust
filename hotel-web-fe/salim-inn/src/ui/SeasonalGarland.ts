// Post-FCP viewport-edge fine-art shaded SVG festive garland & corner ornaments
// for the Salim Inn landing page. Mounted outside .topbar so headerFit stays untouched,
// and removed automatically for 'normal', muted effects, or reduced motion.
import type { Season, SeasonController } from '../atmosphere/season';
import { copy } from '../content';
import { esc } from '../utils/html';

const BULB_XS = [52, 148, 256, 376, 504, 632, 720, 808, 936, 1064, 1184, 1292, 1388];

function volumetricBulbStrip(colors: readonly string[], prefix: string): string {
  const defs = colors.map((c, idx) => `
    <radialGradient id="${prefix}-b-${idx}" cx="50%" cy="50%" r="50%">
      <stop offset="0%" stop-color="#ffffff" stop-opacity="0.95"/>
      <stop offset="24%" stop-color="${c}" stop-opacity="0.88"/>
      <stop offset="60%" stop-color="${c}" stop-opacity="0.24"/>
      <stop offset="100%" stop-color="${c}" stop-opacity="0"/>
    </radialGradient>
  `).join('');

  const bulbs = BULB_XS.map((x, idx) => {
    const y = idx % 2 === 0 ? 15 : 21;
    const delay = ((idx * 0.28) % 2.4).toFixed(2);
    return `<g class="salim-garland-bulb" style="animation-delay:${delay}s">
      <circle cx="${x}" cy="${y}" r="13" fill="url(#${prefix}-b-${idx % colors.length})"/>
      <circle cx="${x}" cy="${y}" r="2.1" fill="#fffdf7" opacity="0.94"/>
    </g>`;
  }).join('');

  return `<defs>${defs}</defs>${bulbs}`;
}

function renderSeasonMarkup(season: Exclude<Season, 'normal'>): string {
  switch (season) {
    case 'christmas':
      return `
        <svg class="salim-garland-top" viewBox="0 0 1440 48" preserveAspectRatio="none">
          <path d="M0,4 Q180,30 360,8 Q540,30 720,9 Q900,30 1080,8 Q1260,30 1440,4" fill="none" stroke="rgba(217,181,114,0.45)" stroke-width="1.2"/>
          ${volumetricBulbStrip(['#fff4cf', '#d4effc', '#e6b865'], 'salim-xmas')}
        </svg>
        <svg class="salim-garland-corner salim-garland-corner--left" viewBox="0 0 56 80">
          <defs>
            <radialGradient id="salim-xmas-ruby" cx="35%" cy="32%" r="65%">
              <stop offset="0%" stop-color="#ffd7dc"/><stop offset="30%" stop-color="#d94a58"/><stop offset="100%" stop-color="#4c0d15"/>
            </radialGradient>
          </defs>
          <line x1="28" y1="0" x2="28" y2="20" stroke="#e4c583" stroke-width="1.1"/>
          <rect x="23" y="19" width="10" height="5" rx="1.4" fill="#d9b572"/>
          <circle cx="28" cy="40" r="15" fill="url(#salim-xmas-ruby)"/>
          <ellipse cx="22" cy="34" rx="4" ry="2.2" transform="rotate(-28 22 34)" fill="#ffffff" opacity="0.38"/>
        </svg>
        <svg class="salim-garland-corner salim-garland-corner--right" viewBox="0 0 56 84">
          <defs>
            <radialGradient id="salim-xmas-champ" cx="35%" cy="32%" r="68%">
              <stop offset="0%" stop-color="#ffffff"/><stop offset="34%" stop-color="#ebd197"/><stop offset="100%" stop-color="#694816"/>
            </radialGradient>
          </defs>
          <line x1="28" y1="0" x2="28" y2="18" stroke="#e4c583" stroke-width="1.1"/>
          <rect x="23" y="17" width="10" height="5" rx="1.4" fill="#d9b572"/>
          <path d="M28,22 C38,33 42,44 39,54 C36,62 32,68 28,72 C24,68 20,62 17,54 C14,44 18,33 28,22 Z" fill="url(#salim-xmas-champ)"/>
          <ellipse cx="23" cy="38" rx="3" ry="5" transform="rotate(-12 23 38)" fill="#ffffff" opacity="0.38"/>
        </svg>
      `;
    case 'hari_raya':
      return `
        <svg class="salim-garland-top" viewBox="0 0 1440 46" preserveAspectRatio="none">
          <path d="M0,4 Q180,28 360,7 Q540,28 720,7 Q900,28 1080,7 Q1260,28 1440,4" fill="none" stroke="rgba(222,192,120,0.45)" stroke-width="1.2"/>
          ${volumetricBulbStrip(['#f4cf75', '#68dbab', '#fff2c2'], 'salim-raya')}
        </svg>
        <svg class="salim-garland-corner salim-garland-corner--left" viewBox="0 0 64 96">
          <defs>
            <radialGradient id="salim-raya-glow-l" cx="50%" cy="52%" r="55%">
              <stop offset="0%" stop-color="#fff8d6"/><stop offset="38%" stop-color="#f5c458"/><stop offset="100%" stop-color="#144d35" stop-opacity="0.25"/>
            </radialGradient>
          </defs>
          <line x1="32" y1="0" x2="32" y2="14" stroke="#e6c270" stroke-width="1.2"/>
          <path d="M22,28 Q32,16 42,28 Z" fill="#e6c270"/>
          <polygon points="21,28 43,28 40,56 24,56" fill="url(#salim-raya-glow-l)" stroke="#e6c270" stroke-width="1.4"/>
          <g transform="translate(32,70)">
            <line x1="0" y1="-14" x2="0" y2="-7" stroke="#e6c270" stroke-width="1.2"/>
            <polygon points="0,-7 8,1 0,9 -8,1" fill="#2b9466" stroke="#e6c270" stroke-width="1.1"/>
          </g>
        </svg>
        <svg class="salim-garland-corner salim-garland-corner--right" viewBox="0 0 64 96">
          <defs>
            <radialGradient id="salim-raya-glow-r" cx="50%" cy="52%" r="55%">
              <stop offset="0%" stop-color="#fff8d6"/><stop offset="38%" stop-color="#f5c458"/><stop offset="100%" stop-color="#144d35" stop-opacity="0.25"/>
            </radialGradient>
          </defs>
          <line x1="32" y1="0" x2="32" y2="14" stroke="#e6c270" stroke-width="1.2"/>
          <path d="M22,28 Q32,16 42,28 Z" fill="#e6c270"/>
          <polygon points="21,28 43,28 40,56 24,56" fill="url(#salim-raya-glow-r)" stroke="#e6c270" stroke-width="1.4"/>
          <g transform="translate(32,70)">
            <line x1="0" y1="-14" x2="0" y2="-7" stroke="#e6c270" stroke-width="1.2"/>
            <polygon points="0,-7 8,1 0,9 -8,1" fill="#2b9466" stroke="#e6c270" stroke-width="1.1"/>
          </g>
        </svg>
      `;
    case 'chinese_new_year':
      return `
        <svg class="salim-garland-top" viewBox="0 0 1440 44" preserveAspectRatio="none">
          <path d="M0,4 Q180,26 360,6 Q540,26 720,6 Q900,26 1080,6 Q1260,26 1440,4" fill="none" stroke="rgba(235,185,86,0.5)" stroke-width="1.2"/>
          ${volumetricBulbStrip(['#f4c762', '#ff696e', '#ffe9a3'], 'salim-cny')}
        </svg>
        <svg class="salim-garland-corner salim-garland-corner--left" viewBox="0 0 76 112">
          <defs>
            <radialGradient id="salim-cny-silk-l" cx="50%" cy="45%" r="56%">
              <stop offset="0%" stop-color="#ffd180"/><stop offset="35%" stop-color="#e83b42"/><stop offset="100%" stop-color="#690b12"/>
            </radialGradient>
          </defs>
          <line x1="38" y1="0" x2="38" y2="14" stroke="#f2c35b" stroke-width="1.5"/>
          <rect x="26" y="16" width="24" height="5" rx="2" fill="#f2c35b"/>
          <ellipse cx="38" cy="40" rx="21" ry="20" fill="url(#salim-cny-silk-l)" stroke="#f2c35b" stroke-width="1.2"/>
          <polygon points="38,32 45,40 38,48 31,40" fill="none" stroke="#f2c35b" stroke-width="1.3"/>
          <rect x="27" y="59" width="22" height="5" rx="2" fill="#f2c35b"/>
          <line x1="38" y1="64" x2="38" y2="96" stroke="#f2c35b" stroke-width="2" stroke-linecap="round"/>
        </svg>
        <svg class="salim-garland-corner salim-garland-corner--right" viewBox="0 0 76 112">
          <defs>
            <radialGradient id="salim-cny-silk-r" cx="50%" cy="45%" r="56%">
              <stop offset="0%" stop-color="#ffd180"/><stop offset="35%" stop-color="#e83b42"/><stop offset="100%" stop-color="#690b12"/>
            </radialGradient>
          </defs>
          <line x1="38" y1="0" x2="38" y2="14" stroke="#f2c35b" stroke-width="1.5"/>
          <rect x="26" y="16" width="24" height="5" rx="2" fill="#f2c35b"/>
          <ellipse cx="38" cy="40" rx="21" ry="20" fill="url(#salim-cny-silk-r)" stroke="#f2c35b" stroke-width="1.2"/>
          <polygon points="38,32 45,40 38,48 31,40" fill="none" stroke="#f2c35b" stroke-width="1.3"/>
          <rect x="27" y="59" width="22" height="5" rx="2" fill="#f2c35b"/>
          <line x1="38" y1="64" x2="38" y2="96" stroke="#f2c35b" stroke-width="2" stroke-linecap="round"/>
        </svg>
      `;
    case 'deepavali':
      return `
        <svg class="salim-garland-top" viewBox="0 0 1440 46" preserveAspectRatio="none">
          <path d="M0,4 Q180,26 360,6 Q540,26 720,6 Q900,26 1080,6 Q1260,26 1440,4" fill="none" stroke="rgba(240,174,82,0.52)" stroke-width="1.2"/>
          ${volumetricBulbStrip(['#ffb84d', '#d88cf7', '#ffe8a3'], 'salim-deep')}
        </svg>
        <svg class="salim-garland-diya salim-garland-diya--left" viewBox="0 0 80 68">
          <defs>
            <radialGradient id="salim-deep-bloom-l" cx="50%" cy="40%" r="52%">
              <stop offset="0%" stop-color="#fff3b0" stop-opacity="0.62"/><stop offset="100%" stop-color="#ff9e2c" stop-opacity="0"/>
            </radialGradient>
            <linearGradient id="salim-deep-brass-l" x1="0%" y1="0%" x2="100%" y2="0%">
              <stop offset="0%" stop-color="#7a3e12"/><stop offset="48%" stop-color="#e5a94c"/><stop offset="100%" stop-color="#69320c"/>
            </linearGradient>
          </defs>
          <circle cx="40" cy="27" r="30" fill="url(#salim-deep-bloom-l)"/>
          <g class="salim-garland-flame">
            <path d="M40,9 C46,20 48,30 40,38 C32,30 34,20 40,9 Z" fill="#ff8f1f"/>
            <path d="M40,16 C44,23 45,31 40,37 C35,31 36,23 40,16 Z" fill="#ffe175"/>
          </g>
          <path d="M16,40 Q40,46 64,40 Q56,56 40,56 Q24,56 16,40 Z" fill="url(#salim-deep-brass-l)" stroke="#f4c772" stroke-width="1"/>
        </svg>
        <svg class="salim-garland-diya salim-garland-diya--right" viewBox="0 0 80 68">
          <defs>
            <radialGradient id="salim-deep-bloom-r" cx="50%" cy="40%" r="52%">
              <stop offset="0%" stop-color="#fff3b0" stop-opacity="0.62"/><stop offset="100%" stop-color="#ff9e2c" stop-opacity="0"/>
            </radialGradient>
            <linearGradient id="salim-deep-brass-r" x1="0%" y1="0%" x2="100%" y2="0%">
              <stop offset="0%" stop-color="#7a3e12"/><stop offset="48%" stop-color="#e5a94c"/><stop offset="100%" stop-color="#69320c"/>
            </linearGradient>
          </defs>
          <circle cx="40" cy="27" r="30" fill="url(#salim-deep-bloom-r)"/>
          <g class="salim-garland-flame">
            <path d="M40,9 C46,20 48,30 40,38 C32,30 34,20 40,9 Z" fill="#ff8f1f"/>
            <path d="M40,16 C44,23 45,31 40,37 C35,31 36,23 40,16 Z" fill="#ffe175"/>
          </g>
          <path d="M16,40 Q40,46 64,40 Q56,56 40,56 Q24,56 16,40 Z" fill="url(#salim-deep-brass-r)" stroke="#f4c772" stroke-width="1"/>
        </svg>
      `;
    case 'new_year':
      return `
        <svg class="salim-garland-top" viewBox="0 0 1440 46" preserveAspectRatio="none">
          <path d="M0,4 Q180,26 360,7 Q540,26 720,7 Q900,26 1080,7 Q1260,26 1440,4" fill="none" stroke="rgba(246,213,122,0.5)" stroke-width="1.2"/>
          ${volumetricBulbStrip(['#fff4c2', '#f7cf6b', '#cfe3ff'], 'salim-ny')}
        </svg>
        <svg class="salim-garland-corner salim-garland-corner--left" viewBox="0 0 64 88">
          <defs>
            <radialGradient id="salim-ny-orb-l" cx="45%" cy="40%" r="60%">
              <stop offset="0%" stop-color="#ffffff"/><stop offset="45%" stop-color="#f7d572"/><stop offset="100%" stop-color="#695017"/>
            </radialGradient>
          </defs>
          <line x1="32" y1="0" x2="32" y2="20" stroke="#f7d572" stroke-width="1.2"/>
          <path d="M32,16 L36,28 L48,32 L36,36 L32,48 L28,36 L16,32 L28,28 Z" fill="url(#salim-ny-orb-l)"/>
          <circle cx="20" cy="56" r="2.2" fill="#fff4c2"/>
          <circle cx="43" cy="58" r="1.8" fill="#cfe3ff"/>
          <circle cx="32" cy="68" r="2.5" fill="#f7d572"/>
        </svg>
        <svg class="salim-garland-corner salim-garland-corner--right" viewBox="0 0 64 88">
          <defs>
            <radialGradient id="salim-ny-orb-r" cx="45%" cy="40%" r="60%">
              <stop offset="0%" stop-color="#ffffff"/><stop offset="45%" stop-color="#f7d572"/><stop offset="100%" stop-color="#695017"/>
            </radialGradient>
          </defs>
          <line x1="32" y1="0" x2="32" y2="20" stroke="#f7d572" stroke-width="1.2"/>
          <path d="M32,16 L36,28 L48,32 L36,36 L32,48 L28,36 L16,32 L28,28 Z" fill="url(#salim-ny-orb-r)"/>
          <circle cx="21" cy="58" r="1.8" fill="#cfe3ff"/>
          <circle cx="44" cy="56" r="2.2" fill="#fff4c2"/>
          <circle cx="32" cy="68" r="2.5" fill="#f7d572"/>
        </svg>
      `;
    case 'merdeka':
      return `
        <svg class="salim-garland-top" viewBox="0 0 1440 46" preserveAspectRatio="none">
          <path d="M0,4 Q180,26 360,7 Q540,26 720,7 Q900,26 1080,7 Q1260,26 1440,4" fill="none" stroke="rgba(255,209,51,0.52)" stroke-width="1.2"/>
          ${volumetricBulbStrip(['#ffcc00', '#0038a8', '#cc0001', '#ffffff'], 'salim-merdeka')}
        </svg>
        <svg class="salim-garland-corner salim-garland-corner--left" viewBox="0 0 64 96">
          <line x1="32" y1="0" x2="32" y2="18" stroke="#ffcc00" stroke-width="1.3"/>
          <polygon points="32,14 36,24 46,24 38,31 41,41 32,35 23,41 26,31 18,24 28,24" fill="#ffcc00"/>
          <rect x="24" y="45" width="5" height="30" rx="2" fill="#cc0001"/>
          <rect x="30" y="45" width="4" height="34" rx="2" fill="#ffffff"/>
          <rect x="35" y="45" width="5" height="30" rx="2" fill="#0038a8"/>
        </svg>
        <svg class="salim-garland-corner salim-garland-corner--right" viewBox="0 0 64 96">
          <line x1="32" y1="0" x2="32" y2="18" stroke="#ffcc00" stroke-width="1.3"/>
          <polygon points="32,14 36,24 46,24 38,31 41,41 32,35 23,41 26,31 18,24 28,24" fill="#ffcc00"/>
          <rect x="24" y="45" width="5" height="30" rx="2" fill="#0038a8"/>
          <rect x="30" y="45" width="4" height="34" rx="2" fill="#ffffff"/>
          <rect x="35" y="45" width="5" height="30" rx="2" fill="#cc0001"/>
        </svg>
      `;
  }
}

export function mountSeasonalGarland(controller: SeasonController): () => void {
  const root = document.createElement('div');
  root.className = 'salim-season-garland';
  root.setAttribute('aria-hidden', 'true');
  document.body.appendChild(root);

  const promoHost = document.createElement('aside');
  promoHost.className = 'salim-promo-pill';
  promoHost.hidden = true;
  document.body.appendChild(promoHost);

  let dismissedSignature = '';
  let lastPromoSignature = '';

  const reduced =
    typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

  const sync = () => {
    const season = controller.season;
    if (reduced || season === 'normal' || !controller.effectsEnabled) {
      root.hidden = true;
      root.removeAttribute('data-season');
      root.innerHTML = '';
    } else {
      root.hidden = false;
      root.dataset.season = season;
      root.innerHTML = renderSeasonMarkup(season);
    }

    const promo = controller.promoBanner;
    const promoSignature = `${season}|${promo.enabled}|${promo.custom_message}|${promo.promo_code}|${promo.cta_label}`;
    const hasPromoContent = Boolean(promo.custom_message || promo.promo_code);
    if (season === 'normal' || !promo.enabled || !hasPromoContent || dismissedSignature === promoSignature) {
      promoHost.hidden = true;
      promoHost.innerHTML = '';
      lastPromoSignature = '';
      return;
    }
    promoHost.hidden = false;
    promoHost.dataset.season = season;
    if (promoSignature !== lastPromoSignature) {
      lastPromoSignature = promoSignature;
      const ctaText = promo.cta_label || copy.weather.promoBannerCta;
      const msgHtml = promo.custom_message
        ? `<span class="salim-promo-pill__msg">${esc(promo.custom_message)}</span>`
        : '';
      const codeHtml = promo.promo_code
        ? `<code class="salim-promo-pill__code">${esc(promo.promo_code)}</code>`
        : '';
      const ctaHref = promo.promo_code
        ? `/guest?promo=${encodeURIComponent(promo.promo_code)}`
        : '#book';
      promoHost.innerHTML = `
        <div class="salim-promo-pill__card">
          ${msgHtml}
          ${codeHtml}
          <a class="salim-promo-pill__cta" href="${ctaHref}">${esc(ctaText)}</a>
          <button type="button" class="salim-promo-pill__close" aria-label="${esc(copy.weather.close)}">&times;</button>
        </div>
      `;
      promoHost.querySelector('.salim-promo-pill__close')?.addEventListener('click', () => {
        dismissedSignature = promoSignature;
        promoHost.hidden = true;
      });
    }
  };

  sync();
  const unsub = controller.subscribe(sync);

  return () => {
    unsub();
    root.remove();
    promoHost.remove();
  };
}
