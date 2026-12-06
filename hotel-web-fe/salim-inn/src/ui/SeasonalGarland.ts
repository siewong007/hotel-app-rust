// Post-FCP viewport-edge fine-art shaded SVG festive garland & corner ornaments
// for the Salim Inn landing page. Mounted outside .topbar so headerFit stays untouched,
// and removed automatically for 'normal', muted effects, or reduced motion.
import type { Season, SeasonController } from '../atmosphere/season';
import { copy } from '../content';
import { esc } from '../utils/html';

const SEASON_HORIZON_GRADIENT: Record<Exclude<Season, 'normal'>, readonly [string, string, string]> = {
  christmas: ['#93d3f4', '#ffffff', '#e6b865'],
  hari_raya: ['#6ed9aa', '#f5e29e', '#3ab883'],
  chinese_new_year: ['#e3b45a', '#fff1c2', '#e84a52'],
  deepavali: ['#f0ae52', '#ffe5a3', '#c880ef'],
  new_year: ['#f6d57a', '#ffffff', '#a8ccff'],
  merdeka: ['#ffcc33', '#ffffff', '#6ea8ff'],
};

function renderSeasonMarkup(season: Exclude<Season, 'normal'>): string {
  const [c1, c2, c3] = SEASON_HORIZON_GRADIENT[season];
  const gradId = `salim-horizon-${season}`;
  // Minimalist high-DPI 6px horizon hairline: zero bulky bulbs or corner silhouettes.
  return `
    <svg class="salim-garland-top" viewBox="0 0 1440 6" preserveAspectRatio="none">
      <defs>
        <linearGradient id="${gradId}" x1="0%" y1="0%" x2="100%" y2="0%">
          <stop offset="0%" stop-color="${c1}" stop-opacity="0"/>
          <stop offset="22%" stop-color="${c1}" stop-opacity="0.55"/>
          <stop offset="50%" stop-color="${c2}" stop-opacity="0.72"/>
          <stop offset="78%" stop-color="${c3}" stop-opacity="0.55"/>
          <stop offset="100%" stop-color="${c3}" stop-opacity="0"/>
        </linearGradient>
      </defs>
      <rect x="0" y="0" width="1440" height="3" fill="url(#${gradId})" opacity="0.22"/>
      <line x1="0" y1="0.75" x2="1440" y2="0.75" stroke="url(#${gradId})" stroke-width="1.25"/>
    </svg>
  `;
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
        ? `/guest-portal?view=booking&promo=${encodeURIComponent(promo.promo_code)}`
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
